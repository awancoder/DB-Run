use std::{num::NonZeroU16, time::Duration};

use async_trait::async_trait;
use tokio::process::Child;

use crate::core::{
    browse::{
        BrowseFeatures, BrowseKind, BrowseObject, Container, Grid, MAX_GRID_ROWS, MAX_OUTPUT_BYTES,
        RowRequest,
    },
    config::{EngineId, InstanceConfig},
    config_edit::{Field, Kind, Syntax},
    downloader::ArchiveFormat,
    engine::{
        AdminFeatures, Catalog, Channel, ConnectionInfo, DatabaseEntry, DbEngine, EngineResult,
        Extension, InstallProgress, Release, engine_command, major, valid_identifier,
    },
};

use crate::i18n::t;

use super::{
    portable, process,
    sqlgrid::{self, Dialect, PsqlOutput},
};

/// Batas waktu satu panggilan klien data; lewat dari ini klien dihentikan.
const CLIENT_TIMEOUT: Duration = Duration::from_secs(30);
/// Menghitung baris bisa lama pada tabel besar; hitungan yang tak selesai hanya mengosongkan total.
const COUNT_TIMEOUT: Duration = Duration::from_secs(10);
/// Selisih batas server terhadap batas klien.
const SERVER_MARGIN: Duration = Duration::from_secs(2);

/// Dari yang terbaru. Berkas EDB selalu memakai revisi paket `-1`.
const WINDOWS_X64: &[Release] = &[
    Release::new(
        "19.0",
        Channel::Stable,
        65,
        "bc397f1e58f018e364262074c2e9d960f6169e7436892dbe6e73313d1bb201ff",
    ),
    Release::new(
        "18.7",
        Channel::Stable,
        372,
        "ead0bbc27fb678fa24dcf86b738981323042abd073c744103bf7f3aed23f9a33",
    ),
    Release::new(
        "17.12",
        Channel::Stable,
        368,
        "a2cd8a774389347b70be7748ac4a37ef43cb6ee539c5fc3e85ae264b15e4a04c",
    ),
    Release::new(
        "16.16",
        Channel::Stable,
        361,
        "5c0d06f3d26a929ecb36dd931409f1e51a4181355794a259b90aae8bffc57a9f",
    ),
    Release::new(
        "15.20",
        Channel::Stable,
        359,
        "6fbe06a1c3d63494baa7a76ad6426968fa5b6cfdd37fbfd5c2febd3be748eb09",
    ),
    Release::new(
        "14.25",
        Channel::Stable,
        354,
        "f48930bc4de670c8b75be546a1dafd9062ef54807bb81731c75d41acdbdb936d",
    ),
];

const LINUX_X64: &[Release] = &[
    Release::new(
        "19.0",
        Channel::Stable,
        39,
        "ec7044fb9e2f1126383a869e463c8028d403d161c6a4a88501f43ca64112b623",
    ),
    Release::new(
        "18.7",
        Channel::Stable,
        39,
        "53ca01952cb581145e4fb16b6b3b675da345a82879f350707b9f65863a0642f4",
    ),
    Release::new(
        "17.12",
        Channel::Stable,
        38,
        "af316b6e42266ec0a153bdc9194e0b1b5f12c9ce4f0b13d9a96dfca77d9aaecc",
    ),
    Release::new(
        "16.16",
        Channel::Stable,
        38,
        "f668fbc685cdcb71d6a82f57035bed7d97b059e2d8a1d3adf317ec36c5e861d2",
    ),
    Release::new(
        "15.20",
        Channel::Stable,
        37,
        "2eec5422941fc12339d86c18542753a6b3ca6822149b18d036a05717d5f58e26",
    ),
    Release::new(
        "14.25",
        Channel::Stable,
        29,
        "1eec1ed02ee719ba18ebcfbcb536eea76fa543c0f21b1e5cc4c9b089bd7e44bb",
    ),
];

