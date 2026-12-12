//! Satu implementasi `DbEngine` untuk server yang cukup diunduh, dijalankan dengan beberapa
//! argumen, dan dihentikan dengan sinyal: tiap engine hanya berupa sebuah [`Spec`] di
//! `servers.rs` (alamat unduhan, argumen, port, informasi koneksi).
//!
//! Server Java (H2, HSQLDB, Neo4j) memakai JRE Temurin yang dipasang di `jre/` di dalam folder
//! binary engine itu sendiri, jadi komputer pengguna tidak perlu memasang Java.

use std::{ffi::OsString, net::Ipv4Addr, num::NonZeroU16, path::PathBuf};

use async_trait::async_trait;
use tokio::{fs, process::Child};

use crate::core::{
    config::{EngineId, InstanceConfig},
    downloader::ArchiveFormat,
    engine::{
        Catalog, ConnectionInfo, DbEngine, EngineResult, InstallProgress, LogFile, Release,
        engine_command, major, major_minor,
    },
    platform::{self, Platform},
};

use super::{elasticsearch, portable, process};

/// Berkas yang diunduh untuk satu versi di platform ini.
pub struct Package {
    pub url: String,
    pub format: ArchiveFormat,
}

/// Cara server dihentikan.
#[derive(Clone, Copy)]
pub enum Stop {
    /// Sinyal biasa (SIGTERM, atau Ctrl+C di Windows) ke proses server.
    Signal,
    /// Server Java yang diluncurkan lewat skrip atau jar: hentikan peluncurnya, tunggu seluruh
    /// pohon prosesnya habis (lihat `elasticsearch::stop_tree`).
    JavaTree,
    /// Seperti `JavaTree`, tetapi di Windows lebih dulu mengirim Ctrl+C ke seluruh console server
    /// (peluncur berlapis skrip, mis. Neo4j) supaya JVM servernya ikut berhenti dengan rapi.
    JavaConsole,
}

/// Bagian versi yang menentukan folder datanya. Versi dalam satu bagian berbagi data, jadi
/// berpindah ke bagian lain tidak membuka data yang sedang dipakai versi lama.
#[derive(Clone, Copy)]
pub enum DataKey {
    Major,
    MajorMinor,
}

/// Semua yang dibutuhkan untuk membangun perintah peluncuran. Semua jalur sudah absolut dan tanpa
/// awalan `\\?\` Windows.
pub struct Context {
    pub binary_dir: PathBuf,
    pub data_dir: PathBuf,
    /// `binary_dir` + `Spec::executable`.
    pub executable: PathBuf,
    pub port: u16,
    /// Rahasia acak (kata sandi atau API key); kosong bila `Spec::secret` tidak diisi.
    pub secret: String,
    /// Folder JRE bawaan (`JAVA_HOME`) dan program `java`-nya, untuk engine Java.
    pub java_home: PathBuf,
    pub java: PathBuf,
}

/// Perintah yang dijalankan.
pub struct Launch {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub env: Vec<(&'static str, OsString)>,
    /// Folder kerja; bawaannya folder data.
    pub cwd: Option<PathBuf>,
}

impl Launch {
    pub fn new(program: PathBuf) -> Self {
        Self {
            program,
            args: Vec::new(),
            env: Vec::new(),
            cwd: None,
        }
    }

