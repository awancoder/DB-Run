//! Klien data bawaan: status per engine, pemuatan lewat worker, dan penanganan jawabannya.
//! Tampilan ada di `view/data.rs` dan `view/data_grid.rs`.

use std::{cell::RefCell, collections::BTreeMap, rc::Rc, time::Duration};

use dbrun::{
    core::{
        browse::{
            BrowseFeatures, BrowseKind, BrowseObject, Container, Grid, RowRequest,
            is_destructive_elastic, is_destructive_mongo, is_destructive_redis, is_destructive_sql,
        },
        config::EngineId,
    },
    i18n::t,
};
use gpui_kit::{
    AppContext as _, Context, Entity, Task, UniformListScrollHandle, Window,
    component::{
        WindowExt as _,
        button::ButtonVariant,
        input::{EditorState, InputEvent, InputState},
        table::{TableEvent, TableState},
    },
};

use super::{
    Desktop, Page, PageTab,
    data_fmt::{PAGE_SIZE, pick_container, pretty_json, redis_lines, to_csv, to_json},
    data_suggest::{self, Column, Dialect, Mode, Table, Vocabulary},
    view::GridDelegate,
    worker::{BrowseCommand, BrowseReply, BrowseResult, Command},
};

/// Waktu tunggu setelah ketikan terakhir di kolom cari sebelum daftar dimuat ulang.
const SEARCH_DELAY: Duration = Duration::from_millis(300);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DataTab {
    Rows,
    Structure,
    Console,
}

/// Hasil pemuatan satu bagian. Sedang memuat dicatat terpisah (`Loading`) supaya isi lama tetap
/// tampil sampai isi baru datang.
pub enum Load<T> {
    Idle,
    Ready(T),
    Failed(String),
}

impl<T> Load<T> {
    pub fn is_idle(&self) -> bool {
        matches!(self, Self::Idle)
    }
}

/// Ringkasan sebuah grid; barisnya sendiri disimpan di delegasi tabel.
#[derive(Clone, Debug)]
pub struct GridMeta {
    pub columns: usize,
    pub count: usize,
    pub total: Option<u64>,
    pub truncated: bool,
    pub message: Option<String>,
}

impl GridMeta {
    fn of(grid: &Grid) -> Self {
        Self {
            columns: grid.columns.len(),
            count: grid.rows.len(),
            total: grid.total,
            truncated: grid.truncated,
            message: grid.message.clone(),
        }
    }
}

/// Token permintaan terakhir tiap bagian; jawaban dengan token lain dibuang.
#[derive(Default)]
pub struct Tokens {
    pub containers: u64,
    pub objects: u64,
    pub rows: u64,
    pub structure: u64,
    pub console: u64,
}

#[derive(Default)]
pub struct Loading {
    pub containers: bool,
    pub objects: bool,
    pub rows: bool,
    pub structure: bool,
}

#[derive(Default)]
pub struct Console {
    pub running: bool,
    /// Pernyataan yang sedang berjalan mengubah data, jadi daftar objek perlu dimuat ulang.
    pub changes_data: bool,
    pub result: Option<Result<GridMeta, String>>,
    pub elapsed: Option<Duration>,
}

/// Sel yang sedang dipilih (untuk panel rincian di bawah grid).
pub struct CellRef {
    pub tab: DataTab,
    pub column: String,
    pub value: Option<String>,
}

pub struct DataState {
    pub features: BrowseFeatures,
    /// Panel kiri menampilkan Kelola (database, kata sandi, ekstensi), bukan daftar tabel.
    pub managing: bool,
    pub tab: DataTab,
    pub containers: Load<Vec<Container>>,
    pub container: Option<String>,
    pub objects: Load<Vec<BrowseObject>>,
    pub selected: Option<BrowseObject>,
    /// Filter `WHERE` yang berlaku pada halaman data.
    pub applied_filter: String,
    pub order: Option<(String, bool)>,
    pub page: u64,
    pub rows: Load<GridMeta>,
    pub structure: Load<GridMeta>,
    pub console: Console,
    pub tokens: Tokens,
    pub loading: Loading,
    pub cell: Option<CellRef>,
    pub search: Entity<InputState>,
    /// Kolom filter `WHERE`: editor satu baris supaya bisa menampilkan saran.
    pub filter: Entity<EditorState>,
    pub editor: Entity<EditorState>,
    /// Nama yang dikenal (tabel, kolom, key) untuk saran ketikan; dibagi dengan penyedia saran.
    pub vocab: Rc<RefCell<Vocabulary>>,
    pub detail: Entity<EditorState>,
    pub rows_table: Entity<TableState<GridDelegate>>,
    pub structure_table: Entity<TableState<GridDelegate>>,
    pub console_table: Entity<TableState<GridDelegate>>,
    pub objects_scroll: UniformListScrollHandle,
    search_task: Option<Task<()>>,
}

