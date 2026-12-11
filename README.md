# DB Run

**English** | [Bahasa Indonesia](README.id.md)

A portable local database manager for Windows: install, run, and manage **PostgreSQL, MariaDB,
MongoDB, Redis, and Qdrant** from a single app, with no separate installers and no Docker.
It includes a data browser, a query console, backups, a tray icon, and an optional **MCP** server
so AI agents (Claude Code, Cursor, VS Code, Codex) can safely read your local databases.
The interface is available in English and Indonesian.

## Requirements

* Windows 10/11 x64. Other platforms are not supported yet (the code exists but is untested).
* An internet connection when installing a database version (the archive is downloaded from its
  official source).

## Install and run

1. Download `dbrun-<version>-windows-x64.zip` from the **Releases** page and extract it.
2. Compare its SHA-256 with the `.sha256` file on the release page:
   `Get-FileHash dbrun-<version>-windows-x64.zip`.
3. Run `dbrun.exe`. Windows SmartScreen may warn about an unsigned release (choose
   *More info → Run anyway* after matching the SHA-256).
4. Pick a database in the sidebar, choose a version, click **Install**, then **Start**.

Closing the window only hides it to the tray; databases keep running. Choose **Quit** (the icon in
the sidebar or the tray menu) to stop completely. Only one DB Run runs per config folder:
opening a second one brings the existing window forward.

| Engine | Default port | Authentication |
| --- | --- | --- |
| PostgreSQL | 5432 | user `postgres`, random password |
| MariaDB | 3306 | user `root`, random password |
| MongoDB | 27017 | none (`127.0.0.1` only) |
| Redis | 6379 | random `requirepass` |
| Qdrant | 6333 | no API key by default (`127.0.0.1` only) |

Passwords and connection strings are on each database's **Connection** page. Every server only
listens on `127.0.0.1`.

## Command line

```text
dbrun <qdrant|postgres|mariadb|mongodb|redis> <run | versions | install [version] | use <version> | remove <version>>
```

`dbrun postgres run` installs (if needed) and runs PostgreSQL in the terminal; stop it with Enter
or Ctrl+C. Without arguments, `dbrun` opens the interface. `--startup` is used by the "Launch at
startup" option to start straight in the tray.

## Data location

`%LOCALAPPDATA%\DBRun\` contains `config\config.toml`, `data\binaries\` (installed servers),
`data\databases\` (your data), and `data\backups\`. Set `DBRUN_HOME=<folder>` to move everything
into one folder (portable installs or testing). Removing a version does not delete its data.

## MCP server

Off by default. Enable it on the **MCP** page, which also has copy-ready commands for each AI
client. The endpoint is `http://127.0.0.1:7400/mcp` with the header
`Authorization: Bearer <token>`.

| Permission | Default | Allows |
| --- | --- | --- |
| Read | always | status, logs, objects, table contents, read-only `run_query` |
| Allow data changes | off | `run_query` that writes (DML/DDL) |
| Allow management | off | start/stop, install/remove versions, databases, backups, configuration, passwords, credentials |

Read [SECURITY.md](SECURITY.md) before enabling write or management permissions.

## Building from source

Requires Rust 1.100+ (`rust-toolchain.toml` installs it automatically through rustup) and the MSVC
toolchain. The CRT is linked statically (`.cargo/config.toml`), so the exe does not need the
Visual C++ Redistributable.

```text
cargo build --release --locked
cargo test --locked
```

The end-to-end tests that install and run real database servers are skipped by default:

```text
set DBRUN_HOME=C:\tmp\dbrun-test
cargo test --test mcp_e2e -- --ignored --nocapture --test-threads=1
```

## License

[MIT](LICENSE). Third-party components: [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md). The
database servers that DB Run downloads have their own licenses (including SSPL for MongoDB).
