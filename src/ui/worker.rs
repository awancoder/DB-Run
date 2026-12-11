use std::{
    collections::BTreeMap,
    num::NonZeroU16,
    sync::Arc,
    time::{Duration, Instant},
};

use dbrun::{
    core::{
        backup::BackupInfo,
        browse::{BrowseFeatures, BrowseObject, Container, Grid, RowRequest},
        config::{DatabaseConfig, EngineId, McpConfig, ThemePreference},
        engine::{
            ConnectionInfo, DatabaseEntry, EngineResult, EngineStatus, Extension, InstallProgress,
            LogFile,
        },
        manager::{Capabilities, ClientTools, ConfigDoc, DatabaseManager},
        port::PortOwner,
        usage::{directory_size, process_tree},
    },
    engines,
    i18n::{Language, t},
    mcp::McpServer,
    tf,
};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
use tokio::sync::{
    Notify,
    mpsc::{UnboundedReceiver, UnboundedSender},
};

#[derive(Clone)]
pub enum Command {
    Install(EngineId, String),
    Uninstall(EngineId, String),
    SetVersion(EngineId, String),
    Start(EngineId),
    /// Hentikan program lain yang memegang port database ini, lalu jalankan database.
    FreePort {
        id: EngineId,
        port: NonZeroU16,
        pid: u32,
    },
    /// Pindah ke port bebas terdekat, lalu jalankan database.
    UseFreePort(EngineId),
    Stop(EngineId),
    SetPort(EngineId, NonZeroU16),
    AutoStart(EngineId, bool),
    Background(bool),
    LaunchAtStartup(bool),
    McpEnabled(bool),
    McpWrite(bool),
    McpManage(bool),
    McpPort(NonZeroU16),
    McpRegenerate,
    SetTheme(ThemePreference),
    SetLanguage(Language),
    /// Muat berkas konfigurasi ke editor. Tidak melalui `Finished` dan tidak membuat UI sibuk.
    ReadConfig(EngineId),
    SaveConfig(EngineId, String),
    ResetConfig(EngineId),
    Reset(EngineId),
    /// Pembacaan daftar untuk tab Cadangan, Kelola, dan Ekstensi. Seperti `ReadConfig`, tidak
    /// membuat UI sibuk; hasilnya datang sebagai `Event::*Loaded`.
    ListBackups(EngineId),
    ListDatabases(EngineId),
    ListExtensions(EngineId, String),
    CreateBackup(EngineId),
    RestoreBackup(EngineId, String),
    DeleteBackup(EngineId, String),
    CreateDatabase(EngineId, String),
    DropDatabase(EngineId, String),
    SetPassword(EngineId, String),
    SetExtension(EngineId, String, String, bool),
    /// Klien data. Seperti query lain tidak membuat UI sibuk dan berjalan di tugas terpisah supaya
    /// kueri lambat tidak menahan Start/Stop. `token` dikembalikan apa adanya di `Event::Browse`
    /// agar jawaban usang (pengguna sudah pindah tabel) bisa dibuang.
    Browse {
        id: EngineId,
        token: u64,
        command: BrowseCommand,
    },
    Quit,
}

#[derive(Clone)]
pub enum BrowseCommand {
    Containers,
    Objects {
        container: String,
        search: String,
    },
    Rows {
        container: String,
        object: BrowseObject,
        request: RowRequest,
    },
    Structure {
        container: String,
        object: BrowseObject,
    },
    Console {
        container: String,
        input: String,
    },
}

/// Jawaban klien data untuk satu `Command::Browse`.
pub struct BrowseReply {
    pub id: EngineId,
    pub token: u64,
    pub result: BrowseResult,
}

pub enum BrowseResult {
    Containers(Result<Vec<Container>, String>),
    Objects(Result<Vec<BrowseObject>, String>),
    Rows(Result<Grid, String>),
    Structure(Result<Grid, String>),
    Console {
        result: Result<Grid, String>,
        elapsed: Duration,
    },
}

pub struct Database {
    pub id: EngineId,
    pub available: bool,
    pub config: Option<DatabaseConfig>,
    pub connection: Option<ConnectionInfo>,
    pub connection_error: Option<String>,
    pub capabilities: Option<Capabilities>,
    /// Kemampuan klien data bawaan; `None` bila engine tidak punya.
    pub browse: Option<BrowseFeatures>,
    pub tools: ClientTools,
    pub log_files: Vec<LogFile>,
}

