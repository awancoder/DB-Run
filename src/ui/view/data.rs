//! Tab Data: penjelajah isi database (daftar objek di kiri; Data, Struktur, dan Konsol di kanan).

use std::ops::Range;

use dbrun::{
    core::{
        browse::{BrowseKind, MAX_GRID_ROWS},
        config::EngineId,
    },
    i18n::{self, Language, t},
    tf,
};
use gpui_kit::{
    Context, Div, Entity, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    Stateful, StatefulInteractiveElement as _, Styled as _,
    assets::IconName as Glyph,
    component::{
        ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _,
        button::{Button, ButtonVariants as _},
        input::{Editor, Input},
        menu::{DropdownMenu as _, PopupMenuItem},
        resizable::{h_resizable, resizable_panel},
        scroll::Scrollbar,
        tab::{Tab, TabBar},
        table::TableState,
        tag::Tag,
    },
    div,
    prelude::FluentBuilder as _,
    px, rgb, uniform_list,
};

use super::{
    GridDelegate, Palette, column, data_grid::grid_table, muted, panel, row, section_label,
};
use crate::ui::{
    Desktop,
    data::{DataState, DataTab, GridMeta, Load},
    data_fmt::{PAGE_SIZE, group_digits, has_next_page, page_range},
    worker::Database,
};

/// Angka dengan pemisah ribuan menurut bahasa aktif (Indonesia memakai titik).
fn count_label(value: u64) -> String {
    group_digits(
        value,
        if i18n::current() == Language::Id {
            '.'
        } else {
            ','
        },
    )
}

/// `1–100 of 2,345`.
fn page_label(offset: u64, count: usize, total: Option<u64>) -> String {
    match (page_range(offset, count), total) {
        (Some((from, to)), Some(total)) => tf!(
            "{from}–{to} of {total}",
            from = count_label(from),
            to = count_label(to),
            total = count_label(total)
        ),
        (Some((from, to)), None) => format!("{}–{}", count_label(from), count_label(to)),
        (None, _) => t("No rows").to_owned(),
    }
}

/// Ikon untuk jenis objek (tabel, view, tipe key Redis, koleksi).
fn kind_glyph(kind: &str) -> Glyph {
    match kind.to_ascii_lowercase().as_str() {
        "view" | "materialized view" | "matview" => Glyph::Eye,
        "string" => Glyph::Type,
        "hash" | "json" | "rejson-rl" => Glyph::Braces,
        "list" => Glyph::List,
        "set" => Glyph::Box,
        "zset" => Glyph::Hash,
        "stream" => Glyph::Activity,
        "collection" | "timeseries" => Glyph::Layers,
        _ => Glyph::Table2,
    }
}

/// Nama container di tombol pemilih; indeks db Redis ditulis `db0`.
fn container_label(kind: BrowseKind, name: &str) -> String {
    if kind == BrowseKind::Redis && !name.is_empty() && name.bytes().all(|b| b.is_ascii_digit()) {
        format!("db{name}")
    } else {
        name.to_owned()
    }
}

fn data_error(p: Palette, text: impl Into<gpui_kit::SharedString>) -> Div {
    div()
        .px_4()
        .py_3()
        .rounded(px(8.))
        .border_1()
        .border_color(rgb(p.err_border))
        .bg(rgb(p.err_bg))
        .text_color(rgb(p.err_fg))
        .child(text.into())
}

/// Panel kosong di tengah untuk keadaan tanpa isi (belum ada pilihan, memuat, kosong).
fn data_hint(p: Palette, text: impl Into<gpui_kit::SharedString>) -> Div {
    panel(p)
        .flex_1()
        .min_h(px(0.))
        .items_center()
        .justify_center()
        .px_6()
        .child(muted(p, text))
}

/// Lebar awal panel kiri (daftar tabel/key) di tab Data, dan batas saat digeser. Batas bawah
/// masih memuat judul dengan tombol segarkan serta kolom cari.
const SIDEBAR_DEFAULT_WIDTH: f32 = 200.;
const SIDEBAR_MIN_WIDTH: f32 = 160.;
const SIDEBAR_MAX_WIDTH: f32 = 560.;

