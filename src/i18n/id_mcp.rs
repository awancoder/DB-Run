//! Terjemahan Indonesia untuk server MCP: pengaturan, panduan, dan mode baca-saja.
pub(super) const ENTRIES: &[(&str, &str)] = &[
    // Penjelasan (ikon info)
    (
        "A small server that runs only on this computer. AI tools connect to it to look at your databases. Nothing is reachable from other computers.",
        "Server kecil yang hanya berjalan di komputer ini. Alat AI tersambung ke sana untuk melihat database Anda. Tidak bisa diakses dari komputer lain.",
    ),
    (
        "Like a door number on this computer. Change it only if another program already uses it.",
        "Seperti nomor pintu di komputer ini. Ubah hanya jika program lain sudah memakainya.",
    ),
    (
        "Decide how much the AI is allowed to do. Keep both off if you only want it to look at your data.",
        "Tentukan seberapa jauh AI boleh bertindak. Biarkan keduanya mati jika Anda hanya ingin AI melihat data.",
    ),
    (
        "Needed when you want the AI to fill, fix or clean up data for you. Includes creating and changing tables.",
        "Diperlukan jika Anda ingin AI mengisi, memperbaiki, atau merapikan data. Termasuk membuat dan mengubah tabel.",
    ),
    (
        "Needed when you want the AI to run your databases for you, such as starting them or making a backup. Gives it access to your passwords, so turn it on only when you need it.",
        "Diperlukan jika Anda ingin AI mengurus database, misalnya menjalankannya atau membuat cadangan. AI juga bisa melihat kata sandi Anda, jadi aktifkan hanya saat perlu.",
    ),
    (
        "A secret password for this server. Without it, other programs and websites on your computer cannot use the server. Put it in your AI client once; make a new one if it ever leaks.",
        "Kata sandi rahasia untuk server ini. Tanpanya, program dan situs lain di komputer Anda tidak bisa memakai server. Masukkan sekali ke klien AI; buat yang baru jika pernah bocor.",
    ),
    (
        "Copy the snippet into your AI tool's settings. It tells the tool where the server is and gives it the token.",
        "Salin cuplikan ke pengaturan alat AI Anda. Isinya memberi tahu alat itu di mana server berada dan memberinya token.",
    ),
    (
        "The actions the AI can call. Actions marked as needing management stay blocked until you allow management.",
        "Tindakan yang bisa dipanggil AI. Tindakan yang butuh pengelolaan tetap terblokir sampai Anda mengizinkan pengelolaan.",
    ),
    // Halaman MCP
    ("INTEGRATIONS", "INTEGRASI"),
    ("Server", "Server"),
    ("Enable MCP server", "Aktifkan server MCP"),
    (
        "Starts a local server that AI clients can connect to.",
        "Menjalankan server lokal yang bisa disambungi klien AI.",
    ),
    ("Permissions", "Izin"),
    ("MCP server", "Server MCP"),
    (
        "Let AI assistants such as Claude Code or Cursor read your local databases.",
        "Biarkan asisten AI seperti Claude Code atau Cursor membaca database lokal Anda.",
    ),
    ("Running at {url}", "Berjalan di {url}"),
    ("Allow data changes", "Izinkan perubahan data"),
    (
        "Off: the AI can only read. On: it can also insert, update and delete data.",
        "Mati: AI hanya bisa membaca. Aktif: AI juga bisa menambah, mengubah, dan menghapus data.",
    ),
    ("Port", "Port"),
    (
        "Local port the MCP server listens on.",
        "Port lokal tempat server MCP mendengarkan.",
    ),
    ("Access token", "Token akses"),
    (
        "Clients must send this token. Create a new one to cut off clients that still use the old one.",
        "Klien wajib mengirim token ini. Buat token baru untuk memutus klien yang masih memakai token lama.",
    ),
    ("Show", "Tampilkan"),
    ("Hide", "Sembunyikan"),
    ("New token", "Token baru"),
    // Panduan
    ("Connect an AI client", "Sambungkan klien AI"),
    (
        "Turn on the server above, choose your client, copy the snippet into it, and start the databases you want the AI to use.",
        "Aktifkan server di atas, pilih klien Anda, salin cuplikan ke sana, lalu jalankan database yang ingin dipakai AI.",
    ),
    (
        "Run this command in a terminal. It registers DB Run for all your projects.",
        "Jalankan perintah ini di terminal. DB Run akan terdaftar untuk semua proyek Anda.",
    ),
    (
        "Add this to ~/.cursor/mcp.json (all projects) or .cursor/mcp.json (one project), then restart Cursor.",
        "Tambahkan ini ke ~/.cursor/mcp.json (semua proyek) atau .cursor/mcp.json (satu proyek), lalu mulai ulang Cursor.",
    ),
    (
        "Add this to .vscode/mcp.json in your project, then start the server from the MCP view in VS Code.",
        "Tambahkan ini ke .vscode/mcp.json di proyek Anda, lalu jalankan server dari tampilan MCP di VS Code.",
    ),
    (
        "Needs Node.js. Add this to claude_desktop_config.json (Settings > Developer > Edit Config), then restart Claude Desktop.",
        "Butuh Node.js. Tambahkan ini ke claude_desktop_config.json (Settings > Developer > Edit Config), lalu mulai ulang Claude Desktop.",
    ),
    (
        "Add this to ~/.codex/config.toml, then restart Codex.",
        "Tambahkan ini ke ~/.codex/config.toml, lalu mulai ulang Codex.",
    ),
    ("What the AI can do", "Yang bisa dilakukan AI"),
    (
        "See which databases are installed and running, and your permissions.",
        "Lihat database yang terpasang dan aktif, serta izin Anda.",
    ),
    (
        "RAM, CPU, disk activity and size of each running database.",
        "RAM, CPU, aktivitas disk, dan ukuran tiap database yang berjalan.",
    ),
    (
        "Host, port and user for external clients (password hidden).",
        "Host, port, dan pengguna untuk klien luar (kata sandi disembunyikan).",
    ),
    (
        "Versions you can install, and which are installed.",
        "Versi yang bisa dipasang, dan mana yang sudah terpasang.",
    ),
    (
        "Recent server output and log files.",
        "Keluaran server terbaru dan berkas log.",
    ),
    (
        "List databases (or Redis db indexes) in an engine.",
        "Daftar database (atau indeks db Redis) di sebuah engine.",
    ),
    (
        "List tables, collections or keys.",
        "Daftar tabel, koleksi, atau key.",
    ),
    (
        "Show columns, types, indexes or key details.",
        "Tampilkan kolom, tipe, indeks, atau detail key.",
    ),
    (
        "Read a page of rows, documents or points.",
        "Baca satu halaman baris, dokumen, atau titik.",
    ),
    (
        "Run SQL, Redis or MongoDB commands (read-only unless you allow data changes).",
        "Jalankan perintah SQL, Redis, atau MongoDB (hanya baca kecuali Anda mengizinkan perubahan data).",
    ),
    ("List backups.", "Daftar cadangan."),
    ("List PostgreSQL extensions.", "Daftar ekstensi PostgreSQL."),
    (
        "Start, stop or restart a database.",
        "Jalankan, hentikan, atau mulai ulang database.",
    ),
    (
        "Install, remove or activate a version.",
        "Pasang, hapus, atau aktifkan sebuah versi.",
    ),
    (
        "Change the port or auto-start.",
        "Ubah port atau auto-start.",
    ),
    ("Create or drop a database.", "Buat atau hapus database."),
    (
        "Change the administrator password.",
        "Ganti kata sandi administrator.",
    ),
    (
        "Enable or disable a PostgreSQL extension.",
        "Aktifkan atau matikan ekstensi PostgreSQL.",
    ),
    (
        "Create, restore or delete a backup.",
        "Buat, pulihkan, atau hapus cadangan.",
    ),
    (
        "Read the configuration file and common settings, and reveal the password.",
        "Baca berkas konfigurasi dan pengaturan umum, serta tampilkan kata sandi.",
    ),
    (
        "Change settings, replace or reset the configuration file.",
        "Ubah pengaturan, ganti, atau reset berkas konfigurasi.",
    ),
    (
        "Delete all data of a stopped database.",
        "Hapus semua data database yang sedang berhenti.",
    ),
    (
        "Only with \"Allow management\"",
        "Hanya dengan \"Izinkan pengelolaan\"",
    ),
    ("Allow management", "Izinkan pengelolaan"),
    (
        "Off: the AI cannot change your databases. On: it can also start and stop them, install versions, create and drop databases, make backups, edit configuration and see passwords.",
        "Mati: AI tidak bisa mengubah database Anda. Aktif: AI juga bisa menjalankan dan menghentikannya, memasang versi, membuat dan menghapus database, membuat cadangan, mengubah konfigurasi, dan melihat kata sandi.",
    ),
    (
        "AI clients can now manage your databases.",
        "Klien AI sekarang bisa mengelola database Anda.",
    ),
    (
        "AI clients can no longer manage your databases.",
        "Klien AI tidak lagi bisa mengelola database Anda.",
    ),
    (
        "Keep the token secret: anyone who has it can read your databases while the server is on. DB Run only listens on this computer (127.0.0.1).",
        "Rahasiakan token: siapa pun yang memilikinya bisa membaca database Anda selama server aktif. DB Run hanya mendengarkan di komputer ini (127.0.0.1).",
    ),
    // Pesan hasil
    ("MCP server enabled.", "Server MCP diaktifkan."),
    ("MCP server disabled.", "Server MCP dimatikan."),
    (
        "AI clients can now change data.",
        "Klien AI sekarang bisa mengubah data.",
    ),
    (
        "AI clients are read-only again.",
        "Klien AI kembali hanya bisa membaca.",
    ),
    ("MCP port saved.", "Port MCP disimpan."),
    (
        "A new token was created. Update your AI clients with it.",
        "Token baru dibuat. Perbarui klien AI Anda dengan token ini.",
    ),
    (
        "The MCP server could not start on port {port} ({error}).",
        "Server MCP tidak bisa berjalan di port {port} ({error}).",
    ),
    (
        "Port {port} is reserved for the MCP server. Change it on the MCP page.",
        "Port {port} dipakai server MCP. Ganti di halaman MCP.",
    ),
    // Mode baca-saja
    (
        "Read-only mode: only SELECT, SHOW, EXPLAIN and similar statements are allowed. Allow data changes in DB Run Settings to run others.",
        "Mode baca-saja: hanya SELECT, SHOW, EXPLAIN, dan sejenisnya yang diizinkan. Izinkan perubahan data di Pengaturan DB Run untuk menjalankan yang lain.",
    ),
    (
        "Read-only mode: the command {name} is not allowed. Allow data changes in DB Run Settings to run it.",
        "Mode baca-saja: perintah {name} tidak diizinkan. Izinkan perubahan data di Pengaturan DB Run untuk menjalankannya.",
    ),
];
