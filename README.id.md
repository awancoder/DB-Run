# DB Run

[English](README.md) | **Bahasa Indonesia**

Database lokal portabel untuk Windows, Linux (Debian/Ubuntu), dan macOS: pasang, jalankan, dan
kelola **PostgreSQL, MariaDB, MongoDB, Redis, dan Qdrant** dari satu aplikasi, tanpa installer
terpisah dan tanpa Docker.
Dilengkapi penjelajah data, konsol kueri, cadangan, ikon tray, dan server **MCP** opsional supaya
agen AI (Claude Code, Cursor, VS Code, Codex) bisa membaca database lokal Anda dengan aman.

## Persyaratan dan platform yang didukung

| Platform | Paket | PostgreSQL | MariaDB | MongoDB | Redis | Qdrant |
| --- | --- | --- | --- | --- | --- | --- |
| Windows 10/11 x64 | `.zip` | ya | ya | ya | ya | ya |
| Linux x64 (Debian, Ubuntu, dan lainnya) | `.deb`, `.tar.gz` | ya | ya | ya | tidak | ya |
| Linux arm64 | `.deb`, `.tar.gz` | ya | tidak | ya | tidak | ya |
| macOS Apple Silicon | `.zip` (aplikasi) | ya | tidak | ya (7.0+) | tidak | ya |
| macOS Intel | `.zip` (aplikasi) | ya | tidak | ya (7.0+) | tidak | ya |

* Redis tidak menerbitkan binary resmi selain untuk Windows, dan MariaDB tidak menerbitkan binary
  untuk macOS maupun Linux arm64, jadi kombinasi itu tidak ditawarkan.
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
| MongoDB | 27017 | tanpa autentikasi (hanya `127.0.0.1`) |
| Redis | 6379 | `requirepass` acak |
| Qdrant | 6333 | tanpa API key bawaan (hanya `127.0.0.1`) |

Kata sandi dan string koneksi ada di halaman **Koneksi** tiap database. Semua server hanya
mendengarkan `127.0.0.1`.

## Baris perintah

```text
dbrun <qdrant|postgres|mariadb|mongodb|redis> <run | versions | install [versi] | use <versi> | remove <versi>>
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
