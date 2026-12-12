use std::{ffi::OsString, num::NonZeroU16, path::Path, time::Duration};

use async_trait::async_trait;
use tokio::process::Child;

use crate::core::{
    browse::{
        BrowseFeatures, BrowseKind, BrowseObject, Container, Grid, MAX_GRID_ROWS, MAX_OUTPUT_BYTES,
        RowRequest,
    },
    config::{EngineId, InstanceConfig},
    config_edit::{self, Field, Kind, Syntax},
    downloader::ArchiveFormat,
    engine::{
        AdminFeatures, Catalog, Channel, ConnectionInfo, DatabaseEntry, DbEngine, EngineResult,
        InstallProgress, LogFile, Release, engine_command, major_minor, valid_identifier,
    },
};

use crate::i18n::t;

use super::{
    mysql, portable, process,
    sqlgrid::{self, Dialect},
};

/// Batas waktu satu panggilan klien data; lewat dari ini klien dihentikan.
const CLIENT_TIMEOUT: Duration = Duration::from_secs(30);
/// Menghitung baris bisa lama pada tabel besar; hitungan yang tak selesai hanya mengosongkan total.
const COUNT_TIMEOUT: Duration = Duration::from_secs(10);
/// Selisih batas server terhadap batas klien.
const SERVER_MARGIN: Duration = Duration::from_secs(2);
/// Database yang disembunyikan dari klien data (mysql tetap tampil).
const HIDDEN_DATABASES: &[&str] = &["information_schema", "performance_schema", "sys"];
/// Alias kueri penyelidik `ROW_COUNT()` yang ditempel di akhir masukan konsol.
const PROBE_COLUMN: &str = "__dbrun_rows";

/// Dari yang terbaru.
const WINDOWS_X64: &[Release] = &[
    Release::new(
        "13.2.1",
        Channel::Candidate,
        98,
        "9848afd179d22a6c85a17e016da154862392cec34a7833c7380cc7f4e8c65ba6",
    ),
    Release::new(
        "13.1.2",
        Channel::Stable,
        102,
        "199c17101936a5802731b3268e36a57c479c0c6eef0c85494a53c8668047ff90",
    ),
    Release::new(
        "12.3.4",
        Channel::Lts,
        102,
        "178020ae8ff7d0caf77b5a3ad7e33e574e13001352d31b02503f97224e4b1f77",
    ),
    Release::new(
        "11.8.10",
        Channel::Lts,
        94,
        "05d04b46763ea3dc9111bfc82dc061e0a158c682a73d31ba34b13f2653c88d17",
    ),
    Release::new(
        "11.4.14",
        Channel::Lts,
        93,
        "9d9b410eb7b65f6616f29d933d76ee90cf7af4ba179a2d437e0f09f5bf6650df",
    ),
];

const LINUX_X64: &[Release] = &[
    Release::new(
        "13.2.1",
        Channel::Candidate,
        421,
        "88a2f60c62b8afa4e0b0f411e5a64df2d3081a91f61e09906a3ccaee056383e6",
    ),
    Release::new(
        "13.1.2",
        Channel::Stable,
        450,
        "649ae1ea36f381cdcb8e11694637eca3106ec81ac4cd7e3c813d6192b2d6de38",
    ),
    Release::new(
        "12.3.4",
        Channel::Lts,
        435,
        "26868ab54e3fffa822ffe433537e9c6dde0bdaa45f45a83ef43bd72e29b58baa",
    ),
    Release::new(
        "11.8.10",
        Channel::Lts,
        394,
        "15ca40274597af84fa8f89f8248b37740c5a712c003df80b4c7b32a4486e2027",
    ),
    Release::new(
        "11.4.14",
        Channel::Lts,
        343,
        "6fa13ea11d07a53ae4795c8c3736dc5aa99c2ef22ece754cff07363dc1faba0d",
    ),
];

pub(super) const CATALOG: Catalog = Catalog {
    windows_x64: WINDOWS_X64,
    linux_x64: LINUX_X64,
    linux_arm64: &[],
    macos_arm64: &[],
    macos_x64: &[],
};

/// Download address and archive format of a MariaDB version for this platform.
fn mariadb_package(version: &str) -> (String, ArchiveFormat) {
    #[cfg(windows)]
    {
        (
            format!(
                "https://archive.mariadb.org/mariadb-{version}/winx64-packages/mariadb-{version}-winx64.zip"
            ),
            ArchiveFormat::Zip,
        )
    }
    #[cfg(not(windows))]
    {
        (
            format!(
                "https://archive.mariadb.org/mariadb-{version}/bintar-linux-systemd-x86_64/mariadb-{version}-linux-systemd-x86_64.tar.gz"
            ),
            ArchiveFormat::TarGz,
        )
    }
}
#[cfg(windows)]
const MARIADB_INIT: &str = "bin/mariadb-install-db.exe";
#[cfg(not(windows))]
const MARIADB_INIT: &str = "scripts/mariadb-install-db";
#[cfg(windows)]
const MARIADB_SERVER: &str = "bin/mysqld.exe";
#[cfg(not(windows))]
const MARIADB_SERVER: &str = "bin/mariadbd";
const MARIADB_CONTROL: &str = exe!("bin/mariadb-admin");
const MARIADB_CLIENT: &str = exe!("bin/mariadb");
pub(super) const MYSQL_SERVER: &str = exe!("bin/mysqld");
const MYSQL_CONTROL: &str = exe!("bin/mysqladmin");
const MYSQL_CLIENT: &str = exe!("bin/mysql");
const CONFIG_FILE: &str = "my.ini";
const SLOW_LOG: &str = "slow.log";
const SYSTEM_DATABASES: &[&str] = &["mysql", "information_schema", "performance_schema", "sys"];

