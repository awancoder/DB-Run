//! Elasticsearch: paket resmi dari Elastic (JDK sudah ikut), dijalankan sebagai node tunggal
//! yang hanya mendengarkan 127.0.0.1 dengan keamanan dimatikan, seperti Qdrant.

use std::{
    ffi::OsStr,
    fs, io,
    num::NonZeroU16,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use async_trait::async_trait;
use tokio::{fs as async_fs, process::Child};

use crate::core::{
    browse::{BrowseFeatures, BrowseKind, BrowseObject, Container, Grid, RowRequest},
    config::{EngineId, InstanceConfig},
    config_edit::{Field, Kind, Syntax},
    downloader::ArchiveFormat,
    engine::{
        Catalog, Channel, ConnectionInfo, DbEngine, EngineResult, InstallProgress, Release,
        engine_command, major,
    },
};

use super::{elastic_client as client, portable, process};

/// Dari yang terbaru. Hanya rilis yang sudah terbit di artifacts.elastic.co; Elastic tidak
/// menerbitkan paket macOS Intel untuk versi-versi ini (404 di artifacts.elastic.co).
const WINDOWS_X64: &[Release] = &[
    Release::new(
        "9.6.0",
        Channel::Stable,
        627,
        "ba62b40d468a1b51d62e75fef0d7c22a67aa9da5f709b5159bc492a7c2e4d6ab",
    ),
    Release::new(
        "8.19.26",
        Channel::Stable,
        497,
        "a171304a326d1f1471090b9933946585824b6307a620336cda95049025c09091",
    ),
];

const LINUX_X64: &[Release] = &[
    Release::new(
        "9.6.0",
        Channel::Stable,
        812,
        "d873efa7669b6c423e791c2a38aa3438cd844a7ab09de920d3c56146ba84da70",
    ),
    Release::new(
        "8.19.26",
        Channel::Stable,
        647,
        "741c011c33155a0a5257174366284762f2f5f838c781ec828f01763b2f52dafc",
    ),
];

const LINUX_ARM64: &[Release] = &[
    Release::new(
        "9.6.0",
        Channel::Stable,
        667,
        "785cfde79d6cd51590060c33068635994287432193d45e22ff3b22f690afaabb",
    ),
    Release::new(
        "8.19.26",
        Channel::Stable,
        505,
        "e9eb0a1aaa1bfbe46533f7de3d75e735e0ed429ab6c6d7e4afbd8576f38a7959",
    ),
];

const MACOS_ARM64: &[Release] = &[
    Release::new(
        "9.6.0",
        Channel::Stable,
        617,
        "a22995a48002d07ea397e89c17a7362d58d1a583ee096fd4c694ca0ef8edbc91",
    ),
    Release::new(
        "8.19.26",
        Channel::Stable,
        489,
        "86af3709c3618ab46fad7646ad86da27e839d83d29b84c2f2e60e67d48a8b921",
    ),
];

pub(super) const CATALOG: Catalog = Catalog {
    windows_x64: WINDOWS_X64,
    linux_x64: LINUX_X64,
    linux_arm64: LINUX_ARM64,
    macos_arm64: MACOS_ARM64,
    macos_x64: &[],
};
pub(super) const RELEASES: &[Release] = CATALOG.current();

/// Berkas pengaturan, relatif terhadap folder data.
const SETTINGS_FILE: &str = "config/elasticsearch.yml";
const HEAP_FILE: &str = "config/jvm.options.d/dbrun.options";
const SETTINGS: &str = "\
# Elasticsearch configuration managed by DB Run.
# DB Run sets the port and the folders through the DBRUN_ES_* variables below, so keep them.
# Restart Elasticsearch to apply changes.
cluster:
  name: dbrun
node:
  name: dbrun-node
path:
  data: ${DBRUN_ES_DATA}
  logs: ${DBRUN_ES_LOGS}
http:
  host: 127.0.0.1
  port: ${DBRUN_ES_PORT}
transport:
  host: 127.0.0.1
discovery:
  type: single-node
xpack:
  security:
    enabled: false
    enrollment:
      enabled: false
  ml:
    enabled: false
ingest:
  geoip:
    downloader:
      enabled: false
";
/// Tanpa ini Elasticsearch mengambil separuh RAM komputer.
const HEAP: &str = "\
# JVM heap for Elasticsearch, set by DB Run. Raise both values for large indices.
-Xms512m
-Xmx512m
";

pub struct Elasticsearch;

const FIELDS: &[Field] = &[
    Field {
        key: "cluster.name",
        label: "Cluster name",
        tip: "Name of the cluster this node belongs to.",
        kind: Kind::Text,
        default: "dbrun",
    },
    Field {
        key: "action.auto_create_index",
        label: "Create indices automatically",
        tip: "Create an index when a document is written to one that does not exist.",
        kind: Kind::Toggle {
            on: "true",
            off: "false",
        },
        default: "true",
    },
    Field {
        key: "http.max_content_length",
        label: "Max request size",
        tip: "Largest HTTP request body Elasticsearch accepts, for example 100mb.",
        kind: Kind::Text,
        default: "100mb",
    },
    Field {
        key: "ingest.geoip.downloader.enabled",
        label: "Download GeoIP databases",
        tip: "Let Elasticsearch download GeoIP databases from Elastic in the background.",
        kind: Kind::Toggle {
            on: "true",
            off: "false",
        },
        default: "false",
    },
];

#[async_trait]
impl DbEngine for Elasticsearch {
    fn id(&self) -> EngineId {
        EngineId::Elasticsearch
    }

    fn default_port(&self) -> NonZeroU16 {
        NonZeroU16::new(9200).expect("Elasticsearch's HTTP port is nonzero")
    }

    fn releases(&self) -> &'static [Release] {
        RELEASES
    }

    /// Elasticsearch membaca data versi lama dalam satu seri mayor, tetapi tidak bisa turun versi.
    fn data_key(&self, version: &str) -> String {
        major(version)
    }

    async fn install(
        &self,
        config: &InstanceConfig,
        release: &Release,
        progress: &(dyn Fn(InstallProgress) + Send + Sync),
    ) -> EngineResult<()> {
        let (platform, format, launcher) = release_asset()?;
        let extension = match format {
            ArchiveFormat::Zip => "zip",
            _ => "tar.gz",
        };
        let url = format!(
            "https://artifacts.elastic.co/downloads/elasticsearch/elasticsearch-{}-{platform}.{extension}",
            release.version
        );
        portable::install(
            &config.binary_dir,
            &url,
            format,
            Some(release.sha256),
            &[launcher, "config/jvm.options"],
            progress,
        )
        .await
    }

    async fn init(&self, config: &InstanceConfig) -> EngineResult<()> {
        async_fs::create_dir_all(&config.data_dir).await?;
        let binaries = config.binary_dir.clone();
        let data = config.data_dir.clone();
        tokio::task::spawn_blocking(move || prepare_config(&binaries, &data)).await??;
        Ok(())
    }

    fn config_file(&self, config: &InstanceConfig) -> Option<PathBuf> {
        Some(config.data_dir.join(SETTINGS_FILE))
    }

    async fn default_config(&self, _config: &InstanceConfig) -> EngineResult<String> {
        Ok(SETTINGS.to_owned())
    }

    fn config_hint(&self) -> Option<&'static str> {
        Some(
            "DB Run sets the port and folders through the DBRUN_ES_ variables in this file. Keep them. Memory is set in config/jvm.options.d/dbrun.options.",
        )
    }

    async fn start(&self, config: &InstanceConfig) -> EngineResult<Child> {
        let (_, _, launcher) = release_asset()?;
        let launcher = plain(&config.binary_dir.join(launcher))?;
        self.init(config).await?;
        let data_dir = plain(&config.data_dir)?;

        let mut command = engine_command(&launcher);
        // Pengaturan dari lingkungan pengguna tidak boleh membelokkan node ini.
        for (name, _) in std::env::vars_os() {
            let key = name.to_string_lossy().to_ascii_uppercase();
            if key.starts_with("ES_") || key.starts_with("DBRUN_ES_") || key == "JAVA_HOME" {
                command.env_remove(name);
            }
        }
        command
            .current_dir(plain(&config.binary_dir)?)
            .env("ES_PATH_CONF", data_dir.join("config"))
            .env("DBRUN_ES_DATA", data_dir.join("data"))
            .env("DBRUN_ES_LOGS", data_dir.join("logs"))
            .env("DBRUN_ES_PORT", config.port.to_string())
            // Node tunggal untuk pengembangan: tanpa ini disk besar yang sisa ruangnya di bawah
            // headroom 150 GB (default Elasticsearch) membuat shard tidak bisa dialokasikan dan
            // kluster tidak pernah hijau. Lewat argumen (bukan berkas) supaya instalasi lama ikut.
            .args([
                "-E",
                "cluster.routing.allocation.disk.threshold_enabled=false",
            ]);

        // Sesi DB Run di latar depan menangani Ctrl+C dan mengirim SIGTERM sendiri.
        #[cfg(unix)]
        command.process_group(0);

        Ok(process::spawn_server(&mut command)?)
    }

    /// Server menyimpan data lalu berhenti beberapa detik; flush besar bisa lebih lama.
    fn shutdown_timeout(&self) -> Duration {
        STOP_TIMEOUT
    }

    async fn stop(&self, _config: &InstanceConfig, pid: u32) -> EngineResult<()> {
        stop_tree(pid).await
    }

    fn config_syntax(&self) -> Option<Syntax> {
        Some(Syntax::Yaml)
    }

    fn config_fields(&self) -> &'static [Field] {
        FIELDS
    }

    fn web_url(&self, config: &InstanceConfig) -> Option<String> {
        Some(format!("http://127.0.0.1:{}", config.port))
    }

    fn client_command(&self, config: &InstanceConfig) -> Option<String> {
        Some(format!(
            "curl http://127.0.0.1:{}/_cat/indices?v",
            config.port
        ))
    }

    fn connection_info(&self, config: &InstanceConfig) -> EngineResult<ConnectionInfo> {
        Ok(portable::connection(config, "http", None, ""))
    }

    fn browse_features(&self) -> Option<BrowseFeatures> {
        Some(BrowseFeatures {
            kind: BrowseKind::Elastic,
            console: true,
            containers: false,
            where_filter: true,
            sorting: false,
        })
    }

    async fn browse_containers(&self, _config: &InstanceConfig) -> EngineResult<Vec<Container>> {
        Ok(vec![Container {
            name: String::new(),
            detail: None,
        }])
    }

    async fn browse_objects(
        &self,
        config: &InstanceConfig,
        _container: &str,
        search: &str,
    ) -> EngineResult<Vec<BrowseObject>> {
        client::indices(&client::Api::new(config)?, search).await
    }

    async fn browse_rows(
        &self,
        config: &InstanceConfig,
        _container: &str,
        object: &BrowseObject,
        request: &RowRequest,
    ) -> EngineResult<Grid> {
        client::documents(&client::Api::new(config)?, &object.name, request).await
    }

    async fn browse_structure(
        &self,
        config: &InstanceConfig,
        _container: &str,
        object: &BrowseObject,
    ) -> EngineResult<Grid> {
        client::structure(&client::Api::new(config)?, &object.name).await
    }

    async fn run_console(
        &self,
        config: &InstanceConfig,
        _container: &str,
        input: &str,
    ) -> EngineResult<Grid> {
        client::console(&client::Api::new(config)?, input, false).await
    }

    async fn run_console_read_only(
        &self,
        config: &InstanceConfig,
        _container: &str,
        input: &str,
    ) -> EngineResult<Grid> {
        client::console(&client::Api::new(config)?, input, true).await
    }
}

