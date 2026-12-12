use std::{
    fmt::Write,
    fs, io,
    net::Ipv4Addr,
    path::{Path, PathBuf},
};

use crate::core::{
    config::InstanceConfig,
    downloader::{ArchiveFormat, Downloader},
    engine::{ConnectionInfo, EngineResult, InstallProgress},
};
use crate::i18n::t;

const CREDENTIAL_FILE: &str = ".dbrun-password";

/// Tulis `content` hanya jika berkasnya belum ada, supaya perubahan pengguna tidak tertimpa.
pub async fn write_if_missing(path: &Path, content: &str) -> io::Result<()> {
    if tokio::fs::try_exists(path).await? {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    tokio::fs::write(path, content).await
}

pub fn require_supported() -> io::Result<()> {
    if crate::core::platform::CURRENT.is_some() {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            t("The portable package for this engine is not available for this computer"),
        ))
    }
}

/// Fail early with a clear message when the C library is older than a package was built for.
/// Only Linux with glibc can be too old; other systems always pass.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
pub fn require_glibc(major: u32, minor: u32) -> EngineResult<()> {
    // SAFETY: `gnu_get_libc_version` returns a pointer to a static NUL-terminated string.
    let found = unsafe { std::ffi::CStr::from_ptr(libc::gnu_get_libc_version()) }
        .to_string_lossy()
        .into_owned();
    let mut parts = found
        .split('.')
        .map(|part| part.parse::<u32>().unwrap_or(0));
    let have = (parts.next().unwrap_or(0), parts.next().unwrap_or(0));
    if have < (major, minor) {
        return Err(crate::tf!(
            "This database needs glibc {needed} or newer (for example Debian 12 or Ubuntu 24.04). This computer has glibc {found}.",
            needed = format!("{major}.{minor}"),
            found = found
        )
        .into());
    }
    Ok(())
}

#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
pub fn require_glibc(_major: u32, _minor: u32) -> EngineResult<()> {
    Ok(())
}

pub async fn install(
    destination: &Path,
    url: &str,
    format: ArchiveFormat,
    sha256: Option<&str>,
    required_files: &[&str],
    progress: &(dyn Fn(InstallProgress) + Send + Sync),
) -> EngineResult<()> {
    if has_files(destination, required_files) {
        return Ok(());
    }

    let parent = parent_dir(destination);
    fs::create_dir_all(parent)?;
    let staging = tempfile::tempdir_in(parent)?;
    let extracted = staging.path().join("release");
    Downloader::new()?
        .download_and_extract(url, format, &extracted, sha256, progress)
        .await?;

    let package = if has_files(&extracted, required_files) {
        extracted
    } else {
        let mut matching = None;
        for entry in fs::read_dir(extracted)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() && has_files(&entry.path(), required_files) {
                if matching.is_some() {
                    return Err(
                        t("The archive contains more than one matching binary folder").into(),
                    );
                }
                matching = Some(entry.path());
            }
        }
        matching.ok_or_else(|| {
            crate::tf!(
                "Incomplete binaries in the archive ({files})",
                files = required_files.join(", ")
            )
        })?
    };

    if let Err(error) = fs::rename(package, destination)
        && !has_files(destination, required_files)
    {
        return Err(error.into());
    }
    Ok(())
}

fn has_files(directory: &Path, files: &[&str]) -> bool {
    files.iter().all(|file| directory.join(file).is_file())
}

fn parent_dir(path: &Path) -> &Path {
    path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
}

pub struct NewInstance {
    _staging: tempfile::TempDir,
    root: PathBuf,
    pub password: String,
}

impl NewInstance {
    /// Stage a fresh data directory on the same volume. Leave existing data in place.
    pub fn prepare(destination: &Path, initialized_file: &str) -> EngineResult<Option<Self>> {
        if destination.join(initialized_file).is_file() {
            read_password(destination)?;
            return Ok(None);
        }
        if destination.try_exists()? {
            return Err(crate::tf!(
                "The data folder already exists and is incomplete ({path})",
                path = destination.display()
            )
            .into());
        }

        let parent = parent_dir(destination);
        fs::create_dir_all(parent)?;
        let staging = tempfile::tempdir_in(parent)?;
        let root = staging.path().join("instance");
        fs::create_dir(&root)?;

        let mut random = [0u8; 24];
        getrandom::fill(&mut random).map_err(|error| io::Error::other(error.to_string()))?;
        let mut password = String::with_capacity(random.len() * 2);
        for byte in random {
            write!(password, "{byte:02x}")?;
        }
        write_private(&root.join(CREDENTIAL_FILE), &format!("{password}\n"))?;
        Ok(Some(Self {
            _staging: staging,
            root,
            password,
        }))
    }

    pub fn data_path(&self) -> PathBuf {
        self.root.join("store")
    }

    pub fn password_path(&self) -> PathBuf {
        self.root.join(CREDENTIAL_FILE)
    }