impl DataState {
    pub fn table(&self, tab: DataTab) -> &Entity<TableState<GridDelegate>> {
        match tab {
            DataTab::Rows => &self.rows_table,
            DataTab::Structure => &self.structure_table,
            DataTab::Console => &self.console_table,
        }
    }

    fn container_name(&self) -> String {
        self.container.clone().unwrap_or_default()
    }
}

pub fn search_placeholder(kind: BrowseKind) -> &'static str {
    match kind {
        BrowseKind::Sql => t("Search tables"),
        BrowseKind::Redis => t("Search keys (pattern)"),
        BrowseKind::Qdrant | BrowseKind::Mongo => t("Search collections"),
        BrowseKind::Elastic => t("Search indices"),
    }
}

/// Teks petunjuk kolom filter.
pub fn filter_placeholder(kind: BrowseKind) -> &'static str {
    match kind {
        BrowseKind::Mongo => t("Filter, e.g. {age: {$gt: 18}}"),
        BrowseKind::Elastic => t("Query string, e.g. status:active AND age:>30"),
        _ => t("WHERE clause, e.g. id > 10"),
    }
}

fn create_table(
    id: EngineId,
    kind: DataTab,
    window: &mut Window,
    cx: &mut Context<Desktop>,
) -> Entity<TableState<GridDelegate>> {
    let delegate = GridDelegate::new(id, kind, cx.weak_entity());
    let table = cx.new(|cx| {
        TableState::new(delegate, window, cx)
            .cell_selectable(true)
            .row_header(false)
            .row_selectable(false)
            .col_selectable(false)
            .col_movable(false)
    });
    cx.subscribe_in(
        &table,
        window,
        move |this: &mut Desktop, _, event: &TableEvent, window, cx| {
            this.table_event(id, kind, event, window, cx);
        },
    )
    .detach();
    table
}

