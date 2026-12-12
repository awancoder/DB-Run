use dbrun::{
    core::{
        config::{EngineId, ThemePreference},
        engine::{Channel, InstallProgress},
    },
    engines,
    i18n::{Language, t},
    tf,
};
use std::collections::VecDeque;

use gpui_kit::{
    App, Context, Div, ElementId, Entity, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, Stateful, StatefulInteractiveElement as _, Styled as _, Window,
    assets::IconName as Glyph,
    component::{
        ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _, WindowExt as _,
        button::{Button, ButtonVariant, ButtonVariants as _},
        input::{Editor, Input, InputState},
        progress::Progress,
        scroll::{ScrollableElement as _, ScrollbarMode},
        switch::Switch,
        tab::{Tab, TabBar},
        tag::Tag,
        theme::{Theme, ThemeMode},
    },
    div, img,
    prelude::FluentBuilder as _,
    px, rgb,
};

use super::{
    Desktop, HISTORY_LEN, Installation, Page, PageTab, Sample, assets,
    worker::{Command, Database, McpStatus, Process},
};

mod backups;
mod config_form;
mod data;
mod data_grid;
mod logs;
mod manage;
mod mcp;
mod tools;

pub(super) use config_form::create_config_inputs;
pub(super) use data_grid::GridDelegate;

#[derive(Clone, Copy)]
struct Palette {
    canvas: u32,
    sidebar: u32,
    surface: u32,
    surface_subtle: u32,
    border: u32,
    border_strong: u32,
    ink: u32,
    muted: u32,
    subtle: u32,
    accent: u32,
    accent_hover: u32,
    accent_active: u32,
    accent_fg: u32,
    sidebar_active: u32,
    sidebar_fg: u32,
    sidebar_active_fg: u32,
    status_ok_bg: u32,
    status_ok_border: u32,
    status_ok_fg: u32,
    status_ok_dot: u32,
    status_off_bg: u32,
    status_off_border: u32,
    status_off_fg: u32,
    status_off_dot: u32,
    info_bg: u32,
    info_border: u32,
    info_fg: u32,
    err_bg: u32,
    err_border: u32,
    err_fg: u32,
    danger: u32,
    danger_hover: u32,
    danger_active: u32,
    code_bg: u32,
    code_border: u32,
    log_bg: u32,
    log_header: u32,
    log_alt: u32,
    log_border: u32,
    switch_off: u32,
}

impl Palette {
    const DARK: Self = Self {
        canvas: 0x0b0e14,
        sidebar: 0x0f131a,
        surface: 0x131820,
        surface_subtle: 0x181e28,
        border: 0x222936,
        border_strong: 0x303a4b,
        ink: 0xe6edf6,
        muted: 0x8b96a9,
        subtle: 0x626e82,
        accent: 0x0e639c,
        accent_hover: 0x1177b8,
        accent_active: 0x0b5183,
        accent_fg: 0xffffff,
        sidebar_active: 0x1c2330,
        sidebar_fg: 0x9aa6b8,
        sidebar_active_fg: 0xf1f5f9,
        status_ok_bg: 0x0f241c,
        status_ok_border: 0x183d2e,
        status_ok_fg: 0x34d399,
        status_ok_dot: 0x10b981,
        status_off_bg: 0x161b23,
        status_off_border: 0x242c38,
        status_off_fg: 0x8b96a9,
        status_off_dot: 0x64748b,
        info_bg: 0x111d2e,
        info_border: 0x1e3554,
        info_fg: 0x93c5fd,
        err_bg: 0x251317,
        err_border: 0x4b1d24,
        err_fg: 0xfca5a5,
        danger: 0xdc2626,
        danger_hover: 0xb91c1c,
        danger_active: 0x991b1b,
        code_bg: 0x0d1017,
        code_border: 0x212835,
        log_bg: 0x090c11,
        log_header: 0x11151d,
        log_alt: 0x0e1219,
        log_border: 0x1e2532,
        switch_off: 0x2a3342,
    };

    const LIGHT: Self = Self {
        canvas: 0xf8fafc,
        sidebar: 0xf1f5f9,
        surface: 0xffffff,
        surface_subtle: 0xf1f5f9,
        border: 0xe2e8f0,
        border_strong: 0xcbd5e1,
        ink: 0x0f172a,
        muted: 0x475569,
        subtle: 0x64748b,
        accent: 0x0f172a,
        accent_hover: 0x1e293b,
        accent_active: 0x334155,
        accent_fg: 0xffffff,
        sidebar_active: 0xe2e8f0,
        sidebar_fg: 0x475569,
        sidebar_active_fg: 0x0f172a,
        status_ok_bg: 0xecfdf5,
        status_ok_border: 0xa7f3d0,
        status_ok_fg: 0x047857,
        status_ok_dot: 0x10b981,
        status_off_bg: 0xf1f5f9,
        status_off_border: 0xe2e8f0,
        status_off_fg: 0x64748b,
        status_off_dot: 0x94a3b8,
        info_bg: 0xeff6ff,
        info_border: 0xbfdbfe,
        info_fg: 0x1d4ed8,
        err_bg: 0xfef2f2,
        err_border: 0xfecaca,
        err_fg: 0xb91c1c,
        danger: 0xdc2626,
        danger_hover: 0xb91c1c,
        danger_active: 0x991b1b,
        code_bg: 0xf1f5f9,
        code_border: 0xe2e8f0,
        log_bg: 0x0d1117,
        log_header: 0x161b22,
        log_alt: 0x12171f,
        log_border: 0x262d3a,
        switch_off: 0xcbd5e1,
    };

    const fn for_theme(theme: ThemePreference) -> Self {
        match theme {
            ThemePreference::Dark => Self::DARK,
            ThemePreference::Light => Self::LIGHT,
        }
    }
}

pub fn apply_theme(preference: ThemePreference, cx: &mut App) {
    let mode = match preference {
        ThemePreference::Dark => ThemeMode::Dark,
        ThemePreference::Light => ThemeMode::Light,
    };
    let palette = Palette::for_theme(preference);

    Theme::change(mode, None, cx);
    Theme::update(cx, |theme| {
        theme.font_family = "Plus Jakarta Sans".into();
        theme.font_size = px(14.);
        theme.radius = px(6.);
        theme.radius_lg = px(8.);
        theme.shadow = false;
        // Windows 11 menyembunyikan scrollbar sampai digulir, sehingga daftar engine yang melebihi
        // tinggi jendela tampak terpotong tanpa petunjuk. Dibuat selalu terlihat.
        theme.scrollbar_mode = ScrollbarMode::Always;

        theme.colors.background = rgb(palette.canvas).into();
        theme.colors.foreground = rgb(palette.ink).into();
        theme.colors.popover = rgb(palette.surface).into();
        theme.colors.popover_foreground = rgb(palette.ink).into();
        theme.colors.muted = rgb(palette.surface_subtle).into();
        theme.colors.muted_foreground = rgb(palette.muted).into();
        theme.colors.border = rgb(palette.border).into();
        theme.colors.input = rgb(palette.border_strong).into();
        theme.colors.ring = rgb(palette.accent).into();
        theme.colors.accent = rgb(palette.surface_subtle).into();
        theme.colors.accent_foreground = rgb(palette.ink).into();

        theme.colors.primary = rgb(palette.accent).into();
        theme.colors.primary_hover = rgb(palette.accent_hover).into();
        theme.colors.primary_active = rgb(palette.accent_active).into();
        theme.colors.primary_foreground = rgb(palette.accent_fg).into();

        theme.colors.button = rgb(palette.surface).into();
        theme.colors.button_hover = rgb(palette.surface_subtle).into();
        theme.colors.button_active = rgb(palette.border).into();
        theme.colors.button_foreground = rgb(palette.ink).into();

        theme.colors.button_primary = rgb(palette.accent).into();
        theme.colors.button_primary_hover = rgb(palette.accent_hover).into();
        theme.colors.button_primary_active = rgb(palette.accent_active).into();
        theme.colors.button_primary_foreground = rgb(palette.accent_fg).into();

        theme.colors.secondary = rgb(palette.surface_subtle).into();
        theme.colors.secondary_hover = rgb(palette.border).into();
        theme.colors.secondary_active = rgb(palette.border_strong).into();
        theme.colors.secondary_foreground = rgb(palette.ink).into();

        theme.colors.danger = rgb(palette.danger).into();
        theme.colors.danger_hover = rgb(palette.danger_hover).into();
        theme.colors.danger_active = rgb(palette.danger_active).into();
        theme.colors.danger_foreground = rgb(0xffffff).into();

        theme.colors.sidebar = rgb(palette.sidebar).into();
        theme.colors.sidebar_foreground = rgb(palette.sidebar_fg).into();
        theme.colors.sidebar_border = rgb(palette.border).into();
        theme.colors.sidebar_accent = rgb(palette.sidebar_active).into();
        theme.colors.sidebar_accent_foreground = rgb(palette.sidebar_active_fg).into();
        theme.colors.sidebar_primary = rgb(palette.accent).into();
        theme.colors.sidebar_primary_foreground = rgb(palette.accent_fg).into();

        theme.colors.switch = rgb(palette.switch_off).into();
        theme.colors.switch_thumb = rgb(0xffffff).into();

        theme.colors.table = rgb(palette.surface).into();
        theme.colors.table_head = rgb(palette.surface_subtle).into();
        theme.colors.table_head_foreground = rgb(palette.muted).into();
        theme.colors.table_even = rgb(palette.log_alt).into();
        theme.colors.table_hover = rgb(palette.surface_subtle).into();
        theme.colors.table_row_border = rgb(palette.border).into();
        theme.colors.table_active = rgb(palette.accent).alpha(0.22).into();
        theme.colors.table_active_border = rgb(palette.accent_hover).into();

        theme.colors.tab = rgb(palette.canvas).alpha(0.).into();
        theme.colors.tab_bar = rgb(palette.surface_subtle).into();
        theme.colors.tab_active = rgb(palette.surface).into();
        theme.colors.tab_foreground = rgb(palette.muted).into();
        theme.colors.tab_active_foreground = rgb(palette.ink).into();
    });
}

