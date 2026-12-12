mod assets;
mod data;
mod data_fmt;
mod data_suggest;
#[cfg(windows)]
mod tray;
mod view;
mod worker;

use std::{
    cell::RefCell,
    collections::{BTreeMap, VecDeque},
    num::NonZeroU16,
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use dbrun::{
    core::{
        backup::BackupInfo,
        config::{AppPaths, EngineId, ThemePreference},
        engine::{DatabaseEntry, EngineResult, Extension, InstallProgress},
        manager::{DatabaseManager, LogEntry},
    },
    engines,
    i18n::{self, Language, t},
    mcp::guide::Client as McpClient,
    tf,
};
use gpui_kit::{
    AppContext as _, Bounds, ClipboardItem, Context, Entity, KeyBinding, Task, TitlebarOptions,
    Window, WindowBounds, WindowOptions,
    component::input::{EditorState, InputState, ShowCompletions},
    px, size,
};
use tokio::sync::broadcast::{self, error::TryRecvError};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use self::{
    data::DataState,
    worker::{Command, Event, McpStatus, Process, Settings, Storage},
};

const LOG_LIMIT: usize = 500;

/// Database yang gagal jalan karena program lain memegang port-nya.
struct PortConflict {
    id: EngineId,
    port: std::num::NonZeroU16,
    owner: dbrun::core::port::PortOwner,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Page {
    Home,
    Settings,
    /// Server MCP dan panduan menyambungkan klien AI.
    Mcp,
    /// Halaman satu engine. Daftar versi adalah salah satu tab-nya.
    Database(EngineId),
}

/// PageTab di halaman sebuah database.
#[derive(Clone, Copy, Eq, PartialEq)]
enum PageTab {
    Connection,
    /// Klien data bawaan; hanya untuk engine yang punya `browse_features`.
    Data,
    Versions,
    Configuration,
    Logs,
    Backups,
}

/// Tampilan tab Konfigurasi: editor teks mentah atau formulir pengaturan umum.
#[derive(Clone, Copy, Default, Eq, PartialEq)]
enum ConfigMode {
    #[default]
    Editor,
    Form,
}

/// Daftar ekstensi satu database (PostgreSQL).
struct ExtensionsView {
    database: String,
    list: Result<Vec<Extension>, String>,
}

/// Pemasangan yang sedang berjalan.
struct Installation {
    id: EngineId,
    version: String,
    progress: InstallProgress,
}

pub fn run(start_hidden: bool) -> EngineResult<()> {
    let paths = AppPaths::discover()?;
    let config_path = paths.config_file.display().to_string();
    // Hanya satu DB Run per folder konfigurasi. Instance kedua membangunkan yang pertama lalu
    // keluar, supaya tidak ada dua jendela, dua tray, dan dua penulis `config.toml`.
    let instance =
        match dbrun::core::instance::acquire(&paths.config_file.with_file_name("dbrun.lock"))? {
            dbrun::core::instance::Outcome::Primary(guard) => guard,
            dbrun::core::instance::Outcome::AlreadyRunning => return Ok(()),
        };
    let manager = Arc::new(DatabaseManager::load(paths, engines::registered()).map_err(
        |error| {
            tf!(
                "Failed to load the DB Run configuration at {path} ({error})",
                path = config_path,
                error = error
            )
        },
    )?);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    // Token MCP dibuat sekali supaya panduan di Pengaturan bisa menampilkannya.
    let _ = runtime.block_on(manager.ensure_mcp_token());
    let settings = runtime.block_on(Settings::read(&manager));
    i18n::set(settings.language);
    // Perbarui pendaftaran login supaya tetap menunjuk ke berkas program yang sekarang berjalan.
    let autostart_error = if settings.launch_at_startup {
        dbrun::core::autostart::set(true).err()
    } else {
        None
    };
    let auto_start = settings
        .databases
        .iter()
        .filter(|database| {
            database.available
                && database
                    .config
                    .as_ref()
                    .is_some_and(|config| config.auto_start)
        })
        .map(|database| database.id)
        .collect::<Vec<_>>();
    let starting = !auto_start.is_empty();
    let (commands, request_queue) = unbounded_channel();
    let (events, event_queue) = unbounded_channel();
    if let Some(error) = autostart_error {
        // Tampil di bilah pesan begitu jendela terbuka, bukan hilang diam-diam.
        let _ = events.send(Event::Finished {
            command: None,
            settings: None,
            result: Err(tf!(
                "Could not update launch at startup. {error}",
                error = error
            )),
        });
    }
    let worker = runtime.spawn(worker::run(
        Arc::clone(&manager),
        request_queue,
        events.clone(),
        auto_start,
    ));
    #[cfg(windows)]
    {
        let show = events.clone();
        instance.on_show(move || {
            let _ = show.send(worker::Event::TrayOpen);
        });
        tray::bind(events);
    }
    #[cfg(not(windows))]
    {
        let _ = &instance;
        drop(events);
    }

    let window_manager = Arc::clone(&manager);
    let initial_theme = settings.theme;
    let open_error = Rc::new(RefCell::new(None));
    let window_error = Rc::clone(&open_error);
    gpui_kit::application()
        .with_assets(assets::DbrunAssets)
        .run(move |cx| {
            let _ = cx.text_system().add_fonts(assets::bundled_fonts());
            gpui_kit::init(cx);
            // Ctrl+Spasi membuka saran di editor (kolom filter dan konsol).
            cx.bind_keys([KeyBinding::new(
                "ctrl-space",
                ShowCompletions,
                Some("Input && mode == editor"),
            )]);
            view::apply_theme(initial_theme, cx);
            let bounds = Bounds::centered(None, size(px(1160.), px(790.)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(740.), px(560.))),
                // Saat login jendela tidak ditampilkan; ikon tray yang membukanya.
                show: !(cfg!(windows) && start_hidden),
                titlebar: Some(TitlebarOptions {
                    title: Some("DB Run".into()),
                    ..Default::default()
                }),
                ..Default::default()
            };
            // Sejak gpui-kit 0.13 jendela dibuka secara asinkron: hasilnya ditunggu di tugas latar.
            let opening = gpui_kit::open_window(options, cx, move |window, cx| {
                cx.new(|cx| {
                    #[allow(unused_mut)]
                    let mut desktop = Desktop::new(
                        window_manager,
                        config_path,
                        settings,
                        starting,
                        commands,
                        event_queue,
                        window,
                        cx,
                    );
                    #[cfg(windows)]
                    if start_hidden {
                        if desktop.tray.is_some() {
                            desktop.hidden = true;
                        } else {
                            // Tanpa ikon tray jendela yang tersembunyi tidak bisa dibuka lagi.
                            tray::restore(window);
                        }
                    }
                    desktop
                })
            });
            cx.spawn(async move |cx| match opening.await {
                Ok(_) => {
                    if !(cfg!(windows) && start_hidden) {
                        cx.update(|cx| cx.activate(true));
                    }
                }
                Err(error) => {
                    *window_error.borrow_mut() = Some(error.to_string());
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
        });

    let shutdown = runtime.block_on(manager.shutdown());
    worker.abort();
    shutdown?;
    if let Some(error) = open_error.borrow_mut().take() {
        return Err(error.into());
    }
    Ok(())
}

/// Jumlah sampel riwayat per database (1 sampel/detik = 3 menit).
const HISTORY_LEN: usize = 180;

#[derive(Clone, Copy)]
struct Sample {
    /// Persen dari total CPU dikali 10.
    cpu: u32,
    memory: u64,
}

/// Berkas konfigurasi yang sedang dimuat ke editor sebuah database.
#[derive(Default)]
struct ConfigView {
    path: String,
    /// Isi terakhir yang tersimpan di disk; pembanding untuk mendeteksi perubahan belum disimpan.
    saved: String,
    hint: Option<&'static str>,
    error: Option<String>,
}

/// Bahasa penyorotan sintaks untuk berkas konfigurasi tiap engine.
fn config_language(id: EngineId) -> &'static str {
    match id {
        EngineId::MongoDb | EngineId::Qdrant | EngineId::Elasticsearch => "yaml",
        _ => "bash",
    }
}

struct Desktop {
    manager: Arc<DatabaseManager>,
    commands: UnboundedSender<Command>,
    settings: Settings,
    processes: BTreeMap<EngineId, Process>,
    history: BTreeMap<EngineId, VecDeque<Sample>>,
    storage: BTreeMap<EngineId, Storage>,
    editors: BTreeMap<EngineId, Entity<EditorState>>,
    config_docs: BTreeMap<EngineId, ConfigView>,
    config_modes: BTreeMap<EngineId, ConfigMode>,
    /// Satu kolom isian per pengaturan di formulir (urutannya sama dengan `Capabilities::fields`).
    config_inputs: BTreeMap<EngineId, Vec<Entity<InputState>>>,
    backups: BTreeMap<EngineId, Result<Vec<BackupInfo>, String>>,
    databases: BTreeMap<EngineId, Result<Vec<DatabaseEntry>, String>>,
    extensions: BTreeMap<EngineId, ExtensionsView>,
    new_database: Entity<InputState>,
    new_password: Entity<InputState>,
    extension_search: Entity<InputState>,
    log_search: Entity<InputState>,
    /// Pencarian daftar database di sidebar dan Home.
    engine_search: Entity<InputState>,
    /// Pencarian terpisah di halaman Home (satu isian tidak boleh tampil dua kali).
    home_search: Entity<InputState>,
    log_errors_only: bool,
    /// 0 = keluaran langsung server; n > 0 = berkas log ke-n milik database.
    log_source: usize,
    log_file: Vec<String>,
    log_file_error: Option<String>,
    log_file_task: Option<Task<()>>,
    page: Page,
    tab: PageTab,
    /// Status klien data per engine yang mendukungnya; bertahan selama aplikasi terbuka.
    data: BTreeMap<EngineId, DataState>,
    /// Penghitung naik untuk token permintaan klien data.
    data_token: u64,
    /// Tinggi jendela terakhir, untuk menentukan tinggi panel Data.
    viewport_height: f32,
    port: Entity<InputState>,
    /// Keadaan server MCP yang sebenarnya, dilaporkan pekerja.
    mcp_status: McpStatus,
    mcp_port: Entity<InputState>,
    /// Klien AI yang petunjuknya sedang ditampilkan di Pengaturan.
    mcp_client: McpClient,
    /// Tampilkan token utuh (bawaan: disamarkan).
    mcp_reveal: bool,
    port_conflict: Option<PortConflict>,
    /// Tombol "hentikan program itu" sudah diklik sekali dan menunggu konfirmasi.
    confirm_free_port: bool,
    /// Ikon info yang penjelasannya sedang terbuka (menurut label).
    open_tips: std::collections::HashSet<&'static str>,
    config_path: String,
    busy: bool,
    closing: bool,
    feedback: Option<Result<String, String>>,
    /// Teks pesan informasi yang sudah dijadwalkan untuk hilang sendiri.
    dismissing: Option<String>,
    installation: Option<Installation>,
    logs: VecDeque<Arc<LogEntry>>,
    log_task: Option<Task<()>>,
    #[cfg(windows)]
    tray: Option<tray::Tray>,
    #[cfg(windows)]
    hidden: bool,
}

impl Desktop {
    #[allow(clippy::too_many_arguments)]
    fn new(
        manager: Arc<DatabaseManager>,
        config_path: String,
        settings: Settings,
        starting: bool,
        commands: UnboundedSender<Command>,
        mut events: UnboundedReceiver<Event>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let port = cx.new(|cx| InputState::new(window, cx).placeholder("1–65535"));
        let mcp_port = cx.new(|cx| InputState::new(window, cx).placeholder("1–65535"));
        let mcp_port_value = settings.mcp.port.to_string();
        mcp_port.update(cx, |state, cx| state.set_value(mcp_port_value, window, cx));
        let entity = cx.weak_entity();
        window.on_window_should_close(cx, move |window, app| {
            entity
                .update(app, |view, cx| view.close_window(window, cx))
                .is_err()
        });
        cx.spawn_in(window, async move |entity, cx| {
            while let Some(event) = events.recv().await {
                if entity
                    .update_in(cx, |view, window, cx| view.receive(event, window, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();

        let editors = EngineId::ALL
            .into_iter()
            .map(|id| {
                let editor =
                    cx.new(|cx| EditorState::new(window, cx).language(config_language(id)));
                (id, editor)
            })
            .collect();

        let config_inputs = EngineId::ALL
            .into_iter()
            .map(|id| {
                let fields = manager.capabilities(id).map_or(&[][..], |caps| caps.fields);
                (id, view::create_config_inputs(id, fields, window, cx))
            })
            .collect();
        let data = settings
            .databases
            .iter()
            .filter_map(|database| {
                let features = database.browse?;
                Some((database.id, data::create(database.id, features, window, cx)))
            })
            .collect();
        let new_database = cx.new(|cx| InputState::new(window, cx).placeholder(t("Database name")));
        let new_password = cx.new(|cx| InputState::new(window, cx).placeholder(t("New password")));
        let extension_search =
            cx.new(|cx| InputState::new(window, cx).placeholder(t("Search extensions")));
        let log_search = cx.new(|cx| InputState::new(window, cx).placeholder(t("Filter log")));
        let engine_search =
            cx.new(|cx| InputState::new(window, cx).placeholder(t("Search databases")));
        let home_search =
            cx.new(|cx| InputState::new(window, cx).placeholder(t("Search databases")));
        for input in [&extension_search, &log_search, &engine_search, &home_search] {
            cx.observe(input, |_, _, cx| cx.notify()).detach();
        }

        let mut desktop = Self {
            manager,
            commands,
            settings,
            port,
            mcp_status: McpStatus::default(),
            mcp_port,
            mcp_client: McpClient::default(),
            mcp_reveal: false,
            port_conflict: None,
            confirm_free_port: false,
            open_tips: Default::default(),
            config_modes: BTreeMap::new(),
            config_inputs,
            backups: BTreeMap::new(),
            databases: BTreeMap::new(),
            extensions: BTreeMap::new(),
            new_database,
            new_password,
            extension_search,
            log_search,
            engine_search,
            home_search,
            log_errors_only: false,
            log_source: 0,
            log_file: Vec::new(),
            log_file_error: None,
            log_file_task: None,
            config_path,
            processes: BTreeMap::new(),
            history: BTreeMap::new(),
            storage: BTreeMap::new(),
            editors,
            config_docs: BTreeMap::new(),
            page: Page::Home,
            tab: PageTab::Connection,
            data,
            data_token: 0,
            viewport_height: 790.,
            busy: starting,
            closing: false,
            feedback: starting.then(|| Ok(t("Starting databases with auto-start…").into())),
            installation: None,
            dismissing: None,
            logs: VecDeque::new(),
            log_task: None,
            #[cfg(windows)]
            tray: tray::Tray::new().ok(),
            #[cfg(windows)]
            hidden: false,
        };
        desktop.sync_tray();
        desktop
    }

    /// Samakan menu tray dengan database terpasang dan status jalannya.
    fn sync_tray(&mut self) {
        #[cfg(windows)]
        if let Some(tray) = self.tray.as_mut() {
            let entries = self
                .settings
                .databases
                .iter()
                .filter_map(|database| {
                    let config = database.config.as_ref()?;
                    Some(tray::Entry {
                        id: database.id,
                        label: format!(
                            "{} {} · port {}",
                            database.id.display_name(),
                            config.active,
                            config.port
                        ),
                        running: self.processes.contains_key(&database.id),
                        enabled: database.available && !self.busy && !self.closing,
                    })
                })
                .collect();
            tray.sync(entries);
        }
    }

    fn close_window(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.closing {
            return;
        }
        if self.settings.background {
            // Tanpa ikon tray jendela yang tersembunyi tidak bisa dibuka lagi, jadi cukup diminimalkan.
            #[cfg(windows)]
            if self.tray.is_some() && tray::hide(window).is_ok() {
                self.hidden = true;
                return;
            }
            window.minimize_window();
        } else {
            self.submit(Command::Quit, cx);
        }
    }

    fn navigate(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        if self.closing {
            return;
        }
        self.log_task = None;
        self.log_file_task = None;
        self.log_source = 0;
        self.logs.clear();
        self.open_tips.clear();
        self.confirm_free_port = false;
        self.page = page;
        self.tab = PageTab::Connection;
        if let Page::Database(id) = page {
            match &self.settings.get(id).config {
                Some(database) => self.port.update(cx, |state, cx| {
                    state.set_value(database.port.to_string(), window, cx)
                }),
                // Belum terpasang: langsung ke tab Versi.
                None => self.tab = PageTab::Versions,
            }
        }
        cx.notify();
    }

    /// PageTab yang tampil untuk sebuah database, berurutan.
    fn tabs(&self, id: EngineId) -> Vec<PageTab> {
        let mut tabs = vec![PageTab::Connection];
        if self.settings.get(id).browse.is_some() {
            tabs.push(PageTab::Data);
        }
        tabs.extend([
            PageTab::Versions,
            PageTab::Configuration,
            PageTab::Logs,
            PageTab::Backups,
        ]);
        tabs
    }

    fn select_tab(&mut self, tab: PageTab, cx: &mut Context<Self>) {
        if self.tab == tab || self.closing {
            return;
        }
        self.tab = tab;
        self.log_task = None;
        self.log_file_task = None;
        self.log_source = 0;
        self.logs.clear();
        if let Page::Database(id) = self.page {
            self.load_tab(id, cx);
        }
        cx.notify();
    }

    /// Muat data yang dibutuhkan tab yang sedang terbuka.
    fn load_tab(&mut self, id: EngineId, cx: &mut Context<Self>) {
        match self.tab {
            PageTab::Logs => self.watch_logs(id, cx),
            PageTab::Configuration => {
                if !self.config_dirty(id, cx) {
                    self.load_config(id);
                }
            }
            PageTab::Backups => {
                let _ = self.commands.send(Command::ListBackups(id));
            }
            PageTab::Data => self.data_activate(id, cx),
            PageTab::Connection | PageTab::Versions => {}
        }
    }

    /// Minta daftar database dan ekstensi bila server berjalan.
    fn load_manage(&mut self, id: EngineId, cx: &mut Context<Self>) {
        let Some(caps) = self.settings.get(id).capabilities else {
            return;
        };
        if !self.processes.contains_key(&id) {
            return;
        }
        if caps.admin.databases {
            let _ = self.commands.send(Command::ListDatabases(id));
        }
        if caps.admin.extensions {
            let database = self
                .extensions
                .get(&id)
                .map_or_else(|| "postgres".to_owned(), |view| view.database.clone());
            let _ = self.commands.send(Command::ListExtensions(id, database));
        }
        cx.notify();
    }

    /// Minta worker membaca berkas konfigurasi; hasilnya masuk lewat `Event::ConfigLoaded`.
    fn load_config(&mut self, id: EngineId) {
        if self.settings.get(id).config.is_some() {
            let _ = self.commands.send(Command::ReadConfig(id));
        }
    }

    /// Apakah isi editor berbeda dari yang tersimpan di disk.
    fn config_dirty(&self, id: EngineId, cx: &gpui_kit::App) -> bool {
        match (self.editors.get(&id), self.config_docs.get(&id)) {
            (Some(editor), Some(doc)) if doc.error.is_none() => {
                editor.read(cx).value().as_ref() != doc.saved
            }
            _ => false,
        }
    }

    fn save_config(&mut self, id: EngineId, cx: &mut Context<Self>) {
        if let Some(editor) = self.editors.get(&id) {
            let text = editor.read(cx).value().to_string();
            self.submit(Command::SaveConfig(id, text), cx);
        }
    }

    /// Buang perubahan yang belum disimpan dan kembalikan isi editor ke isi di disk.
    fn discard_config(&mut self, id: EngineId, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(editor), Some(doc)) = (self.editors.get(&id), self.config_docs.get(&id)) else {
            return;
        };
        let saved = doc.saved.clone();
        editor.update(cx, |state, cx| state.set_value(saved, window, cx));
        cx.notify();
    }

    /// Tampilkan berkas konfigurasi di File Explorer.
    fn reveal_config(&mut self, id: EngineId) {
        let Some(doc) = self.config_docs.get(&id) else {
            return;
        };
        let path = std::path::PathBuf::from(&doc.path);
        #[cfg(windows)]
        {
            let _ = std::process::Command::new("explorer")
                .arg(format!("/select,{}", path.display()))
                .spawn();
        }
        #[cfg(not(windows))]
        if let Some(folder) = path.parent() {
            let _ = std::process::Command::new("xdg-open").arg(folder).spawn();
        }
    }

    /// Pesan informasi hilang sendiri. Pesan galat bertahan sampai ditutup.
    fn dismiss_feedback_later(&mut self, cx: &mut Context<Self>) {
        let Some(Ok(text)) = &self.feedback else {
            self.dismissing = None;
            return;
        };
        if self.busy || self.dismissing.as_ref() == Some(text) {
            return;
        }
        let text = text.clone();
        self.dismissing = Some(text.clone());
        cx.spawn(async move |entity, cx| {
            cx.background_executor().timer(Duration::from_secs(5)).await;
            let _ = entity.update(cx, |view, cx| {
                if matches!(&view.feedback, Some(Ok(current)) if *current == text) && !view.busy {
                    view.feedback = None;
                    view.dismissing = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn copy(&mut self, value: &str, cx: &mut Context<Self>) {
        if !value.is_empty() && !self.closing {
            cx.write_to_clipboard(ClipboardItem::new_string(value.to_owned()));
            self.feedback = Some(Ok(t("Copied to clipboard.").into()));
            self.dismiss_feedback_later(cx);
            cx.notify();
        }
    }

    fn toggle_theme(&mut self, cx: &mut Context<Self>) {
        let next = match self.settings.theme {
            ThemePreference::Dark => ThemePreference::Light,
            ThemePreference::Light => ThemePreference::Dark,
        };
        self.set_theme(next, cx);
    }

    fn set_theme(&mut self, theme: ThemePreference, cx: &mut Context<Self>) {
        if self.closing || self.settings.theme == theme {
            return;
        }
        self.settings.theme = theme;
        view::apply_theme(theme, cx);
        if !self.busy {
            let _ = self.commands.send(Command::SetTheme(theme));
        }
        cx.notify();
    }

    fn set_language(&mut self, language: Language, window: &mut Window, cx: &mut Context<Self>) {
        if self.closing || self.settings.language == language {
            return;
        }
        self.settings.language = language;
        i18n::set(language);
        self.refresh_data_placeholders(window, cx);
        if !self.busy {
            let _ = self.commands.send(Command::SetLanguage(language));
        }
        self.sync_tray();
        cx.notify();
    }

    fn save_port(&mut self, id: EngineId, cx: &mut Context<Self>) {
        match self.port.read(cx).value().trim().parse::<NonZeroU16>() {
            Ok(port) => self.submit(Command::SetPort(id, port), cx),
            Err(_) => {
                self.feedback = Some(Err(t("Enter a port between 1 and 65535.").into()));
                cx.notify();
            }
        }
    }

    fn save_mcp_port(&mut self, cx: &mut Context<Self>) {
        match self.mcp_port.read(cx).value().trim().parse::<NonZeroU16>() {
            Ok(port) => self.submit(Command::McpPort(port), cx),
            Err(_) => {
                self.feedback = Some(Err(t("Enter a port between 1 and 65535.").into()));
                cx.notify();
            }
        }
    }

    fn submit(&mut self, command: Command, cx: &mut Context<Self>) {
        let quit = matches!(command, Command::Quit);
        if self.closing || (self.busy && !quit) {
            return;
        }
        let feedback = match &command {
            Command::Install(id, version) => tf!(
                "Installing {name} {version}…",
                name = id.display_name(),
                version = version
            ),
            Command::Uninstall(id, version) => tf!(
                "Removing {name} {version}…",
                name = id.display_name(),
                version = version
            ),
            Command::SetVersion(id, version) => tf!(
                "Switching {name} to {version}…",
                name = id.display_name(),
                version = version
            ),
            Command::Start(id) => tf!("Starting {name}…", name = id.display_name()),
            Command::FreePort { id, .. } => {
                tf!(
                    "Stopping the other program and starting {name}…",
                    name = id.display_name()
                )
            }
            Command::UseFreePort(id) => {
                tf!(
                    "Looking for a free port for {name}…",
                    name = id.display_name()
                )
            }
            Command::Stop(id) => tf!("Stopping {name}…", name = id.display_name()),
            Command::SetPort(..) => t("Checking port…").into(),
            Command::AutoStart(..)
            | Command::Background(_)
            | Command::LaunchAtStartup(_)
            | Command::McpEnabled(_)
            | Command::McpWrite(_)
            | Command::McpManage(_)
            | Command::McpPort(_)
            | Command::McpRegenerate
            | Command::SetTheme(_)
            | Command::SetLanguage(_) => t("Saving settings…").into(),
            Command::SaveConfig(..) | Command::ResetConfig(_) | Command::ReadConfig(_) => {
                t("Saving settings…").into()
            }
            Command::Reset(id) => tf!("Deleting {name} data…", name = id.display_name()),
            Command::CreateBackup(id) => tf!("Backing up {name}…", name = id.display_name()),
            Command::RestoreBackup(id, _) => tf!("Restoring {name}…", name = id.display_name()),
            Command::DeleteBackup(..) => t("Deleting backup…").into(),
            Command::CreateDatabase(_, name) => tf!("Creating database {name}…", name = name),
            Command::DropDatabase(_, name) => tf!("Deleting database {name}…", name = name),
            Command::SetPassword(id, _) => {
                tf!("Changing the {name} password…", name = id.display_name())
            }
            Command::SetExtension(_, _, name, _) => tf!("Updating extension {name}…", name = name),
            Command::ListBackups(_)
            | Command::ListDatabases(_)
            | Command::ListExtensions(..)
            | Command::Browse { .. } => t("Loading…").into(),
            Command::Quit => t("Closing DB Run…").into(),
        };
        let installation = match &command {
            Command::Install(id, version) => Some(Installation {
                id: *id,
                version: version.clone(),
                progress: InstallProgress::Downloading {
                    received_bytes: 0,
                    total_bytes: None,
                },
            }),
            _ => None,
        };
        if self.commands.send(command).is_err() {
            self.feedback = Some(Err(t("The DB Run manager is unavailable.").into()));
            cx.notify();
            return;
        }
        self.busy = true;
        self.closing = quit;
        if installation.is_some() {
            self.installation = installation;
        }
        self.feedback = Some(Ok(feedback));
        self.sync_tray();
        cx.notify();
    }

    fn receive(&mut self, event: Event, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            Event::Progress(id, progress) => {
                if let Some(installation) = self.installation.as_mut().filter(|i| i.id == id) {
                    installation.progress = progress;
                }
            }
            Event::Storage(storage) => self.storage = storage,
            Event::ConfigLoaded(id, result) => match result {
                Ok(doc) => {
                    if let Some(editor) = self.editors.get(&id) {
                        let content = doc.content.clone();
                        editor.update(cx, |state, cx| state.set_value(content, window, cx));
                    }
                    self.config_docs.insert(
                        id,
                        ConfigView {
                            path: doc.path.display().to_string(),
                            saved: doc.content,
                            hint: doc.hint,
                            error: None,
                        },
                    );
                    self.refresh_config_form(id, window, cx);
                }
                Err(error) => {
                    self.config_docs.insert(
                        id,
                        ConfigView {
                            error: Some(error),
                            ..ConfigView::default()
                        },
                    );
                }
            },
            Event::BackupsLoaded(id, result) => {
                self.backups.insert(id, result);
            }
            Event::DatabasesLoaded(id, result) => {
                self.databases.insert(id, result);
            }
            Event::ExtensionsLoaded(id, database, result) => {
                self.extensions.insert(
                    id,
                    ExtensionsView {
                        database,
                        list: result,
                    },
                );
            }
            Event::Browse(reply) => self.browse_event(reply, cx),
            Event::Mcp(status) => self.mcp_status = status,
            Event::Settings(settings) => self.settings = *settings,
            Event::Processes(processes) => {
                if !self.busy {
                    let stopped = self
                        .processes
                        .keys()
                        .copied()
                        .filter(|id| !processes.contains_key(id))
                        .map(EngineId::display_name)
                        .collect::<Vec<_>>();
                    if !stopped.is_empty() {
                        self.feedback = Some(Err(tf!(
                            "{names} stopped. See the Logs & processes tab.",
                            names = stopped.join(", ")
                        )));
                    }
                }
                self.history.retain(|id, _| processes.contains_key(id));
                for (id, process) in &processes {
                    let samples = self.history.entry(*id).or_default();
                    if samples.len() == HISTORY_LEN {
                        samples.pop_front();
                    }
                    samples.push_back(Sample {
                        cpu: process.cpu_tenths.unwrap_or(0),
                        memory: process.memory.unwrap_or(0),
                    });
                }
                let before = self
                    .processes
                    .iter()
                    .map(|(id, process)| (*id, process.pid))
                    .collect::<BTreeMap<_, _>>();
                self.processes = processes;
                self.sync_data(&before, cx);
            }
            Event::PortBusy { id, port, owner } => {
                self.port_conflict = Some(PortConflict { id, port, owner });
                self.confirm_free_port = false;
            }
            Event::Finished {
                command,
                settings,
                result,
            } => {
                if result.is_ok()
                    && let Some(
                        Command::Start(id)
                        | Command::FreePort { id, .. }
                        | Command::UseFreePort(id)
                        | Command::SetPort(id, _)
                        | Command::Stop(id),
                    ) = command.as_ref()
                    && self
                        .port_conflict
                        .as_ref()
                        .is_some_and(|conflict| conflict.id == *id)
                {
                    self.port_conflict = None;
                    self.confirm_free_port = false;
                }
                if let Some(settings) = settings {
                    self.settings = settings;
                }
                if let Some(Command::SetPort(id, port)) = command.as_ref()
                    && self.page == Page::Database(*id)
                    && result.is_ok()
                {
                    self.port.update(cx, |state, cx| {
                        state.set_value(port.to_string(), window, cx)
                    });
                }
                // Port berpindah otomatis: samakan kolom port dengan konfigurasi yang baru.
                if let Some(Command::UseFreePort(id)) = command.as_ref()
                    && self.page == Page::Database(*id)
                    && result.is_ok()
                    && let Some(port) = self
                        .settings
                        .get(*id)
                        .config
                        .as_ref()
                        .map(|config| config.port)
                {
                    self.port.update(cx, |state, cx| {
                        state.set_value(port.to_string(), window, cx)
                    });
                }
                if matches!(command, Some(Command::Install(..))) {
                    self.installation = None;
                }
                if result.is_ok() {
                    match command.as_ref() {
                        Some(Command::CreateDatabase(..)) => self
                            .new_database
                            .update(cx, |state, cx| state.set_value("", window, cx)),
                        Some(Command::SetPassword(..)) => self
                            .new_password
                            .update(cx, |state, cx| state.set_value("", window, cx)),
                        _ => {}
                    }
                }
                // Mulai/hentikan mengubah isi tab Kelola dan Cadangan; muat ulang.
                if let (Some(Command::Start(id) | Command::Stop(id)), Page::Database(open)) =
                    (command.as_ref(), self.page)
                    && *id == open
                    && self.tab == PageTab::Backups
                {
                    self.load_tab(open, cx);
                }
                if matches!(command, Some(Command::Quit)) {
                    self.closing = false;
                }
                // Perintah dari tray berjalan saat jendela tersembunyi. Tampilkan jendela bila
                // gagal supaya alasannya terlihat di bilah pesan.
                #[cfg(windows)]
                if self.hidden && result.is_err() {
                    self.hidden = false;
                    tray::restore(window);
                }
                self.busy = self.closing;
                if !self.closing
                    && (!matches!(
                        command,
                        Some(Command::SetTheme(_) | Command::SetLanguage(_))
                    ) || result.is_err())
                {
                    self.feedback = Some(result);
                }
            }
            Event::Quit => cx.quit(),
            #[cfg(windows)]
            Event::TrayOpen => {
                self.hidden = false;
                tray::restore(window);
            }
            #[cfg(windows)]
            Event::TrayQuit => self.submit(Command::Quit, cx),
            #[cfg(windows)]
            Event::TrayToggle(id) => {
                let command = if self.processes.contains_key(&id) {
                    Command::Stop(id)
                } else {
                    Command::Start(id)
                };
                self.submit(command, cx);
            }
        }
        self.sync_tray();
        self.dismiss_feedback_later(cx);
        cx.notify();
    }

    fn watch_logs(&mut self, id: EngineId, cx: &mut Context<Self>) {
        let Ok(subscription) = self.manager.subscribe_logs(id) else {
            return;
        };
        self.logs = subscription.history.into_iter().rev().collect();
        let manager = Arc::clone(&self.manager);
        let mut receiver = subscription.live;

        self.log_task = Some(cx.spawn(async move |entity, cx| {
            loop {
                let update = match receiver.recv().await {
                    Ok(first) => {
                        let mut entries = vec![first];
                        let mut lagged = false;
                        while entries.len() < LOG_LIMIT {
                            match receiver.try_recv() {
                                Ok(entry) => entries.push(entry),
                                Err(TryRecvError::Lagged(_)) => {
                                    lagged = true;
                                    break;
                                }
                                Err(TryRecvError::Empty | TryRecvError::Closed) => break,
                            }
                        }
                        (!lagged).then_some(entries)
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => None,
                    Err(broadcast::error::RecvError::Closed) => break,
                };
                let (entries, replace) = match update {
                    Some(entries) => (entries, false),
                    None => {
                        let Ok(subscription) = manager.subscribe_logs(id) else {
                            break;
                        };
                        receiver = subscription.live;
                        (subscription.history, true)
                    }
                };
                if entity
                    .update(cx, |view, cx| {
                        if replace {
                            view.logs.clear();
                        }
                        for entry in entries {
                            view.logs.push_front(entry);
                        }
                        view.logs.truncate(LOG_LIMIT);
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        }));
    }
}