impl Desktop {
    pub(super) fn data_panel(&self, p: Palette, database: &Database, cx: &Context<Self>) -> Div {
        let id = database.id;
        let running = self.processes.contains_key(&id);
        let Some(state) = self.data.get(&id) else {
            return column();
        };
        if !running {
            return panel(p)
                .items_center()
                .gap_3()
                .px_6()
                .py_12()
                .child(
                    Icon::new(Glyph::Database)
                        .with_size(px(30.))
                        .text_color(rgb(p.subtle)),
                )
                .child(muted(
                    p,
                    tf!("Start {name} to browse its data.", name = id.display_name()),
                ))
                .child(self.lifecycle_button_as(
                    database,
                    false,
                    format!("data-process-{}", id.as_str()),
                    cx,
                ));
        }
        // Tinggi tersisa di bawah judul dan tab halaman.
        let height = (self.viewport_height - 215.).max(440.);
        // Pembatas di antara keduanya bisa digeser. Lebar panel kiri bertahan saat jendela
        // diubah ukurannya (`fixed`), dan diingat selama halaman Data tetap tampil.
        column().h(px(height)).child(
            h_resizable("data-split")
                .child(
                    resizable_panel()
                        .size(px(SIDEBAR_DEFAULT_WIDTH))
                        .size_range(px(SIDEBAR_MIN_WIDTH)..px(SIDEBAR_MAX_WIDTH))
                        .fixed()
                        .pr_1p5()
                        .child(self.data_sidebar(p, id, state, cx)),
                )
                .child(
                    resizable_panel()
                        .pl_1p5()
                        .child(self.data_main(p, id, state, cx)),
                ),
        )
    }

    // ---- Panel kiri ---------------------------------------------------------------------------

    fn data_sidebar(&self, p: Palette, id: EngineId, state: &DataState, cx: &Context<Self>) -> Div {
        let kind = state.features.kind;
        let title = match kind {
            BrowseKind::Sql => t("TABLES"),
            BrowseKind::Redis => t("KEYS"),
            BrowseKind::Qdrant | BrowseKind::Mongo => t("COLLECTIONS"),
            BrowseKind::Elastic => t("INDICES"),
        };
        let busy = state.loading.objects || state.loading.containers;
        if state.managing {
            return self.manage_sidebar(p, id, state, title, cx);
        }
        panel(p)
            .w_full()
            .h_full()
            .overflow_hidden()
            .child(
                row()
                    .justify_between()
                    .px_3()
                    .pt_2p5()
                    .pb_1p5()
                    .child(self.sidebar_switch(p, id, state, title, cx))
                    .child(
                        Button::new("data-refresh-objects")
                            .ghost()
                            .small()
                            .icon(Glyph::RefreshCw)
                            .tooltip(t("Refresh"))
                            .loading(busy)
                            .on_click(
                                cx.listener(move |view, _, _, cx| view.refresh_sidebar(id, cx)),
                            ),
                    ),
            )
            .when(state.features.containers, |pane| {
                pane.child(
                    div()
                        .px_3()
                        .pb_2()
                        .child(self.container_picker(id, state, cx)),
                )
            })
            .child(
                div().px_3().pb_2().child(
                    Input::new(&state.search)
                        .small()
                        .prefix(
                            Icon::new(IconName::Search)
                                .small()
                                .text_color(rgb(p.subtle)),
                        )
                        .cleanable(true),
                ),
            )
            .child(self.object_list(p, id, state, cx))
    }