const FIELDS: &[Field] = &[
    Field {
        key: "max_connections",
        label: "Max connections",
        tip: "Maximum number of simultaneous client connections.",
        kind: Kind::Number {
            min: 1.0,
            max: 100000.0,
            integer: true,
        },
        default: "151",
    },
    Field {
        key: "innodb_buffer_pool_size",
        label: "InnoDB buffer pool",
        tip: "Memory used to cache InnoDB data and indexes, for example 256M or 1G.",
        kind: Kind::Text,
        default: "128M",
    },
    Field {
        key: "max_allowed_packet",
        label: "Max packet size",
        tip: "Largest single query or row the server accepts, for example 64M.",
        kind: Kind::Text,
        default: "16M",
    },
    Field {
        key: "character_set_server",
        label: "Character set",
        tip: "Default character set for new databases, for example utf8mb4.",
        kind: Kind::Text,
        default: "utf8mb4",
    },
    Field {
        key: "collation_server",
        label: "Collation",
        tip: "Default collation for new databases, for example utf8mb4_unicode_ci.",
        kind: Kind::Text,
        default: "",
    },
    Field {
        key: "sql_mode",
        label: "SQL mode",
        tip: "Comma-separated SQL modes, for example STRICT_TRANS_TABLES,NO_ENGINE_SUBSTITUTION.",
        kind: Kind::Text,
        default: "",
    },
    Field {
        key: "wait_timeout",
        label: "Idle timeout (seconds)",
        tip: "Close a connection after this many idle seconds.",
        kind: Kind::Number {
            min: 1.0,
            max: 31536000.0,
            integer: true,
        },
        default: "28800",
    },
    Field {
        key: "slow_query_log",
        label: "Slow query log",
        tip: "Record slow queries. Read them in the Logs & processes tab.",
        kind: Kind::Toggle { on: "1", off: "0" },
        default: "1",
    },
    Field {
        key: "long_query_time",
        label: "Slow query threshold (seconds)",
        tip: "Queries slower than this are written to the slow query log.",
        kind: Kind::Number {
            min: 0.0,
            max: 31536000.0,
            integer: false,
        },
        default: "10",
    },
];

fn is_system_database(name: &str) -> bool {
    SYSTEM_DATABASES
        .iter()
        .any(|system| system.eq_ignore_ascii_case(name))
}

fn sql_literal(value: &str) -> String {
    format!("'{}'", value.replace('\\', "\\\\").replace('\'', "''"))
}
const MARIADB_CONFIG: &str = "\
# MariaDB configuration managed by DB Run.
# Host, port and folders are passed on the command line by DB Run and override this file.
# Restart MariaDB to apply changes.

[mysqld]
max_connections = 151
#innodb_buffer_pool_size = 256M
#character-set-server = utf8mb4
#collation-server = utf8mb4_unicode_ci
#sql_mode = STRICT_TRANS_TABLES,ERROR_FOR_DIVISION_BY_ZERO,NO_AUTO_CREATE_USER,NO_ENGINE_SUBSTITUTION
";
const MYSQL_CONFIG: &str = "\
# MySQL configuration managed by DB Run.
# Host, port and folders are passed on the command line by DB Run and override this file.
# Restart MySQL to apply changes.

[mysqld]
max_connections = 151
#innodb_buffer_pool_size = 256M
#character-set-server = utf8mb4
#collation-server = utf8mb4_unicode_ci
#sql_mode = ONLY_FULL_GROUP_BY,STRICT_TRANS_TABLES,NO_ZERO_IN_DATE,NO_ZERO_DATE,ERROR_FOR_DIVISION_BY_ZERO,NO_ENGINE_SUBSTITUTION
";

/// MariaDB and MySQL share the wire protocol, the command-line client and the data browser; this
/// is the only place where the two differ.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Flavor {
    MariaDb,
    MySql,
}