/// Buat status klien data (kolom isian dan tabel) untuk satu engine.
pub(super) fn create(
    id: EngineId,
    features: BrowseFeatures,
    window: &mut Window,
    cx: &mut Context<Desktop>,
) -> DataState {
    let search =
        cx.new(|cx| InputState::new(window, cx).placeholder(search_placeholder(features.kind)));
    let vocab = Rc::new(RefCell::new(Vocabulary::default()));
    let dialect = if matches!(id, EngineId::MariaDb | EngineId::MySql) {
        Dialect::MariaDb
    } else {
        Dialect::Postgres
    };
    let kind = features.kind;
    // Editor kode yang dibuat tampak seperti isian satu baris: tanpa nomor baris, tanpa pembungkus
    // baris, dan Enter menerapkan filter (saat popup saran terbuka, Enter memilih saran).
    let filter = cx.new(|cx| {
        let mut state = EditorState::new(window, cx);
        if kind != BrowseKind::Mongo {
            state = state.language("sql");
        }
        let mut state = state
            .line_number(false)
            .folding(false)
            .indent_guides(false)
            .searchable(false)
            .soft_wrap(false)
            .submit_on_enter(true)
            .placeholder(filter_placeholder(kind));
        match kind {
            BrowseKind::Sql => {
                data_suggest::attach(&mut state, Rc::clone(&vocab), Mode::SqlFilter, dialect);
            }
            BrowseKind::Mongo => {
                data_suggest::attach(&mut state, Rc::clone(&vocab), Mode::MongoFilter, dialect);
            }
            BrowseKind::Redis | BrowseKind::Qdrant | BrowseKind::Elastic => {}
        }
        state
    });
    let editor = cx.new(|cx| {
        let mut state = EditorState::new(window, cx);
        match kind {
            BrowseKind::Sql => {
                state = state.language("sql");
                data_suggest::attach(&mut state, Rc::clone(&vocab), Mode::SqlConsole, dialect);
            }
            BrowseKind::Redis => {
                data_suggest::attach(&mut state, Rc::clone(&vocab), Mode::RedisConsole, dialect);
            }
            BrowseKind::Mongo => {
                data_suggest::attach(&mut state, Rc::clone(&vocab), Mode::MongoConsole, dialect);
            }
            BrowseKind::Elastic => state = state.language("json"),
            BrowseKind::Qdrant => {}
        }
        state
    });
    let detail = cx.new(|cx| EditorState::new(window, cx).line_number(false));

    cx.subscribe_in(
        &search,
        window,
        move |this: &mut Desktop, _, event: &InputEvent, _, cx| match event {
            InputEvent::Change => this.schedule_object_search(id, cx),
            InputEvent::PressEnter { .. } => this.reload_objects(id, cx),
            _ => {}
        },
    )
    .detach();
    cx.subscribe_in(
        &filter,
        window,
        move |this: &mut Desktop, _, event: &InputEvent, _, cx| match event {
            InputEvent::PressEnter { .. } => this.apply_filter(id, cx),
            // Tombol hapus di kolom filter muncul/hilang menurut isinya.
            InputEvent::Change => cx.notify(),
            _ => {}
        },
    )
    .detach();
    cx.subscribe_in(
        &editor,
        window,
        move |this: &mut Desktop, _, event: &InputEvent, window, cx| {
            // Ctrl+Enter (Cmd+Enter di macOS) menjalankan konsol.
            if matches!(
                event,
                InputEvent::PressEnter {
                    secondary: true,
                    ..
                }
            ) {
                this.run_console(id, window, cx);
            }
        },
    )
    .detach();

    DataState {
        features,
        managing: false,
        tab: DataTab::Rows,
        containers: Load::Idle,
        container: None,
        objects: Load::Idle,
        selected: None,
        applied_filter: String::new(),
        order: None,
        page: 0,
        rows: Load::Idle,
        structure: Load::Idle,
        console: Console::default(),
        tokens: Tokens::default(),
        loading: Loading::default(),
        cell: None,
        search,
        filter,
        editor,
        vocab,
        detail,
        rows_table: create_table(id, DataTab::Rows, window, cx),
        structure_table: create_table(id, DataTab::Structure, window, cx),
        console_table: create_table(id, DataTab::Console, window, cx),
        objects_scroll: UniformListScrollHandle::new(),
        search_task: None,
    }
}

/// Catat nama tabel (SQL) atau key (Redis) yang dimuat untuk saran ketikan. Saat pencarian aktif,
/// daftar lama dipertahankan kecuali memang belum ada.
fn remember_objects(
    vocab: &RefCell<Vocabulary>,
    kind: BrowseKind,
    list: &[BrowseObject],
    searching: bool,
) {
    let mut vocab = vocab.borrow_mut();
    match kind {
        BrowseKind::Sql if !searching || vocab.tables.is_empty() => {
            vocab.tables = list
                .iter()
                .map(|object| Table {
                    schema: object.schema.clone().filter(|schema| !schema.is_empty()),
                    name: object.name.clone(),
                    view: object.kind.to_ascii_lowercase().contains("view"),
                })
                .collect();
        }
        BrowseKind::Redis if !searching || vocab.redis_keys.is_empty() => {
            vocab.redis_keys = list.iter().map(|object| object.name.clone()).collect();
        }
        BrowseKind::Mongo if !searching || vocab.collections.is_empty() => {
            vocab.collections = list.iter().map(|object| object.name.clone()).collect();
        }
        _ => {}
    }
}