/// Batas total henti, dipakai manajer. Penghentian paksa oleh `stop_tree` terjadi lebih awal.
const STOP_TIMEOUT: Duration = Duration::from_secs(45);
const FORCE_AFTER: Duration = Duration::from_secs(40);

/// Hentikan Elasticsearch dengan rapi. Peluncur Java memulai server JVM sebagai proses anak lewat
/// pipa, dan server menutup dirinya sendiri (menyimpan data lalu keluar) begitu peluncurnya
/// hilang. Sinyal Ctrl+C di Windows tidak sampai ke server, jadi peluncurnya yang dihentikan, lalu
/// ditunggu sampai seluruh pohon proses habis supaya port sudah bebas saat fungsi ini kembali.
pub(super) async fn stop_tree(root: u32) -> EngineResult<()> {
    let tree = tokio::task::spawn_blocking(move || signal_launcher(root)).await?;
    wait_tree(tree).await
}

/// Seperti [`stop_tree`], tetapi di Windows lebih dulu mengirim Ctrl+C ke setiap JVM di pohonnya.
/// Neo4j diluncurkan lewat .bat, PowerShell, Java peluncur, lalu Java server; Java memberi tiap
/// proses anak console tersembunyinya sendiri, jadi mematikan paksa peluncur membiarkan JVM server
/// hidup sampai dimatikan paksa di akhir batas waktu (sekitar 40 detik, tanpa penutupan rapi).
/// Ctrl+C ke console JVM server membuatnya menjalankan hook penutupnya.
pub(super) async fn stop_tree_console(root: u32) -> EngineResult<()> {
    #[cfg(windows)]
    {
        let javas = tokio::task::spawn_blocking(move || java_descendants(root)).await?;
        let mut asked = false;
        for pid in javas.iter().rev() {
            // Hanya yang punya console sendiri berdua dengan pembantu yang bisa dituju; lainnya
            // (peluncur yang berbagi console dengan skrip) menyusul begitu servernya selesai.
            asked |= super::process::terminate(*pid).await.is_ok();
        }
        if asked {
            let tree = tokio::task::spawn_blocking(move || descendants(root)).await?;
            return wait_tree(tree).await;
        }
    }
    stop_tree(root).await
}