impl Flavor {
    fn name(self) -> &'static str {
        match self {
            Self::MariaDb => "MariaDB",
            Self::MySql => "MySQL",
        }
    }

    fn catalog(self) -> &'static Catalog {
        match self {
            Self::MariaDb => &CATALOG,
            Self::MySql => &mysql::CATALOG,
        }
    }

    fn server(self) -> &'static str {
        match self {
            Self::MariaDb => MARIADB_SERVER,
            Self::MySql => MYSQL_SERVER,
        }
    }

    fn control(self) -> &'static str {
        match self {
            Self::MariaDb => MARIADB_CONTROL,
            Self::MySql => MYSQL_CONTROL,
        }
    }

    fn client(self) -> &'static str {
        match self {
            Self::MariaDb => MARIADB_CLIENT,
            Self::MySql => MYSQL_CLIENT,
        }
    }

    /// Name of the command-line client, for the "open a terminal" command.
    fn client_name(self) -> &'static str {
        match self {
            Self::MariaDb => "mariadb",
            Self::MySql => "mysql",
        }
    }

    fn default_config(self) -> &'static str {
        match self {
            Self::MariaDb => MARIADB_CONFIG,
            Self::MySql => MYSQL_CONFIG,
        }
    }

    /// File that exists only once the data folder has been initialized.
    fn initialized(self) -> &'static str {
        match self {
            Self::MariaDb => "store/mysql/global_priv.frm",
            Self::MySql => "store/mysql.ibd",
        }
    }

    fn jdbc(self) -> &'static str {
        match self {
            Self::MariaDb => "mariadb",
            Self::MySql => "mysql",
        }
    }

    /// Files the package must contain.
    fn required(self) -> &'static [&'static str] {
        match self {
            Self::MariaDb => &[MARIADB_INIT, MARIADB_SERVER, MARIADB_CONTROL],
            Self::MySql => &[MYSQL_SERVER, MYSQL_CONTROL, MYSQL_CLIENT],
        }
    }

    fn package(self, version: &str) -> (String, ArchiveFormat) {
        match self {
            Self::MariaDb => mariadb_package(version),
            Self::MySql => mysql::package(version),
        }
    }

    /// Session settings applied by the data client: a time limit for statements and, for
    /// commands built from user input, a read-only transaction.
    fn session_init(self, timeout: Duration, read_only: bool) -> String {
        let seconds = timeout.saturating_sub(SERVER_MARGIN).as_secs();
        let mut init = match self {
            Self::MariaDb => format!("SET SESSION max_statement_time={seconds}"),
            // MySQL only limits SELECT statements, in milliseconds.
            Self::MySql => format!("SET SESSION max_execution_time={}", seconds * 1000),
        };
        if read_only {
            init.push_str(match self {
                Self::MariaDb => ", tx_read_only=1",
                Self::MySql => ", transaction_read_only=1",
            });
        }
        init
    }
}

#[derive(Debug)]
pub struct DataInUse(&'static str);

impl std::fmt::Display for DataInUse {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&crate::tf!(
            "The {engine} data file (ibdata1) is in use by another process. Stop the other {engine} instance that uses this data folder, then try again.",
            engine = self.0
        ))
    }
}

impl std::error::Error for DataInUse {}

pub struct MySqlFamily {
    flavor: Flavor,
}

impl MySqlFamily {
    pub fn mariadb() -> Self {
        Self {
            flavor: Flavor::MariaDb,
        }
    }

    pub fn mysql() -> Self {
        Self {
            flavor: Flavor::MySql,
        }
    }

    fn command_label(&self) -> String {
        crate::tf!("{engine} command", engine = self.flavor.name())
    }

    /// Jalankan SQL lewat klien mariadb sebagai root. Hasil: baris dipisah tab.
    async fn sql(&self, config: &InstanceConfig, sql: &str) -> EngineResult<Vec<Vec<String>>> {
        let password = portable::read_password(&config.data_dir)?;
        let output = process::output(
            engine_command(config.binary_dir.join(self.flavor.client()))
                .env("MYSQL_PWD", &password)
                .args([
                    "--no-defaults",
                    "--batch",
                    "--skip-column-names",
                    "--protocol=tcp",
                ])
                .args(["--host=127.0.0.1", "--user=root", "--connect-timeout=5"])
                .arg(format!("--port={}", config.port)),
            &self.command_label(),
            Some(&password),
            Some(sql),
        )
        .await?;
        Ok(output
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(|line| line.split('\t').map(str::to_owned).collect())
            .collect())
    }

    /// Jalankan SQL untuk klien data lewat `mariadb --xml` (NULL dan string kosong tidak ambigu).
    /// `database` kosong = tanpa database bawaan. `read_only` mencegah perintah yang disusun dari
    /// masukan pengguna (mis. filter) mengubah data. Galat server dikembalikan sebagai `Err`.
    async fn run(
        &self,
        config: &InstanceConfig,
        database: &str,
        sql: &str,
        read_only: bool,
        timeout: Duration,
    ) -> EngineResult<Run> {
        let password = portable::read_password(&config.data_dir)?;
        // Server menghentikan kueri sedikit lebih awal; klien baru dihentikan bila server pun tak menjawab.
        let init = self.flavor.session_init(timeout, read_only);
        let mut command = engine_command(config.binary_dir.join(self.flavor.client()));
        command
            .env("MYSQL_PWD", &password)
            .args([
                "--no-defaults",
                "--xml",
                "--binary-as-hex",
                "--protocol=tcp",
            ])
            .args(["--host=127.0.0.1", "--user=root", "--connect-timeout=5"])
            .arg("--default-character-set=utf8mb4")
            .arg(format!("--port={}", config.port))
            .arg(format!("--init-command={init}"));
        if !database.is_empty() {
            command.arg(format!("--database={database}"));
        }
        let captured = process::capture(
            &mut command,
            &self.command_label(),
            Some(&password),
            Some(sql),
            MAX_OUTPUT_BYTES,
            timeout,
        )
        .await?;
        if !captured.success && !captured.truncated {
            return Err(sqlgrid::clean_mariadb_error(&captured.stderr).into());
        }
        let text = String::from_utf8_lossy(&captured.stdout);
        // On Windows `mysql.exe` writes its output in text mode, so every line feed in a value
        // arrives as CR LF. Text mode turns each LF into CR LF and nothing else, so undoing it
        // restores the value exactly (a CR LF that was really in the data arrives as CR CR LF).
        let text = if cfg!(windows) && self.flavor == Flavor::MySql {
            text.replace("\r\n", "\n").into()
        } else {
            text
        };
        Ok(Run {
            grids: sqlgrid::parse_mariadb_xml(&text),
            truncated: captured.truncated,
        })
    }

