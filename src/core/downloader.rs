use std::{
    fs::{self, File},
    io::{self, Read},
    path::{Component, Path, PathBuf},
    time::{Duration, Instant},
};

use flate2::read::MultiGzDecoder;
use sha2::{Digest, Sha256};
use tokio::{fs as async_fs, io::AsyncWriteExt, task::spawn_blocking};

use super::engine::{EngineResult, InstallProgress};
use crate::i18n::t;

#[derive(Clone, Copy, Debug)]
pub enum ArchiveFormat {
    Zip,
    Tar,
    TarGz,
    /// Bukan arsip: satu berkas (program atau jar) yang disimpan dengan nama ini.
    File(&'static str),
}

/// Berapa kali satu unduhan dicoba bila jaringan terputus di tengah jalan.
const DOWNLOAD_ATTEMPTS: u32 = 3;
/// Batas total isi arsip setelah diekstrak dan jumlah berkasnya. Paket database resmi jauh di
/// bawah ini; batas ini hanya menahan arsip yang rusak atau berbahaya (zip bomb).
const MAX_EXTRACTED_BYTES: u64 = 16 * 1024 * 1024 * 1024;
const MAX_ENTRIES: u64 = 200_000;
/// Ruang kosong yang diminta, sebagai kelipatan ukuran unduhan (arsip + hasil ekstraksi).
const DISK_FACTOR: u64 = 4;

/// Sisa jatah ekstraksi satu arsip.
struct Budget {
    bytes: u64,
    entries: u64,
}

impl Budget {
    fn new() -> Self {
        Self {
            bytes: MAX_EXTRACTED_BYTES,
            entries: MAX_ENTRIES,
        }
    }

    #[cfg(test)]
    fn with(bytes: u64, entries: u64) -> Self {
        Self { bytes, entries }
    }

    fn entry(&mut self) -> io::Result<()> {
        self.entries = self.entries.checked_sub(1).ok_or_else(too_large)?;
        Ok(())
    }
}

/// Simpan berkas unduhan apa adanya sebagai `name` di dalam `destination`. Di Unix diberi izin
/// jalan, karena program tunggal diunduh tanpa bit eksekusi.
fn store_file(mut archive: File, destination: &Path, name: &str) -> io::Result<()> {
    let path = destination.join(name);
    let mut file = File::create(&path)?;
    io::copy(&mut archive, &mut file)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

fn too_large() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        t("The archive is larger than allowed"),
    )
}

#[derive(Clone)]
pub struct Downloader {
    client: reqwest::Client,
}

