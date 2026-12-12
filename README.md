# DB Run

**English** | [Bahasa Indonesia](README.id.md)

A portable local database manager for Windows, Linux (Debian/Ubuntu), and macOS: install, run, and
manage **PostgreSQL, MariaDB, MySQL, MongoDB, Redis, Qdrant, Elasticsearch, ClickHouse, Dolt, DragonflyDB, H2, HSQLDB, InfluxDB, Meilisearch, NATS, Neo4j, rqlite, SurrealDB, Typesense, VictoriaMetrics, and Weaviate** from a single app, with no separate
installers and no Docker.
It includes a data browser, a query console, backups, a tray icon, and an optional **MCP** server
so AI agents (Claude Code, Cursor, VS Code, Codex) can safely read your local databases.
The interface is available in English and Indonesian.

## Requirements and supported platforms

Packages: Windows `.zip`; Linux `.deb` and `.tar.gz`; macOS `.zip` (app).

| Engine | Windows x64 | Linux x64 | Linux arm64 | macOS Apple Silicon | macOS Intel | License |
| --- | --- | --- | --- | --- | --- | --- |
| PostgreSQL | yes | yes | yes | yes | yes | PostgreSQL License |
| MariaDB | yes | yes | no | no | no | GPL-2.0 |
| MySQL | yes | no | no | yes | no | GPL-2.0 |
| MongoDB | yes | yes | yes | yes (7.0+) | yes (7.0+) | SSPL-1.0 |
| Redis | yes | no | no | no | no | BSD-3-Clause / RSALv2 / SSPLv1 / AGPLv3 |
| Qdrant | yes | yes | yes | yes | yes | Apache-2.0 |
| Elasticsearch | yes | yes | yes | yes | no | ELv2 / SSPL / AGPL |
| ClickHouse | no | yes | yes | yes | yes | Apache-2.0 |
| Dolt | yes | yes | yes | yes | yes | Apache-2.0 |
| DragonflyDB | no | yes | yes | no | no | BSL-1.1 |
| H2 | yes | yes | yes | yes | yes | MPL-2.0 / EPL-1.0 |
| HSQLDB | yes | yes | yes | yes | yes | BSD-3-Clause |
| InfluxDB (OSS 2.x) | yes | yes | yes | no | no | MIT |
| Meilisearch | yes | yes | yes | yes | yes | MIT |
| NATS Server | yes | yes | yes | yes | yes | Apache-2.0 |
| Neo4j Community | yes | yes | yes | yes | yes | GPL-3.0 |
| rqlite | yes | yes | yes | no | no | MIT |
| SurrealDB | yes | yes | yes | yes | yes | BSL-1.1 |
| Typesense | no | yes | yes | yes | yes | GPL-3.0 |
| VictoriaMetrics | yes | yes | yes | yes | yes | Apache-2.0 |
| Weaviate | no | yes | yes | yes | yes | BSD-3-Clause |

* Redis publishes no official binaries outside Windows, MariaDB publishes no macOS or
  Linux arm64 binaries, and Elasticsearch publishes none for macOS Intel (in the versions offered here), so those combinations
  are not offered.
* The engines from ClickHouse onward (all except the first seven) can be installed, started,
  stopped, and connected to, and show their connection details, web UI link, and logs, but they
  do not have the built-in data browser or query console yet. Use their own clients or web UI.
* H2, HSQLDB, and Neo4j need Java; DB Run installs its own Temurin 21 runtime next to them, so
  nothing has to be installed on the computer.
* InfluxDB publishes no Windows build after 2.7.11 and no macOS build, so Windows installs 2.7.11
  and Linux 2.10.3. SurrealDB, DragonflyDB, and DB Run's other source-available (BSL) engines are free
  to run yourself, but read their license before offering them as a service.
* MySQL is offered as the 8.4 LTS series. Oracle ships its Linux packages only as `.tar.xz`, which
  DB Run cannot unpack yet, and it publishes no macOS Intel build of 8.4, so MySQL is not offered
  on those platforms. The macOS build needs macOS 15 or newer.