const LINUX_ARM64: &[Release] = &[
    Release::new(
        "19.0",
        Channel::Stable,
        38,
        "256ae47d0e9e0e6e22586643e10ed554b54d5679b6f401ef63d09a0fbc3368d2",
    ),
    Release::new(
        "18.7",
        Channel::Stable,
        38,
        "6fcf45163aa044fe58597885b0e27c4b1614c53ad088d4d0ebbbfdf5df510eaf",
    ),
    Release::new(
        "17.12",
        Channel::Stable,
        38,
        "9b3ca376cbdecb297711f9b09bfe834ae0f7c231042de58b7cb4bb2c0a526301",
    ),
    Release::new(
        "16.16",
        Channel::Stable,
        37,
        "05f13472e1da9df11e801fc7b1ad92408ba02fb6af7f7cbaffd346934a5e5b0a",
    ),
    Release::new(
        "15.20",
        Channel::Stable,
        37,
        "e53127a4c665c2a9e3f4c4d32cb01cb23d393706e2a86b7151d570e9d55d17cb",
    ),
    Release::new(
        "14.25",
        Channel::Stable,
        28,
        "c18314d8ff6f44b7b2f2558bd4faec70026d396e04722e8b97f9178ace0ad45c",
    ),
];

const MACOS_ARM64: &[Release] = &[
    Release::new(
        "19.0",
        Channel::Stable,
        86,
        "3165a453906bb345f54e189f65db828a76d60e7696191afd26fca6dc73ba51a4",
    ),
    Release::new(
        "18.7",
        Channel::Stable,
        85,
        "86456c0ed99d2466524eaa074db6580cf7d748b91042e252c83eaca9a9d216e7",
    ),
    Release::new(
        "17.12",
        Channel::Stable,
        86,
        "2f752033b208f9a6a12ef64a9ee23bf19149cff160841980db1e221bf7d24809",
    ),
    Release::new(
        "16.16",
        Channel::Stable,
        85,
        "b7f002d554cd8a916d189e24b8f885d088b7909bb6d2de092f82c10274cb8251",
    ),
    Release::new(
        "15.20",
        Channel::Stable,
        35,
        "b4f28bbbcb5f195df3f84b5ad9ab8ee60d0fab44e60fdf4b1036f0c7e1451a79",
    ),
    Release::new(
        "14.25",
        Channel::Stable,
        26,
        "35e191e6a20a86f9eb2a1b9d091ba0b6b5cad51fcbf5627080055194b1418871",
    ),
];

const MACOS_X64: &[Release] = &[
    Release::new(
        "19.0",
        Channel::Stable,
        89,
        "f255a9c1a3489b4125794c7d2221ff6d82466d5da24876a3a9655c5a596e2efd",
    ),
    Release::new(
        "18.7",
        Channel::Stable,
        88,
        "9cd649259d6bf4af60a235e772c83853df215b63f4c1967c2eed7f9376aefb89",
    ),
    Release::new(
        "17.12",
        Channel::Stable,
        89,
        "34ba0eca0f15776b4ab9a07b2decc6fb0b1910a57870ad7d7dacb7399b43c9bd",
    ),
    Release::new(
        "16.16",
        Channel::Stable,
        88,
        "6bcc3f98c76fdb4b52bf4e59781308ea996058941566579a0961b3a25626b6bb",
    ),
    Release::new(
        "15.20",
        Channel::Stable,
        36,
        "271f3cd94dedd576a6c4a48bb8da02382cffcca3f8112984facf79596aaaf68a",
    ),
    Release::new(
        "14.25",
        Channel::Stable,
        27,
        "ddb521888f8a3868d4ec48b23d07f936acec1a7109d891ef10ed9b19a8742116",
    ),
];

pub(super) const CATALOG: Catalog = Catalog {
    windows_x64: WINDOWS_X64,
    linux_x64: LINUX_X64,
    linux_arm64: LINUX_ARM64,
    macos_arm64: MACOS_ARM64,
    macos_x64: MACOS_X64,
};
pub(super) const RELEASES: &[Release] = CATALOG.current();