    /// Judul panel kiri; bila engine punya fitur admin, dua pilihan: daftar tabel dan Kelola.
    pub(super) fn sidebar_switch(
        &self,
        p: Palette,
        id: EngineId,
        state: &DataState,
        title: &'static str,
        cx: &Context<Self>,
    ) -> Div {
        if !self.has_admin(id) {
            return section_label(p, title);
        }
        let pill = |key: &'static str, label: &'static str, active: bool, managing: bool| {
            div()
                .id(key)
                .px_1p5()
                .py_0p5()
                .rounded(px(4.))
                .cursor_pointer()
                .text_size(px(11.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(if active { p.ink } else { p.subtle }))
                .when(active, |pill| pill.bg(rgb(p.sidebar_active)))
                .hover(move |style| style.bg(rgb(p.sidebar_active)))
                .child(label)
                .on_click(cx.listener(move |view, _, _, cx| view.set_managing(id, managing, cx)))
        };
        row()
            .gap_0p5()
            .child(pill("sidebar-objects", title, !state.managing, false))
            .child(pill("sidebar-manage", t("MANAGE"), state.managing, true))
    }

    /// Engine ini punya fitur administrasi (database, kata sandi, atau ekstensi).
    pub(super) fn has_admin(&self, id: EngineId) -> bool {
        self.settings.get(id).capabilities.is_some_and(|caps| {
            caps.admin.databases || caps.admin.password || caps.admin.extensions
        })
    }

    /// Panel kiri dalam mode Kelola: judul, tombol segarkan, lalu isi yang bergulir.
    fn manage_sidebar(
        &self,
        p: Palette,
        id: EngineId,
        state: &DataState,
        title: &'static str,
        cx: &Context<Self>,
    ) -> Div {
        let busy = state.loading.objects || state.loading.containers;
        panel(p)
            .w_full()
            .h_full()
            .overflow_hidden()
            .child(
                row()
                    .justify_between()
                    .px_3()
                    .pt_2p5()
                    .pb_1p5()
                    .child(self.sidebar_switch(p, id, state, title, cx))
                    .child(
                        Button::new("data-refresh-objects")
                            .ghost()
                            .small()
                            .icon(Glyph::RefreshCw)
                            .tooltip(t("Refresh"))
                            .loading(busy)
                            .on_click(
                                cx.listener(move |view, _, _, cx| view.refresh_sidebar(id, cx)),
                            ),
                    ),
            )
            .child(self.manage_panel(p, self.settings.get(id), cx))
    }

    fn container_picker(
        &self,
        id: EngineId,
        state: &DataState,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let kind = state.features.kind;
        let current = state.container.clone().unwrap_or_default();
        let items: Vec<(String, String, bool)> = match &state.containers {
            Load::Ready(list) => list
                .iter()
                .map(|container| {
                    let label = container_label(kind, &container.name);
                    let text = match &container.detail {
                        Some(detail) if !detail.is_empty() => format!("{label}  ·  {detail}"),
                        _ => label,
                    };
                    (container.name.clone(), text, container.name == current)
                })
                .collect(),
            _ => Vec::new(),
        };
        let label = if current.is_empty() {
            match kind {
                BrowseKind::Redis => t("Select database index"),
                _ => t("Select database"),
            }
            .to_owned()
        } else {
            container_label(kind, &current)
        };
        let view = cx.weak_entity();
        Button::new("data-container")
            .outline()
            .small()
            .icon(Glyph::Database)
            .label(label)
            .dropdown_caret(true)
            .dropdown_menu(move |menu, _, _| {
                let mut menu = menu.min_w(px(220.)).max_h(px(320.)).scrollable(true);
                for (name, text, checked) in &items {
                    let (view, name) = (view.clone(), name.clone());
                    menu = menu.item(PopupMenuItem::new(text.clone()).checked(*checked).on_click(
                        move |_, _, cx| {
                            let name = name.clone();
                            let _ = view.update(cx, |view, cx| view.select_container(id, name, cx));
                        },
                    ));
                }
                menu
            })
    }

    fn object_list(&self, p: Palette, id: EngineId, state: &DataState, cx: &Context<Self>) -> Div {
        let kind = state.features.kind;
        let body = match (&state.containers, &state.objects) {
            (Load::Failed(error), _) | (_, Load::Failed(error)) => div()
                .p_3()
                .child(data_error(p, error.clone()))
                .into_any_element(),
            (_, Load::Idle) => muted(p, t("Loading…")).p_4().into_any_element(),
            (_, Load::Ready(list)) if list.is_empty() => muted(
                p,
                match kind {
                    BrowseKind::Sql => t("No tables"),
                    BrowseKind::Redis => t("No keys"),
                    BrowseKind::Qdrant | BrowseKind::Mongo => t("No collections"),
                    BrowseKind::Elastic => t("No indices"),
                },
            )
            .p_4()
            .into_any_element(),
            (_, Load::Ready(list)) => {
                let handle = state.objects_scroll.clone();
                div()
                    .relative()
                    .size_full()
                    .child(
                        uniform_list(
                            format!("data-objects-{}", id.as_str()),
                            list.len(),
                            cx.processor(move |this: &mut Desktop, range: Range<usize>, _, cx| {
                                this.object_rows(id, range, cx)
                            }),
                        )
                        .track_scroll(&handle)
                        .size_full()
                        .px_1p5()
                        .pb_1p5(),
                    )
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .right_0()
                            .bottom_0()
                            .w(Scrollbar::width())
                            .child(Scrollbar::vertical(&handle).viewport_from_layout()),
                    )
                    .into_any_element()
            }
        };
        column()
            .flex_1()
            .min_h(px(0.))
            .border_t_1()
            .border_color(rgb(p.border))
            .child(div().flex_1().min_h(px(0.)).child(body))
    }

