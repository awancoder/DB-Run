# Changelog

## Unreleased

* Fourteen more engines: ClickHouse, Dolt, DragonflyDB, H2, HSQLDB, InfluxDB (OSS 2.x),
  Meilisearch, NATS Server, Neo4j Community, rqlite, SurrealDB, Typesense, VictoriaMetrics, and
  Weaviate. Each is defined by one table entry (download URL, pinned SHA-256, arguments, port) and
  run by one shared engine, so they install, start, stop, show connection details, open their web
  UI, and show logs like the others. They have no data browser or query console yet. Java engines
  (H2, HSQLDB, Neo4j) get their own Temurin 21 runtime.
* MySQL 8.4 LTS (Community Server, GPL-2.0) on Windows x64 and macOS Apple Silicon, on port 3307
  so it can run next to MariaDB. Same data browser, console, database tools, and MCP support as
  MariaDB. Not offered on Linux yet (Oracle ships `.tar.xz` only).
* The database list is sorted A to Z.
* Elasticsearch 9.6 and 8.19 on Windows x64, Linux (x64 and arm64), and macOS Apple Silicon:
  single-node, bound to `127.0.0.1`, security off, 512 MB heap. Data browser (indices,
  documents with a query-string filter, field mapping) and a Dev Tools style REST console; the
  MCP server can search it read-only.
* The database management tools (databases, password, extensions) moved from their own tab into
  the sidebar of the Data tab, in a more compact layout.

## 0.2.0

* Linux (Debian/Ubuntu, x64 and arm64) and macOS (Apple Silicon and Intel) builds, in addition
  to Windows. Releases ship `.deb` and `.tar.gz` for Linux and an ad-hoc signed `.app` in a `.zip`
  for macOS.
* Engine catalogs are now per platform, each archive pinned by SHA-256. PostgreSQL, MongoDB, and
  Qdrant run on all platforms; MariaDB on Linux x64; Redis on Windows only (no official binaries
  elsewhere).
* Archive extraction supports symbolic and hard links on Unix, and only when they stay inside
  the extraction folder.

## 0.1.0

Initial release.

* Manage portable PostgreSQL, MariaDB, MongoDB, Redis, and Qdrant on Windows: install multiple
  versions, start/stop, ports, cold backups, configuration, and logs.
* Per-engine data browser and query console.
* Local MCP server (optional) for AI agents with three permission levels.
* Tray icon, "Launch at startup", Indonesian and English interface.
* Engine downloads are verified with SHA-256; one DB Run instance per config folder.
* Windowed exe (no console window) with a static CRT: no Visual C++ Redistributable needed.
* Built with gpui-kit 0.13 and Rust 1.100 (pinned through `rust-toolchain.toml`).