async fn wait_tree(tree: Vec<u32>) -> EngineResult<()> {
    let started = Instant::now();
    loop {
        let waiting = tree.clone();
        let alive = tokio::task::spawn_blocking(move || alive_among(&waiting)).await?;
        if alive.is_empty() {
            return Ok(());
        }
        if started.elapsed() >= FORCE_AFTER {
            tokio::task::spawn_blocking(move || kill_all(&alive)).await?;
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

fn is_java(process: &sysinfo::Process) -> bool {
    process
        .exe()
        .and_then(Path::file_stem)
        .is_some_and(|stem| stem.eq_ignore_ascii_case("java"))
}

/// PID proses Java di pohon `root`, urut dari akar ke daun.
#[cfg(windows)]
fn java_descendants(root: u32) -> Vec<u32> {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

    let Ok(mut system) = System::new() else {
        return Vec::new();
    };
    system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet),
    );
    crate::core::usage::process_tree(&system, Pid::from_u32(root))
        .into_iter()
        .filter(|pid| system.process(*pid).is_some_and(is_java))
        .map(Pid::as_u32)
        .collect()
}

/// Semua PID turunan `root`, selain `root` sendiri (yang ditunggu pemiliknya).
#[cfg(windows)]
fn descendants(root: u32) -> Vec<u32> {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

    let Ok(mut system) = System::new() else {
        return Vec::new();
    };
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    crate::core::usage::process_tree(&system, Pid::from_u32(root))
        .into_iter()
        .map(Pid::as_u32)
        .filter(|pid| *pid != root)
        .collect()
}

/// Minta peluncur Java berhenti. Hasilnya semua PID turunan `root` (selain `root` sendiri, yang
/// ditunggu pemiliknya) untuk ditunggu sampai habis.
fn signal_launcher(root: u32) -> Vec<u32> {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, Signal, System, UpdateKind};

    let Ok(mut system) = System::new() else {
        return Vec::new();
    };
    system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet),
    );
    let tree = crate::core::usage::process_tree(&system, Pid::from_u32(root));
    // Pohon dibaca BFS dari akar, jadi Java pertama adalah peluncur; tanpa Java, akarnya sendiri.
    let launcher = tree
        .iter()
        .filter_map(|pid| system.process(*pid))
        .find(|process| is_java(process))
        .or_else(|| system.process(Pid::from_u32(root)));
    if let Some(process) = launcher
        && process.kill_with(Signal::Term) != Some(true)
    {
        process.kill();
    }
    tree.into_iter()
        .map(Pid::as_u32)
        .filter(|pid| *pid != root)
        .collect()
}

