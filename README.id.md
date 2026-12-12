# DB Run

[English](README.md) | **Bahasa Indonesia**

Database lokal portabel untuk Windows, Linux (Debian/Ubuntu), dan macOS: pasang, jalankan, dan
kelola **PostgreSQL, MariaDB, MySQL, MongoDB, Redis, Qdrant, Elasticsearch, ClickHouse, Dolt, DragonflyDB, H2, HSQLDB, InfluxDB, Meilisearch, NATS, Neo4j, rqlite, SurrealDB, Typesense, VictoriaMetrics, dan Weaviate** dari satu aplikasi, tanpa installer
terpisah dan tanpa Docker.
Dilengkapi penjelajah data, konsol kueri, cadangan, ikon tray, dan server **MCP** opsional supaya
agen AI (Claude Code, Cursor, VS Code, Codex) bisa membaca database lokal Anda dengan aman.

## Persyaratan dan platform yang didukung

Paket: Windows `.zip`; Linux `.deb` dan `.tar.gz`; macOS `.zip` (aplikasi).

| Engine | Windows x64 | Linux x64 | Linux arm64 | macOS Apple Silicon | macOS Intel | Lisensi |
| --- | --- | --- | --- | --- | --- | --- |
| PostgreSQL | ya | ya | ya | ya | ya | PostgreSQL License |
| MariaDB | ya | ya | tidak | tidak | tidak | GPL-2.0 |
| MySQL | ya | tidak | tidak | ya | tidak | GPL-2.0 |
| MongoDB | ya | ya | ya | ya (7.0+) | ya (7.0+) | SSPL-1.0 |
| Redis | ya | tidak | tidak | tidak | tidak | BSD-3-Clause / RSALv2 / SSPLv1 / AGPLv3 |
| Qdrant | ya | ya | ya | ya | ya | Apache-2.0 |
| Elasticsearch | ya | ya | ya | ya | tidak | ELv2 / SSPL / AGPL |
| ClickHouse | tidak | ya | ya | ya | ya | Apache-2.0 |
| Dolt | ya | ya | ya | ya | ya | Apache-2.0 |
| DragonflyDB | tidak | ya | ya | tidak | tidak | BSL-1.1 |
| H2 | ya | ya | ya | ya | ya | MPL-2.0 / EPL-1.0 |
| HSQLDB | ya | ya | ya | ya | ya | BSD-3-Clause |
| InfluxDB (OSS 2.x) | ya | ya | ya | tidak | tidak | MIT |
| Meilisearch | ya | ya | ya | ya | ya | MIT |
| NATS Server | ya | ya | ya | ya | ya | Apache-2.0 |
| Neo4j Community | ya | ya | ya | ya | ya | GPL-3.0 |
| rqlite | ya | ya | ya | tidak | tidak | MIT |
| SurrealDB | ya | ya | ya | ya | ya | BSL-1.1 |
| Typesense | tidak | ya | ya | ya | ya | GPL-3.0 |
| VictoriaMetrics | ya | ya | ya | ya | ya | Apache-2.0 |
| Weaviate | tidak | ya | ya | ya | ya | BSD-3-Clause |

* Redis tidak menerbitkan binary resmi selain untuk Windows, MariaDB tidak menerbitkan binary
  untuk macOS maupun Linux arm64, dan Elasticsearch tidak menerbitkan paket untuk macOS Intel,
  jadi kombinasi itu tidak ditawarkan.
* Engine mulai dari ClickHouse (semua kecuali tujuh yang pertama) bisa dipasang, dijalankan,
  dihentikan, dan dihubungi, serta menampilkan detail koneksi, tautan UI web, dan lognya, tetapi
  belum punya penjelajah data dan konsol kueri bawaan. Pakai klien atau UI web bawaan masing-masing.
* H2, HSQLDB, dan Neo4j butuh Java; DB Run memasang runtime Temurin 21 sendiri di sebelahnya,
  jadi tidak ada yang perlu dipasang di komputer.
* InfluxDB tidak menerbitkan build Windows setelah 2.7.11 dan tidak ada build macOS, jadi Windows
  memasang 2.7.11 dan Linux 2.10.3. SurrealDB, DragonflyDB, dan engine berlisensi BSL lainnya gratis
  dijalankan sendiri, tetapi baca lisensinya sebelum menawarkannya sebagai layanan.