impl Downloader {
    pub fn new() -> EngineResult<Self> {
        let client = reqwest::Client::builder()
            .https_only(true)
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(30))
            .build()?;
        Ok(Self { client })
    }

    /// Download and extract an archive into a new directory.
    /// The destination is published only after extraction succeeds. When `sha256` is given
    /// (lowercase hex), the archive is rejected unless its digest matches.
    pub async fn download_and_extract(
        &self,
        url: &str,
        format: ArchiveFormat,
        destination: &Path,
        sha256: Option<&str>,
        progress: &(dyn Fn(InstallProgress) + Send + Sync),
    ) -> EngineResult<()> {
        require_missing(destination)?;
        let parent = destination
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        async_fs::create_dir_all(parent).await?;
        let staging = tempfile::tempdir_in(parent)?;
        let archive_path = staging.path().join("download");

        let mut attempt = 1;
        loop {
            match self
                .download(url, &archive_path, parent, sha256, progress)
                .await
            {
                Ok(()) => break,
                Err(error) if attempt < DOWNLOAD_ATTEMPTS && is_transient(error.as_ref()) => {
                    attempt += 1;
                    let _ = async_fs::remove_file(&archive_path).await;
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
                Err(error) => return Err(error),
            }
        }
        progress(InstallProgress::Preparing);

        let staging = spawn_blocking(move || -> EngineResult<_> {
            let extracted = staging.path().join("extracted");
            fs::create_dir(&extracted)?;
            let archive = File::open(archive_path)?;

            let mut budget = Budget::new();
            match format {
                ArchiveFormat::Zip => extract_zip(archive, &extracted, &mut budget)?,
                ArchiveFormat::Tar => extract_tar(archive, &extracted, &mut budget)?,
                ArchiveFormat::TarGz => {
                    extract_tar(MultiGzDecoder::new(archive), &extracted, &mut budget)?
                }
                ArchiveFormat::File(name) => store_file(archive, &extracted, name)?,
            }

            Ok(staging)
        })
        .await??;

        require_missing(destination)?;
        fs::rename(staging.path().join("extracted"), destination)?;
        Ok(())
    }

    async fn download(
        &self,
        url: &str,
        archive_path: &Path,
        free_space_dir: &Path,
        sha256: Option<&str>,
        progress: &(dyn Fn(InstallProgress) + Send + Sync),
    ) -> EngineResult<()> {
        progress(InstallProgress::Downloading {
            received_bytes: 0,
            total_bytes: None,
        });
        let mut response = self.client.get(url).send().await?.error_for_status()?;
        if response.status() != reqwest::StatusCode::OK {
            return Err(crate::tf!(
                "The download server returned status {status}",
                status = response.status()
            )
            .into());
        }
        let total_bytes = response.content_length();
        if let Some(total) = total_bytes
            && let Some(free) = free_space(free_space_dir)
            && free < total.saturating_mul(DISK_FACTOR)
        {
            return Err(crate::tf!(
                "Not enough free disk space: {needed} MiB needed, {free} MiB available",
                needed = total.saturating_mul(DISK_FACTOR) / (1024 * 1024),
                free = free / (1024 * 1024)
            )
            .into());
        }
        let mut received_bytes = 0;
        let mut last_update = Instant::now();
        let mut hasher = sha256.map(|_| Sha256::new());
        let mut file = async_fs::File::create_new(archive_path).await?;

        if total_bytes.is_some() {
            progress(InstallProgress::Downloading {
                received_bytes,
                total_bytes,
            });
        }

        while let Some(chunk) = response.chunk().await? {
            file.write_all(&chunk).await?;
            if let Some(hasher) = hasher.as_mut() {
                hasher.update(&chunk);
            }
            received_bytes += chunk.len() as u64;
            if last_update.elapsed() >= Duration::from_millis(100) {
                progress(InstallProgress::Downloading {
                    received_bytes,
                    total_bytes,
                });
                last_update = Instant::now();
            }
        }

        file.flush().await?;
        if total_bytes.is_some_and(|total| total != received_bytes) {
            return Err(
                io::Error::new(io::ErrorKind::UnexpectedEof, t("Download is incomplete")).into(),
            );
        }

        if let (Some(hasher), Some(expected)) = (hasher, sha256) {
            check_digest(&hex(&hasher.finalize()), expected)?;
        }

        progress(InstallProgress::Downloading {
            received_bytes,
            total_bytes,
        });
        Ok(())
    }
}

fn check_digest(actual: &str, expected: &str) -> EngineResult<()> {
    if actual.eq_ignore_ascii_case(expected) {
        return Ok(());
    }
    Err(crate::tf!(
        "The downloaded file does not match its expected checksum (SHA-256 {actual}). It was discarded.",
        actual = actual
    )
    .into())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Galat jaringan sementara yang pantas dicoba ulang; ketidakcocokan checksum tidak.
fn is_transient(error: &(dyn std::error::Error + 'static)) -> bool {
    if let Some(error) = error.downcast_ref::<reqwest::Error>() {
        return error.is_timeout() || error.is_connect() || error.is_body() || error.is_request();
    }
    error
        .downcast_ref::<io::Error>()
        .is_some_and(|error| error.kind() == io::ErrorKind::UnexpectedEof)
}

/// Ruang kosong (byte) pada volume yang memuat `path`; `None` bila tidak bisa dibaca.
#[cfg(windows)]
fn free_space(path: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;

    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut available = 0u64;
    // SAFETY: `wide` is NUL-terminated and `available` is a valid out pointer; the other two
    // out parameters are optional and may be null.
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut available,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    (ok != 0).then_some(available)
}

#[cfg(unix)]
fn free_space(path: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;

    let path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut stats = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: `path` is NUL-terminated and `stats` is a valid out pointer.
    if unsafe { libc::statvfs(path.as_ptr(), stats.as_mut_ptr()) } != 0 {
        return None;
    }
    // SAFETY: `statvfs` succeeded, so the structure is initialised.
    let stats = unsafe { stats.assume_init() };
    // The field types differ between platforms (u32 on macOS, u64 on Linux).
    #[allow(clippy::unnecessary_cast)]
    Some((stats.f_bavail as u64).saturating_mul(stats.f_frsize as u64))
}

fn require_missing(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            crate::tf!(
                "The destination folder already exists ({path})",
                path = path.display()
            ),
        )),
    }
}