    pub fn commit(self, destination: &Path, initialized_file: &str) -> EngineResult<()> {
        if !self.root.join(initialized_file).is_file() {
            return Err(t("Database initialization did not produce the required data").into());
        }
        fs::rename(&self.root, destination)?;
        Ok(())
    }
}

/// Kata sandi yang boleh dipakai: huruf, angka, dan `. _ ~ -` (aman di URI tanpa di-encode,
/// di baris perintah, dan di berkas konfigurasi).
pub fn password_problem(password: &str) -> Option<&'static str> {
    if !(6..=64).contains(&password.len()) {
        return Some(t("The password must be 6 to 64 characters long"));
    }
    if !password
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'~' | b'-'))
    {
        return Some(t("Use only letters, digits and . _ ~ - in the password"));
    }
    None
}

pub fn read_password(data_dir: &Path) -> EngineResult<String> {
    let path = data_dir.join(CREDENTIAL_FILE);
    let contents = fs::read_to_string(&path).map_err(|error| {
        crate::tf!(
            "Could not read the database credentials at {path} ({error})",
            path = path.display(),
            error = error
        )
    })?;
    let password = contents.trim();
    if password_problem(password).is_some() {
        return Err(t("The local database credentials are invalid").into());
    }
    Ok(password.to_owned())
}

/// Kata sandi acak (48 karakter heksadesimal) untuk server yang butuh rahasia sejak start pertama.
/// Dibuat sekali dan disimpan di folder data; pemanggilan berikutnya membaca yang sudah ada.
pub fn ensure_password(data_dir: &Path) -> EngineResult<String> {
    if data_dir.join(CREDENTIAL_FILE).is_file() {
        return read_password(data_dir);
    }
    fs::create_dir_all(data_dir)?;
    let mut random = [0u8; 24];
    getrandom::fill(&mut random).map_err(|error| io::Error::other(error.to_string()))?;
    let mut password = String::with_capacity(random.len() * 2);
    for byte in random {
        write!(password, "{byte:02x}")?;
    }
    write_password(data_dir, &password)?;
    Ok(password)
}

/// Simpan kata sandi baru yang dipakai DB Run untuk menghubungi dan menghentikan database.
pub fn write_password(data_dir: &Path, password: &str) -> EngineResult<()> {
    if let Some(problem) = password_problem(password) {
        return Err(problem.into());
    }
    let path = data_dir.join(CREDENTIAL_FILE);
    let temporary = data_dir.join(format!("{CREDENTIAL_FILE}.tmp"));
    write_private(&temporary, &format!("{password}\n"))?;
    fs::rename(&temporary, &path)?;
    Ok(())
}

/// Tulis berkas rahasia. Di Unix hanya pemiliknya yang boleh membaca (0600); di Windows berkas
/// di profil pengguna sudah dibatasi ACL-nya ke pemilik.
fn write_private(path: &Path, contents: &str) -> io::Result<()> {
    use std::io::Write as _;

    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    options.open(path)?.write_all(contents.as_bytes())
}

/// Tambahkan URL JDBC, mis. `jdbc:mariadb://127.0.0.1:3306/`.
pub fn with_jdbc(mut info: ConnectionInfo, subprotocol: &str, database: &str) -> ConnectionInfo {
    info.jdbc_url = Some(format!(
        "jdbc:{subprotocol}://{}:{}{database}",
        info.host, info.port
    ));
    info
}

pub fn connection(
    config: &InstanceConfig,
    scheme: &str,
    credentials: Option<(&str, String)>,
    database: &str,
) -> ConnectionInfo {
    let host = Ipv4Addr::LOCALHOST;
    let port = config.port;
    let (username, password, authority) = match credentials {
        Some((user, password)) => {
            let authority = format!("{user}:{password}@{host}:{port}");
            (Some(user.to_owned()), Some(password), authority)
        }
        None => (None, None, format!("{host}:{port}")),
    };
    ConnectionInfo {
        host,
        port,
        username,
        password,
        connection_string: format!("{scheme}://{authority}{database}"),
        jdbc_url: None,
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU16;

    use super::*;

    #[test]
    fn jdbc_url_has_no_credentials_and_follows_the_port() {
        let config = InstanceConfig {
            port: NonZeroU16::new(3308).unwrap(),
            binary_dir: PathBuf::new(),
            data_dir: PathBuf::new(),
        };
        let info = connection(&config, "mysql", Some(("root", "secret".into())), "/");
        assert!(info.jdbc_url.is_none());

        let info = with_jdbc(info, "mariadb", "/");
        assert_eq!(
            info.jdbc_url.as_deref(),
            Some("jdbc:mariadb://127.0.0.1:3308/")
        );
        assert_eq!(
            info.connection_string,
            "mysql://root:secret@127.0.0.1:3308/"
        );
    }
}
