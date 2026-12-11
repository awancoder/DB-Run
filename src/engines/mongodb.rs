use std::num::NonZeroU16;

use async_trait::async_trait;
use tokio::{fs, process::Child};

use crate::core::{
    browse::{BrowseFeatures, BrowseKind, BrowseObject, Container, Grid, RowRequest},
    config::{EngineId, InstanceConfig},
    config_edit::{Field, Kind, Syntax},
    downloader::ArchiveFormat,
    engine::{
        Catalog, Channel, ConnectionInfo, DbEngine, EngineResult, InstallProgress, Release,
        engine_command, major_minor,
    },
};

use super::{mongo_browse, portable, process};

/// Dari yang terbaru.
const WINDOWS_X64: &[Release] = &[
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

const LINUX_X64: &[Release] = &[
    Release::new(
        "9.0.9",
        Channel::Stable,
        150,
        "e7a4e090f012b2d9f44c4c9f5f035100e1833ea4aa0f2bf5419b52b335cb052c",
    ),
    Release::new(
        "8.0.40",
        Channel::Stable,
        101,
        "c2ae5e16cecb334833ba4bd476fbad3e1b12c5bf2015fe0ce1328aed3364910d",
    ),
    Release::new(
        "7.0.50",
        Channel::Stable,
        83,
        "20e41e252946c63f97edbf111d7d19b1c9cde3dcce52c8228226bb5b7cacd729",
    ),
    Release::new(
        "6.0.30",
        Channel::Stable,
        70,
        "073e3e5b9515deaaa9de9c0a35794f33ea94c86eb158ade68c68661377087fad",
    ),
];

const LINUX_ARM64: &[Release] = &[
    Release::new(
        "9.0.9",
        Channel::Stable,
        140,
        "54e97fc3de99b2d89e1221d44fe4113b223e30931dd5dc791e5ace9dd3b28083",
    ),
    Release::new(
        "8.0.40",
        Channel::Stable,
        95,
        "b43b73c90f589bc3a736c321508855ece83b291037e5edf6a22dc62dc32a5ae1",
    ),
    Release::new(
        "7.0.50",
        Channel::Stable,
        78,
        "e061ce89e7f8a43768698c524df487ac7af0e381bd350579aaf861ed99fac427",
    ),
    Release::new(
        "6.0.30",
        Channel::Stable,
        66,
        "0e60e0942204929dcc083a225a7806b91b28783d3ecec1bf9623fea313c7b788",
    ),
];

const MACOS_ARM64: &[Release] = &[
    Release::new(
        "9.0.9",
        Channel::Stable,
        129,
        "7d56e21e2f1bc5557baac54baeb77ee43886f4201dff68a7f202178b67145a7c",
    ),
    Release::new(
        "8.0.40",
        Channel::Stable,
        78,
        "fce61aed3543cbd0cf1578130742b2df21d384bc7ceae3a310f2109c716bf015",
    ),
    Release::new(
        "7.0.50",
        Channel::Stable,
        70,
        "1f1b71e1d8b288de8d854ca38f7a176d1d024dfb1fffe2015e11857232599097",
    ),
];

const MACOS_X64: &[Release] = &[
    Release::new(
        "9.0.9",
        Channel::Stable,
        136,
        "de77f5502b2b723cc05214af525024f4f965a3637083d34da8f8b2af7b111fb7",
    ),
    Release::new(
        "8.0.40",
        Channel::Stable,
        85,
        "bb835285f84ad9e477c2272e8a33a0772941739a9174f02717047f9f8ea1060b",
    ),
    Release::new(
        "7.0.50",
        Channel::Stable,
        73,
        "af1eaf8756bff55d56c1b9a3436d3ca8a6065ecc33ad47c9f8d4efddd46a485a",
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

/// Download address and archive format of a version for this platform.
fn package(version: &str) -> (String, ArchiveFormat) {
    use crate::core::platform::{CURRENT, Platform};
    let (path, format) = match CURRENT {
        Some(Platform::LinuxArm64) => (
            format!("linux/mongodb-linux-aarch64-ubuntu2204-{version}.tgz"),
            ArchiveFormat::TarGz,
        ),
        Some(Platform::MacosArm64) => (
            format!("osx/mongodb-macos-arm64-{version}.tgz"),
            ArchiveFormat::TarGz,
        ),
        Some(Platform::MacosX64) => (
            format!("osx/mongodb-macos-x86_64-{version}.tgz"),
            ArchiveFormat::TarGz,
        ),
        Some(Platform::LinuxX64) => (
            format!("linux/mongodb-linux-x86_64-ubuntu2204-{version}.tgz"),
            ArchiveFormat::TarGz,
        ),
        _ => (
            format!("windows/mongodb-windows-x86_64-{version}.zip"),
            ArchiveFormat::Zip,
        ),
    };
    (format!("https://fastdl.mongodb.org/{path}"), format)
}
const SERVER: &str = exe!("bin/mongod");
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
        portable::require_supported()?;
        let (url, format) = package(release.version);
        portable::install(
            &config.binary_dir,
            &url,
            format,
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
        portable::require_supported()?;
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