fn alive_among(pids: &[u32]) -> Vec<u32> {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessStatus, ProcessesToUpdate, System};

    let Ok(mut system) = System::new() else {
        return Vec::new();
    };
    let targets: Vec<Pid> = pids.iter().copied().map(Pid::from_u32).collect();
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&targets),
        true,
        ProcessRefreshKind::nothing(),
    );
    pids.iter()
        .copied()
        .filter(|pid| {
            system
                .process(Pid::from_u32(*pid))
                .is_some_and(|process| process.status() != ProcessStatus::Zombie)
        })
        .collect()
}

fn kill_all(pids: &[u32]) {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

    let Ok(mut system) = System::new() else {
        return;
    };
    let targets: Vec<Pid> = pids.iter().copied().map(Pid::from_u32).collect();
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&targets),
        true,
        ProcessRefreshKind::nothing(),
    );
    for pid in targets {
        if let Some(process) = system.process(pid) {
            process.kill();
        }
    }
}

/// (nama platform di URL, format arsip, peluncur relatif terhadap folder paket)
fn release_asset() -> EngineResult<(&'static str, ArchiveFormat, &'static str)> {
    use std::env::consts::{ARCH, OS};

    Ok(match (OS, ARCH) {
        ("windows", "x86_64") => (
            "windows-x86_64",
            ArchiveFormat::Zip,
            "bin/elasticsearch.bat",
        ),
        ("linux", "x86_64") => ("linux-x86_64", ArchiveFormat::TarGz, "bin/elasticsearch"),
        ("linux", "aarch64") => ("linux-aarch64", ArchiveFormat::TarGz, "bin/elasticsearch"),
        ("macos", "aarch64") => ("darwin-aarch64", ArchiveFormat::TarGz, "bin/elasticsearch"),
        _ => {
            return Err(crate::tf!(
                "The Elasticsearch package is not available for {os} {arch}",
                os = OS,
                arch = ARCH
            )
            .into());
        }
    })
}

