//! Halaman MCP: server, izin, token, dan panduan menyambungkan klien AI.

use dbrun::{
    i18n::t,
    mcp::guide::{self, Client},
    tf,
};
use gpui_kit::{
    Context, Div, ParentElement as _, Styled as _,
    component::{
        ActiveTheme as _, Disableable as _, Sizable as _,
        button::{Button, ButtonVariants as _},
        input::Input,
        switch::Switch,
    },
    div, px, rgb,
};

use super::{
    Palette, code_box, column, monospace, muted, row, section_label, setting_row, settings_group,
    title,
};
use crate::ui::{
    Desktop,
    worker::{Command, McpStatus},
};

/// Daftar alat MCP: yang selalu tersedia, atau yang butuh izin pengelolaan.
fn tool_rows(p: Palette, manage: bool, cx: &Context<Desktop>) -> Div {
    column().gap_1p5().children(
        guide::TOOLS
            .into_iter()
            .filter(move |(_, _, needs)| *needs == manage)
            .map(|(name, description, _)| {
                row()
                    .gap_3()
                    .items_start()
                    .child(div().w(px(150.)).flex_none().child(monospace(p, name, cx)))
                    .child(div().flex_1().min_w(px(0.)).child(muted(p, t(description))))
            }),
    )
}

impl Desktop {
    /// Halaman MCP: judul, status, lalu kelompok server, izin, token, dan panduan.
    pub(super) fn mcp_page(&self, p: Palette, cx: &Context<Self>) -> Div {
        column()
            .gap_6()
            .child(
                column()
                    .gap_1()
                    .child(title(p, t("MCP server")))
                    .child(muted(
                        p,
                        t("Let AI assistants such as Claude Code or Cursor read your local databases."),
                    )),
            )
            .child(self.mcp_server_group(p, cx))
            .child(self.mcp_permissions_group(p, cx))
            .child(self.mcp_token_group(p, cx))
            .child(self.mcp_guide_group(p, cx))
    }