/// Keadaan server MCP yang sebenarnya (bukan sekadar pengaturannya).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum McpStatus {
    #[default]
    Stopped,
    Running(u16),
    Failed(String),
}

pub struct Settings {
    pub databases: Vec<Database>,
    pub background: bool,
    pub launch_at_startup: bool,
    pub mcp: McpConfig,
    pub theme: ThemePreference,
    /// Bahasa yang berlaku: pilihan pengguna atau hasil deteksi sistem.
    pub language: Language,
}

impl Settings {
    pub async fn read(manager: &DatabaseManager) -> Self {
        let config = manager.configuration().await;
        let mut databases = Vec::with_capacity(EngineId::ALL.len());
        for id in EngineId::ALL {
            let mut database = Database {
                id,
                available: engines::supported(id),
                config: config.databases.get(&id).cloned(),
                connection: None,
                connection_error: None,
                capabilities: manager.capabilities(id).ok(),
                browse: manager.browse_features(id),
                tools: ClientTools::default(),
                log_files: Vec::new(),
            };
            if database.config.is_some() {
                database.tools = manager.client_tools(id).await.unwrap_or_default();
                database.log_files = manager.log_files(id).await.unwrap_or_default();
                match manager.connection_info(id).await {
                    Ok(connection) => database.connection = Some(connection),
                    Err(error) => database.connection_error = Some(error.to_string()),
                }
            }
            databases.push(database);
        }
        Self {
            databases,
            background: config.keep_running_on_exit,
            launch_at_startup: config.launch_at_startup,
            mcp: config.mcp.clone(),
            theme: config.theme,
            language: config.language.unwrap_or_else(Language::detect),
        }
    }