fn extract_zip(archive: File, destination: &Path, budget: &mut Budget) -> EngineResult<()> {
    let mut archive = zip::ZipArchive::new(archive)?;
    for index in 0..archive.len() {
        budget.entry()?;
        let mut entry = archive.by_index(index)?;
        let Some(path) = entry.enclosed_name() else {
            let name = entry.name()?;
            return Err(invalid_archive_path(Path::new(name.as_ref())).into());
        };
        let target = archive_target(destination, &path)?;
        let mode = entry.unix_mode();

        match mode.map(|mode| mode & 0o170000) {
            None | Some(0 | 0o040000 | 0o100000) => {}
            _ => return Err(unsupported_archive_entry(&path).into()),
        }

        if entry.is_dir() {
            fs::create_dir_all(target)?;
        } else {
            write_entry(&mut entry, &target, mode, budget)?;
        }
    }
    Ok(())
}

fn extract_tar(archive: impl Read, destination: &Path, budget: &mut Budget) -> EngineResult<()> {
    let mut archive = tar::Archive::new(archive);
    for entry in archive.entries()? {
        budget.entry()?;
        let mut entry = entry?;
        let path = entry.path()?;
        let target = archive_target(destination, &path)?;
        let entry_type = entry.header().entry_type();

        // Never write through a link that an earlier entry created.
        #[cfg(unix)]
        ensure_real_parents(destination, &target)?;

        if entry_type.is_dir() {
            fs::create_dir_all(target)?;
        } else if entry_type.is_file() {
            let mode = entry.header().mode()?;
            write_entry(&mut entry, &target, Some(mode), budget)?;
        } else if cfg!(unix) && (entry_type.is_symlink() || entry_type.is_hard_link()) {
            #[cfg(unix)]
            {
                let link = entry
                    .link_name()?
                    .ok_or_else(|| unsupported_archive_entry(&path))?
                    .into_owned();
                create_link(destination, &target, &link, entry_type.is_hard_link())?;
            }
        } else {
            return Err(unsupported_archive_entry(&path).into());
        }
    }

    // Read through the end of the stream so a gzip decoder validates its trailer.
    io::copy(&mut archive.into_inner(), &mut io::sink())?;
    Ok(())
}

