use std::{
    collections::{BTreeMap, VecDeque},
    ffi::OsString,
    fs, io,
    net::TcpListener,
    num::NonZeroU16,
    path::Path,
    sync::{Arc, Mutex as LogMutex},
    time::{Duration, Instant, SystemTime},
};

use tokio::{
    io::{AsyncBufReadExt, AsyncRead, BufReader},
    process::Child,
    sync::{Mutex, RwLock, RwLockReadGuard, broadcast},
    time::timeout,
};

use crate::i18n::t;

use super::{
    backup::{self, BackupInfo},
    config::{AppConfig, AppPaths, DatabaseConfig, EngineId, InstanceConfig, ThemePreference},
    config_edit::{Field, Syntax},
    engine::{
        AdminFeatures, ConnectionInfo, DatabaseEntry, DbEngine, EngineResult, EngineStatus,
        Extension, InstallProgress, LogFile,
    },
    orphan,
};

const LOG_CAPACITY: usize = 500;
const MAX_LOG_LINE_BYTES: usize = 8 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LogSource {
    Stdout,
    Stderr,
    Manager,
}

#[derive(Debug)]
pub struct LogEntry {
    pub timestamp: SystemTime,
    pub source: LogSource,
    pub message: String,
}

pub struct LogSubscription {
    pub history: Vec<Arc<LogEntry>>,
    pub live: broadcast::Receiver<Arc<LogEntry>>,
}

struct LogBuffer {
    history: LogMutex<VecDeque<Arc<LogEntry>>>,
    live: broadcast::Sender<Arc<LogEntry>>,
}

impl LogBuffer {
    fn new() -> Self {
        let (live, _) = broadcast::channel(LOG_CAPACITY);
        Self {
            history: LogMutex::new(VecDeque::new()),
            live,
        }
    }

    fn push(&self, source: LogSource, message: String) {
        let entry = Arc::new(LogEntry {
            timestamp: SystemTime::now(),
            source,
            message,
        });
        let mut history = self.history.lock().expect("log history lock poisoned");
        if history.len() == LOG_CAPACITY {
            history.pop_front();
        }
        history.push_back(Arc::clone(&entry));
        let _ = self.live.send(entry);
    }

    fn subscribe(&self) -> LogSubscription {
        let history = self.history.lock().expect("log history lock poisoned");
        LogSubscription {
            history: history.iter().cloned().collect(),
            live: self.live.subscribe(),
        }
    }
}

struct EngineSlot {
    engine: Box<dyn DbEngine>,
    child: Mutex<Option<RunningEngine>>,
    logs: Arc<LogBuffer>,
}

/// Proses yang dijalankan sesi ini, atau yang ditemukan hidup dari sesi DB Run sebelumnya.
// `Child` hanya ada satu per engine; membungkusnya dalam Box tidak menghemat apa pun.
#[allow(clippy::large_enum_variant)]
enum Handle {
    Owned(Child),
    Adopted(u32),
}

struct RunningEngine {
    handle: Handle,
    _data_lock: Option<fs::File>,
}

impl EngineSlot {
    fn status(&self, process: &mut Option<RunningEngine>) -> io::Result<EngineStatus> {
        let status = match process.as_mut().map(|running| &mut running.handle) {
            None => EngineStatus::Stopped,
            Some(Handle::Owned(child)) => self.engine.status(Some(child))?,
            Some(Handle::Adopted(pid)) => {
                if orphan::is_alive(*pid) {
                    EngineStatus::Running { pid: *pid }
                } else {
                    EngineStatus::Stopped
                }
            }
        };
        if status == EngineStatus::Stopped {
            *process = None;
        }
        Ok(status)
    }
}

/// Hasil pemindaian proses yatim; dipakai ulang beberapa detik agar polling tidak mahal.
struct OrphanCache {
    scanned: Option<Instant>,
    found: BTreeMap<EngineId, u32>,
}

const ORPHAN_SCAN_INTERVAL: Duration = Duration::from_secs(3);

/// Berkas konfigurasi sebuah database beserta isinya.
#[derive(Clone, Debug)]
pub struct ConfigDoc {
    pub path: std::path::PathBuf,
    pub content: String,
    pub hint: Option<&'static str>,
}

const MAX_CONFIG_BYTES: usize = 2 * 1024 * 1024;
/// Salinan berkas konfigurasi sebelum pertama kali diubah lewat DB Run.
pub const ORIGINAL_SUFFIX: &str = ".dbrun-original";

/// Kemampuan tambahan sebuah engine di luar start/stop.
#[derive(Clone, Copy)]
pub struct Capabilities {
    pub syntax: Option<Syntax>,
    pub fields: &'static [Field],
    pub admin: AdminFeatures,
    /// Ada berkas konfigurasi yang bisa diedit.
    pub config_file: bool,
}

/// Bahan untuk membuka klien baris perintah atau dasbor sebuah database.
#[derive(Clone, Debug, Default)]
pub struct ClientTools {
    /// Perintah siap salin.
    pub command: Option<String>,
    /// Variabel lingkungan untuk terminal (kata sandi dan alamat).
    pub environment: Vec<(String, String)>,
    /// Folder berisi klien baris perintah.
    pub bin_dir: Option<std::path::PathBuf>,
    pub web_url: Option<String>,
}

pub struct DatabaseManager {
    paths: AppPaths,
    config: Mutex<AppConfig>,
    engines: BTreeMap<EngineId, EngineSlot>,
    closed: RwLock<bool>,
    orphans: LogMutex<OrphanCache>,
}

