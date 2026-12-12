//! Panel log: keluaran langsung server dan berkas log tambahan.

use std::time::Duration;

use dbrun::{
    core::{
        config::EngineId,
        manager::{LogSource, read_log_tail},
    },
    i18n::t,
};
use gpui_kit::{
    Context, Div, ElementId, FontWeight, InteractiveElement as _, ParentElement as _, Stateful,
    StatefulInteractiveElement as _, Styled as _,
    component::{
        ActiveTheme as _, Icon, IconName, Sizable as _, input::Input,
        scroll::ScrollableElement as _,
    },
    div,
    prelude::FluentBuilder as _,
    px, rgb,
};

use super::{Palette, column, row};
use crate::ui::Desktop;

/// Tombol kecil di header kotak log yang gelap.
fn chip(id: impl Into<ElementId>, label: &'static str, active: bool) -> Stateful<Div> {
    div()
        .id(id)
        .px_2()
        .py_0p5()
        .rounded(px(5.))
        .cursor_pointer()
        .text_size(px(11.))
        .font_weight(FontWeight::MEDIUM)
        .when(active, |chip| {
            chip.bg(rgb(0x334155)).text_color(rgb(0xf8fafc))
        })
        .when(!active, |chip| {
            chip.text_color(rgb(0x94a3b8))
                .hover(|chip| chip.bg(rgb(0x1e293b)).text_color(rgb(0xe2e8f0)))
        })
        .child(label)
}

/// Satu baris yang tampil: label sumber (kosong untuk berkas), warna label, dan isi.
struct Line {
    source: Option<(&'static str, u32)>,
    message: String,
}

impl Desktop {
    /// Kotak log berwarna gelap di tab "Log & Proses".
    pub(super) fn log_viewer(&self, p: Palette, id: EngineId, cx: &Context<Self>) -> Div {
        let files = &self.settings.get(id).log_files;
        let source = if self.log_source <= files.len() {
            self.log_source
        } else {
            0
        };
        let file = source.checked_sub(1).and_then(|index| files.get(index));
        let live = file.is_none();
        let query = self.log_search.read(cx).value().to_lowercase();
        let matches = |text: &str| query.is_empty() || text.to_lowercase().contains(&query);

        let lines: Vec<Line> = if live {
            self.logs
                .iter()
                .filter(|entry| {
                    (!self.log_errors_only || matches!(entry.source, LogSource::Stderr))
                        && matches(&entry.message)
                })
                .map(|entry| Line {
                    source: Some(match entry.source {
                        LogSource::Stdout => ("stdout", 0x93c5fd),
                        LogSource::Stderr => ("stderr", 0xfca5a5),
                        LogSource::Manager => ("dbrun", 0x6ee7b7),
                    }),
                    message: entry.message.clone(),
                })
                .collect()
        } else {
            self.log_file
                .iter()
                .filter(|line| matches(line))
                .map(|line| Line {
                    source: None,
                    message: line.clone(),
                })
                .collect()
        };
        let copied = lines
            .iter()
            .map(|line| line.message.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        let source_empty = if live {
            self.logs.is_empty()
        } else {
            self.log_file.is_empty()
        };

        let mut switch = row().gap_0p5().p_0p5().rounded(px(6.)).bg(rgb(p.log_bg));
        if !files.is_empty() {
            switch = switch.child(chip("log-source-live", t("Live output"), live).on_click(
                cx.listener(move |view, _, _, cx| {
                    view.log_source = 0;
                    view.log_file_task = None;
                    cx.notify();
                }),
            ));
            for (index, log_file) in files.iter().enumerate() {
                switch = switch.child(
                    chip(
                        format!("log-source-{index}"),
                        t(log_file.label),
                        source == index + 1,
                    )
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.log_source = index + 1;
                        view.watch_log_file(id, cx);
                        cx.notify();
                    })),
                );
            }
        }

