//! Tab Cadangan: buat, pulihkan, dan hapus cadangan folder data.

use dbrun::{core::backup::BackupInfo, i18n::t, tf};
use gpui_kit::{
    Context, Div, FontWeight, ParentElement as _, Styled as _,
    assets::IconName as Glyph,
    component::{
        ActiveTheme as _, Disableable as _, IconName, Sizable as _, WindowExt as _,
        button::{Button, ButtonVariant, ButtonVariants as _},
        tag::Tag,
    },
    div,
    prelude::FluentBuilder as _,
    px, rgb,
};

use super::{Palette, column, format_size, heading, monospace, muted, panel, row};
use crate::ui::{
    Desktop,
    worker::{Command, Database},
};

/// Waktu lokal dari nama berkas `postgres-18-20261210-114500.zip` sebagai `2026-12-10 11:45:00`.
fn stamp(name: &str) -> Option<String> {
    let parts: Vec<&str> = name.trim_end_matches(".zip").split('-').collect();
    let digits = |text: &str, length: usize| {
        text.len() == length && text.bytes().all(|byte| byte.is_ascii_digit())
    };
    parts.windows(2).find_map(|pair| {
        let (date, time) = (pair[0], pair[1]);
        (digits(date, 8) && digits(time, 6)).then(|| {
            format!(
                "{}-{}-{} {}:{}:{}",
                &date[0..4],
                &date[4..6],
                &date[6..8],
                &time[0..2],
                &time[2..4],
                &time[4..6]
            )
        })
    })
}