    /// Hasil berbaris pertama dari `sql` (kosong bila tidak ada).
    async fn first_grid(&self, config: &InstanceConfig, sql: &str) -> EngineResult<Grid> {
        let run = self.run(config, "", sql, true, CLIENT_TIMEOUT).await?;
        Ok(run.grids.into_iter().next().unwrap_or_default())
    }
}

/// Keluaran satu panggilan klien mariadb.
struct Run {
    grids: Vec<Grid>,
    /// Keluaran melewati `MAX_OUTPUT_BYTES` dan dipotong.
    truncated: bool,
}

fn cell(row: &[Option<String>], index: usize) -> Option<&str> {
    row.get(index)?.as_deref()
}

/// Nama tabel berkutip `` `database`.`nama` ``.
fn qualified(container: &str, object: &BrowseObject) -> String {
    format!(
        "{}.{}",
        sqlgrid::quote_ident(Dialect::MariaDb, container),
        sqlgrid::quote_ident(Dialect::MariaDb, &object.name)
    )
}

/// Kolom, tipe, nullable, default, dan ringkasan kunci/indeks. `@S@` dan `@T@` diganti literal
/// database dan nama tabel.
const STRUCTURE_SQL: &str = "\
SELECT c.column_name, c.column_type, c.is_nullable, c.column_default, \
       COALESCE(CONCAT_WS(', ', \
           IF(c.column_key = 'PRI', 'PRIMARY KEY', NULL), \
           IF(c.column_key = 'UNI', 'UNIQUE', NULL), \
           IF(c.column_key = 'MUL', 'INDEX', NULL), \
           (SELECT GROUP_CONCAT(CONCAT('FOREIGN KEY -> ', k.referenced_table_name, '(', k.referenced_column_name, ')') SEPARATOR ', ') \
              FROM information_schema.key_column_usage k \
             WHERE k.table_schema = c.table_schema AND k.table_name = c.table_name \
               AND k.column_name = c.column_name AND k.referenced_table_name IS NOT NULL)), '') \
FROM information_schema.columns c \
WHERE c.table_schema = @S@ AND c.table_name = @T@ \
ORDER BY c.ordinal_position;";

#[async_trait]
impl DbEngine for MySqlFamily {
    fn id(&self) -> EngineId {
        match self.flavor {
            Flavor::MariaDb => EngineId::MariaDb,
            Flavor::MySql => EngineId::MySql,
        }
    }

    fn default_port(&self) -> NonZeroU16 {
        // MySQL gets its own port so that it can run next to MariaDB.
        NonZeroU16::new(match self.flavor {
            Flavor::MariaDb => 3306,
            Flavor::MySql => 3307,
        })
        .unwrap()
    }

