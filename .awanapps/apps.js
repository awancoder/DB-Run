/**
 * ============================================================================
 * .awanapps / apps.js - Template Metadata Aplikasi untuk Awan Digitals
 * ============================================================================
 *
 * File ini berisi metadata aplikasi yang nantinya akan ditambahkan ke array
 * `apps.json` di root repositori `awanapps` (https://apps.awandigitals.com).
 *
 * Isi dengan data ASLI dari codebase project ini - jangan mengarang.
 * Setelah selesai, jalankan: `node .awanapps/validate.js`
 *
 * ----------------------------------------------------------------------------
 * PANDUAN PENGISIAN FIELD:
 * ----------------------------------------------------------------------------
 * 1. slug (WAJIB):
 *    - ID unik aplikasi dalam huruf kecil dan tanda strip (kebab-case).
 *    - Digunakan sebagai URL halaman detail: `https://apps.awandigitals.com/{slug}`
 *    - Contoh: "gerak", "coretan", "cookies-list-manager", "awan-pdf"
 *    - Pastikan belum dipakai app lain di `apps.json` repo awanapps.
 *
 * 2. name (WAJIB):
 *    - Objek multibahasa: `{ id: "Nama ID", en: "Nama EN" }`
 *    - Jika nama sama di kedua bahasa, isi nilai yang sama pada `id` dan `en`.
 *
 * 3. category (WAJIB, array string, minimal 1 elemen, misal: ["Productivity"]):
 *    - Kategori yang sudah dipakai di katalog:
 *      "Utilities", "Productivity", "Tools", "Education", "Developer Tool", "Game",
 *      "Design", "Health", "Health & Fitness", "Accounting", "Finance",
 *      "Social Media", "Marketing & Sales", "Video Editor", "Travel & Local", "Muslim"
 *    - Boleh memakai kategori baru. Badge kategori di UI tampil netral untuk semua nilai,
 *      jadi tidak ada CSS yang perlu ditambahkan. Ikon pill filter di beranda punya ikon
 *      cadangan untuk nilai baru, ikon khusus (opsional) ditambah di repo awanapps.
 *
 * 4. label (WAJIB, array string):
 *    - Platform aplikasi. Nilai yang sudah dipakai:
 *      - "Web App"
 *      - "Desktop"
 *      - "Mobile"
 *      - "Extension"
 *      - "Game"
 *    - Boleh lebih dari 1 nilai, misal: ["Extension", "Web App"]
 *    - Label baru boleh dipakai, badge-nya otomatis tampil netral.
 *
 * 5. description (WAJIB):
 *    - Menjelaskan fungsi dan fitur utama aplikasi. Ditulis dalam markdown dan dirender di halaman detail:
 *      kalimat pembuka dengan nama app **tebal**, lalu heading `##` dan poin `-` untuk fitur.
 *      Yang didukung: `##`/`###`, **bold**, *italic*, `kode`, link https, list `-` dan `1.`.
 *      Beri baris kosong setelah list.
 *    - Objek multibahasa: `{ id: "...", en: "..." }`
 *    - Tulis berdasarkan fitur yang BENAR-BENAR ada di codebase.
 *
 * 6. shortDescription (WAJIB):
 *    - Ringkasan singkat (1 kalimat padat, teks biasa tanpa markdown) untuk card listing di halaman utama.
 *    - Objek multibahasa: `{ id: "...", en: "..." }`
 *
 * 7. icon (WAJIB, boleh null):
 *    - Rekomendasi: path lokal di repo awanapps `/assets/logo/{slug}.png`
 *      (nama file mengikuti slug agar mudah dilacak).
 *    - Standar asset: PNG transparan, rasio 1:1 (rekomendasi 512x512 px),
 *      nantinya disalin ke `public/assets/logo/{slug}.png` di repo awanapps.
 *    - Boleh juga URL absolut `https://...` (misal favicon dari domain app sendiri).
 *    - Jika diisi `null` (atau gambar gagal dimuat), UI otomatis menampilkan
 *      kotak fallback berisi huruf inisial nama aplikasi - halaman tetap normal.
 *
 * 8. image (Opsional):
 *    - URL gambar banner / preview / screenshot (rasio 2:1 atau 16:9).
 *    - Dipakai sebagai `og:image` & `twitter:image` di halaman detail.
 *      Jika kosong, otomatis fallback ke `icon`.
 *    - Isi `null` atau hilangkan field-nya jika belum ada. JANGAN kirim
 *      URL placeholder (placehold.co) ke produksi.
 *
 * 9. Link Distribusi & Toko Aplikasi (Opsional, isi null / hilangkan jika tidak ada):
 *    - website        : URL landing page / live web app (misal: "https://nama-app.awandigitals.com")
 *    - googlePlay     : URL listing Google Play Store
 *    - appStore       : URL listing Apple App Store
 *    - download       : URL download installer langsung / GitHub Releases (desktop/APK)
 *    - chromeWebStore : URL listing Chrome Web Store (extension)
 *    - mozillaAddOn   : URL listing Firefox Add-ons (extension)
 *    - Semua URL harus diawali `https://`. Kartu "Unduh & Akses" di halaman
 *      detail hanya muncul kalau minimal salah satu dari link di atas terisi.
 *
 * 10. Link Komunitas (Opsional, isi null / hilangkan jika tidak ada):
 *     - facebookGroup   : URL grup Facebook komunitas
 *     - telegramChannel : URL channel Telegram resmi
 *     - telegramGroup   : URL grup diskusi Telegram
 *     - Section "Komunitas" hanya muncul kalau minimal salah satu terisi.
 *
 * 11. pricing (Opsional, string, default: "free"):
 *     - "free" (default) : Gratis - tidak perlu ditulis jika aplikasi gratis.
 *     - "ads"            : Berisi Iklan (tulis `"pricing": "ads"`).
 *     - "paid"           : Berbayar (tulis `"pricing": "paid"`).
 *
 * 12. is_access_login (Opsional, boolean, default: false):
 *     - Tulis `"is_access_login": true` HANYA jika aplikasi memerlukan akun/login.
 *     - Jika tanpa login, field ini tidak perlu ditulis (otomatis "Tanpa Login").
 *
 * 13. releaseDate (Opsional, boleh null):
 *     - Tanggal rilis versi publik, format "YYYY-MM-DD" (contoh: "2026-09-09").
 *     - Ambil dari tanggal rilis store / tag rilis git, bukan tanggal karangan.
 *
 * 14. privacyPolicyUrl (Opsional, default null):
 *     - "local"       : Isi kebijakan ditulis di field `privacyPolicy` (markdown, lihat nomor 16)
 *                       dan ikut disimpan di `apps.json` repo awanapps.
 *     - "https://..." : Tombol membuka tautan kebijakan eksternal di tab baru.
 *     - null / tidak ditulis : Halaman `/{slug}/privacy-policy` tetap ada tapi
 *                       memakai teks kebijakan generik Awan Digitals.
 *
 * 15. howToUseUrl (Opsional, default null):
 *     - "local"       : Isi panduan ditulis di field `howToUse` (markdown, lihat nomor 16).
 *     - "https://..." : Tombol membuka tautan panduan eksternal di tab baru.
 *     - null / tidak ditulis : Kartu panduan tidak ditampilkan, halaman
 *                       `/{slug}/how-to-use` mengembalikan 404 dan tidak masuk sitemap.
 *     - Sebagian besar app di katalog TIDAK memakai field ini - isi "local"
 *       hanya kalau memang menulis panduan di field `howToUse`.
 *
 * 16. privacyPolicy dan howToUse (WAJIB jika url-nya "local", hilangkan jika tidak):
 *     Bentuknya sama untuk keduanya:
 *       {
 *         "lastUpdated": { "id": "9 September 2026", "en": "September 9, 2026" },
 *         "content": { "id": "## 1. Judul\n\nIsi...", "en": "## 1. Title\n\nContent..." }
 *       }
 *     - `lastUpdated`: tanggal pembaruan, ditulis natural sesuai bahasanya.
 *     - `content`: teks markdown per bahasa. Satu string, pakai \n untuk baris baru.
 *     - Markdown yang didukung: `## Judul` / `### Sub judul`, **tebal**, *miring*, `kode`,
 *       link [teks](https://...), email [alamat](mailto:alamat), list "- item" dan "1. item".
 *       Paragraf dipisah baris kosong. BERI BARIS KOSONG SETELAH LIST, kalau tidak
 *       baris di bawahnya hilang.
 *     - Tiap pasal ditulis sebagai `## 1. Judul`. Jumlah pasal (`##`) di `id` dan `en`
 *       harus SAMA, karena kedua bahasa dikirim bersamaan dan pengguna bisa ganti bahasa
 *       tanpa reload.
 *     - Email dukungan: tulis di paragraf sendiri, `[support@awandigitals.com](mailto:support@awandigitals.com)`.
 *     - Khusus `howToUse`: video YouTube disisipkan dengan satu baris `@youtube[ID]` (HANYA
 *       11 karakter ID video, bukan URL). Tidak dirender di `privacyPolicy`.
 *     - Tulis dengan gaya manusia: langsung, spesifik, tanpa em dash, panah, emoji, atau klise AI.
 *
 *     PANDUAN PENTING UNTUK AI & DEVELOPER (privacyPolicy):
 *     - AKURASI LEGAL: Sesuaikan isi dengan apa yang BENAR-BENAR dilakukan aplikasi saat ini.
 *       Jangan menyalin klaim "100% offline" kalau kode ternyata melakukan request jaringan.
 *     - APLIKASI 100% OFFLINE: jelaskan data tidak dikirim ke server mana pun dan hanya tersimpan
 *       di perangkat (SharedPreferences, Room/SQLite, localStorage, IndexedDB, file lokal).
 *     - BROWSER EXTENSION: cantumkan izin dari `manifest.json` (`storage`, `tabs`, `activeTab`,
 *       `cookies`, `host_permissions`) beserta tujuannya.
 *     - MOBILE: cantumkan izin dari `AndroidManifest.xml` / iOS `Info.plist` beserta alasannya.
 *     - ADA AKUN/LOGIN, BACKEND, ATAU SINKRONISASI: jelaskan data apa yang dikirim, ke mana, dan
 *       cara menghapus akun/datanya. Pastikan `is_access_login: true`.
 *     - ADA ANALYTICS / ADS: sebut pihak ketiganya (Google Analytics, Firebase, AdMob) dan
 *       selaraskan dengan `pricing: "ads"`. Jika TIDAK ADA, nyatakan secara tegas.
 *     - Struktur pasal di template hanya kerangka umum, tambah atau kurangi sesuai aplikasi.
 *
 *     Contoh `howToUse` (isi hanya jika howToUseUrl "local"):
 *       "howToUse": {
 *         "lastUpdated": { "id": "9 September 2026", "en": "September 9, 2026" },
 *         "content": {
 *           "id": "## 1. Instalasi\n\nLangkah instalasi...\n\n@youtube[dQw4w9WgXcQ]",
 *           "en": "## 1. Installation\n\nInstallation steps...\n\n@youtube[dQw4w9WgXcQ]"
 *         }
 *       }
 * ============================================================================
 */

