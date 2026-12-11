use std::{io, process::Stdio};

use tokio::process::{Child, Command};

use crate::core::engine::EngineResult;
#[cfg(windows)]
use crate::core::engine::engine_command;
use crate::i18n::t;

#[cfg(windows)]
#[doc(hidden)]
pub const STOP_HELPER_ARGUMENT: &str = "--internal-stop-console";

pub fn spawn_server(command: &mut Command) -> io::Result<Child> {
    command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
}

pub async fn checked_output(
    command: &mut Command,
    operation: &str,
    secret: Option<&str>,
) -> EngineResult<()> {
    output(command, operation, secret, None).await.map(drop)
}

/// Like [`checked_output`], but feeds `stdin` to the command through a pipe.
#[cfg(unix)]
pub async fn checked_stdin(
    command: &mut Command,
    operation: &str,
    secret: Option<&str>,
    stdin: &str,
) -> EngineResult<()> {
    output(command, operation, secret, Some(stdin))
        .await
        .map(drop)
}

/// Jalankan perintah sampai selesai dan kembalikan stdout-nya. `stdin` dikirim lewat pipa supaya
/// kata sandi dan SQL tidak muncul di daftar proses. Galat tidak pernah memuat `secret`.
pub async fn output(
    command: &mut Command,
    operation: &str,
    secret: Option<&str>,
    stdin: Option<&str>,
) -> EngineResult<String> {
    use tokio::io::AsyncWriteExt;

    command.kill_on_drop(true);
    if stdin.is_some() {
        command.stdin(Stdio::piped());
    }
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command.spawn()?;
    if let Some(input) = stdin
        && let Some(mut pipe) = child.stdin.take()
    {
        // Pipa ditutup di akhir blok supaya klien membaca sampai selesai.
        let _ = pipe.write_all(input.as_bytes()).await;
    }
    let output = child.wait_with_output().await?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }

    let detail = if output.stderr.is_empty() {
        &output.stdout
    } else {
        &output.stderr
    };
    let detail = String::from_utf8_lossy(detail);
    let detail = secret.map_or_else(
        || detail.to_string(),
        |value| detail.replace(value, t("[hidden]")),
    );
    let detail: String = detail.trim().chars().take(1500).collect();
    Err(crate::tf!(
        "{operation} failed ({status}). {detail}",
        operation = operation,
        status = output.status,
        detail = detail
    )
    .into())
}

/// Hasil klien yang dijalankan lewat [`capture`].
pub struct Captured {
    /// Keluaran standar mentah, paling banyak `max_bytes`.
    pub stdout: Vec<u8>,
    /// Keluaran galat (dipotong ke 64 KiB), kata sandi sudah disamarkan.
    pub stderr: String,
    /// Klien keluar dengan status berhasil. Selalu `false` bila `truncated`.
    pub success: bool,
    /// Keluaran melewati `max_bytes`: klien dihentikan dan `stdout` hanya sebagian.
    pub truncated: bool,
}

const MAX_STDERR_BYTES: usize = 64 * 1024;

