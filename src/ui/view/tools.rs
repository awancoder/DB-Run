//! Aksi cepat di tab Koneksi: salin perintah klien, buka terminal, buka dasbor.

use dbrun::i18n::t;
use gpui_kit::{
    Context, Div, ParentElement as _, Styled as _,
    assets::IconName as Glyph,
    component::{
        Disableable as _, Sizable as _,
        button::{Button, ButtonVariants as _},
    },
    prelude::FluentBuilder as _,
    px,
};

use super::{Palette, code_box, column, heading, muted, panel, row};
use crate::ui::{Desktop, PageTab, worker::Database};

/// Membuka jendela konsol baru dengan klien di PATH dan variabel lingkungan database ini.
#[cfg(windows)]
fn open_terminal(bin_dir: Option<&std::path::Path>, environment: &[(String, String)]) {
    let mut command = std::process::Command::new("cmd");
    command.args(["/c", "start", "DB Run", "cmd", "/k"]);
    command.envs(environment.iter().map(|(key, value)| (key, value)));
    if let Some(dir) = bin_dir {
        let dir = std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf());
        let mut paths = vec![dir.clone()];
        if let Some(existing) = std::env::var_os("PATH") {
            paths.extend(std::env::split_paths(&existing));
        }
        if let Ok(joined) = std::env::join_paths(paths) {
            command.env("PATH", joined);
        }
        if dir.is_dir() {
            command.current_dir(&dir);
        }
    }
    let _ = command.spawn();
}

fn open_url(url: &str) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        let _ = std::process::Command::new("cmd")
            .args(["/c", "start", ""])
            .arg(url)
            .creation_flags(0x0800_0000)
            .spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
}

impl Desktop {
    pub(super) fn client_tools_panel(
        &self,
        p: Palette,
        database: &Database,
        cx: &Context<Self>,
    ) -> Div {
        let tools = &database.tools;
        if tools.command.is_none()
            && tools.bin_dir.is_none()
            && tools.web_url.is_none()
            && database.browse.is_none()
        {
            return column();
        }
        let id = database.id;
        let running = self.processes.contains_key(&id);
        let secret = database
            .connection
            .as_ref()
            .and_then(|info| info.password.as_deref())
            .filter(|password| !password.is_empty())
            .zip(tools.command.as_deref())
            .is_some_and(|(password, command)| command.contains(password));

        let mut buttons = row().flex_wrap().gap_2();
        if database.browse.is_some() {
            buttons = buttons.child(
                Button::new("tools-browse-data")
                    .primary()
                    .small()
                    .icon(Glyph::Table2)
                    .label(t("Browse data"))
                    .disabled(!running)
                    .on_click(cx.listener(|view, _, _, cx| view.select_tab(PageTab::Data, cx))),
            );
        }
        if let Some(command) = &tools.command {
            buttons = buttons.child(self.copy_button(
                "tools-copy-command",
                t("Copy command"),
                command,
                true,
                cx,
            ));
        }
        #[cfg(windows)]
        if tools.bin_dir.is_some() || !tools.environment.is_empty() {
            let bin_dir = tools.bin_dir.clone();
            let environment = tools.environment.clone();
            buttons = buttons.child(
                Button::new("tools-open-terminal")
                    .outline()
                    .small()
                    .icon(Glyph::SquareTerminal)
                    .label(t("Open terminal"))
                    .on_click(cx.listener(move |_, _, _, _| {
                        open_terminal(bin_dir.as_deref(), &environment)
                    })),
            );
        }
        if let Some(url) = tools.web_url.clone() {
            buttons = buttons.child(
                Button::new("tools-open-dashboard")
                    .primary()
                    .small()
                    .icon(Glyph::Globe)
                    .label(t("Open dashboard"))
                    .disabled(!running)
                    .on_click(cx.listener(move |_, _, _, _| open_url(&url))),
            );
        }

        panel(p)
            .gap_3()
            .p_4()
            .child(heading(p, t("Quick actions"), 14.))
            .when_some(tools.command.as_deref(), |card, command| {
                card.child(code_box(p, command, cx).min_w(px(0.)))
            })
            .child(buttons)
            .when(secret, |card| {
                card.child(muted(
                    p,
                    t("The command includes the password for this local database."),
                ))
            })
    }
}