* MySQL ditawarkan sebagai seri LTS 8.4. Oracle hanya menerbitkan paket Linux dalam bentuk
  `.tar.xz` yang belum bisa dibuka DB Run, dan tidak menerbitkan build macOS Intel untuk 8.4,
  jadi MySQL tidak ditawarkan di platform itu. Build macOS memerlukan macOS 15 atau lebih baru.
* Elasticsearch unduhannya besar (sekitar 700 sampai 900 MB, JDK sudah ikut) dan dijalankan dengan
  heap 512 MB (ubah di `config/jvm.options.d/dbrun.options` dalam folder datanya). Port baru
  terbuka beberapa detik setelah Anda menekan **Start**.
* PostgreSQL di Linux butuh glibc 2.36 atau lebih baru (Debian 12, Ubuntu 24.04, atau lebih baru).
  Ubuntu 22.04 terlalu lama untuk PostgreSQL, tetapi engine lainnya tetap berjalan.
* Koneksi internet diperlukan saat memasang sebuah versi database (arsipnya diunduh dari sumber
  resminya).
* Linux butuh sesi desktop dengan Vulkan (misalnya `mesa-vulkan-drivers`). Paket `.deb` sudah
  mendeklarasikan pustakanya; untuk `.tar.gz` pasang `libxkbcommon-x11-0`, `libwayland-client0`,
  `libvulkan1`, `libfontconfig1`, dan `libssl3`.
* Versi Linux dan macOS masih baru. Engine database diuji ujung ke ujung di mesin Linux dan macOS
  sungguhan lewat CI, tetapi jendela aplikasinya jauh lebih sedikit diuji dibanding di Windows.
  Mohon laporkan bila menemukan masalah.

## Pasang dan jalankan

**Windows**

1. Unduh `dbrun-<versi>-windows-x64.zip` dari halaman **Releases**, lalu ekstrak.
2. Cocokkan SHA-256 dengan berkas `.sha256` di halaman rilis:
   `Get-FileHash dbrun-<versi>-windows-x64.zip`.
3. Jalankan `dbrun.exe`. Windows SmartScreen dapat memperingatkan bila rilis belum ditandatangani
   (pilih *More info → Run anyway* setelah mencocokkan SHA-256).

**Debian / Ubuntu**

```text
sudo apt install ./dbrun_<versi>_amd64.deb
dbrun
```

Atau ekstrak `dbrun-<versi>-linux-x64.tar.gz` lalu jalankan `./dbrun`.

**macOS**

1. Unduh `dbrun-<versi>-macos-arm64.zip` (Apple Silicon) atau `-macos-x64.zip` (Intel), lalu
   ekstrak.
2. Pindahkan `DB Run.app` ke Applications. Aplikasi ini belum dinotarisasi, jadi saat pertama
   dibuka klik kanan lalu pilih **Open**, atau jalankan
   `xattr -dr com.apple.quarantine "/Applications/DB Run.app"`.

Lalu pilih database di sidebar, pilih versi, klik **Pasang**, kemudian **Jalankan**.

Di Windows, menutup jendela hanya menyembunyikannya ke tray; database tetap berjalan. Pilih **Keluar**
(ikon di sidebar atau menu tray) untuk berhenti sepenuhnya. Di Linux dan macOS tidak ada ikon tray,
jadi menutup jendela berarti keluar dari DB Run dan menghentikan database yang dijalankannya. Hanya satu DB Run yang berjalan per folder
konfigurasi: membuka yang kedua akan menampilkan jendela yang sudah ada.