* Elasticsearch is a large download (about 700 to 900 MB, with its own JDK included) and is
  started with a 512 MB heap (change it in `config/jvm.options.d/dbrun.options` inside its data
  folder). It needs a few seconds to open its port after you click **Start**.
* PostgreSQL on Linux needs glibc 2.36 or newer (Debian 12, Ubuntu 24.04, or newer). Ubuntu 22.04
  is too old for PostgreSQL but works for the other engines.
* An internet connection is needed when installing a database version (the archive is downloaded
  from its official source).
* Linux needs a desktop session with Vulkan (for example `mesa-vulkan-drivers`). The `.deb`
  package declares its libraries; with the `.tar.gz` install `libxkbcommon-x11-0`,
  `libwayland-client0`, `libvulkan1`, `libfontconfig1`, and `libssl3`.
* The Linux and macOS ports are new. The database engines are tested end to end on real
  Linux and macOS machines in CI, but the desktop window has had far less testing than on
  Windows. Please report problems.

## Install and run

**Windows**

1. Download `dbrun-<version>-windows-x64.zip` from the **Releases** page and extract it.
2. Compare its SHA-256 with the `.sha256` file on the release page:
   `Get-FileHash dbrun-<version>-windows-x64.zip`.
3. Run `dbrun.exe`. Windows SmartScreen may warn about an unsigned release (choose
   *More info → Run anyway* after matching the SHA-256).

**Debian / Ubuntu**

```text
sudo apt install ./dbrun_<version>_amd64.deb
dbrun
```

Or extract `dbrun-<version>-linux-x64.tar.gz` and run `./dbrun`.

**macOS**

1. Download `dbrun-<version>-macos-arm64.zip` (Apple Silicon) or `-macos-x64.zip` (Intel) and
   unzip it.
2. Move `DB Run.app` to Applications. The app is not notarized, so on first launch right-click
   it and choose **Open**, or run `xattr -dr com.apple.quarantine "/Applications/DB Run.app"`.

Then pick a database in the sidebar, choose a version, click **Install**, then **Start**.

On Windows, closing the window only hides it to the tray; databases keep running. Choose **Quit**
(the icon in the sidebar or the tray menu) to stop completely. On Linux and macOS there is no tray
icon, so closing the window quits DB Run and stops the databases it started. Only one DB Run runs per config folder:
opening a second one brings the existing window forward.

| Engine | Default port | Authentication |
| --- | --- | --- |
| PostgreSQL | 5432 | user `postgres`, random password |
| MariaDB | 3306 | user `root`, random password |
| MySQL | 3307 | user `root`, random password |
| MongoDB | 27017 | none (`127.0.0.1` only) |
| Redis | 6379 | random `requirepass` |
| Qdrant | 6333 | no API key by default (`127.0.0.1` only) |
| Elasticsearch | 9200 | security off (`127.0.0.1` only) |
| ClickHouse | 8123 (native 9000) | user `default`, no password (`127.0.0.1` only) |
| Dolt | 3308 | user `root`, no password (`127.0.0.1` only) |
| DragonflyDB | 6380 | random `requirepass` |
| H2 | 9092 | user `sa`, no password (`127.0.0.1` only) |
| HSQLDB | 9001 | user `SA`, no password (`127.0.0.1` only) |
| InfluxDB | 8086 | set up in the web UI on first visit |
| Meilisearch | 7700 | random master key (`Authorization: Bearer`) |
| NATS Server | 4222 (monitor 8222) | none (`127.0.0.1` only) |
| Neo4j | 7687 (browser 7474) | user `neo4j`, random password |
| rqlite | 4001 | none (`127.0.0.1` only) |
| SurrealDB | 8000 | user `root`, random password |
| Typesense | 8108 | random API key |
| VictoriaMetrics | 8428 | none (`127.0.0.1` only) |
| Weaviate | 8080 (gRPC 50051) | random API key (`Authorization: Bearer`); gRPC and cluster ports listen on all interfaces |

Passwords and connection strings are on each database's **Connection** page. Every server only
listens on `127.0.0.1`.

## Command line

```text
dbrun <qdrant|postgres|mariadb|mongodb|redis|elasticsearch> <run | versions | install [version] | use <version> | remove <version>>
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