    pub fn get(&self, id: EngineId) -> &Database {
        self.databases
            .iter()
            .find(|database| database.id == id)
            .expect("registered engine")
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Process {
    pub pid: u32,
    /// Total RAM (working set) seluruh proses anak, dalam byte.
    pub memory: Option<u64>,
    /// CPU seluruh proses anak sebagai persen dari total kapasitas CPU, dikali 10.
    pub cpu_tenths: Option<u32>,
    /// Jumlah proses (induk + anak). PostgreSQL membuat banyak proses.
    pub processes: u32,
    /// Lama proses induk berjalan, dalam detik.
    pub uptime_secs: Option<u64>,
    /// Laju baca dan tulis disk seluruh proses anak, byte per detik.
    pub read_bps: u64,
    pub write_bps: u64,
}

/// Ukuran folder di disk, dihitung berkala di luar thread UI.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Storage {
    pub data_bytes: u64,
    pub binary_bytes: u64,
}

pub enum Event {
    Progress(EngineId, InstallProgress),
    Processes(BTreeMap<EngineId, Process>),
    Storage(BTreeMap<EngineId, Storage>),
    ConfigLoaded(EngineId, Result<ConfigDoc, String>),
    BackupsLoaded(EngineId, Result<Vec<BackupInfo>, String>),
    DatabasesLoaded(EngineId, Result<Vec<DatabaseEntry>, String>),
    ExtensionsLoaded(EngineId, String, Result<Vec<Extension>, String>),
    Browse(BrowseReply),
    Mcp(McpStatus),
    /// Database gagal jalan karena port-nya dipakai program lain.
    PortBusy {
        id: EngineId,
        port: NonZeroU16,
        owner: PortOwner,
    },
    /// Pengaturan dimuat ulang karena MCP mengubah sesuatu (pasang, jalankan, port, ...).
    Settings(Box<Settings>),
    Finished {
        command: Option<Command>,
        settings: Option<Settings>,
        result: Result<String, String>,
    },
    Quit,
    #[cfg(windows)]
    TrayOpen,
    #[cfg(windows)]
    TrayToggle(EngineId),
    #[cfg(windows)]
    TrayQuit,
}

pub async fn run(
    manager: Arc<DatabaseManager>,
    mut commands: UnboundedReceiver<Command>,
    events: UnboundedSender<Event>,
    auto_start: Vec<EngineId>,
) {
    let mut system = System::new().ok();
    let mut mcp_server = None;
    // Dibangunkan server MCP setiap kali ia mengubah sesuatu yang tampil di antarmuka.
    let mcp_changed = Arc::new(Notify::new());
    sync_mcp(&manager, &mut mcp_server, &events, &mcp_changed).await;
    if !auto_start.is_empty() {
        let mut errors = Vec::new();
        for id in auto_start {
            if let Err(error) = start(&manager, id).await {
                report_port_conflict(&manager, &events, id).await;
                errors.push(tf!(
                    "Auto-start of {name} failed. {error}",
                    name = id.display_name(),
                    error = error
                ));
            }
        }
        let result = if errors.is_empty() {
            Ok(t("Auto-start finished.").into())
        } else {
            Err(errors.join("\n"))
        };
        let _ = events.send(Event::Finished {
            command: None,
            settings: None,
            result,
        });
    }

    let mut previous = BTreeMap::new();
    let mut previous_storage = BTreeMap::new();
    // Mulai di 14 supaya tick pertama langsung menghitung ukuran disk.
    let mut ticks = 14u32;
    let mut timer = tokio::time::interval(Duration::from_secs(1));
    timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            command = commands.recv() => {
                let Some(command) = command else { break };
                if matches!(command, Command::Quit) {
                    match manager.shutdown().await {
                        Ok(()) => {
                            if let Some(server) = mcp_server.take() {
                                server.stop().await;
                            }
                            let _ = events.send(Event::Quit);
                            break;
                        }
                        Err(error) => {
                            let _ = events.send(Event::Finished {
                                command: Some(command),
                                settings: None,
                                result: Err(tf!("DB Run could not be closed yet. {error}", error = error)),
                            });
                        }
                    }
                    continue;
                }
                if let Command::Browse { id, token, command } = command {
                    spawn_browse(Arc::clone(&manager), events.clone(), id, token, command);
                    continue;
                }
                if is_query(&command) {
                    run_query(&manager, &events, &command).await;
                    continue;
                }
                let mut result = execute(&manager, &events, &command).await.map_err(|error| error.to_string());
                if result.is_err()
                    && let Command::Start(id) | Command::FreePort { id, .. } | Command::UseFreePort(id) = command
                {
                    report_port_conflict(&manager, &events, id).await;
                }
                if matches!(command, Command::McpEnabled(_) | Command::McpPort(_)) {
                    // Jalankan/hentikan/pindahkan server sesuai pengaturan baru; gagal bind = galat.
                    if let McpStatus::Failed(message) = sync_mcp(&manager, &mut mcp_server, &events, &mcp_changed).await
                        && result.is_ok()
                    {
                        result = Err(message);
                    }
                }
                let settings = if matches!(command, Command::Start(_) | Command::Stop(_)) {
                    None
                } else {
                    Some(Settings::read(&manager).await)
                };
                publish_processes(&manager, system.as_mut(), &events, &mut previous).await;
                publish_storage(&manager, &events, &mut previous_storage).await;
                let _ = events.send(Event::Finished { command: Some(command), settings, result });
            }
            _ = mcp_changed.notified() => {
                let _ = events.send(Event::Settings(Box::new(Settings::read(&manager).await)));
                publish_processes(&manager, system.as_mut(), &events, &mut previous).await;
                publish_storage(&manager, &events, &mut previous_storage).await;
            }
            _ = timer.tick() => {
                publish_processes(&manager, system.as_mut(), &events, &mut previous).await;
                ticks = ticks.wrapping_add(1);
                if ticks.is_multiple_of(15) {
                    publish_storage(&manager, &events, &mut previous_storage).await;
                }
            }
        }
    }
}