impl Render for Desktop {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_theme(self.settings.theme);
        self.viewport_height = window.viewport_size().height.as_f32();
        let width = window.viewport_size().width;
        let columns = if width >= px(1380.) {
            3
        } else if width >= px(980.) {
            2
        } else {
            1
        };
        let (scroll_id, page) = match self.page {
            Page::Home => ("home-scroll".to_owned(), self.home(p, columns, cx)),
            Page::Settings => ("settings-scroll".to_owned(), self.settings_page(p, cx)),
            Page::Mcp => ("mcp-scroll".to_owned(), self.mcp_page(p, cx)),
            Page::Database(id) => (
                format!("details-{}-{}", id.as_str(), self.tab as usize),
                self.details(p, id, cx),
            ),
        };

        div()
            .relative()
            .size_full()
            .flex()
            .font_family(cx.theme().font_family.clone())
            .bg(rgb(p.canvas))
            .text_color(rgb(p.ink))
            .text_size(px(13.))
            .child(self.sidebar(p, cx))
            .child(
                column().flex_1().min_w(px(0.)).overflow_hidden().child(
                    div()
                        .id(scroll_id)
                        .flex_1()
                        .min_h(px(0.))
                        .overflow_y_scrollbar()
                        .child(
                            page.w_full()
                                // Klien data butuh ruang lebar untuk grid.
                                .max_w(px(
                                    if self.tab == PageTab::Data
                                        && matches!(self.page, Page::Database(_))
                                    {
                                        1800.
                                    } else {
                                        1120.
                                    },
                                ))
                                .mx_auto()
                                .px_8()
                                .py_7(),
                        ),
                ),
            )
            .when_some(self.feedback.as_ref(), |root, message| {
                root.child(
                    div()
                        .absolute()
                        .bottom_5()
                        .right_5()
                        .w(px(400.))
                        .child(self.feedback_bar(p, message, cx)),
                )
            })
    }
}

impl Desktop {
    /// Database yang tersedia di komputer ini dan cocok dengan kotak pencarian. Yang tidak punya
    /// paket untuk platform ini disembunyikan.
    fn visible_databases(&self, search: &Entity<InputState>, cx: &App) -> Vec<&Database> {
        let query = search.read(cx).value().trim().to_lowercase();
        self.settings
            .databases
            .iter()
            .filter(|database| database.available)
            .filter(|database| {
                query.is_empty()
                    || database.id.display_name().to_lowercase().contains(&query)
                    || database.id.as_str().contains(&query)
            })
            .collect()
    }

