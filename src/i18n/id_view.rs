//! Terjemahan Indonesia untuk `ui/view.rs`.
pub(super) const ENTRIES: &[(&str, &str)] = &[
    // Sidebar
    ("Light mode", "Mode terang"),
    ("Dark mode", "Mode gelap"),
    ("Local databases", "Database lokal"),
    ("Home", "Beranda"),
    ("Settings", "Pengaturan"),
    ("{running} running", "{running} aktif"),
    ("{installed} installed", "{installed} terpasang"),
    // Beranda dan kartu engine
    (
        "Install, run, and manage your local databases.",
        "Pasang, jalankan, dan kelola database lokal Anda.",
    ),
    ("Installing…", "Memasang…"),
    ("Install", "Pasang"),
    ("Not installed", "Belum terpasang"),
    ("Unavailable", "Tidak tersedia"),
    ("Running", "Aktif"),
    ("Stopped", "Mati"),
    ("Start", "Jalankan"),
    ("Stop", "Hentikan"),
    // Deskripsi engine
    (
        "Vector database for semantic search and AI embeddings.",
        "Vector database untuk pencarian semantik dan embedding AI.",
    ),
    (
        "Production-grade relational SQL database for web applications.",
        "Database SQL relasional standar produksi untuk aplikasi web.",
    ),
    (
        "Column-oriented analytics database for fast queries over large datasets.",
        "Database analitik berorientasi kolom untuk kueri cepat pada data besar.",
    ),
    (
        "MySQL-compatible SQL database with Git-style version control for data.",
        "Database SQL kompatibel MySQL dengan kontrol versi data ala Git.",
    ),
    (
        "Fast Redis-compatible in-memory data store.",
        "Penyimpanan data in-memory yang cepat dan kompatibel dengan Redis.",
    ),
    (
        "Lightweight Java SQL database with a TCP server.",
        "Database SQL Java yang ringan dengan server TCP.",
    ),
    (
        "Small, standards-compliant Java SQL database (HyperSQL).",
        "Database SQL Java yang kecil dan sesuai standar (HyperSQL).",
    ),
    (
        "Time series database for metrics, events, and sensor data.",
        "Database deret waktu untuk metrik, peristiwa, dan data sensor.",
    ),
    (
        "Fast, typo-tolerant search engine with a simple REST API.",
        "Mesin pencari cepat yang toleran salah ketik dengan REST API sederhana.",
    ),
    (
        "Lightweight messaging system with persistent streams (JetStream).",
        "Sistem pesan ringan dengan aliran data persisten (JetStream).",
    ),
    (
        "Graph database queried with Cypher for connected data.",
        "Database graf yang dikueri dengan Cypher untuk data yang saling terhubung.",
    ),
    (
        "Lightweight distributed SQLite database with an HTTP API.",
        "Database SQLite terdistribusi yang ringan dengan API HTTP.",
    ),
    (
        "Multi-model database for documents, graphs, and relational data.",
        "Database multi-model untuk dokumen, graf, dan data relasional.",
    ),
    (
        "Typo-tolerant search engine with an instant-search API.",
        "Mesin pencari toleran salah ketik dengan API pencarian instan.",
    ),
    (
        "Time series database and monitoring store compatible with Prometheus.",
        "Database deret waktu dan penyimpanan pemantauan yang kompatibel dengan Prometheus.",
    ),
    (
        "Vector database for semantic search and AI applications.",
        "Database vektor untuk pencarian semantik dan aplikasi AI.",
    ),
    ("Search databases", "Cari database"),
    (
        "No databases match your search.",
        "Tidak ada database yang cocok dengan pencarian.",
    ),
    (
        "The most widely used open-source relational SQL database.",
        "Database SQL relasional open source yang paling banyak dipakai.",
    ),
    (
        "SQL database compatible with the MySQL protocol and tooling.",
        "Database SQL yang kompatibel dengan protokol dan tooling MySQL.",
    ),
    (
        "BSON-based NoSQL document store with a flexible schema.",
        "Document store NoSQL berbasis BSON dengan skema fleksibel.",
    ),
    (
        "In-memory key-value store for caching, sessions, and message queues.",
        "In-memory key-value store untuk cache, sesi, dan message queue.",
    ),
    // Panel versi
    (
        "Install several versions side by side. Only the active version runs.",
        "Pasang beberapa versi berdampingan. Hanya satu versi aktif yang dijalankan.",
    ),
    (
        "Choose the version to install. You can add other versions at any time.",
        "Pilih versi yang ingin dipasang. Anda bisa menambah versi lain kapan saja.",
    ),
    (
        "This engine has no package for this computer.",
        "Engine ini belum punya paket untuk komputer ini.",
    ),
    ("Not available", "Tidak tersedia"),
    ("VERSION", "VERSI"),
    ("SIZE", "UKURAN"),
    ("ACTIONS", "AKSI"),
    ("Active", "Aktif"),
    ("Installed", "Terpasang"),
    ("Make active", "Jadikan aktif"),
    (
        "Stop the database to remove the active version",
        "Hentikan database untuk menghapus versi aktif",
    ),
    (
        "Make another version active before removing",
        "Jadikan versi lain aktif sebelum menghapus",
    ),
    ("Remove this version", "Hapus versi ini"),
    (
        "This version's binary is removed. Local data is kept.",
        "Binary versi ini dihapus. Data lokal tetap tersimpan.",
    ),
    (
        "The binary is removed and the engine is treated as not installed. Local data is kept.",
        "Binary dihapus dan engine dianggap belum terpasang. Data lokal tetap tersimpan.",
    ),
    ("Remove {engine} {version}?", "Hapus {engine} {version}?"),
    ("Cancel", "Batal"),
    ("Remove", "Hapus"),
    (
        "Data is stored separately per major version. Versions within one major share data, so installing another major never mixes with or opens data that is in use.",
        "Data disimpan terpisah per versi mayor. Versi dalam satu mayor berbagi data, jadi memasang mayor lain tidak mencampur atau membuka data yang sedang dipakai.",
    ),
    (
        "Data is stored separately per series (major.minor). Versions within one series share data, so installing another series never mixes with or opens data that is in use.",
        "Data disimpan terpisah per seri (mayor.minor). Versi dalam satu seri berbagi data, jadi memasang seri lain tidak mencampur atau membuka data yang sedang dipakai.",
    ),
    (
        "Downloading · {received} / {total} MiB",
        "Mengunduh · {received} / {total} MiB",
    ),
    ("Downloading · {received} MiB", "Mengunduh · {received} MiB"),
    ("Preparing binary…", "Menyiapkan binary…"),
    ("Ready to use", "Siap dipakai"),
    ("Installation progress", "Progres pemasangan"),
    // Pengaturan
    (
        "Hide to the system tray when the window is closed.",
        "Sembunyikan ke system tray saat jendela ditutup.",
    ),
    (
        "Keep the database daemon running in the background.",
        "Tetap jalankan daemon database di latar belakang.",
    ),
    (
        "Display preferences, background processes, and the configuration file.",
        "Preferensi tampilan, proses latar belakang, dan berkas konfigurasi.",
    ),
    ("Theme", "Tema tampilan"),
    (
        "Choose the interface color mode, without gradients.",
        "Pilih mode warna antarmuka tanpa gradasi.",
    ),
    ("Dark", "Gelap"),
    ("Light", "Terang"),
    (
        "Keep running in the background",
        "Tetap berjalan di latar belakang",
    ),
    ("Configuration location", "Lokasi konfigurasi"),
    ("Launch at startup", "Jalankan saat komputer menyala"),
    (
        "Open DB Run in the system tray when you sign in to Windows.",
        "Buka DB Run di system tray saat Anda masuk ke Windows.",
    ),
    (
        "Open DB Run when you sign in to this computer.",
        "Buka DB Run saat Anda masuk ke komputer ini.",
    ),
    (
        "Starts DB Run by itself each time you sign in, so your databases are ready without opening the app. It is off until you turn it on, and you can turn it off here at any time.",
        "Menjalankan DB Run sendiri setiap kali Anda masuk, sehingga database siap tanpa perlu membuka aplikasi. Fitur ini mati sampai Anda menyalakannya, dan bisa dimatikan di sini kapan saja.",
    ),
    (
        "DB Run will start when you sign in.",
        "DB Run akan berjalan saat Anda masuk.",
    ),
    (
        "DB Run will no longer start when you sign in.",
        "DB Run tidak lagi berjalan saat Anda masuk.",
    ),
    // Bentrok port
    (
        "Port {port} is used by another program",
        "Port {port} dipakai program lain",
    ),
    (
        "{program} (PID {pid}) is using this port, so {name} cannot start.",
        "{program} (PID {pid}) memakai port ini, sehingga {name} tidak bisa berjalan.",
    ),
    ("Stop that program", "Hentikan program itu"),
    ("Use a free port instead", "Pakai port bebas"),
    ("Yes, stop it and start", "Ya, hentikan lalu jalankan"),
    (
        "This closes {program} right away. Anything it has not saved can be lost. A database recovers by itself the next time it starts.",
        "Ini langsung menutup {program}. Yang belum disimpan bisa hilang. Database akan memulihkan diri saat dijalankan lagi.",
    ),
    (
        "Stopping the other program and starting {name}…",
        "Menghentikan program lain dan menjalankan {name}…",
    ),
    (
        "Looking for a free port for {name}…",
        "Mencari port bebas untuk {name}…",
    ),
    (
        "{name} started on port {port}.",
        "{name} berjalan di port {port}.",
    ),
    ("Appearance", "Tampilan"),
    ("Behavior", "Perilaku"),
    ("Files", "Berkas"),
    (
        "Where DB Run keeps its settings.",
        "Tempat DB Run menyimpan pengaturannya.",
    ),
    ("Copy", "Salin"),
    ("Quit DB Run", "Keluar DB Run"),
    // Halaman database
    ("Connection", "Koneksi"),
    ("Versions", "Versi"),
    ("Configuration", "Konfigurasi"),
    ("Logs & processes", "Log & Proses"),
    ("Resource usage", "Penggunaan sumber daya"),
    ("Updated every second", "Diperbarui tiap detik"),
    (
        "Database is stopped, only disk size is available",
        "Database mati, hanya ukuran disk yang tersedia",
    ),
    ("MEMORY", "MEMORI"),
    ("PROCESSES", "PROSES"),
    ("DATA ON DISK", "DATA DI DISK"),
    ("BINARY", "BINARI"),
    ("DISK READ", "BACA DISK"),
    ("DISK WRITE", "TULIS DISK"),
    ("Not required", "Tidak diperlukan"),
    (
        "Stop {name} first to change the port.",
        "Hentikan {name} terlebih dahulu untuk mengganti port.",
    ),
    (
        "Local port where the server listens for connections.",
        "Port lokal tempat server mendengarkan koneksi.",
    ),
    ("Save", "Simpan"),
    (
        "Start this database automatically when DB Run opens.",
        "Jalankan database ini otomatis saat DB Run dibuka.",
    ),
    ("Reset local data", "Reset data lokal"),
    (
        "Permanently delete the local data directory for this instance.",
        "Hapus permanen direktori data lokal untuk instance ini.",
    ),
    ("Delete data", "Hapus Data"),
    ("Delete {name} data?", "Hapus data {name}?"),
    (
        "All local data for this database will be permanently deleted.",
        "Semua data lokal untuk database ini akan dihapus permanen.",
    ),
    // Log dan grafik
    ("peak {peak} · scale {top}%", "puncak {peak} · skala {top}%"),
    (
        "peak {peak} · scale {scale}",
        "puncak {peak} · skala {scale}",
    ),
    ("newest on top", "terbaru di atas"),
    (
        "No log output yet. Start the instance to see logs.",
        "Belum ada output log. Jalankan instance untuk melihat log.",
    ),
    ("Dismiss message", "Tutup pesan"),
    ("3 minutes ago", "3 menit lalu"),
    ("now", "sekarang"),
    // Durasi
    ("{days} d {hours} h", "{days} hr {hours} jam"),
    ("{hours} h {minutes} min", "{hours} jam {minutes} mnt"),
    ("{minutes} min {secs} s", "{minutes} mnt {secs} dtk"),
    ("{seconds} s", "{seconds} dtk"),
    (
        "Search and analytics engine for full-text search and logs.",
        "Mesin pencarian dan analitik untuk pencarian teks penuh dan log.",
    ),
];
