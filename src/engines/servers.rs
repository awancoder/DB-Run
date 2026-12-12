//! Spesifikasi server yang dijalankan lewat [`Generic`](super::generic::Generic). Versi, ukuran,
//! dan SHA-256 di sini diambil dari rilis resmi masing-masing proyek (GitHub, dl.influxdata.com,
//! dist.neo4j.org, dl.typesense.org, Maven Central); SHA-256 GitHub berasal dari digest aset
//! rilis, sisanya dihitung dari unduhan penuh.

use std::{ffi::OsString, fs, io, path::Path};

use crate::core::{
    config::{EngineId, InstanceConfig},
    downloader::ArchiveFormat,
    engine::{Catalog, Channel, Release},
    platform::{self, Platform},
};

use super::generic::{Context, DataKey, Launch, Package, Spec, Stop, connection, offset};

/// Daftar server di platform ini yang berasal dari spesifikasi.
pub fn specs() -> [&'static Spec; 14] {
    [
        &CLICKHOUSE,
        &DOLT,
        &DRAGONFLY,
        &H2,
        &HSQLDB,
        &INFLUXDB,
        &MEILISEARCH,
        &NATS,
        &NEO4J,
        &RQLITE,
        &SURREALDB,
        &TYPESENSE,
        &VICTORIAMETRICS,
        &WEAVIATE,
    ]
}

const fn release(version: &'static str, size_mib: u32, sha256: &'static str) -> Release {
    Release::new(version, Channel::Stable, size_mib, sha256)
}

fn path_arg(prefix: &str, path: &Path) -> OsString {
    let mut argument = OsString::from(prefix);
    argument.push(path);
    argument
}