    fn sidebar(&self, p: Palette, cx: &Context<Self>) -> Div {
        let running = self.processes.len();
        let is_dark = self.settings.theme == ThemePreference::Dark;
        let (theme_icon, theme_label) = if is_dark {
            (IconName::Sun, t("Light mode"))
        } else {
            (IconName::Moon, t("Dark mode"))
        };
        let mono = cx.theme().mono_font_family.clone();
        let visible = self.visible_databases(&self.engine_search, cx);

        column()
            .w(px(240.))
            .flex_none()
            .h_full()
            .bg(rgb(p.sidebar))
            .border_r_1()
            .border_color(rgb(p.border))
            .child(
                row()
                    .gap_2p5()
                    .px_4()
                    .pt_5()
                    .pb_4()
                    .child(img(assets::LOGO).size(px(34.)).flex_none())
                    .child(
                        column()
                            .child(
                                div()
                                    .font_weight(FontWeight::BOLD)
                                    .text_size(px(15.))
                                    .text_color(rgb(p.ink))
                                    .child("DB Run"),
                            )
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(rgb(p.subtle))
                                    .child(t("Local databases")),
                            ),
                    ),
            )
            .child(
                column().px_2().child(
                    nav_row(p, "nav-home", self.page == Page::Home)
                        .child(Icon::new(Glyph::House).with_size(px(18.)))
                        .child(t("Home"))
                        .on_click(
                            cx.listener(|view, _, window, cx| {
                                view.navigate(Page::Home, window, cx)
                            }),
                        ),
                ),
            )
            .child(
                div()
                    .px_3()
                    .pt_3()
                    .child(Input::new(&self.engine_search).small().cleanable(true)),
            )
            // Daftar engine bertambah banyak; bagian tengah ini yang menggulir, sedangkan logo,
            // Home, dan footer tetap terlihat.
            .child(
                div()
                    .id("sidebar-scroll")
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scrollbar()
                    .child(
                        column()
                            .child(
                                div()
                                    .px_4()
                                    .pt_5()
                                    .pb_1p5()
                                    .child(section_label(p, "DATABASE")),
                            )
                            .child(column().gap_0p5().px_2().children(visible.iter().map(
                                |database| {
                                    let id = database.id;
                                    let config = database.config.as_ref();
                                    let active = self.page == Page::Database(id);
                                    let is_running = self.processes.contains_key(&id);
                                    let trailing = match config {
                                        Some(config) => row()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .font_family(mono.clone())
                                                    .text_size(px(11.))
                                                    .text_color(rgb(p.subtle))
                                                    .child(format!("v{}", config.active)),
                                            )
                                            .child(dot(if is_running {
                                                p.status_ok_dot
                                            } else {
                                                p.status_off_dot
                                            }))
                                            .into_any_element(),
                                        None => Icon::new(IconName::Plus)
                                            .small()
                                            .text_color(rgb(p.subtle))
                                            .into_any_element(),
                                    };
                                    nav_row(p, format!("nav-{}", id.as_str()), active)
                                        .child(
                                            engine_tile(id, 22.)
                                                .when(config.is_none(), |tile| tile.opacity(0.55)),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w(px(0.))
                                                .truncate()
                                                .when(config.is_none() && !active, |name| {
                                                    name.text_color(rgb(p.subtle))
                                                })
                                                .child(id.display_name()),
                                        )
                                        .child(trailing)
                                        .on_click(cx.listener(move |view, _, window, cx| {
                                            view.navigate(Page::Database(id), window, cx)
                                        }))
                                },
                            )))
                            .child(
                                div()
                                    .px_4()
                                    .pt_5()
                                    .pb_1p5()
                                    .child(section_label(p, t("INTEGRATIONS"))),
                            )
                            .child(
                                column().px_2().child(
                                    nav_row(p, "nav-mcp", self.page == Page::Mcp)
                                        .child(Icon::new(Glyph::Plug).with_size(px(18.)))
                                        .child(div().flex_1().child("MCP"))
                                        .child(dot(match self.mcp_status {
                                            McpStatus::Running(_) => p.status_ok_dot,
                                            McpStatus::Stopped | McpStatus::Failed(_) => {
                                                p.status_off_dot
                                            }
                                        }))
                                        .on_click(cx.listener(|view, _, window, cx| {
                                            view.navigate(Page::Mcp, window, cx)
                                        })),
                                ),
                            ),
                    ),
            )
            .child(
                column()
                    .gap_1()
                    .px_2()
                    .py_3()
                    .border_t_1()
                    .border_color(rgb(p.border))
                    .child(
                        nav_row(p, "nav-settings", self.page == Page::Settings)
                            .child(Icon::new(IconName::Settings).with_size(px(18.)))
                            .child(t("Settings"))
                            .on_click(cx.listener(|view, _, window, cx| {
                                view.navigate(Page::Settings, window, cx)
                            })),
                    )
                    .child(
                        row()
                            .justify_between()
                            .px_2p5()
                            .child(
                                row()
                                    .gap_2()
                                    .font_family(mono)
                                    .text_size(px(11.))
                                    .text_color(rgb(p.subtle))
                                    .child(dot(if running > 0 {
                                        p.status_ok_dot
                                    } else {
                                        p.status_off_dot
                                    }))
                                    .child(tf!("{running} running", running = running)),
                            )
                            .child(
                                row()
                                    .gap_0p5()
                                    .child(
                                        Button::new("toggle-theme")
                                            .ghost()
                                            .small()
                                            .icon(theme_icon)
                                            .tooltip(theme_label)
                                            .on_click(
                                                cx.listener(|view, _, _, cx| view.toggle_theme(cx)),
                                            ),
                                    )
                                    .child(
                                        Button::new("quit-app")
                                            .ghost()
                                            .small()
                                            .icon(Glyph::Power)
                                            .tooltip(t("Quit DB Run"))
                                            .disabled(self.closing)
                                            .on_click(cx.listener(|view, _, _, cx| {
                                                view.submit(Command::Quit, cx)
                                            })),
                                    ),
                            ),
                    ),
            )
    }

    fn home(&self, p: Palette, columns: usize, cx: &Context<Self>) -> Div {
        let installed = self
            .settings
            .databases
            .iter()
            .filter(|database| database.config.is_some())
            .count();
        let running = self.processes.len();
        let total_memory: u64 = self
            .processes
            .values()
            .filter_map(|process| process.memory)
            .sum();
        let total_cpu: u32 = self
            .processes
            .values()
            .filter_map(|process| process.cpu_tenths)
            .sum();

        column()
            .gap_6()
            .child(
                row()
                    .justify_between()
                    .items_end()
                    .gap_4()
                    .child(column().gap_1().child(title(p, t("Home"))).child(muted(
                        p,
                        t("Install, run, and manage your local databases."),
                    )))
                    .child(
                        row()
                            .gap_2()
                            .when(running > 0, |chips| {
                                chips
                                    .child(stat_chip(
                                        p,
                                        p.accent,
                                        format!("CPU {}", format_cpu(total_cpu)),
                                    ))
                                    .child(stat_chip(
                                        p,
                                        p.accent,
                                        format!("RAM {}", format_bytes(total_memory)),
                                    ))
                            })
                            .child(stat_chip(
                                p,
                                p.status_ok_dot,
                                tf!("{running} running", running = running),
                            ))
                            .child(stat_chip(
                                p,
                                p.subtle,
                                tf!("{installed} installed", installed = installed),
                            )),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .max_w(px(360.))
                    .child(Input::new(&self.home_search).cleanable(true)),
            )
            .child({
                let visible = self.visible_databases(&self.home_search, cx);
                if visible.is_empty() {
                    muted(p, t("No databases match your search.")).into_any_element()
                } else {
                    column()
                        .gap_3()
                        .children(visible.chunks(columns).map(|group| {
                            card_row(
                                group
                                    .iter()
                                    .map(|database| self.engine_card(p, database, cx)),
                                group.len(),
                                columns,
                            )
                        }))
                        .into_any_element()
                }
            })
    }

    fn engine_card(&self, p: Palette, database: &Database, cx: &Context<Self>) -> Stateful<Div> {
        let id = database.id;
        let color = engine_color(id);
        let config = database.config.as_ref();
        let running = self.processes.contains_key(&id);
        let progress = self
            .installation
            .as_ref()
            .filter(|installation| installation.id == id)
            .map(|installation| installation.progress);
        let installing = matches!(
            progress,
            Some(InstallProgress::Downloading { .. } | InstallProgress::Preparing)
        );

        let action = match config {
            Some(_) => self.lifecycle_button(database, true, cx).into_any_element(),
            None => Button::new(format!("install-card-{}", id.as_str()))
                .outline()
                .small()
                .icon(IconName::Plus)
                .label(if !database.available {
                    t("Not available")
                } else if installing {
                    t("Installing…")
                } else {
                    t("Install")
                })
                .disabled(self.closing || !database.available)
                .on_click(cx.listener(move |view, _, window, cx| {
                    view.navigate(Page::Database(id), window, cx)
                }))
                .into_any_element(),
        };

        let version_chip = config.map(|config| {
            let extra = config.versions.len().saturating_sub(1);
            code_chip(
                p,
                if extra > 0 {
                    format!("v{} +{extra}", config.active)
                } else {
                    format!("v{}", config.active)
                },
                cx,
            )
        });

        panel(p)
            .id(format!("card-{}", id.as_str()))
            .h_full()
            .p_4()
            .gap_4()
            .cursor_pointer()
            .when(running, |card| card.border_color(rgb(color)))
            .hover(move |style| {
                style.border_color(rgb(if running { color } else { p.border_strong }))
            })
            .on_click(
                cx.listener(move |view, _, window, cx| {
                    view.navigate(Page::Database(id), window, cx)
                }),
            )
            .child(
                row()
                    .justify_between()
                    .items_start()
                    .gap_3()
                    .child(
                        row().gap_3().child(engine_tile(id, 44.)).child(
                            column()
                                .gap_1()
                                .child(heading(p, id.display_name(), 16.))
                                .child(row().gap_1p5().children(version_chip).when(
                                    config.is_none(),
                                    |chips| {
                                        chips.child(
                                            div()
                                                .text_size(px(12.))
                                                .text_color(rgb(p.subtle))
                                                .child(if database.available {
                                                    t("Not installed")
                                                } else {
                                                    t("Unavailable")
                                                }),
                                        )
                                    },
                                )),
                        ),
                    )
                    .when(config.is_some(), |head| head.child(status_tag(p, running))),
            )
            .child(muted(p, t(description(id))).flex_1())
            .when_some(progress, |card, step| {
                card.child(install_progress(p, id, step, cx))
            })
            .when_some(self.processes.get(&id), |card, process| {
                card.child(usage_strip(p, color, process, self.history.get(&id), cx))
            })
            .child(
                row()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .font_family(cx.theme().mono_font_family.clone())
                            .text_size(px(11.5))
                            .text_color(rgb(p.subtle))
                            .child(match config {
                                Some(config) => format!("127.0.0.1:{}", config.port),
                                None => engine_kind(id).into(),
                            }),
                    )
                    .child(action),
            )
    }

    fn versions_panel(&self, p: Palette, id: EngineId, cx: &Context<Self>) -> Div {
        let database = self.settings.get(id);
        let config = database.config.as_ref();
        let installation = self
            .installation
            .as_ref()
            .filter(|installation| installation.id == id);
        let releases = engines::releases(id);
        // Versi terpasang yang tidak lagi ada di katalog tetap ditampilkan agar bisa dihapus.
        let orphans = config
            .into_iter()
            .flat_map(|config| config.versions.keys())
            .filter(|version| {
                !releases
                    .iter()
                    .any(|release| release.version == version.as_str())
            })
            .map(|version| (version.as_str(), None, None));
        let rows = releases
            .iter()
            .map(|release| {
                (
                    release.version,
                    Some(release.channel),
                    Some(release.size_mib),
                )
            })
            .chain(orphans)
            .collect::<Vec<_>>();

        column()
            .gap_4()
            .child(muted(
                p,
                if config.is_some() {
                    t("Install several versions side by side. Only the active version runs.")
                } else {
                    t("Choose the version to install. You can add other versions at any time.")
                },
            ))
            .when(!database.available, |page| {
                page.child(
                    div()
                        .px_4()
                        .py_3()
                        .rounded(px(8.))
                        .border_1()
                        .border_color(rgb(p.err_border))
                        .bg(rgb(p.err_bg))
                        .text_color(rgb(p.err_fg))
                        .child(t("This engine has no package for this computer.")),
                )
            })
            .child(
                panel(p)
                    .overflow_hidden()
                    .child(
                        row()
                            .gap_3()
                            .px_4()
                            .py_2p5()
                            .bg(rgb(p.surface_subtle))
                            .border_b_1()
                            .border_color(rgb(p.border))
                            .child(section_label(p, t("VERSION")).flex_1())
                            .child(section_label(p, t("SIZE")).w(px(84.)).flex_none())
                            .child(
                                row()
                                    .w(px(212.))
                                    .flex_none()
                                    .justify_end()
                                    .child(section_label(p, t("ACTIONS"))),
                            ),
                    )
                    .children(rows.iter().enumerate().map(
                        |(index, (version, channel, size_mib))| {
                            self.version_row(
                                p,
                                database,
                                version,
                                *channel,
                                *size_mib,
                                installation,
                                index > 0,
                                cx,
                            )
                        },
                    )),
            )
            .child(muted(p, t(data_note(id))))
    }

    #[allow(clippy::too_many_arguments)]
    fn version_row(
        &self,
        p: Palette,
        database: &Database,
        version: &str,
        channel: Option<Channel>,
        size_mib: Option<u32>,
        installation: Option<&Installation>,
        divider: bool,
        cx: &Context<Self>,
    ) -> Div {
        let id = database.id;
        let config = database.config.as_ref();
        let installed = config.is_some_and(|config| config.is_installed(version));
        let active = config.is_some_and(|config| config.active == version);
        let others = config.is_some_and(|config| config.versions.len() > 1);
        let running = self.processes.contains_key(&id);
        let installing = installation.filter(|installation| installation.version == version);

        let status = if active {
            Some(
                Tag::custom(
                    rgb(p.status_ok_bg).into(),
                    rgb(p.status_ok_fg).into(),
                    rgb(p.status_ok_border).into(),
                )
                .small()
                .child(t("Active")),
            )
        } else if installed {
            Some(
                Tag::custom(
                    rgb(p.status_off_bg).into(),
                    rgb(p.status_off_fg).into(),
                    rgb(p.status_off_border).into(),
                )
                .small()
                .child(t("Installed")),
            )
        } else {
            None
        };

        let owned = version.to_owned();
        let mut actions = row().w(px(212.)).flex_none().justify_end().gap_2();
        if installed {
            if !active {
                let target = owned.clone();
                actions = actions.child(
                    Button::new(format!("use-{}-{version}", id.as_str()))
                        .outline()
                        .small()
                        .label(t("Make active"))
                        .disabled(self.busy || running)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.submit(Command::SetVersion(id, target.clone()), cx)
                        })),
                );
            }
            let blocked = active && (running || others);
            let hint = if active && running {
                t("Stop the database to remove the active version")
            } else if active && others {
                t("Make another version active before removing")
            } else {
                t("Remove this version")
            };
            let target = owned.clone();
            actions = actions.child(
                Button::new(format!("remove-{}-{version}", id.as_str()))
                    .ghost()
                    .small()
                    .icon(Glyph::Trash)
                    .tooltip(hint)
                    .disabled(self.busy || blocked)
                    .on_click(cx.listener(move |_, _, window, cx| {
                        let view = cx.weak_entity();
                        let target = target.clone();
                        let description = if others {
                            t("This version's binary is removed. Local data is kept.")
                        } else {
                            t("The binary is removed and the engine is treated as not installed. Local data is kept.")
                        };
                        window.open_alert_dialog(cx, move |dialog, _, _| {
                            let view = view.clone();
                            let target = target.clone();
                            dialog
                                .confirm()
                                .title(tf!(
                                    "Remove {engine} {version}?",
                                    engine = id.display_name(),
                                    version = target
                                ))
                                .description(description)
                                .cancel_text(t("Cancel"))
                                .ok_text(t("Remove"))
                                .ok_variant(ButtonVariant::Danger)
                                .on_ok(move |_, _, cx| {
                                    let _ = view.update(cx, |view, cx| {
                                        view.submit(Command::Uninstall(id, target.clone()), cx)
                                    });
                                    true
                                })
                        });
                    })),
            );
        } else {
            let target = owned;
            actions = actions.child(
                Button::new(format!("install-{}-{version}", id.as_str()))
                    .primary()
                    .small()
                    .icon(IconName::Plus)
                    .label(if installing.is_some() {
                        t("Installing…")
                    } else {
                        t("Install")
                    })
                    .disabled(self.busy || !database.available)
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.submit(Command::Install(id, target.clone()), cx)
                    })),
            );
        }

        column()
            .when(divider, |item| {
                item.border_t_1().border_color(rgb(p.border))
            })
            .child(
                row()
                    .gap_3()
                    .px_4()
                    .py_3()
                    .child(
                        row()
                            .gap_2()
                            .flex_1()
                            .min_w(px(0.))
                            .child(
                                div()
                                    .font_family(cx.theme().mono_font_family.clone())
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_size(px(14.))
                                    .child(version.to_owned()),
                            )
                            .children(channel.and_then(|channel| channel_tag(p, channel)))
                            .children(status),
                    )
                    .child(
                        div()
                            .w(px(84.))
                            .flex_none()
                            .font_family(cx.theme().mono_font_family.clone())
                            .text_size(px(12.))
                            .text_color(rgb(p.muted))
                            .child(size_mib.map_or_else(|| "—".into(), size_label)),
                    )
                    .child(actions),
            )
            .when_some(installing, |item, installation| {
                item.child(div().px_4().pb_3().child(install_progress(
                    p,
                    id,
                    installation.progress,
                    cx,
                )))
            })
    }

    fn settings_page(&self, p: Palette, cx: &Context<Self>) -> Div {
        let background_text = if cfg!(windows) {
            t("Hide to the system tray when the window is closed.")
        } else {
            t("Keep the database daemon running in the background.")
        };
        let is_dark = self.settings.theme == ThemePreference::Dark;

        let theme_control = segmented(p)
            .child(
                theme_option_button("theme-dark", t("Dark"), IconName::Moon, is_dark, p, cx)
                    .on_click(
                        cx.listener(|view, _, _, cx| view.set_theme(ThemePreference::Dark, cx)),
                    ),
            )
            .child(
                theme_option_button("theme-light", t("Light"), IconName::Sun, !is_dark, p, cx)
                    .on_click(
                        cx.listener(|view, _, _, cx| view.set_theme(ThemePreference::Light, cx)),
                    ),
            );
        let language_control = segmented(p).children(Language::ALL.map(|language| {
            language_option(p, language, self.settings.language == language).on_click(
                cx.listener(move |view, _, window, cx| view.set_language(language, window, cx)),
            )
        }));
        let background_control = Switch::new("background-running")
            .checked(self.settings.background)
            .disabled(self.busy)
            .on_change(
                cx.listener(|view, checked, _, cx| view.submit(Command::Background(*checked), cx)),
            );

        let startup_control = Switch::new("launch-at-startup")
            .checked(self.settings.launch_at_startup)
            .disabled(self.busy)
            .on_change(cx.listener(|view, checked, _, cx| {
                view.submit(Command::LaunchAtStartup(*checked), cx)
            }));
        let startup_text = if cfg!(windows) {
            t("Open DB Run in the system tray when you sign in to Windows.")
        } else {
            t("Open DB Run when you sign in to this computer.")
        };

        column()
            .gap_6()
            .child(
                column()
                    .gap_1()
                    .child(title(p, t("Settings")))
                    .child(muted(p, t("Display preferences, background processes, and the configuration file."))),
            )
            .child(
                settings_group(p, t("Appearance"), None, column()
                    .child(setting_row(
                        p,
                        t("Theme"),
                        t("Choose the interface color mode, without gradients."),
                        theme_control,
                        None,
                        true,
                    ))
                    .child(setting_row(
                        p,
                        t("Language"),
                        t("Choose the language used across the app."),
                        language_control,
                        None,
                        false,
                    ))),
            )
            .child(
                settings_group(p, t("Behavior"), None, column()
                    .child(setting_row(
                        p,
                        t("Launch at startup"),
                        startup_text,
                        startup_control,
                        Some(self.tip(
                            t("Launch at startup"),
                            t("Starts DB Run by itself each time you sign in, so your databases are ready without opening the app. It is off until you turn it on, and you can turn it off here at any time."),
                            cx,
                        )),
                        true,
                    ))
                    .child(setting_row(
                        p,
                        t("Keep running in the background"),
                        background_text,
                        background_control,
                        None,
                        false,
                    ))),
            )
            .child(
                settings_group(p, t("Files"), None,
                    column()
                        .gap_2p5()
                        .p_4()
                        .child(
                            column()
                                .gap_1()
                                .child(heading(p, t("Configuration location"), 14.))
                                .child(muted(p, t("Where DB Run keeps its settings."))),
                        )
                        .child(
                            row()
                                .gap_2()
                                .child(
                                    code_box(p, &self.config_path, cx)
                                        .flex_1()
                                        .min_w(px(0.))
                                        .truncate(),
                                )
                                .child(self.copy_button(
                                    "copy-config-path",
                                    t("Copy"),
                                    &self.config_path,
                                    true,
                                    cx,
                                )),
                        ),
                ),
            )
    }

    fn details(&self, p: Palette, id: EngineId, cx: &Context<Self>) -> Div {
        let database = self.settings.get(id);
        let config = database.config.as_ref();
        let installed = config.is_some();
        let running = self.processes.contains_key(&id);
        // Engine yang belum terpasang hanya punya satu hal untuk dilakukan: memilih versi.
        let tab = if installed {
            self.tab
        } else {
            PageTab::Versions
        };
        let page = match tab {
            PageTab::Connection => column()
                .gap_4()
                .child(self.connection_panel(p, database, cx))
                .when(installed, |tab| {
                    tab.child(self.client_tools_panel(p, database, cx))
                        .child(self.usage_panel(p, id, cx))
                }),
            PageTab::Data => self.data_panel(p, database, cx),
            PageTab::Versions => self.versions_panel(p, id, cx),
            PageTab::Configuration => self.database_settings(p, database, cx),
            PageTab::Logs => self.log_panel(p, id, cx),
            PageTab::Backups => self.backups_panel(p, database, cx),
        };
        let tabs = self.tabs(id);

        column()
            .gap_5()
            .child(
                row()
                    .justify_between()
                    .gap_4()
                    .child(
                        row().gap_4().child(engine_tile(id, 56.)).child(
                            column()
                                .gap_1()
                                .child(
                                    row()
                                        .gap_2p5()
                                        .child(title(p, id.display_name()))
                                        .when(installed, |head| head.child(status_tag(p, running))),
                                )
                                .child(match config {
                                    Some(config) => div()
                                        .font_family(cx.theme().mono_font_family.clone())
                                        .text_size(px(12.))
                                        .text_color(rgb(p.muted))
                                        .child(format!(
                                            "v{} · 127.0.0.1:{}",
                                            config.active, config.port
                                        )),
                                    None => muted(p, t(description(id))),
                                }),
                        ),
                    )
                    .when(installed, |head| {
                        head.child(
                            row()
                                .gap_2()
                                .when(running && database.browse.is_some(), |actions| {
                                    actions.child(
                                        Button::new("browse-data")
                                            .outline()
                                            .icon(Glyph::Table2)
                                            .label(t("Browse data"))
                                            .disabled(self.closing)
                                            .on_click(cx.listener(|view, _, _, cx| {
                                                view.select_tab(PageTab::Data, cx)
                                            })),
                                    )
                                })
                                .child(self.lifecycle_button(database, false, cx)),
                        )
                    }),
            )
            .when(installed, |page| {
                page.child(
                    tabs.iter()
                        .fold(
                            TabBar::new("database-tabs").underline().selected_index(
                                tabs.iter().position(|kind| *kind == tab).unwrap_or(0),
                            ),
                            |bar, kind| {
                                bar.child(Tab::new().label(match kind {
                                    PageTab::Connection => t("Connection"),
                                    PageTab::Data => t("Data"),
                                    PageTab::Versions => t("Versions"),
                                    PageTab::Configuration => t("Configuration"),
                                    PageTab::Logs => t("Logs & processes"),
                                    PageTab::Backups => t("Backups"),
                                }))
                            },
                        )
                        .on_click(cx.listener(move |view, index, _, cx| {
                            if let Some(kind) = tabs.get(*index) {
                                view.select_tab(*kind, cx);
                            }
                        })),
                )
            })
            .children(self.port_conflict_panel(p, id, cx))
            .child(page)
    }

    /// Peringatan saat port database dipegang program lain: siapa pemegangnya, dan dua jalan keluar
    /// yang bisa diklik (hentikan program itu, atau pindah ke port bebas).
    fn port_conflict_panel(&self, p: Palette, id: EngineId, cx: &Context<Self>) -> Option<Div> {
        let conflict = self
            .port_conflict
            .as_ref()
            .filter(|conflict| conflict.id == id)?;
        if self.processes.contains_key(&id) {
            return None;
        }
        let owner = &conflict.owner;
        let (port, pid) = (conflict.port, owner.pid);
        let program = owner.name.clone();
        let engine = id.display_name();

        let actions = if self.confirm_free_port {
            row()
                .gap_2()
                .flex_wrap()
                .child(
                    Button::new("confirm-free-port")
                        .danger()
                        .small()
                        .label(t("Yes, stop it and start"))
                        .disabled(self.busy)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.submit(Command::FreePort { id, port, pid }, cx)
                        })),
                )
                .child(
                    Button::new("cancel-free-port")
                        .outline()
                        .small()
                        .label(t("Cancel"))
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.confirm_free_port = false;
                            cx.notify();
                        })),
                )
        } else {
            row()
                .gap_2()
                .flex_wrap()
                .child(
                    Button::new("free-port")
                        .primary()
                        .small()
                        .label(t("Stop that program"))
                        .disabled(self.busy)
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.confirm_free_port = true;
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("use-free-port")
                        .outline()
                        .small()
                        .label(t("Use a free port instead"))
                        .disabled(self.busy)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.submit(Command::UseFreePort(id), cx)
                        })),
                )
        };

        Some(
            column()
                .gap_2p5()
                .p_4()
                .rounded(px(10.))
                .border_1()
                .border_color(rgb(p.err_border))
                .bg(rgb(p.err_bg))
                .child(
                    row()
                        .gap_2()
                        .child(Icon::new(IconName::TriangleAlert).small().text_color(rgb(p.err_fg)))
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(14.))
                                .text_color(rgb(p.err_fg))
                                .child(tf!("Port {port} is used by another program", port = port)),
                        ),
                )
                .child(muted(
                    p,
                    tf!(
                        "{program} (PID {pid}) is using this port, so {name} cannot start.",
                        program = program,
                        pid = pid,
                        name = engine
                    ),
                ))
                .when_some(owner.path.as_ref(), |panel, path| {
                    panel.child(monospace(p, &path.display().to_string(), cx).text_size(px(11.5)))
                })
                .when(self.confirm_free_port, |panel| {
                    panel.child(muted(
                        p,
                        tf!(
                            "This closes {program} right away. Anything it has not saved can be lost. A database recovers by itself the next time it starts.",
                            program = program
                        ),
                    ))
                })
                .child(actions),
        )
    }

    /// Ringkasan sumber daya: CPU, RAM, uptime, dan pemakaian disk database ini.
    fn usage_panel(&self, p: Palette, id: EngineId, cx: &Context<Self>) -> Div {
        let process = self.processes.get(&id);
        let storage = self.storage.get(&id);
        let dash = || String::from("—");
        let cpu = process
            .and_then(|process| process.cpu_tenths)
            .map_or_else(dash, format_cpu);
        let ram = process
            .and_then(|process| process.memory)
            .map_or_else(dash, format_bytes);
        let count = process.map_or_else(dash, |process| process.processes.to_string());
        let uptime = process
            .and_then(|process| process.uptime_secs)
            .map_or_else(dash, format_duration);
        let data = storage.map_or_else(dash, |storage| format_size(storage.data_bytes));
        let binary = storage.map_or_else(dash, |storage| format_size(storage.binary_bytes));
        let read = process.map_or_else(dash, |process| format_rate(process.read_bps));
        let write = process.map_or_else(dash, |process| format_rate(process.write_bps));
        let running = process.is_some();

        column()
            .gap_3()
            .child(
                row()
                    .justify_between()
                    .items_end()
                    .child(heading(p, t("Resource usage"), 14.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(p.subtle))
                            .child(if running {
                                t("Updated every second")
                            } else {
                                t("Database is stopped, only disk size is available")
                            }),
                    ),
            )
            .child(
                panel(p)
                    .overflow_hidden()
                    .child(
                        row()
                            .child(metric_cell(p, "CPU", cpu, None, cx))
                            .child(metric_cell(p, t("MEMORY"), ram, None, cx))
                            .child(metric_cell(p, t("PROCESSES"), count, None, cx))
                            .child(metric_cell(p, "UPTIME", uptime, None, cx).border_r_0()),
                    )
                    .child(
                        row()
                            .border_t_1()
                            .border_color(rgb(p.border))
                            .child(metric_cell(p, t("DATA ON DISK"), data, None, cx))
                            .child(metric_cell(p, t("BINARY"), binary, None, cx))
                            .child(metric_cell(p, t("DISK READ"), read, None, cx))
                            .child(metric_cell(p, t("DISK WRITE"), write, None, cx).border_r_0()),
                    ),
            )
    }

    fn connection_panel(&self, p: Palette, database: &Database, cx: &Context<Self>) -> Div {
        let connection = database.connection.as_ref();
        let mut fields = vec![
            (
                "host",
                "Host",
                connection
                    .map(|info| info.host.to_string())
                    .unwrap_or_default(),
            ),
            (
                "port",
                "Port",
                database
                    .config
                    .as_ref()
                    .map(|config| config.port.to_string())
                    .unwrap_or_default(),
            ),
            (
                "username",
                "Username",
                connection
                    .and_then(|info| info.username.clone())
                    .unwrap_or_default(),
            ),
            (
                "password",
                "Password",
                connection
                    .and_then(|info| info.password.clone())
                    .unwrap_or_default(),
            ),
            (
                "uri",
                "Connection URI",
                connection
                    .map(|info| info.connection_string.clone())
                    .unwrap_or_default(),
            ),
        ];
        if let Some(jdbc) = connection.and_then(|info| info.jdbc_url.clone()) {
            fields.push(("jdbc", "JDBC URL", jdbc));
        }

        panel(p)
            .overflow_hidden()
            .when_some(database.connection_error.as_ref(), |panel, error| {
                panel.child(
                    div()
                        .px_4()
                        .py_3()
                        .border_b_1()
                        .border_color(rgb(p.border))
                        .text_color(rgb(p.err_fg))
                        .bg(rgb(p.err_bg))
                        .child(error.clone()),
                )
            })
            .children(
                fields
                    .into_iter()
                    .enumerate()
                    .map(|(index, (key, label, value))| {
                        row()
                            .gap_3()
                            .px_4()
                            .py_3()
                            .when(index > 0, |line| {
                                line.border_t_1().border_color(rgb(p.border))
                            })
                            .child(muted(p, label).w(px(124.)).flex_none())
                            .child(
                                if value.is_empty() {
                                    muted(
                                        p,
                                        if connection.is_some() {
                                            t("Not required")
                                        } else {
                                            t("Unavailable")
                                        },
                                    )
                                } else {
                                    monospace(p, &value, cx)
                                }
                                .flex_1()
                                .min_w(px(0.))
                                .truncate(),
                            )
                            .child(self.copy_button(
                                format!("copy-field-{key}"),
                                t("Copy"),
                                &value,
                                true,
                                cx,
                            ))
                    }),
            )
    }

    /// Editor berkas konfigurasi bawaan database (postgresql.conf, my.ini, dan sejenisnya).
    fn config_editor(&self, p: Palette, database: &Database, cx: &Context<Self>) -> Div {
        let id = database.id;
        let name = id.display_name();
        let doc = self.config_docs.get(&id);
        let editor = self.editors.get(&id);
        let running = self.processes.contains_key(&id);
        let dirty = self.config_dirty(id, cx);
        let loaded = doc.is_some_and(|doc| doc.error.is_none());
        let note = doc.and_then(|doc| doc.hint).map(|hint| t(hint).to_owned());

        panel(p)
            .overflow_hidden()
            .child(
                row()
                    .justify_between()
                    .items_center()
                    .gap_4()
                    .p_4()
                    .child(
                        column()
                            .flex_1()
                            .min_w(px(0.))
                            .gap_1()
                            .child(
                                row()
                                    .gap_2()
                                    .child(Icon::new(Glyph::FileCog).with_size(px(16.)))
                                    .child(heading(p, t("Configuration file"), 14.))
                                    .when(dirty, |title| {
                                        title.child(
                                            Tag::new()
                                                .small()
                                                .child(t("Unsaved changes")),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .font_family(cx.theme().mono_font_family.clone())
                                    .text_size(px(11.5))
                                    .text_color(rgb(p.subtle))
                                    .truncate()
                                    .child(
                                        doc.map(|doc| doc.path.clone())
                                            .unwrap_or_else(|| t("Loading…").to_owned()),
                                    ),
                            ),
                    )
                    .child(
                        row()
                            .gap_2()
                            .child(
                                Button::new("config-reveal")
                                    .outline()
                                    .small()
                                    .icon(Glyph::FolderOpen)
                                    .label(t("Open folder"))
                                    .disabled(!loaded)
                                    .on_click(cx.listener(move |view, _, _, _| {
                                        view.reveal_config(id)
                                    })),
                            )
                            .child(
                                Button::new("config-reset")
                                    .outline()
                                    .small()
                                    .icon(Glyph::Undo2)
                                    .label(t("Reset to default"))
                                    .disabled(self.busy || !loaded)
                                    .on_click(cx.listener(move |_, _, window, cx| {
                                        let view = cx.weak_entity();
                                        window.open_alert_dialog(cx, move |dialog, _, _| {
                                            let view = view.clone();
                                            dialog
                                                .confirm()
                                                .title(tf!(
                                                    "Reset {name} configuration?",
                                                    name = name
                                                ))
                                                .description(t(
                                                    "The file is replaced with the default configuration and your edits are lost.",
                                                ))
                                                .cancel_text(t("Cancel"))
                                                .ok_text(t("Reset to default"))
                                                .ok_variant(ButtonVariant::Danger)
                                                .on_ok(move |_, _, cx| {
                                                    let _ = view.update(cx, |view, cx| {
                                                        view.submit(Command::ResetConfig(id), cx)
                                                    });
                                                    true
                                                })
                                        });
                                    })),
                            )
                            .child(
                                Button::new("config-discard")
                                    .outline()
                                    .small()
                                    .icon(Glyph::RotateCcw)
                                    .label(t("Discard changes"))
                                    .disabled(!dirty)
                                    .on_click(cx.listener(move |view, _, window, cx| {
                                        view.discard_config(id, window, cx)
                                    })),
                            )
                            .child(
                                Button::new("config-save")
                                    .primary()
                                    .small()
                                    .icon(Glyph::Save)
                                    .label(t("Save"))
                                    .disabled(self.busy || !dirty)
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        view.save_config(id, cx)
                                    })),
                            ),
                    ),
            )
            .when_some(doc.and_then(|doc| doc.error.clone()), |panel, error| {
                panel.child(
                    div()
                        .px_4()
                        .py_3()
                        .border_t_1()
                        .border_color(rgb(p.border))
                        .bg(rgb(p.err_bg))
                        .text_color(rgb(p.err_fg))
                        .child(error),
                )
            })
            .when(loaded, |panel| {
                panel
                    .when_some(editor, |panel, editor| {
                        panel.child(
                            div()
                                .border_t_1()
                                .border_color(rgb(p.border))
                                .child(Editor::new(editor).h(px(460.)).bordered(false)),
                        )
                    })
                    .child(
                        column()
                            .gap_1()
                            .px_4()
                            .py_3()
                            .border_t_1()
                            .border_color(rgb(p.border))
                            .child(muted(
                                p,
                                if running {
                                    tf!(
                                        "Changes take effect the next time {name} starts.",
                                        name = name
                                    )
                                } else {
                                    t("Changes take effect when the database starts.").into()
                                },
                            ))
                            .when_some(note, |footer, note| footer.child(muted(p, note))),
                    )
            })
    }

    fn database_settings(&self, p: Palette, database: &Database, cx: &Context<Self>) -> Div {
        let id = database.id;
        let running = self.processes.contains_key(&id);
        let blocked = self.busy || !database.available || running;
        let auto = database
            .config
            .as_ref()
            .is_some_and(|config| config.auto_start);

        column()
            .gap_4()
            .child(self.config_section(p, database, cx))
            .child(
                panel(p)
                    .overflow_hidden()
                    .child(
                        row()
                            .justify_between()
                            .gap_4()
                            .p_4()
                            .child(
                                column()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .gap_1()
                                    .child(heading(p, "Port TCP", 14.))
                                    .child(muted(
                                        p,
                                        if running {
                                            tf!(
                                                "Stop {name} first to change the port.",
                                                name = id.display_name()
                                            )
                                        } else {
                                            t("Local port where the server listens for connections.")
                                                .into()
                                        },
                                    )),
                            )
                            .child(
                                row()
                                    .gap_2()
                                    .child(
                                        div()
                                            .w(px(120.))
                                            .font_family(cx.theme().mono_font_family.clone())
                                            .child(Input::new(&self.port).small().disabled(blocked)),
                                    )
                                    .child(
                                        Button::new("save-port")
                                            .primary()
                                            .small()
                                            .label(t("Save"))
                                            .disabled(blocked)
                                            .on_click(cx.listener(move |view, _, _, cx| {
                                                view.save_port(id, cx)
                                            })),
                                    ),
                            ),
                    )
                    .child(
                        row()
                            .justify_between()
                            .gap_4()
                            .p_4()
                            .border_t_1()
                            .border_color(rgb(p.border))
                            .child(
                                column()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .gap_1()
                                    .child(heading(p, "Auto-start", 14.))
                                    .child(muted(
                                        p,
                                        t("Start this database automatically when DB Run opens."),
                                    )),
                            )
                            .child(
                                Switch::new("auto-start")
                                    .checked(auto)
                                    .disabled(self.busy || !database.available)
                                    .on_change(cx.listener(move |view, checked, _, cx| {
                                        view.submit(Command::AutoStart(id, *checked), cx)
                                    })),
                            ),
                    ),
            )
            .child(
                panel(p).p_4().child(
                    row()
                        .justify_between()
                        .gap_4()
                        .child(
                            column()
                                .flex_1()
                                .min_w(px(0.))
                                .gap_1()
                                .child(heading(p, t("Reset local data"), 14.))
                                .child(muted(
                                    p,
                                    t("Permanently delete the local data directory for this instance."),
                                )),
                        )
                        .child(
                            Button::new("reset-data")
                                .danger()
                                .small()
                                .label(t("Delete data"))
                                .icon(IconName::Delete)
                                .disabled(blocked)
                                .on_click(cx.listener(move |_, _, window, cx| {
                                    let view = cx.weak_entity();
                                    window.open_alert_dialog(cx, move |dialog, _, _| {
                                        let view = view.clone();
                                        dialog
                                            .confirm()
                                            .title(tf!("Delete {name} data?", name = id.display_name()))
                                            .description(
                                                t("All local data for this database will be permanently deleted."),
                                            )
                                            .cancel_text(t("Cancel"))
                                            .ok_text(t("Delete data"))
                                            .ok_variant(ButtonVariant::Danger)
                                            .on_ok(move |_, _, cx| {
                                                let _ = view.update(cx, |view, cx| {
                                                    view.submit(Command::Reset(id), cx)
                                                });
                                                true
                                            })
                                    });
                                })),
                        ),
                ),
            )
    }

    fn log_panel(&self, p: Palette, id: EngineId, cx: &Context<Self>) -> Div {
        let process = self.processes.get(&id);
        let pid = process.map_or_else(|| "—".into(), |process| process.pid.to_string());
        let ram = process
            .and_then(|process| process.memory)
            .map_or_else(|| "—".into(), format_bytes);
        let cpu = process
            .and_then(|process| process.cpu_tenths)
            .map_or_else(|| "—".into(), format_cpu);
        let count = process.map_or_else(|| "—".into(), |process| process.processes.to_string());

        let samples = self.history.get(&id);
        let color = engine_color(id);
        let cpu_peak = samples.map_or(0, |s| s.iter().map(|x| x.cpu).max().unwrap_or(0));
        let memory_peak = samples.map_or(0, |s| s.iter().map(|x| x.memory).max().unwrap_or(0));
        let cpu_slots = fractions(samples, |sample| sample.cpu as f64, cpu_scale);
        let memory_slots = fractions(samples, |sample| sample.memory as f64, memory_scale);
        let cpu_top = cpu_scale(cpu_peak as f64) as u32 / 10;
        let memory_top = memory_scale(memory_peak as f64) as u64;

        column()
            .gap_4()
            .child(
                row()
                    .gap_4()
                    .items_start()
                    .child(history_chart(
                        p,
                        color,
                        "CPU",
                        cpu.clone(),
                        tf!(
                            "peak {peak} · scale {top}%",
                            peak = format_cpu(cpu_peak),
                            top = cpu_top
                        ),
                        &cpu_slots,
                        cx,
                    ))
                    .child(history_chart(
                        p,
                        color,
                        "MEMORI",
                        ram.clone(),
                        tf!(
                            "peak {peak} · scale {scale}",
                            peak = format_bytes(memory_peak),
                            scale = format_bytes(memory_top)
                        ),
                        &memory_slots,
                        cx,
                    )),
            )
            .child(
                panel(p)
                    .flex_row()
                    .overflow_hidden()
                    .child(metric_cell(p, "PROCESS ID", pid, None, cx))
                    .child(metric_cell(p, t("PROCESSES"), count, None, cx))
                    .child(metric_cell(p, "CPU", cpu, None, cx))
                    .child(metric_cell(p, t("MEMORY"), ram, None, cx).border_r_0()),
            )
            .child(self.log_viewer(p, id, cx))
    }

    fn lifecycle_button(&self, database: &Database, small: bool, cx: &Context<Self>) -> Button {
        self.lifecycle_button_as(
            database,
            small,
            format!("process-{}", database.id.as_str()),
            cx,
        )
    }

    /// Tombol Jalankan/Hentikan dengan ID elemen sendiri. Dua tombol yang tampil bersamaan tidak
    /// boleh berbagi ID (gpui menolak ID aksesibilitas ganda), mis. tombol di header dan di tab Data.
    fn lifecycle_button_as(
        &self,
        database: &Database,
        small: bool,
        element_id: impl Into<ElementId>,
        cx: &Context<Self>,
    ) -> Button {
        let id = database.id;
        let mut button = Button::new(element_id).disabled(self.busy || !database.available);
        if small {
            button = button.small();
        }
        if self.processes.contains_key(&id) {
            button
                .outline()
                .label(t("Stop"))
                .icon(Glyph::CircleStop)
                .on_click(cx.listener(move |view, _, _, cx| view.submit(Command::Stop(id), cx)))
        } else {
            button
                .primary()
                .label(t("Start"))
                .icon(IconName::Play)
                .on_click(cx.listener(move |view, _, _, cx| view.submit(Command::Start(id), cx)))
        }
    }

    fn copy_button(
        &self,
        id: impl Into<ElementId>,
        label: &'static str,
        value: &str,
        small: bool,
        cx: &Context<Self>,
    ) -> Button {
        let value = value.to_owned();
        let mut button = Button::new(id)
            .outline()
            .label(label)
            .icon(IconName::Copy)
            .disabled(self.closing || value.is_empty())
            .on_click(cx.listener(move |view, _, _, cx| view.copy(&value, cx)));
        if small {
            button = button.small();
        }
        button
    }

    fn feedback_bar(
        &self,
        p: Palette,
        feedback: &Result<String, String>,
        cx: &Context<Self>,
    ) -> Div {
        let (text, color, background, border, icon) = match feedback {
            Ok(text) => (text, p.info_fg, p.info_bg, p.info_border, IconName::Info),
            Err(text) => (
                text,
                p.err_fg,
                p.err_bg,
                p.err_border,
                IconName::TriangleAlert,
            ),
        };
        row()
            .w_full()
            .px_3p5()
            .py_2p5()
            .gap_2p5()
            .min_h(px(40.))
            .rounded(px(10.))
            .shadow_lg()
            .bg(rgb(background))
            .text_color(rgb(color))
            .border_1()
            .border_color(rgb(border))
            .text_size(px(12.))
            .child(Icon::new(icon).small().text_color(rgb(color)))
            .child(div().flex_1().min_w(px(0.)).child(text.clone()))
            .child(
                Button::new("dismiss-feedback")
                    .ghost()
                    .small()
                    .icon(IconName::Close)
                    .tooltip(t("Dismiss message"))
                    .disabled(self.closing)
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.feedback = None;
                        cx.notify();
                    })),
            )
    }
}

