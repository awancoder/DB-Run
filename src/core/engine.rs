use std::{
    error::Error, ffi::OsStr, io, net::Ipv4Addr, num::NonZeroU16, path::PathBuf, process::Stdio,
};

use async_trait::async_trait;
use tokio::process::{Child, Command};

use super::browse::{BrowseFeatures, BrowseObject, Container, Grid, RowRequest};
use super::config::{EngineId, InstanceConfig};
use super::config_edit::{Field, Syntax};

pub type EngineResult<T> = Result<T, Box<dyn Error + Send + Sync>>;

/// Tingkat kematangan sebuah rilis di katalog.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Channel {
    Stable,
    /// Rilis dengan dukungan jangka panjang.
    Lts,
    /// Kandidat rilis. Belum dianjurkan untuk data penting.
    Candidate,
}

/// Satu versi yang dapat dipasang dari katalog sebuah engine.
#[derive(Clone, Copy, Debug)]
pub struct Release {
    pub version: &'static str,
    pub channel: Channel,
    /// Perkiraan ukuran unduhan dalam MiB, hanya untuk ditampilkan.
    pub size_mib: u32,
    /// SHA-256 (lowercase hex) of this platform's archive. A download that does not match is refused.
    pub sha256: &'static str,
}

/// The versions an engine offers on each platform. An empty list means the engine has no package
/// for that platform.
#[derive(Clone, Copy, Debug)]
pub struct Catalog {
    pub windows_x64: &'static [Release],
    pub linux_x64: &'static [Release],
    pub linux_arm64: &'static [Release],
    pub macos_arm64: &'static [Release],
    pub macos_x64: &'static [Release],
}

impl Catalog {
    /// The list for the platform this build runs on.
    pub const fn current(&self) -> &'static [Release] {
        use super::platform::Platform;
        match super::platform::CURRENT {
            Some(Platform::WindowsX64) => self.windows_x64,
            Some(Platform::LinuxX64) => self.linux_x64,
            Some(Platform::LinuxArm64) => self.linux_arm64,
            Some(Platform::MacosArm64) => self.macos_arm64,
            Some(Platform::MacosX64) => self.macos_x64,
            None => &[],
        }
    }

    pub fn all(&self) -> [&'static [Release]; 5] {
        [
            self.windows_x64,
            self.linux_x64,
            self.linux_arm64,
            self.macos_arm64,
            self.macos_x64,
        ]
    }
}

impl Release {
    pub const fn new(
        version: &'static str,
        channel: Channel,
        size_mib: u32,
        sha256: &'static str,
    ) -> Self {
        Self {
            version,
            channel,
            size_mib,
            sha256,
        }
    }
}

/// Rilis stabil terbaru. Katalog selalu diurutkan dari yang terbaru.
pub fn latest_stable(releases: &[Release]) -> Option<&Release> {
    releases
        .iter()
        .find(|release| release.channel != Channel::Candidate)
}

/// Bagian pertama versi: `18.7` menjadi `18`.
pub fn major(version: &str) -> String {
    version.split('.').next().unwrap_or(version).to_owned()
}