async fn execute(
    manager: &DatabaseManager,
    events: &UnboundedSender<Event>,
    command: &Command,
) -> EngineResult<String> {
    match *command {
        Command::Install(id, ref version) => {
            manager
                .install(id, version, &|progress| {
                    let _ = events.send(Event::Progress(id, progress));
                })
                .await?;
            Ok(tf!(
                "{name} {version} is ready to use.",
                name = id.display_name(),
                version = version
            ))
        }
        Command::Uninstall(id, ref version) => {
            manager.uninstall(id, version).await?;
            Ok(tf!(
                "{name} {version} removed. Data was not deleted.",
                name = id.display_name(),
                version = version
            ))
        }
        Command::SetVersion(id, ref version) => {
            manager.set_active(id, version).await?;
            Ok(tf!(
                "{name} {version} is now the active version.",
                name = id.display_name(),
                version = version
            ))
        }
        Command::Start(id) => {
            start(manager, id).await?;
            Ok(tf!("{name} started.", name = id.display_name()))
        }
        Command::FreePort { id, port, pid } => {
            manager.release_port(port, pid).await?;
            start(manager, id).await?;
            Ok(tf!("{name} started.", name = id.display_name()))
        }
        Command::UseFreePort(id) => {
            let port = manager.free_port_for(id).await?;
            manager.set_port(id, port).await?;
            start(manager, id).await?;
            Ok(tf!(
                "{name} started on port {port}.",
                name = id.display_name(),
                port = port
            ))
        }
        Command::Stop(id) => {
            manager.stop(id).await?;
            Ok(tf!("{name} stopped.", name = id.display_name()))
        }
        Command::SetPort(id, port) => {
            manager.set_port(id, port).await?;
            Ok(t("Port saved.").into())
        }
        Command::AutoStart(id, enabled) => {
            manager.set_auto_start(id, enabled).await?;
            Ok(t("Auto-start setting saved.").into())
        }
        Command::Background(enabled) => {
            manager.set_keep_running_on_exit(enabled).await?;
            Ok(t("Background setting saved.").into())
        }
        Command::LaunchAtStartup(enabled) => {
            manager.set_launch_at_startup(enabled).await?;
            Ok(if enabled {
                t("DB Run will start when you sign in.")
            } else {
                t("DB Run will no longer start when you sign in.")
            }
            .into())
        }
        Command::McpEnabled(enabled) => {
            manager.set_mcp_enabled(enabled).await?;
            Ok(if enabled {
                t("MCP server enabled.")
            } else {
                t("MCP server disabled.")
            }
            .into())
        }
        Command::McpWrite(allow) => {
            manager.set_mcp_write(allow).await?;
            Ok(if allow {
                t("AI clients can now change data.")
            } else {
                t("AI clients are read-only again.")
            }
            .into())
        }
        Command::McpManage(allow) => {
            manager.set_mcp_manage(allow).await?;
            Ok(if allow {
                t("AI clients can now manage your databases.")
            } else {
                t("AI clients can no longer manage your databases.")
            }
            .into())
        }
        Command::McpPort(port) => {
            manager.set_mcp_port(port).await?;
            Ok(t("MCP port saved.").into())
        }
        Command::McpRegenerate => {
            manager.regenerate_mcp_token().await?;
            Ok(t("A new token was created. Update your AI clients with it.").into())
        }
        Command::SetTheme(theme) => {
            manager.set_theme(theme).await?;
            Ok(match theme {
                ThemePreference::Dark => t("Dark mode enabled.").into(),
                ThemePreference::Light => t("Light mode enabled.").into(),
            })
        }
        Command::SaveConfig(id, ref text) => {
            let doc = manager.write_config(id, text).await?;
            let _ = events.send(Event::ConfigLoaded(id, Ok(doc)));
            Ok(config_message(manager, id, false).await)
        }
        Command::ResetConfig(id) => {
            let doc = manager.reset_config(id).await?;
            let _ = events.send(Event::ConfigLoaded(id, Ok(doc)));
            Ok(config_message(manager, id, true).await)
        }
        Command::ReadConfig(_) => {
            unreachable!("reading the configuration is handled by the worker")
        }
        Command::SetLanguage(language) => {
            manager.set_language(language).await?;
            Ok(String::new())
        }
        Command::Reset(id) => {
            manager.reset_data(id).await?;
            Ok(tf!("{name} data deleted.", name = id.display_name()))
        }
        Command::ListBackups(_) | Command::ListDatabases(_) | Command::ListExtensions(..) => {
            unreachable!("queries are handled by the worker")
        }
        Command::CreateBackup(id) => {
            let name = id.display_name();
            let was_running = stop_if_running(manager, id).await?;
            let result = manager.create_backup(id).await;
            let restart = restart_if(manager, id, was_running).await;
            let _ = events.send(Event::BackupsLoaded(
                id,
                manager
                    .list_backups(id)
                    .await
                    .map_err(|error| error.to_string()),
            ));
            let info = result?;
            restart?;
            let message = tf!(
                "Backup {file} created ({size}).",
                file = info.name,
                size = format_size(info.size)
            );
            Ok(if was_running {
                tf!(
                    "{message} {name} is running again.",
                    message = message,
                    name = name
                )
            } else {
                message
            })
        }
        Command::RestoreBackup(id, ref file) => {
            let was_running = stop_if_running(manager, id).await?;
            let result = manager.restore_backup(id, file).await;
            let restart = restart_if(manager, id, was_running && result.is_ok()).await;
            let _ = events.send(Event::BackupsLoaded(
                id,
                manager
                    .list_backups(id)
                    .await
                    .map_err(|error| error.to_string()),
            ));
            result?;
            restart?;
            Ok(tf!(
                "{name} restored from {file}. The previous data was saved as a safety backup.",
                name = id.display_name(),
                file = file
            ))
        }
        Command::DeleteBackup(id, ref file) => {
            manager.delete_backup(id, file).await?;
            let _ = events.send(Event::BackupsLoaded(
                id,
                manager
                    .list_backups(id)
                    .await
                    .map_err(|error| error.to_string()),
            ));
            Ok(t("Backup deleted.").into())
        }
        Command::CreateDatabase(id, ref database) => {
            manager.create_database(id, database).await?;
            send_databases(manager, events, id).await;
            Ok(tf!("Database {database} created.", database = database))
        }
        Command::DropDatabase(id, ref database) => {
            manager.drop_database(id, database).await?;
            send_databases(manager, events, id).await;
            Ok(tf!("Database {database} deleted.", database = database))
        }
        Command::SetPassword(id, ref password) => {
            manager.set_password(id, password).await?;
            Ok(tf!("{name} password changed.", name = id.display_name()))
        }
        Command::SetExtension(id, ref database, ref extension, enabled) => {
            manager
                .set_extension(id, database, extension, enabled)
                .await?;
            let _ = events.send(Event::ExtensionsLoaded(
                id,
                database.clone(),
                manager
                    .list_extensions(id, database)
                    .await
                    .map_err(|error| error.to_string()),
            ));
            Ok(if enabled {
                tf!(
                    "Extension {extension} enabled in {database}.",
                    extension = extension,
                    database = database
                )
            } else {
                tf!(
                    "Extension {extension} disabled in {database}.",
                    extension = extension,
                    database = database
                )
            })
        }
        Command::Browse { .. } => unreachable!("browsing is handled by the worker"),
        Command::Quit => unreachable!("quit is handled by the worker"),
    }
}