fn column() -> Div {
    div().flex().flex_col()
}

fn row() -> Div {
    div().flex().items_center()
}

fn panel(p: Palette) -> Div {
    column()
        .rounded(px(8.))
        .border_1()
        .border_color(rgb(p.border))
        .bg(rgb(p.surface))
}

/// Wadah tombol pilihan (tema, bahasa) yang bergabung dalam satu kapsul.
fn segmented(p: Palette) -> Div {
    row()
        .gap_1p5()
        .p_1()
        .rounded(px(6.))
        .bg(rgb(p.surface_subtle))
        .border_1()
        .border_color(rgb(p.border))
}

/// Ikon info yang bisa diklik; penjelasannya terbuka di bawah judul sampai diklik lagi.
pub(super) struct Tip {
    button: Button,
    /// Terisi hanya saat penjelasan sedang terbuka.
    open_text: Option<&'static str>,
}

impl Tip {
    fn split(tip: Option<Tip>) -> (Option<Button>, Option<&'static str>) {
        match tip {
            Some(tip) => (Some(tip.button), tip.open_text),
            None => (None, None),
        }
    }
}

/// Kotak penjelasan yang muncul setelah ikon info diklik.
fn tip_box(p: Palette, text: &'static str) -> Div {
    div()
        .px_3()
        .py_2()
        .rounded(px(6.))
        .border_1()
        .border_color(rgb(p.border))
        .bg(rgb(p.surface_subtle))
        .text_size(px(12.5))
        .text_color(rgb(p.muted))
        .child(text)
}

