// Aplikasi jendela: tanpa ini Windows membuka jendela console hitam di samping jendela DB Run
// (dan saat login, walau aplikasi disuruh bersembunyi). Mode baris perintah menyambung ke
// console induknya sendiri, lihat `attach_parent_console`.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod ui;

use std::{
    io::{self, Write},
    time::Duration,
};

use dbrun::{
    core::{
        config::{AppPaths, EngineId},
        engine::{Channel, EngineResult, EngineStatus, InstallProgress, latest_stable},
        manager::{DatabaseManager, LogEntry, LogSource, LogSubscription},
    },
    engines,
    i18n::{self, t},
    tf,
};
use tokio::sync::{broadcast, oneshot};

/// Daftar engine diambil dari `EngineId::ALL`, jadi engine baru otomatis ikut tercantum.
fn usage() -> String {
    let engines = EngineId::ALL.map(EngineId::as_str).join("|");
    tf!(
        "Usage: dbrun <{engines}> <run | versions | install [version] | use <version> | remove <version>>.",
        engines = engines
    )
}

/// Engine yang tidak punya paket untuk komputer ini (katalog platform kosong).
fn unavailable(id: EngineId) -> String {
    tf!(
        "The {engine} package is not available for {os} {arch}",
        engine = id.display_name(),
        os = std::env::consts::OS,
        arch = std::env::consts::ARCH
    )
}

fn main() -> EngineResult<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();

    #[cfg(windows)]
    if let [command, pid] = args.as_slice()
        && command == engines::STOP_HELPER_ARGUMENT
    {
        engines::stop_from_console_helper(pid.parse()?)?;
        return Ok(());
    }

    if args.is_empty() {
        report_gui_failure(ui::run(false))
    } else if args == [dbrun::core::autostart::STARTUP_ARGUMENT] {
        // Dijalankan otomatis saat login: langsung bersembunyi di tray.
        report_gui_failure(ui::run(true))
    } else {
        attach_parent_console();
        run_cli(&args)
    }
}

/// Aplikasi tanpa console tidak punya tempat menulis galat, jadi tampilkan di kotak pesan.
fn report_gui_failure(result: EngineResult<()>) -> EngineResult<()> {
    #[cfg(windows)]
    if let Err(error) = &result {
        message_box(&error.to_string());
    }
    result
}

#[cfg(windows)]
fn message_box(message: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};

    let wide = |text: &str| text.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    // SAFETY: both buffers are NUL-terminated UTF-16 and outlive the call.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            wide(message).as_ptr(),
            wide("DB Run").as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

/// Mode baris perintah di Windows: pakai console tempat DB Run dipanggil. Bila keluaran sudah
/// dialihkan (pipa atau berkas) handle bawaannya dibiarkan.
#[cfg(windows)]
fn attach_parent_console() {
    use windows_sys::Win32::{
        Foundation::{GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE},
        Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING},
        System::Console::{
            ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE,
            STD_OUTPUT_HANDLE, SetStdHandle,
        },
    };

    // SAFETY: plain Win32 calls; every string is a NUL-terminated UTF-16 literal.
    unsafe {
        if AttachConsole(ATTACH_PARENT_PROCESS) == 0 {
            return;
        }
        let devices = [
            (STD_INPUT_HANDLE, "CONIN$\0"),
            (STD_OUTPUT_HANDLE, "CONOUT$\0"),
            (STD_ERROR_HANDLE, "CONOUT$\0"),
        ];
        for (standard, device) in devices {
            let current = GetStdHandle(standard);
            if !current.is_null() && current != INVALID_HANDLE_VALUE {
                continue;
            }
            let name: Vec<u16> = device.encode_utf16().collect();
            let handle = CreateFileW(
                name.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                std::ptr::null(),
                OPEN_EXISTING,
                0,
                std::ptr::null_mut(),
            );
            if handle != INVALID_HANDLE_VALUE {
                SetStdHandle(standard, handle);
            }
        }
    }
}

#[cfg(not(windows))]
fn attach_parent_console() {}

#[tokio::main(flavor = "current_thread")]
async fn run_cli(args: &[String]) -> EngineResult<()> {
    i18n::set(i18n::Language::detect());
    let (name, action, version) = match args {
        [name, action] => (name, action, None),
        [name, action, version] => (name, action, Some(version.as_str())),
        _ => return Err(usage().into()),
    };
    let id = EngineId::ALL
        .into_iter()
        .find(|id| id.as_str() == name)
        .ok_or_else(usage)?;
    let paths = AppPaths::discover()?;
    let config_file = paths.config_file.clone();
    let manager = DatabaseManager::load(paths, engines::registered()).map_err(|error| {
        tf!(
            "Failed to load the DB Run configuration at {path} ({error})",
            path = config_file.display(),
            error = error
        )
    })?;

    let language = manager.configuration().await.language;
    i18n::set(language.unwrap_or_else(i18n::Language::detect));

    match (action.as_str(), version) {
        ("install", version) => {
            let version = match version {
                Some(version) => version,
                None => latest_version(id)?,
            };
            manager
                .install(id, version, &|progress| print_progress(id, progress))
                .await?;
        }
        ("versions", None) => print_versions(&manager, id).await,
        ("use", Some(version)) => {
            manager.set_active(id, version).await?;
            println!(
                "{}",
                tf!(
                    "{name} {version} selected as the active version.",
                    name = id.display_name(),
                    version = version
                )
            );
        }
        ("remove", Some(version)) => {
            manager.uninstall(id, version).await?;
            println!(
                "{}",
                tf!(
                    "{name} {version} removed. Data was not deleted.",
                    name = id.display_name(),
                    version = version
                )
            );
        }
        ("run", None) => run_database(manager, id).await?,
        _ => return Err(usage().into()),
    }
    Ok(())
}