impl DatabaseManager {
    pub fn load(
        paths: AppPaths,
        engines: impl IntoIterator<Item = Box<dyn DbEngine>>,
    ) -> EngineResult<Self> {
        let config = AppConfig::load(&paths.config_file)?;
        let mut slots = BTreeMap::new();

        for engine in engines {
            let id = engine.id();
            let slot = EngineSlot {
                engine,
                child: Mutex::new(None),
                logs: Arc::new(LogBuffer::new()),
            };
            if slots.insert(id, slot).is_some() {
                return Err(crate::tf!(
                    "Engine {engine} is registered twice",
                    engine = id.as_str()
                )
                .into());
            }
        }

        Ok(Self {
            paths,
            config: Mutex::new(config),
            engines: slots,
            closed: RwLock::new(false),
            orphans: LogMutex::new(OrphanCache {
                scanned: None,
                found: BTreeMap::new(),
            }),
        })
    }

    pub async fn configuration(&self) -> AppConfig {
        self.config.lock().await.clone()
    }

    /// Pasang `version` di samping versi lain. Pemasangan pertama sebuah engine menjadikannya aktif;
    /// pemasangan berikutnya tidak mengganti versi aktif.
    pub async fn install(
        &self,
        id: EngineId,
        version: &str,
        progress: &(dyn Fn(InstallProgress) + Send + Sync),
    ) -> EngineResult<DatabaseConfig> {
        let _open = self.open().await?;
        let slot = self.slot(id)?;
        let _operation = slot.child.lock().await;
        let release = slot
            .engine
            .releases()
            .iter()
            .find(|release| release.version == version)
            .ok_or_else(|| {
                crate::tf!(
                    "{engine} {version} is not in the catalog",
                    engine = id.display_name(),
                    version = version
                )
            })?;
        let existing = self.config.lock().await.databases.get(&id).cloned();
        if let Some(database) = existing
            .as_ref()
            .filter(|database| database.is_installed(version))
        {
            progress(InstallProgress::Ready);
            return Ok(database.clone());
        }

        let entry = self
            .paths
            .version_entry(id, version, &slot.engine.data_key(version));
        let port = existing
            .as_ref()
            .map_or_else(|| slot.engine.default_port(), |database| database.port);
        let instance = InstanceConfig {
            port,
            binary_dir: entry.binary_dir.clone(),
            data_dir: entry.data_dir.clone(),
        };
        slot.engine.install(&instance, release, progress).await?;
        progress(InstallProgress::Preparing);
        slot.engine.init(&instance).await?;

        let mut config = self.config.lock().await;
        let mut updated = config.clone();
        let database = match updated.databases.get_mut(&id) {
            Some(database) => {
                database.versions.insert(version.to_owned(), entry);
                database.clone()
            }
            None => {
                let database = DatabaseConfig::new(port, version, entry);
                updated.databases.insert(id, database.clone());
                database
            }
        };
        updated.save(&self.paths.config_file)?;
        *config = updated;
        drop(config);

        progress(InstallProgress::Ready);
        Ok(database)
    }