/// Download address and archive format of a version for this platform. Windows uses the EDB
/// package; the others use the relocatable builds from theseus-rs/postgresql-binaries.
fn package(version: &str) -> (String, ArchiveFormat) {
    #[cfg(windows)]
    {
        (
            format!(
                "https://get.enterprisedb.com/postgresql/postgresql-{version}-1-windows-x64-binaries.zip"
            ),
            ArchiveFormat::Zip,
        )
    }
    #[cfg(not(windows))]
    {
        use crate::core::platform::{CURRENT, Platform};
        let target = match CURRENT {
            Some(Platform::LinuxArm64) => "aarch64-unknown-linux-gnu",
            Some(Platform::MacosArm64) => "aarch64-apple-darwin",
            Some(Platform::MacosX64) => "x86_64-apple-darwin",
            _ => "x86_64-unknown-linux-gnu",
        };
        (
            format!(
                "https://github.com/theseus-rs/postgresql-binaries/releases/download/{version}.0/postgresql-{version}.0-{target}.tar.gz"
            ),
            ArchiveFormat::TarGz,
        )
    }
}
const INITDB: &str = exe!("bin/initdb");
const SERVER: &str = exe!("bin/postgres");
const CONTROL: &str = exe!("bin/pg_ctl");
const INITIALIZED: &str = "store/PG_VERSION";
const CONFIG_FILE: &str = "store/postgresql.conf";
const CONFIG_SAMPLE: &str = "share/postgresql.conf.sample";

pub struct Postgres;

const CLIENT: &str = exe!("bin/psql");

const FIELDS: &[Field] = &[
    Field {
        key: "max_connections",
        label: "Max connections",
        tip: "Maximum number of simultaneous client connections. Requires a restart.",
        kind: Kind::Number {
            min: 1.0,
            max: 262143.0,
            integer: true,
        },
        default: "100",
    },
    Field {
        key: "shared_buffers",
        label: "Shared buffers",
        tip: "Memory used for caching data, for example 256MB. About 25% of RAM is a common choice.",
        kind: Kind::Text,
        default: "128MB",
    },
    Field {
        key: "work_mem",
        label: "Work memory",
        tip: "Memory for each sort or hash operation before spilling to disk, for example 16MB.",
        kind: Kind::Text,
        default: "4MB",
    },
    Field {
        key: "maintenance_work_mem",
        label: "Maintenance memory",
        tip: "Memory for VACUUM and index builds, for example 128MB.",
        kind: Kind::Text,
        default: "64MB",
    },
    Field {
        key: "effective_cache_size",
        label: "Effective cache size",
        tip: "Planner's estimate of the memory available for caching, for example 2GB.",
        kind: Kind::Text,
        default: "4GB",
    },
    Field {
        key: "log_min_duration_statement",
        label: "Slow query log (ms)",
        tip: "Log statements that run longer than this many milliseconds. 0 logs all, -1 disables.",
        kind: Kind::Number {
            min: -1.0,
            max: 2147483647.0,
            integer: true,
        },
        default: "-1",
    },
    Field {
        key: "log_statement",
        label: "Log statements",
        tip: "Which SQL statements are written to the log.",
        kind: Kind::Choice(&["none", "ddl", "mod", "all"]),
        default: "none",
    },
    Field {
        key: "log_connections",
        label: "Log connections",
        tip: "Write each new connection to the log.",
        kind: Kind::Toggle {
            on: "on",
            off: "off",
        },
        default: "off",
    },
    Field {
        key: "timezone",
        label: "Time zone",
        tip: "Time zone for displaying timestamps, for example Asia/Jakarta or UTC.",
        kind: Kind::QuotedText,
        default: "",
    },
];