export default [
  {
    "slug": "db-run",
    "name": {
      "id": "DB Run",
      "en": "DB Run"
    },
    "category": ["Developer Tool"],
    "label": [
      "Desktop"
    ],
    "description": {
      "id": [
        "**DB Run** adalah pengelola database lokal portabel untuk Windows, Linux (Debian/Ubuntu), dan macOS. Pasang dan jalankan 21 database dari satu aplikasi, mulai dari PostgreSQL, MySQL, MariaDB, MongoDB, Redis, Qdrant, dan Elasticsearch sampai ClickHouse, Neo4j, SurrealDB, Meilisearch, dan lainnya, tanpa installer terpisah dan tanpa Docker.",
        "",
        "## Mengelola engine",
        "- Pasang beberapa versi tiap engine berdampingan, lalu pindah versi dengan satu klik",
        "- Jalankan dan hentikan database, ganti port, edit file konfigurasi, dan baca lognya",
        "- Arsip server diunduh dari sumber resmi tiap engine dan dicocokkan dengan **SHA-256** sebelum diekstrak",
        "- Server hanya mendengarkan `127.0.0.1` (pengecualian: Weaviate, lihat bagian Perlu diketahui). PostgreSQL, MySQL, MariaDB, dan Redis memakai kata sandi acak, dan SurrealDB, DragonflyDB, Typesense, Meilisearch, serta Weaviate memakai kunci acak. String koneksinya ada di halaman Koneksi",
        "",
        "## Bekerja dengan data",
        "- **Penjelajah data** dan **konsol kueri** untuk PostgreSQL, MySQL, MariaDB, MongoDB, Redis, Qdrant, dan Elasticsearch. Engine lainnya dikelola dari DB Run (pasang, jalankan, koneksi, log, cadangan) tetapi belum punya penjelajah data",
        "- Cadangan dan pemulihan",
        "- Grafik pemakaian RAM, CPU, dan disk dari database yang sedang jalan",
        "- Ikon tray (Windows), opsi jalan otomatis saat komputer menyala, dan perintah `dbrun` di terminal",
        "",
        "## Untuk agen AI",
        "Server **MCP** bersifat opsional dan mati secara bawaan. Setelah diaktifkan, Claude Code, Cursor, VS Code, atau Codex bisa membaca database lokal Anda. Ada tiga tingkat izin: baca (bawaan), ubah data, dan kelola engine. Dua yang terakhir mati sampai Anda menyalakannya sendiri, dan halaman MCP menyediakan perintah siap salin untuk tiap klien.",
        "",
        "## Perlu diketahui",
        "Tersedia untuk Windows 10/11 x64, Linux (x64 dan arm64), dan macOS (Apple Silicon dan Intel). Tidak semua database ada di semua platform: Redis hanya di Windows, MariaDB hanya di Windows dan Linux x64, MySQL hanya di Windows dan macOS Apple Silicon, Elasticsearch tidak ada untuk macOS Intel, ClickHouse, Typesense, dan Weaviate hanya di Linux dan macOS, DragonflyDB hanya di Linux, dan rqlite hanya di Windows dan Linux. Antarmuka tersedia dalam bahasa Indonesia dan Inggris. MongoDB, Qdrant, Elasticsearch, ClickHouse, Dolt, H2, HSQLDB, NATS, rqlite, dan VictoriaMetrics berjalan tanpa autentikasi (hanya di `127.0.0.1`). Weaviate tidak bisa membatasi port gRPC dan kluster-nya ke `127.0.0.1`, jadi ia dikunci dengan kunci API acak dan port data kluster (7947) tetap terbuka di semua antarmuka. Di Windows, PostgreSQL menolak start jika DB Run dijalankan dengan hak administrator. Rilis yang belum ditandatangani bisa memicu peringatan SmartScreen atau Gatekeeper."
      ].join("\n"),
      "en": [
        "**DB Run** is a portable local database manager for Windows, Linux (Debian/Ubuntu), and macOS. Install and run 21 databases from one app, from PostgreSQL, MySQL, MariaDB, MongoDB, Redis, Qdrant, and Elasticsearch to ClickHouse, Neo4j, SurrealDB, Meilisearch, and more, with no separate installers and no Docker.",
        "",
        "## Managing engines",
        "- Install several versions of each engine side by side and switch between them with one click",
        "- Start and stop databases, change ports, edit config files, and read the logs",
        "- Server archives are downloaded from each engine's official source and checked against a **SHA-256** before they are unpacked",
        "- Servers only listen on `127.0.0.1` (exception: Weaviate, see Good to know). PostgreSQL, MySQL, MariaDB, and Redis get random passwords, and SurrealDB, DragonflyDB, Typesense, Meilisearch, and Weaviate get random keys. The connection strings are on the Connection page",
        "",
        "## Working with data",
        "- A **data browser** and a **query console** for PostgreSQL, MySQL, MariaDB, MongoDB, Redis, Qdrant, and Elasticsearch. The other engines are managed from DB Run (install, run, connection details, logs, backup) but have no data browser yet",
        "- Backup and restore",
        "- RAM, CPU, and disk graphs for the databases that are running",
        "- Tray icon (Windows), an option to launch at startup, and a `dbrun` command for the terminal",
        "",
        "## For AI agents",
        "The **MCP** server is optional and off by default. Once enabled, Claude Code, Cursor, VS Code, or Codex can read your local databases. There are three permission levels: read (default), change data, and manage engines. The last two stay off until you turn them on yourself, and the MCP page has copy-ready setup commands for each client.",
        "",
        "## Good to know",
        "Available for Windows 10/11 x64, Linux (x64 and arm64), and macOS (Apple Silicon and Intel). Not every database exists on every platform: Redis is Windows only, MariaDB is Windows and Linux x64 only, MySQL is Windows and Apple Silicon macOS only, Elasticsearch is not offered on Intel Macs, ClickHouse, Typesense, and Weaviate are Linux and macOS only, DragonflyDB is Linux only, and rqlite is Windows and Linux only. The interface comes in Indonesian and English. MongoDB, Qdrant, Elasticsearch, ClickHouse, Dolt, H2, HSQLDB, NATS, rqlite, and VictoriaMetrics run without authentication (on `127.0.0.1` only). Weaviate cannot restrict its gRPC and cluster ports to `127.0.0.1`, so it is locked with a random API key and its cluster data port (7947) stays open on all interfaces. On Windows, PostgreSQL refuses to start when DB Run runs with administrator rights. Unsigned releases can trigger a SmartScreen or Gatekeeper warning."
      ].join("\n")
    },
    "shortDescription": {
      "id": "Pasang dan kelola 21 database lokal (PostgreSQL, MySQL, MongoDB, Redis, Elasticsearch, ClickHouse, dan lainnya) di Windows, Linux, dan macOS tanpa Docker, dengan server MCP untuk agen AI.",
      "en": "Install and manage 21 local databases (PostgreSQL, MySQL, MongoDB, Redis, Elasticsearch, ClickHouse, and more) on Windows, Linux, and macOS without Docker, with an MCP server for AI agents."
    },
    "icon": "/assets/logo/db-run.png",
    "image": null,
    "website": "https://github.com/awancoder/DB-Run",
    "googlePlay": null,
    "appStore": null,
    "download": "https://github.com/awancoder/DB-Run/releases/latest",
    "mozillaAddOn": null,
    "chromeWebStore": null,
    "facebookGroup": null,
    "telegramChannel": null,
    "telegramGroup": null,
    "releaseDate": "2026-12-11",
    "privacyPolicyUrl": "local",
    "privacyPolicy": {
      "lastUpdated": {
        "id": "13 Desember 2026",
        "en": "December 13, 2026"
      },
      "content": {
        "id": [
          "## 1. Gambaran Umum",
          "",
          "DB Run dibuat oleh Awan Digitals dan berjalan sepenuhnya di komputer Windows Anda. Aplikasi ini tidak punya server, akun, atau backend milik kami. Data database Anda tidak pernah dikirim ke Awan Digitals.",
          "",
          "## 2. Data yang Disimpan di Perangkat Anda",
          "",
          "Semuanya berada di `%LOCALAPPDATA%\\DBRun\\`, atau di folder yang Anda tentukan lewat variabel `DBRUN_HOME`:",
          "",
          "- Pengaturan aplikasi (bahasa, tema, port, pilihan versi) di `config\\config.toml`.",
          "- Server database yang Anda pasang, data database Anda, dan berkas cadangan di folder `data`.",
          "- Kata sandi database yang dibuat otomatis, disimpan sebagai teks biasa di berkas `.dbrun-password` pada folder data tiap database. Berkas ini ikut masuk ke cadangan.",
          "- Token server MCP (jika Anda mengaktifkannya), disimpan sebagai teks biasa di `config.toml`.",
          "",
          "Karena disimpan sebagai teks biasa, lindungi profil Windows Anda dan perlakukan berkas cadangan sebagai rahasia. Menghapus folder tersebut menghapus semua data ini secara permanen.",
          "",
          "## 3. Koneksi Jaringan",
          "",
          "DB Run hanya membuka koneksi keluar saat Anda memasang sebuah versi database. Arsip server diunduh lewat HTTPS dari sumbernya, lalu dicocokkan dengan SHA-256 sebelum diekstrak:",
          "",
          "- PostgreSQL dari `get.enterprisedb.com` (Windows) atau dari rilis GitHub proyek `theseus-rs/postgresql-binaries` (Linux dan macOS).",
          "- MariaDB dari `archive.mariadb.org`.",
          "- MongoDB dari `fastdl.mongodb.org`.",
          "- Qdrant dari rilis GitHub proyek Qdrant, dan Redis dari rilis GitHub proyek `redis-windows`.",
          "- Elasticsearch dari `artifacts.elastic.co`, dan MySQL dari `cdn.mysql.com`.",
          "- Neo4j dari `dist.neo4j.org`, InfluxDB dari `dl.influxdata.com`, Typesense dari `dl.typesense.org`, dan HSQLDB dari `repo1.maven.org`.",
          "- ClickHouse, Dolt, DragonflyDB, H2, Meilisearch, NATS Server, rqlite, SurrealDB, VictoriaMetrics, dan Weaviate dari rilis GitHub proyek masing-masing.",
          "- Untuk engine berbasis Java (H2, HSQLDB, Neo4j), runtime Eclipse Temurin 21 dari rilis GitHub proyek `adoptium/temurin21-binaries`.",
          "",
          "Server-server itu menerima alamat IP dan permintaan unduhan Anda seperti situs web pada umumnya, dan memiliki kebijakan privasinya sendiri. DB Run tidak mengirim data pemakaian, data database, atau identitas Anda ke mana pun.",
          "",
          "## 4. Server Database dan Server MCP Lokal",
          "",
          "Semua server database dan server MCP hanya mendengarkan `127.0.0.1`, sehingga tidak bisa dijangkau dari komputer lain. Satu pengecualian: Weaviate (Linux dan macOS) tidak bisa membatasi port gRPC dan kluster-nya ke `127.0.0.1`, jadi akses ke REST dan gRPC-nya dikunci dengan kunci API acak. Server MCP mati secara bawaan dan memakai token bearer. Izin untuk mengubah data dan izin untuk mengelola engine terpisah dan juga mati secara bawaan.",
          "",
          "Jika Anda menyambungkan agen AI ke server MCP, isi database yang bisa dibaca agen itu mengikuti kebijakan privasi agen atau layanan AI yang Anda pakai. Itu di luar kendali DB Run.",
          "",
          "## 5. Izin dan Perubahan pada Sistem",
          "",
          "DB Run tidak meminta hak administrator. Aplikasi ini melakukan hal berikut pada sistem Anda:",
          "",
          "- Menjalankan proses server database dan, di Windows, menampilkan ikon di tray.",
          "- Membuka port lokal untuk database yang Anda jalankan (bawaan 5432, 3306, 27017, 6379, 6333, dan port bawaan engine lainnya) dan untuk server MCP (bawaan 7400).",
          "- Hanya jika Anda menyalakan opsi \"Jalankan saat komputer menyala\": menambahkan entri `DBRun` pada kunci Run milik pengguna di registri (Windows), berkas `dbrun.desktop` di `~/.config/autostart` (Linux), atau berkas `.plist` di `~/Library/LaunchAgents` (macOS). Matikan opsi itu untuk mencabutnya.",
          "",
          "## 6. Analitik dan Iklan",
          "",
          "DB Run tidak memakai analitik, pelacak, laporan crash otomatis, maupun SDK iklan. Aplikasi ini gratis dan tidak memerlukan login.",
          "",
          "## 7. Privasi Anak",
          "",
          "DB Run adalah alat untuk pengembang dan tidak ditujukan bagi anak di bawah 13 tahun. Kami tidak mengumpulkan informasi pribadi dari siapa pun.",
          "",
          "## 8. Perubahan Kebijakan Privasi",
          "",
          "Jika perilaku aplikasi berubah, misalnya menambah koneksi jaringan baru, kebijakan ini akan diperbarui di halaman ini dengan tanggal pembaruan yang baru.",
          "",
          "## 9. Hubungi Kami",
          "",
          "Pertanyaan atau masukan soal kebijakan ini bisa dikirim ke:",
          "",
          "[support@awandigitals.com](mailto:support@awandigitals.com)"
        ].join("\n"),
        "en": [
          "## 1. Overview",
          "",
          "DB Run is made by Awan Digitals and runs entirely on your Windows computer. It has no server, accounts, or backend of ours. Your database contents are never sent to Awan Digitals.",
          "",
          "## 2. Data Stored on Your Device",
          "",
          "Everything lives in `%LOCALAPPDATA%\\DBRun\\`, or in the folder you set with the `DBRUN_HOME` variable:",
          "",
          "- App settings (language, theme, ports, selected versions) in `config\\config.toml`.",
          "- The database servers you install, your database data, and backup files under the `data` folder.",
          "- Generated database passwords, saved as plain text in a `.dbrun-password` file inside each database's data folder. This file is included in backups.",
          "- The MCP server token (if you enable it), saved as plain text in `config.toml`.",
          "",
          "Because these are stored as plain text, protect your Windows profile and treat backup files as secrets. Deleting that folder permanently removes all of this data.",
          "",
          "## 3. Network Connections",
          "",
          "DB Run only makes outgoing connections when you install a database version. The server archive is downloaded over HTTPS from its source and checked against a SHA-256 before it is unpacked:",
          "",
          "- PostgreSQL from `get.enterprisedb.com` (Windows) or from the GitHub releases of the `theseus-rs/postgresql-binaries` project (Linux and macOS).",
          "- MariaDB from `archive.mariadb.org`.",
          "- MongoDB from `fastdl.mongodb.org`.",
          "- Qdrant from the Qdrant project's GitHub releases, and Redis from the `redis-windows` project's GitHub releases.",
          "- Elasticsearch from `artifacts.elastic.co`, and MySQL from `cdn.mysql.com`.",
          "- Neo4j from `dist.neo4j.org`, InfluxDB from `dl.influxdata.com`, Typesense from `dl.typesense.org`, and HSQLDB from `repo1.maven.org`.",
          "- ClickHouse, Dolt, DragonflyDB, H2, Meilisearch, NATS Server, rqlite, SurrealDB, VictoriaMetrics, and Weaviate from their own projects' GitHub releases.",
          "- For the Java-based engines (H2, HSQLDB, Neo4j), the Eclipse Temurin 21 runtime from the `adoptium/temurin21-binaries` GitHub releases.",
          "",
          "Those servers see your IP address and download request like any website would, and have their own privacy policies. DB Run does not send usage data, database contents, or your identity anywhere.",
          "",
          "## 4. Local Database and MCP Servers",
          "",
          "Every database server and the MCP server only listen on `127.0.0.1`, so other computers cannot reach them. One exception: Weaviate (Linux and macOS) cannot restrict its gRPC and cluster ports to `127.0.0.1`, so its REST and gRPC access is locked with a random API key. The MCP server is off by default and requires a bearer token. The permission to change data and the permission to manage engines are separate and also off by default.",
          "",
          "If you connect an AI agent to the MCP server, what that agent does with the database contents it can read is governed by the privacy policy of the agent or AI service you use. That is outside DB Run's control.",
          "",
          "## 5. Permissions and System Changes",
          "",
          "DB Run does not ask for administrator rights. On your system it does the following:",
          "",
          "- Runs database server processes and, on Windows, shows a tray icon.",
          "- Opens local ports for the databases you run (defaults 5432, 3306, 27017, 6379, 6333, and the other engines' own default ports) and for the MCP server (default 7400).",
          "- Only if you turn on the launch-at-startup option: adds a `DBRun` entry to the per-user Run key in the registry (Windows), a `dbrun.desktop` file in `~/.config/autostart` (Linux), or a `.plist` file in `~/Library/LaunchAgents` (macOS). Turn the option off to remove it.",
          "",
          "## 6. Analytics and Ads",
          "",
          "DB Run uses no analytics, trackers, automatic crash reports, or advertising SDKs. The app is free and needs no sign-in.",
          "",
          "## 7. Children's Privacy",
          "",
          "DB Run is a developer tool and is not aimed at children under 13. We do not collect personal information from anyone.",
          "",
          "## 8. Changes to This Policy",
          "",
          "If the app's behavior changes, for example by adding a new network connection, this policy will be updated on this page with a new date.",
          "",
          "## 9. Contact Us",
          "",
          "Questions or feedback about this policy can be sent to:",
          "",
          "[support@awandigitals.com](mailto:support@awandigitals.com)"
        ].join("\n")
      }
    },
    "howToUseUrl": null
  }
];