    /// Baris daftar objek untuk rentang yang terlihat (dipanggil `uniform_list`).
    fn object_rows(
        &mut self,
        id: EngineId,
        range: Range<usize>,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        let p = Palette::for_theme(self.settings.theme);
        let mono = cx.theme().mono_font_family.clone();
        let Some(state) = self.data.get(&id) else {
            return Vec::new();
        };
        let Load::Ready(list) = &state.objects else {
            return Vec::new();
        };
        range
            .filter_map(|ix| {
                let object = list.get(ix)?;
                // Perkiraan jumlah baris bisa berubah antar-muat, jadi bandingkan identitasnya saja.
                let selected = state.selected.as_ref().is_some_and(|chosen| {
                    chosen.schema == object.schema
                        && chosen.name == object.name
                        && chosen.kind == object.kind
                });
                let target = object.clone();
                Some(
                    div()
                        .id(("data-object", ix))
                        .flex()
                        .items_center()
                        .gap_2()
                        .h(px(30.))
                        .px_2()
                        .rounded(px(6.))
                        .cursor_pointer()
                        .text_size(px(13.))
                        .text_color(rgb(if selected {
                            p.sidebar_active_fg
                        } else {
                            p.sidebar_fg
                        }))
                        .when(selected, |item| item.bg(rgb(p.sidebar_active)))
                        .hover(move |style| style.bg(rgb(p.sidebar_active)))
                        .child(
                            Icon::new(kind_glyph(&object.kind))
                                .small()
                                .text_color(rgb(p.subtle)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .truncate()
                                .child(object.display()),
                        )
                        .when_some(object.rows, |item, rows| {
                            item.child(
                                div()
                                    .flex_none()
                                    .font_family(mono.clone())
                                    .text_size(px(11.))
                                    .text_color(rgb(p.subtle))
                                    .child(count_label(rows)),
                            )
                        })
                        .on_click(cx.listener(move |view, _, window, cx| {
                            view.select_object(id, target.clone(), window, cx)
                        })),
                )
            })
            .collect()
    }

    // ---- Panel kanan --------------------------------------------------------------------------

    fn data_main(&self, p: Palette, id: EngineId, state: &DataState, cx: &Context<Self>) -> Div {
        let mut tabs = vec![DataTab::Rows, DataTab::Structure];
        if state.features.console {
            tabs.push(DataTab::Console);
        }
        let current = if tabs.contains(&state.tab) {
            state.tab
        } else {
            DataTab::Rows
        };
        let selected = tabs.iter().position(|tab| *tab == current).unwrap_or(0);
        let bar = tabs
            .iter()
            .fold(
                TabBar::new("data-tabs")
                    .underline()
                    .selected_index(selected),
                |bar, tab| {
                    bar.child(Tab::new().label(match tab {
                        DataTab::Rows => t("Data"),
                        DataTab::Structure => t("Structure"),
                        DataTab::Console => t("Console"),
                    }))
                },
            )
            .on_click(cx.listener(move |view, index, _, cx| {
                if let Some(tab) = tabs.get(*index) {
                    view.set_data_tab(id, *tab, cx);
                }
            }));
        let body = match current {
            DataTab::Rows => self.rows_tab(p, id, state, cx),
            DataTab::Structure => self.structure_tab(p, id, state, cx),
            DataTab::Console => self.console_tab(p, id, state, cx),
        };
        column()
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .gap_2()
            .child(bar)
            .child(body)
    }

    fn select_hint(kind: BrowseKind) -> &'static str {
        match kind {
            BrowseKind::Sql => t("Select a table on the left to see its rows."),
            BrowseKind::Redis => t("Select a key on the left to see its value."),
            BrowseKind::Qdrant => t("Select a collection on the left to see its points."),
            BrowseKind::Elastic => t("Select an index on the left to see its documents."),
            BrowseKind::Mongo => t("Select a collection on the left to see its documents."),
        }
    }

