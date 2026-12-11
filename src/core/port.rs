//! Mencari program yang sedang memakai sebuah port TCP, supaya pengguna bisa melihat siapa
//! pemakainya dan menyelesaikan bentrok port dari antarmuka tanpa mematikan proses manual.

use std::path::PathBuf;

use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

/// Program yang sedang mendengarkan sebuah port.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortOwner {
    pub pid: u32,
    pub name: String,
    pub path: Option<PathBuf>,
}

impl PortOwner {
    /// Proses milik sistem operasi (folder Windows, PID inti). Menghentikannya dari sini bisa
    /// mengacaukan komputer, jadi tidak ditawarkan.
    pub fn is_protected(&self) -> bool {
        if self.pid <= 4 {
            return true;
        }
        let Some(path) = &self.path else { return false };
        #[cfg(windows)]
        {
            let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
            let normalize = |path: &std::path::Path| {
                path.to_string_lossy()
                    .replace('/', "\\")
                    .trim_start_matches("\\\\?\\")
                    .to_lowercase()
            };
            let root = normalize(std::path::Path::new(&root));
            normalize(path).starts_with(&format!("{}\\", root.trim_end_matches('\\')))
        }
        #[cfg(not(windows))]
        {
            ["/usr/sbin/", "/sbin/", "/usr/lib/systemd/", "/lib/systemd/"]
                .iter()
                .any(|prefix| path.starts_with(prefix))
        }
    }
}

/// Program yang mendengarkan `port` di alamat lokal (127.0.0.1 atau semua alamat), bila ada.
pub fn owner(port: u16) -> Option<PortOwner> {
    let pid = listening_pid(port)?;
    let mut system = System::new().ok()?;
    let target = Pid::from_u32(pid);
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[target]),
        true,
        ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet),
    );
    let process = system.process(target);
    Some(PortOwner {
        pid,
        name: process
            .map(|process| process.name().to_string_lossy().into_owned())
            .unwrap_or_else(|| format!("PID {pid}")),
        path: process.and_then(|process| process.exe()).map(PathBuf::from),
    })
}

#[cfg(windows)]
fn listening_pid(port: u16) -> Option<u32> {
    use windows_sys::Win32::{
        NetworkManagement::IpHelper::{
            GetExtendedTcpTable, MIB_TCPROW_OWNER_PID, TCP_TABLE_OWNER_PID_LISTENER,
        },
        Networking::WinSock::AF_INET,
    };

    // Buffer berupa u32 supaya rata dengan struktur Windows.
    let mut buffer: Vec<u32> = vec![0; 1024];
    for _ in 0..4 {
        let mut size = (buffer.len() * 4) as u32;
        // SAFETY: `buffer` holds `size` writable bytes; the API reports the needed size on failure.
        let code = unsafe {
            GetExtendedTcpTable(
                buffer.as_mut_ptr().cast(),
                &mut size,
                0,
                AF_INET as u32,
                TCP_TABLE_OWNER_PID_LISTENER,
                0,
            )
        };
        match code {
            0 => {
                let entries = buffer[0] as usize;
                // SAFETY: on success the buffer starts with a count followed by that many rows.
                let rows = unsafe {
                    std::slice::from_raw_parts(
                        buffer.as_ptr().add(1).cast::<MIB_TCPROW_OWNER_PID>(),
                        entries,
                    )
                };
                return rows
                    .iter()
                    .find(|row| {
                        u16::from_be(row.dwLocalPort as u16) == port && row.dwOwningPid != 0
                    })
                    .map(|row| row.dwOwningPid);
            }
            // ERROR_INSUFFICIENT_BUFFER
            122 => buffer.resize((size as usize).div_ceil(4) + 64, 0),
            _ => return None,
        }
    }
    None
}

#[cfg(unix)]
fn listening_pid(port: u16) -> Option<u32> {
    let output = std::process::Command::new("lsof")
        .args(["-nP", &format!("-iTCP:{port}"), "-sTCP:LISTEN", "-Fp"])
        .output()
        .ok()?;
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .find_map(|line| line.strip_prefix('p')?.parse().ok())
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;

    use super::*;

    #[test]
    fn finds_this_process_as_the_owner_of_a_port_it_listens_on() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let found = owner(port).expect("a listening port has an owner");
        assert_eq!(found.pid, std::process::id());
        assert!(!found.name.is_empty());
        assert!(found.path.is_some());
    }

    #[test]
    fn system_processes_are_protected() {
        let owner = |pid, path: Option<&str>| PortOwner {
            pid,
            name: "x".into(),
            path: path.map(PathBuf::from),
        };
        assert!(owner(4, None).is_protected());
        assert!(!owner(1234, Some("D:\\tools\\app.exe")).is_protected() || cfg!(not(windows)));
        #[cfg(windows)]
        {
            assert!(owner(1234, Some("C:\\Windows\\System32\\svchost.exe")).is_protected());
            assert!(owner(1234, Some("\\\\?\\c:\\WINDOWS\\system32\\lsass.exe")).is_protected());
            assert!(!owner(1234, Some("C:\\Windows.old\\x.exe")).is_protected());
            assert!(!owner(1234, Some("C:\\Program Files\\MariaDB\\mysqld.exe")).is_protected());
        }
    }

    #[test]
    fn a_free_port_has_no_owner() {
        let port = {
            let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
            listener.local_addr().unwrap().port()
        };
        assert_eq!(owner(port), None);
    }
}
