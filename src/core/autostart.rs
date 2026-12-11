//! Menjalankan DB Run otomatis saat pengguna masuk ke komputer.
//!
//! Windows memakai kunci Run milik pengguna di registri (tanpa hak administrator), macOS memakai
//! LaunchAgent, dan Linux memakai berkas autostart `.desktop`. Aplikasi dijalankan dengan
//! `--startup` agar langsung bersembunyi di tray dan tidak membuka jendela saat login.

use std::{io, path::Path};

/// Argumen yang menandai peluncuran otomatis saat login.
pub const STARTUP_ARGUMENT: &str = "--startup";
const NAME: &str = "DBRun";

/// Daftarkan (`true`) atau cabut (`false`) DB Run dari program yang jalan saat login.
/// Yang didaftarkan adalah berkas program yang sedang berjalan.
pub fn set(enabled: bool) -> io::Result<()> {
    set_named(NAME, enabled)
}

fn set_named(name: &str, enabled: bool) -> io::Result<()> {
    let exe = std::env::current_exe()?;
    platform::apply(name, &exe, enabled)
}

/// Baris perintah yang didaftarkan: program dalam tanda kutip, lalu penanda peluncuran otomatis.
#[cfg_attr(not(windows), allow(dead_code))]
fn command_line(exe: &Path) -> String {
    format!("\"{}\" {STARTUP_ARGUMENT}", exe.display())
}

/// Isi berkas autostart Linux.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn desktop_entry(exe: &Path) -> String {
    let path: String = exe
        .display()
        .to_string()
        .chars()
        .flat_map(|ch| match ch {
            '"' | '\\' | '$' | '`' => vec!['\\', ch],
            other => vec![other],
        })
        .collect();
    format!(
        "[Desktop Entry]\nType=Application\nName=DB Run\nComment=Local database manager\nExec=\"{path}\" {STARTUP_ARGUMENT}\nTerminal=false\nX-GNOME-Autostart-enabled=true\n"
    )
}

/// Isi LaunchAgent macOS.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn launch_agent(exe: &Path) -> String {
    let path = exe
        .display()
        .to_string()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n  <key>Label</key>\n  <string>com.awandigitals.dbrun</string>\n  <key>ProgramArguments</key>\n  <array>\n    <string>{path}</string>\n    <string>{STARTUP_ARGUMENT}</string>\n  </array>\n  <key>RunAtLoad</key>\n  <true/>\n</dict>\n</plist>\n"
    )
}

#[cfg(windows)]
mod platform {
    use std::{io, os::windows::ffi::OsStrExt, path::Path};

    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
        RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegSetValueExW,
    };

    const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    const ERROR_SUCCESS: u32 = 0;
    const ERROR_FILE_NOT_FOUND: u32 = 2;

    fn wide(text: &str) -> Vec<u16> {
        std::ffi::OsStr::new(text)
            .encode_wide()
            .chain(Some(0))
            .collect()
    }

    fn check(code: u32) -> io::Result<()> {
        if code == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(io::Error::from_raw_os_error(code as i32))
        }
    }

    fn open() -> io::Result<HKEY> {
        let mut key: HKEY = std::ptr::null_mut();
        // SAFETY: pointers are valid for the call; `key` receives a handle closed by the caller.
        let code = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                wide(RUN_KEY).as_ptr(),
                0,
                std::ptr::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE | KEY_QUERY_VALUE,
                std::ptr::null(),
                &mut key,
                std::ptr::null_mut(),
            )
        };
        check(code)?;
        Ok(key)
    }

    pub fn apply(name: &str, exe: &Path, enabled: bool) -> io::Result<()> {
        let key = open()?;
        let name = wide(name);
        let result = if enabled {
            let value = wide(&super::command_line(exe));
            // SAFETY: `value` is a NUL-terminated UTF-16 buffer; the size is in bytes.
            check(unsafe {
                RegSetValueExW(
                    key,
                    name.as_ptr(),
                    0,
                    REG_SZ,
                    value.as_ptr().cast(),
                    (value.len() * 2) as u32,
                )
            })
        } else {
            // SAFETY: `name` is a NUL-terminated UTF-16 string.
            match unsafe { RegDeleteValueW(key, name.as_ptr()) } {
                ERROR_FILE_NOT_FOUND => Ok(()),
                code => check(code),
            }
        };
        // SAFETY: `key` was opened above and is not used afterwards.
        unsafe { RegCloseKey(key) };
        result
    }

    /// Apakah nilai `name` ada di kunci Run.
    #[cfg(test)]
    pub fn registered(name: &str) -> bool {
        let Ok(key) = open() else { return false };
        let name = wide(name);
        // SAFETY: a null data pointer only asks whether the value exists.
        let found = unsafe {
            windows_sys::Win32::System::Registry::RegQueryValueExW(
                key,
                name.as_ptr(),
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        } == ERROR_SUCCESS;
        // SAFETY: `key` was opened above and is not used afterwards.
        unsafe { RegCloseKey(key) };
        found
    }
}

#[cfg(not(windows))]
mod platform {
    use std::{
        fs, io,
        path::{Path, PathBuf},
    };

    fn file(name: &str) -> io::Result<PathBuf> {
        let home = directories::BaseDirs::new()
            .map(|dirs| dirs.home_dir().to_path_buf())
            .ok_or_else(|| io::Error::other("no home folder"))?;
        Ok(if cfg!(target_os = "macos") {
            home.join("Library/LaunchAgents")
                .join(format!("com.awandigitals.{}.plist", name.to_lowercase()))
        } else {
            home.join(".config/autostart")
                .join(format!("{}.desktop", name.to_lowercase()))
        })
    }

    pub fn apply(name: &str, exe: &Path, enabled: bool) -> io::Result<()> {
        let path = file(name)?;
        if enabled {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            let text = if cfg!(target_os = "macos") {
                super::launch_agent(exe)
            } else {
                super::desktop_entry(exe)
            };
            fs::write(path, text)
        } else {
            match fs::remove_file(path) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
                _ => Ok(()),
            }
        }
    }

    #[cfg(test)]
    pub fn registered(name: &str) -> bool {
        file(name).is_ok_and(|path| path.exists())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_line_quotes_the_program_and_marks_the_startup_launch() {
        let line = command_line(Path::new(r"C:\Program Files\DB Run\dbrun.exe"));
        assert_eq!(line, "\"C:\\Program Files\\DB Run\\dbrun.exe\" --startup");
    }

    #[test]
    fn linux_entry_escapes_special_characters() {
        let entry = desktop_entry(Path::new("/opt/db \"run\"/$bin"));
        assert!(
            entry.contains(r#"Exec="/opt/db \"run\"/\$bin" --startup"#),
            "{entry}"
        );
    }

    #[test]
    fn mac_agent_escapes_xml_and_runs_at_load() {
        let agent = launch_agent(Path::new("/Apps/A&B/dbrun"));
        assert!(agent.contains("<string>/Apps/A&amp;B/dbrun</string>"));
        assert!(agent.contains("<string>--startup</string>"));
        assert!(agent.contains("<key>RunAtLoad</key>"));
    }

    /// Memakai nama uji sendiri; nilai `DBRun` milik pengguna tidak disentuh.
    #[test]
    fn registration_round_trips_and_removing_twice_is_fine() {
        let name = format!("DBRunTest{}", std::process::id());
        set_named(&name, true).unwrap();
        assert!(platform::registered(&name));
        set_named(&name, false).unwrap();
        assert!(!platform::registered(&name));
        set_named(&name, false).unwrap();
    }
}