    /// Hapus binary sebuah versi. Data tidak disentuh. Menghapus satu-satunya versi
    /// membuat engine dianggap belum terpasang.
    pub async fn uninstall(&self, id: EngineId, version: &str) -> EngineResult<()> {
        let _open = self.open().await?;
        let slot = self.slot(id)?;
        let mut child = slot.child.lock().await;
        let running = matches!(slot.status(&mut child)?, EngineStatus::Running { .. });

        let mut config = self.config.lock().await;
        let database = installed_database(&config, id)?;
        let entry = database
            .versions
            .get(version)
            .ok_or_else(|| {
                crate::tf!(
                    "{engine} {version} is not installed",
                    engine = id.display_name(),
                    version = version
                )
            })?
            .clone();
        let active = database.active == version;
        if active && running {
            return Err(crate::tf!(
                "Stop {engine} before removing the active version",
                engine = id.display_name()
            )
            .into());
        }
        if active && database.versions.len() > 1 {
            return Err(t("Make another version active before removing this one").into());
        }
        if !self.paths.is_managed_binary(id, &entry.binary_dir) {
            return Err(t("Only binaries managed by DB Run can be removed").into());
        }

        let mut updated = config.clone();
        let database = updated
            .databases
            .get_mut(&id)
            .expect("database is installed");
        database.versions.remove(version);
        if database.versions.is_empty() {
            updated.databases.remove(&id);
        }
        updated.save(&self.paths.config_file)?;
        *config = updated;
        drop(config);
        drop(child);

        let directory = entry.binary_dir;
        tokio::task::spawn_blocking(move || match fs::remove_dir_all(&directory) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(crate::tf!(
                "The version was released, but the folder {path} could not be deleted ({error})",
                path = directory.display(),
                error = error
            )),
            _ => Ok(()),
        })
        .await??;
        Ok(())
    }

    /// Pilih versi yang dijalankan. Setiap versi memakai folder data sesuai kunci kompatibilitasnya,
    /// jadi pergantian tidak membuka data milik seri lain.
    pub async fn set_active(&self, id: EngineId, version: &str) -> EngineResult<()> {
        let _open = self.open().await?;
        let slot = self.slot(id)?;
        let mut child = slot.child.lock().await;
        let mut config = self.config.lock().await;
        let database = installed_database(&config, id)?;
        if !database.is_installed(version) {
            return Err(crate::tf!(
                "{engine} {version} is not installed",
                engine = id.display_name(),
                version = version
            )
            .into());
        }
        if database.active == version {
            return Ok(());
        }
        if matches!(slot.status(&mut child)?, EngineStatus::Running { .. }) {
            return Err(crate::tf!(
                "Stop {engine} before switching versions",
                engine = id.display_name()
            )
            .into());
        }

        let mut updated = config.clone();
        updated
            .databases
            .get_mut(&id)
            .expect("database is installed")
            .active = version.to_owned();
        updated.save(&self.paths.config_file)?;
        *config = updated;
        Ok(())
    }

    pub async fn start(&self, id: EngineId) -> EngineResult<EngineStatus> {
        let _open = self.open().await?;
        let slot = self.slot(id)?;
        let mut child = slot.child.lock().await;
        slot.status(&mut child)?;
        self.adopt(id, slot, &mut child, true).await;
        let status = slot.status(&mut child)?;
        if matches!(status, EngineStatus::Running { .. }) {
            return Ok(status);
        }

        let config = self.config.lock().await;
        let database = installed_database(&config, id)?.clone();
        check_configured_port(&config, id, database.port)?;
        drop(config);

        let instance = database.instance();
        let data_lock = lock_data_directory(&instance.data_dir)?;
        let mut process = slot.engine.start(&instance).await?;
        if let Some(reader) = process.stdout.take() {
            tokio::spawn(stream_logs(
                reader,
                Arc::clone(&slot.logs),
                LogSource::Stdout,
            ));
        }
        if let Some(reader) = process.stderr.take() {
            tokio::spawn(stream_logs(
                reader,
                Arc::clone(&slot.logs),
                LogSource::Stderr,
            ));
        }

        *child = Some(RunningEngine {
            handle: Handle::Owned(process),
            _data_lock: Some(data_lock),
        });
        Ok(slot.status(&mut child)?)
    }

    pub async fn stop(&self, id: EngineId) -> EngineResult<()> {
        let _open = self.open().await?;
        self.stop_slot(id, self.slot(id)?).await
    }

    pub async fn status(&self, id: EngineId) -> EngineResult<EngineStatus> {
        let slot = self.slot(id)?;
        let mut child = slot.child.lock().await;
        slot.status(&mut child)?;
        self.adopt(id, slot, &mut child, false).await;
        Ok(slot.status(&mut child)?)
    }

    pub async fn set_port(&self, id: EngineId, port: NonZeroU16) -> EngineResult<()> {
        let _open = self.open().await?;
        let slot = self.slot(id)?;
        let mut child = slot.child.lock().await;
        let mut config = self.config.lock().await;
        if installed_database(&config, id)?.port == port {
            return Ok(());
        }
        if matches!(slot.status(&mut child)?, EngineStatus::Running { .. }) {
            return Err(t("Stop the database before changing the port").into());
        }
        check_configured_port(&config, id, port)?;

        let mut updated = config.clone();
        updated
            .databases
            .get_mut(&id)
            .expect("database is installed")
            .port = port;
        updated.save(&self.paths.config_file)?;
        *config = updated;
        Ok(())
    }

    pub async fn set_auto_start(&self, id: EngineId, enabled: bool) -> EngineResult<()> {
        let _open = self.open().await?;
        self.slot(id)?;
        let mut config = self.config.lock().await;
        let mut updated = config.clone();
        let database = updated
            .databases
            .get_mut(&id)
            .ok_or_else(|| io::Error::other(t("The database is not installed")))?;
        database.auto_start = enabled;
        updated.save(&self.paths.config_file)?;
        *config = updated;
        Ok(())
    }

    pub async fn set_keep_running_on_exit(&self, enabled: bool) -> EngineResult<()> {
        let _open = self.open().await?;
        let mut config = self.config.lock().await;
        let mut updated = config.clone();
        updated.keep_running_on_exit = enabled;
        updated.save(&self.paths.config_file)?;
        *config = updated;
        Ok(())
    }

    /// Program lain yang sedang memakai `port`, bila ada.
    pub async fn port_owner(&self, port: NonZeroU16) -> Option<crate::core::port::PortOwner> {
        tokio::task::spawn_blocking(move || crate::core::port::owner(port.get()))
            .await
            .ok()
            .flatten()
    }

    /// Hentikan program `pid` yang memakai `port` agar port bebas. Hanya jalan bila `pid` memang
    /// masih pemilik port itu (nomor proses bisa dipakai ulang), dan tidak pernah menyentuh DB Run
    /// sendiri atau server yang sedang dikelola DB Run.
    pub async fn release_port(&self, port: NonZeroU16, pid: u32) -> EngineResult<()> {
        if pid == std::process::id() {
            return Err(crate::i18n::t("DB Run cannot stop itself.").into());
        }
        for id in EngineId::ALL {
            if matches!(self.status(id).await, Ok(EngineStatus::Running { pid: running }) if running == pid)
            {
                return Err(crate::tf!(
                    "{name} is managed by DB Run. Stop it from its own page.",
                    name = id.display_name()
                )
                .into());
            }
        }
        match self.port_owner(port).await {
            // Sudah bebas.
            None => return Ok(()),
            Some(owner) if owner.pid != pid => {
                return Err(crate::tf!(
                    "Port {port} is now used by {name}. Check the port again.",
                    port = port,
                    name = owner.name
                )
                .into());
            }
            Some(owner) if owner.is_protected() => {
                return Err(crate::tf!(
                    "{name} is part of the operating system and cannot be stopped from DB Run.",
                    name = owner.name
                )
                .into());
            }
            Some(_) => {}
        }
        crate::core::orphan::kill(pid);
        for _ in 0..50 {
            if check_port(port).is_ok() {
                return Ok(());
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        Err(crate::tf!(
            "Port {port} is still in use. The program may need administrator rights to be stopped.",
            port = port
        )
        .into())
    }

    /// Port bebas terdekat setelah port `id` yang sekarang, yang tidak dipilih database lain dan
    /// tidak dipakai server MCP.
    pub async fn free_port_for(&self, id: EngineId) -> EngineResult<NonZeroU16> {
        let config = self.config.lock().await;
        let current = installed_database(&config, id)?.port.get();
        for candidate in current.saturating_add(1)..=current.saturating_add(500) {
            let Some(port) = NonZeroU16::new(candidate) else {
                continue;
            };
            if check_configured_port(&config, id, port).is_ok() {
                return Ok(port);
            }
        }
        Err(crate::i18n::t("No free port was found nearby. Choose a port yourself.").into())
    }

    /// Nyalakan atau matikan peluncuran otomatis saat login. Pendaftaran ke sistem dilakukan lebih
    /// dulu; kalau gagal, pengaturan tidak berubah.
    pub async fn set_launch_at_startup(&self, enabled: bool) -> EngineResult<()> {
        let _open = self.open().await?;
        let mut config = self.config.lock().await;
        crate::core::autostart::set(enabled)?;
        let mut updated = config.clone();
        updated.launch_at_startup = enabled;
        updated.save(&self.paths.config_file)?;
        *config = updated;
        Ok(())
    }

    /// Ubah pengaturan server MCP dan simpan. `change` boleh menolak dengan galat.
    async fn edit_mcp(
        &self,
        change: impl FnOnce(&mut crate::core::config::McpConfig) -> EngineResult<()>,
    ) -> EngineResult<()> {
        let _open = self.open().await?;
        let mut config = self.config.lock().await;
        let mut updated = config.clone();
        change(&mut updated.mcp)?;
        if updated.mcp.token.is_empty() {
            updated.mcp.token = crate::core::config::McpConfig::new_token()?;
        }
        updated.save(&self.paths.config_file)?;
        *config = updated;
        Ok(())
    }

    /// Pastikan token MCP ada (dibuat sekali, lalu disimpan) supaya panduan bisa menampilkannya.
    pub async fn ensure_mcp_token(&self) -> EngineResult<()> {
        if !self.config.lock().await.mcp.token.is_empty() {
            return Ok(());
        }
        self.edit_mcp(|_| Ok(())).await
    }

    pub async fn set_mcp_enabled(&self, enabled: bool) -> EngineResult<()> {
        self.edit_mcp(|mcp| {
            mcp.enabled = enabled;
            Ok(())
        })
        .await
    }

    pub async fn set_mcp_write(&self, allow: bool) -> EngineResult<()> {
        self.edit_mcp(|mcp| {
            mcp.allow_write = allow;
            Ok(())
        })
        .await
    }

    pub async fn set_mcp_manage(&self, allow: bool) -> EngineResult<()> {
        self.edit_mcp(|mcp| {
            mcp.allow_manage = allow;
            Ok(())
        })
        .await
    }

    /// Ganti token; klien yang memakai token lama langsung ditolak.
    pub async fn regenerate_mcp_token(&self) -> EngineResult<()> {
        self.edit_mcp(|mcp| {
            mcp.token = crate::core::config::McpConfig::new_token()?;
            Ok(())
        })
        .await
    }

    pub async fn set_mcp_port(&self, port: NonZeroU16) -> EngineResult<()> {
        let engine_ports: Vec<u16> = self
            .config
            .lock()
            .await
            .databases
            .values()
            .map(|database| database.port.get())
            .collect();
        self.edit_mcp(|mcp| {
            if mcp.port == port.get() {
                return Ok(());
            }
            if engine_ports.contains(&port.get()) {
                return Err(crate::tf!(
                    "Port {port} is already chosen for another database. Change the port in Settings.",
                    port = port
                )
                .into());
            }
            mcp.port = port.get();
            Ok(())
        })
        .await
    }

    pub async fn set_theme(&self, theme: ThemePreference) -> EngineResult<()> {
        let _open = self.open().await?;
        let mut config = self.config.lock().await;
        let mut updated = config.clone();
        updated.theme = theme;
        updated.save(&self.paths.config_file)?;
        *config = updated;
        Ok(())
    }

    async fn config_target(
        &self,
        id: EngineId,
    ) -> EngineResult<(&EngineSlot, InstanceConfig, std::path::PathBuf)> {
        let slot = self.slot(id)?;
        let instance = installed_database(&*self.config.lock().await, id)?.instance();
        let path = slot
            .engine
            .config_file(&instance)
            .ok_or_else(|| t("This database has no editable configuration file"))?;
        Ok((slot, instance, path))
    }

    /// Baca berkas konfigurasi; dibuat dari isi bawaan jika belum ada.
    pub async fn read_config(&self, id: EngineId) -> EngineResult<ConfigDoc> {
        let (slot, instance, path) = self.config_target(id).await?;
        if !tokio::fs::try_exists(&path).await? {
            let content = slot.engine.default_config(&instance).await?;
            write_text_atomically(&path, &content).await?;
        }
        let bytes = tokio::fs::read(&path).await?;
        if bytes.len() > MAX_CONFIG_BYTES {
            return Err(t("The configuration file is too large to edit here").into());
        }
        let content = String::from_utf8(bytes)
            .map_err(|_| t("The configuration file is not valid UTF-8 text"))?;
        Ok(ConfigDoc {
            path,
            content,
            hint: slot.engine.config_hint(),
        })
    }

    /// Simpan berkas konfigurasi. Perubahan berlaku setelah database dijalankan ulang.
    pub async fn write_config(&self, id: EngineId, content: &str) -> EngineResult<ConfigDoc> {
        let _open = self.open().await?;
        let (_, _, path) = self.config_target(id).await?;
        if content.len() > MAX_CONFIG_BYTES {
            return Err(t("The configuration file is too large to edit here").into());
        }
        keep_original(&path).await?;
        write_text_atomically(&path, content).await?;
        self.read_config(id).await
    }

    /// Kembalikan berkas konfigurasi ke isi bawaan.
    pub async fn reset_config(&self, id: EngineId) -> EngineResult<ConfigDoc> {
        let _open = self.open().await?;
        let (slot, instance, path) = self.config_target(id).await?;
        let content = slot.engine.default_config(&instance).await?;
        keep_original(&path).await?;
        write_text_atomically(&path, &content).await?;
        self.read_config(id).await
    }

    pub async fn set_language(&self, language: crate::i18n::Language) -> EngineResult<()> {
        let _open = self.open().await?;
        let mut config = self.config.lock().await;
        let mut updated = config.clone();
        updated.language = Some(language);
        updated.save(&self.paths.config_file)?;
        *config = updated;
        Ok(())
    }

    pub async fn reset_data(&self, id: EngineId) -> EngineResult<()> {
        let _open = self.open().await?;
        let slot = self.slot(id)?;
        let mut child = slot.child.lock().await;
        if matches!(slot.status(&mut child)?, EngineStatus::Running { .. }) {
            return Err(t("Stop the database before deleting its data").into());
        }
        let instance = installed_database(&*self.config.lock().await, id)?.instance();
        let managed_path = instance.data_dir.clone();
        if !self.paths.is_managed_data(id, &managed_path) {
            return Err(t("Reset is only available for data folders managed by DB Run").into());
        }

        let _data_lock = lock_data_directory(&managed_path)?;
        let parent = managed_path.parent().expect("managed data has a parent");
        let parent = fs::canonicalize(parent)?;
        let name = managed_path.file_name().expect("managed data has a name");
        let target = parent.join(name);
        let has_data = match fs::symlink_metadata(&target) {
            Ok(metadata) => {
                if !metadata.is_dir() || fs::canonicalize(&target)? != target {
                    return Err(t("The DB Run data folder points to another location").into());
                }
                true
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => false,
            Err(error) => return Err(error.into()),
        };

        let staging = tempfile::tempdir_in(&parent)?;
        let mut fresh = instance;
        fresh.data_dir = staging.path().join("fresh");
        slot.engine.init(&fresh).await?;

        let backup = staging.path().join("previous");
        // The swap has no await points so dropping the future cannot interrupt it.
        if has_data {
            fs::rename(&target, &backup)?;
        }
        if let Err(error) = fs::rename(&fresh.data_dir, &target) {
            if has_data && let Err(restore) = fs::rename(&backup, &target) {
                let saved = staging.keep().join("previous");
                return Err(crate::tf!(
                    "Reset failed ({error}). The previous data is kept at {path} ({restore})",
                    error = error,
                    path = saved.display(),
                    restore = restore
                )
                .into());
            }
            return Err(error.into());
        }

        let staging_path = staging.path().to_path_buf();
        tokio::task::spawn_blocking(move || {
            staging.close().map_err(|error| {
                crate::tf!(
                    "The data was reset. The temporary folder {path} could not be deleted ({error})",
                    path = staging_path.display(),
                    error = error
                )
            })
        })
        .await??;
        Ok(())
    }

    pub fn capabilities(&self, id: EngineId) -> EngineResult<Capabilities> {
        let engine = &self.slot(id)?.engine;
        Ok(Capabilities {
            syntax: engine.config_syntax(),
            fields: engine.config_fields(),
            admin: engine.admin_features(),
            config_file: engine.has_config_file(),
        })
    }

    pub async fn log_files(&self, id: EngineId) -> EngineResult<Vec<LogFile>> {
        let slot = self.slot(id)?;
        let config = self.config.lock().await;
        Ok(slot
            .engine
            .log_files(&installed_database(&config, id)?.instance()))
    }

    pub async fn client_tools(&self, id: EngineId) -> EngineResult<ClientTools> {
        let slot = self.slot(id)?;
        let instance = installed_database(&*self.config.lock().await, id)?.instance();
        Ok(ClientTools {
            command: slot.engine.client_command(&instance),
            environment: slot
                .engine
                .client_environment(&instance)
                .unwrap_or_default(),
            bin_dir: slot
                .engine
                .bin_dir()
                .map(|relative| instance.binary_dir.join(relative)),
            web_url: slot.engine.web_url(&instance),
        })
    }

    // ---- Administrasi lewat klien bawaan ------------------------------------------------

    async fn admin_target(
        &self,
        id: EngineId,
        needs_running: bool,
    ) -> EngineResult<(&EngineSlot, InstanceConfig)> {
        let slot = self.slot(id)?;
        let instance = installed_database(&*self.config.lock().await, id)?.instance();
        if needs_running && !matches!(self.status(id).await?, EngineStatus::Running { .. }) {
            return Err(crate::tf!("Start {name} first", name = id.display_name()).into());
        }
        Ok((slot, instance))
    }

    pub async fn list_databases(&self, id: EngineId) -> EngineResult<Vec<DatabaseEntry>> {
        let (slot, instance) = self.admin_target(id, true).await?;
        slot.engine.list_databases(&instance).await
    }

    pub async fn create_database(&self, id: EngineId, name: &str) -> EngineResult<()> {
        let _open = self.open().await?;
        let (slot, instance) = self.admin_target(id, true).await?;
        slot.engine.create_database(&instance, name).await
    }

    pub async fn drop_database(&self, id: EngineId, name: &str) -> EngineResult<()> {
        let _open = self.open().await?;
        let (slot, instance) = self.admin_target(id, true).await?;
        slot.engine.drop_database(&instance, name).await
    }

    pub async fn set_password(&self, id: EngineId, password: &str) -> EngineResult<()> {
        let _open = self.open().await?;
        let (slot, instance) = self.admin_target(id, false).await?;
        let running = matches!(self.status(id).await?, EngineStatus::Running { .. });
        slot.engine.set_password(&instance, password, running).await
    }

    pub async fn list_extensions(
        &self,
        id: EngineId,
        database: &str,
    ) -> EngineResult<Vec<Extension>> {
        let (slot, instance) = self.admin_target(id, true).await?;
        slot.engine.list_extensions(&instance, database).await
    }

    pub async fn set_extension(
        &self,
        id: EngineId,
        database: &str,
        name: &str,
        enabled: bool,
    ) -> EngineResult<()> {
        let _open = self.open().await?;
        let (slot, instance) = self.admin_target(id, true).await?;
        slot.engine
            .set_extension(&instance, database, name, enabled)
            .await
    }

    // ---- Klien data -----------------------------------------------------------------------

    pub fn browse_features(&self, id: EngineId) -> Option<crate::core::browse::BrowseFeatures> {
        self.slot(id).ok()?.engine.browse_features()
    }

    pub async fn browse_containers(
        &self,
        id: EngineId,
    ) -> EngineResult<Vec<crate::core::browse::Container>> {
        let (slot, instance) = self.admin_target(id, true).await?;
        slot.engine.browse_containers(&instance).await
    }

    pub async fn browse_objects(
        &self,
        id: EngineId,
        container: &str,
        search: &str,
    ) -> EngineResult<Vec<crate::core::browse::BrowseObject>> {
        let (slot, instance) = self.admin_target(id, true).await?;
        slot.engine
            .browse_objects(&instance, container, search)
            .await
    }

    pub async fn browse_rows(
        &self,
        id: EngineId,
        container: &str,
        object: &crate::core::browse::BrowseObject,
        request: &crate::core::browse::RowRequest,
    ) -> EngineResult<crate::core::browse::Grid> {
        let (slot, instance) = self.admin_target(id, true).await?;
        slot.engine
            .browse_rows(&instance, container, object, request)
            .await
    }

    pub async fn browse_structure(
        &self,
        id: EngineId,
        container: &str,
        object: &crate::core::browse::BrowseObject,
    ) -> EngineResult<crate::core::browse::Grid> {
        let (slot, instance) = self.admin_target(id, true).await?;
        slot.engine
            .browse_structure(&instance, container, object)
            .await
    }

    pub async fn run_console(
        &self,
        id: EngineId,
        container: &str,
        input: &str,
    ) -> EngineResult<crate::core::browse::Grid> {
        let (slot, instance) = self.admin_target(id, true).await?;
        slot.engine.run_console(&instance, container, input).await
    }

    pub async fn run_console_read_only(
        &self,
        id: EngineId,
        container: &str,
        input: &str,
    ) -> EngineResult<crate::core::browse::Grid> {
        let (slot, instance) = self.admin_target(id, true).await?;
        slot.engine
            .run_console_read_only(&instance, container, input)
            .await
    }

    // ---- Cadangan ------------------------------------------------------------------------

    pub fn backup_dir(&self, id: EngineId) -> std::path::PathBuf {
        self.paths.backup_dir(id)
    }

    async fn backup_prefix(&self, id: EngineId) -> EngineResult<(String, InstanceConfig)> {
        let slot = self.slot(id)?;
        let config = self.config.lock().await;
        let database = installed_database(&config, id)?;
        let prefix = backup::file_prefix(id.as_str(), &slot.engine.data_key(&database.active));
        Ok((prefix, database.instance()))
    }

    pub async fn list_backups(&self, id: EngineId) -> EngineResult<Vec<BackupInfo>> {
        let (prefix, _) = self.backup_prefix(id).await?;
        let dir = self.paths.backup_dir(id);
        Ok(tokio::task::spawn_blocking(move || backup::list(&dir, id.as_str(), &prefix)).await?)
    }

    /// Buat cadangan folder data. Database harus berhenti supaya berkasnya konsisten.
    pub async fn create_backup(&self, id: EngineId) -> EngineResult<BackupInfo> {
        let _open = self.open().await?;
        let slot = self.slot(id)?;
        let mut child = slot.child.lock().await;
        if matches!(slot.status(&mut child)?, EngineStatus::Running { .. }) {
            return Err(t("Stop the database before backing it up").into());
        }
        let (prefix, instance) = self.backup_prefix(id).await?;
        let _data_lock = lock_data_directory(&instance.data_dir)?;
        self.backup_locked(id, &prefix, &instance, false).await
    }

    async fn backup_locked(
        &self,
        id: EngineId,
        prefix: &str,
        instance: &InstanceConfig,
        safety: bool,
    ) -> EngineResult<BackupInfo> {
        if !instance.data_dir.is_dir() {
            return Err(t("There is no data to back up yet").into());
        }
        let name = backup::new_name(prefix, safety);
        let destination = self.paths.backup_dir(id).join(&name);
        if destination.exists() {
            return Err(t("A backup with this name already exists. Try again in a moment.").into());
        }
        let source = instance.data_dir.clone();
        let target = destination.clone();
        tokio::task::spawn_blocking(move || backup::create(&source, &target)).await??;
        let metadata = fs::metadata(&destination)?;
        Ok(BackupInfo {
            name,
            size: metadata.len(),
            modified: metadata.modified().unwrap_or(SystemTime::now()),
            compatible: true,
            safety,
        })
    }

    pub async fn delete_backup(&self, id: EngineId, name: &str) -> EngineResult<()> {
        let _open = self.open().await?;
        if !backup::valid_name(name) {
            return Err(t("Invalid backup name").into());
        }
        let path = self.paths.backup_dir(id).join(name);
        tokio::fs::remove_file(path).await?;
        Ok(())
    }

    /// Pulihkan folder data dari cadangan. Data yang ada disimpan lebih dulu sebagai cadangan
    /// pengaman supaya pemulihan bisa dibatalkan.
    pub async fn restore_backup(&self, id: EngineId, name: &str) -> EngineResult<()> {
        let _open = self.open().await?;
        if !backup::valid_name(name) {
            return Err(t("Invalid backup name").into());
        }
        let slot = self.slot(id)?;
        let mut child = slot.child.lock().await;
        if matches!(slot.status(&mut child)?, EngineStatus::Running { .. }) {
            return Err(t("Stop the database before restoring a backup").into());
        }
        let (prefix, instance) = self.backup_prefix(id).await?;
        if !name.starts_with(&prefix) {
            return Err(
                t("This backup was made by a version with an incompatible data format").into(),
            );
        }
        let archive = self.paths.backup_dir(id).join(name);
        if !archive.is_file() {
            return Err(t("The backup file was not found").into());
        }
        let managed = instance.data_dir.clone();
        if !self.paths.is_managed_data(id, &managed) {
            return Err(t("Restore is only available for data folders managed by DB Run").into());
        }

        let _data_lock = lock_data_directory(&managed)?;
        let has_data = managed.is_dir();
        if has_data {
            self.backup_locked(id, &prefix, &instance, true).await?;
        }

        let parent = fs::canonicalize(managed.parent().expect("managed data has a parent"))?;
        let target = parent.join(managed.file_name().expect("managed data has a name"));
        let staging = tempfile::tempdir_in(&parent)?;
        let restored = staging.path().join("restored");
        let extract_from = archive.clone();
        let extract_to = restored.clone();
        tokio::task::spawn_blocking(move || backup::extract(&extract_from, &extract_to)).await??;
        if fs::read_dir(&restored)?.next().is_none() {
            return Err(t("The backup is empty").into());
        }

        let previous = staging.path().join("previous");
        // Tukar tanpa titik tunggu supaya pembatalan tidak menghentikannya di tengah.
        if has_data {
            fs::rename(&target, &previous)?;
        }
        if let Err(error) = fs::rename(&restored, &target) {
            if has_data && let Err(restore) = fs::rename(&previous, &target) {
                let saved = staging.keep().join("previous");
                return Err(crate::tf!(
                    "Restore failed ({error}). The previous data is kept at {path} ({restore})",
                    error = error,
                    path = saved.display(),
                    restore = restore
                )
                .into());
            }
            return Err(error.into());
        }
        tokio::task::spawn_blocking(move || staging.close()).await??;
        Ok(())
    }

    pub async fn connection_info(&self, id: EngineId) -> EngineResult<ConnectionInfo> {
        let slot = self.slot(id)?;
        let config = self.config.lock().await;
        slot.engine
            .connection_info(&installed_database(&config, id)?.instance())
    }

    /// Subscribe to recent and live output. Resubscribe if the receiver reports lag.
    pub fn subscribe_logs(&self, id: EngineId) -> EngineResult<LogSubscription> {
        Ok(self.slot(id)?.logs.subscribe())
    }

    /// Stop every managed process before exiting the application.
    pub async fn shutdown(&self) -> EngineResult<()> {
        let mut closed = self.closed.write().await;
        *closed = true;

        let mut result = Ok(());
        for (&id, slot) in &self.engines {
            let stopped = self.stop_slot(id, slot).await;
            result = result.and(stopped);
        }
        if result.is_err() {
            *closed = false;
        }
        result
    }

    async fn stop_slot(&self, id: EngineId, slot: &EngineSlot) -> EngineResult<()> {
        let mut child = slot.child.lock().await;
        self.adopt(id, slot, &mut child, true).await;
        let Some(running) = child.as_mut() else {
            return Ok(());
        };

        match &mut running.handle {
            Handle::Owned(process) => {
                if process.try_wait()?.is_none() {
                    let instance = installed_database(&*self.config.lock().await, id)?.instance();
                    let pid = process.id().unwrap_or_default();
                    let graceful = timeout(slot.engine.shutdown_timeout(), async {
                        if let Err(error) = slot.engine.stop(&instance, pid).await {
                            slot.logs.push(
                                LogSource::Manager,
                                crate::tf!(
                                    "Failed to ask the database to stop ({error})",
                                    error = error
                                ),
                            );
                        }
                        process.wait().await
                    })
                    .await;

                    match graceful {
                        Ok(waited) => {
                            waited?;
                        }
                        Err(_) => {
                            slot.logs.push(
                                LogSource::Manager,
                                crate::tf!(
                                    "The database did not stop after {seconds} seconds. Forcing it to stop.",
                                    seconds = slot.engine.shutdown_timeout().as_secs()
                                ),
                            );
                            process.kill().await?;
                        }
                    }
                }
            }
            Handle::Adopted(pid) => {
                let pid = *pid;
                if orphan::is_alive(pid) {
                    let instance = installed_database(&*self.config.lock().await, id)?.instance();
                    let graceful = timeout(slot.engine.shutdown_timeout(), async {
                        if let Err(error) = slot.engine.stop(&instance, pid).await {
                            slot.logs.push(
                                LogSource::Manager,
                                crate::tf!(
                                    "Failed to ask the database to stop ({error})",
                                    error = error
                                ),
                            );
                        }
                        while orphan::is_alive(pid) {
                            tokio::time::sleep(Duration::from_millis(100)).await;
                        }
                    })
                    .await;
                    if graceful.is_err() {
                        slot.logs.push(
                            LogSource::Manager,
                            crate::tf!(
                                "The database did not stop after {seconds} seconds. Forcing it to stop.",
                                seconds = slot.engine.shutdown_timeout().as_secs()
                            ),
                        );
                        orphan::kill(pid);
                    }
                }
            }
        }

        *child = None;
        self.forget_orphan(id);
        Ok(())
    }

    /// Sambungkan kembali ke server yang masih hidup dari sesi sebelumnya (proses yatim).
    /// `force` melewati cache pemindaian; dipakai sebelum memulai agar tidak bentrok port.
    async fn adopt(
        &self,
        id: EngineId,
        slot: &EngineSlot,
        process: &mut Option<RunningEngine>,
        force: bool,
    ) {
        if process.is_some() {
            return;
        }
        let due = {
            let cache = self
                .orphans
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            force
                || cache
                    .scanned
                    .is_none_or(|at| at.elapsed() >= ORPHAN_SCAN_INTERVAL)
        };
        if due {
            let targets = self
                .config
                .lock()
                .await
                .databases
                .iter()
                .map(|(id, database)| {
                    let directories = database
                        .versions
                        .values()
                        .map(|entry| entry.binary_dir.clone())
                        .collect::<Vec<_>>();
                    (*id, directories)
                })
                .collect::<Vec<_>>();
            let found = if targets.is_empty() {
                BTreeMap::new()
            } else {
                tokio::task::spawn_blocking(move || orphan::find(&targets))
                    .await
                    .unwrap_or_default()
            };
            let mut cache = self
                .orphans
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            cache.scanned = Some(Instant::now());
            cache.found = found;
        }
        let pid = self
            .orphans
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .found
            .get(&id)
            .copied();
        if let Some(pid) = pid
            && orphan::is_alive(pid)
        {
            slot.logs.push(
                LogSource::Manager,
                crate::tf!(
                    "Reconnected to the process that was already running (PID {pid}). Earlier logs are not available.",
                    pid = pid
                ),
            );
            *process = Some(RunningEngine {
                handle: Handle::Adopted(pid),
                _data_lock: None,
            });
        }
    }

    fn forget_orphan(&self, id: EngineId) {
        self.orphans
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .found
            .remove(&id);
    }

    fn slot(&self, id: EngineId) -> EngineResult<&EngineSlot> {
        self.engines.get(&id).ok_or_else(|| {
            crate::tf!("Engine {engine} is not available", engine = id.as_str()).into()
        })
    }

    async fn open(&self) -> io::Result<RwLockReadGuard<'_, bool>> {
        let closed = self.closed.read().await;
        if *closed {
            return Err(io::Error::other(t("DB Run is closing")));
        }
        Ok(closed)
    }
}

/// Tulis lewat berkas sementara lalu ganti, supaya konfigurasi tidak pernah setengah tertulis.
async fn write_text_atomically(path: &Path, content: &str) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(".dbrun-tmp");
    let temporary = std::path::PathBuf::from(temporary);
    tokio::fs::write(&temporary, content).await?;
    if let Err(error) = tokio::fs::rename(&temporary, path).await {
        let _ = tokio::fs::remove_file(&temporary).await;
        return Err(error);
    }
    Ok(())
}

