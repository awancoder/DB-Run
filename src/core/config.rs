use crate::i18n::Language;
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write},
    num::NonZeroU16,
    path::{Path, PathBuf},
};

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum EngineId {
    ClickHouse,
    Dolt,
    Dragonfly,
    Elasticsearch,
    H2,
    Hsqldb,
    InfluxDb,
    MariaDb,
    Meilisearch,
    MongoDb,
    MySql,
    Nats,
    Neo4j,
    Postgres,
    Qdrant,
    Redis,
    Rqlite,
    SurrealDb,
    Typesense,
    VictoriaMetrics,
    Weaviate,
}

impl EngineId {
    /// Urut abjad menurut nama tampilan (A-Z); daftar di UI, tray, dan MCP mengikuti urutan ini.
    pub const ALL: [Self; 21] = [
        Self::ClickHouse,
        Self::Dolt,
        Self::Dragonfly,
        Self::Elasticsearch,
        Self::H2,
        Self::Hsqldb,
        Self::InfluxDb,
        Self::MariaDb,
        Self::Meilisearch,
        Self::MongoDb,
        Self::MySql,
        Self::Nats,
        Self::Neo4j,
        Self::Postgres,
        Self::Qdrant,
        Self::Redis,
        Self::Rqlite,
        Self::SurrealDb,
        Self::Typesense,
        Self::VictoriaMetrics,
        Self::Weaviate,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Qdrant => "qdrant",
            Self::Postgres => "postgres",
            Self::MariaDb => "mariadb",
            Self::MongoDb => "mongodb",
            Self::MySql => "mysql",
            Self::Redis => "redis",
            Self::Elasticsearch => "elasticsearch",
            Self::ClickHouse => "clickhouse",
            Self::Dolt => "dolt",
            Self::Dragonfly => "dragonfly",
            Self::H2 => "h2",
            Self::Hsqldb => "hsqldb",
            Self::InfluxDb => "influxdb",
            Self::Meilisearch => "meilisearch",
            Self::Nats => "nats",
            Self::Neo4j => "neo4j",
            Self::Rqlite => "rqlite",
            Self::SurrealDb => "surrealdb",
            Self::Typesense => "typesense",
            Self::VictoriaMetrics => "victoriametrics",
            Self::Weaviate => "weaviate",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Qdrant => "Qdrant",
            Self::Postgres => "PostgreSQL",
            Self::MariaDb => "MariaDB",
            Self::MongoDb => "MongoDB",
            Self::MySql => "MySQL",
            Self::Redis => "Redis",
            Self::Elasticsearch => "Elasticsearch",
            Self::ClickHouse => "ClickHouse",
            Self::Dolt => "Dolt",
            Self::Dragonfly => "DragonflyDB",
            Self::H2 => "H2",
            Self::Hsqldb => "HSQLDB",
            Self::InfluxDb => "InfluxDB",
            Self::Meilisearch => "Meilisearch",
            Self::Nats => "NATS",
            Self::Neo4j => "Neo4j",
            Self::Rqlite => "rqlite",
            Self::SurrealDb => "SurrealDB",
            Self::Typesense => "Typesense",
            Self::VictoriaMetrics => "VictoriaMetrics",
            Self::Weaviate => "Weaviate",
        }
    }

    /// Versi yang dipasang oleh DB Run sebelum pemilihan versi tersedia.
    /// Dipakai untuk memigrasikan konfigurasi lama, jadi jangan diubah.
    pub(crate) fn legacy_version(self) -> &'static str {
        match self {
            Self::Qdrant => "1.20.3",
            Self::Postgres => "18.7",
            Self::MariaDb => "11.8.10",
            Self::MongoDb => "8.0.40",
            Self::MySql => "8.4.13",
            Self::Redis => "8.12.2",
            Self::Elasticsearch => "9.6.0",
            Self::ClickHouse => "26.9.53.10",
            Self::Dolt => "2.8.2",
            Self::Dragonfly => "2.2.0",
            Self::H2 => "2.5.252",
            Self::Hsqldb => "2.7.4",
            Self::InfluxDb => "2.7.11",
            Self::Meilisearch => "1.60.1",
            Self::Nats => "2.15.3",
            Self::Neo4j => "2026.11.0",
            Self::Rqlite => "10.10.0",
            Self::SurrealDb => "4.0.2",
            Self::Typesense => "30.2",
            Self::VictoriaMetrics => "1.158.0",
            Self::Weaviate => "1.41.3",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemePreference {
    #[default]
    Dark,
    Light,
}

/// Lokasi binary dan data milik satu versi yang terpasang.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct VersionEntry {
    pub binary_dir: PathBuf,
    pub data_dir: PathBuf,
}