    fn mcp_server_group(&self, p: Palette, cx: &Context<Self>) -> Div {
        let mcp = &self.settings.mcp;
        let (status_text, status_color, dot) = match &self.mcp_status {
            McpStatus::Running(port) => (
                tf!(
                    "Running at {url}",
                    url = format!("http://127.0.0.1:{port}/mcp")
                ),
                p.status_ok_fg,
                p.status_ok_dot,
            ),
            McpStatus::Stopped => (t("Stopped").to_owned(), p.muted, p.status_off_dot),
            McpStatus::Failed(message) => (message.clone(), p.err_fg, p.err_fg),
        };

        let switch = Switch::new("mcp-enabled")
            .checked(mcp.enabled)
            .disabled(self.busy)
            .on_change(
                cx.listener(|view, checked, _, cx| view.submit(Command::McpEnabled(*checked), cx)),
            );
        let port = row()
            .gap_2()
            .child(
                div()
                    .w(px(120.))
                    .font_family(cx.theme().mono_font_family.clone())
                    .child(Input::new(&self.mcp_port).small().disabled(self.busy)),
            )
            .child(
                Button::new("save-mcp-port")
                    .primary()
                    .small()
                    .label(t("Save"))
                    .disabled(self.busy)
                    .on_click(cx.listener(|view, _, _, cx| view.save_mcp_port(cx))),
            );

        settings_group(
            p,
            t("Server"),
            None,
            column()
                .child(setting_row(
                    p,
                    t("Enable MCP server"),
                    t("Starts a local server that AI clients can connect to."),
                    switch,
                    Some(self.tip(t("Enable MCP server"), t("A small server that runs only on this computer. AI tools connect to it to look at your databases. Nothing is reachable from other computers."), cx)),
                    true,
                ))
                .child(
                    row()
                        .gap_2()
                        .px_4()
                        .py_2p5()
                        .border_t_1()
                        .border_color(rgb(p.border))
                        .bg(rgb(p.surface_subtle))
                        .child(div().flex_none().size(px(8.)).rounded_full().bg(rgb(dot)))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .text_size(px(12.5))
                                .text_color(rgb(status_color))
                                .child(status_text),
                        ),
                )
                .child(setting_row(
                    p,
                    t("Port"),
                    t("Local port the MCP server listens on."),
                    port,
                    Some(self.tip(t("Port"), t("Like a door number on this computer. Change it only if another program already uses it."), cx)),
                    false,
                )),
        )
    }

    fn mcp_permissions_group(&self, p: Palette, cx: &Context<Self>) -> Div {
        let mcp = &self.settings.mcp;
        let write = Switch::new("mcp-write")
            .checked(mcp.allow_write)
            .disabled(self.busy)
            .on_change(
                cx.listener(|view, checked, _, cx| view.submit(Command::McpWrite(*checked), cx)),
            );
        let manage = Switch::new("mcp-manage")
            .checked(mcp.allow_manage)
            .disabled(self.busy)
            .on_change(
                cx.listener(|view, checked, _, cx| view.submit(Command::McpManage(*checked), cx)),
            );

        settings_group(
            p,
            t("Permissions"),
            Some(self.tip(t("Permissions"), t("Decide how much the AI is allowed to do. Keep both off if you only want it to look at your data."), cx)),
            column()
                .child(setting_row(
                    p,
                    t("Allow data changes"),
                    t("Off: the AI can only read. On: it can also insert, update and delete data."),
                    write,
                    Some(self.tip(t("Allow data changes"), t("Needed when you want the AI to fill, fix or clean up data for you. Includes creating and changing tables."), cx)),
                    true,
                ))
                .child(setting_row(
                    p,
                    t("Allow management"),
                    t("Off: the AI cannot change your databases. On: it can also start and stop them, install versions, create and drop databases, make backups, edit configuration and see passwords."),
                    manage,
                    Some(self.tip(t("Allow management"), t("Needed when you want the AI to run your databases for you, such as starting them or making a backup. Gives it access to your passwords, so turn it on only when you need it."), cx)),
                    false,
                )),
        )
    }

    fn mcp_token_group(&self, p: Palette, cx: &Context<Self>) -> Div {
        let token = self.settings.mcp.token.as_str();
        let shown_token = if self.mcp_reveal {
            token.to_owned()
        } else {
            guide::mask(token)
        };

        settings_group(
            p,
            t("Access token"),
            Some(self.tip(t("Access token"), t("A secret password for this server. Without it, other programs and websites on your computer cannot use the server. Put it in your AI client once; make a new one if it ever leaks."), cx)),
            column()
                .gap_2p5()
                .p_4()
                .child(muted(
                    p,
                    t("Clients must send this token. Create a new one to cut off clients that still use the old one."),
                ))
                .child(
                    row()
                        .gap_2()
                        .child(code_box(p, &shown_token, cx).flex_1().min_w(px(0.)).truncate())
                        .child(
                            Button::new("toggle-mcp-token")
                                .outline()
                                .small()
                                .label(if self.mcp_reveal { t("Hide") } else { t("Show") })
                                .on_click(cx.listener(|view, _, _, cx| {
                                    view.mcp_reveal = !view.mcp_reveal;
                                    cx.notify();
                                })),
                        )
                        .child(self.copy_button("copy-mcp-token", t("Copy"), token, true, cx))
                        .child(
                            Button::new("regenerate-mcp-token")
                                .outline()
                                .small()
                                .label(t("New token"))
                                .disabled(self.busy)
                                .on_click(cx.listener(|view, _, _, cx| {
                                    view.submit(Command::McpRegenerate, cx)
                                })),
                        ),
                ),
        )
    }

    fn mcp_guide_group(&self, p: Palette, cx: &Context<Self>) -> Div {
        let mcp = &self.settings.mcp;
        let client = self.mcp_client;
        let url = mcp.url();
        let token = if mcp.token.is_empty() {
            "<token>"
        } else {
            mcp.token.as_str()
        };
        // Yang disalin selalu berisi token utuh; yang ditampilkan disamarkan kecuali diminta.
        let snippet = client.snippet(&url, token);
        let shown_token = if self.mcp_reveal {
            token.to_owned()
        } else {
            guide::mask(token)
        };
        let shown_snippet = client.snippet(&url, &shown_token);

        column()
            .gap_6()
            .child(settings_group(
                p,
                t("Connect an AI client"),
                Some(self.tip(t("Connect an AI client"), t("Copy the snippet into your AI tool's settings. It tells the tool where the server is and gives it the token."), cx)),
                column()
                    .gap_3()
                    .p_4()
                    .child(muted(
                        p,
                        t("Turn on the server above, choose your client, copy the snippet into it, and start the databases you want the AI to use."),
                    ))
                    .child(
                        row().gap_1p5().flex_wrap().children(Client::ALL.into_iter().enumerate().map(
                            |(index, option)| {
                                let mut button =
                                    Button::new(format!("mcp-client-{index}")).small().label(option.name());
                                button = if option == client {
                                    button.primary()
                                } else {
                                    button.outline()
                                };
                                button.on_click(cx.listener(move |view, _, _, cx| {
                                    view.mcp_client = option;
                                    cx.notify();
                                }))
                            },
                        )),
                    )
                    .child(muted(p, t(client.instructions())))
                    .child(
                        row()
                            .gap_2()
                            .items_start()
                            .child(code_box(p, &shown_snippet, cx).flex_1().min_w(px(0.)))
                            .child(self.copy_button("copy-mcp-snippet", t("Copy"), &snippet, true, cx)),
                    ),
            ))
            .child(settings_group(
                p,
                t("What the AI can do"),
                Some(self.tip(t("What the AI can do"), t("The actions the AI can call. Actions marked as needing management stay blocked until you allow management."), cx)),
                column()
                    .gap_3()
                    .p_4()
                    .child(tool_rows(p, false, cx))
                    .child(
                        column()
                            .gap_2()
                            .pt_3()
                            .border_t_1()
                            .border_color(rgb(p.border))
                            .child(section_label(p, t("Only with \"Allow management\"")))
                            .child(tool_rows(p, true, cx)),
                    ),
            ))
            .child(div().text_size(px(12.)).text_color(rgb(p.subtle)).child(t(
                "Keep the token secret: anyone who has it can read your databases while the server is on. DB Run only listens on this computer (127.0.0.1).",
            )))
    }
}