    pub fn args<I, S>(mut self, args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<OsString>,
    {
        self.args.extend(args.into_iter().map(Into::into));
        self
    }

    pub fn env(mut self, name: &'static str, value: impl Into<OsString>) -> Self {
        self.env.push((name, value.into()));
        self
    }
}

pub struct Spec {
    pub id: EngineId,
    pub port: u16,
    pub catalog: &'static Catalog,
    pub data_key: DataKey,
    /// Berkas unduhan sebuah versi di platform ini; `None` bila tidak ada paketnya.
    pub package: fn(&str) -> Option<Package>,
    /// Jalur program (atau jar) di dalam folder binary; dipakai juga untuk memeriksa pemasangan.
    pub executable: &'static str,
    /// Perlu JRE bawaan.
    pub java: bool,
    /// Pembuat rahasia acak sejak init (kata sandi atau API key).
    pub secret: bool,
    /// Menyiapkan berkas dan folder sebelum setiap start.
    pub prepare: Option<fn(&Context) -> std::io::Result<()>>,
    /// Langkah sekali jalan setelah folder data dibuat (mis. menyetel kata sandi awal).
    pub setup: Option<fn(&Context) -> Launch>,
    pub launch: fn(&Context) -> Launch,
    pub stop: Stop,
    /// Lama menunggu server berhenti sebelum dipaksa.
    pub stop_seconds: u64,
    pub connection: fn(&InstanceConfig, &str) -> ConnectionInfo,
    pub web_url: Option<fn(&InstanceConfig) -> String>,
    pub client_command: Option<fn(&InstanceConfig, &str) -> String>,
    /// Port tambahan yang dipakai server selain port utama (monitor, raft, gRPC, ...), dihitung dari
    /// port utama. Dicek bebas sebelum start supaya galatnya menyebut port yang benar.
    pub extra_ports: fn(u16) -> Vec<u16>,
    /// Berkas log di folder data: (label, nama berkas).
    pub logs: &'static [(&'static str, &'static str)],
}

pub struct Generic(pub &'static Spec);

// ---- JRE bawaan ------------------------------------------------------------------------------

/// Temurin 21 (GPLv2 dengan Classpath Exception), dipasang hanya untuk engine Java.
struct Jre {
    url: String,
    format: ArchiveFormat,
    sha256: &'static str,
    /// Jalur `JAVA_HOME` di dalam arsip (macOS menyimpannya di `Contents/Home`).
    home: &'static str,
}

fn jre() -> Option<Jre> {
    const BASE: &str = "https://github.com/adoptium/temurin21-binaries/releases/download/jdk-21.0.13.1%2B2/OpenJDK21U-jre_";
    let (url, format, sha256, home) = match platform::CURRENT? {
        Platform::WindowsX64 => (
            "x64_windows_hotspot_21.0.13.1_2.zip",
            ArchiveFormat::Zip,
            "e15ee1e54a5a3b38027a09cedfa87bc3348d7dd3ce50866dd3d9671d7fffc6c1",
            "",
        ),
        Platform::LinuxX64 => (
            "x64_linux_hotspot_21.0.13.1_2.tar.gz",
            ArchiveFormat::TarGz,
            "18f44fab9065217f3ba61d0eef8a7b5f3c3713aa7293001b0d4ac10ede3850f0",
            "",
        ),
        Platform::LinuxArm64 => (
            "aarch64_linux_hotspot_21.0.13.1_2.tar.gz",
            ArchiveFormat::TarGz,
            "52bc58323d9266538a6361a3cf8365fc1186dd9510d7f33f623681c4aabb7e72",
            "",
        ),
        Platform::MacosArm64 => (
            "aarch64_mac_hotspot_21.0.13.1_2.tar.gz",
            ArchiveFormat::TarGz,
            "848feb1906c7de79de4f8391636042193fbd46eff86e26299506c4656f62c260",
            "Contents/Home",
        ),
        Platform::MacosX64 => (
            "x64_mac_hotspot_21.0.13.1_2.tar.gz",
            ArchiveFormat::TarGz,
            "10cee6ba4cd83fd4613a3f0bb3ef9dddd68c68d5f3ccfcc7e456707c9e1eafe0",
            "Contents/Home",
        ),
    };
    Some(Jre {
        url: format!("{BASE}{url}"),
        format,
        sha256,
        home,
    })
}

#[cfg(windows)]
const JAVA_EXE: &str = "bin/java.exe";
#[cfg(not(windows))]
const JAVA_EXE: &str = "bin/java";

/// Jalur tanpa awalan `\\?\` Windows: Java dan skrip Neo4j tidak mengenalinya.
fn plain(path: &std::path::Path) -> std::io::Result<PathBuf> {
    let absolute = std::path::absolute(path)?;
    let text = absolute.to_string_lossy();
    Ok(match text.strip_prefix(r"\\?\") {
        Some(rest) => PathBuf::from(rest),
        None => absolute,
    })
}

impl Generic {
    fn spec(&self) -> &'static Spec {
        self.0
    }

    /// Kumpulkan jalur dan rahasia. Rahasia dibuat bila belum ada.
    fn context(&self, config: &InstanceConfig, create_secret: bool) -> EngineResult<Context> {
        let spec = self.spec();
        let binary_dir = plain(&config.binary_dir)?;
        let data_dir = plain(&config.data_dir)?;
        let secret = if spec.secret && create_secret {
            portable::ensure_password(&data_dir)?
        } else if spec.secret {
            portable::read_password(&data_dir).unwrap_or_default()
        } else {
            String::new()
        };
        let java_home = match jre() {
            Some(jre) if jre.home.is_empty() => binary_dir.join("jre"),
            Some(jre) => binary_dir.join("jre").join(jre.home),
            None => binary_dir.join("jre"),
        };
        Ok(Context {
            executable: binary_dir.join(spec.executable),
            java: java_home.join(JAVA_EXE),
            java_home,
            binary_dir,
            data_dir,
            port: config.port.get(),
            secret,
        })
    }

    fn secret(&self, config: &InstanceConfig) -> String {
        if self.spec().secret {
            portable::read_password(&config.data_dir).unwrap_or_default()
        } else {
            String::new()
        }
    }
}

fn command(launch: Launch, context: &Context) -> tokio::process::Command {
    let mut command = engine_command(&launch.program);
    // Pengaturan dari lingkungan pengguna tidak boleh membelokkan server ini.
    for (name, _) in std::env::vars_os() {
        let key = name.to_string_lossy().to_ascii_uppercase();
        if key == "JAVA_HOME" || key == "JAVA_OPTS" || key == "CLASSPATH" {
            command.env_remove(name);
        }
    }
    command
        .args(&launch.args)
        .current_dir(launch.cwd.as_ref().unwrap_or(&context.data_dir));
    for (name, value) in &launch.env {
        command.env(name, value);
    }
    command
}

#[async_trait]
impl DbEngine for Generic {
    fn id(&self) -> EngineId {
        self.spec().id
    }