/// Jalur dengan garis miring biasa, untuk nilai yang ditulis ke berkas pengaturan dan URL.
fn slashed(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn url(repo: &str, tag: &str, asset: &str) -> String {
    format!("https://github.com/{repo}/releases/download/{tag}/{asset}")
}

fn curl(config: &InstanceConfig, path: &str) -> String {
    format!("curl http://127.0.0.1:{}{path}", config.port)
}

fn local_url(config: &InstanceConfig, path: &str) -> String {
    format!("http://127.0.0.1:{}{path}", config.port)
}

// ---- ClickHouse (Apache-2.0) -----------------------------------------------------------------
// Tidak ada build Windows; Linux dari paket `clickhouse-common-static`, macOS berkas tunggal.

const CLICKHOUSE_VERSION: &str = "26.9.53.10";
const CLICKHOUSE_LINUX_X64: &[Release] = &[release(
    CLICKHOUSE_VERSION,
    241,
    "b07b947e14427ec89407b2451a3c2b095bf46fb58c42219bbf3aca0115d9b21d",
)];
const CLICKHOUSE_LINUX_ARM64: &[Release] = &[release(
    CLICKHOUSE_VERSION,
    218,
    "c7d185a457152f22dec86ee01fa14acc84101bf3e44d11350325ef215c65053a",
)];
const CLICKHOUSE_MACOS_ARM64: &[Release] = &[release(
    CLICKHOUSE_VERSION,
    174,
    "3cc7f1335341ac5ca3dbd73b760810fc948c124138b5c21c3ee3fd2e856b3241",
)];
const CLICKHOUSE_MACOS_X64: &[Release] = &[release(
    CLICKHOUSE_VERSION,
    183,
    "9e77360eea805ebb02a1d66f3985b2c757990b4673ee58ed26b2834c3074104b",
)];
pub const CLICKHOUSE_CATALOG: Catalog = Catalog {
    windows_x64: &[],
    linux_x64: CLICKHOUSE_LINUX_X64,
    linux_arm64: CLICKHOUSE_LINUX_ARM64,
    macos_arm64: CLICKHOUSE_MACOS_ARM64,
    macos_x64: CLICKHOUSE_MACOS_X64,
};

fn clickhouse_package(version: &str) -> Option<Package> {
    let tag = format!("v{version}-stable");
    let (asset, format) = match platform::CURRENT? {
        Platform::WindowsX64 => return None,
        Platform::LinuxX64 => (
            format!("clickhouse-common-static-{version}-amd64.tgz"),
            ArchiveFormat::TarGz,
        ),
        Platform::LinuxArm64 => (
            format!("clickhouse-common-static-{version}-arm64.tgz"),
            ArchiveFormat::TarGz,
        ),
        Platform::MacosArm64 => (
            "clickhouse-macos-aarch64".to_owned(),
            ArchiveFormat::File("clickhouse"),
        ),
        Platform::MacosX64 => (
            "clickhouse-macos".to_owned(),
            ArchiveFormat::File("clickhouse"),
        ),
    };
    Some(Package {
        url: url("ClickHouse/ClickHouse", &tag, &asset),
        format,
    })
}

#[cfg(target_os = "macos")]
const CLICKHOUSE_EXE: &str = "clickhouse";
#[cfg(not(target_os = "macos"))]
const CLICKHOUSE_EXE: &str = "usr/bin/clickhouse";

fn clickhouse_native_port(http: u16) -> u16 {
    offset(http, 877)
}

/// ClickHouse tidak membuat folder datanya sendiri; tanpa ini ia keluar dengan "Cannot open file
/// …/data/status". Dipanggil juga untuk folder data baru saat reset.
fn clickhouse_prepare(c: &Context) -> io::Result<()> {
    for name in ["data", "tmp", "user_files"] {
        fs::create_dir_all(c.data_dir.join(name))?;
    }
    Ok(())
}

fn clickhouse_launch(c: &Context) -> Launch {
    let path = |name: &str| {
        let mut text = slashed(&c.data_dir.join(name));
        text.push('/');
        text
    };
    Launch::new(c.executable.clone()).args([
        "server".to_owned(),
        "--".to_owned(),
        format!("--path={}", path("data")),
        format!("--tmp_path={}", path("tmp")),
        format!("--user_files_path={}", path("user_files")),
        "--listen_host=127.0.0.1".to_owned(),
        format!("--http_port={}", c.port),
        format!("--tcp_port={}", clickhouse_native_port(c.port)),
        "--logger.console=1".to_owned(),
        // Tanpa laporan crash ke server ClickHouse, dan koneksi HTTP yang menganggur cepat
        // ditutup supaya penghentian tidak menunggu klien yang lupa menutup koneksinya.
        "--send_crash_reports.enabled=false".to_owned(),
        "--keep_alive_timeout=3".to_owned(),
    ])
}

static CLICKHOUSE: Spec = Spec {
    id: EngineId::ClickHouse,
    port: 8123,
    catalog: &CLICKHOUSE_CATALOG,
    data_key: DataKey::MajorMinor,
    package: clickhouse_package,
    executable: CLICKHOUSE_EXE,
    java: false,
    secret: false,
    prepare: Some(clickhouse_prepare),
    setup: None,
    launch: clickhouse_launch,
    stop: Stop::Signal,
    stop_seconds: 30,
    connection: |config, _| {
        connection(
            config,
            "http",
            Some(("default", "")),
            "",
            Some(&format!("clickhouse://127.0.0.1:{}", config.port)),
        )
    },
    web_url: Some(|config| local_url(config, "/play")),
    client_command: Some(|config, _| {
        format!(
            "clickhouse client --host 127.0.0.1 --port {}",
            clickhouse_native_port(config.port.get())
        )
    }),
    extra_ports: |port| vec![clickhouse_native_port(port)],
    logs: &[],
};

// ---- Dolt (Apache-2.0): server SQL berprotokol MySQL dengan riwayat versi -------------------

const DOLT_VERSION: &str = "2.8.2";
const DOLT_WINDOWS_X64: &[Release] = &[release(
    DOLT_VERSION,
    38,
    "ae03ec0a30769e3b6bb1a155c17b7bec01106786f08f043fbe4f80c652499390",
)];
const DOLT_LINUX_X64: &[Release] = &[release(
    DOLT_VERSION,
    42,
    "a92c7ea40c2def513bebf505dd9f8a1fb2bb617ba86268f6fb3ea246ced70ce8",
)];
const DOLT_LINUX_ARM64: &[Release] = &[release(
    DOLT_VERSION,
    39,
    "a02e267effacdee9b17e2e8a16e96157926f3b2846ad64158ecdb1113d681164",
)];
const DOLT_MACOS_ARM64: &[Release] = &[release(
    DOLT_VERSION,
    39,
    "0552638497caeb2faf3ca1546e245a496ae63e6bf2953fbb51fa6123f3b91622",
)];
const DOLT_MACOS_X64: &[Release] = &[release(
    DOLT_VERSION,
    42,
    "dc26028ba0d23350e56cac9ad459a222587f8e1080266585c5e53ac4d64fb193",
)];
pub const DOLT_CATALOG: Catalog = Catalog {
    windows_x64: DOLT_WINDOWS_X64,
    linux_x64: DOLT_LINUX_X64,
    linux_arm64: DOLT_LINUX_ARM64,
    macos_arm64: DOLT_MACOS_ARM64,
    macos_x64: DOLT_MACOS_X64,
};

fn dolt_package(version: &str) -> Option<Package> {
    let (asset, format) = match platform::CURRENT? {
        Platform::WindowsX64 => ("dolt-windows-amd64.zip", ArchiveFormat::Zip),
        Platform::LinuxX64 => ("dolt-linux-amd64.tar.gz", ArchiveFormat::TarGz),
        Platform::LinuxArm64 => ("dolt-linux-arm64.tar.gz", ArchiveFormat::TarGz),
        Platform::MacosArm64 => ("dolt-darwin-arm64.tar.gz", ArchiveFormat::TarGz),
        Platform::MacosX64 => ("dolt-darwin-amd64.tar.gz", ArchiveFormat::TarGz),
    };
    Some(Package {
        url: url("dolthub/dolt", &format!("v{version}"), asset),
        format,
    })
}

#[cfg(windows)]
const DOLT_EXE: &str = "bin/dolt.exe";
#[cfg(not(windows))]
const DOLT_EXE: &str = "bin/dolt";

fn dolt_prepare(c: &Context) -> io::Result<()> {
    fs::create_dir_all(c.data_dir.join("databases"))?;
    fs::create_dir_all(c.data_dir.join("root"))
}

fn dolt_launch(c: &Context) -> Launch {
    let databases = c.data_dir.join("databases");
    let mut launch = Launch::new(c.executable.clone())
        .args(["sql-server", "--host=127.0.0.1"])
        .args([format!("--port={}", c.port)])
        .args([path_arg("--data-dir=", &databases)])
        .env("DOLT_ROOT_PATH", c.data_dir.join("root"))
        // Tanpa ini Dolt menelurkan proses `dolt send-metrics` (telemetri) yang bertahan setelah
        // server berhenti, lalu dikira server yatim oleh DB Run.
        .env("DOLT_DISABLE_EVENT_FLUSH", "1");
    launch.cwd = Some(databases);
    launch
}

static DOLT: Spec = Spec {
    id: EngineId::Dolt,
    port: 3308,
    catalog: &DOLT_CATALOG,
    data_key: DataKey::Major,
    package: dolt_package,
    executable: DOLT_EXE,
    java: false,
    secret: false,
    prepare: Some(dolt_prepare),
    setup: None,
    launch: dolt_launch,
    stop: Stop::Signal,
    stop_seconds: 15,
    connection: |config, _| {
        connection(
            config,
            "mysql",
            Some(("root", "")),
            "/",
            Some(&format!("mysql://127.0.0.1:{}/", config.port)),
        )
    },
    web_url: None,
    client_command: Some(|config, _| {
        format!(
            "mysql --protocol=tcp -h 127.0.0.1 -P {} -u root",
            config.port
        )
    }),
    extra_ports: |_| Vec::new(),
    logs: &[],
};

// ---- DragonflyDB (BSL-1.1): pengganti Redis, hanya Linux --------------------------------------

const DRAGONFLY_VERSION: &str = "2.2.0";
const DRAGONFLY_LINUX_X64: &[Release] = &[release(
    DRAGONFLY_VERSION,
    17,
    "532f86e3a6b6ba87bad41a2600640f7b589d627200a074a26da6da558bec11d8",
)];
const DRAGONFLY_LINUX_ARM64: &[Release] = &[release(
    DRAGONFLY_VERSION,
    16,
    "2b445556e03cb56df3e3410c36d8c35992d0ac7a8519f8bacbf2383bac50c4f6",
)];
pub const DRAGONFLY_CATALOG: Catalog = Catalog {
    windows_x64: &[],
    linux_x64: DRAGONFLY_LINUX_X64,
    linux_arm64: DRAGONFLY_LINUX_ARM64,
    macos_arm64: &[],
    macos_x64: &[],
};

fn dragonfly_package(version: &str) -> Option<Package> {
    let asset = match platform::CURRENT? {
        Platform::LinuxX64 => "dragonfly-x86_64.tar.gz",
        Platform::LinuxArm64 => "dragonfly-aarch64.tar.gz",
        _ => return None,
    };
    Some(Package {
        url: url("dragonflydb/dragonfly", &format!("v{version}"), asset),
        format: ArchiveFormat::TarGz,
    })
}

#[cfg(target_arch = "aarch64")]
const DRAGONFLY_EXE: &str = "dragonfly-aarch64";
#[cfg(not(target_arch = "aarch64"))]
const DRAGONFLY_EXE: &str = "dragonfly-x86_64";

fn dragonfly_launch(c: &Context) -> Launch {
    Launch::new(c.executable.clone())
        .args([
            "--bind=127.0.0.1",
            "--proactor_threads=2",
            "--dbfilename=dump",
            // Pemeriksaan versi harian ini mengirim informasi deployment anonim.
            "--version_check=false",
        ])
        .args([format!("--port={}", c.port)])
        .args([path_arg("--dir=", &c.data_dir)])
        // Dragonfly membaca bendera dari variabel DFLY_*, jadi kata sandi tidak tampak di daftar proses.
        .env("DFLY_requirepass", c.secret.clone())
}

static DRAGONFLY: Spec = Spec {
    id: EngineId::Dragonfly,
    port: 6380,
    catalog: &DRAGONFLY_CATALOG,
    data_key: DataKey::Major,
    package: dragonfly_package,
    executable: DRAGONFLY_EXE,
    java: false,
    secret: true,
    prepare: None,
    setup: None,
    launch: dragonfly_launch,
    stop: Stop::Signal,
    stop_seconds: 15,
    connection: |config, secret| {
        let mut info = connection(config, "redis", None, "", None);
        info.password = Some(secret.to_owned());
        info.connection_string = format!("redis://:{secret}@127.0.0.1:{}", config.port);
        info
    },
    web_url: None,
    client_command: Some(|config, secret| {
        format!("redis-cli -h 127.0.0.1 -p {} -a {secret}", config.port)
    }),
    extra_ports: |_| Vec::new(),
    logs: &[],
};

// ---- H2 (MPL-2.0 / EPL-1.0) dan HSQLDB (BSD): basis data Java, memakai JRE bawaan ----------

const H2_VERSION: &str = "2.5.252";
const H2_RELEASES: &[Release] = &[release(
    H2_VERSION,
    2,
    "90b11dc413da82070ef15fc943282c1408e6ffd34fa68998335fea8603b5ff20",
)];
/// Satu jar untuk semua platform.
pub const H2_CATALOG: Catalog = Catalog {
    windows_x64: H2_RELEASES,
    linux_x64: H2_RELEASES,
    linux_arm64: H2_RELEASES,
    macos_arm64: H2_RELEASES,
    macos_x64: H2_RELEASES,
};

fn h2_package(version: &str) -> Option<Package> {
    Some(Package {
        url: url(
            "h2database/h2database",
            &format!("version-{version}"),
            &format!("h2-{version}.jar"),
        ),
        format: ArchiveFormat::File("h2.jar"),
    })
}

fn h2_prepare(c: &Context) -> io::Result<()> {
    fs::create_dir_all(c.data_dir.join("databases"))
}

fn h2_launch(c: &Context) -> Launch {
    Launch::new(c.java.clone())
        // H2 mengikat semua antarmuka kecuali diberi tahu; klien non-lokal memang ditolaknya,
        // tetapi port tidak perlu terbuka sama sekali.
        .args(["-Dh2.bindAddress=127.0.0.1", "-Xmx512m", "-cp"])
        .args([c.executable.clone().into_os_string()])
        .args(["org.h2.tools.Server", "-tcp", "-tcpPort"])
        .args([c.port.to_string()])
        // Hanya 127.0.0.1 (tanpa -tcpAllowOthers); -ifNotExists agar database dibuat saat tersambung.
        .args(["-ifNotExists", "-baseDir"])
        .args([c.data_dir.join("databases").into_os_string()])
}

static H2: Spec = Spec {
    id: EngineId::H2,
    port: 9092,
    catalog: &H2_CATALOG,
    data_key: DataKey::MajorMinor,
    package: h2_package,
    executable: "h2.jar",
    java: true,
    secret: false,
    prepare: Some(h2_prepare),
    setup: None,
    launch: h2_launch,
    stop: Stop::JavaTree,
    stop_seconds: 20,
    connection: |config, _| {
        let target = format!("h2:tcp://127.0.0.1:{}/dbrun", config.port);
        let mut info = connection(
            config,
            "jdbc:h2:tcp",
            Some(("sa", "")),
            "/dbrun",
            Some(&target),
        );
        info.connection_string = format!("jdbc:{target}");
        info
    },
    web_url: None,
    client_command: None,
    extra_ports: |_| Vec::new(),
    logs: &[],
};

const HSQLDB_VERSION: &str = "2.7.4";
const HSQLDB_RELEASES: &[Release] = &[release(
    HSQLDB_VERSION,
    2,
    "5fab2bb4384ac06b762638c8fa2740c944b8d080e4796c0c6c2af8b90dd4e5ad",
)];
pub const HSQLDB_CATALOG: Catalog = Catalog {
    windows_x64: HSQLDB_RELEASES,
    linux_x64: HSQLDB_RELEASES,
    linux_arm64: HSQLDB_RELEASES,
    macos_arm64: HSQLDB_RELEASES,
    macos_x64: HSQLDB_RELEASES,
};

fn hsqldb_package(version: &str) -> Option<Package> {
    Some(Package {
        url: format!(
            "https://repo1.maven.org/maven2/org/hsqldb/hsqldb/{version}/hsqldb-{version}.jar"
        ),
        format: ArchiveFormat::File("hsqldb.jar"),
    })
}

fn hsqldb_prepare(c: &Context) -> io::Result<()> {
    fs::create_dir_all(c.data_dir.join("databases"))
}

fn hsqldb_launch(c: &Context) -> Launch {
    let database = format!(
        "file:{}",
        slashed(&c.data_dir.join("databases").join("dbrun"))
    );
    Launch::new(c.java.clone())
        .args(["-Xmx512m", "-cp"])
        .args([c.executable.clone().into_os_string()])
        .args([
            "org.hsqldb.server.Server",
            "--address",
            "127.0.0.1",
            "--port",
        ])
        .args([c.port.to_string()])
        .args(["--database.0".to_owned(), database])
        .args(["--dbname.0", "dbrun"])
}

static HSQLDB: Spec = Spec {
    id: EngineId::Hsqldb,
    port: 9001,
    catalog: &HSQLDB_CATALOG,
    data_key: DataKey::Major,
    package: hsqldb_package,
    executable: "hsqldb.jar",
    java: true,
    secret: false,
    prepare: Some(hsqldb_prepare),
    setup: None,
    launch: hsqldb_launch,
    stop: Stop::JavaTree,
    stop_seconds: 20,
    connection: |config, _| {
        let target = format!("hsqldb:hsql://127.0.0.1:{}/dbrun", config.port);
        let mut info = connection(
            config,
            "jdbc:hsqldb:hsql",
            Some(("SA", "")),
            "/dbrun",
            Some(&target),
        );
        info.connection_string = format!("jdbc:{target}");
        info
    },
    web_url: None,
    client_command: None,
    extra_ports: |_| Vec::new(),
    logs: &[],
};

// ---- InfluxDB OSS 2.x (MIT): data deret waktu. Windows hanya sampai 2.7.11 --------------------

const INFLUXDB_WINDOWS_X64: &[Release] = &[release(
    "2.7.11",
    46,
    "9946db1ac5f2bd34a416dcc49beabd60079a71aef6728a071afb17f659abd0ab",
)];
const INFLUXDB_LINUX_X64: &[Release] = &[release(
    "2.10.3",
    54,
    "23fad842c73629871a706b73a2641e5025d10f48b31a5330137beb055953105c",
)];
const INFLUXDB_LINUX_ARM64: &[Release] = &[release(
    "2.10.3",
    51,
    "cd9cf675e0465771038b1bb4ca392777b5b46c0a179904a02dca6efa7e70de44",
)];
pub const INFLUXDB_CATALOG: Catalog = Catalog {
    windows_x64: INFLUXDB_WINDOWS_X64,
    linux_x64: INFLUXDB_LINUX_X64,
    linux_arm64: INFLUXDB_LINUX_ARM64,
    macos_arm64: &[],
    macos_x64: &[],
};

fn influxdb_package(version: &str) -> Option<Package> {
    let (file, format) = match platform::CURRENT? {
        Platform::WindowsX64 => (
            format!("influxdb2-{version}-windows.zip"),
            ArchiveFormat::Zip,
        ),
        Platform::LinuxX64 => (
            format!("influxdb2-{version}_linux_amd64.tar.gz"),
            ArchiveFormat::TarGz,
        ),
        Platform::LinuxArm64 => (
            format!("influxdb2-{version}_linux_arm64.tar.gz"),
            ArchiveFormat::TarGz,
        ),
        _ => return None,
    };
    Some(Package {
        url: format!("https://dl.influxdata.com/influxdb/releases/{file}"),
        format,
    })
}

fn influxdb_launch(c: &Context) -> Launch {
    Launch::new(c.executable.clone())
        .args([format!("--http-bind-address=127.0.0.1:{}", c.port)])
        .args([path_arg("--bolt-path=", &c.data_dir.join("influxd.bolt"))])
        .args([path_arg("--engine-path=", &c.data_dir.join("engine"))])
        .args([path_arg(
            "--sqlite-path=",
            &c.data_dir.join("influxd.sqlite"),
        )])
        .args(["--reporting-disabled"])
}

static INFLUXDB: Spec = Spec {
    id: EngineId::InfluxDb,
    port: 8086,
    catalog: &INFLUXDB_CATALOG,
    data_key: DataKey::Major,
    package: influxdb_package,
    executable: exe!("influxd"),
    java: false,
    secret: false,
    prepare: None,
    setup: None,
    launch: influxdb_launch,
    stop: Stop::Signal,
    stop_seconds: 20,
    connection: |config, _| connection(config, "http", None, "", None),
    web_url: Some(|config| local_url(config, "")),
    client_command: Some(|config, _| curl(config, "/health")),
    extra_ports: |_| Vec::new(),
    logs: &[],
};

// ---- Meilisearch (MIT): mesin pencari, berkas tunggal ------------------------------------------

const MEILISEARCH_VERSION: &str = "1.60.1";
const MEILISEARCH_WINDOWS_X64: &[Release] = &[release(
    MEILISEARCH_VERSION,
    335,
    "86ce09b09df50a0705bf4872c7c09e554122af1f2b9d0ff3ccbd92370ae6e2b3",
)];
const MEILISEARCH_LINUX_X64: &[Release] = &[release(
    MEILISEARCH_VERSION,
    339,
    "26c0be1309175050ce9b4d86b0f7653575af77595c1c4504a9892c1d1ecf7a27",
)];
const MEILISEARCH_LINUX_ARM64: &[Release] = &[release(
    MEILISEARCH_VERSION,
    333,
    "c5a527e4b6eef3e1e31d557439388669711a4443f978899349cb50d8a47772a1",
)];
const MEILISEARCH_MACOS_ARM64: &[Release] = &[release(
    MEILISEARCH_VERSION,
    331,
    "e800373fab30225177a40a86196d9ec00cce4009f9c83207d4a735eec1c49c6a",
)];
const MEILISEARCH_MACOS_X64: &[Release] = &[release(
    MEILISEARCH_VERSION,
    333,
    "cb73fb03d2ccb913f0ca4ca5f2c0fe4afbd46666cd4f8d578511caf4a8265c2d",
)];
pub const MEILISEARCH_CATALOG: Catalog = Catalog {
    windows_x64: MEILISEARCH_WINDOWS_X64,
    linux_x64: MEILISEARCH_LINUX_X64,
    linux_arm64: MEILISEARCH_LINUX_ARM64,
    macos_arm64: MEILISEARCH_MACOS_ARM64,
    macos_x64: MEILISEARCH_MACOS_X64,
};

fn meilisearch_package(version: &str) -> Option<Package> {
    let asset = match platform::CURRENT? {
        Platform::WindowsX64 => "meilisearch-windows-amd64.exe",
        Platform::LinuxX64 => "meilisearch-linux-amd64",
        Platform::LinuxArm64 => "meilisearch-linux-aarch64",
        Platform::MacosArm64 => "meilisearch-macos-apple-silicon",
        Platform::MacosX64 => "meilisearch-macos-amd64",
    };
    Some(Package {
        url: url("meilisearch/meilisearch", &format!("v{version}"), asset),
        format: ArchiveFormat::File(exe!("meilisearch")),
    })
}

fn meilisearch_launch(c: &Context) -> Launch {
    Launch::new(c.executable.clone())
        .args([format!("--http-addr=127.0.0.1:{}", c.port)])
        .args([path_arg("--db-path=", &c.data_dir.join("data.ms"))])
        .args([path_arg("--dump-dir=", &c.data_dir.join("dumps"))])
        .args([path_arg("--snapshot-dir=", &c.data_dir.join("snapshots"))])
        .args(["--no-analytics", "--env=development"])
        // Meilisearch membalas CORS `*` dan, tanpa kunci, mengizinkan semua orang menulis; dengan
        // kunci utama setiap situs web di browser tidak bisa menyentuh datanya.
        .env("MEILI_MASTER_KEY", c.secret.clone())
}

static MEILISEARCH: Spec = Spec {
    id: EngineId::Meilisearch,
    port: 7700,
    catalog: &MEILISEARCH_CATALOG,
    data_key: DataKey::MajorMinor,
    package: meilisearch_package,
    executable: exe!("meilisearch"),
    java: false,
    secret: true,
    prepare: None,
    setup: None,
    launch: meilisearch_launch,
    stop: Stop::Signal,
    stop_seconds: 20,
    connection: |config, secret| {
        // Tidak ada nama pengguna: nilai rahasianya adalah kunci utama (header Authorization: Bearer).
        let mut info = connection(config, "http", None, "", None);
        info.password = Some(secret.to_owned());
        info
    },
    web_url: Some(|config| local_url(config, "")),
    client_command: Some(|config, secret| {
        format!(
            "curl -H \"Authorization: Bearer {secret}\" http://127.0.0.1:{}/indexes",
            config.port
        )
    }),
    extra_ports: |_| Vec::new(),
    logs: &[],
};

// ---- NATS Server (Apache-2.0): pesan dan JetStream ---------------------------------------------

const NATS_VERSION: &str = "2.15.3";
const NATS_WINDOWS_X64: &[Release] = &[release(
    NATS_VERSION,
    7,
    "b202c46689a56b17e88939b6c53a25294021b000b9c7225209bcb1bbda347bad",
)];
const NATS_LINUX_X64: &[Release] = &[release(
    NATS_VERSION,
    7,
    "32e18c1e78d7ef4f86e483070eef3abb2647c3d4d67e29668077c7ad81da0797",
)];
const NATS_LINUX_ARM64: &[Release] = &[release(
    NATS_VERSION,
    6,
    "4a2088b3ec7103bf79d6484f55e80ab5d10204811d9ae6f7a33e8544d98dd45d",
)];
const NATS_MACOS_ARM64: &[Release] = &[release(
    NATS_VERSION,
    6,
    "a7e25e32247024449e32dcb7129ff416dca3a2cd569fe3c205603ecf8fe5f810",
)];
const NATS_MACOS_X64: &[Release] = &[release(
    NATS_VERSION,
    7,
    "d274cfb9d6e26ffbb04007bfe744d46a8b4f4e5d218741f8ee89aa687c658bc1",
)];
pub const NATS_CATALOG: Catalog = Catalog {
    windows_x64: NATS_WINDOWS_X64,
    linux_x64: NATS_LINUX_X64,
    linux_arm64: NATS_LINUX_ARM64,
    macos_arm64: NATS_MACOS_ARM64,
    macos_x64: NATS_MACOS_X64,
};

fn nats_package(version: &str) -> Option<Package> {
    let (target, format) = match platform::CURRENT? {
        Platform::WindowsX64 => ("windows-amd64.zip", ArchiveFormat::Zip),
        Platform::LinuxX64 => ("linux-amd64.tar.gz", ArchiveFormat::TarGz),
        Platform::LinuxArm64 => ("linux-arm64.tar.gz", ArchiveFormat::TarGz),
        Platform::MacosArm64 => ("darwin-arm64.tar.gz", ArchiveFormat::TarGz),
        Platform::MacosX64 => ("darwin-amd64.tar.gz", ArchiveFormat::TarGz),
    };
    Some(Package {
        url: url(
            "nats-io/nats-server",
            &format!("v{version}"),
            &format!("nats-server-v{version}-{target}"),
        ),
        format,
    })
}

/// Port monitor HTTP (`/varz`, `/jsz`): port klien + 4000, seperti 4222 dan 8222 bawaan NATS.
fn nats_monitor(port: u16) -> u16 {
    offset(port, 4000)
}

fn nats_prepare(c: &Context) -> io::Result<()> {
    fs::create_dir_all(c.data_dir.join("jetstream"))
}

fn nats_launch(c: &Context) -> Launch {
    Launch::new(c.executable.clone())
        .args(["-a", "127.0.0.1", "-p"])
        .args([c.port.to_string()])
        .args(["-m".to_owned(), nats_monitor(c.port).to_string()])
        .args(["-js", "-sd"])
        .args([c.data_dir.join("jetstream").into_os_string()])
}

static NATS: Spec = Spec {
    id: EngineId::Nats,
    port: 4222,
    catalog: &NATS_CATALOG,
    data_key: DataKey::Major,
    package: nats_package,
    executable: exe!("nats-server"),
    java: false,
    secret: false,
    prepare: Some(nats_prepare),
    setup: None,
    launch: nats_launch,
    stop: Stop::Signal,
    stop_seconds: 15,
    connection: |config, _| connection(config, "nats", None, "", None),
    // Port klien berbicara protokol NATS, bukan HTTP; halaman web ada di port monitor.
    web_url: Some(|config| local_url_at(nats_monitor(config.port.get()))),
    client_command: Some(|config, _| {
        format!("nats --server nats://127.0.0.1:{} server info", config.port)
    }),
    extra_ports: |port| vec![nats_monitor(port)],
    logs: &[],
};

// ---- Neo4j Community (GPL-3.0): graf, Cypher lewat Bolt ----------------------------------------

const NEO4J_VERSION: &str = "2026.11.0";
const NEO4J_WINDOWS_X64: &[Release] = &[release(
    NEO4J_VERSION,
    245,
    "9977b38bd63446a4149676aec75a86278e8cd27ac57a5e54570f6f831ee2ce41",
)];
const NEO4J_UNIX: &[Release] = &[release(
    NEO4J_VERSION,
    245,
    "ad9ba8daaa74258e7d7d41e0dc82e388e90f802829ee1c7121bff370914188fb",
)];
pub const NEO4J_CATALOG: Catalog = Catalog {
    windows_x64: NEO4J_WINDOWS_X64,
    linux_x64: NEO4J_UNIX,
    linux_arm64: NEO4J_UNIX,
    macos_arm64: NEO4J_UNIX,
    macos_x64: NEO4J_UNIX,
};

fn neo4j_package(version: &str) -> Option<Package> {
    let (target, format) = match platform::CURRENT? {
        Platform::WindowsX64 => ("windows.zip", ArchiveFormat::Zip),
        _ => ("unix.tar.gz", ArchiveFormat::TarGz),
    };
    Some(Package {
        url: format!("https://dist.neo4j.org/neo4j-community-{version}-{target}"),
        format,
    })
}

#[cfg(windows)]
const NEO4J_EXE: &str = "bin/neo4j.bat";
#[cfg(not(windows))]
const NEO4J_EXE: &str = "bin/neo4j";
#[cfg(windows)]
const NEO4J_ADMIN: &str = "bin/neo4j-admin.bat";
#[cfg(not(windows))]
const NEO4J_ADMIN: &str = "bin/neo4j-admin";

/// Port HTTP (Browser): port Bolt - 213, seperti 7687 dan 7474 bawaan Neo4j.
fn neo4j_http(port: u16) -> u16 {
    offset(port, -213)
}

/// Dibuat ulang tiap start supaya port dan folder selalu sesuai pengaturan DB Run.
fn neo4j_prepare(c: &Context) -> io::Result<()> {
    let conf = c.data_dir.join("conf");
    fs::create_dir_all(&conf)?;
    let text = format!(
        "# Managed by DB Run: rewritten on every start.\n\
         server.default_listen_address=127.0.0.1\n\
         server.bolt.listen_address=127.0.0.1:{bolt}\n\
         server.http.listen_address=127.0.0.1:{http}\n\
         server.https.enabled=false\n\
         server.directories.data={data}/data\n\
         server.directories.logs={data}/logs\n\
         server.memory.heap.initial_size=512m\n\
         server.memory.heap.max_size=1g\n\
         server.memory.pagecache.size=512m\n\
         dbms.security.auth_enabled=true\n",
        bolt = c.port,
        http = neo4j_http(c.port),
        data = slashed(&c.data_dir)
    );
    fs::write(conf.join("neo4j.conf"), text)
}

fn neo4j_env(launch: Launch, c: &Context) -> Launch {
    launch
        .env("NEO4J_HOME", c.binary_dir.clone())
        .env("NEO4J_CONF", c.data_dir.join("conf"))
        .env("JAVA_HOME", c.java_home.clone())
}

fn neo4j_launch(c: &Context) -> Launch {
    neo4j_env(Launch::new(c.executable.clone()).args(["console"]), c)
}

/// Kata sandi awal harus disetel sebelum database pertama kali berjalan.
fn neo4j_setup(c: &Context) -> Launch {
    neo4j_env(
        Launch::new(c.binary_dir.join(NEO4J_ADMIN)).args([
            "dbms".to_owned(),
            "set-initial-password".to_owned(),
            c.secret.clone(),
        ]),
        c,
    )
}

static NEO4J: Spec = Spec {
    id: EngineId::Neo4j,
    port: 7687,
    catalog: &NEO4J_CATALOG,
    data_key: DataKey::Major,
    package: neo4j_package,
    executable: NEO4J_EXE,
    java: true,
    secret: true,
    prepare: Some(neo4j_prepare),
    setup: Some(neo4j_setup),
    launch: neo4j_launch,
    stop: Stop::JavaConsole,
    stop_seconds: 45,
    connection: |config, secret| connection(config, "bolt", Some(("neo4j", secret)), "", None),
    web_url: Some(|config| local_url_at(neo4j_http(config.port.get()))),
    client_command: Some(|config, secret| {
        format!(
            "cypher-shell -a bolt://127.0.0.1:{} -u neo4j -p {secret}",
            config.port
        )
    }),
    extra_ports: |port| vec![neo4j_http(port)],
    logs: &[("Neo4j", "logs/neo4j.log")],
};

fn local_url_at(port: u16) -> String {
    format!("http://127.0.0.1:{port}")
}

// ---- rqlite (MIT): SQLite terdistribusi dengan API HTTP ----------------------------------------

const RQLITE_VERSION: &str = "10.10.0";
const RQLITE_WINDOWS_X64: &[Release] = &[release(
    RQLITE_VERSION,
    15,
    "6a3622925257b770ee58072b7c74ecbcfc08a54c0765ddc777eae5223f25d485",
)];
const RQLITE_LINUX_X64: &[Release] = &[release(
    RQLITE_VERSION,
    18,
    "e213f94be7a6740f8f2f4375c23e8b2dcf4d92f22aaf4fc9b01ef3cea50358b0",
)];
const RQLITE_LINUX_ARM64: &[Release] = &[release(
    RQLITE_VERSION,
    16,
    "649f6654815ead560f251c53b24504b9de8b31cb66b5ce6acaf8e3a4f277918d",
)];
pub const RQLITE_CATALOG: Catalog = Catalog {
    windows_x64: RQLITE_WINDOWS_X64,
    linux_x64: RQLITE_LINUX_X64,
    linux_arm64: RQLITE_LINUX_ARM64,
    macos_arm64: &[],
    macos_x64: &[],
};

fn rqlite_package(version: &str) -> Option<Package> {
    let (target, format) = match platform::CURRENT? {
        Platform::WindowsX64 => ("win64.zip", ArchiveFormat::Zip),
        Platform::LinuxX64 => ("linux-amd64.tar.gz", ArchiveFormat::TarGz),
        Platform::LinuxArm64 => ("linux-arm64.tar.gz", ArchiveFormat::TarGz),
        _ => return None,
    };
    Some(Package {
        url: url(
            "rqlite/rqlite",
            &format!("v{version}"),
            &format!("rqlite-v{version}-{target}"),
        ),
        format,
    })
}

fn rqlite_prepare(c: &Context) -> io::Result<()> {
    fs::create_dir_all(c.data_dir.join("node"))
}

fn rqlite_launch(c: &Context) -> Launch {
    Launch::new(c.executable.clone())
        .args([
            "-node-id=dbrun".to_owned(),
            format!("-http-addr=127.0.0.1:{}", c.port),
            format!("-raft-addr=127.0.0.1:{}", offset(c.port, 1)),
        ])
        .args([c.data_dir.join("node").into_os_string()])
}

static RQLITE: Spec = Spec {
    id: EngineId::Rqlite,
    port: 4001,
    catalog: &RQLITE_CATALOG,
    data_key: DataKey::Major,
    package: rqlite_package,
    executable: exe!("rqlited"),
    java: false,
    secret: false,
    prepare: Some(rqlite_prepare),
    setup: None,
    launch: rqlite_launch,
    stop: Stop::Signal,
    stop_seconds: 20,
    connection: |config, _| connection(config, "http", None, "", None),
    web_url: None,
    client_command: Some(|config, _| format!("rqlite -H 127.0.0.1 -p {}", config.port)),
    extra_ports: |port| vec![offset(port, 1)],
    logs: &[],
};

// ---- SurrealDB (BSL-1.1, gratis untuk dipakai sendiri) -----------------------------------------

const SURREALDB_VERSION: &str = "4.0.2";
const SURREALDB_WINDOWS_X64: &[Release] = &[release(
    SURREALDB_VERSION,
    273,
    "f99d36bc5e527f483ef010eb8a35ba9f663a3ffc27a7238225823cf03391941c",
)];
const SURREALDB_LINUX_X64: &[Release] = &[release(
    SURREALDB_VERSION,
    84,
    "e68d53a556a2ab6cfdba2a91caefc9914de9d4f851af969a234ecbd380c77f8c",
)];
const SURREALDB_LINUX_ARM64: &[Release] = &[release(
    SURREALDB_VERSION,
    79,
    "db08ccfd64f108f62403158ace90cbe779950c0b28a10c7fe54c6dcd46ecf675",
)];
const SURREALDB_MACOS_ARM64: &[Release] = &[release(
    SURREALDB_VERSION,
    76,
    "8b86b796a1526b5601a685437b46dfaf2aaccf235c354f552704abfb666fca6c",
)];
const SURREALDB_MACOS_X64: &[Release] = &[release(
    SURREALDB_VERSION,
    84,
    "876280e22be7af2c87a9780c0116d01160655dd2158f7fa58cbbc2235de9f8f9",
)];
pub const SURREALDB_CATALOG: Catalog = Catalog {
    windows_x64: SURREALDB_WINDOWS_X64,
    linux_x64: SURREALDB_LINUX_X64,
    linux_arm64: SURREALDB_LINUX_ARM64,
    macos_arm64: SURREALDB_MACOS_ARM64,
    macos_x64: SURREALDB_MACOS_X64,
};

fn surrealdb_package(version: &str) -> Option<Package> {
    let (target, format) = match platform::CURRENT? {
        // Di Windows rilisnya berupa satu berkas .exe.
        Platform::WindowsX64 => ("windows-amd64.exe", ArchiveFormat::File(exe!("surreal"))),
        Platform::LinuxX64 => ("linux-amd64.tgz", ArchiveFormat::TarGz),
        Platform::LinuxArm64 => ("linux-arm64.tgz", ArchiveFormat::TarGz),
        Platform::MacosArm64 => ("darwin-arm64.tgz", ArchiveFormat::TarGz),
        Platform::MacosX64 => ("darwin-amd64.tgz", ArchiveFormat::TarGz),
    };
    Some(Package {
        url: url(
            "surrealdb/surrealdb",
            &format!("v{version}"),
            &format!("surreal-v{version}.{target}"),
        ),
        format,
    })
}

fn surrealdb_launch(c: &Context) -> Launch {
    Launch::new(c.executable.clone())
        .args(["start", "--no-banner", "--bind"])
        .args([format!("127.0.0.1:{}", c.port)])
        // Folder kerja adalah folder data, jadi jalur relatif ini aman di Windows.
        .args(["rocksdb:store"])
        .env("SURREAL_USER", "root")
        .env("SURREAL_PASS", c.secret.clone())
}

static SURREALDB: Spec = Spec {
    id: EngineId::SurrealDb,
    port: 8000,
    catalog: &SURREALDB_CATALOG,
    data_key: DataKey::Major,
    package: surrealdb_package,
    executable: exe!("surreal"),
    java: false,
    secret: true,
    prepare: None,
    setup: None,
    launch: surrealdb_launch,
    stop: Stop::Signal,
    stop_seconds: 20,
    connection: |config, secret| connection(config, "ws", Some(("root", secret)), "/rpc", None),
    web_url: None,
    client_command: Some(|config, secret| {
        format!(
            "surreal sql --endpoint http://127.0.0.1:{} --user root --pass {secret} --ns test --db test",
            config.port
        )
    }),
    extra_ports: |_| Vec::new(),
    logs: &[],
};

// ---- Typesense (GPL-3.0): mesin pencari, hanya Linux dan macOS ---------------------------------

const TYPESENSE_VERSION: &str = "30.2";
const TYPESENSE_LINUX_X64: &[Release] = &[release(
    TYPESENSE_VERSION,
    133,
    "cd791605e7c6cc7be457794f534cd4b9f9d361781adb10e40020efc22840ebc3",
)];
const TYPESENSE_LINUX_ARM64: &[Release] = &[release(
    TYPESENSE_VERSION,
    129,
    "a9b9d6e2927c863900306290e8532c17f66bdff34ef2ad043b24ed4ccec8a6bc",
)];
const TYPESENSE_MACOS_ARM64: &[Release] = &[release(
    TYPESENSE_VERSION,
    36,
    "7d8d6d0c33930ad20ea23dd184250547b16615944be891b2078e8a075152fa7e",
)];
const TYPESENSE_MACOS_X64: &[Release] = &[release(
    TYPESENSE_VERSION,
    38,
    "6aa4d2d85838e03fdde9dcef4bf1584a46fc1840a215e5cbed288b63365eae75",
)];
pub const TYPESENSE_CATALOG: Catalog = Catalog {
    windows_x64: &[],
    linux_x64: TYPESENSE_LINUX_X64,
    linux_arm64: TYPESENSE_LINUX_ARM64,
    macos_arm64: TYPESENSE_MACOS_ARM64,
    macos_x64: TYPESENSE_MACOS_X64,
};

fn typesense_package(version: &str) -> Option<Package> {
    let target = match platform::CURRENT? {
        Platform::WindowsX64 => return None,
        Platform::LinuxX64 => "linux-amd64",
        Platform::LinuxArm64 => "linux-arm64",
        Platform::MacosArm64 => "darwin-arm64",
        Platform::MacosX64 => "darwin-amd64",
    };
    Some(Package {
        url: format!(
            "https://dl.typesense.org/releases/{version}/typesense-server-{version}-{target}.tar.gz"
        ),
        format: ArchiveFormat::TarGz,
    })
}

fn typesense_prepare(c: &Context) -> io::Result<()> {
    fs::create_dir_all(c.data_dir.join("data"))
}

fn typesense_launch(c: &Context) -> Launch {
    // Typesense membaca bendera dari variabel TYPESENSE_*, jadi API key tidak tampak di daftar proses.
    Launch::new(c.executable.clone())
        .env("TYPESENSE_DATA_DIR", c.data_dir.join("data"))
        .env("TYPESENSE_API_KEY", c.secret.clone())
        .env("TYPESENSE_API_ADDRESS", "127.0.0.1")
        .env("TYPESENSE_API_PORT", c.port.to_string())
        .env("TYPESENSE_PEERING_ADDRESS", "127.0.0.1")
        .env("TYPESENSE_PEERING_PORT", offset(c.port, 1).to_string())
        .env("TYPESENSE_ENABLE_CORS", "true")
}

static TYPESENSE: Spec = Spec {
    id: EngineId::Typesense,
    port: 8108,
    catalog: &TYPESENSE_CATALOG,
    data_key: DataKey::Major,
    package: typesense_package,
    executable: exe!("typesense-server"),
    java: false,
    secret: true,
    prepare: Some(typesense_prepare),
    setup: None,
    launch: typesense_launch,
    stop: Stop::Signal,
    stop_seconds: 20,
    connection: |config, secret| {
        // Tidak ada nama pengguna: nilai rahasianya adalah API key (header X-TYPESENSE-API-KEY).
        let mut info = connection(config, "http", None, "", None);
        info.password = Some(secret.to_owned());
        info
    },
    web_url: None,
    client_command: Some(|config, secret| {
        format!(
            "curl -H \"X-TYPESENSE-API-KEY: {secret}\" http://127.0.0.1:{}/collections",
            config.port
        )
    }),
    extra_ports: |port| vec![offset(port, 1)],
    logs: &[],
};

// ---- VictoriaMetrics (Apache-2.0): deret waktu yang kompatibel dengan Prometheus --------------

const VICTORIAMETRICS_VERSION: &str = "1.158.0";
const VICTORIAMETRICS_WINDOWS_X64: &[Release] = &[release(
    VICTORIAMETRICS_VERSION,
    7,
    "fd14a41ace1c2dfb3df0e670484ff64ef3891a19ac31f601df19499d5f2035f4",
)];
const VICTORIAMETRICS_LINUX_X64: &[Release] = &[release(
    VICTORIAMETRICS_VERSION,
    14,
    "e79ed8a7f4c83d5ec11f14e701120ed79d6724a8d613b82c3bcc1505edb0c311",
)];
const VICTORIAMETRICS_LINUX_ARM64: &[Release] = &[release(
    VICTORIAMETRICS_VERSION,
    12,
    "e3ae7b253a1b949e3e37c8eec70b97e7d767e9a09974a83b28e2ec72381729aa",
)];
const VICTORIAMETRICS_MACOS_ARM64: &[Release] = &[release(
    VICTORIAMETRICS_VERSION,
    12,
    "80f6fb9282ad51359733083c39f81f8bbe8e169a9227ff07214217ecb13ae330",
)];
const VICTORIAMETRICS_MACOS_X64: &[Release] = &[release(
    VICTORIAMETRICS_VERSION,
    13,
    "a192f810242a3d8d50c16c8a610d020dd2ba53ae54660a24ec170976c6b3f78d",
)];
pub const VICTORIAMETRICS_CATALOG: Catalog = Catalog {
    windows_x64: VICTORIAMETRICS_WINDOWS_X64,
    linux_x64: VICTORIAMETRICS_LINUX_X64,
    linux_arm64: VICTORIAMETRICS_LINUX_ARM64,
    macos_arm64: VICTORIAMETRICS_MACOS_ARM64,
    macos_x64: VICTORIAMETRICS_MACOS_X64,
};

fn victoriametrics_package(version: &str) -> Option<Package> {
    let (target, format) = match platform::CURRENT? {
        Platform::WindowsX64 => ("windows-amd64", ArchiveFormat::Zip),
        Platform::LinuxX64 => ("linux-amd64", ArchiveFormat::TarGz),
        Platform::LinuxArm64 => ("linux-arm64", ArchiveFormat::TarGz),
        Platform::MacosArm64 => ("darwin-arm64", ArchiveFormat::TarGz),
        Platform::MacosX64 => ("darwin-amd64", ArchiveFormat::TarGz),
    };
    let extension = if matches!(format, ArchiveFormat::Zip) {
        "zip"
    } else {
        "tar.gz"
    };
    Some(Package {
        url: url(
            "VictoriaMetrics/VictoriaMetrics",
            &format!("v{version}"),
            &format!("victoria-metrics-{target}-v{version}.{extension}"),
        ),
        format,
    })
}

/// Di Windows berkasnya memuat nama platform.
#[cfg(windows)]
const VICTORIAMETRICS_EXE: &str = "victoria-metrics-windows-amd64-prod.exe";
#[cfg(not(windows))]
const VICTORIAMETRICS_EXE: &str = "victoria-metrics-prod";

fn victoriametrics_prepare(c: &Context) -> io::Result<()> {
    fs::create_dir_all(c.data_dir.join("storage"))
}

fn victoriametrics_launch(c: &Context) -> Launch {
    Launch::new(c.executable.clone())
        .args([format!("-httpListenAddr=127.0.0.1:{}", c.port)])
        .args([path_arg("-storageDataPath=", &c.data_dir.join("storage"))])
        .args(["-retentionPeriod=12"])
        // Tanpa ini setiap situs web yang dibuka di browser bisa membaca dan menulis data lewat
        // `Access-Control-Allow-Origin: *`.
        .args(["-http.disableCORS"])
}

static VICTORIAMETRICS: Spec = Spec {
    id: EngineId::VictoriaMetrics,
    port: 8428,
    catalog: &VICTORIAMETRICS_CATALOG,
    data_key: DataKey::Major,
    package: victoriametrics_package,
    executable: VICTORIAMETRICS_EXE,
    java: false,
    secret: false,
    prepare: Some(victoriametrics_prepare),
    setup: None,
    launch: victoriametrics_launch,
    stop: Stop::Signal,
    stop_seconds: 20,
    connection: |config, _| connection(config, "http", None, "", None),
    web_url: Some(|config| local_url(config, "/vmui")),
    client_command: Some(|config, _| curl(config, "/api/v1/query?query=up")),
    extra_ports: |_| Vec::new(),
    logs: &[],
};

// ---- Weaviate (BSD-3-Clause): basis data vektor, hanya Linux dan macOS -------------------------

const WEAVIATE_VERSION: &str = "1.41.3";
const WEAVIATE_LINUX_X64: &[Release] = &[release(
    WEAVIATE_VERSION,
    80,
    "c41b2135283ab73e750c2e82b9c34a14f7abe91b0f4ae5d38a8d79d51e86c274",
)];
const WEAVIATE_LINUX_ARM64: &[Release] = &[release(
    WEAVIATE_VERSION,
    76,
    "d55aa99b23af7a064e30296b2931c388074f5ed597522f8ec6d433755abd6975",
)];
/// Satu arsip universal untuk Apple Silicon dan Intel.
const WEAVIATE_MACOS: &[Release] = &[release(
    WEAVIATE_VERSION,
    163,
    "613e83410b4cdaa2fecf7f4f7d40fb9a11df831d1a6112ddb66b04dac59d8c9c",
)];
pub const WEAVIATE_CATALOG: Catalog = Catalog {
    windows_x64: &[],
    linux_x64: WEAVIATE_LINUX_X64,
    linux_arm64: WEAVIATE_LINUX_ARM64,
    macos_arm64: WEAVIATE_MACOS,
    macos_x64: WEAVIATE_MACOS,
};

fn weaviate_package(version: &str) -> Option<Package> {
    let (target, format) = match platform::CURRENT? {
        Platform::WindowsX64 => return None,
        Platform::LinuxX64 => ("linux-amd64.tar.gz", ArchiveFormat::TarGz),
        Platform::LinuxArm64 => ("linux-arm64.tar.gz", ArchiveFormat::TarGz),
        Platform::MacosArm64 | Platform::MacosX64 => ("darwin-all.zip", ArchiveFormat::Zip),
    };
    Some(Package {
        url: url(
            "weaviate/weaviate",
            &format!("v{version}"),
            &format!("weaviate-v{version}-{target}"),
        ),
        format,
    })
}

fn weaviate_prepare(c: &Context) -> io::Result<()> {
    fs::create_dir_all(c.data_dir.join("data"))
}

fn weaviate_launch(c: &Context) -> Launch {
    Launch::new(c.executable.clone())
        .args(["--host", "127.0.0.1", "--scheme", "http", "--port"])
        .args([c.port.to_string()])
        .env("PERSISTENCE_DATA_PATH", c.data_dir.join("data"))
        // Port gRPC (50051) dan port klaster tidak bisa diikat ke loopback, jadi akses dikunci dengan
        // API key acak (berlaku untuk REST dan gRPC), bukan anonim.
        .env("AUTHENTICATION_ANONYMOUS_ACCESS_ENABLED", "false")
        .env("AUTHENTICATION_APIKEY_ENABLED", "true")
        .env("AUTHENTICATION_APIKEY_ALLOWED_KEYS", c.secret.clone())
        .env("AUTHENTICATION_APIKEY_USERS", "dbrun")
        .env("GO_PROFILING_DISABLE", "true")
        .env("CLUSTER_BIND_ADDR", "127.0.0.1")
        .env("CLUSTER_ADVERTISE_ADDR", "127.0.0.1")
        .env("DEFAULT_VECTORIZER_MODULE", "none")
        .env("ENABLE_API_BASED_MODULES", "false")
        .env("DISABLE_TELEMETRY", "true")
        .env("QUERY_DEFAULTS_LIMIT", "25")
        // Simpul tunggal: tanpa ini Weaviate menunggu simpul lain untuk membentuk klaster.
        .env("CLUSTER_HOSTNAME", "dbrun-node")
        .env("RAFT_JOIN", "dbrun-node")
        .env("RAFT_BOOTSTRAP_EXPECT", "1")
}

static WEAVIATE: Spec = Spec {
    id: EngineId::Weaviate,
    port: 8080,
    catalog: &WEAVIATE_CATALOG,
    data_key: DataKey::MajorMinor,
    package: weaviate_package,
    executable: exe!("weaviate"),
    java: false,
    secret: true,
    prepare: Some(weaviate_prepare),
    setup: None,
    launch: weaviate_launch,
    stop: Stop::Signal,
    stop_seconds: 30,
    connection: |config, secret| {
        // Tidak ada nama pengguna: nilai rahasianya adalah API key (header Authorization: Bearer).
        let mut info = connection(config, "http", None, "", None);
        info.password = Some(secret.to_owned());
        info
    },
    web_url: None,
    client_command: Some(|config, secret| {
        format!(
            "curl -H \"Authorization: Bearer {secret}\" http://127.0.0.1:{}/v1/schema",
            config.port
        )
    }),
    extra_ports: |_| vec![50051, 7946, 7947, 8300, 8301],
    logs: &[],
};

/// Dipakai `engines::registered`.
pub fn engines() -> Vec<Box<dyn super::DbEngine>> {
    specs()
        .into_iter()
        .map(|spec| Box::new(super::generic::Generic(spec)) as Box<dyn super::DbEngine>)
        .collect()
}

/// Katalog versi sebuah engine yang berasal dari spesifikasi.
pub fn catalog(id: EngineId) -> Option<&'static Catalog> {
    specs()
        .into_iter()
        .find(|spec| spec.id == id)
        .map(|spec| spec.catalog)
}