/// Simpan salinan isi awal sekali saja, sebelum berkas pertama kali ditimpa.
async fn keep_original(path: &Path) -> io::Result<()> {
    let mut original = path.as_os_str().to_owned();
    original.push(ORIGINAL_SUFFIX);
    let original = std::path::PathBuf::from(original);
    if tokio::fs::try_exists(path).await? && !tokio::fs::try_exists(&original).await? {
        tokio::fs::copy(path, &original).await?;
    }
    Ok(())
}

/// Baris terakhir sebuah berkas log, yang terbaru lebih dulu. Hanya ujung berkas yang dibaca.
pub fn read_log_tail(path: &Path, max_bytes: u64, max_lines: usize) -> io::Result<Vec<String>> {
    use std::io::{Read, Seek, SeekFrom};

    let mut file = fs::File::open(path)?;
    let length = file.metadata()?.len();
    let start = length.saturating_sub(max_bytes);
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::with_capacity((length - start) as usize);
    file.read_to_end(&mut bytes)?;
    let text = String::from_utf8_lossy(&bytes);
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    // Baris pertama mungkin terpotong bila kita mulai di tengah berkas.
    if start > 0 && !lines.is_empty() {
        lines.remove(0);
    }
    lines.reverse();
    lines.truncate(max_lines);
    Ok(lines)
}