    /// Grid (tabel virtual) yang mengisi sisa ruang induknya.
    fn grid_box(&self, table: &Entity<TableState<GridDelegate>>) -> Div {
        div()
            .relative()
            .flex_1()
            .min_h(px(0.))
            .child(div().absolute().size_full().child(grid_table(table)))
    }

    /// Grid, atau pesan bila memuat/gagal/kosong.
    fn grid_area(
        &self,
        p: Palette,
        load: &Load<GridMeta>,
        loading: bool,
        table: &Entity<TableState<GridDelegate>>,
    ) -> Div {
        match load {
            Load::Failed(error) => column().child(data_error(p, error.clone())),
            Load::Idle => data_hint(p, if loading { t("Loading…") } else { "" }),
            Load::Ready(meta) if meta.columns == 0 => data_hint(
                p,
                meta.message
                    .clone()
                    .unwrap_or_else(|| t("No rows").to_owned()),
            ),
            Load::Ready(_) => self.grid_box(table),
        }
    }

    /// Panel nilai lengkap sel terpilih (dapat dipilih/disalin).
    fn cell_detail(&self, p: Palette, state: &DataState, tab: DataTab, cx: &Context<Self>) -> Div {
        let Some(cell) = state.cell.as_ref().filter(|cell| cell.tab == tab) else {
            return div()
                .px_1()
                .child(muted(p, t("Click a cell to see its full value.")).text_size(px(12.)));
        };
        panel(p)
            .overflow_hidden()
            .child(
                row()
                    .gap_2()
                    .px_3()
                    .py_1()
                    .border_b_1()
                    .border_color(rgb(p.border))
                    .bg(rgb(p.surface_subtle))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .truncate()
                            .font_family(cx.theme().mono_font_family.clone())
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.muted))
                            .child(cell.column.clone()),
                    )
                    .when(cell.value.is_none(), |head| {
                        head.child(Tag::new().small().child("NULL"))
                    })
                    .child(self.copy_button(
                        "data-copy-cell",
                        t("Copy"),
                        cell.value.as_deref().unwrap_or(""),
                        true,
                        cx,
                    )),
            )
            .child(
                Editor::new(&state.detail)
                    .readonly(true)
                    .h(px(44.))
                    .bordered(false),
            )
    }

    /// Kolom filter `WHERE`. Isinya editor kode satu baris (supaya ada popup saran) yang dibungkus
    /// agar tampil seperti isian lain: ikon corong, tepi bulat, dan tombol hapus.
    fn filter_box(&self, p: Palette, id: EngineId, state: &DataState, cx: &Context<Self>) -> Div {
        let filled = !state.filter.read(cx).value().is_empty();
        row()
            .h(px(24.))
            .items_center()
            .gap_1()
            .pl_2()
            .pr_0p5()
            .rounded(cx.theme().radius)
            .border_1()
            .border_color(cx.theme().input)
            .bg(cx.theme().input_background())
            .child(Icon::new(Glyph::Funnel).small().text_color(rgb(p.subtle)))
            .child(
                div().flex_1().min_w(px(0.)).child(
                    Editor::new(&state.filter)
                        .xsmall()
                        .appearance(false)
                        .bordered(false)
                        .h(px(22.)),
                ),
            )
            .when(filled, |bar| {
                bar.child(
                    Button::new("data-filter-clear")
                        .ghost()
                        .xsmall()
                        .icon(IconName::Close)
                        .tooltip(t("Clear"))
                        .on_click(cx.listener(move |view, _, window, cx| {
                            view.clear_filter(id, window, cx)
                        })),
                )
            })
    }

    // ---- Sub-tab Data -------------------------------------------------------------------------

    fn rows_tab(&self, p: Palette, id: EngineId, state: &DataState, cx: &Context<Self>) -> Div {
        let Some(object) = &state.selected else {
            return column()
                .flex_1()
                .min_h(px(0.))
                .child(data_hint(p, Self::select_hint(state.features.kind)));
        };
        let features = state.features;
        let meta = match &state.rows {
            Load::Ready(meta) => Some(meta),
            _ => None,
        };
        let loading = state.loading.rows;
        let offset = state.page * PAGE_SIZE;
        let count = meta.map_or(0, |meta| meta.count);
        let can_prev = state.page > 0 && !loading;
        let can_next =
            meta.is_some_and(|meta| has_next_page(offset, meta.count, meta.total)) && !loading;
        let ready = meta.is_some_and(|meta| meta.columns > 0);
        let label = if loading {
            t("Loading…").to_owned()
        } else if meta.is_some() {
            page_label(offset, count, meta.and_then(|meta| meta.total))
        } else {
            String::new()
        };

        let toolbar = row()
            .flex_wrap()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w(px(180.))
                    .when(features.where_filter, |cell| {
                        cell.child(self.filter_box(p, id, state, cx))
                    })
                    .when(!features.where_filter, |cell| {
                        cell.child(
                            div()
                                .truncate()
                                .font_family(cx.theme().mono_font_family.clone())
                                .text_size(px(12.))
                                .text_color(rgb(p.muted))
                                .child(object.display()),
                        )
                    }),
            )
            .child(
                Button::new("data-refresh-rows")
                    .outline()
                    .small()
                    .icon(Glyph::RefreshCw)
                    .tooltip(t("Refresh"))
                    .disabled(loading)
                    .on_click(cx.listener(move |view, _, _, cx| view.refresh_current(id, cx))),
            )
            .child(
                row()
                    .gap_1()
                    .child(
                        Button::new("data-prev-page")
                            .outline()
                            .small()
                            .icon(IconName::ChevronLeft)
                            .tooltip(t("Previous page"))
                            .disabled(!can_prev)
                            .on_click(
                                cx.listener(move |view, _, _, cx| view.change_page(id, false, cx)),
                            ),
                    )
                    .child(
                        div()
                            .min_w(px(96.))
                            .flex()
                            .justify_center()
                            .font_family(cx.theme().mono_font_family.clone())
                            .text_size(px(12.))
                            .text_color(rgb(p.muted))
                            .child(label),
                    )
                    .child(
                        Button::new("data-next-page")
                            .outline()
                            .small()
                            .icon(IconName::ChevronRight)
                            .tooltip(t("Next page"))
                            .disabled(!can_next)
                            .on_click(
                                cx.listener(move |view, _, _, cx| view.change_page(id, true, cx)),
                            ),
                    ),
            )
            .child(
                Button::new("data-copy-csv")
                    .outline()
                    .small()
                    .icon(IconName::Copy)
                    .label(t("Copy as CSV"))
                    .disabled(!ready)
                    .on_click(cx.listener(move |view, _, _, cx| view.copy_page(id, true, cx))),
            )
            .child(
                Button::new("data-copy-json")
                    .outline()
                    .small()
                    .icon(IconName::Copy)
                    .label(t("Copy as JSON"))
                    .disabled(!ready)
                    .on_click(cx.listener(move |view, _, _, cx| view.copy_page(id, false, cx))),
            );

        column()
            .flex_1()
            .min_h(px(0.))
            .gap_2()
            .child(toolbar)
            .child(self.grid_area(p, &state.rows, loading, &state.rows_table))
            .when(ready, |tab| {
                tab.child(self.cell_detail(p, state, DataTab::Rows, cx))
            })
    }

    // ---- Sub-tab Struktur ---------------------------------------------------------------------

    fn structure_tab(
        &self,
        p: Palette,
        id: EngineId,
        state: &DataState,
        cx: &Context<Self>,
    ) -> Div {
        let Some(object) = &state.selected else {
            return column()
                .flex_1()
                .min_h(px(0.))
                .child(data_hint(p, Self::select_hint(state.features.kind)));
        };
        let loading = state.loading.structure;
        let ready = matches!(&state.structure, Load::Ready(meta) if meta.columns > 0);
        column()
            .flex_1()
            .min_h(px(0.))
            .gap_2()
            .child(
                row()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .truncate()
                            .font_family(cx.theme().mono_font_family.clone())
                            .text_size(px(12.))
                            .text_color(rgb(p.muted))
                            .child(object.display()),
                    )
                    .child(
                        Button::new("data-refresh-structure")
                            .outline()
                            .small()
                            .icon(Glyph::RefreshCw)
                            .tooltip(t("Refresh"))
                            .disabled(loading)
                            .on_click(
                                cx.listener(move |view, _, _, cx| view.refresh_current(id, cx)),
                            ),
                    ),
            )
            .child(self.grid_area(p, &state.structure, loading, &state.structure_table))
            .when(ready, |tab| {
                tab.child(self.cell_detail(p, state, DataTab::Structure, cx))
            })
    }

    // ---- Sub-tab Konsol -----------------------------------------------------------------------

    fn console_tab(&self, p: Palette, id: EngineId, state: &DataState, cx: &Context<Self>) -> Div {
        let console = &state.console;
        let running = console.running;
        let secs = console
            .elapsed
            .map(|elapsed| format!("{:.2}", elapsed.as_secs_f64()));

        let status = match (&console.result, secs) {
            (Some(Ok(meta)), Some(secs)) if meta.columns > 0 && meta.count == 1 => Some(tf!(
                "{count} row · {secs} s",
                count = count_label(1),
                secs = secs
            )),
            (Some(Ok(meta)), Some(secs)) if meta.columns > 0 => Some(tf!(
                "{count} rows · {secs} s",
                count = count_label(meta.count as u64),
                secs = secs
            )),
            (Some(Ok(_)), Some(secs)) => Some(tf!("Done in {secs} s", secs = secs)),
            (Some(Err(_)), Some(secs)) => Some(tf!("Failed after {secs} s", secs = secs)),
            _ => None,
        };
        let truncated = matches!(&console.result, Some(Ok(meta)) if meta.truncated);

        let result = match &console.result {
            _ if running && console.result.is_none() => data_hint(p, t("Running…")),
            None => data_hint(p, t("The result appears here after you run it.")),
            Some(Err(error)) => column().child(data_error(p, error.clone())),
            Some(Ok(meta)) if meta.columns > 0 => self.grid_box(&state.console_table),
            Some(Ok(meta)) => panel(p)
                .px_4()
                .py_3()
                .font_family(cx.theme().mono_font_family.clone())
                .text_size(px(12.5))
                .child(meta.message.clone().unwrap_or_else(|| t("Done").to_owned())),
        };
        let has_grid = matches!(&console.result, Some(Ok(meta)) if meta.columns > 0);

        column()
            .flex_1()
            .min_h(px(0.))
            .gap_2()
            .child(
                div()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(rgb(p.border))
                    .overflow_hidden()
                    .child(Editor::new(&state.editor).h(px(150.)).bordered(false)),
            )
            .child(
                row()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        Button::new("data-run-console")
                            .primary()
                            .small()
                            .icon(IconName::Play)
                            .label(if running { t("Running…") } else { t("Run") })
                            .disabled(running)
                            .on_click(cx.listener(move |view, _, window, cx| {
                                view.run_console(id, window, cx)
                            })),
                    )
                    .child(muted(p, t("Ctrl+Enter to run")).text_size(px(12.)))
                    .child(div().flex_1())
                    .when_some(status, |line, text| {
                        line.child(
                            div()
                                .font_family(cx.theme().mono_font_family.clone())
                                .text_size(px(12.))
                                .text_color(rgb(p.muted))
                                .child(text),
                        )
                    })
                    .when(truncated, |line| {
                        line.child(
                            Tag::custom(
                                rgb(p.info_bg).into(),
                                rgb(p.info_fg).into(),
                                rgb(p.info_border).into(),
                            )
                            .small()
                            .child(tf!(
                                "truncated to {max} rows",
                                max = count_label(MAX_GRID_ROWS as u64)
                            )),
                        )
                    }),
            )
            .child(result)
            .when(has_grid, |tab| {
                tab.child(self.cell_detail(p, state, DataTab::Console, cx))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redis_indexes_are_written_as_db_numbers() {
        assert_eq!(container_label(BrowseKind::Redis, "3"), "db3");
        assert_eq!(container_label(BrowseKind::Redis, "db3"), "db3");
        assert_eq!(container_label(BrowseKind::Sql, "shop"), "shop");
        assert_eq!(container_label(BrowseKind::Sql, "2024"), "2024");
    }

    #[test]
    fn object_kinds_have_icons() {
        assert!(matches!(kind_glyph("table"), Glyph::Table2));
        assert!(matches!(kind_glyph("VIEW"), Glyph::Eye));
        assert!(matches!(kind_glyph("hash"), Glyph::Braces));
        assert!(matches!(kind_glyph("collection"), Glyph::Layers));
        assert!(matches!(kind_glyph("something-else"), Glyph::Table2));
    }
}