fn latest_version(id: EngineId) -> EngineResult<&'static str> {
    if !engines::supported(id) {
        return Err(unavailable(id).into());
    }
    latest_stable(engines::releases(id))
        .map(|release| release.version)
        .ok_or_else(|| tf!("The {name} catalog is empty", name = id.display_name()).into())
}

async fn print_versions(manager: &DatabaseManager, id: EngineId) {
    let config = manager.configuration().await;
    let database = config.databases.get(&id);
    if !engines::supported(id) {
        println!("{}", unavailable(id));
    }
    for release in engines::releases(id) {
        let state = match database {
            Some(database) if database.active == release.version => t("active"),
            Some(database) if database.is_installed(release.version) => t("installed"),
            _ => "",
        };
        let channel = match release.channel {
            Channel::Stable => "",
            Channel::Lts => "LTS",
            Channel::Candidate => "RC",
        };
        println!(
            "{:<10} {:<4} {:>5} MiB  {state}",
            release.version, channel, release.size_mib
        );
    }
}

async fn run_database(manager: DatabaseManager, id: EngineId) -> EngineResult<()> {
    let logs = manager.subscribe_logs(id)?;
    let log_task = tokio::spawn(print_logs(logs));
    let result = run_session(&manager, id).await;
    let shutdown = manager.shutdown().await;
    drop(manager);

    if let Err(error) = shutdown {
        log_task.abort();
        return Err(error);
    }

    let logs_printed = log_task.await?;
    result?;
    logs_printed?;
    Ok(())
}

async fn run_session(manager: &DatabaseManager, id: EngineId) -> EngineResult<()> {
    let name = id.display_name();
    let progress = |progress| print_progress(id, progress);
    let interrupt = tokio::signal::ctrl_c();
    tokio::pin!(interrupt);

    if !manager.configuration().await.databases.contains_key(&id) {
        let version = latest_version(id)?;
        tokio::select! {
            biased;
            interrupted = &mut interrupt => return Ok(interrupted?),
            installed = manager.install(id, version, &progress) => { installed?; }
        }
    }

    let connection = manager.connection_info(id).await?;
    let status = tokio::select! {
        biased;
        interrupted = &mut interrupt => return Ok(interrupted?),
        started = manager.start(id) => started?,
    };
    let EngineStatus::Running { pid } = status else {
        return Err(tf!(
            "{name} stopped while starting. See the log output.",
            name = name
        )
        .into());
    };

    writeln!(
        io::stdout(),
        "{}",
        tf!(
            "{name} is starting on {host}:{port} (PID {pid}).",
            name = name,
            host = connection.host,
            port = connection.port,
            pid = pid
        )
    )?;
    writeln!(
        io::stdout(),
        "{}",
        tf!("Press Enter or Ctrl+C to stop {name}.", name = name)
    )?;

    // A blocking Tokio stdin read would keep the runtime alive after Ctrl+C.
    let (input_sender, mut input) = oneshot::channel();
    std::thread::Builder::new().spawn(move || {
        let _ = input_sender.send(io::stdin().read_line(&mut String::new()));
    })?;

    let mut status_poll = tokio::time::interval(Duration::from_millis(500));
    loop {
        tokio::select! {
            interrupted = &mut interrupt => return Ok(interrupted?),
            entered = &mut input => {
                entered??;
                return Ok(());
            }
            _ = status_poll.tick() => {
                if manager.status(id).await? == EngineStatus::Stopped {
                    return Err(tf!("{name} stopped on its own. See the log output.", name = name).into());
                }
            }
        }
    }
}

fn print_progress(id: EngineId, progress: InstallProgress) {
    let name = id.display_name();
    match progress {
        InstallProgress::Downloading {
            received_bytes,
            total_bytes: Some(total),
        } => {
            println!(
                "{}",
                tf!(
                    "Downloading {name} ({received}/{total} bytes)",
                    name = name,
                    received = received_bytes,
                    total = total
                )
            );
        }
        InstallProgress::Downloading {
            received_bytes,
            total_bytes: None,
        } => {
            println!(
                "{}",
                tf!(
                    "Downloading {name} ({received} bytes)",
                    name = name,
                    received = received_bytes
                )
            );
        }
        InstallProgress::Preparing => println!("{}", tf!("Preparing {name}…", name = name)),
        InstallProgress::Ready => println!("{}", tf!("{name} is ready.", name = name)),
    }
}

async fn print_logs(mut logs: LogSubscription) -> io::Result<()> {
    for entry in logs.history {
        print_log(&entry)?;
    }
    loop {
        match logs.live.recv().await {
            Ok(entry) => print_log(&entry)?,
            Err(broadcast::error::RecvError::Closed) => return Ok(()),
            Err(broadcast::error::RecvError::Lagged(count)) => {
                writeln!(
                    io::stderr(),
                    "{}",
                    tf!("{count} log entries were missed.", count = count)
                )?;
            }
        }
    }
}

fn print_log(entry: &LogEntry) -> io::Result<()> {
    match entry.source {
        LogSource::Stdout => writeln!(io::stdout(), "[stdout] {}", entry.message),
        LogSource::Stderr => writeln!(io::stderr(), "[stderr] {}", entry.message),
        LogSource::Manager => writeln!(io::stderr(), "[DB Run] {}", entry.message),
    }
}
