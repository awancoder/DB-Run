//! Cadangan dingin: seluruh folder data sebuah database dimampatkan menjadi satu berkas zip
//! saat database berhenti. Cara ini sama untuk semua engine dan menjaga data tetap konsisten.

use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};

use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

use super::engine::EngineResult;
use crate::i18n::t;

/// Akhiran nama cadangan yang dibuat otomatis sebelum pemulihan.
const SAFETY_LABEL: &str = "before-restore";

#[derive(Clone, Debug)]
pub struct BackupInfo {
    pub name: String,
    pub size: u64,
    pub modified: SystemTime,
    /// Dibuat dari versi database yang formatnya cocok dengan data yang aktif sekarang.
    pub compatible: bool,
    /// Dibuat otomatis sebelum sebuah pemulihan.
    pub safety: bool,
}

/// Awalan nama berkas untuk satu engine dan satu kunci data: `postgres-18-`.
pub fn file_prefix(engine: &str, data_key: &str) -> String {
    format!("{engine}-{data_key}-")
}

/// Nama cadangan hanya boleh berupa nama berkas zip biasa.
pub fn valid_name(name: &str) -> bool {
    name.len() <= 200
        && name.ends_with(".zip")
        && !name.contains(['/', '\\', ':'])
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

/// Daftar cadangan terbaru lebih dulu. `prefix` menentukan mana yang cocok dengan data aktif;
/// cadangan engine lain tidak ditampilkan.
pub fn list(dir: &Path, engine: &str, prefix: &str) -> Vec<BackupInfo> {
    let engine_prefix = format!("{engine}-");
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut backups: Vec<BackupInfo> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            if !valid_name(&name) || !name.starts_with(&engine_prefix) {
                return None;
            }
            let metadata = entry.metadata().ok().filter(fs::Metadata::is_file)?;
            Some(BackupInfo {
                compatible: name.starts_with(prefix),
                safety: name.contains(&format!("-{SAFETY_LABEL}")),
                size: metadata.len(),
                modified: metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                name,
            })
        })
        .collect();
    backups.sort_by(|a, b| {
        b.modified
            .cmp(&a.modified)
            .then_with(|| b.name.cmp(&a.name))
    });
    backups
}

/// Nama berkas baru: `postgres-18-20261210-114500[-before-restore].zip`.
pub fn new_name(prefix: &str, safety: bool) -> String {
    let stamp = timestamp();
    if safety {
        format!("{prefix}{stamp}-{SAFETY_LABEL}.zip")
    } else {
        format!("{prefix}{stamp}.zip")
    }
}

/// Mampatkan isi `source` ke `destination`. Berkas ditulis sebagai `.part` lalu diganti nama,
/// jadi cadangan yang gagal tidak pernah tampak seperti cadangan utuh.
pub fn create(source: &Path, destination: &Path) -> io::Result<()> {
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut partial = destination.as_os_str().to_owned();
    partial.push(".part");
    let partial = PathBuf::from(partial);

    let result = write_archive(source, &partial).and_then(|()| fs::rename(&partial, destination));
    if result.is_err() {
        let _ = fs::remove_file(&partial);
    }
    result
}