/// Seperti [`output`], tetapi untuk klien data: keluaran dibatasi `max_bytes` (klien dihentikan
/// bila lebih), seluruh proses dibatasi `timeout` (klien dihentikan), dan status gagal tidak
/// dijadikan galat — pemanggil yang menafsirkan `stderr`. `stdin` dikirim lewat pipa.
pub async fn capture(
    command: &mut Command,
    operation: &str,
    secret: Option<&str>,
    stdin: Option<&str>,
    max_bytes: usize,
    timeout: std::time::Duration,
) -> EngineResult<Captured> {
    use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};

    /// Baca sampai EOF atau `limit` byte. Lebih dari itu: berhenti (`drain` salah) atau terus membaca
    /// dan membuang sisanya agar proses tidak tersangkut. `true` bila ada yang dibuang.
    async fn read_limited(
        mut pipe: impl AsyncRead + Unpin,
        limit: usize,
        drain: bool,
    ) -> (Vec<u8>, bool) {
        let (mut data, mut dropped) = (Vec::new(), false);
        let mut chunk = vec![0u8; 64 * 1024];
        loop {
            match pipe.read(&mut chunk).await {
                Ok(0) | Err(_) => return (data, dropped),
                Ok(count) => {
                    let room = limit.saturating_sub(data.len());
                    data.extend_from_slice(&chunk[..count.min(room)]);
                    if count > room {
                        dropped = true;
                        if !drain {
                            return (data, true);
                        }
                    }
                }
            }
        }
    }

    command.kill_on_drop(true);
    command.stdin(if stdin.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    });
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command.spawn()?;
    let input = child.stdin.take();
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| io::Error::other(t("The client has no output")))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| io::Error::other(t("The client has no output")))?;

    let work = async {
        // Masukan ditulis bersamaan dengan membaca keluaran supaya tidak saling menunggu.
        let feed = async {
            if let (Some(mut pipe), Some(text)) = (input, stdin) {
                let _ = pipe.write_all(text.as_bytes()).await;
            }
        };
        let read_out = async {
            let (data, truncated) = read_limited(stdout, max_bytes, false).await;
            if truncated {
                let _ = child.start_kill();
            }
            (data, truncated)
        };
        let read_err = async { read_limited(stderr, MAX_STDERR_BYTES, true).await.0 };
        let (_, (data, truncated), error_text) = tokio::join!(feed, read_out, read_err);
        (data, truncated, error_text)
    };
    let Ok((data, truncated, error_text)) = tokio::time::timeout(timeout, work).await else {
        let _ = child.kill().await;
        return Err(crate::tf!(
            "{operation} timed out after {seconds} seconds",
            operation = operation,
            seconds = timeout.as_secs()
        )
        .into());
    };
    let status = child.wait().await?;
    let mut stderr = String::from_utf8_lossy(&error_text).into_owned();
    if let Some(value) = secret.filter(|value| !value.is_empty()) {
        stderr = stderr.replace(value, t("[hidden]"));
    }
    Ok(Captured {
        stdout: data,
        stderr,
        success: status.success() && !truncated,
        truncated,
    })
}

pub async fn terminate(pid: u32) -> EngineResult<()> {
    request_shutdown(pid).await
}

#[cfg(unix)]
async fn request_shutdown(pid: u32) -> EngineResult<()> {
    let pid = libc::pid_t::try_from(pid)?;
    // The manager retains the unreaped child while requesting shutdown.
    if unsafe { libc::kill(pid, libc::SIGTERM) } == -1 {
        let error = io::Error::last_os_error();
        if error.raw_os_error() != Some(libc::ESRCH) {
            return Err(error.into());
        }
    }
    Ok(())
}

#[cfg(windows)]
async fn request_shutdown(pid: u32) -> EngineResult<()> {
    checked_output(
        engine_command(std::env::current_exe()?)
            .arg(STOP_HELPER_ARGUMENT)
            .arg(pid.to_string()),
        t("Sending Ctrl+C to the database"),
        None,
    )
    .await
}

#[cfg(windows)]
#[doc(hidden)]
pub fn stop_from_console_helper(pid: u32) -> io::Result<()> {
    use windows_sys::Win32::System::Console::{
        ATTACH_PARENT_PROCESS, AttachConsole, CTRL_C_EVENT, FreeConsole, GenerateConsoleCtrlEvent,
        GetConsoleProcessList, SetConsoleCtrlHandler,
    };

    if pid == 0 || pid == ATTACH_PARENT_PROCESS || pid == std::process::id() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            t("Invalid database PID"),
        ));
    }

    // This short-lived helper changes only its own console association.
    // The process list buffer is writable for the full length passed to Windows.
    unsafe {
        // Aplikasi ini tidak punya console sendiri (subsystem Windows), jadi FreeConsole boleh
        // gagal; yang penting menyambung ke console database.
        FreeConsole();
        if AttachConsole(pid) == 0 {
            return Err(io::Error::last_os_error());
        }

        let mut processes = [0; 2];
        let count = GetConsoleProcessList(processes.as_mut_ptr(), processes.len() as u32);
        if count == 0 {
            return Err(io::Error::last_os_error());
        }
        let helper_pid = std::process::id();
        if count == 1 && processes[0] == helper_pid {
            return Ok(());
        }
        if count != 2 || !processes.contains(&pid) || !processes.contains(&helper_pid) {
            return Err(io::Error::other(t(
                "The database console is also used by another process",
            )));
        }

        // Ctrl+C targets the whole private console. The helper ignores its own event.
        if SetConsoleCtrlHandler(None, 1) == 0 || GenerateConsoleCtrlEvent(CTRL_C_EVENT, 0) == 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

#[cfg(not(any(unix, windows)))]
async fn request_shutdown(_pid: u32) -> EngineResult<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        t("Database shutdown is not available yet"),
    )
    .into())
}