/// Yang dilihat engine: port ditambah folder binary dan data versi yang dipilih.
#[derive(Clone, Debug)]
pub struct InstanceConfig {
    pub port: NonZeroU16,
    pub binary_dir: PathBuf,
    pub data_dir: PathBuf,
}

/// Pengaturan satu engine. Banyak versi dapat terpasang, tetapi hanya `active` yang dijalankan.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct DatabaseConfig {
    pub port: NonZeroU16,
    #[serde(default)]
    pub auto_start: bool,
    #[serde(default)]
    pub active: String,
    #[serde(default)]
    pub versions: BTreeMap<String, VersionEntry>,
    // Konfigurasi lama menyimpan satu pasang folder per engine. Hanya dibaca untuk migrasi.
    #[serde(default, skip_serializing)]
    binary_dir: Option<PathBuf>,
    #[serde(default, skip_serializing)]
    data_dir: Option<PathBuf>,
}

impl DatabaseConfig {
    pub fn new(port: NonZeroU16, version: &str, entry: VersionEntry) -> Self {
        Self {
            port,
            auto_start: false,
            active: version.to_owned(),
            versions: BTreeMap::from([(version.to_owned(), entry)]),
            binary_dir: None,
            data_dir: None,
        }
    }

    pub fn is_installed(&self, version: &str) -> bool {
        self.versions.contains_key(version)
    }

    pub fn instance_of(&self, version: &str) -> Option<InstanceConfig> {
        let entry = self.versions.get(version)?;
        Some(InstanceConfig {
            port: self.port,
            binary_dir: entry.binary_dir.clone(),
            data_dir: entry.data_dir.clone(),
        })
    }

    pub fn instance(&self) -> InstanceConfig {
        self.instance_of(&self.active)
            .expect("active version is installed")
    }

    fn migrate(&mut self, id: EngineId) -> io::Result<()> {
        if self.versions.is_empty() {
            let (Some(binary_dir), Some(data_dir)) = (self.binary_dir.take(), self.data_dir.take())
            else {
                return Err(invalid(crate::tf!(
                    "The {engine} configuration has no installed version",
                    engine = id.display_name()
                )));
            };
            let version = id.legacy_version();
            self.versions.insert(
                version.to_owned(),
                VersionEntry {
                    binary_dir,
                    data_dir,
                },
            );
            self.active = version.to_owned();
        }
        self.binary_dir = None;
        self.data_dir = None;
        if !self.versions.contains_key(&self.active) {
            return Err(invalid(crate::tf!(
                "Active version {engine} {version} is not in the list of installed versions",
                engine = id.display_name(),
                version = self.active
            )));
        }
        Ok(())
    }
}

fn invalid(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

/// Port bawaan server MCP.
pub const DEFAULT_MCP_PORT: u16 = 7400;

/// Server MCP bawaan: memberi agen AI (Claude Code, Cursor, ...) akses ke database lokal lewat
/// HTTP di `127.0.0.1`. Mati secara bawaan dan hanya baca sampai pengguna mengizinkan tulis.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct McpConfig {
    pub enabled: bool,
    pub port: u16,
    /// Token rahasia yang harus dikirim klien (`Authorization: Bearer ...`). Dibuat otomatis.
    pub token: String,
    /// Izinkan perintah yang mengubah data (DML/DDL lewat `run_query`). Bawaan: hanya baca.
    pub allow_write: bool,
    /// Izinkan mengelola database: jalankan/hentikan, pasang/hapus versi, buat/hapus database,
    /// cadangan, konfigurasi, kata sandi, dan membaca kredensial. Bawaan: tidak.
    pub allow_manage: bool,
}

impl Default for McpConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            port: DEFAULT_MCP_PORT,
            token: String::new(),
            allow_write: false,
            allow_manage: false,
        }
    }
}

impl McpConfig {
    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}/mcp", self.port)
    }

    /// Token acak 256-bit (heksadesimal) dengan awalan yang mudah dikenali.
    pub fn new_token() -> io::Result<String> {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).map_err(|error| io::Error::other(error.to_string()))?;
        let mut token = String::from("dbrun_");
        for byte in bytes {
            token.push_str(&format!("{byte:02x}"));
        }
        Ok(token)
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct AppConfig {
    pub keep_running_on_exit: bool,
    /// Jalankan DB Run otomatis saat pengguna masuk ke komputer. Mati secara bawaan.
    pub launch_at_startup: bool,
    pub theme: ThemePreference,
    /// Bahasa pilihan pengguna. Kosong berarti ikuti bahasa sistem (`Language::detect`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<Language>,
    pub mcp: McpConfig,
    pub databases: BTreeMap<EngineId, DatabaseConfig>,
}