fn lock_data_directory(path: &Path) -> io::Result<fs::File> {
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, t("Invalid data folder")))?;
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;

    let mut lock_name = OsString::from(".");
    lock_name.push(name);
    lock_name.push(".dbrun-lock");
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(parent.join(lock_name))?;
    lock.try_lock().map_err(|error| {
        io::Error::other(crate::tf!(
            "The data folder is in use by another DB Run session or cannot be locked ({error})",
            error = error
        ))
    })?;
    Ok(lock)
}

fn installed_database(config: &AppConfig, id: EngineId) -> EngineResult<&DatabaseConfig> {
    config.databases.get(&id).ok_or_else(|| {
        crate::tf!("Database {engine} is not installed", engine = id.as_str()).into()
    })
}

fn check_configured_port(config: &AppConfig, id: EngineId, port: NonZeroU16) -> io::Result<()> {
    if config
        .databases
        .iter()
        .any(|(&other, database)| other != id && database.port == port)
    {
        return Err(io::Error::new(
            io::ErrorKind::AddrInUse,
            crate::tf!(
                "Port {port} is already chosen for another database. Change the port in Settings.",
                port = port
            ),
        ));
    }
    if config.mcp.port == port.get() {
        return Err(io::Error::new(
            io::ErrorKind::AddrInUse,
            crate::tf!(
                "Port {port} is reserved for the MCP server. Change it on the MCP page.",
                port = port
            ),
        ));
    }

    check_port(port)
}