| Engine | Port bawaan | Autentikasi |
| --- | --- | --- |
| PostgreSQL | 5432 | pengguna `postgres`, kata sandi acak |
| MariaDB | 3306 | pengguna `root`, kata sandi acak |
| MySQL | 3307 | pengguna `root`, kata sandi acak |
| MongoDB | 27017 | tanpa autentikasi (hanya `127.0.0.1`) |
| Redis | 6379 | `requirepass` acak |
| Qdrant | 6333 | tanpa API key bawaan (hanya `127.0.0.1`) |
| Elasticsearch | 9200 | keamanan dimatikan (hanya `127.0.0.1`) |
| ClickHouse | 8123 (native 9000) | user `default`, tanpa kata sandi (hanya `127.0.0.1`) |
| Dolt | 3308 | pengguna `root`, tanpa kata sandi (hanya `127.0.0.1`) |
| DragonflyDB | 6380 | `requirepass` acak |
| H2 | 9092 | pengguna `sa`, tanpa kata sandi (hanya `127.0.0.1`) |
| HSQLDB | 9001 | pengguna `SA`, tanpa kata sandi (hanya `127.0.0.1`) |
| InfluxDB | 8086 | diatur lewat UI web saat pertama dibuka |
| Meilisearch | 7700 | kunci utama acak (`Authorization: Bearer`) |
| NATS Server | 4222 (monitor 8222) | tanpa autentikasi (hanya `127.0.0.1`) |
| Neo4j | 7687 (browser 7474) | pengguna `neo4j`, kata sandi acak |
| rqlite | 4001 | tanpa autentikasi (hanya `127.0.0.1`) |
| SurrealDB | 8000 | pengguna `root`, kata sandi acak |
| Typesense | 8108 | API key acak |
| VictoriaMetrics | 8428 | tanpa autentikasi (hanya `127.0.0.1`) |
| Weaviate | 8080 (gRPC 50051) | API key acak (`Authorization: Bearer`); port gRPC dan klaster mendengarkan di semua antarmuka |

Kata sandi dan string koneksi ada di halaman **Koneksi** tiap database. Semua server hanya
mendengarkan `127.0.0.1`.

## Baris perintah

```text
dbrun <qdrant|postgres|mariadb|mongodb|redis|elasticsearch> <run | versions | install [versi] | use <versi> | remove <versi>>
```

`dbrun postgres run` memasang (bila perlu) dan menjalankan PostgreSQL di terminal, berhenti dengan
Enter atau Ctrl+C. Tanpa argumen, `dbrun` membuka antarmuka. `--startup` dipakai fitur
"Jalankan saat komputer menyala" untuk langsung bersembunyi di tray.

## Lokasi data

`%LOCALAPPDATA%\DBRun\` berisi `config\config.toml`, `data\binaries\` (server yang dipasang),
`data\databases\` (data), dan `data\backups\`. Setel `DBRUN_HOME=<folder>` untuk memindahkan
semuanya ke satu folder (instalasi portabel atau pengujian). Menghapus versi tidak menghapus data.

## Server MCP

Mati secara bawaan. Aktifkan di halaman **MCP**; di sana juga ada perintah siap salin untuk tiap
klien AI. Endpoint `http://127.0.0.1:7400/mcp` dengan header `Authorization: Bearer <token>`.

| Izin | Bawaan | Mengizinkan |
| --- | --- | --- |
| Baca | selalu | status, log, objek, isi data, `run_query` baca-saja |
| Izinkan perubahan data | mati | `run_query` yang menulis (DML/DDL) |
| Izinkan pengelolaan | mati | jalankan/hentikan, pasang/hapus versi, database, cadangan, konfigurasi, kata sandi, kredensial |

Baca [SECURITY.md](SECURITY.md) sebelum mengaktifkan izin tulis atau pengelolaan.

## Membangun dari source

Butuh Rust 1.100+ (`rust-toolchain.toml` memasangnya otomatis lewat rustup) dan toolchain MSVC. CRT dikaitkan statis (`.cargo/config.toml`), jadi exe tidak butuh Visual C++ Redistributable.

```text
cargo build --release --locked
cargo test --locked
```

Uji e2e yang memasang dan menjalankan server database sungguhan dilewati secara bawaan:

```text
set DBRUN_HOME=C:\tmp\dbrun-test
cargo test --test mcp_e2e -- --ignored --nocapture --test-threads=1
```

## Lisensi

[MIT](LICENSE). Komponen pihak ketiga: [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md). Server
database yang diunduh DB Run memiliki lisensinya sendiri (termasuk SSPL untuk MongoDB).