impl Desktop {
    pub(super) fn backups_panel(&self, p: Palette, database: &Database, cx: &Context<Self>) -> Div {
        let id = database.id;
        let name = id.display_name();
        let folder = self.manager.backup_dir(id);
        let shown = folder.display().to_string();

        let header = panel(p)
            .gap_3()
            .p_4()
            .child(
                row()
                    .justify_between()
                    .items_start()
                    .gap_4()
                    .child(
                        column()
                            .flex_1()
                            .min_w(px(0.))
                            .gap_1()
                            .child(heading(p, t("Backups"), 14.))
                            .child(muted(
                                p,
                                tf!(
                                    "A backup is a zip of the whole data folder. {name} is stopped while it runs and started again afterwards.",
                                    name = name
                                ),
                            )),
                    )
                    .child(
                        row()
                            .gap_2()
                            .child(
                                Button::new("backup-open-folder")
                                    .outline()
                                    .small()
                                    .icon(Glyph::FolderOpen)
                                    .label(t("Open folder"))
                                    .on_click(cx.listener(move |_, _, _, _| {
                                        let _ = std::fs::create_dir_all(&folder);
                                        #[cfg(windows)]
                                        let program = "explorer";
                                        #[cfg(not(windows))]
                                        let program = "xdg-open";
                                        let _ = std::process::Command::new(program)
                                            .arg(&folder)
                                            .spawn();
                                    })),
                            )
                            .child(
                                Button::new("backup-create")
                                    .primary()
                                    .small()
                                    .icon(IconName::Plus)
                                    .label(t("Back up now"))
                                    .disabled(self.busy || database.config.is_none())
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        view.submit(Command::CreateBackup(id), cx)
                                    })),
                            ),
                    ),
            )
            .child(monospace(p, &shown, cx).text_color(rgb(p.subtle)).truncate());

        let body = match self.backups.get(&id) {
            None => panel(p).p_4().child(muted(p, t("Loading…"))),
            Some(Err(error)) => panel(p)
                .px_4()
                .py_3()
                .border_color(rgb(p.err_border))
                .bg(rgb(p.err_bg))
                .text_color(rgb(p.err_fg))
                .child(error.clone()),
            Some(Ok(backups)) if backups.is_empty() => {
                panel(p).p_4().child(muted(p, t("No backups yet.")))
            }
            Some(Ok(backups)) => panel(p).overflow_hidden().children(
                backups
                    .iter()
                    .enumerate()
                    .map(|(index, backup)| self.backup_row(p, id, index, backup, cx)),
            ),
        };

        column().gap_4().child(header).child(body)
    }

    fn backup_row(
        &self,
        p: Palette,
        id: dbrun::core::config::EngineId,
        index: usize,
        backup: &BackupInfo,
        cx: &Context<Self>,
    ) -> Div {
        let display = id.display_name();
        let when = stamp(&backup.name).unwrap_or_else(|| backup.name.clone());
        let restore_name = backup.name.clone();
        let delete_name = backup.name.clone();
        let restore_label = backup.name.clone();
        let delete_label = backup.name.clone();

        row()
            .gap_3()
            .px_4()
            .py_3()
            .when(index > 0, |line| line.border_t_1().border_color(rgb(p.border)))
            .child(
                column()
                    .flex_1()
                    .min_w(px(0.))
                    .gap_1()
                    .child(
                        row()
                            .gap_2()
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(p.ink))
                                    .child(when),
                            )
                            .when(backup.safety, |line| {
                                line.child(Tag::new().small().child(t("Safety copy")))
                            })
                            .when(!backup.compatible, |line| {
                                line.child(Tag::new().small().child(t("Different version")))
                            }),
                    )
                    .child(
                        div()
                            .font_family(cx.theme().mono_font_family.clone())
                            .text_size(px(11.5))
                            .text_color(rgb(p.subtle))
                            .truncate()
                            .child(backup.name.clone()),
                    ),
            )
            .child(
                muted(p, format_size(backup.size))
                    .flex_none()
                    .font_family(cx.theme().mono_font_family.clone()),
            )
            .child(
                Button::new(format!("backup-restore-{index}"))
                    .outline()
                    .small()
                    .icon(Glyph::RotateCcw)
                    .label(t("Restore"))
                    .disabled(self.busy || !backup.compatible)
                    .on_click(cx.listener(move |_, _, window, cx| {
                        let view = cx.weak_entity();
                        let name = restore_name.clone();
                        let title = tf!("Restore {name} from this backup?", name = restore_label);
                        window.open_alert_dialog(cx, move |dialog, _, _| {
                            let view = view.clone();
                            let name = name.clone();
                            dialog
                                .confirm()
                                .title(title.clone())
                                .description(tf!(
                                    "The current data is saved as a safety backup first. {name} is stopped and started again if it is running.",
                                    name = display
                                ))
                                .cancel_text(t("Cancel"))
                                .ok_text(t("Restore"))
                                .on_ok(move |_, _, cx| {
                                    let name = name.clone();
                                    let _ = view.update(cx, |view, cx| {
                                        view.submit(Command::RestoreBackup(id, name), cx)
                                    });
                                    true
                                })
                        });
                    })),
            )
            .child(
                Button::new(format!("backup-delete-{index}"))
                    .outline()
                    .small()
                    .icon(IconName::Delete)
                    .label(t("Delete"))
                    .text_color(rgb(p.danger))
                    .disabled(self.busy)
                    .on_click(cx.listener(move |_, _, window, cx| {
                        let view = cx.weak_entity();
                        let name = delete_name.clone();
                        let title = tf!("Delete backup {name}?", name = delete_label);
                        window.open_alert_dialog(cx, move |dialog, _, _| {
                            let view = view.clone();
                            let name = name.clone();
                            dialog
                                .confirm()
                                .title(title.clone())
                                .description(t("The backup file is permanently deleted."))
                                .cancel_text(t("Cancel"))
                                .ok_text(t("Delete"))
                                .ok_variant(ButtonVariant::Danger)
                                .on_ok(move |_, _, cx| {
                                    let name = name.clone();
                                    let _ = view.update(cx, |view, cx| {
                                        view.submit(Command::DeleteBackup(id, name), cx)
                                    });
                                    true
                                })
                        });
                    })),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::stamp;

    #[test]
    fn parses_local_stamp_from_file_name() {
        assert_eq!(
            stamp("postgres-18-20261210-114500.zip").as_deref(),
            Some("2026-12-10 11:45:00")
        );
        assert_eq!(
            stamp("postgres-18-20261210-114500-before-restore.zip").as_deref(),
            Some("2026-12-10 11:45:00")
        );
        assert_eq!(stamp("something.zip"), None);
    }
}