/// Kolom dari tabel struktur: kolom pertama nama, kolom kedua tipe.
fn structure_columns(grid: &Grid) -> Vec<Column> {
    grid.rows
        .iter()
        .filter_map(|row| {
            let name = row.first()?.clone().filter(|name| !name.is_empty())?;
            Some(Column {
                name,
                type_name: row.get(1).cloned().flatten(),
            })
        })
        .collect()
}

/// Isi ulang sebuah tabel dengan grid baru, buang pilihan sel dan gulir ke atas.
fn fill_table(
    table: &Entity<TableState<GridDelegate>>,
    grid: Grid,
    row_base: u64,
    order: Option<(String, bool)>,
    server_sort: bool,
    cx: &mut Context<Desktop>,
) {
    let has_rows = !grid.rows.is_empty();
    table.update(cx, |state, cx| {
        state
            .delegate_mut()
            .set(grid, row_base, order, server_sort, true);
        state.refresh(cx);
        state.clear_selection(cx);
        if has_rows {
            state.scroll_to_row(0, cx);
        }
        cx.notify();
    });
}

impl Desktop {
    fn browse_send(&mut self, id: EngineId, command: BrowseCommand) -> u64 {
        self.data_token += 1;
        let token = self.data_token;
        let _ = self.commands.send(Command::Browse { id, token, command });
        token
    }

    /// Tab Data dibuka (atau database baru berjalan): muat apa yang belum ada.
    pub(super) fn data_activate(&mut self, id: EngineId, cx: &mut Context<Self>) {
        if !self.processes.contains_key(&id) {
            return;
        }
        let Some(state) = self.data.get(&id) else {
            return;
        };
        let managing = state.managing;
        let (containers, idle_containers, idle_objects) = (
            state.features.containers,
            state.containers.is_idle() && !state.loading.containers,
            state.objects.is_idle() && !state.loading.objects,
        );
        if containers && idle_containers {
            self.load_containers(id);
        } else if !containers && idle_objects {
            self.load_objects(id, cx);
        }
        if managing {
            self.load_manage(id, cx);
        }
        cx.notify();
    }

    /// Bandingkan proses yang berjalan dengan sebelumnya: database yang berhenti atau dijalankan
    /// ulang direset; bila tab Data-nya sedang terbuka, langsung dimuat lagi.
    pub(super) fn sync_data(&mut self, before: &BTreeMap<EngineId, u32>, cx: &mut Context<Self>) {
        let changed = self
            .data
            .keys()
            .copied()
            .filter(|id| {
                before.get(id).copied() != self.processes.get(id).map(|process| process.pid)
            })
            .collect::<Vec<_>>();
        for id in changed {
            self.reset_data(id, cx);
            if self.page == Page::Database(id) && self.tab == PageTab::Data {
                self.data_activate(id, cx);
            }
        }
    }

    /// Database berhenti atau dijalankan ulang: buang semua yang dimuat. Pilihan pengguna
    /// (container, objek, sub-tab, filter) tetap diingat dan dipulihkan saat dimuat lagi.
    pub(super) fn reset_data(&mut self, id: EngineId, cx: &mut Context<Self>) {
        let Some(state) = self.data.get_mut(&id) else {
            return;
        };
        state.containers = Load::Idle;
        state.objects = Load::Idle;
        state.rows = Load::Idle;
        state.structure = Load::Idle;
        state.console.running = false;
        state.console.result = None;
        state.console.elapsed = None;
        state.tokens = Tokens::default();
        state.loading = Loading::default();
        state.cell = None;
        state.page = 0;
        state.order = None;
        state.search_task = None;
        state.vocab.borrow_mut().clear();
        let tables = [
            state.rows_table.clone(),
            state.structure_table.clone(),
            state.console_table.clone(),
        ];
        for table in &tables {
            fill_table(table, Grid::default(), 0, None, false, cx);
        }
        cx.notify();
    }

    fn load_containers(&mut self, id: EngineId) {
        let token = self.browse_send(id, BrowseCommand::Containers);
        if let Some(state) = self.data.get_mut(&id) {
            state.tokens.containers = token;
            state.loading.containers = true;
        }
    }