impl Desktop {
    /// Ikon info untuk `label`; kliknya membuka atau menutup penjelasan `text`.
    pub(super) fn tip(&self, label: &'static str, text: &'static str, cx: &Context<Self>) -> Tip {
        let open = self.open_tips.contains(label);
        let button = Button::new(format!("tip-{label}"))
            .xsmall()
            .icon(Glyph::Info)
            .when(open, |button| button.outline())
            .when(!open, |button| button.ghost())
            .on_click(cx.listener(move |view, _, _, cx| {
                if !view.open_tips.remove(label) {
                    view.open_tips.insert(label);
                }
                cx.notify();
            }));
        Tip {
            button,
            open_text: open.then_some(text),
        }
    }
}

/// Satu baris pengaturan: judul dan keterangan di kiri, kontrol di kanan.
fn setting_row(
    p: Palette,
    label: &'static str,
    description: impl Into<gpui_kit::SharedString>,
    control: impl IntoElement,
    tip: Option<Tip>,
    first: bool,
) -> Div {
    let (button, open_text) = Tip::split(tip);
    row()
        .justify_between()
        .gap_4()
        .p_4()
        .when(!first, |row| row.border_t_1().border_color(rgb(p.border)))
        .child(
            column()
                .flex_1()
                .min_w(px(0.))
                .gap_1()
                .child(
                    row()
                        .gap_1()
                        .child(heading(p, label, 14.))
                        .when_some(button, |row, button| row.child(button)),
                )
                .child(muted(p, description))
                .when_some(open_text, |column, text| {
                    column.child(div().mt_1().child(tip_box(p, text)))
                }),
        )
        .child(div().flex_none().child(control))
}

