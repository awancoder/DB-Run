//! Memastikan hanya satu DB Run (per folder konfigurasi) yang berjalan. Dua jendela, dua ikon
//! tray, dan dua proses yang saling menimpa `config.toml` hanya merugikan pengguna, terutama
//! karena peluncuran otomatis saat login berjalan tersembunyi dan mudah terlupa.
//!
//! Kunci berupa berkas yang dikunci sistem operasi; terlepas otomatis bila proses mati,
//! termasuk saat crash. Di Windows instance kedua juga membangunkan instance pertama lewat
//! event bernama supaya jendela yang tersembunyi di tray dimunculkan.

use std::{
    fs::{self, File, OpenOptions},
    io,
    path::Path,
};

/// Pemegang kunci. Selama hidup, instance lain tahu sudah ada DB Run yang berjalan.
pub struct Guard {
    _file: File,
    #[cfg(windows)]
    event: windows::Event,
}

pub enum Outcome {
    /// Kita instance pertama dan satu-satunya.
    Primary(Guard),
    /// DB Run lain sudah berjalan; instance itu sudah diminta menampilkan jendelanya.
    AlreadyRunning,
}

/// Ambil kunci di `lock_path`. Folder induknya dibuat bila belum ada.
pub fn acquire(lock_path: &Path) -> io::Result<Outcome> {
    if let Some(parent) = lock_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(parent)?;
    }
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(lock_path)?;
    match file.try_lock() {
        Ok(()) => Ok(Outcome::Primary(Guard {
            #[cfg(windows)]
            event: windows::Event::create(lock_path),
            _file: file,
        })),
        Err(fs::TryLockError::WouldBlock) => {
            #[cfg(windows)]
            windows::Event::signal(lock_path);
            Ok(Outcome::AlreadyRunning)
        }
        Err(fs::TryLockError::Error(error)) => Err(error),
    }
}

impl Guard {
    /// Panggil `on_show` setiap kali instance lain mencoba dibuka. Hanya berfungsi di Windows.
    #[cfg_attr(not(windows), allow(unused_variables))]
    pub fn on_show(&self, on_show: impl Fn() + Send + 'static) {
        #[cfg(windows)]
        self.event.listen(on_show);
    }
}

#[cfg(windows)]
mod windows {
    use std::{os::windows::ffi::OsStrExt, path::Path};

    use windows_sys::Win32::{
        Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0},
        System::Threading::{
            CreateEventW, EVENT_MODIFY_STATE, INFINITE, OpenEventW, SetEvent, WaitForSingleObject,
        },
    };

    /// Nama event yang sama untuk semua instance yang memakai berkas kunci yang sama.
    fn name(lock_path: &Path) -> Vec<u16> {
        // FNV-1a atas jalur tanpa beda huruf besar/kecil: nama event tidak boleh memuat `\`.
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for unit in lock_path.as_os_str().encode_wide() {
            let unit = if (b'A' as u16..=b'Z' as u16).contains(&unit) {
                unit + 32
            } else {
                unit
            };
            hash = (hash ^ u64::from(unit)).wrapping_mul(0x0000_0100_0000_01b3);
        }
        format!("Local\\DBRun-show-{hash:016x}\0")
            .encode_utf16()
            .collect()
    }

    pub struct Event(Option<usize>);

    impl Event {
        pub fn create(lock_path: &Path) -> Self {
            // SAFETY: the name is NUL-terminated; null security attributes mean defaults.
            let handle = unsafe { CreateEventW(std::ptr::null(), 0, 0, name(lock_path).as_ptr()) };
            Self((!handle.is_null()).then_some(handle as usize))
        }

        /// Bangunkan instance pertama. Diam bila tidak berhasil: instance ini akan keluar saja.
        pub fn signal(lock_path: &Path) {
            // SAFETY: the name is NUL-terminated; the handle is closed before returning.
            unsafe {
                let handle = OpenEventW(EVENT_MODIFY_STATE, 0, name(lock_path).as_ptr());
                if !handle.is_null() {
                    SetEvent(handle);
                    CloseHandle(handle);
                }
            }
        }

        pub fn listen(&self, on_show: impl Fn() + Send + 'static) {
            let Some(handle) = self.0 else { return };
            let _ = std::thread::Builder::new()
                .name("dbrun-instance".into())
                .spawn(move || {
                    let handle = handle as HANDLE;
                    // SAFETY: the handle stays open for the life of the process.
                    while unsafe { WaitForSingleObject(handle, INFINITE) } == WAIT_OBJECT_0 {
                        on_show();
                    }
                });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_acquire_on_the_same_lock_is_refused_until_the_first_is_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config").join("dbrun.lock");
        let first = match acquire(&path).unwrap() {
            Outcome::Primary(guard) => guard,
            Outcome::AlreadyRunning => panic!("the first instance must be primary"),
        };
        assert!(matches!(acquire(&path).unwrap(), Outcome::AlreadyRunning));
        drop(first);
        assert!(matches!(acquire(&path).unwrap(), Outcome::Primary(_)));
    }

    #[test]
    fn different_homes_do_not_block_each_other() {
        let one = tempfile::tempdir().unwrap();
        let two = tempfile::tempdir().unwrap();
        let _a = acquire(&one.path().join("dbrun.lock")).unwrap();
        assert!(matches!(
            acquire(&two.path().join("dbrun.lock")).unwrap(),
            Outcome::Primary(_)
        ));
    }
}