    fn load_objects(&mut self, id: EngineId, cx: &mut Context<Self>) {
        let Some(state) = self.data.get(&id) else {
            return;
        };
        let command = BrowseCommand::Objects {
            container: state.container_name(),
            search: state.search.read(cx).value().trim().to_owned(),
        };
        let token = self.browse_send(id, command);
        if let Some(state) = self.data.get_mut(&id) {
            state.tokens.objects = token;
            state.loading.objects = true;
        }
    }

    /// Muat ulang daftar objek (kolom cari berubah atau tombol segarkan).
    pub(super) fn reload_objects(&mut self, id: EngineId, cx: &mut Context<Self>) {
        if !self.processes.contains_key(&id) {
            return;
        }
        if let Some(state) = self.data.get_mut(&id) {
            state.search_task = None;
        }
        self.load_objects(id, cx);
        cx.notify();
    }

    /// Tombol segarkan di panel kiri: daftar container (bila ada) lalu objeknya.
    pub(super) fn refresh_sidebar(&mut self, id: EngineId, cx: &mut Context<Self>) {
        if !self.processes.contains_key(&id) {
            return;
        }
        if self.data.get(&id).is_some_and(|state| state.managing) {
            self.load_manage(id, cx);
            return;
        }
        let containers = self
            .data
            .get(&id)
            .is_some_and(|state| state.features.containers);
        if containers {
            self.load_containers(id);
        } else {
            self.load_objects(id, cx);
        }
        cx.notify();
    }

    /// Pencarian dimuat sebentar setelah ketikan terakhir, bukan di tiap huruf.
    pub(super) fn schedule_object_search(&mut self, id: EngineId, cx: &mut Context<Self>) {
        let Some(state) = self.data.get_mut(&id) else {
            return;
        };
        state.search_task = Some(cx.spawn(async move |entity, cx| {
            cx.background_executor().timer(SEARCH_DELAY).await;
            let _ = entity.update(cx, |view, cx| view.reload_objects(id, cx));
        }));
    }

    pub(super) fn select_container(&mut self, id: EngineId, name: String, cx: &mut Context<Self>) {
        let Some(state) = self.data.get_mut(&id) else {
            return;
        };
        let changed = state.container.as_deref() != Some(name.as_str());
        state.container = Some(name);
        if changed {
            state.selected = None;
            state.rows = Load::Idle;
            state.structure = Load::Idle;
            state.objects = Load::Idle;
            state.cell = None;
            state.page = 0;
            state.order = None;
            state.vocab.borrow_mut().clear();
        }
        self.load_objects(id, cx);
        cx.notify();
    }

    pub(super) fn select_object(
        &mut self,
        id: EngineId,
        object: BrowseObject,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(state) = self.data.get_mut(&id) else {
            return;
        };
        state.selected = Some(object);
        if state.tab == DataTab::Console {
            state.tab = DataTab::Rows;
        }
        state.page = 0;
        state.order = None;
        state.applied_filter.clear();
        state.rows = Load::Idle;
        state.structure = Load::Idle;
        state.cell = None;
        state.vocab.borrow_mut().clear_columns();
        let filter = state.filter.clone();
        filter.update(cx, |input, cx| input.set_value("", window, cx));
        self.load_current_tab(id, cx);
        cx.notify();
    }

    /// Ganti isi panel kiri antara daftar tabel dan Kelola.
    pub(super) fn set_managing(&mut self, id: EngineId, managing: bool, cx: &mut Context<Self>) {
        let Some(state) = self.data.get_mut(&id) else {
            return;
        };
        if state.managing == managing {
            return;
        }
        state.managing = managing;
        if managing {
            self.load_manage(id, cx);
        }
        cx.notify();
    }

    pub(super) fn set_data_tab(&mut self, id: EngineId, tab: DataTab, cx: &mut Context<Self>) {
        let Some(state) = self.data.get_mut(&id) else {
            return;
        };
        if state.tab == tab {
            return;
        }
        state.tab = tab;
        self.load_current_tab(id, cx);
        cx.notify();
    }