/// Refuse to create `target` when a folder on the way to it is a symbolic link.
#[cfg(unix)]
fn ensure_real_parents(destination: &Path, target: &Path) -> io::Result<()> {
    let Some(parent) = target.parent() else {
        return Ok(());
    };
    let Ok(relative) = parent.strip_prefix(destination) else {
        return Err(invalid_archive_path(target));
    };
    let mut current = destination.to_path_buf();
    for component in relative.components() {
        current.push(component);
        match fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(invalid_archive_path(target));
            }
            Ok(_) => {}
            // Parents that do not exist yet are created later, as real folders.
            Err(error) if error.kind() == io::ErrorKind::NotFound => break,
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

/// Create a symbolic or hard link from an archive. A link may only point to something that stays
/// inside the extraction folder, so an archive cannot reach files outside it.
#[cfg(unix)]
fn create_link(destination: &Path, target: &Path, link: &Path, hard: bool) -> io::Result<()> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    if hard {
        // A hard link names a file of the same archive, relative to the archive root.
        let source = archive_target(destination, link)?;
        ensure_real_parents(destination, &source)?;
        if !fs::symlink_metadata(&source)?.file_type().is_file() {
            return Err(unsupported_archive_entry(link));
        }
        return fs::hard_link(source, target);
    }

    // A symbolic link is relative to its own folder; follow `..` without leaving the root.
    let relative = target
        .parent()
        .and_then(|parent| parent.strip_prefix(destination).ok())
        .ok_or_else(|| invalid_archive_path(target))?;
    let mut depth = relative.components().count();
    for component in link.components() {
        match component {
            Component::CurDir => {}
            Component::Normal(_) => depth += 1,
            Component::ParentDir => {
                depth = depth
                    .checked_sub(1)
                    .ok_or_else(|| invalid_archive_path(link))?;
            }
            _ => return Err(invalid_archive_path(link)),
        }
    }
    std::os::unix::fs::symlink(link, target)
}

fn archive_target(destination: &Path, path: &Path) -> io::Result<PathBuf> {
    let mut target = destination.to_path_buf();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::Normal(name) if !cfg!(windows) || valid_windows_name(name) => {
                target.push(name);
            }
            _ => return Err(invalid_archive_path(path)),
        }
    }
    Ok(target)
}

fn valid_windows_name(name: &std::ffi::OsStr) -> bool {
    let name = name.to_string_lossy();
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    let device_number = |prefix| {
        stem.strip_prefix(prefix).is_some_and(|number| {
            matches!(number.as_bytes(), [b'0'..=b'9']) || matches!(number, "¹" | "²" | "³")
        })
    };

    !name.contains(':')
        && !name.ends_with([' ', '.'])
        && !matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        )
        && !device_number("COM")
        && !device_number("LPT")
}

fn write_entry(
    entry: &mut impl Read,
    target: &Path,
    mode: Option<u32>,
    budget: &mut Budget,
) -> io::Result<()> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut file = File::create_new(target)?;
    // Baca satu byte lebih dari sisa jatah supaya kelebihan terdeteksi tanpa menulis tanpa batas.
    let written = io::copy(&mut entry.take(budget.bytes.saturating_add(1)), &mut file)?;
    if written > budget.bytes {
        return Err(too_large());
    }
    budget.bytes -= written;

    #[cfg(unix)]
    if let Some(mode) = mode {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(fs::Permissions::from_mode(mode & 0o777))?;
    }
    #[cfg(not(unix))]
    let _ = mode;

    Ok(())
}

fn invalid_archive_path(path: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        crate::tf!(
            "Invalid file path in archive ({path})",
            path = path.display()
        ),
    )
}