    fn has_config_file(&self) -> bool {
        false
    }

    fn default_port(&self) -> NonZeroU16 {
        NonZeroU16::new(self.spec().port).expect("port of a server spec is not zero")
    }

    fn releases(&self) -> &'static [Release] {
        self.spec().catalog.current()
    }

    fn data_key(&self, version: &str) -> String {
        match self.spec().data_key {
            DataKey::Major => major(version),
            DataKey::MajorMinor => major_minor(version),
        }
    }

    async fn install(
        &self,
        config: &InstanceConfig,
        release: &Release,
        progress: &(dyn Fn(InstallProgress) + Send + Sync),
    ) -> EngineResult<()> {
        let spec = self.spec();
        portable::require_supported()?;
        let package = (spec.package)(release.version).ok_or_else(|| {
            crate::tf!(
                "The {engine} package is not available for {os} {arch}",
                engine = spec.id.display_name(),
                os = std::env::consts::OS,
                arch = std::env::consts::ARCH
            )
        })?;
        portable::install(
            &config.binary_dir,
            &package.url,
            package.format,
            Some(release.sha256),
            &[spec.executable],
            progress,
        )
        .await?;

        if spec.java {
            let jre = jre().ok_or_else(|| {
                crate::tf!(
                    "The {engine} package is not available for {os} {arch}",
                    engine = "Java",
                    os = std::env::consts::OS,
                    arch = std::env::consts::ARCH
                )
            })?;
            let java = if jre.home.is_empty() {
                JAVA_EXE.to_owned()
            } else {
                format!("{}/{JAVA_EXE}", jre.home)
            };
            portable::install(
                &config.binary_dir.join("jre"),
                &jre.url,
                jre.format,
                Some(jre.sha256),
                &[&java],
                progress,
            )
            .await?;
        }
        Ok(())
    }

