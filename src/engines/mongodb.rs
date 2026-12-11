use std::num::NonZeroU16;

use async_trait::async_trait;
use tokio::{fs, process::Child};

use crate::core::{
    browse::{BrowseFeatures, BrowseKind, BrowseObject, Container, Grid, RowRequest},
    config::{EngineId, InstanceConfig},
    config_edit::{Field, Kind, Syntax},
    downloader::ArchiveFormat,
    engine::{
        Channel, ConnectionInfo, DbEngine, EngineResult, InstallProgress, Release, engine_command,
        major_minor,
    },
};

use super::{mongo_browse, portable, process};

/// Dari yang terbaru.
pub(super) const RELEASES: &[Release] = &[
    Release::new(
        "9.0.9",
        Channel::Stable,
        950,
        "ca8fc7941378a7a18aeffcdf02761b13da0d5affc87972354e42fcdb4463efb8",
    ),
    Release::new(
        "8.0.40",
        Channel::Stable,
        773,
        "24f564e8287ffde78bf7504452ca077f81e3f9f80412fac52b278691da9b2720",
    ),
    Release::new(
        "7.0.50",
        Channel::Stable,
        610,
        "7f38e36c17d83b3cdb41298c559c6cff5175ca2e984d3a6618ba4ff0262e9868",
    ),
    Release::new(
        "6.0.30",
        Channel::Stable,
        515,
        "dbe6989de4a4e6a1d335d872cade9e5a7f6301e778ea9cbd7f81347eb9efa2c9",
    ),
    Release::new(
        "5.0.35",
        Channel::Stable,
        370,
        "f45fae230af831c4edf3d63c6da63ee5c3973601a83ed9bcfb15c112a8131644",
    ),
];

fn url(version: &str) -> String {
    format!("https://fastdl.mongodb.org/windows/mongodb-windows-x86_64-{version}.zip")
}
const SERVER: &str = "bin/mongod.exe";
const DEFAULT_CONFIG: &str = "\
# MongoDB configuration managed by DB Run.
# bindIp, port and dbPath are passed on the command line by DB Run and override this file.
# Restart MongoDB to apply changes.

systemLog:
  verbosity: 0
#storage:
#  wiredTiger:
#    engineConfig:
#      cacheSizeGB: 1
";

/// Berkas konfigurasi disimpan di samping folder data, karena folder data itu sendiri adalah `dbPath`.
fn config_path(config: &InstanceConfig) -> Option<std::path::PathBuf> {
    let name = config.data_dir.file_name()?.to_string_lossy().into_owned();
    Some(config.data_dir.parent()?.join(format!("{name}.dbrun.yaml")))
}

pub struct MongoDb;

const FIELDS: &[Field] = &[
    Field {
        key: "systemLog.verbosity",
        label: "Log verbosity",
        tip: "0 logs informational messages only. Higher values add debug detail.",
        kind: Kind::Choice(&["0", "1", "2", "3", "4", "5"]),
        default: "0",
    },
    Field {
        key: "operationProfiling.mode",
        label: "Profiler",
        tip: "off records nothing, slowOp records operations slower than the threshold, all records everything.",
        kind: Kind::Choice(&["off", "slowOp", "all"]),
        default: "off",
    },
    Field {
        key: "operationProfiling.slowOpThresholdMs",
        label: "Slow operation threshold (ms)",
        tip: "Operations slower than this are logged as slow.",
        kind: Kind::Number {
            min: 0.0,
            max: 2147483647.0,
            integer: true,
        },
        default: "100",
    },
    Field {
        key: "storage.wiredTiger.engineConfig.cacheSizeGB",
        label: "WiredTiger cache (GB)",
        tip: "Memory for the storage engine cache. Defaults to about half of RAM.",
        kind: Kind::Number {
            min: 0.25,
            max: 1024.0,
            integer: false,
        },
        default: "",
    },
    Field {
        key: "net.maxIncomingConnections",
        label: "Max connections",
        tip: "Maximum number of simultaneous incoming connections.",
        kind: Kind::Number {
            min: 1.0,
            max: 65536.0,
            integer: true,
        },
        default: "65536",
    },
];

#[async_trait]
impl DbEngine for MongoDb {
    fn id(&self) -> EngineId {
        EngineId::MongoDb
    }

