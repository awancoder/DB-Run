//! Formulir "Pengaturan umum" untuk berkas konfigurasi.
//!
//! Formulir tidak menyimpan teks sendiri: setiap perubahan ditulis ke editor teks mentah lewat
//! `config_edit::set`, sehingga alur Simpan/Buang yang sudah ada tetap dipakai.

use dbrun::{
    core::{
        config::EngineId,
        config_edit::{self, Field, Kind, Syntax},
    },
    i18n::t,
    tf,
};
use gpui_kit::{
    AppContext as _, Context, Div, Entity, ParentElement as _, Styled as _, Window,
    component::{
        ActiveTheme as _, Disableable as _, Sizable as _,
        button::{Button, ButtonVariants as _},
        input::{Input, InputEvent, InputState},
        switch::Switch,
    },
    div,
    prelude::FluentBuilder as _,
    px, rgb,
};

use super::{Palette, column, muted, panel, row};
use crate::ui::{ConfigMode, Desktop, worker::Database};

/// Buat satu kolom isian per pengaturan engine `id`.
pub(in crate::ui) fn create_config_inputs(
    id: EngineId,
    fields: &'static [Field],
    window: &mut Window,
    cx: &mut Context<Desktop>,
) -> Vec<Entity<InputState>> {
    fields
        .iter()
        .enumerate()
        .map(|(index, field)| {
            let input = cx.new(|cx| InputState::new(window, cx).placeholder(field.default));
            cx.subscribe_in(
                &input,
                window,
                move |this: &mut Desktop, input, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::Change) {
                        let value = input.read(cx).value().to_string();
                        this.apply_config_field(id, index, &value, window, cx);
                    }
                },
            )
            .detach();
            input
        })
        .collect()
}

impl Desktop {
    /// Bagian Konfigurasi: pilihan Editor/Pengaturan umum lalu isinya.
    pub(super) fn config_section(
        &self,
        p: Palette,
        database: &Database,
        cx: &Context<Self>,
    ) -> Div {
        let id = database.id;
        if database.capabilities.is_some_and(|caps| !caps.config_file) {
            // Tidak ada berkas yang bisa diedit: jangan tampilkan editor kosong berbanner galat.
            return column();
        }
        let loaded = self
            .config_docs
            .get(&id)
            .is_some_and(|doc| doc.error.is_none());
        let has_form = database
            .capabilities
            .is_some_and(|caps| caps.syntax.is_some() && !caps.fields.is_empty());
        if !(has_form && loaded) {
            return column().child(self.config_editor(p, database, cx));
        }

        let mode = self.config_modes.get(&id).copied().unwrap_or_default();
        let switcher = row()
            .gap_1()
            .child(self.mode_button(
                "config-mode-editor",
                t("Editor"),
                ConfigMode::Editor,
                mode,
                id,
                cx,
            ))
            .child(self.mode_button(
                "config-mode-form",
                t("Common settings"),
                ConfigMode::Form,
                mode,
                id,
                cx,
            ));
        column().gap_3().child(switcher).child(match mode {
            ConfigMode::Editor => self.config_editor(p, database, cx),
            ConfigMode::Form => self.config_form(p, database, cx),
        })
    }

    fn mode_button(
        &self,
        key: &'static str,
        label: &'static str,
        target: ConfigMode,
        current: ConfigMode,
        id: EngineId,
        cx: &Context<Self>,
    ) -> Button {
        let button = Button::new(key).small().label(label);
        let button = if target == current {
            button.primary()
        } else {
            button.outline()
        };
        button.on_click(cx.listener(move |view, _, window, cx| {
            view.config_modes.insert(id, target);
            if target == ConfigMode::Form {
                view.refresh_config_form(id, window, cx);
            }
            cx.notify();
        }))
    }