/// Samakan server MCP dengan pengaturan: nyalakan, matikan, atau pindahkan port. Mengirim
/// `Event::Mcp` dengan keadaan sebenarnya, termasuk kegagalan (mis. port dipakai aplikasi lain).
async fn sync_mcp(
    manager: &Arc<DatabaseManager>,
    server: &mut Option<McpServer>,
    events: &UnboundedSender<Event>,
    changed: &Arc<Notify>,
) -> McpStatus {
    let config = manager.configuration().await.mcp;
    let wanted = config.enabled.then_some(config.port);
    if server.as_ref().map(McpServer::port) == wanted {
        let status = wanted.map_or(McpStatus::Stopped, McpStatus::Running);
        let _ = events.send(Event::Mcp(status.clone()));
        return status;
    }
    if let Some(running) = server.take() {
        running.stop().await;
    }
    let status = match wanted {
        None => McpStatus::Stopped,
        Some(port) => {
            match McpServer::start(Arc::clone(manager), port, Arc::clone(changed)).await {
                Ok(started) => {
                    *server = Some(started);
                    McpStatus::Running(port)
                }
                Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => {
                    McpStatus::Failed(tf!(
                        "Port {port} is being used by another application. Change the port in Settings.",
                        port = port
                    ))
                }
                Err(error) => McpStatus::Failed(tf!(
                    "The MCP server could not start on port {port} ({error}).",
                    port = port,
                    error = error
                )),
            }
        }
    };
    let _ = events.send(Event::Mcp(status.clone()));
    status
}