fn write_archive(source: &Path, partial: &Path) -> io::Result<()> {
    let file = fs::File::create(partial)?;
    let mut writer = ZipWriter::new(io::BufWriter::new(file));
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .compression_level(Some(1))
        .large_file(true);

    let mut pending = vec![PathBuf::new()];
    let mut buffer = vec![0u8; 256 * 1024];
    while let Some(relative) = pending.pop() {
        let directory = source.join(&relative);
        let mut names: Vec<_> = fs::read_dir(&directory)?.collect::<Result<_, _>>()?;
        names.sort_by_key(fs::DirEntry::file_name);
        for entry in names {
            let kind = entry.file_type()?;
            let child = relative.join(entry.file_name());
            let name = child.to_string_lossy().replace('\\', "/");
            // Keep Unix permissions: PostgreSQL refuses a data folder that is not private.
            #[cfg(unix)]
            let options = {
                use std::os::unix::fs::PermissionsExt;
                options.unix_permissions(entry.metadata()?.permissions().mode() & 0o7777)
            };
            if kind.is_dir() {
                writer
                    .add_directory(format!("{name}/"), options)
                    .map_err(zip_error)?;
                pending.push(child);
            } else if kind.is_file() {
                writer.start_file(&name, options).map_err(zip_error)?;
                let mut input = fs::File::open(entry.path())?;
                loop {
                    let read = input.read(&mut buffer)?;
                    if read == 0 {
                        break;
                    }
                    writer.write_all(&buffer[..read])?;
                }
            }
        }
    }
    let mut output = writer.finish().map_err(zip_error)?;
    output.flush()?;
    output.get_ref().sync_all()
}

fn zip_error(error: zip::result::ZipError) -> io::Error {
    io::Error::other(error.to_string())
}

/// Ekstrak `archive` ke folder baru `destination`. Entri yang keluar dari folder ditolak.
pub fn extract(archive: &Path, destination: &Path) -> EngineResult<()> {
    let mut archive = ZipArchive::new(io::BufReader::new(fs::File::open(archive)?))?;
    fs::create_dir_all(destination)?;
    // Folder permissions are applied last, so a read-only folder does not block its own contents.
    #[cfg(unix)]
    let mut folder_modes: Vec<(PathBuf, u32)> = Vec::new();
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        let Some(relative) = entry.enclosed_name() else {
            return Err(t("The backup contains an unsafe file path").into());
        };
        let target = destination.join(&relative);
        if entry.is_dir() {
            fs::create_dir_all(&target)?;
            #[cfg(unix)]
            if let Some(mode) = entry.unix_mode() {
                folder_modes.push((target, mode & 0o7777));
            }
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut output = io::BufWriter::new(fs::File::create(&target)?);
        io::copy(&mut entry, &mut output)?;
        output.flush()?;
        #[cfg(unix)]
        if let Some(mode) = entry.unix_mode() {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&target, fs::Permissions::from_mode(mode & 0o7777))?;
        }
    }
    #[cfg(unix)]
    for (folder, mode) in folder_modes.into_iter().rev() {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&folder, fs::Permissions::from_mode(mode))?;
    }
    Ok(())
}

/// Waktu lokal `YYYYMMDD-HHMMSS`.
fn timestamp() -> String {
    let (year, month, day, hour, minute, second) = local_time();
    format!("{year:04}{month:02}{day:02}-{hour:02}{minute:02}{second:02}")
}

#[cfg(windows)]
fn local_time() -> (i32, u32, u32, u32, u32, u32) {
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;
    // SAFETY: GetLocalTime hanya mengisi struktur yang diberikan.
    let time = unsafe {
        let mut time = std::mem::zeroed();
        GetLocalTime(&mut time);
        time
    };
    (
        i32::from(time.wYear),
        u32::from(time.wMonth),
        u32::from(time.wDay),
        u32::from(time.wHour),
        u32::from(time.wMinute),
        u32::from(time.wSecond),
    )
}

#[cfg(not(windows))]
fn local_time() -> (i32, u32, u32, u32, u32, u32) {
    utc_time(SystemTime::now())
}