    /// Panel formulir: satu baris per pengaturan lalu catatan/tombol simpan.
    fn config_form(&self, p: Palette, database: &Database, cx: &Context<Self>) -> Div {
        let id = database.id;
        let name = id.display_name();
        let Some(caps) = database.capabilities else {
            return column();
        };
        let Some(syntax) = caps.syntax else {
            return column();
        };
        let text = self
            .editors
            .get(&id)
            .map(|editor| editor.read(cx).value().to_string())
            .unwrap_or_default();
        let inputs = self
            .config_inputs
            .get(&id)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let running = self.processes.contains_key(&id);
        let dirty = self.config_dirty(id, cx);

        let mut rows = column();
        for (index, (field, input)) in caps.fields.iter().zip(inputs).enumerate() {
            let current = config_edit::get(syntax, &text, field);
            let control = match field.kind {
                Kind::Text | Kind::QuotedText | Kind::Number { .. } => {
                    let invalid = !field.accepts(&input.read(cx).value());
                    column()
                        .items_end()
                        .gap_1()
                        .child(
                            div()
                                .w(px(240.))
                                .rounded(px(6.))
                                .border_1()
                                .border_color(rgb(if invalid { p.err_fg } else { p.surface }))
                                .font_family(cx.theme().mono_font_family.clone())
                                .child(Input::new(input).small()),
                        )
                        .when(invalid, |control| {
                            control.child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(rgb(p.err_fg))
                                    .child(t("Not a valid value")),
                            )
                        })
                }
                Kind::Toggle { on, off } => {
                    let checked = current.as_deref().unwrap_or(field.default) == on;
                    column().child(
                        Switch::new(("config-switch", index))
                            .checked(checked)
                            .on_change(cx.listener(move |view, checked: &bool, window, cx| {
                                let value = if *checked { on } else { off };
                                view.apply_config_field(id, index, value, window, cx);
                                view.refresh_config_form(id, window, cx);
                            })),
                    )
                }
                Kind::Choice(options) => {
                    let active = current.as_deref().unwrap_or(field.default);
                    row()
                        .gap_1()
                        .children(options.iter().enumerate().map(|(choice, option)| {
                            let option: &'static str = option;
                            let button = Button::new(("config-choice", index * 64 + choice))
                                .small()
                                .label(option);
                            let button = if option == active {
                                button.primary()
                            } else {
                                button.outline()
                            };
                            button.on_click(cx.listener(move |view, _, window, cx| {
                                view.apply_config_field(id, index, option, window, cx);
                            }))
                        }))
                }
            };
            rows = rows.child(
                row()
                    .justify_between()
                    .items_start()
                    .gap_4()
                    .p_4()
                    .when(index > 0, |line| {
                        line.border_t_1().border_color(rgb(p.border))
                    })
                    .child(
                        column()
                            .flex_1()
                            .min_w(px(0.))
                            .gap_1()
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .text_color(rgb(p.ink))
                                    .child(t(field.label)),
                            )
                            .child(muted(p, t(field.tip))),
                    )
                    .child(control),
            );
        }

        let footer = if dirty {
            row()
                .justify_between()
                .items_center()
                .gap_4()
                .child(div().flex_1().min_w(px(0.)).child(muted(
                    p,
                    t("Changes are applied to the file editor. Save to write them to the file."),
                )))
                .child(
                    row()
                        .gap_2()
                        .child(
                            Button::new("config-form-discard")
                                .outline()
                                .small()
                                .label(t("Discard changes"))
                                .on_click(cx.listener(move |view, _, window, cx| {
                                    view.discard_config(id, window, cx);
                                    view.refresh_config_form(id, window, cx);
                                })),
                        )
                        .child(
                            Button::new("config-form-save")
                                .primary()
                                .small()
                                .label(t("Save"))
                                .disabled(self.busy)
                                .on_click(
                                    cx.listener(move |view, _, _, cx| view.save_config(id, cx)),
                                ),
                        ),
                )
        } else {
            row().child(muted(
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
        };

        panel(p).overflow_hidden().child(rows).child(
            div()
                .px_4()
                .py_3()
                .border_t_1()
                .border_color(rgb(p.border))
                .child(footer),
        )
    }

    /// Tulis nilai satu pengaturan ke editor teks bila nilainya sah dan berbeda dari yang ada.
    fn apply_config_field(
        &mut self,
        id: EngineId,
        index: usize,
        value: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((syntax, field)) = self.config_field(id, index) else {
            return;
        };
        let Some(editor) = self.editors.get(&id).cloned() else {
            return;
        };
        let value = value.trim();
        let text = editor.read(cx).value().to_string();
        let existing = config_edit::get(syntax, &text, &field).unwrap_or_default();
        // `set_value` dari `refresh_config_form` juga lewat sini: nilai sama berarti tidak ada kerja.
        if !field.accepts(value) || value == existing {
            cx.notify();
            return;
        }
        let updated = config_edit::set(syntax, &text, &field, value);
        if updated != text {
            editor.update(cx, |state, cx| state.set_value(updated, window, cx));
        }
        cx.notify();
    }

    fn config_field(&self, id: EngineId, index: usize) -> Option<(Syntax, Field)> {
        let caps = self.settings.get(id).capabilities?;
        Some((caps.syntax?, *caps.fields.get(index)?))
    }

    /// Samakan isi formulir dengan teks editor setelah berkas dimuat atau perubahan dibuang.
    pub(in crate::ui) fn refresh_config_form(
        &mut self,
        id: EngineId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(caps) = self.settings.get(id).capabilities else {
            return;
        };
        let (Some(syntax), Some(editor), Some(inputs)) = (
            caps.syntax,
            self.editors.get(&id),
            self.config_inputs.get(&id),
        ) else {
            return;
        };
        let text = editor.read(cx).value().to_string();
        for (field, input) in caps.fields.iter().zip(inputs) {
            let value = config_edit::get(syntax, &text, field).unwrap_or_default();
            if input.read(cx).value().as_ref() != value {
                input.update(cx, |state, cx| state.set_value(value, window, cx));
            }
        }
        cx.notify();
    }
}