    fn default_port(&self) -> NonZeroU16 {
        NonZeroU16::new(27017).unwrap()
    }

    fn releases(&self) -> &'static [Release] {
        RELEASES
    }

    /// MongoDB menaikkan feature compatibility version per seri (`8.0`, `7.0`) dan menolak downgrade.
    fn data_key(&self, version: &str) -> String {
        major_minor(version)
    }

    async fn install(
        &self,
        config: &InstanceConfig,
        release: &Release,
        progress: &(dyn Fn(InstallProgress) + Send + Sync),
    ) -> EngineResult<()> {
        portable::require_windows_x64()?;
        portable::install(
            &config.binary_dir,
            &url(release.version),
            ArchiveFormat::Zip,
            Some(release.sha256),
            &[SERVER],
            progress,
        )
        .await
    }

    async fn init(&self, config: &InstanceConfig) -> EngineResult<()> {
        fs::create_dir_all(&config.data_dir).await?;
        Ok(())
    }

    async fn start(&self, config: &InstanceConfig) -> EngineResult<Child> {
        portable::require_windows_x64()?;
        self.init(config).await?;
        let settings =
            config_path(config).ok_or_else(|| crate::i18n::t("The data folder is invalid"))?;
        portable::write_if_missing(&settings, DEFAULT_CONFIG).await?;

        let mut command = engine_command(config.binary_dir.join(SERVER));
        command
            .arg("--config")
            .arg(&settings)
            .args(["--bind_ip", "127.0.0.1", "--port"])
            .arg(config.port.to_string())
            .arg("--dbpath")
            .arg(&config.data_dir);
        Ok(process::spawn_server(&mut command)?)
    }

    fn config_file(&self, config: &InstanceConfig) -> Option<std::path::PathBuf> {
        config
            .data_dir
            .is_dir()
            .then(|| config_path(config))
            .flatten()
    }

    async fn default_config(&self, _config: &InstanceConfig) -> EngineResult<String> {
        Ok(DEFAULT_CONFIG.to_owned())
    }

    fn config_hint(&self) -> Option<&'static str> {
        Some(
            "DB Run sets the bind address, port and data path on the command line, so they override this file.",
        )
    }

    fn config_syntax(&self) -> Option<Syntax> {
        Some(Syntax::Yaml)
    }

    fn config_fields(&self) -> &'static [Field] {
        FIELDS
    }

    fn client_command(&self, config: &InstanceConfig) -> Option<String> {
        Some(format!("mongosh \"mongodb://127.0.0.1:{}\"", config.port))
    }

    async fn stop(&self, _config: &InstanceConfig, pid: u32) -> EngineResult<()> {
        process::terminate(pid).await
    }

    fn connection_info(&self, config: &InstanceConfig) -> EngineResult<ConnectionInfo> {
        Ok(portable::connection(config, "mongodb", None, "/"))
    }

    fn browse_features(&self) -> Option<BrowseFeatures> {
        Some(BrowseFeatures {
            kind: BrowseKind::Mongo,
            console: true,
            containers: true,
            where_filter: true,
            sorting: true,
        })
    }

    async fn browse_containers(&self, config: &InstanceConfig) -> EngineResult<Vec<Container>> {
        mongo_browse::containers(config).await
    }

    async fn browse_objects(
        &self,
        config: &InstanceConfig,
        container: &str,
        search: &str,
    ) -> EngineResult<Vec<BrowseObject>> {
        mongo_browse::objects(config, container, search).await
    }

    async fn browse_rows(
        &self,
        config: &InstanceConfig,
        container: &str,
        object: &BrowseObject,
        request: &RowRequest,
    ) -> EngineResult<Grid> {
        mongo_browse::rows(config, container, object, request).await
    }

    async fn browse_structure(
        &self,
        config: &InstanceConfig,
        container: &str,
        object: &BrowseObject,
    ) -> EngineResult<Grid> {
        mongo_browse::structure(config, container, object).await
    }

    async fn run_console(
        &self,
        config: &InstanceConfig,
        container: &str,
        input: &str,
    ) -> EngineResult<Grid> {
        mongo_browse::console(config, container, input).await
    }

    async fn run_console_read_only(
        &self,
        config: &InstanceConfig,
        container: &str,
        input: &str,
    ) -> EngineResult<Grid> {
        mongo_browse::console_read_only(config, container, input).await
    }
}