    /// Muat isi sub-tab yang terbuka bila belum ada untuk objek terpilih.
    fn load_current_tab(&mut self, id: EngineId, cx: &mut Context<Self>) {
        let Some(state) = self.data.get(&id) else {
            return;
        };
        if state.selected.is_none() {
            return;
        }
        match state.tab {
            DataTab::Rows if state.rows.is_idle() && !state.loading.rows => self.load_rows(id, cx),
            DataTab::Structure if state.structure.is_idle() && !state.loading.structure => {
                self.load_structure(id)
            }
            _ => {}
        }
    }

    pub(super) fn load_rows(&mut self, id: EngineId, _cx: &mut Context<Self>) {
        let Some(state) = self.data.get(&id) else {
            return;
        };
        let Some(object) = state.selected.clone() else {
            return;
        };
        let request = RowRequest {
            offset: state.page * PAGE_SIZE,
            limit: PAGE_SIZE,
            filter: if state.features.where_filter {
                state.applied_filter.clone()
            } else {
                String::new()
            },
            order: state.order.clone(),
        };
        let command = BrowseCommand::Rows {
            container: state.container_name(),
            object,
            request,
        };
        let token = self.browse_send(id, command);
        if let Some(state) = self.data.get_mut(&id) {
            state.tokens.rows = token;
            state.loading.rows = true;
        }
    }

    fn load_structure(&mut self, id: EngineId) {
        let Some(state) = self.data.get(&id) else {
            return;
        };
        let Some(object) = state.selected.clone() else {
            return;
        };
        let command = BrowseCommand::Structure {
            container: state.container_name(),
            object,
        };
        let token = self.browse_send(id, command);
        if let Some(state) = self.data.get_mut(&id) {
            state.tokens.structure = token;
            state.loading.structure = true;
        }
    }

    /// Segarkan sub-tab yang terbuka (tombol Segarkan di bilah alat).
    pub(super) fn refresh_current(&mut self, id: EngineId, cx: &mut Context<Self>) {
        let Some(state) = self.data.get(&id) else {
            return;
        };
        match state.tab {
            DataTab::Rows => self.load_rows(id, cx),
            DataTab::Structure => self.load_structure(id),
            DataTab::Console => {}
        }
        cx.notify();
    }

    /// Terapkan isi kolom filter dan mulai dari halaman pertama.
    pub(super) fn apply_filter(&mut self, id: EngineId, cx: &mut Context<Self>) {
        let Some(state) = self.data.get_mut(&id) else {
            return;
        };
        // Baris baru hasil tempel dijadikan spasi; filter selalu satu baris.
        let text = state.filter.read(cx).value().replace(['\r', '\n'], " ");
        state.applied_filter = text.trim().to_owned();
        state.page = 0;
        self.load_rows(id, cx);
        cx.notify();
    }

    /// Tombol hapus di kolom filter: kosongkan isinya dan, bila ada filter yang berlaku, muat ulang.
    pub(super) fn clear_filter(
        &mut self,
        id: EngineId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(state) = self.data.get(&id) else {
            return;
        };
        let filter = state.filter.clone();
        let applied = !state.applied_filter.is_empty();
        filter.update(cx, |input, cx| {
            input.set_value("", window, cx);
            input.focus(window, cx);
        });
        if applied {
            self.apply_filter(id, cx);
        }
        cx.notify();
    }

    pub(super) fn change_page(&mut self, id: EngineId, forward: bool, cx: &mut Context<Self>) {
        let Some(state) = self.data.get_mut(&id) else {
            return;
        };
        if forward {
            state.page += 1;
        } else {
            state.page = state.page.saturating_sub(1);
        }
        self.load_rows(id, cx);
        cx.notify();
    }

    /// Header kolom diklik pada tabel Data: urutkan lewat server dari halaman pertama.
    pub(super) fn table_sorted(
        &mut self,
        id: EngineId,
        kind: DataTab,
        order: Option<(String, bool)>,
        cx: &mut Context<Self>,
    ) {
        if kind != DataTab::Rows {
            return;
        }
        let Some(state) = self.data.get_mut(&id) else {
            return;
        };
        state.order = order;
        state.page = 0;
        self.load_rows(id, cx);
        cx.notify();
    }