/// Dua bagian pertama versi: `8.0.40` menjadi `8.0`.
pub fn major_minor(version: &str) -> String {
    version.split('.').take(2).collect::<Vec<_>>().join(".")
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InstallProgress {
    Downloading {
        received_bytes: u64,
        total_bytes: Option<u64>,
    },
    Preparing,
    Ready,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EngineStatus {
    Stopped,
    Running { pid: u32 },
}

#[derive(Clone)]
pub struct ConnectionInfo {
    pub host: Ipv4Addr,
    pub port: NonZeroU16,
    pub username: Option<String>,
    pub password: Option<String>,
    pub connection_string: String,
    /// URL untuk klien berbasis JDBC (DBeaver dan sejenisnya). Kredensial tidak disertakan.
    pub jdbc_url: Option<String>,
}

/// Berkas log tambahan di luar keluaran langsung server (mis. slow query log).
#[derive(Clone, Debug)]
pub struct LogFile {
    /// Teks Inggris sebagai kunci terjemahan.
    pub label: &'static str,
    pub path: PathBuf,
}

/// Fitur administrasi yang tersedia lewat klien bawaan sebuah engine.
#[derive(Clone, Copy, Debug, Default)]
pub struct AdminFeatures {
    pub databases: bool,
    pub password: bool,
    pub extensions: bool,
}

#[derive(Clone, Debug)]
pub struct DatabaseEntry {
    pub name: String,
    pub size_bytes: Option<u64>,
    /// Database sistem tidak boleh dihapus.
    pub system: bool,
}

#[derive(Clone, Debug)]
pub struct Extension {
    pub name: String,
    pub version: String,
    pub installed: bool,
    pub comment: String,
}

/// Nama database/ekstensi yang aman dipakai di SQL tanpa escape.
pub fn valid_identifier(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 63
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

fn unsupported<T>() -> EngineResult<T> {
    Err(crate::i18n::t("This database does not support this action").into())
}

#[async_trait]
pub trait DbEngine: Send + Sync {
    fn id(&self) -> EngineId;
    fn default_port(&self) -> NonZeroU16;

    /// Versi yang dapat dipasang, diurutkan dari yang terbaru.
    fn releases(&self) -> &'static [Release];

    /// Kunci folder data untuk sebuah versi. Versi dengan kunci sama berbagi data,
    /// jadi kunci harus berubah di setiap batas kompatibilitas format data.
    fn data_key(&self, version: &str) -> String;

    /// Install the server binaries of `release` in `config.binary_dir`.
    /// A retry after initialization fails should reuse any complete binary installation.
    /// The caller reports `Ready` after both installation and initialization succeed.
    async fn install(
        &self,
        config: &InstanceConfig,
        release: &Release,
        progress: &(dyn Fn(InstallProgress) + Send + Sync),
    ) -> EngineResult<()>;

    /// Initialize `config.data_dir`, preserving data from previous runs.
    async fn init(&self, config: &InstanceConfig) -> EngineResult<()>;

    /// Start the server in the foreground on loopback, piping stdout and stderr to the caller.
    async fn start(&self, config: &InstanceConfig) -> EngineResult<Child>;

    /// How long a graceful stop may take before the caller forces the process to end.
    fn shutdown_timeout(&self) -> std::time::Duration {
        std::time::Duration::from_secs(5)
    }

    /// Request graceful termination. The caller owns the timeout and force-kill fallback.
    /// Any helper command started here must be cleaned up if the stop future is cancelled.
    async fn stop(&self, config: &InstanceConfig, pid: u32) -> EngineResult<()>;

    /// Report process liveness. A running process may still be opening its port.
    fn status(&self, child: Option<&mut Child>) -> io::Result<EngineStatus> {
        let Some(child) = child else {
            return Ok(EngineStatus::Stopped);
        };

        if child.try_wait()?.is_some() {
            return Ok(EngineStatus::Stopped);
        }

        Ok(child
            .id()
            .map_or(EngineStatus::Stopped, |pid| EngineStatus::Running { pid }))
    }

    fn connection_info(&self, config: &InstanceConfig) -> EngineResult<ConnectionInfo>;

    /// Apakah engine ini punya berkas konfigurasi yang bisa diedit; bila tidak, UI tidak
    /// menampilkan editornya sama sekali.
    fn has_config_file(&self) -> bool {
        true
    }

    /// Berkas konfigurasi yang boleh diedit pengguna. `None` jika engine tidak punya.
    fn config_file(&self, _config: &InstanceConfig) -> Option<PathBuf> {
        None
    }

    /// Isi bawaan berkas konfigurasi: dipakai saat berkas belum ada dan saat "reset ke bawaan".
    async fn default_config(&self, _config: &InstanceConfig) -> EngineResult<String> {
        Err(crate::i18n::t("This database has no editable configuration file").into())
    }

    /// Catatan singkat untuk editor konfigurasi (teks Inggris sebagai kunci terjemahan).
    fn config_hint(&self) -> Option<&'static str> {
        None
    }

    /// Cara berkas konfigurasi menulis pengaturan; `None` bila formulir tidak tersedia.
    fn config_syntax(&self) -> Option<Syntax> {
        None
    }

    /// Pengaturan yang sering diubah, untuk formulir "Pengaturan umum".
    fn config_fields(&self) -> &'static [Field] {
        &[]
    }

    /// Berkas log selain keluaran langsung server.
    fn log_files(&self, _config: &InstanceConfig) -> Vec<LogFile> {
        Vec::new()
    }

    fn admin_features(&self) -> AdminFeatures {
        AdminFeatures::default()
    }

    async fn list_databases(&self, _config: &InstanceConfig) -> EngineResult<Vec<DatabaseEntry>> {
        unsupported()
    }

    async fn create_database(&self, _config: &InstanceConfig, _name: &str) -> EngineResult<()> {
        unsupported()
    }

    async fn drop_database(&self, _config: &InstanceConfig, _name: &str) -> EngineResult<()> {
        unsupported()
    }

    /// Ganti kata sandi administrator dan simpan juga untuk DB Run. `running` menyatakan apakah
    /// server sedang hidup; bila tidak, hanya berkas yang diubah.
    async fn set_password(
        &self,
        _config: &InstanceConfig,
        _password: &str,
        _running: bool,
    ) -> EngineResult<()> {
        unsupported()
    }

    async fn list_extensions(
        &self,
        _config: &InstanceConfig,
        _database: &str,
    ) -> EngineResult<Vec<Extension>> {
        unsupported()
    }

    async fn set_extension(
        &self,
        _config: &InstanceConfig,
        _database: &str,
        _name: &str,
        _enabled: bool,
    ) -> EngineResult<()> {
        unsupported()
    }

    /// Perintah klien siap salin, misalnya `psql "postgresql://…"`.
    fn client_command(&self, _config: &InstanceConfig) -> Option<String> {
        None
    }

    /// Variabel lingkungan untuk terminal yang dibuka dari DB Run, supaya klien tidak meminta
    /// kata sandi. `PATH` ditambahkan oleh pemanggil dari `bin_dirs`.
    fn client_environment(&self, _config: &InstanceConfig) -> EngineResult<Vec<(String, String)>> {
        Ok(Vec::new())
    }

    /// Folder (relatif terhadap `binary_dir`) yang berisi klien baris perintah. Kosong bila tidak ada.
    fn bin_dir(&self) -> Option<&'static str> {
        None
    }

    /// Alamat dasbor web bawaan server, bila ada.
    fn web_url(&self, _config: &InstanceConfig) -> Option<String> {
        None
    }

    // ---- Klien data bawaan (jelajah isi database) -----------------------------------------
    //
    // Semua metode ini hanya dipanggil saat server berjalan. `container` adalah nama database
    // (SQL) atau indeks db (Redis); kosong untuk engine tanpa container.

    /// `None` bila engine ini tidak punya klien data.
    fn browse_features(&self) -> Option<BrowseFeatures> {
        None
    }

    async fn browse_containers(&self, _config: &InstanceConfig) -> EngineResult<Vec<Container>> {
        unsupported()
    }

    /// Objek di dalam container. `search` menyaring nama (SQL: bagian nama; Redis: pola SCAN).
    /// Hasil dibatasi `MAX_GRID_ROWS` objek.
    async fn browse_objects(
        &self,
        _config: &InstanceConfig,
        _container: &str,
        _search: &str,
    ) -> EngineResult<Vec<BrowseObject>> {
        unsupported()
    }

    /// Satu halaman isi sebuah objek.
    async fn browse_rows(
        &self,
        _config: &InstanceConfig,
        _container: &str,
        _object: &BrowseObject,
        _request: &RowRequest,
    ) -> EngineResult<Grid> {
        unsupported()
    }

    /// Struktur objek: kolom/tipe/indeks (SQL), tipe dan TTL (Redis), konfigurasi (Qdrant).
    async fn browse_structure(
        &self,
        _config: &InstanceConfig,
        _container: &str,
        _object: &BrowseObject,
    ) -> EngineResult<Grid> {
        unsupported()
    }

    /// Jalankan teks konsol (SQL atau perintah Redis). Hasil dipotong di `MAX_GRID_ROWS` baris.
    async fn run_console(
        &self,
        _config: &InstanceConfig,
        _container: &str,
        _input: &str,
    ) -> EngineResult<Grid> {
        unsupported()
    }

    /// Seperti `run_console`, tetapi hanya menerima perintah baca dan menolak sisanya. Dipakai
    /// klien luar (server MCP) yang tidak diizinkan mengubah data. Penolakan tidak boleh
    /// bergantung pada satu pemeriksaan teks saja bila server menyediakan mode baca-saja.
    async fn run_console_read_only(
        &self,
        _config: &InstanceConfig,
        _container: &str,
        _input: &str,
    ) -> EngineResult<Grid> {
        unsupported()
    }
}

/// Build a command for a server binary or its administrative tools.
pub fn engine_command(program: impl AsRef<OsStr>) -> Command {
    let mut command = Command::new(program);
    command.stdin(Stdio::null());

    #[cfg(windows)]
    command.creation_flags(0x08000000); // CREATE_NO_WINDOW

    command
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_keys_follow_compatibility_boundaries() {
        assert_eq!(major("18.7"), "18");
        assert_eq!(major_minor("8.0.40"), "8.0");
        assert_eq!(major_minor("1.20.3"), "1.20");
        assert_eq!(major_minor("19"), "19");
    }

    #[test]
    fn latest_stable_skips_candidates() {
        let releases = [
            Release::new("13.2.1", Channel::Candidate, 1, ""),
            Release::new("13.1.2", Channel::Stable, 1, ""),
        ];
        assert_eq!(latest_stable(&releases).unwrap().version, "13.1.2");
        assert!(latest_stable(&releases[..1]).is_none());
    }
}