    async fn init(&self, config: &InstanceConfig) -> EngineResult<()> {
        let spec = self.spec();
        fs::create_dir_all(&config.data_dir).await?;
        let context = self.context(config, true)?;
        if let Some(prepare) = spec.prepare {
            prepare(&context)?;
        }
        if let Some(setup) = spec.setup {
            let marker = context.data_dir.join(".dbrun-setup");
            if !marker.is_file() {
                let launch = setup(&context);
                let mut run = command(launch, &context);
                process::checked_output(
                    &mut run,
                    spec.id.display_name(),
                    Some(&context.secret)
                        .filter(|secret| !secret.is_empty())
                        .map(String::as_str),
                )
                .await?;
                fs::write(marker, "").await?;
            }
        }
        Ok(())
    }

    async fn start(&self, config: &InstanceConfig) -> EngineResult<Child> {
        let spec = self.spec();
        portable::require_supported()?;
        for port in (spec.extra_ports)(config.port.get()) {
            if port != config.port.get()
                && std::net::TcpListener::bind(("127.0.0.1", port)).is_err()
            {
                return Err(crate::tf!(
                    "Port {port} is also needed by {engine} and is being used by another application. Change the port in Settings.",
                    port = port,
                    engine = spec.id.display_name()
                )
                .into());
            }
        }
        self.init(config).await?;
        let context = self.context(config, true)?;
        let mut run = command((spec.launch)(&context), &context);

        // Sesi DB Run di latar depan menangani Ctrl+C dan mengirim SIGTERM sendiri.
        #[cfg(unix)]
        run.process_group(0);

        Ok(process::spawn_server(&mut run)?)
    }

    fn shutdown_timeout(&self) -> std::time::Duration {
        std::time::Duration::from_secs(self.spec().stop_seconds)
    }

    async fn stop(&self, _config: &InstanceConfig, pid: u32) -> EngineResult<()> {
        match self.spec().stop {
            Stop::Signal => process::terminate(pid).await,
            Stop::JavaTree => elasticsearch::stop_tree(pid).await,
            Stop::JavaConsole => elasticsearch::stop_tree_console(pid).await,
        }
    }

    fn log_files(&self, config: &InstanceConfig) -> Vec<LogFile> {
        self.spec()
            .logs
            .iter()
            .map(|(label, name)| LogFile {
                label,
                path: config.data_dir.join(name),
            })
            .collect()
    }

    fn connection_info(&self, config: &InstanceConfig) -> EngineResult<ConnectionInfo> {
        Ok((self.spec().connection)(config, &self.secret(config)))
    }

    fn web_url(&self, config: &InstanceConfig) -> Option<String> {
        self.spec().web_url.map(|url| url(config))
    }

    fn client_command(&self, config: &InstanceConfig) -> Option<String> {
        self.spec()
            .client_command
            .map(|client| client(config, &self.secret(config)))
    }
}

// ---- Pembantu untuk servers.rs ------------------------------------------------------------------

/// Informasi koneksi 127.0.0.1. `credentials` kosong untuk server tanpa autentikasi.
pub fn connection(
    config: &InstanceConfig,
    scheme: &str,
    credentials: Option<(&str, &str)>,
    path: &str,
    jdbc: Option<&str>,
) -> ConnectionInfo {
    let host = Ipv4Addr::LOCALHOST;
    let port = config.port;
    let (username, password, authority) = match credentials {
        Some((user, "")) => (Some(user.to_owned()), None, format!("{user}@{host}:{port}")),
        Some((user, password)) => (
            Some(user.to_owned()),
            Some(password.to_owned()),
            format!("{user}:{password}@{host}:{port}"),
        ),
        None => (None, None, format!("{host}:{port}")),
    };
    ConnectionInfo {
        host,
        port,
        username,
        password,
        connection_string: format!("{scheme}://{authority}{path}"),
        jdbc_url: jdbc.map(|url| format!("jdbc:{url}")),
    }
}

/// Port tambahan yang diturunkan dari port utama (mis. port monitor NATS = port + 4000).
pub fn offset(port: u16, delta: i32) -> u16 {
    u16::try_from((i32::from(port) + delta).clamp(1, 65535)).unwrap_or(port)
}