/// Kelompok pengaturan: label kecil di atas, panel berisi baris-baris di bawahnya.
fn settings_group(p: Palette, label: &'static str, tip: Option<Tip>, body: Div) -> Div {
    let (button, open_text) = Tip::split(tip);
    column()
        .gap_2()
        .child(
            row()
                .gap_1()
                .child(section_label(p, label))
                .when_some(button, |row, button| row.child(button)),
        )
        .when_some(open_text, |column, text| column.child(tip_box(p, text)))
        .child(panel(p).overflow_hidden().child(body))
}

fn title(p: Palette, text: &'static str) -> Div {
    heading(p, text, 21.)
}

fn heading(p: Palette, text: &'static str, size: f32) -> Div {
    div()
        .text_size(px(size))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(p.ink))
        .child(text)
}

fn section_label(p: Palette, text: &'static str) -> Div {
    div()
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(p.subtle))
        .child(text)
}

fn muted(p: Palette, text: impl Into<gpui_kit::SharedString>) -> Div {
    div()
        .text_size(px(13.))
        .text_color(rgb(p.muted))
        .child(text.into())
}

fn monospace(p: Palette, text: &str, cx: &App) -> Div {
    div()
        .font_family(cx.theme().mono_font_family.clone())
        .text_size(px(12.5))
        .text_color(rgb(p.ink))
        .child(text.to_owned())
}

