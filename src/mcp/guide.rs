//! Bahan panduan di Pengaturan: cara menyambungkan tiap klien AI ke server MCP DB Run.
//!
//! Teks petunjuk memakai bahasa Inggris sebagai kunci terjemahan (`t`); cuplikan konfigurasi
//! adalah kode dan tidak diterjemahkan.

use serde_json::json;

/// Klien AI yang punya petunjuk siap salin.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Client {
    #[default]
    ClaudeCode,
    Cursor,
    VsCode,
    ClaudeDesktop,
    Codex,
}

impl Client {
    pub const ALL: [Self; 5] = [
        Self::ClaudeCode,
        Self::Cursor,
        Self::VsCode,
        Self::ClaudeDesktop,
        Self::Codex,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::ClaudeCode => "Claude Code",
            Self::Cursor => "Cursor",
            Self::VsCode => "VS Code",
            Self::ClaudeDesktop => "Claude Desktop",
            Self::Codex => "Codex CLI",
        }
    }

    /// Satu kalimat petunjuk (kunci terjemahan).
    pub fn instructions(self) -> &'static str {
        match self {
            Self::ClaudeCode => {
                "Run this command in a terminal. It registers DB Run for all your projects."
            }
            Self::Cursor => {
                "Add this to ~/.cursor/mcp.json (all projects) or .cursor/mcp.json (one project), then restart Cursor."
            }
            Self::VsCode => {
                "Add this to .vscode/mcp.json in your project, then start the server from the MCP view in VS Code."
            }
            Self::ClaudeDesktop => {
                "Needs Node.js. Add this to claude_desktop_config.json (Settings > Developer > Edit Config), then restart Claude Desktop."
            }
            Self::Codex => "Add this to ~/.codex/config.toml, then restart Codex.",
        }
    }

    /// Cuplikan siap salin dengan `url` dan `token` terisi.
    pub fn snippet(self, url: &str, token: &str) -> String {
        let authorization = format!("Bearer {token}");
        match self {
            Self::ClaudeCode => {
                format!(
                    "claude mcp add --transport http dbrun {url} --header \"Authorization: {authorization}\""
                )
            }
            Self::Cursor => pretty(&json!({
                "mcpServers": { "dbrun": { "url": url, "headers": { "Authorization": authorization } } }
            })),
            Self::VsCode => pretty(&json!({
                "servers": { "dbrun": { "type": "http", "url": url, "headers": { "Authorization": authorization } } }
            })),
            Self::ClaudeDesktop => pretty(&json!({
                "mcpServers": { "dbrun": {
                    "command": "npx",
                    "args": ["-y", "mcp-remote", url, "--header", "Authorization:${DBRUN_AUTH}", "--allow-http"],
                    "env": { "DBRUN_AUTH": authorization }
                } }
            })),
            Self::Codex => format!(
                "[mcp_servers.dbrun]\nurl = \"{url}\"\nhttp_headers = {{ Authorization = \"{authorization}\" }}\n"
            ),
        }
    }
}

fn pretty(value: &serde_json::Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_default()
}

/// Alat yang ditawarkan, untuk daftar di panduan: (nama, keterangan, butuh izin pengelolaan).
/// Keterangan adalah kunci terjemahan.
pub const TOOLS: [(&str, &str, bool); 22] = [
    (
        "list_databases",
        "See which databases are installed and running, and your permissions.",
        false,
    ),
    (
        "get_resource_usage",
        "RAM, CPU, disk activity and size of each running database.",
        false,
    ),
    (
        "get_connection_info",
        "Host, port and user for external clients (password hidden).",
        false,
    ),
    (
        "list_versions",
        "Versions you can install, and which are installed.",
        false,
    ),
    ("get_logs", "Recent server output and log files.", false),
    (
        "list_containers",
        "List databases (or Redis db indexes) in an engine.",
        false,
    ),
    ("list_objects", "List tables, collections or keys.", false),
    (
        "describe_object",
        "Show columns, types, indexes or key details.",
        false,
    ),
    (
        "read_rows",
        "Read a page of rows, documents or points.",
        false,
    ),
    (
        "run_query",
        "Run SQL, Redis or MongoDB commands (read-only unless you allow data changes).",
        false,
    ),
    ("list_backups", "List backups.", false),
    ("list_extensions", "List PostgreSQL extensions.", false),
    ("control_engine", "Start, stop or restart a database.", true),
    (
        "manage_version",
        "Install, remove or activate a version.",
        true,
    ),
    ("configure_engine", "Change the port or auto-start.", true),
    ("manage_database", "Create or drop a database.", true),
    (
        "set_admin_password",
        "Change the administrator password.",
        true,
    ),
    (
        "set_extension",
        "Enable or disable a PostgreSQL extension.",
        true,
    ),
    ("manage_backup", "Create, restore or delete a backup.", true),
    (
        "get_config",
        "Read the configuration file and common settings, and reveal the password.",
        true,
    ),
    (
        "update_config",
        "Change settings, replace or reset the configuration file.",
        true,
    ),
    ("reset_data", "Delete all data of a stopped database.", true),
];

/// Token disingkat untuk tampilan: awalan dan beberapa karakter pertama saja.
pub fn mask(token: &str) -> String {
    let shown: String = token.chars().take(10).collect();
    if token.chars().count() > 10 {
        format!("{shown}…")
    } else {
        shown
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const URL: &str = "http://127.0.0.1:7400/mcp";
    const TOKEN: &str = "dbrun_abc123";

    #[test]
    fn json_snippets_are_valid_and_carry_the_credentials() {
        for client in [Client::Cursor, Client::VsCode, Client::ClaudeDesktop] {
            let snippet = client.snippet(URL, TOKEN);
            let value: serde_json::Value = serde_json::from_str(&snippet).unwrap();
            assert!(
                snippet.contains(URL) && snippet.contains("Bearer dbrun_abc123"),
                "{client:?}"
            );
            assert!(value.is_object());
        }
    }

    #[test]
    fn command_and_toml_snippets_are_complete() {
        let command = Client::ClaudeCode.snippet(URL, TOKEN);
        assert_eq!(
            command,
            "claude mcp add --transport http dbrun http://127.0.0.1:7400/mcp --header \"Authorization: Bearer dbrun_abc123\""
        );
        let toml: toml::Table = Client::Codex.snippet(URL, TOKEN).parse().unwrap();
        assert_eq!(toml["mcp_servers"]["dbrun"]["url"].as_str(), Some(URL));
        assert_eq!(
            toml["mcp_servers"]["dbrun"]["http_headers"]["Authorization"].as_str(),
            Some("Bearer dbrun_abc123")
        );
    }

    #[test]
    fn tokens_are_masked_for_display() {
        assert_eq!(mask("dbrun_0123456789abcdef"), "dbrun_0123…");
        assert_eq!(mask("short"), "short");
    }
}