pub fn check_port(port: NonZeroU16) -> io::Result<()> {
    TcpListener::bind(("127.0.0.1", port.get()))
        .map(drop)
        .map_err(|error| {
            let message = match error.kind() {
                io::ErrorKind::AddrInUse => {
                    crate::tf!(
                        "Port {port} is being used by another application. Change the port in Settings.",
                        port = port
                    )
                }
                _ => crate::tf!(
                    "Port {port} cannot be used. Choose another port in Settings ({error}).",
                    port = port,
                    error = error
                ),
            };
            io::Error::new(error.kind(), message)
        })
}

async fn stream_logs(reader: impl AsyncRead + Unpin, logs: Arc<LogBuffer>, source: LogSource) {
    let mut reader = BufReader::new(reader);
    let mut line = Vec::new();
    let mut truncated = false;

    loop {
        let buffer = match reader.fill_buf().await {
            Ok([]) => break,
            Ok(buffer) => buffer,
            Err(error) => {
                logs.push(
                    LogSource::Manager,
                    crate::tf!(
                        "Failed to read {source} ({error})",
                        source = format!("{source:?}"),
                        error = error
                    ),
                );
                break;
            }
        };

        let newline = buffer.iter().position(|byte| *byte == b'\n');
        let end = newline.unwrap_or(buffer.len());
        let retained = end.min(MAX_LOG_LINE_BYTES - line.len());
        line.extend_from_slice(&buffer[..retained]);
        truncated |= retained < end;
        reader.consume(end + usize::from(newline.is_some()));

        if newline.is_some() {
            logs.push(source, log_text(&line, truncated));
            line.clear();
            truncated = false;
        }
    }

    if !line.is_empty() || truncated {
        logs.push(source, log_text(&line, truncated));
    }
}

fn log_text(line: &[u8], truncated: bool) -> String {
    let mut text = String::from_utf8_lossy(line.strip_suffix(b"\r").unwrap_or(line)).into_owned();
    if truncated {
        text.push('…');
    }
    text
}