fn sql_literal(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

impl Postgres {
    /// Jalankan SQL lewat psql sebagai `postgres`. Hasil: baris dipisah tab.
    async fn psql(
        &self,
        config: &InstanceConfig,
        database: &str,
        sql: &str,
    ) -> EngineResult<Vec<Vec<String>>> {
        let password = portable::read_password(&config.data_dir)?;
        let output = process::output(
            engine_command(config.binary_dir.join(CLIENT))
                .env("PGPASSWORD", &password)
                .env("PGCONNECT_TIMEOUT", "5")
                .env("PGCLIENTENCODING", "UTF8")
                .args(["-X", "-q", "-A", "-t", "-F", "\t", "-v", "ON_ERROR_STOP=1"])
                .args(["-h", "127.0.0.1", "-U", "postgres", "-p"])
                .arg(config.port.to_string())
                .args(["-d", database, "-f", "-"]),
            t("PostgreSQL command"),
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

    /// Jalankan SQL untuk klien data: keluaran terstruktur (lihat `sqlgrid`), dibatasi ukuran dan
    /// waktu. `read_only` mencegah perintah yang disusun dari masukan pengguna (mis. filter)
    /// mengubah data. Galat server dikembalikan apa adanya, tanpa awalan `psql:<stdin>:N:`.
    async fn run(
        &self,
        config: &InstanceConfig,
        database: &str,
        sql: &str,
        read_only: bool,
        timeout: Duration,
    ) -> EngineResult<Run> {
        let password = portable::read_password(&config.data_dir)?;
        let database = if database.is_empty() {
            "postgres"
        } else {
            database
        };
        // Server menghentikan kueri sedikit lebih awal; klien baru dihentikan bila server pun tak menjawab.
        let mut options = format!(
            "-c statement_timeout={}",
            timeout.saturating_sub(SERVER_MARGIN).as_millis()
        );
        if read_only {
            options.push_str(" -c default_transaction_read_only=on");
        }
        let captured = process::capture(
            engine_command(config.binary_dir.join(CLIENT))
                .env("PGPASSWORD", &password)
                .env("PGCONNECT_TIMEOUT", "5")
                .env("PGCLIENTENCODING", "UTF8")
                .env("PGOPTIONS", options)
                // Lewat lingkungan, bukan `-d`: `-d` menganggap nilai berisi `=` sebagai string koneksi.
                .env("PGDATABASE", database)
                .args(["-X", "-A", "-0", "-F", sqlgrid::PSQL_FIELD_SEP])
                .arg("-P")
                .arg(format!("null={}", sqlgrid::PSQL_NULL))
                .args([
                    "-v",
                    "ON_ERROR_STOP=1",
                    "-h",
                    "127.0.0.1",
                    "-U",
                    "postgres",
                    "-p",
                ])
                .arg(config.port.to_string())
                .args(["-f", "-"]),
            t("PostgreSQL command"),
            Some(&password),
            Some(sql),
            MAX_OUTPUT_BYTES,
            timeout,
        )
        .await?;
        if !captured.success && !captured.truncated {
            return Err(sqlgrid::clean_psql_error(&captured.stderr).into());
        }
        Ok(Run {
            output: sqlgrid::parse_psql(&captured.stdout, captured.truncated),
            truncated: captured.truncated,
        })
    }

    /// Hasil berbaris pertama dari `sql` (kosong bila tidak ada).
    async fn first_grid(
        &self,
        config: &InstanceConfig,
        database: &str,
        sql: &str,
    ) -> EngineResult<Grid> {
        let run = self
            .run(config, database, sql, true, CLIENT_TIMEOUT)
            .await?;
        Ok(run.output.grids.into_iter().next().unwrap_or_default())
    }
}

/// Keluaran satu panggilan `psql`.
struct Run {
    output: PsqlOutput,
    /// Keluaran melewati `MAX_OUTPUT_BYTES` dan dipotong.
    truncated: bool,
}

fn cell(row: &[Option<String>], index: usize) -> Option<&str> {
    row.get(index)?.as_deref()
}

/// Nama tabel berkutip `"schema"."nama"`; schema kosong dianggap `public`.
fn qualified(object: &BrowseObject) -> String {
    let schema = object
        .schema
        .as_deref()
        .filter(|schema| !schema.is_empty())
        .unwrap_or("public");
    format!(
        "{}.{}",
        sqlgrid::quote_ident(Dialect::Postgres, schema),
        sqlgrid::quote_ident(Dialect::Postgres, &object.name)
    )
}

/// Kolom, tipe, nullable, default, dan ringkasan kunci/indeks satu tabel. `@S@` dan `@T@` diganti
/// literal schema dan nama tabel.
const STRUCTURE_SQL: &str = "\
SELECT a.attname, format_type(a.atttypid, a.atttypmod), \
       CASE WHEN a.attnotnull THEN 'NO' ELSE 'YES' END, \
       pg_get_expr(d.adbin, d.adrelid), \
       COALESCE((SELECT string_agg(k.label, ', ' ORDER BY k.rank, k.label) FROM ( \
           SELECT CASE WHEN i.indisprimary THEN 1 WHEN i.indisunique THEN 2 ELSE 3 END AS rank, \
                  CASE WHEN i.indisprimary THEN 'PRIMARY KEY' WHEN i.indisunique THEN 'UNIQUE' ELSE 'INDEX' END AS label \
             FROM pg_index i WHERE i.indrelid = a.attrelid AND a.attnum = ANY (i.indkey) \
           UNION \
           SELECT 4, 'FOREIGN KEY -> ' || cf.relname || '(' || af.attname || ')' \
             FROM pg_constraint c \
             JOIN pg_class cf ON cf.oid = c.confrelid \
             JOIN pg_attribute af ON af.attrelid = c.confrelid AND af.attnum = c.confkey[array_position(c.conkey, a.attnum)] \
            WHERE c.contype = 'f' AND c.conrelid = a.attrelid AND a.attnum = ANY (c.conkey) \
       ) k), '') \
FROM pg_attribute a \
LEFT JOIN pg_attrdef d ON d.adrelid = a.attrelid AND d.adnum = a.attnum \
WHERE a.attrelid = (SELECT c.oid FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
                    WHERE n.nspname = @S@ AND c.relname = @T@) \
  AND a.attnum > 0 AND NOT a.attisdropped \
ORDER BY a.attnum;";

#[async_trait]
impl DbEngine for Postgres {
    fn id(&self) -> EngineId {
        EngineId::Postgres
    }

    fn default_port(&self) -> NonZeroU16 {
        NonZeroU16::new(5432).unwrap()
    }

    fn releases(&self) -> &'static [Release] {
        RELEASES
    }

    /// Format data PostgreSQL hanya kompatibel dalam satu versi mayor.
    fn data_key(&self, version: &str) -> String {
        major(version)
    }

    async fn install(
        &self,
        config: &InstanceConfig,
        release: &Release,
        progress: &(dyn Fn(InstallProgress) + Send + Sync),
    ) -> EngineResult<()> {
        portable::require_supported()?;
        // The bundled Linux libraries need glibc 2.36 (Debian 12, Ubuntu 24.04).
        portable::require_glibc(2, 36)?;
        let (url, format) = package(release.version);
        portable::install(
            &config.binary_dir,
            &url,
            format,
            Some(release.sha256),
            &[INITDB, SERVER, CONTROL],
            progress,
        )
        .await
    }

    async fn init(&self, config: &InstanceConfig) -> EngineResult<()> {
        portable::require_supported()?;
        let Some(instance) = portable::NewInstance::prepare(&config.data_dir, INITIALIZED)? else {
            return Ok(());
        };
        process::checked_output(
            engine_command(config.binary_dir.join(INITDB))
                .args([
                    "--username=postgres",
                    "--auth=scram-sha-256",
                    "--locale=C",
                    "--encoding=UTF8",
                ])
                .arg("--pwfile")
                .arg(instance.password_path())
                .arg("-D")
                .arg(instance.data_path()),
            t("PostgreSQL initialization"),
            Some(&instance.password),
        )
        .await?;
        instance.commit(&config.data_dir, INITIALIZED)
    }

    async fn start(&self, config: &InstanceConfig) -> EngineResult<Child> {
        portable::require_supported()?;
        // PostgreSQL refuses to start when the data folder is open to other users, which can
        // happen after a restore from an older backup that did not keep permissions.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let store = config.data_dir.join("store");
            if store.is_dir() {
                std::fs::set_permissions(&store, std::fs::Permissions::from_mode(0o700))?;
            }
        }
        let mut command = engine_command(config.binary_dir.join(SERVER));
        command
            .arg("-D")
            .arg(config.data_dir.join("store"))
            .args(["-h", "127.0.0.1", "-p"])
            .arg(config.port.to_string());
        Ok(process::spawn_server(&mut command)?)
    }

    async fn stop(&self, config: &InstanceConfig, _pid: u32) -> EngineResult<()> {
        process::checked_output(
            engine_command(config.binary_dir.join(CONTROL))
                .args(["stop", "-m", "fast", "-W", "-D"])
                .arg(config.data_dir.join("store")),
            t("Stopping PostgreSQL"),
            None,
        )
        .await
    }

    fn config_file(&self, config: &InstanceConfig) -> Option<std::path::PathBuf> {
        config
            .data_dir
            .join(INITIALIZED)
            .is_file()
            .then(|| config.data_dir.join(CONFIG_FILE))
    }

    /// Isi awal hasil initdb (disalin sebelum pertama kali diubah); cadangannya contoh bawaan PostgreSQL.
    async fn default_config(&self, config: &InstanceConfig) -> EngineResult<String> {
        let mut original = config.data_dir.join(CONFIG_FILE).into_os_string();
        original.push(crate::core::manager::ORIGINAL_SUFFIX);
        if let Ok(text) = tokio::fs::read_to_string(&original).await {
            return Ok(text);
        }
        Ok(tokio::fs::read_to_string(config.binary_dir.join(CONFIG_SAMPLE)).await?)
    }

    fn config_hint(&self) -> Option<&'static str> {
        Some(
            "DB Run sets the listen address and port on the command line, so they override this file.",
        )
    }

    fn config_syntax(&self) -> Option<Syntax> {
        Some(Syntax::Equals)
    }

    fn config_fields(&self) -> &'static [Field] {
        FIELDS
    }

    fn admin_features(&self) -> AdminFeatures {
        AdminFeatures {
            databases: true,
            password: true,
            extensions: true,
        }
    }

    async fn list_databases(&self, config: &InstanceConfig) -> EngineResult<Vec<DatabaseEntry>> {
        let rows = self
            .psql(
                config,
                "postgres",
                "SELECT datname, pg_database_size(datname) FROM pg_database WHERE NOT datistemplate AND datallowconn ORDER BY datname;",
            )
            .await?;
        Ok(rows
            .into_iter()
            .filter_map(|row| {
                let name = row.first()?.clone();
                Some(DatabaseEntry {
                    system: name == "postgres",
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
        self.psql(config, "postgres", &format!("CREATE DATABASE \"{name}\";"))
            .await?;
        Ok(())
    }

    async fn drop_database(&self, config: &InstanceConfig, name: &str) -> EngineResult<()> {
        if !valid_identifier(name) || name == "postgres" {
            return Err(t("This database cannot be deleted").into());
        }
        self.psql(
            config,
            "postgres",
            &format!("DROP DATABASE \"{name}\" WITH (FORCE);"),
        )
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
        self.psql(
            config,
            "postgres",
            &format!("ALTER USER postgres PASSWORD {};", sql_literal(password)),
        )
        .await?;
        portable::write_password(&config.data_dir, password)
    }

    async fn list_extensions(
        &self,
        config: &InstanceConfig,
        database: &str,
    ) -> EngineResult<Vec<Extension>> {
        if !valid_identifier(database) {
            return Err(t("Invalid database name").into());
        }
        let rows = self
            .psql(
                config,
                database,
                "SELECT name, default_version, COALESCE(installed_version, ''), COALESCE(comment, '') FROM pg_available_extensions ORDER BY name;",
            )
            .await?;
        Ok(rows
            .into_iter()
            .filter_map(|row| {
                Some(Extension {
                    name: row.first()?.clone(),
                    version: row.get(1)?.clone(),
                    installed: row.get(2).is_some_and(|installed| !installed.is_empty()),
                    comment: row.get(3).cloned().unwrap_or_default(),
                })
            })
            .collect())
    }

    async fn set_extension(
        &self,
        config: &InstanceConfig,
        database: &str,
        name: &str,
        enabled: bool,
    ) -> EngineResult<()> {
        if !valid_identifier(database) || !valid_identifier(name) {
            return Err(t("Invalid database name").into());
        }
        let sql = if enabled {
            format!("CREATE EXTENSION IF NOT EXISTS \"{name}\";")
        } else {
            format!("DROP EXTENSION IF EXISTS \"{name}\";")
        };
        self.psql(config, database, &sql).await?;
        Ok(())
    }

    fn client_command(&self, config: &InstanceConfig) -> Option<String> {
        let password = portable::read_password(&config.data_dir).ok()?;
        Some(format!(
            "psql \"postgresql://postgres:{password}@127.0.0.1:{}/postgres\"",
            config.port
        ))
    }

    fn client_environment(&self, config: &InstanceConfig) -> EngineResult<Vec<(String, String)>> {
        Ok(vec![
            (
                "PGPASSWORD".into(),
                portable::read_password(&config.data_dir)?,
            ),
            ("PGHOST".into(), "127.0.0.1".into()),
            ("PGPORT".into(), config.port.to_string()),
            ("PGUSER".into(), "postgres".into()),
            ("PGDATABASE".into(), "postgres".into()),
        ])
    }

    fn bin_dir(&self) -> Option<&'static str> {
        Some("bin")
    }

    fn connection_info(&self, config: &InstanceConfig) -> EngineResult<ConnectionInfo> {
        let password = portable::read_password(&config.data_dir)?;
        let info = portable::connection(
            config,
            "postgresql",
            Some(("postgres", password)),
            "/postgres",
        );
        Ok(portable::with_jdbc(info, "postgresql", "/postgres"))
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

    async fn browse_containers(&self, config: &InstanceConfig) -> EngineResult<Vec<Container>> {
        let grid = self
            .first_grid(
                config,
                "postgres",
                "SELECT datname, pg_database_size(datname) FROM pg_database \
                 WHERE NOT datistemplate AND datallowconn ORDER BY datname;",
            )
            .await?;
        Ok(grid
            .rows
            .iter()
            .filter_map(|row| {
                Some(Container {
                    name: cell(row, 0)?.to_owned(),
                    detail: cell(row, 1)
                        .and_then(|size| size.parse().ok())
                        .map(sqlgrid::human_size),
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
                " AND c.relname ILIKE {} ESCAPE '{}'",
                sqlgrid::like_contains(Dialect::Postgres, search),
                sqlgrid::LIKE_ESCAPE
            )
        };
        // Perkiraan baris dari statistik (`reltuples`); -1 berarti belum pernah dianalisis.
        let sql = format!(
            "SELECT n.nspname, c.relname, \
                    CASE c.relkind WHEN 'v' THEN 'view' WHEN 'm' THEN 'matview' ELSE 'table' END, \
                    CASE WHEN c.relkind = 'v' OR c.reltuples < 0 THEN NULL ELSE c.reltuples::bigint END \
             FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
             WHERE c.relkind IN ('r', 'p', 'v', 'm', 'f') \
               AND n.nspname <> 'information_schema' AND n.nspname !~ '^pg_'{filter} \
             ORDER BY n.nspname, c.relname LIMIT {MAX_GRID_ROWS};"
        );
        let grid = self.first_grid(config, container, &sql).await?;
        Ok(grid
            .rows
            .iter()
            .filter_map(|row| {
                Some(BrowseObject {
                    schema: Some(cell(row, 0)?.to_owned()),
                    name: cell(row, 1)?.to_owned(),
                    kind: cell(row, 2)?.to_owned(),
                    rows: sqlgrid::parse_estimate(row.get(3)?.as_ref()),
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
        let table = qualified(object);
        let page = sqlgrid::page_sql(Dialect::Postgres, &table, request)?;
        let count = sqlgrid::count_sql(Dialect::Postgres, &table, request)?;
        // Total persis lewat COUNT(*): benar lebih penting daripada cepat, juga tanpa filter
        // (`reltuples` hanya perkiraan). Pada tabel sangat besar hitungan bisa melewati
        // COUNT_TIMEOUT; halaman tetap tampil dan total dikosongkan.
        let (rows, total) = tokio::join!(
            self.run(config, container, &page, true, CLIENT_TIMEOUT),
            self.run(config, container, &count, true, COUNT_TIMEOUT)
        );
        let run = rows?;
        let mut grid = run.output.grids.into_iter().next().unwrap_or_default();
        grid.truncated |= run.truncated;
        grid.total = total
            .ok()
            .and_then(|run| {
                run.output
                    .grids
                    .first()
                    .and_then(|grid| sqlgrid::first_cell(grid).cloned())
            })
            .and_then(|count| count.parse().ok());
        Ok(grid)
    }

    async fn browse_structure(
        &self,
        config: &InstanceConfig,
        container: &str,
        object: &BrowseObject,
    ) -> EngineResult<Grid> {
        let schema = object
            .schema
            .as_deref()
            .filter(|schema| !schema.is_empty())
            .unwrap_or("public");
        let sql = STRUCTURE_SQL
            .replace("@S@", &sqlgrid::literal(Dialect::Postgres, schema))
            .replace("@T@", &sqlgrid::literal(Dialect::Postgres, &object.name));
        let mut grid = self.first_grid(config, container, &sql).await?;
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
    /// dari tag perintah terakhir (`3 rows affected`, `CREATE TABLE`) atau `OK`.
    async fn run_console(
        &self,
        config: &InstanceConfig,
        container: &str,
        input: &str,
    ) -> EngineResult<Grid> {
        sqlgrid::check_console_input(Dialect::Postgres, input)?;
        self.console(config, container, input, false).await
    }

    /// Hanya SQL baca, dua lapis: pemeriksaan teks lalu transaksi `READ ONLY` eksplisit di server
    /// (sesi juga `default_transaction_read_only`). Transaksi tidak bisa dibuat baca-tulis lagi
    /// setelah kueri pertama, dan `COMMIT`/`SET` ditolak pemeriksaan teks.
    async fn run_console_read_only(
        &self,
        config: &InstanceConfig,
        container: &str,
        input: &str,
    ) -> EngineResult<Grid> {
        sqlgrid::check_console_input(Dialect::Postgres, input)?;
        sqlgrid::check_read_only(Dialect::Postgres, input)?;
        let wrapped = format!("BEGIN READ ONLY;\n{input}\n;\nROLLBACK;\n");
        self.console(config, container, &wrapped, true).await
    }
}

impl Postgres {
    async fn console(
        &self,
        config: &InstanceConfig,
        container: &str,
        sql: &str,
        read_only: bool,
    ) -> EngineResult<Grid> {
        let run = self
            .run(config, container, sql, read_only, CLIENT_TIMEOUT)
            .await?;
        let mut output = run.output;
        if let Some(mut grid) = output.grids.pop() {
            grid.truncated |= run.truncated;
            return Ok(grid);
        }
        Ok(Grid::message(output.tags.pop().map_or_else(
            || t("OK").to_owned(),
            |tag| sqlgrid::describe_tag(&tag),
        )))
    }
}