/// Waktu UTC dari penanda waktu Unix (algoritma tanggal sipil Howard Hinnant).
#[cfg_attr(windows, allow(dead_code))]
fn utc_time(moment: SystemTime) -> (i32, u32, u32, u32, u32, u32) {
    let seconds = moment
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs() as i64);
    let days = seconds.div_euclid(86_400);
    let rest = seconds.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = (year + i64::from(month <= 2)) as i32;
    (
        year,
        month,
        day,
        (rest / 3600) as u32,
        (rest % 3600 / 60) as u32,
        (rest % 60) as u32,
    )
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn names_are_validated_as_plain_zip_files() {
        assert!(valid_name("postgres-18-20261210-114500.zip"));
        assert!(valid_name("redis-8-20261210-114500-before-restore.zip"));
        for bad in [
            "../x.zip",
            "a/b.zip",
            "a\\b.zip",
            "x.txt",
            ".hidden.zip",
            "c:x.zip",
            "a b.zip",
        ] {
            assert!(!valid_name(bad), "{bad}");
        }
    }

    #[test]
    fn utc_conversion_matches_known_dates() {
        let at = |seconds| utc_time(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds));
        assert_eq!(at(0), (1970, 1, 1, 0, 0, 0));
        assert_eq!(at(951_782_400), (2000, 2, 29, 0, 0, 0));
        assert_eq!(at(1_781_000_000), (2026, 6, 9, 10, 13, 20));
    }

    #[cfg(unix)]
    #[test]
    fn a_backup_keeps_unix_permissions() {
        use std::os::unix::fs::PermissionsExt;

        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("data");
        fs::create_dir_all(data.join("store")).unwrap();
        fs::write(data.join("store/PG_VERSION"), "17\n").unwrap();
        fs::set_permissions(data.join("store"), fs::Permissions::from_mode(0o700)).unwrap();
        fs::set_permissions(
            data.join("store/PG_VERSION"),
            fs::Permissions::from_mode(0o600),
        )
        .unwrap();

        let archive = root.path().join("backup.zip");
        create(&data, &archive).unwrap();
        let restored = root.path().join("restored");
        extract(&archive, &restored).unwrap();

        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&restored.join("store")), 0o700);
        assert_eq!(mode(&restored.join("store/PG_VERSION")), 0o600);
    }

    #[test]
    fn a_backup_round_trips_and_is_listed_for_its_engine_only() {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("data");
        fs::create_dir_all(data.join("store/sub")).unwrap();
        fs::write(data.join("store/sub/file.bin"), vec![7u8; 100_000]).unwrap();
        fs::write(data.join(".dbrun-password"), "secret\n").unwrap();
        fs::create_dir_all(data.join("empty")).unwrap();

        let backups = root.path().join("backups");
        let prefix = file_prefix("redis", "8");
        let archive = backups.join(new_name(&prefix, false));
        create(&data, &archive).unwrap();
        assert!(!archive.with_extension("zip.part").exists());
        fs::write(backups.join("postgres-18-20260101-000000.zip"), b"x").unwrap();
        fs::write(backups.join("redis-7-20260101-000000.zip"), b"x").unwrap();
        fs::write(backups.join("notes.txt"), b"x").unwrap();

        let listed = list(&backups, "redis", &prefix);
        assert_eq!(listed.len(), 2);
        let ours = listed
            .iter()
            .find(|item| item.name == archive.file_name().unwrap().to_str().unwrap())
            .unwrap();
        assert!(ours.compatible && !ours.safety && ours.size > 0);
        assert!(listed.iter().any(|item| !item.compatible));

        let restored = root.path().join("restored");
        extract(&archive, &restored).unwrap();
        assert_eq!(
            fs::read(restored.join("store/sub/file.bin")).unwrap(),
            vec![7u8; 100_000]
        );
        assert_eq!(
            fs::read_to_string(restored.join(".dbrun-password")).unwrap(),
            "secret\n"
        );
        assert!(restored.join("empty").is_dir());
    }

    #[test]
    fn extraction_rejects_paths_that_escape_the_folder() {
        let root = tempfile::tempdir().unwrap();
        let archive = root.path().join("evil.zip");
        let mut writer = ZipWriter::new(fs::File::create(&archive).unwrap());
        writer
            .start_file("../escape.txt", SimpleFileOptions::default())
            .unwrap();
        writer.write_all(b"x").unwrap();
        writer.finish().unwrap();

        assert!(extract(&archive, &root.path().join("out")).is_err());
        assert!(!root.path().join("escape.txt").exists());
    }
}
