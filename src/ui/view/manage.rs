//! Sub-tab Kelola di tab Data: database, kata sandi, dan ekstensi, ditata padat.

use dbrun::{core::config::EngineId, engines::password_problem, i18n::t, tf};
use gpui_kit::{
    Context, Div, InteractiveElement as _, ParentElement as _, SharedString, Styled as _, Window,
    assets::IconName as Glyph,
    component::{
        Disableable as _, IconName, Sizable as _, WindowExt as _,
        button::{Button, ButtonVariant, ButtonVariants as _},
        input::Input,
        scroll::ScrollableElement as _,
        switch::Switch,
        tag::Tag,
    },
    div,
    prelude::FluentBuilder as _,
    px, rgb,
};

use super::{Palette, column, format_size, heading, monospace, muted, row};
use crate::ui::{
    Desktop, ExtensionsView,
    worker::{Command, Database},
};

/// Panjang kata sandi acak yang dibuat tombol "Generate password".
const GENERATED_LENGTH: usize = 24;
const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";

/// Kata sandi acak dari `ALPHABET` dengan rejection sampling agar tidak bias.
fn generate_password() -> Option<String> {
    let limit = 256 - 256 % ALPHABET.len();
    let mut password = String::with_capacity(GENERATED_LENGTH);
    let mut bytes = [0u8; 64];
    while password.len() < GENERATED_LENGTH {
        getrandom::fill(&mut bytes).ok()?;
        for byte in bytes {
            if password.len() == GENERATED_LENGTH {
                break;
            }
            if (byte as usize) < limit {
                password.push(ALPHABET[byte as usize % ALPHABET.len()] as char);
            }
        }
    }
    Some(password)
}

fn error_banner(p: Palette, text: impl Into<SharedString>) -> Div {
    div()
        .px_3()
        .py_2()
        .border_t_1()
        .border_color(rgb(p.border))
        .bg(rgb(p.err_bg))
        .text_color(rgb(p.err_fg))
        .child(text.into())
}

fn notice(p: Palette, text: impl Into<SharedString>) -> Div {
    muted(p, text)
        .text_size(px(12.))
        .px_3()
        .py_2()
        .border_t_1()
        .border_color(rgb(p.border))
}

/// Satu bagian Kelola di panel kiri: rata, dipisah garis dari bagian di atasnya.
fn block(p: Palette) -> Div {
    column().border_t_1().border_color(rgb(p.border))
}

impl Desktop {
    /// Isi mode Kelola di panel kiri tab Data: database, kata sandi, lalu ekstensi. Bergulir
    /// sendiri supaya tinggi panel tetap.
    pub(super) fn manage_panel(&self, p: Palette, database: &Database, cx: &Context<Self>) -> Div {
        let admin = database
            .capabilities
            .map(|caps| caps.admin)
            .unwrap_or_default();
        let running = self.processes.contains_key(&database.id);

        let content = column()
            .when(admin.databases, |page| {
                page.child(self.databases_section(p, database.id, running, cx))
            })
            .when(admin.password, |page| {
                page.child(self.password_section(p, database, running, cx))
            })
            .when(admin.extensions, |page| {
                page.child(self.extensions_section(p, database.id, running, cx))
            });
        div().relative().flex_1().min_h(px(0.)).child(
            div()
                .id("manage-scroll")
                .absolute()
                .size_full()
                .overflow_y_scrollbar()
                .child(content),
        )
    }

    /// Judul bagian dengan tombol/keterangan di kanan, satu baris.
    fn section_title(&self, p: Palette, title: &'static str) -> Div {
        row().flex_1().min_w(px(0.)).child(heading(p, title, 13.))
    }