/// Jalankan satu permintaan klien data di tugas sendiri dan kirim jawabannya sebagai `Event::Browse`.
fn spawn_browse(
    manager: Arc<DatabaseManager>,
    events: UnboundedSender<Event>,
    id: EngineId,
    token: u64,
    command: BrowseCommand,
) {
    tokio::spawn(async move {
        let result = match command {
            BrowseCommand::Containers => BrowseResult::Containers(
                manager
                    .browse_containers(id)
                    .await
                    .map_err(|error| error.to_string()),
            ),
            BrowseCommand::Objects { container, search } => BrowseResult::Objects(
                manager
                    .browse_objects(id, &container, &search)
                    .await
                    .map_err(|error| error.to_string()),
            ),
            BrowseCommand::Rows {
                container,
                object,
                request,
            } => BrowseResult::Rows(
                manager
                    .browse_rows(id, &container, &object, &request)
                    .await
                    .map_err(|error| error.to_string()),
            ),
            BrowseCommand::Structure { container, object } => BrowseResult::Structure(
                manager
                    .browse_structure(id, &container, &object)
                    .await
                    .map_err(|error| error.to_string()),
            ),
            BrowseCommand::Console { container, input } => {
                let started = Instant::now();
                let result = manager
                    .run_console(id, &container, &input)
                    .await
                    .map_err(|error| error.to_string());
                BrowseResult::Console {
                    result,
                    elapsed: started.elapsed(),
                }
            }
        };
        let _ = events.send(Event::Browse(BrowseReply { id, token, result }));
    });
}

fn is_query(command: &Command) -> bool {
    matches!(
        command,
        Command::ReadConfig(_)
            | Command::ListBackups(_)
            | Command::ListDatabases(_)
            | Command::ListExtensions(..)
    )
}

async fn run_query(manager: &DatabaseManager, events: &UnboundedSender<Event>, command: &Command) {
    match command {
        Command::ReadConfig(id) => {
            let doc = manager
                .read_config(*id)
                .await
                .map_err(|error| error.to_string());
            let _ = events.send(Event::ConfigLoaded(*id, doc));
        }
        Command::ListBackups(id) => {
            let list = manager
                .list_backups(*id)
                .await
                .map_err(|error| error.to_string());
            let _ = events.send(Event::BackupsLoaded(*id, list));
        }
        Command::ListDatabases(id) => send_databases(manager, events, *id).await,
        Command::ListExtensions(id, database) => {
            let list = manager
                .list_extensions(*id, database)
                .await
                .map_err(|error| error.to_string());
            let _ = events.send(Event::ExtensionsLoaded(*id, database.clone(), list));
        }
        _ => {}
    }
}

async fn send_databases(manager: &DatabaseManager, events: &UnboundedSender<Event>, id: EngineId) {
    let list = manager
        .list_databases(id)
        .await
        .map_err(|error| error.to_string());
    let _ = events.send(Event::DatabasesLoaded(id, list));
}

/// Hentikan database bila berjalan; kembalikan apakah tadinya berjalan.
async fn stop_if_running(manager: &DatabaseManager, id: EngineId) -> EngineResult<bool> {
    let running = matches!(manager.status(id).await?, EngineStatus::Running { .. });
    if running {
        manager.stop(id).await?;
    }
    Ok(running)
}

async fn restart_if(manager: &DatabaseManager, id: EngineId, restart: bool) -> EngineResult<()> {
    if restart {
        start(manager, id).await?;
    }
    Ok(())
}

fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KiB", "MiB", "GiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

async fn publish_storage(
    manager: &DatabaseManager,
    events: &UnboundedSender<Event>,
    previous: &mut BTreeMap<EngineId, Storage>,
) {
    let config = manager.configuration().await;
    let targets = config
        .databases
        .iter()
        .map(|(id, database)| {
            let instance = database.instance();
            (*id, instance.data_dir, instance.binary_dir)
        })
        .collect::<Vec<_>>();
    let storage = tokio::task::spawn_blocking(move || {
        targets
            .into_iter()
            .map(|(id, data, binary)| {
                (
                    id,
                    Storage {
                        data_bytes: directory_size(&data),
                        binary_bytes: directory_size(&binary),
                    },
                )
            })
            .collect::<BTreeMap<_, _>>()
    })
    .await
    .unwrap_or_default();
    if storage != *previous {
        let _ = events.send(Event::Storage(storage.clone()));
        *previous = storage;
    }
}