// Not derivable: the default for `keep_running_on_exit` depends on the platform.
#[allow(clippy::derivable_impls)]
impl Default for AppConfig {
    fn default() -> Self {
        Self {
            // Di Windows jendela yang ditutup disembunyikan ke system tray dan database
            // tetap berjalan. Konfigurasi yang sudah tersimpan tidak berubah.
            keep_running_on_exit: cfg!(windows),
            launch_at_startup: false,
            theme: ThemePreference::default(),
            language: None,
            mcp: McpConfig::default(),
            databases: BTreeMap::new(),
        }
    }
}

impl AppConfig {
    pub fn load(path: &Path) -> io::Result<Self> {
        match fs::read_to_string(path) {
            Ok(contents) => {
                let mut config: Self =
                    toml::from_str(&contents).map_err(|error| invalid(error.to_string()))?;
                for (&id, database) in &mut config.databases {
                    database.migrate(id)?;
                }
                Ok(config)
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error),
        }
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        let contents = toml::to_string_pretty(self)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        let directory = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));

        fs::create_dir_all(directory)?;
        let mut temporary = NamedTempFile::new_in(directory)?;
        temporary.write_all(contents.as_bytes())?;
        temporary.as_file().sync_all()?;
        temporary.persist(path).map_err(|error| error.error)?;
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct AppPaths {
    pub config_file: PathBuf,
    data_root: PathBuf,
}

impl AppPaths {
    /// Pakai folder lokal pengguna. `DBRUN_HOME` memindahkan konfigurasi dan data ke satu folder
    /// terpisah, misalnya untuk pengujian atau instalasi portabel.
    pub fn discover() -> io::Result<Self> {
        if let Some(home) = std::env::var_os("DBRUN_HOME").filter(|home| !home.is_empty()) {
            return Ok(Self::in_dir(Path::new(&home)));
        }

        let directories = ProjectDirs::from("", "", "DBRun").ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                crate::i18n::t("DB Run local folder not found"),
            )
        })?;

        Ok(Self {
            config_file: directories.config_local_dir().join("config.toml"),
            data_root: directories.data_local_dir().to_path_buf(),
        })
    }

    /// Semua konfigurasi dan data di bawah satu folder (pengujian, instalasi portabel).
    pub fn in_dir(home: &Path) -> Self {
        Self {
            config_file: home.join("config").join("config.toml"),
            data_root: home.join("data"),
        }
    }

    /// Folder binary dipisah per versi persis. Folder data dipisah per `data_key` supaya rilis
    /// yang kompatibel berbagi data dan rilis yang tidak kompatibel tidak saling merusak.
    /// Nama datar (`postgres-17`) dipakai agar tidak bersarang di folder konfigurasi lama.
    pub fn version_entry(&self, id: EngineId, version: &str, data_key: &str) -> VersionEntry {
        VersionEntry {
            binary_dir: self
                .binary_root()
                .join(format!("{}-{version}", id.as_str())),
            data_dir: self
                .data_root
                .join("databases")
                .join(format!("{}-{data_key}", id.as_str())),
        }
    }

    pub fn is_managed_binary(&self, id: EngineId, path: &Path) -> bool {
        is_engine_dir(&self.binary_root(), id, path)
    }

    pub fn is_managed_data(&self, id: EngineId, path: &Path) -> bool {
        is_engine_dir(&self.data_root.join("databases"), id, path)
    }

    /// Folder cadangan satu engine. Berada di samping folder data, bukan di dalamnya.
    pub fn backup_dir(&self, id: EngineId) -> PathBuf {
        self.data_root.join("backups").join(id.as_str())
    }

    fn binary_root(&self) -> PathBuf {
        self.data_root.join("binaries")
    }
}