    fn databases_section(
        &self,
        p: Palette,
        id: EngineId,
        running: bool,
        cx: &Context<Self>,
    ) -> Div {
        let name = id.display_name();
        let header = row()
            .justify_between()
            .gap_3()
            .px_3()
            .py_1p5()
            .child(self.section_title(p, t("Databases")))
            .when(running, |header| {
                header.child(
                    Button::new("refresh-databases")
                        .ghost()
                        .small()
                        .icon(Glyph::RefreshCw)
                        .tooltip(t("Refresh"))
                        .on_click(cx.listener(move |view, _, _, _| {
                            let _ = view.commands.send(Command::ListDatabases(id));
                        })),
                )
            });

        let mut section = block(p).child(header);
        if !running {
            return section.child(notice(
                p,
                tf!("Start {name} to manage its databases.", name = name),
            ));
        }

        section = match self.databases.get(&id) {
            None => section.child(notice(p, t("Loading…"))),
            Some(Err(error)) => section.child(error_banner(p, error.clone())),
            Some(Ok(list)) => section.children(list.iter().map(|entry| {
                let database = entry.name.clone();
                let blocked = self.busy || entry.system;
                row()
                    .gap_2()
                    .px_3()
                    .py_1()
                    .border_t_1()
                    .border_color(rgb(p.border))
                    .child(
                        monospace(p, &entry.name, cx)
                            .flex_1()
                            .min_w(px(0.))
                            .truncate(),
                    )
                    .when(entry.system, |line| {
                        line.child(Tag::new().small().child(t("System")))
                    })
                    .when_some(entry.size_bytes, |line, bytes| {
                        line.child(
                            muted(p, format_size(bytes))
                                .text_size(px(12.))
                                .flex_none(),
                        )
                    })
                    .child(
                        Button::new(SharedString::from(format!("drop-database-{database}")))
                            .ghost()
                            .small()
                            .icon(IconName::Delete)
                            .tooltip(t("Delete database"))
                            .disabled(blocked)
                            .on_click(cx.listener(move |_, _, window, cx| {
                                let view = cx.weak_entity();
                                let database = database.clone();
                                window.open_alert_dialog(cx, move |dialog, _, _| {
                                    let view = view.clone();
                                    let target = database.clone();
                                    dialog
                                        .confirm()
                                        .title(tf!("Delete database {name}?", name = database))
                                        .description(t(
                                            "The database and all of its data will be permanently deleted.",
                                        ))
                                        .cancel_text(t("Cancel"))
                                        .ok_text(t("Delete database"))
                                        .ok_variant(ButtonVariant::Danger)
                                        .on_ok(move |_, _, cx| {
                                            let target = target.clone();
                                            let _ = view.update(cx, |view, cx| {
                                                view.submit(Command::DropDatabase(id, target), cx)
                                            });
                                            true
                                        })
                                });
                            })),
                    )
            })),
        };

        section.child(
            row()
                .gap_2()
                .px_3()
                .py_2()
                .border_t_1()
                .border_color(rgb(p.border))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .child(Input::new(&self.new_database).small().disabled(self.busy)),
                )
                .child(
                    Button::new("create-database")
                        .primary()
                        .small()
                        .icon(IconName::Plus)
                        .tooltip(t("Create database"))
                        .disabled(self.busy)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            let text = view.new_database.read(cx).value().trim().to_owned();
                            if text.is_empty() {
                                view.feedback = Some(Err(t("Invalid database name").into()));
                                cx.notify();
                            } else if !text
                                .chars()
                                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
                            {
                                view.feedback = Some(Err(t(
                                    "Use only letters, digits, _ and - in the database name",
                                )
                                .into()));
                                cx.notify();
                            } else {
                                view.submit(Command::CreateDatabase(id, text), cx);
                            }
                        })),
                ),
        )
    }

    fn password_section(
        &self,
        p: Palette,
        database: &Database,
        running: bool,
        cx: &Context<Self>,
    ) -> Div {
        let id = database.id;
        let name = id.display_name();
        let needs_running = id != EngineId::Redis;
        let user = database
            .connection
            .as_ref()
            .and_then(|connection| connection.username.clone())
            .filter(|user| !user.is_empty());
        let description = match &user {
            Some(user) => tf!("Set a new password for the {user} account.", user = user),
            None => tf!("Set a new password for {name}.", name = name),
        };
        let blocked = self.busy || (needs_running && !running);

        block(p)
            .child(
                column()
                    .gap_0p5()
                    .px_3()
                    .py_1p5()
                    .child(heading(p, t("Password"), 13.))
                    .child(muted(p, description).text_size(px(12.))),
            )
            .when(needs_running && !running, |panel| {
                panel.child(notice(
                    p,
                    tf!("Start {name} to change its password.", name = name),
                ))
            })
            .when(id == EngineId::Redis, |panel| {
                panel.child(notice(
                    p,
                    t("Redis applies the change right away when it is running and saves it in its configuration file."),
                ))
            })
            .child(
                column()
                    .gap_1p5()
                    .px_3()
                    .py_2()
                    .border_t_1()
                    .border_color(rgb(p.border))
                    .child(
                        div().child(Input::new(&self.new_password).small().disabled(blocked)),
                    )
                    .child(
                        row()
                            .gap_2()
                            .child(
                                Button::new("generate-password")
                                    .outline()
                                    .small()
                                    .icon(Glyph::KeyRound)
                                    .tooltip(t("Generate password"))
                                    .disabled(blocked)
                                    .on_click(cx.listener(move |view, _, window, cx| {
                                        view.fill_generated_password(window, cx)
                                    })),
                            )
                            .child(
                                div().flex_1().min_w(px(0.)).child(
                                    Button::new("change-password")
                                        .primary()
                                        .small()
                                        .w_full()
                                        .label(t("Change password"))
                                        .disabled(blocked)
                                        .on_click(cx.listener(move |view, _, _, cx| {
                                            let text =
                                                view.new_password.read(cx).value().to_string();
                                            if let Some(problem) = password_problem(&text) {
                                                view.feedback = Some(Err(problem.into()));
                                                cx.notify();
                                            } else {
                                                view.submit(Command::SetPassword(id, text), cx);
                                            }
                                        })),
                                ),
                            ),
                    )
                    .child(muted(p, t("Use 6–64 letters, digits or . _ ~ -.")).text_size(px(12.))),
            )
    }

    fn fill_generated_password(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match generate_password() {
            Some(password) => {
                self.new_password
                    .update(cx, |state, cx| state.set_value(password, window, cx));
            }
            None => {
                self.feedback = Some(Err(t("Could not generate a random password.").into()));
                cx.notify();
            }
        }
    }

    fn extensions_section(
        &self,
        p: Palette,
        id: EngineId,
        running: bool,
        cx: &Context<Self>,
    ) -> Div {
        let header = row()
            .px_3()
            .py_1p5()
            .child(self.section_title(p, t("Extensions")));
        let section = block(p).child(header);
        if !running {
            return section.child(notice(
                p,
                tf!(
                    "Start {name} to manage its extensions.",
                    name = id.display_name()
                ),
            ));
        }

        let selected = self
            .extensions
            .get(&id)
            .map_or("postgres", |view| view.database.as_str())
            .to_owned();
        let mut names: Vec<String> = match self.databases.get(&id) {
            Some(Ok(list)) => list.iter().map(|entry| entry.name.clone()).collect(),
            _ => Vec::new(),
        };
        if !names.contains(&selected) {
            names.push(selected.clone());
        }
        if names.is_empty() {
            names.push("postgres".to_owned());
        }

        let picker = row()
            .flex_wrap()
            .gap_2()
            .px_3()
            .pb_2()
            .children(names.into_iter().map(|name| {
                let current = name == selected;
                Button::new(SharedString::from(format!("extension-db-{name}")))
                    .small()
                    .when(current, |button| button.primary())
                    .when(!current, |button| button.outline())
                    .label(name.clone())
                    .on_click(cx.listener(move |view, _, _, _| {
                        if !current {
                            let _ = view
                                .commands
                                .send(Command::ListExtensions(id, name.clone()));
                        }
                    }))
            }));

        let section = section.child(picker).child(
            div()
                .px_3()
                .py_2()
                .border_t_1()
                .border_color(rgb(p.border))
                .child(Input::new(&self.extension_search).small()),
        );

        match self.extensions.get(&id) {
            None => section.child(notice(p, t("Loading…"))),
            Some(ExtensionsView {
                list: Err(error), ..
            }) => section.child(error_banner(p, error.clone())),
            Some(ExtensionsView {
                database,
                list: Ok(list),
            }) => {
                let query = self.extension_search.read(cx).value().trim().to_lowercase();
                let mut shown: Vec<_> = list
                    .iter()
                    .filter(|extension| {
                        query.is_empty()
                            || extension.name.to_lowercase().contains(&query)
                            || extension.comment.to_lowercase().contains(&query)
                    })
                    .collect();
                shown.sort_by(|a, b| {
                    b.installed
                        .cmp(&a.installed)
                        .then_with(|| a.name.cmp(&b.name))
                });
                if shown.is_empty() {
                    return section.child(notice(p, t("No extensions found.")));
                }
                section.children(shown.into_iter().map(|extension| {
                    let target = database.clone();
                    let name = extension.name.clone();
                    row()
                        .gap_2()
                        .px_3()
                        .py_1()
                        .border_t_1()
                        .border_color(rgb(p.border))
                        .child(monospace(p, &extension.name, cx).flex_none())
                        .when(!extension.version.is_empty(), |line| {
                            line.child(
                                muted(p, extension.version.clone())
                                    .text_size(px(12.))
                                    .flex_none(),
                            )
                        })
                        .child(div().flex_1())
                        .child(
                            Switch::new(SharedString::from(format!("extension-{name}")))
                                .checked(extension.installed)
                                .disabled(self.busy)
                                .on_change(cx.listener(move |view, checked, _, cx| {
                                    view.submit(
                                        Command::SetExtension(
                                            id,
                                            target.clone(),
                                            name.clone(),
                                            *checked,
                                        ),
                                        cx,
                                    )
                                })),
                        )
                }))
            }
        }
    }
}