    pub(super) fn table_event(
        &mut self,
        id: EngineId,
        kind: DataTab,
        event: &TableEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(state) = self.data.get_mut(&id) else {
            return;
        };
        match event {
            // Kolom 0 adalah nomor baris.
            TableEvent::SelectCell(row, col) if *col > 0 => {
                let column = *col - 1;
                let table = state.table(kind).clone();
                let found = {
                    let table = table.read(cx);
                    let delegate = table.delegate();
                    delegate.cell(*row, column).map(|value| {
                        (
                            delegate.column_name(column).unwrap_or_default().to_owned(),
                            value.map(str::to_owned),
                        )
                    })
                };
                let Some((name, value)) = found else {
                    return;
                };
                let shown = value
                    .as_deref()
                    .map(|text| pretty_json(text).unwrap_or_else(|| text.to_owned()))
                    .unwrap_or_default();
                state
                    .detail
                    .update(cx, |editor, cx| editor.set_value(shown, window, cx));
                state.cell = Some(CellRef {
                    tab: kind,
                    column: name,
                    value,
                });
                cx.notify();
            }
            TableEvent::ClearSelection
                if state.cell.as_ref().is_some_and(|cell| cell.tab == kind) =>
            {
                state.cell = None;
                cx.notify();
            }
            _ => {}
        }
    }

    /// Salin halaman data yang tampil sebagai CSV atau JSON.
    pub(super) fn copy_page(&mut self, id: EngineId, csv: bool, cx: &mut Context<Self>) {
        let Some(state) = self.data.get(&id) else {
            return;
        };
        let text = {
            let table = state.rows_table.read(cx);
            let grid = table.delegate().grid();
            if csv {
                to_csv(&grid.columns, &grid.rows)
            } else {
                to_json(&grid.columns, &grid.rows)
            }
        };
        self.copy(&text, cx);
    }