fn code_box(p: Palette, text: &str, cx: &App) -> Div {
    div()
        .px_2p5()
        .py_1p5()
        .rounded(px(6.))
        .bg(rgb(p.code_bg))
        .border_1()
        .border_color(rgb(p.code_border))
        .font_family(cx.theme().mono_font_family.clone())
        .text_size(px(12.))
        .text_color(rgb(p.ink))
        .child(text.to_owned())
}

/// Logo resmi tiap database (satu warna, diberi warna lewat `text_color`).
fn engine_logo(id: EngineId) -> Icon {
    Icon::empty().path(match id {
        EngineId::Qdrant => "brand/qdrant.svg",
        EngineId::Postgres => "brand/postgresql.svg",
        EngineId::MariaDb => "brand/mariadb.svg",
        EngineId::MongoDb => "brand/mongodb.svg",
        EngineId::MySql => "brand/mysql.svg",
        EngineId::Redis => "brand/redis.svg",
        EngineId::Elasticsearch => "brand/elasticsearch.svg",
        EngineId::ClickHouse => "brand/clickhouse.svg",
        EngineId::Dolt => "brand/database.svg",
        EngineId::Dragonfly => "brand/database.svg",
        EngineId::H2 => "brand/h2.svg",
        EngineId::Hsqldb => "brand/database.svg",
        EngineId::InfluxDb => "brand/influxdb.svg",
        EngineId::Meilisearch => "brand/meilisearch.svg",
        EngineId::Nats => "brand/nats.svg",
        EngineId::Neo4j => "brand/neo4j.svg",
        EngineId::Rqlite => "brand/database.svg",
        EngineId::SurrealDb => "brand/surrealdb.svg",
        EngineId::Typesense => "brand/database.svg",
        EngineId::VictoriaMetrics => "brand/victoriametrics.svg",
        EngineId::Weaviate => "brand/database.svg",
    })
}

fn engine_color(id: EngineId) -> u32 {
    match id {
        EngineId::Qdrant => 0xb83280,
        EngineId::Postgres => 0x336791,
        EngineId::MariaDb => 0x0f8b8d,
        EngineId::MongoDb => 0x3f9142,
        EngineId::MySql => 0x4479a1,
        EngineId::Redis => 0xd8382c,
        EngineId::Elasticsearch => 0x0b64dd,
        EngineId::ClickHouse => 0xc99a00,
        EngineId::Dolt => 0x1a9e87,
        EngineId::Dragonfly => 0x6c3fc5,
        EngineId::H2 => 0x09476b,
        EngineId::Hsqldb => 0x2f6fa8,
        EngineId::InfluxDb => 0x22adf6,
        EngineId::Meilisearch => 0xff5caa,
        EngineId::Nats => 0x27aae1,
        EngineId::Neo4j => 0x4581c3,
        EngineId::Rqlite => 0x2c7a9b,
        EngineId::SurrealDb => 0xff00a0,
        EngineId::Typesense => 0xd62f6b,
        EngineId::VictoriaMetrics => 0x621773,
        EngineId::Weaviate => 0x4aa35a,
    }
}

/// Ubin berwarna solid sebagai identitas engine.
fn engine_tile(id: EngineId, size: f32) -> Div {
    row()
        .justify_center()
        .flex_none()
        .size(px(size))
        .rounded(px(size * 0.3))
        .bg(rgb(engine_color(id)))
        .child(
            engine_logo(id)
                .with_size(px(size * 0.56))
                .text_color(rgb(0xffffff)),
        )
}

fn nav_row(p: Palette, id: impl Into<ElementId>, active: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap_2p5()
        .h(px(38.))
        .px_2p5()
        .rounded(px(9.))
        .cursor_pointer()
        .text_size(px(13.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgb(if active {
            p.sidebar_active_fg
        } else {
            p.sidebar_fg
        }))
        .when(active, |row| row.bg(rgb(p.sidebar_active)))
        .hover(move |style| {
            style
                .bg(rgb(p.sidebar_active))
                .text_color(rgb(p.sidebar_active_fg))
        })
}

fn stat_chip(p: Palette, color: u32, text: String) -> Div {
    row()
        .gap_2()
        .px_3()
        .py_1p5()
        .rounded_full()
        .border_1()
        .border_color(rgb(p.border))
        .bg(rgb(p.surface))
        .text_size(px(12.))
        .text_color(rgb(p.muted))
        .child(dot(color))
        .child(text)
}

fn format_bytes(bytes: u64) -> String {
    let mib = bytes as f64 / 1_048_576.0;
    if mib >= 1024.0 {
        format!("{:.2} GiB", mib / 1024.0)
    } else if mib >= 100.0 {
        format!("{mib:.0} MiB")
    } else {
        format!("{mib:.1} MiB")
    }
}

/// Batas atas sumbu CPU (dalam persen x10): naik bertahap agar grafik tidak lonjak-lonjak.
fn cpu_scale(peak: f64) -> f64 {
    [50.0, 100.0, 250.0, 500.0, 1000.0]
        .into_iter()
        .find(|step| *step >= peak)
        .unwrap_or(1000.0)
}

/// Batas atas sumbu RAM (byte): kelipatan dua mulai 64 MiB.
fn memory_scale(peak: f64) -> f64 {
    let mut limit = 64.0 * 1_048_576.0;
    while limit < peak * 1.05 {
        limit *= 2.0;
    }
    limit
}

/// Ubah sampel menjadi 0..1 untuk seluruh slot grafik; slot kosong di kiri berisi `None`.
fn fractions(
    samples: Option<&VecDeque<Sample>>,
    value: impl Fn(&Sample) -> f64,
    scale: fn(f64) -> f64,
) -> Vec<Option<f32>> {
    let values = samples
        .map(|samples| samples.iter().map(&value).collect::<Vec<_>>())
        .unwrap_or_default();
    let top = scale(values.iter().copied().fold(0.0, f64::max));
    let mut slots = vec![None; HISTORY_LEN.saturating_sub(values.len())];
    slots.extend(
        values
            .iter()
            .map(|v| Some((*v / top).clamp(0.0, 1.0) as f32)),
    );
    slots
}

/// Deretan batang riwayat; batang terbaru ada di kanan.
fn bars(p: Palette, color: u32, height: gpui_kit::Pixels, slots: &[Option<f32>]) -> Div {
    row()
        .h(height)
        .w_full()
        .items_end()
        .children(slots.iter().map(|slot| {
            let cell = div().flex_1().h_full().flex().items_end();
            match slot {
                Some(fraction) => cell.child(
                    div()
                        .w_full()
                        .h(gpui_kit::relative(fraction.max(0.03)))
                        .rounded_t(px(1.))
                        .bg(rgb(color)),
                ),
                None => cell.child(div().w_full().h(px(1.)).bg(rgb(p.border))),
            }
        }))
}

fn history_chart(
    p: Palette,
    color: u32,
    label: &'static str,
    now: String,
    detail: String,
    slots: &[Option<f32>],
    cx: &App,
) -> Div {
    let mono = cx.theme().mono_font_family.clone();
    panel(p)
        .flex_1()
        .min_w(px(0.))
        .p_4()
        .gap_3()
        .child(
            row()
                .justify_between()
                .items_end()
                .child(
                    column().gap_0p5().child(section_label(p, label)).child(
                        div()
                            .font_family(mono.clone())
                            .text_size(px(22.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.ink))
                            .child(now),
                    ),
                )
                .child(
                    div()
                        .font_family(mono)
                        .text_size(px(11.))
                        .text_color(rgb(p.subtle))
                        .child(detail),
                ),
        )
        .child(
            div()
                .relative()
                .h(px(110.))
                .w_full()
                .child(
                    column()
                        .absolute()
                        .size_full()
                        .justify_between()
                        .children((0..3).map(|_| div().h(px(1.)).w_full().bg(rgb(p.border)))),
                )
                .child(
                    div()
                        .absolute()
                        .size_full()
                        .child(bars(p, color, px(110.), slots)),
                ),
        )
        .child(
            row()
                .justify_between()
                .text_size(px(11.))
                .text_color(rgb(p.subtle))
                .child(t("3 minutes ago"))
                .child(t("now")),
        )
}

/// Ukuran umum dari byte sampai GiB.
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
    } else if value >= 100.0 {
        format!("{value:.0} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

fn format_rate(bytes_per_second: u64) -> String {
    format!("{}/s", format_size(bytes_per_second))
}

fn format_duration(seconds: u64) -> String {
    let (days, hours, minutes) = (seconds / 86_400, seconds / 3_600 % 24, seconds / 60 % 60);
    if days > 0 {
        tf!("{days} d {hours} h", days = days, hours = hours)
    } else if hours > 0 {
        tf!("{hours} h {minutes} min", hours = hours, minutes = minutes)
    } else if minutes > 0 {
        tf!(
            "{minutes} min {secs} s",
            minutes = minutes,
            secs = seconds % 60
        )
    } else {
        tf!("{seconds} s", seconds = seconds)
    }
}

fn format_cpu(tenths: u32) -> String {
    format!("{:.1}%", tenths as f64 / 10.0)
}

/// Ringkasan pemakaian CPU dan RAM di kartu database yang sedang aktif.
fn usage_strip(
    p: Palette,
    color: u32,
    process: &Process,
    samples: Option<&VecDeque<Sample>>,
    cx: &App,
) -> Div {
    let mono = cx.theme().mono_font_family.clone();
    let cpu = process.cpu_tenths.unwrap_or(0);
    let cell = |label: &'static str, value: String| {
        column()
            .flex_1()
            .min_w(px(0.))
            .gap_0p5()
            .child(section_label(p, label))
            .child(
                div()
                    .font_family(mono.clone())
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(p.ink))
                    .child(value),
            )
    };
    column()
        .gap_2()
        .px_3()
        .py_2p5()
        .rounded(px(8.))
        .bg(rgb(p.surface_subtle))
        .border_1()
        .border_color(rgb(p.border))
        .child(
            row()
                .gap_3()
                .child(cell("CPU", format_cpu(cpu)))
                .child(cell(
                    "RAM",
                    process.memory.map_or_else(|| "—".into(), format_bytes),
                )),
        )
        .child(bars(
            p,
            color,
            px(26.),
            &fractions(samples, |sample| sample.cpu as f64, cpu_scale),
        ))
}