    fn releases(&self) -> &'static [Release] {
        self.flavor.catalog().current()
    }

    /// Setiap seri rilis (`11.8`, `12.3`) memperbarui tabel sistem dan tidak dapat di-downgrade.
    fn data_key(&self, version: &str) -> String {
        major_minor(version)
    }

    async fn install(
        &self,
        config: &InstanceConfig,
        release: &Release,
        progress: &(dyn Fn(InstallProgress) + Send + Sync),
    ) -> EngineResult<()> {
        portable::require_supported()?;
        let (url, format) = self.flavor.package(release.version);
        portable::install(
            &config.binary_dir,
            &url,
            format,
            Some(release.sha256),
            self.flavor.required(),
            progress,
        )
        .await
    }

    async fn init(&self, config: &InstanceConfig) -> EngineResult<()> {
        portable::require_supported()?;
        let initialized = self.flavor.initialized();
        let Some(instance) = portable::NewInstance::prepare(&config.data_dir, initialized)? else {
            return Ok(());
        };
        match self.flavor {
            Flavor::MariaDb => {
                #[cfg(windows)]
                process::checked_output(
                    engine_command(config.binary_dir.join(MARIADB_INIT))
                        .arg(path_option("--datadir=", &instance.data_path()))
                        .arg(format!("--password={}", instance.password)),
                    t("MariaDB initialization"),
                    Some(&instance.password),
                )
                .await?;
                #[cfg(not(windows))]
                unix::initialize(config, &instance.data_path(), &instance.password).await?;
            }
            Flavor::MySql => {
                mysql::initialize(config, &instance.data_path(), &instance.password).await?;
            }
        }
        instance.commit(&config.data_dir, initialized)
    }

    async fn start(&self, config: &InstanceConfig) -> EngineResult<Child> {
        portable::require_supported()?;
        let data_dir = config.data_dir.join("store");
        check_data_access(self.flavor, config)?;

        let settings = config.data_dir.join(CONFIG_FILE);
        portable::write_if_missing(&settings, self.flavor.default_config()).await?;

        let mut command = engine_command(config.binary_dir.join(self.flavor.server()));
        // --defaults-file harus menjadi argumen pertama.
        command
            .arg(path_option("--defaults-file=", &settings))
            .args(["--console", "--bind-address=127.0.0.1"])
            .arg(path_option("--basedir=", &config.binary_dir))
            .arg(path_option("--datadir=", &data_dir))
            .arg(format!("--port={}", config.port))
            .arg(path_option(
                "--slow-query-log-file=",
                &config.data_dir.join(SLOW_LOG),
            ));
        if self.flavor == Flavor::MySql {
            // The X protocol would listen on port 33060, which a second MySQL would also want,
            // and the binary log only grows the data folder of a local development server.
            command.args(["--mysqlx=OFF", "--skip-log-bin"]);
        }
        // The default socket (/tmp/mysql.sock) would collide with another server on this computer.
        #[cfg(unix)]
        command.arg(path_option(
            "--socket=",
            &unix::socket_path(self.flavor, config.port.get()),
        ));
        // Log query lambat menyala secara bawaan, kecuali pengguna sudah mengaturnya di my.ini.
        let text = tokio::fs::read_to_string(&settings)
            .await
            .unwrap_or_default();
        let slow_log = FIELDS.iter().find(|field| field.key == "slow_query_log");
        if slow_log
            .is_some_and(|field| config_edit::get(Syntax::Ini("mysqld"), &text, field).is_none())
        {
            command.arg("--slow-query-log=1");
        }
        Ok(process::spawn_server(&mut command)?)
    }

    fn config_file(&self, config: &InstanceConfig) -> Option<std::path::PathBuf> {
        config
            .data_dir
            .join("store")
            .is_dir()
            .then(|| config.data_dir.join(CONFIG_FILE))
    }

    async fn default_config(&self, _config: &InstanceConfig) -> EngineResult<String> {
        Ok(self.flavor.default_config().to_owned())
    }

    fn config_hint(&self) -> Option<&'static str> {
        Some(
            "DB Run sets the host, port and folders on the command line, so they override this file.",
        )
    }

    fn config_syntax(&self) -> Option<Syntax> {
        Some(Syntax::Ini("mysqld"))
    }

    fn config_fields(&self) -> &'static [Field] {
        FIELDS
    }

    fn log_files(&self, config: &InstanceConfig) -> Vec<LogFile> {
        vec![LogFile {
            label: "Slow queries",
            path: config.data_dir.join(SLOW_LOG),
        }]
    }

    fn admin_features(&self) -> AdminFeatures {
        AdminFeatures {
            databases: true,
            password: true,
            extensions: false,
        }
    }

    async fn list_databases(&self, config: &InstanceConfig) -> EngineResult<Vec<DatabaseEntry>> {
        let rows = self
            .sql(
                config,
                "SELECT s.schema_name, COALESCE(SUM(t.data_length + t.index_length), 0) \
                 FROM information_schema.schemata s \
                 LEFT JOIN information_schema.tables t ON t.table_schema = s.schema_name \
                 GROUP BY s.schema_name ORDER BY s.schema_name;",
            )
            .await?;
        Ok(rows
            .into_iter()
            .filter_map(|row| {
                let name = row.first()?.clone();
                Some(DatabaseEntry {
                    system: is_system_database(&name),
                    size_bytes: row.get(1).and_then(|size| size.parse().ok()),
                    name,
                })
            })
            .collect())
    }

    async fn create_database(&self, config: &InstanceConfig, name: &str) -> EngineResult<()> {
        if !valid_identifier(name) {
            return Err(t("Use only letters, digits, _ and - in the database name").into());
        }
        self.sql(
            config,
            &format!("CREATE DATABASE `{name}` CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;"),
        )
        .await?;
        Ok(())
    }

    async fn drop_database(&self, config: &InstanceConfig, name: &str) -> EngineResult<()> {
        if !valid_identifier(name) || is_system_database(name) {
            return Err(t("This database cannot be deleted").into());
        }
        self.sql(config, &format!("DROP DATABASE `{name}`;"))
            .await?;
        Ok(())
    }

    async fn set_password(
        &self,
        config: &InstanceConfig,
        password: &str,
        running: bool,
    ) -> EngineResult<()> {
        if let Some(problem) = portable::password_problem(password) {
            return Err(problem.into());
        }
        if !running {
            return Err(t("Start the database first to change its password").into());
        }
        let secret = sql_literal(password);
        let statements = ["localhost", "127.0.0.1", "::1"]
            .iter()
            .map(|host| format!("ALTER USER IF EXISTS 'root'@'{host}' IDENTIFIED BY {secret};"))
            .collect::<Vec<_>>()
            .join("\n");
        self.sql(config, &format!("{statements}\nFLUSH PRIVILEGES;"))
            .await?;
        portable::write_password(&config.data_dir, password)
    }

    fn client_command(&self, config: &InstanceConfig) -> Option<String> {
        let password = portable::read_password(&config.data_dir).ok()?;
        Some(format!(
            "{} --protocol=tcp -h 127.0.0.1 -P {} -u root -p{password}",
            self.flavor.client_name(),
            config.port
        ))
    }

    fn client_environment(&self, config: &InstanceConfig) -> EngineResult<Vec<(String, String)>> {
        Ok(vec![
            (
                "MYSQL_PWD".into(),
                portable::read_password(&config.data_dir)?,
            ),
            ("MYSQL_HOST".into(), "127.0.0.1".into()),
            ("MYSQL_TCP_PORT".into(), config.port.to_string()),
        ])
    }

    fn bin_dir(&self) -> Option<&'static str> {
        Some("bin")
    }

    async fn stop(&self, config: &InstanceConfig, _pid: u32) -> EngineResult<()> {
        shutdown_on_port(self.flavor, config, config.port).await
    }

    fn connection_info(&self, config: &InstanceConfig) -> EngineResult<ConnectionInfo> {
        let password = portable::read_password(&config.data_dir)?;
        let info = portable::connection(config, "mysql", Some(("root", password)), "/");
        Ok(portable::with_jdbc(info, self.flavor.jdbc(), "/"))
    }

    fn browse_features(&self) -> Option<BrowseFeatures> {
        Some(BrowseFeatures {
            kind: BrowseKind::Sql,
            console: true,
            containers: true,
            where_filter: true,
            sorting: true,
        })
    }

    /// Database pengguna lebih dulu, lalu `mysql`; `information_schema`, `performance_schema`, dan
    /// `sys` disembunyikan.
    async fn browse_containers(&self, config: &InstanceConfig) -> EngineResult<Vec<Container>> {
        let hidden = HIDDEN_DATABASES
            .iter()
            .map(|name| sqlgrid::literal(Dialect::MariaDb, name))
            .collect::<Vec<_>>()
            .join(", ");
        let grid = self
            .first_grid(
                config,
                &format!(
                    "SELECT s.schema_name, COALESCE(SUM(t.data_length + t.index_length), 0) \
                     FROM information_schema.schemata s \
                     LEFT JOIN information_schema.tables t ON t.table_schema = s.schema_name \
                     WHERE LOWER(s.schema_name) NOT IN ({hidden}) \
                     GROUP BY s.schema_name ORDER BY (LOWER(s.schema_name) = 'mysql'), s.schema_name;"
                ),
            )
            .await?;
        Ok(grid
            .rows
            .iter()
            .filter_map(|row| {
                Some(Container {
                    name: cell(row, 0)?.to_owned(),
                    detail: sqlgrid::parse_estimate(row.get(1)?.as_ref()).map(sqlgrid::human_size),
                })
            })
            .collect())
    }

    async fn browse_objects(
        &self,
        config: &InstanceConfig,
        container: &str,
        search: &str,
    ) -> EngineResult<Vec<BrowseObject>> {
        let filter = if search.trim().is_empty() {
            String::new()
        } else {
            format!(
                " AND LOWER(table_name) LIKE LOWER({}) ESCAPE '{}'",
                sqlgrid::like_contains(Dialect::MariaDb, search),
                sqlgrid::LIKE_ESCAPE
            )
        };
        // TABLE_ROWS hanyalah perkiraan (NULL untuk view).
        let sql = format!(
            "SELECT table_name, CASE WHEN table_type LIKE '%VIEW' THEN 'view' ELSE 'table' END, table_rows \
             FROM information_schema.tables \
             WHERE table_schema = {} AND table_type IN ('BASE TABLE', 'VIEW', 'SYSTEM VIEW', 'SYSTEM VERSIONED'){filter} \
             ORDER BY table_name LIMIT {MAX_GRID_ROWS};",
            sqlgrid::literal(Dialect::MariaDb, container)
        );
        let grid = self.first_grid(config, &sql).await?;
        Ok(grid
            .rows
            .iter()
            .filter_map(|row| {
                Some(BrowseObject {
                    schema: None,
                    name: cell(row, 0)?.to_owned(),
                    kind: cell(row, 1)?.to_owned(),
                    rows: sqlgrid::parse_estimate(row.get(2)?.as_ref()),
                })
            })
            .collect())
    }

    async fn browse_rows(
        &self,
        config: &InstanceConfig,
        container: &str,
        object: &BrowseObject,
        request: &RowRequest,
    ) -> EngineResult<Grid> {
        let table = qualified(container, object);
        let page = sqlgrid::page_sql(Dialect::MariaDb, &table, request)?;
        let count = sqlgrid::count_sql(Dialect::MariaDb, &table, request)?;
        // Total persis lewat COUNT(*) (TABLE_ROWS hanya perkiraan). Pada tabel sangat besar hitungan
        // bisa melewati COUNT_TIMEOUT; halaman tetap tampil dan total dikosongkan.
        let (rows, total) = tokio::join!(
            self.run(config, container, &page, true, CLIENT_TIMEOUT),
            self.run(config, container, &count, true, COUNT_TIMEOUT)
        );
        let run = rows?;
        let mut grid = run.grids.into_iter().next().unwrap_or_default();
        grid.truncated |= run.truncated;
        grid.total = total
            .ok()
            .and_then(|run| {
                run.grids
                    .first()
                    .and_then(|grid| sqlgrid::first_cell(grid).cloned())
            })
            .and_then(|count| count.parse().ok());
        if grid.columns.is_empty() {
            // Klien tidak mencetak nama kolom untuk hasil kosong: ambil dari skema.
            grid.columns = self
                .browse_structure(config, container, object)
                .await
                .map(|structure| {
                    structure
                        .rows
                        .iter()
                        .filter_map(|row| cell(row, 0).map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
        }
        Ok(grid)
    }

    async fn browse_structure(
        &self,
        config: &InstanceConfig,
        container: &str,
        object: &BrowseObject,
    ) -> EngineResult<Grid> {
        let sql = STRUCTURE_SQL
            .replace("@S@", &sqlgrid::literal(Dialect::MariaDb, container))
            .replace("@T@", &sqlgrid::literal(Dialect::MariaDb, &object.name));
        let mut grid = self.first_grid(config, &sql).await?;
        grid.columns = vec![
            t("Column").to_owned(),
            t("Type").to_owned(),
            t("Nullable").to_owned(),
            t("Default").to_owned(),
            t("Key").to_owned(),
        ];
        Ok(grid)
    }

    /// Jalankan SQL pengguna di database `container`. Beberapa perintah dijalankan berurutan dan
    /// berhenti di galat pertama (galat server dikembalikan sebagai `Err`). Hasil yang ditampilkan:
    /// hasil berbaris TERAKHIR bila ada; bila tidak ada perintah yang menghasilkan baris, pesan
    /// jumlah baris terpengaruh pada perintah terakhir (`3 rows affected`) atau `OK`.
    async fn run_console(
        &self,
        config: &InstanceConfig,
        container: &str,
        input: &str,
    ) -> EngineResult<Grid> {
        let checked = sqlgrid::check_console_input(Dialect::MariaDb, input)?;
        self.console(config, container, input, &checked, false)
            .await
    }

    /// Hanya SQL baca: pemeriksaan teks ditambah sesi `tx_read_only=1` di server.
    async fn run_console_read_only(
        &self,
        config: &InstanceConfig,
        container: &str,
        input: &str,
    ) -> EngineResult<Grid> {
        let checked = sqlgrid::check_console_input(Dialect::MariaDb, input)?;
        sqlgrid::check_read_only(Dialect::MariaDb, input)?;
        self.console(config, container, input, &checked, true).await
    }
}

impl MySqlFamily {
    async fn console(
        &self,
        config: &InstanceConfig,
        container: &str,
        input: &str,
        checked: &sqlgrid::ConsoleInput,
        read_only: bool,
    ) -> EngineResult<Grid> {
        // Klien non-interaktif tidak melaporkan jumlah baris terpengaruh, jadi masukan ditutup dengan
        // `SELECT ROW_COUNT()` yang dijalankan di sambungan yang sama. Baris baru melindungi dari
        // komentar `--` di akhir; `;` menutup perintah terakhir yang belum diakhiri.
        let probe = !checked.custom_delimiter;
        let sql = if probe {
            format!("{input}\n;\nSELECT ROW_COUNT() AS {PROBE_COLUMN};\n")
        } else {
            input.to_owned()
        };
        let run = self
            .run(config, container, &sql, read_only, CLIENT_TIMEOUT)
            .await?;
        let mut grids = run.grids;
        let affected = if probe
            && grids
                .last()
                .is_some_and(|grid| grid.columns == [PROBE_COLUMN])
        {
            grids.pop().and_then(|grid| {
                sqlgrid::first_cell(&grid).and_then(|value| value.parse::<i64>().ok())
            })
        } else {
            None
        };
        if let Some(mut grid) = grids.pop() {
            grid.truncated |= run.truncated;
            return Ok(grid);
        }
        let changes_rows = matches!(
            checked.last_word.as_str(),
            "insert" | "update" | "delete" | "replace" | "load"
        );
        Ok(Grid::message(match affected {
            Some(count) if count > 0 || changes_rows && count == 0 => {
                sqlgrid::rows_message(count as u64)
            }
            _ => t("OK").to_owned(),
        }))
    }
}

async fn shutdown_on_port(
    flavor: Flavor,
    config: &InstanceConfig,
    port: NonZeroU16,
) -> EngineResult<()> {
    let password = portable::read_password(&config.data_dir)?;
    process::checked_output(
        engine_command(config.binary_dir.join(flavor.control()))
            .args([
                "--no-defaults",
                "--protocol=tcp",
                "--host=127.0.0.1",
                "--user=root",
            ])
            .env("MYSQL_PWD", &password)
            .arg(format!("--port={port}"))
            .arg("shutdown"),
        &crate::tf!("Stopping {engine}", engine = flavor.name()),
        Some(&password),
    )
    .await
}

fn check_data_access(flavor: Flavor, config: &InstanceConfig) -> EngineResult<()> {
    #[cfg(windows)]
    check_innodb_access(flavor, &config.data_dir.join("store"))?;
    #[cfg(not(windows))]
    let _ = (flavor, config);
    Ok(())
}

#[cfg(windows)]
fn check_innodb_access(flavor: Flavor, data_dir: &Path) -> EngineResult<()> {
    use std::{fs::OpenOptions, io::ErrorKind, os::windows::fs::OpenOptionsExt};
    use windows_sys::Win32::Foundation::{ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION};

    let path = data_dir.join("ibdata1");
    match OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(0)
        .open(&path)
    {
        Ok(_) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => match error.raw_os_error().map(|code| code as u32) {
            Some(ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION) => {
                Err(DataInUse(flavor.name()).into())
            }
            _ => Err(crate::tf!(
                "{engine} cannot open {path} for writing ({error}).",
                engine = flavor.name(),
                path = path.display(),
                error = error
            )
            .into()),
        },
    }
}

pub(super) fn path_option(prefix: &str, path: &Path) -> OsString {
    let mut option = OsString::from(prefix);
    option.push(path);
    option
}

/// MariaDB's Unix package has no way to set the root password at install time, so DB Run runs
/// the installer with an empty root password and sets the real one through a short-lived server
/// that listens only on a private socket.
#[cfg(unix)]
mod unix {
    use std::{
        path::{Path, PathBuf},
        process::Stdio,
        time::Instant,
    };

    use super::*;

    pub fn socket_path(flavor: Flavor, port: u16) -> PathBuf {
        let name = flavor.name().to_lowercase();
        std::env::temp_dir().join(format!("dbrun-{name}-{port}.sock"))
    }

    pub async fn initialize(
        config: &InstanceConfig,
        data_dir: &Path,
        password: &str,
    ) -> EngineResult<()> {
        process::checked_output(
            engine_command(config.binary_dir.join(MARIADB_INIT))
                .arg("--no-defaults")
                .arg(path_option("--basedir=", &config.binary_dir))
                .arg(path_option("--datadir=", data_dir))
                .args(["--auth-root-authentication-method=normal", "--skip-test-db"]),
            t("MariaDB initialization"),
            None,
        )
        .await?;
        set_root_password(config, data_dir, password).await
    }

    async fn set_root_password(
        config: &InstanceConfig,
        data_dir: &Path,
        password: &str,
    ) -> EngineResult<()> {
        let socket =
            std::env::temp_dir().join(format!("dbrun-mariadb-init-{}.sock", std::process::id()));
        let socket_option = path_option("--socket=", &socket);

        let mut server = engine_command(config.binary_dir.join(MARIADB_SERVER));
        server
            .arg("--no-defaults")
            .arg(path_option("--basedir=", &config.binary_dir))
            .arg(path_option("--datadir=", data_dir))
            .arg(&socket_option)
            .args(["--skip-networking", "--skip-grant-tables"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        let mut child = server.spawn()?;

        let result = async {
            let deadline = Instant::now() + Duration::from_secs(60);
            loop {
                if let Some(status) = child.try_wait()? {
                    return Err(crate::tf!(
                        "{operation} failed ({status}). {detail}",
                        operation = t("MariaDB initialization"),
                        status = status,
                        detail = ""
                    )
                    .into());
                }
                let ping = engine_command(config.binary_dir.join(MARIADB_CONTROL))
                    .args(["--no-defaults", "--user=root"])
                    .arg(&socket_option)
                    .arg("ping")
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .await?;
                if ping.success() {
                    break;
                }
                if Instant::now() > deadline {
                    return Err(t("MariaDB did not become ready during initialization").into());
                }
                tokio::time::sleep(Duration::from_millis(300)).await;
            }

            // The password is only hexadecimal, so it is safe inside a SQL string literal.
            let sql = format!(
                "FLUSH PRIVILEGES;\n\
                 ALTER USER 'root'@'localhost' IDENTIFIED BY '{password}';\n\
                 CREATE USER IF NOT EXISTS 'root'@'127.0.0.1' IDENTIFIED BY '{password}';\n\
                 CREATE USER IF NOT EXISTS 'root'@'::1' IDENTIFIED BY '{password}';\n\
                 GRANT ALL PRIVILEGES ON *.* TO 'root'@'127.0.0.1' WITH GRANT OPTION;\n\
                 GRANT ALL PRIVILEGES ON *.* TO 'root'@'::1' WITH GRANT OPTION;\n"
            );
            process::checked_stdin(
                engine_command(config.binary_dir.join(MARIADB_CLIENT))
                    .args(["--no-defaults", "--user=root"])
                    .arg(&socket_option),
                t("MariaDB initialization"),
                Some(password),
                &sql,
            )
            .await
        }
        .await;

        // Stop the temporary server whether or not the password was set.
        let _ = engine_command(config.binary_dir.join(MARIADB_CONTROL))
            .args(["--no-defaults", "--user=root"])
            .arg(&socket_option)
            .arg("shutdown")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await;
        if tokio::time::timeout(Duration::from_secs(30), child.wait())
            .await
            .is_err()
        {
            let _ = child.kill().await;
        }
        let _ = std::fs::remove_file(&socket);
        result
    }
}
