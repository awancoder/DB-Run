# Changelog

## 0.1.0

Rilis awal.

* Kelola PostgreSQL, MariaDB, MongoDB, Redis, dan Qdrant portabel di Windows: pasang banyak
  versi, jalankan/hentikan, port, cadangan dingin, konfigurasi, dan log.
* Penjelajah data per engine dan konsol kueri.
* Server MCP lokal (opsional) untuk agen AI dengan tiga tingkat izin.
* Ikon tray, "Jalankan saat komputer menyala", antarmuka Indonesia dan Inggris.
* Unduhan engine diverifikasi SHA-256; satu instance DB Run per folder konfigurasi.
* Exe aplikasi jendela (tanpa jendela console) dengan CRT statis: tidak butuh Visual C++
  Redistributable.
* Dibangun dengan gpui-kit 0.13 dan Rust 1.100 (dipatok lewat `rust-toolchain.toml`).