        let header = row()
            .flex_wrap()
            .gap_2()
            .px_4()
            .py_2()
            .bg(rgb(p.log_header))
            .border_b_1()
            .border_color(rgb(p.log_border))
            .text_color(rgb(0xe2e8f0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(px(12.))
            .child(Icon::new(IconName::SquareTerminal).small())
            .child(match file {
                Some(file) => t(file.label),
                None => "stdout / stderr",
            })
            .child(
                div()
                    .font_family(cx.theme().mono_font_family.clone())
                    .font_weight(FontWeight::NORMAL)
                    .text_size(px(11.))
                    .text_color(rgb(0x94a3b8))
                    .child(t("newest on top")),
            )
            .child(div().flex_1())
            .when(!files.is_empty(), |header| header.child(switch))
            .child(
                div()
                    .w(px(150.))
                    .child(Input::new(&self.log_search).small()),
            )
            .when(live, |header| {
                header.child(
                    chip("log-errors-only", t("Errors only"), self.log_errors_only).on_click(
                        cx.listener(|view, _, _, cx| {
                            view.log_errors_only = !view.log_errors_only;
                            cx.notify();
                        }),
                    ),
                )
            })
            .child(chip("log-clear", t("Clear"), false).on_click(cx.listener(
                move |view, _, _, cx| {
                    if view.log_source == 0 {
                        view.logs.clear();
                    } else {
                        view.log_file.clear();
                    }
                    cx.notify();
                },
            )))
            .child(
                chip("log-copy", t("Copy"), false)
                    .on_click(cx.listener(move |view, _, _, cx| view.copy(&copied, cx))),
            );

        let empty = if let Some(error) = self.log_file_error.as_ref().filter(|_| !live) {
            Some((error.clone(), 0xfca5a5))
        } else if source_empty {
            Some((
                if live {
                    t("No log output yet. Start the instance to see logs.")
                } else {
                    t("No slow queries recorded yet.")
                }
                .to_owned(),
                0x64748b,
            ))
        } else if lines.is_empty() {
            Some((t("No matching log lines.").to_owned(), 0x64748b))
        } else {
            None
        };

        column()
            .rounded(px(8.))
            .border_1()
            .border_color(rgb(p.log_border))
            .bg(rgb(p.log_bg))
            .overflow_hidden()
            .child(header)
            .child(
                div()
                    .id(("live-log-scroll", source))
                    .h(px(320.))
                    .overflow_y_scrollbar()
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_size(px(12.))
                    .when_some(empty, |log, (message, color)| {
                        log.child(div().px_4().py_5().text_color(rgb(color)).child(message))
                    })
                    .children(lines.into_iter().enumerate().map(|(index, line)| {
                        div()
                            .flex()
                            .gap_3()
                            .px_4()
                            .py_1p5()
                            .bg(rgb(if index % 2 == 0 { p.log_alt } else { p.log_bg }))
                            .when_some(line.source, |item, (label, tint)| {
                                item.child(
                                    div()
                                        .w(px(54.))
                                        .flex_none()
                                        .text_color(rgb(tint))
                                        .child(label),
                                )
                            })
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .text_color(rgb(0xe2e8f0))
                                    .child(line.message),
                            )
                    })),
            )
    }

    /// Membaca ujung berkas log terpilih tiap 2 detik sampai sumbernya diganti.
    fn watch_log_file(&mut self, id: EngineId, cx: &mut Context<Self>) {
        let path = self
            .log_source
            .checked_sub(1)
            .and_then(|index| self.settings.get(id).log_files.get(index))
            .map(|file| file.path.clone());
        self.log_file.clear();
        self.log_file_error = None;
        let Some(path) = path else {
            self.log_file_task = None;
            return;
        };
        self.log_file_task = Some(cx.spawn(async move |entity, cx| {
            loop {
                let target = path.clone();
                let result = cx
                    .background_executor()
                    .spawn(async move { read_log_tail(&target, 256 * 1024, 500) })
                    .await;
                let updated = entity.update(cx, |view, cx| {
                    match result {
                        Ok(lines) => {
                            view.log_file = lines;
                            view.log_file_error = None;
                        }
                        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                            view.log_file.clear();
                            view.log_file_error = None;
                        }
                        Err(error) => view.log_file_error = Some(error.to_string()),
                    }
                    cx.notify();
                });
                if updated.is_err() {
                    break;
                }
                cx.background_executor().timer(Duration::from_secs(2)).await;
            }
        }));
    }
}