    /// Jalankan teks konsol (pilihan bila ada, selain itu seluruh isi). Pernyataan yang mengubah
    /// data meminta konfirmasi lebih dulu.
    pub(super) fn run_console(
        &mut self,
        id: EngineId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(state) = self.data.get(&id) else {
            return;
        };
        if state.console.running || !state.features.console || !self.processes.contains_key(&id) {
            return;
        }
        let editor = state.editor.read(cx);
        let selected = editor.selected_value().trim().to_owned();
        let text = if selected.is_empty() {
            editor.value().trim().to_owned()
        } else {
            selected
        };
        if text.is_empty() {
            return;
        }
        let destructive = changes_data(state.features.kind, &text);
        if !destructive {
            self.start_console(id, text, cx);
            return;
        }
        let view = cx.weak_entity();
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let view = view.clone();
            let text = text.clone();
            dialog
                .confirm()
                .title(t("Run this statement?"))
                .description(t("This statement changes data. Run it?"))
                .cancel_text(t("Cancel"))
                .ok_text(t("Run"))
                .ok_variant(ButtonVariant::Danger)
                .on_ok(move |_, _, cx| {
                    let text = text.clone();
                    let _ = view.update(cx, |view, cx| view.start_console(id, text, cx));
                    true
                })
        });
    }

    fn start_console(&mut self, id: EngineId, input: String, cx: &mut Context<Self>) {
        let Some(state) = self.data.get(&id) else {
            return;
        };
        let changes = changes_data(state.features.kind, &input);
        let command = BrowseCommand::Console {
            container: state.container_name(),
            input,
        };
        let token = self.browse_send(id, command);
        if let Some(state) = self.data.get_mut(&id) {
            state.tokens.console = token;
            state.console.running = true;
            state.console.changes_data = changes;
        }
        cx.notify();
    }

    /// Terjemahkan ulang teks petunjuk di kolom isian saat bahasa diganti.
    pub(super) fn refresh_data_placeholders(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for state in self.data.values() {
            let kind = state.features.kind;
            state.search.update(cx, |input, cx| {
                input.set_placeholder(search_placeholder(kind), window, cx)
            });
            state.filter.update(cx, |input, cx| {
                input.set_placeholder(filter_placeholder(kind), window, cx)
            });
        }
    }

    /// Jawaban worker untuk klien data.
    pub(super) fn browse_event(&mut self, reply: BrowseReply, cx: &mut Context<Self>) {
        let id = reply.id;
        let Some(state) = self.data.get_mut(&id) else {
            return;
        };
        let mut refresh = false;
        match reply.result {
            BrowseResult::Containers(result) => {
                if reply.token != state.tokens.containers {
                    return;
                }
                state.loading.containers = false;
                match result {
                    Ok(list) => {
                        let pick =
                            pick_container(state.features.kind, &list, state.container.as_deref());
                        state.containers = Load::Ready(list);
                        if pick.is_none() {
                            state.objects = Load::Ready(Vec::new());
                        }
                        if let Some(name) = pick {
                            self.select_container(id, name, cx);
                        }
                    }
                    Err(error) => state.containers = Load::Failed(error),
                }
            }
            BrowseResult::Objects(result) => {
                if reply.token != state.tokens.objects {
                    return;
                }
                state.loading.objects = false;
                match result {
                    Ok(list) => {
                        // Hasil pencarian di panel kiri hanya sebagian daftar; jangan menyempitkan saran.
                        let searching = !state.search.read(cx).value().trim().is_empty();
                        remember_objects(&state.vocab, state.features.kind, &list, searching);
                        state.objects = Load::Ready(list);
                        // Objek yang diingat sebelum database dijalankan ulang dimuat kembali.
                        self.load_current_tab(id, cx);
                    }
                    Err(error) => state.objects = Load::Failed(error),
                }
            }
            BrowseResult::Rows(result) => {
                if reply.token != state.tokens.rows {
                    return;
                }
                state.loading.rows = false;
                match result {
                    Ok(grid) => {
                        if matches!(state.features.kind, BrowseKind::Sql | BrowseKind::Mongo)
                            && !grid.columns.is_empty()
                        {
                            state
                                .vocab
                                .borrow_mut()
                                .set_columns_from_rows(&grid.columns);
                        }
                        state.rows = Load::Ready(GridMeta::of(&grid));
                        let table = state.rows_table.clone();
                        let (base, order, sorting) = (
                            state.page * PAGE_SIZE,
                            state.order.clone(),
                            state.features.sorting,
                        );
                        fill_table(&table, grid, base, order, sorting, cx);
                    }
                    Err(error) => state.rows = Load::Failed(error),
                }
            }
            BrowseResult::Structure(result) => {
                if reply.token != state.tokens.structure {
                    return;
                }
                state.loading.structure = false;
                match result {
                    Ok(grid) => {
                        if state.features.kind == BrowseKind::Sql {
                            state
                                .vocab
                                .borrow_mut()
                                .set_columns_from_structure(structure_columns(&grid));
                        }
                        state.structure = Load::Ready(GridMeta::of(&grid));
                        let table = state.structure_table.clone();
                        fill_table(&table, grid, 0, None, false, cx);
                    }
                    Err(error) => state.structure = Load::Failed(error),
                }
            }
            BrowseResult::Console { result, elapsed } => {
                if reply.token != state.tokens.console {
                    return;
                }
                state.console.running = false;
                state.console.elapsed = Some(elapsed);
                // Tabel/koleksi/key baru atau yang hilang harus langsung terlihat di panel kiri.
                refresh = state.console.changes_data
                    && !matches!(state.features.kind, BrowseKind::Qdrant);
                match result {
                    Ok(grid) => {
                        state.console.result = Some(Ok(GridMeta::of(&grid)));
                        let table = state.console_table.clone();
                        fill_table(&table, grid, 0, None, false, cx);
                    }
                    Err(error) => state.console.result = Some(Err(error)),
                }
            }
        }
        if refresh {
            self.refresh_sidebar(id, cx);
        }
        cx.notify();
    }
}

/// Apakah teks konsol mengubah data atau skema (perlu konfirmasi dan muat ulang daftar).
fn changes_data(kind: BrowseKind, text: &str) -> bool {
    match kind {
        BrowseKind::Sql => is_destructive_sql(text),
        BrowseKind::Redis => redis_lines(text).any(is_destructive_redis),
        BrowseKind::Mongo => is_destructive_mongo(text),
        BrowseKind::Elastic => is_destructive_elastic(text),
        BrowseKind::Qdrant => false,
    }
}