fn code_chip(p: Palette, text: String, cx: &App) -> Div {
    div()
        .px_1p5()
        .py_0p5()
        .rounded(px(5.))
        .bg(rgb(p.code_bg))
        .border_1()
        .border_color(rgb(p.code_border))
        .font_family(cx.theme().mono_font_family.clone())
        .text_size(px(11.))
        .text_color(rgb(p.muted))
        .child(text)
}

fn dot(color: u32) -> Div {
    div().size(px(6.)).flex_none().rounded_full().bg(rgb(color))
}

fn status_tag(p: Palette, running: bool) -> Tag {
    let (text, bg, fg, border, dot_color) = if running {
        (
            t("Running"),
            p.status_ok_bg,
            p.status_ok_fg,
            p.status_ok_border,
            p.status_ok_dot,
        )
    } else {
        (
            t("Stopped"),
            p.status_off_bg,
            p.status_off_fg,
            p.status_off_border,
            p.status_off_dot,
        )
    };
    Tag::custom(rgb(bg).into(), rgb(fg).into(), rgb(border).into())
        .rounded_full()
        .small()
        .child(row().gap_1p5().child(dot(dot_color)).child(text))
}

fn card_row(cards: impl Iterator<Item = impl IntoElement>, count: usize, columns: usize) -> Div {
    div()
        .flex()
        .gap_3()
        .children(cards.map(|card| column().flex_1().min_w(px(0.)).child(card)))
        .when(count < columns, |line| line.child(div().flex_1()))
}

fn description(id: EngineId) -> &'static str {
    match id {
        EngineId::Qdrant => "Vector database for semantic search and AI embeddings.",
        EngineId::Postgres => "Production-grade relational SQL database for web applications.",
        EngineId::MariaDb => "SQL database compatible with the MySQL protocol and tooling.",
        EngineId::MongoDb => "BSON-based NoSQL document store with a flexible schema.",
        EngineId::MySql => "The most widely used open-source relational SQL database.",
        EngineId::Redis => "In-memory key-value store for caching, sessions, and message queues.",
        EngineId::Elasticsearch => "Search and analytics engine for full-text search and logs.",
        EngineId::ClickHouse => {
            "Column-oriented analytics database for fast queries over large datasets."
        }
        EngineId::Dolt => "MySQL-compatible SQL database with Git-style version control for data.",
        EngineId::Dragonfly => "Fast Redis-compatible in-memory data store.",
        EngineId::H2 => "Lightweight Java SQL database with a TCP server.",
        EngineId::Hsqldb => "Small, standards-compliant Java SQL database (HyperSQL).",
        EngineId::InfluxDb => "Time series database for metrics, events, and sensor data.",
        EngineId::Meilisearch => "Fast, typo-tolerant search engine with a simple REST API.",
        EngineId::Nats => "Lightweight messaging system with persistent streams (JetStream).",
        EngineId::Neo4j => "Graph database queried with Cypher for connected data.",
        EngineId::Rqlite => "Lightweight distributed SQLite database with an HTTP API.",
        EngineId::SurrealDb => "Multi-model database for documents, graphs, and relational data.",
        EngineId::Typesense => "Typo-tolerant search engine with an instant-search API.",
        EngineId::VictoriaMetrics => {
            "Time series database and monitoring store compatible with Prometheus."
        }
        EngineId::Weaviate => "Vector database for semantic search and AI applications.",
    }
}

fn engine_kind(id: EngineId) -> &'static str {
    match id {
        EngineId::Qdrant => "vector · http/grpc",
        EngineId::Postgres => "sql · relational",
        EngineId::MariaDb => "sql · mysql-compat",
        EngineId::MongoDb => "document · nosql",
        EngineId::MySql => "sql · relational",
        EngineId::Redis => "in-memory · kv",
        EngineId::Elasticsearch => "search · json/http",
        EngineId::ClickHouse => "analytics · columnar",
        EngineId::Dolt => "sql · mysql-compat · versioned",
        EngineId::Dragonfly => "in-memory · redis-compat",
        EngineId::H2 => "sql · java",
        EngineId::Hsqldb => "sql · java",
        EngineId::InfluxDb => "time series · http",
        EngineId::Meilisearch => "search · rest",
        EngineId::Nats => "messaging · streams",
        EngineId::Neo4j => "graph · cypher",
        EngineId::Rqlite => "sql · sqlite",
        EngineId::SurrealDb => "multi-model",
        EngineId::Typesense => "search · rest",
        EngineId::VictoriaMetrics => "time series · prometheus",
        EngineId::Weaviate => "vector · rest/grpc",
    }
}

fn channel_tag(p: Palette, channel: Channel) -> Option<Tag> {
    let (text, bg, fg, border) = match channel {
        Channel::Stable => return None,
        Channel::Lts => ("LTS", p.info_bg, p.info_fg, p.info_border),
        Channel::Candidate => ("RC", p.err_bg, p.err_fg, p.err_border),
    };
    Some(
        Tag::custom(rgb(bg).into(), rgb(fg).into(), rgb(border).into())
            .small()
            .child(text),
    )
}

fn size_label(mib: u32) -> String {
    if mib >= 1024 {
        format!("~{:.1} GiB", mib as f64 / 1024.0)
    } else {
        format!("~{mib} MiB")
    }
}

fn data_note(id: EngineId) -> &'static str {
    match id {
        EngineId::Postgres
        | EngineId::Redis
        | EngineId::Elasticsearch
        | EngineId::Dolt
        | EngineId::Dragonfly
        | EngineId::Hsqldb
        | EngineId::InfluxDb
        | EngineId::Nats
        | EngineId::Neo4j
        | EngineId::Rqlite
        | EngineId::SurrealDb
        | EngineId::Typesense
        | EngineId::VictoriaMetrics => {
            "Data is stored separately per major version. Versions within one major share data, \
             so installing another major never mixes with or opens data that is in use."
        }
        EngineId::Qdrant
        | EngineId::MariaDb
        | EngineId::MongoDb
        | EngineId::MySql
        | EngineId::ClickHouse
        | EngineId::H2
        | EngineId::Meilisearch
        | EngineId::Weaviate => {
            "Data is stored separately per series (major.minor). Versions within one series share data, \
             so installing another series never mixes with or opens data that is in use."
        }
    }
}

fn install_progress(p: Palette, id: EngineId, step: InstallProgress, cx: &App) -> Div {
    let (text, value, loading) = match step {
        InstallProgress::Downloading {
            received_bytes,
            total_bytes,
        } => {
            let received = received_bytes as f64 / 1_048_576.0;
            match total_bytes.filter(|bytes| *bytes > 0) {
                Some(total) => (
                    tf!(
                        "Downloading · {received} / {total} MiB",
                        received = format!("{received:.1}"),
                        total = format!("{:.1}", total as f64 / 1_048_576.0)
                    ),
                    100. * received_bytes as f32 / total as f32,
                    false,
                ),
                None => (
                    tf!(
                        "Downloading · {received} MiB",
                        received = format!("{received:.1}")
                    ),
                    0.,
                    true,
                ),
            }
        }
        InstallProgress::Preparing => (t("Preparing binary…").into(), 0., true),
        InstallProgress::Ready => (t("Ready to use").into(), 100., false),
    };
    column()
        .gap_1p5()
        .child(
            div()
                .font_family(cx.theme().mono_font_family.clone())
                .text_size(px(11.))
                .text_color(rgb(p.muted))
                .child(text),
        )
        .child(
            Progress::new(format!("progress-{}", id.as_str()))
                .small()
                .value(value)
                .loading(loading)
                .color(rgb(engine_color(id)))
                .accessibility_label(t("Installation progress")),
        )
}

fn metric_cell(
    p: Palette,
    label: &'static str,
    value: String,
    indicator: Option<u32>,
    cx: &App,
) -> Div {
    column()
        .flex_1()
        .min_w(px(0.))
        .px_4()
        .py_3p5()
        .gap_1()
        .border_r_1()
        .border_color(rgb(p.border))
        .child(
            row()
                .gap_1p5()
                .when_some(indicator, |r, color| r.child(dot(color)))
                .child(section_label(p, label)),
        )
        .child(
            div()
                .font_family(cx.theme().mono_font_family.clone())
                .text_size(px(22.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.ink))
                .child(value),
        )
}

fn language_flag(language: Language, width: f32) -> gpui_kit::Img {
    img(match language {
        Language::En => "brand/flag-gb.png",
        Language::Id => "brand/flag-id.png",
    })
    .w(px(width))
    .h(px(width * 2.0 / 3.0))
    .flex_none()
}

/// Satu pilihan bahasa dengan benderanya, dipakai di Pengaturan.
fn language_option(p: Palette, language: Language, active: bool) -> Stateful<Div> {
    div()
        .id(format!("language-{}", language.code()))
        .flex()
        .items_center()
        .gap_2()
        .h(px(30.))
        .px_3()
        .rounded(px(5.))
        .cursor_pointer()
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgb(if active { p.accent_fg } else { p.muted }))
        .when(active, |option| option.bg(rgb(p.accent)))
        .when(!active, |option| {
            option.hover(move |style| style.bg(rgb(p.border)).text_color(rgb(p.ink)))
        })
        .child(language_flag(language, 21.))
        .child(language.native_name())
}

fn theme_option_button(
    id: &'static str,
    label: &'static str,
    icon: IconName,
    active: bool,
    p: Palette,
    _cx: &Context<Desktop>,
) -> Button {
    let mut btn = Button::new(id).small().icon(icon).label(label);
    if active {
        btn = btn.primary();
    } else {
        btn = btn.ghost().text_color(rgb(p.muted));
    }
    btn
}