/// Hasil simpan/reset konfigurasi; mengingatkan restart bila databasenya sedang berjalan.
async fn config_message(manager: &DatabaseManager, id: EngineId, reset: bool) -> String {
    let running = matches!(manager.status(id).await, Ok(EngineStatus::Running { .. }));
    let name = id.display_name();
    match (reset, running) {
        (false, false) => tf!("{name} configuration saved.", name = name),
        (false, true) => tf!(
            "{name} configuration saved. Restart {name} to apply the changes.",
            name = name
        ),
        (true, false) => tf!("{name} configuration reset to default.", name = name),
        (true, true) => tf!(
            "{name} configuration reset to default. Restart {name} to apply the changes.",
            name = name
        ),
    }
}

/// Bila `id` gagal jalan karena program lain memegang port-nya, kabari antarmuka siapa pemegangnya.
async fn report_port_conflict(
    manager: &DatabaseManager,
    events: &UnboundedSender<Event>,
    id: EngineId,
) {
    let Some(port) = manager
        .configuration()
        .await
        .databases
        .get(&id)
        .map(|database| database.port)
    else {
        return;
    };
    if let Some(owner) = manager.port_owner(port).await {
        let _ = events.send(Event::PortBusy { id, port, owner });
    }
}

async fn start(manager: &DatabaseManager, id: EngineId) -> EngineResult<()> {
    if manager.start(id).await? == EngineStatus::Stopped {
        return Err(tf!(
            "{name} stopped while starting. See the Logs & processes tab.",
            name = id.display_name()
        )
        .into());
    }
    Ok(())
}

async fn publish_processes(
    manager: &DatabaseManager,
    system: Option<&mut System>,
    events: &UnboundedSender<Event>,
    previous: &mut BTreeMap<EngineId, Process>,
) {
    let mut processes = BTreeMap::new();
    for id in EngineId::ALL {
        match manager.status(id).await {
            Ok(EngineStatus::Running { pid }) => {
                processes.insert(
                    id,
                    Process {
                        pid,
                        memory: None,
                        cpu_tenths: None,
                        processes: 1,
                        uptime_secs: None,
                        read_bps: 0,
                        write_bps: 0,
                    },
                );
            }
            Ok(EngineStatus::Stopped) => {}
            Err(_) => {
                if let Some(process) = previous.get(&id) {
                    processes.insert(id, *process);
                }
            }
        }
    }
    if let Some(system) = system
        && !processes.is_empty()
    {
        system.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing()
                .with_memory()
                .with_cpu()
                .with_disk_usage(),
        );
        let cores = std::thread::available_parallelism().map_or(1, usize::from) as f32;
        for process in processes.values_mut() {
            let tree = process_tree(system, Pid::from_u32(process.pid));
            if tree.is_empty() {
                continue;
            }
            let (mut memory, mut cpu, mut read, mut write) = (0u64, 0f32, 0u64, 0u64);
            for item in tree.iter().filter_map(|pid| system.process(*pid)) {
                let disk = item.disk_usage();
                memory += item.memory();
                cpu += item.cpu_usage();
                read += disk.read_bytes;
                write += disk.written_bytes;
            }
            process.memory = Some(memory);
            process.cpu_tenths = Some((cpu / cores * 10.0).round().clamp(0.0, 1000.0) as u32);
            process.read_bps = read;
            process.write_bps = write;
            process.uptime_secs = system
                .process(Pid::from_u32(process.pid))
                .map(|item| item.run_time());
            process.processes = tree.len() as u32;
        }
    }
    // Selama ada database aktif, kirim tiap detik agar riwayat grafik tidak bolong.
    if processes != *previous || !processes.is_empty() {
        let _ = events.send(Event::Processes(processes.clone()));
        *previous = processes;
    }
}