/// Jalur tanpa awalan `\\?\` Windows: Java tidak mengenalinya.
fn plain(path: &Path) -> io::Result<PathBuf> {
    let absolute = std::path::absolute(path)?;
    let text = absolute.to_string_lossy();
    Ok(match text.strip_prefix(r"\\?\") {
        Some(rest) => PathBuf::from(rest),
        None => absolute,
    })
}

/// Siapkan `config/` milik instance: salinan berkas bawaan paket (jvm.options, log4j2) lalu
/// pengaturan DB Run. Berkas yang sudah ada tidak ditimpa supaya ubahan pengguna bertahan.
fn prepare_config(binaries: &Path, data: &Path) -> io::Result<()> {
    let target = data.join("config");
    if !target.join("jvm.options").is_file() {
        copy_missing(&binaries.join("config"), &target)?;
    }
    for (relative, content) in [(SETTINGS_FILE, SETTINGS), (HEAP_FILE, HEAP)] {
        let path = data.join(relative);
        if !path.exists() {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(&path, content)?;
        }
    }
    Ok(())
}

fn copy_missing(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let destination = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_missing(&entry.path(), &destination)?;
        } else if !destination.exists() && entry.file_name() != OsStr::new("elasticsearch.yml") {
            fs::copy(entry.path(), &destination)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_form_edits_the_nested_yaml_in_place() {
        use crate::core::config_edit::{get, set};

        for field in FIELDS {
            let value = if matches!(field.kind, Kind::Toggle { .. }) {
                "true"
            } else {
                "other"
            };
            let text = set(Syntax::Yaml, SETTINGS, field, value);
            assert_eq!(
                get(Syntax::Yaml, &text, field).as_deref(),
                Some(value),
                "{}",
                field.key
            );
            // Pengaturan bawaan tidak bergeser dan tidak terduplikasi.
            assert_eq!(text.matches("${DBRUN_ES_PORT}").count(), 1);
        }
        assert_eq!(
            get(Syntax::Yaml, SETTINGS, &FIELDS[0]).as_deref(),
            Some("dbrun")
        );
    }

    #[test]
    fn prepare_config_copies_package_files_once_and_keeps_user_edits() {
        let root = tempfile::tempdir().unwrap();
        let binaries = root.path().join("bin");
        let data = root.path().join("data");
        fs::create_dir_all(binaries.join("config/jvm.options.d")).unwrap();
        fs::write(binaries.join("config/jvm.options"), "-Dx=1").unwrap();
        fs::write(binaries.join("config/log4j2.properties"), "a=b").unwrap();
        fs::write(binaries.join("config/elasticsearch.yml"), "# stock").unwrap();

        prepare_config(&binaries, &data).unwrap();
        assert_eq!(
            fs::read_to_string(data.join("config/jvm.options")).unwrap(),
            "-Dx=1"
        );
        assert!(data.join("config/log4j2.properties").is_file());
        assert_eq!(
            fs::read_to_string(data.join(SETTINGS_FILE)).unwrap(),
            SETTINGS
        );
        assert_eq!(fs::read_to_string(data.join(HEAP_FILE)).unwrap(), HEAP);

        fs::write(data.join(SETTINGS_FILE), "cluster:\n  name: mine\n").unwrap();
        prepare_config(&binaries, &data).unwrap();
        assert_eq!(
            fs::read_to_string(data.join(SETTINGS_FILE)).unwrap(),
            "cluster:\n  name: mine\n"
        );
    }

    #[cfg(windows)]
    #[test]
    fn plain_paths_lose_the_windows_verbatim_prefix() {
        assert_eq!(
            plain(Path::new(r"\\?\C:\data")).unwrap(),
            PathBuf::from(r"C:\data")
        );
    }
}