/// `root/<engine>` (tata letak lama) atau `root/<engine>-<sufiks>` (tata letak versi).
fn is_engine_dir(root: &Path, id: EngineId, path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    path.parent() == Some(root)
        && (name == id.as_str()
            || name
                .strip_prefix(id.as_str())
                .is_some_and(|rest| rest.starts_with('-') && rest.len() > 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEGACY: &str = r#"
keep_running_on_exit = true
theme = "light"

[databases.postgres]
port = 5433
binary_dir = 'C:\data\binaries\postgres'
data_dir = 'C:\data\databases\postgres'
auto_start = true

[databases.redis]
port = 6379
binary_dir = 'C:\data\binaries\redis'
data_dir = 'C:\data\databases\redis'
"#;

    #[test]
    fn launch_at_startup_is_off_by_default_and_for_existing_configs() {
        assert!(!AppConfig::default().launch_at_startup);
        let old: AppConfig = toml::from_str(LEGACY).unwrap();
        assert!(
            !old.launch_at_startup,
            "a config saved before this option existed must stay off"
        );
        let on: AppConfig = toml::from_str("launch_at_startup = true").unwrap();
        assert!(on.launch_at_startup);
    }

    #[test]
    fn language_choice_round_trips_and_defaults_to_auto() {
        let config = load(LEGACY).unwrap();
        assert_eq!(config.language, None);

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("config.toml");
        let config = AppConfig {
            language: Some(Language::Id),
            ..AppConfig::default()
        };
        config.save(&path).unwrap();
        assert!(
            fs::read_to_string(&path)
                .unwrap()
                .contains("language = \"id\"")
        );
        assert_eq!(AppConfig::load(&path).unwrap().language, Some(Language::Id));
    }

    fn load(contents: &str) -> io::Result<AppConfig> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("config.toml");
        fs::write(&path, contents)?;
        AppConfig::load(&path)
    }

    #[test]
    fn legacy_config_becomes_a_single_installed_version() {
        let config = load(LEGACY).unwrap();
        let postgres = &config.databases[&EngineId::Postgres];

        assert_eq!(postgres.active, "18.7");
        assert_eq!(postgres.port.get(), 5433);
        assert!(postgres.auto_start);
        assert_eq!(postgres.versions.len(), 1);
        let instance = postgres.instance();
        assert_eq!(
            instance.binary_dir,
            PathBuf::from(r"C:\data\binaries\postgres")
        );
        assert_eq!(
            instance.data_dir,
            PathBuf::from(r"C:\data\databases\postgres")
        );
        assert_eq!(config.databases[&EngineId::Redis].active, "8.12.2");
        assert!(config.keep_running_on_exit);
    }

    #[test]
    fn versioned_config_survives_a_save_and_load() {
        let mut config = load(LEGACY).unwrap();
        let paths = AppPaths {
            config_file: PathBuf::from("unused"),
            data_root: PathBuf::from("root"),
        };
        let entry = paths.version_entry(EngineId::Postgres, "17.12", "17");
        let postgres = config.databases.get_mut(&EngineId::Postgres).unwrap();
        postgres.versions.insert("17.12".into(), entry);
        postgres.active = "17.12".into();

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("config.toml");
        config.save(&path).unwrap();
        let saved = fs::read_to_string(&path).unwrap();
        assert!(!saved.contains("binary_dir = 'C:\\data\\binaries\\postgres'\nport"));

        let reloaded = AppConfig::load(&path).unwrap();
        let postgres = &reloaded.databases[&EngineId::Postgres];
        assert_eq!(postgres.active, "17.12");
        assert!(postgres.is_installed("18.7") && postgres.is_installed("17.12"));
        assert_eq!(
            postgres.instance().data_dir,
            PathBuf::from("root").join("databases").join("postgres-17")
        );
    }

    #[test]
    fn config_with_an_unknown_active_version_is_rejected() {
        let broken = r#"
[databases.redis]
port = 6379
active = "9.9.9"

[databases.redis.versions."8.12.2"]
binary_dir = 'a'
data_dir = 'b'
"#;
        assert!(load(broken).is_err());
        assert!(load("[databases.redis]\nport = 6379\n").is_err());
    }

    #[test]
    fn managed_directories_cover_old_and_versioned_names_only() {
        let paths = AppPaths {
            config_file: PathBuf::from("unused"),
            data_root: PathBuf::from("root"),
        };
        let binaries = PathBuf::from("root").join("binaries");
        assert!(paths.is_managed_binary(EngineId::Postgres, &binaries.join("postgres")));
        assert!(paths.is_managed_binary(EngineId::Postgres, &binaries.join("postgres-17.12")));
        assert!(!paths.is_managed_binary(EngineId::Postgres, &binaries.join("postgresx")));
        assert!(!paths.is_managed_binary(EngineId::Postgres, &binaries.join("redis-8.0.6")));
        assert!(!paths.is_managed_binary(
            EngineId::Postgres,
            &PathBuf::from("elsewhere").join("postgres")
        ));
        assert!(!paths.is_managed_binary(EngineId::Postgres, &binaries.join("postgres-")));
    }
}
