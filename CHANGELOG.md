# Changelog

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