fn unsupported_archive_entry(path: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        crate::tf!(
            "Unsupported file type in archive ({path})",
            path = path.display()
        ),
    )
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    fn zip_with(files: &[(&str, &[u8])]) -> tempfile::NamedTempFile {
        let file = tempfile::NamedTempFile::new().unwrap();
        let mut writer = zip::ZipWriter::new(file.reopen().unwrap());
        for (name, data) in files {
            writer
                .start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            writer.write_all(data).unwrap();
        }
        writer.finish().unwrap();
        file
    }

    #[test]
    fn sha256_of_known_input_matches_and_mismatch_is_refused() {
        let digest = hex(&Sha256::digest(b"abc"));
        assert_eq!(
            digest,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert!(check_digest(&digest, &digest.to_uppercase()).is_ok());
        let error = check_digest(&digest, &"0".repeat(64))
            .unwrap_err()
            .to_string();
        assert!(error.contains(&digest), "{error}");
    }

    #[test]
    fn extraction_stays_within_the_budget() {
        let archive = zip_with(&[("a/one.txt", b"12345"), ("two.txt", b"67890")]);
        let out = tempfile::tempdir().unwrap();
        extract_zip(
            archive.reopen().unwrap(),
            out.path(),
            &mut Budget::with(10, 10),
        )
        .unwrap();
        assert_eq!(fs::read(out.path().join("a/one.txt")).unwrap(), b"12345");

        let too_big = tempfile::tempdir().unwrap();
        let error = extract_zip(
            archive.reopen().unwrap(),
            too_big.path(),
            &mut Budget::with(9, 10),
        );
        assert!(error.is_err());

        let too_many = tempfile::tempdir().unwrap();
        let error = extract_zip(
            archive.reopen().unwrap(),
            too_many.path(),
            &mut Budget::with(100, 1),
        );
        assert!(error.is_err());
    }

    #[cfg(unix)]
    fn tar_with(build: impl FnOnce(&mut tar::Builder<Vec<u8>>)) -> Vec<u8> {
        let mut builder = tar::Builder::new(Vec::new());
        build(&mut builder);
        builder.into_inner().unwrap()
    }

    #[cfg(unix)]
    fn add(builder: &mut tar::Builder<Vec<u8>>, kind: tar::EntryType, path: &str, link: &str) {
        let mut header = tar::Header::new_gnu();
        header.set_entry_type(kind);
        header.set_size(if kind == tar::EntryType::Regular {
            3
        } else {
            0
        });
        header.set_mode(0o755);
        header.set_cksum();
        if link.is_empty() {
            builder.append_data(&mut header, path, &b"abc"[..]).unwrap();
        } else {
            builder.append_link(&mut header, path, link).unwrap();
        }
    }

    #[cfg(unix)]
    #[test]
    fn tar_links_that_stay_inside_are_extracted() {
        let bytes = tar_with(|builder| {
            add(builder, tar::EntryType::Regular, "pkg/lib/libx.so.1", "");
            add(
                builder,
                tar::EntryType::Symlink,
                "pkg/lib/libx.so",
                "libx.so.1",
            );
            add(
                builder,
                tar::EntryType::Symlink,
                "pkg/bin/tool",
                "../lib/libx.so.1",
            );
            add(
                builder,
                tar::EntryType::Link,
                "pkg/lib/copy",
                "pkg/lib/libx.so.1",
            );
        });
        let out = tempfile::tempdir().unwrap();
        extract_tar(&bytes[..], out.path(), &mut Budget::new()).unwrap();
        assert_eq!(
            fs::read(out.path().join("pkg/lib/libx.so")).unwrap(),
            b"abc"
        );
        assert_eq!(fs::read(out.path().join("pkg/bin/tool")).unwrap(), b"abc");
        assert_eq!(fs::read(out.path().join("pkg/lib/copy")).unwrap(), b"abc");
    }

    #[cfg(unix)]
    #[test]
    fn tar_links_that_escape_are_refused() {
        for (kind, path, link) in [
            (tar::EntryType::Symlink, "pkg/evil", "../../outside"),
            (tar::EntryType::Symlink, "pkg/evil", "/etc/passwd"),
            (tar::EntryType::Link, "pkg/evil", "../outside"),
            (tar::EntryType::Link, "pkg/evil", "/etc/passwd"),
        ] {
            let bytes = tar_with(|builder| add(builder, kind, path, link));
            let out = tempfile::tempdir().unwrap();
            assert!(
                extract_tar(&bytes[..], out.path(), &mut Budget::new()).is_err(),
                "{kind:?} {link}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn tar_cannot_write_through_a_link() {
        let bytes = tar_with(|builder| {
            add(builder, tar::EntryType::Symlink, "pkg/up", "..");
            add(builder, tar::EntryType::Regular, "pkg/up/escaped.txt", "");
        });
        let out = tempfile::tempdir().unwrap();
        assert!(extract_tar(&bytes[..], out.path(), &mut Budget::new()).is_err());
        assert!(!out.path().join("escaped.txt").exists());
    }

    #[test]
    fn free_space_of_an_existing_folder_is_known() {
        let dir = tempfile::tempdir().unwrap();
        assert!(free_space(dir.path()).is_some_and(|bytes| bytes > 0));
    }
}
