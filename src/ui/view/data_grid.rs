//! Grid hasil untuk klien data: tabel virtual dari `gpui_component::table` dengan kolom yang bisa
//! diubah ukurannya, header yang bisa diklik untuk mengurutkan, kolom nomor baris, dan pemilihan sel.

use dbrun::{
    core::{browse::Grid, config::EngineId},
    i18n::t,
};
use gpui_kit::{
    App, Context, Entity, IntoElement, ParentElement as _, Styled as _, WeakEntity, Window,
    component::{
        ActiveTheme as _, Sizable as _,
        scroll::ScrollbarMode,
        table::{Column, ColumnSort, DataTable, TableDelegate, TableState},
    },
    div, px,
};

use crate::ui::{
    Desktop,
    data::DataTab,
    data_fmt::{cell_preview, column_width, row_number_width, sort_rows},
};

/// Isi satu grid beserta cara menggambarnya. Satu delegasi per grid (Data, Struktur, Konsol).
pub struct GridDelegate {
    id: EngineId,
    kind: DataTab,
    owner: WeakEntity<Desktop>,
    grid: Grid,
    columns: Vec<Column>,
    /// Jumlah baris sebelum halaman ini, untuk nomor baris.
    row_base: u64,
    /// Urutan yang sedang berlaku: nama kolom dan menurun.
    order: Option<(String, bool)>,
    /// Pengurutan dilakukan server (query ulang) atau lokal di halaman ini.
    server_sort: bool,
    sortable: bool,
}

impl GridDelegate {
    pub fn new(id: EngineId, kind: DataTab, owner: WeakEntity<Desktop>) -> Self {
        let mut delegate = Self {
            id,
            kind,
            owner,
            grid: Grid::default(),
            columns: Vec::new(),
            row_base: 0,
            order: None,
            server_sort: false,
            sortable: true,
        };
        delegate.columns = delegate.build_columns();
        delegate
    }

    /// Ganti isi grid. Panggil `TableState::refresh` setelahnya.
    pub fn set(
        &mut self,
        grid: Grid,
        row_base: u64,
        order: Option<(String, bool)>,
        server_sort: bool,
        sortable: bool,
    ) {
        self.grid = grid;
        self.row_base = row_base;
        self.order = order;
        self.server_sort = server_sort;
        self.sortable = sortable;
        self.columns = self.build_columns();
    }

    pub fn grid(&self) -> &Grid {
        &self.grid
    }

    /// Sel pada baris `row` dan kolom data `col` (tanpa kolom nomor). `None` bila di luar grid;
    /// `Some(None)` untuk NULL.
    pub fn cell(&self, row: usize, col: usize) -> Option<Option<&str>> {
        let cell = self.grid.rows.get(row)?.get(col)?;
        Some(cell.as_deref())
    }

    pub fn column_name(&self, col: usize) -> Option<&str> {
        self.grid.columns.get(col).map(String::as_str)
    }

    fn sort_state(&self, name: &str) -> ColumnSort {
        match &self.order {
            Some((column, true)) if column == name => ColumnSort::Descending,
            Some((column, false)) if column == name => ColumnSort::Ascending,
            _ => ColumnSort::Default,
        }
    }

    fn build_columns(&self) -> Vec<Column> {
        let last = self.row_base + self.grid.rows.len() as u64;
        let mut columns = vec![
            Column::new("#", "#")
                .width(px(row_number_width(last)))
                .text_right()
                .fixed_left()
                .resizable(false)
                .movable(false)
                .selectable(false),
        ];
        for (index, name) in self.grid.columns.iter().enumerate() {
            let width = column_width(
                name,
                self.grid.rows.iter().take(100).map(|row| {
                    row.get(index)
                        .and_then(|cell| cell.as_deref())
                        .unwrap_or("NULL")
                }),
            );
            let column = Column::new(name.clone(), name.clone())
                .width(px(width))
                .min_width(px(60.))
                .movable(false);
            columns.push(if self.sortable {
                column.sort(self.sort_state(name))
            } else {
                column
            });
        }
        columns
    }
}

impl TableDelegate for GridDelegate {
    fn columns_count(&self, _: &App) -> usize {
        self.columns.len()
    }

    fn rows_count(&self, _: &App) -> usize {
        self.grid.rows.len()
    }

    fn column(&self, col_ix: usize, _: &App) -> Column {
        self.columns[col_ix].clone()
    }

    fn perform_sort(
        &mut self,
        col_ix: usize,
        sort: ColumnSort,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) {
        let Some(name) = col_ix
            .checked_sub(1)
            .and_then(|ix| self.grid.columns.get(ix))
            .cloned()
        else {
            return;
        };
        let order = match sort {
            ColumnSort::Default => None,
            ColumnSort::Ascending => Some((name, false)),
            ColumnSort::Descending => Some((name, true)),
        };
        self.order = order.clone();
        if self.server_sort {
            // Query ulang di luar pembaruan tabel ini supaya tidak saling mengunci.
            let (owner, id, kind) = (self.owner.clone(), self.id, self.kind);
            cx.defer(move |cx| {
                let _ = owner.update(cx, |view, cx| view.table_sorted(id, kind, order, cx));
            });
        } else if let Some((name, descending)) = order
            && let Some(index) = self.grid.columns.iter().position(|column| *column == name)
        {
            sort_rows(&mut self.grid.rows, index, descending);
        }
    }

    fn render_td(
        &mut self,
        row_ix: usize,
        col_ix: usize,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let mono = cx.theme().mono_font_family.clone();
        let dim = cx.theme().muted_foreground;
        let cell = div()
            .w_full()
            .truncate()
            .text_size(px(12.5))
            .font_family(mono);
        if col_ix == 0 {
            return cell
                .text_color(dim)
                .child((self.row_base + row_ix as u64 + 1).to_string())
                .into_any_element();
        }
        match self.cell(row_ix, col_ix - 1) {
            Some(Some(text)) => cell.child(cell_preview(text)).into_any_element(),
            _ => cell
                .italic()
                .text_color(dim)
                .child("NULL")
                .into_any_element(),
        }
    }

    fn render_empty(
        &mut self,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .text_color(cx.theme().muted_foreground)
            .child(t("No rows"))
    }
}

/// Tabel siap pasang di tata letak (mengisi ruang induknya).
pub fn grid_table(state: &Entity<TableState<GridDelegate>>) -> DataTable<GridDelegate> {
    // Scrollbar selalu terlihat: tabel lebar harus jelas bisa digulir ke samping.
    DataTable::new(state)
        .stripe(true)
        .small()
        .scrollbar_mode(ScrollbarMode::Always)
}
