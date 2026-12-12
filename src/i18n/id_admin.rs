//! Terjemahan untuk administrasi database, cadangan (sisi inti), dan label pengaturan umum.
pub(super) const ENTRIES: &[(&str, &str)] = &[
    ("Manage", "Kelola"),
    ("Backups", "Cadangan"),
    ("Database name", "Nama database"),
    ("New password", "Kata sandi baru"),
    ("Search extensions", "Cari ekstensi"),
    ("Filter log", "Saring log"),
    ("Deleting backup…", "Menghapus cadangan…"),
    ("Backing up {name}…", "Mencadangkan {name}…"),
    ("Restoring {name}…", "Memulihkan {name}…"),
    ("Creating database {name}…", "Membuat database {name}…"),
    ("Deleting database {name}…", "Menghapus database {name}…"),
    (
        "Changing the {name} password…",
        "Mengganti kata sandi {name}…",
    ),
    ("Updating extension {name}…", "Memperbarui ekstensi {name}…"),
    ("Backup deleted.", "Cadangan dihapus."),
    (
        "Backup {file} created ({size}).",
        "Cadangan {file} dibuat ({size}).",
    ),
    (
        "{message} {name} is running again.",
        "{message} {name} berjalan kembali.",
    ),
    (
        "{name} restored from {file}. The previous data was saved as a safety backup.",
        "{name} dipulihkan dari {file}. Data sebelumnya disimpan sebagai cadangan pengaman.",
    ),
    (
        "Database {database} created.",
        "Database {database} dibuat.",
    ),
    (
        "Database {database} deleted.",
        "Database {database} dihapus.",
    ),
    ("{name} password changed.", "Kata sandi {name} diganti."),
    (
        "Extension {extension} enabled in {database}.",
        "Ekstensi {extension} diaktifkan di {database}.",
    ),
    (
        "Extension {extension} disabled in {database}.",
        "Ekstensi {extension} dinonaktifkan di {database}.",
    ),
    (
        "The backup contains an unsafe file path",
        "Cadangan berisi jalur berkas yang tidak aman",
    ),
    (
        "This database does not support this action",
        "Database ini tidak mendukung aksi tersebut",
    ),
    (
        "Stop the database before backing it up",
        "Hentikan database sebelum mencadangkannya",
    ),
    (
        "There is no data to back up yet",
        "Belum ada data untuk dicadangkan",
    ),
    (
        "A backup with this name already exists. Try again in a moment.",
        "Cadangan dengan nama ini sudah ada. Coba lagi sebentar lagi.",
    ),
    ("Invalid backup name", "Nama cadangan tidak valid"),
    (
        "Stop the database before restoring a backup",
        "Hentikan database sebelum memulihkan cadangan",
    ),
    (
        "This backup was made by a version with an incompatible data format",
        "Cadangan ini dibuat oleh versi dengan format data yang tidak kompatibel",
    ),
    (
        "The backup file was not found",
        "Berkas cadangan tidak ditemukan",
    ),
    (
        "Restore is only available for data folders managed by DB Run",
        "Pemulihan hanya tersedia untuk folder data yang dikelola DB Run",
    ),
    ("The backup is empty", "Cadangan kosong"),
    (
        "Restore failed ({error}). The previous data is kept at {path} ({restore})",
        "Pemulihan gagal ({error}). Data sebelumnya disimpan di {path} ({restore})",
    ),
    ("Start {name} first", "Jalankan {name} dulu"),
    ("{engine} command", "Perintah {engine}"),
    ("PostgreSQL command", "Perintah PostgreSQL"),
    (
        "Use only letters, digits, _ and - in the database name",
        "Gunakan hanya huruf, angka, _ dan - pada nama database",
    ),
    (
        "This database cannot be deleted",
        "Database ini tidak dapat dihapus",
    ),
    (
        "Start the database first to change its password",
        "Jalankan database dulu untuk mengganti kata sandinya",
    ),
    ("Invalid database name", "Nama database tidak valid"),
    (
        "The password must be 6 to 64 characters long",
        "Kata sandi harus 6 sampai 64 karakter",
    ),
    (
        "Use only letters, digits and . _ ~ - in the password",
        "Gunakan hanya huruf, angka, dan . _ ~ - pada kata sandi",
    ),
    ("Changing the Redis password", "Mengganti kata sandi Redis"),
    (
        "Redis did not accept the new password ({reply})",
        "Redis tidak menerima kata sandi baru ({reply})",
    ),
    ("Slow queries", "Query lambat"),
    ("Max clients", "Maks. klien"),
    (
        "Maximum number of clients connected at the same time.",
        "Jumlah maksimum klien yang terhubung bersamaan.",
    ),
    ("Idle timeout (seconds)", "Batas waktu diam (detik)"),
    (
        "Close a connection after this many idle seconds. 0 never closes idle connections.",
        "Tutup koneksi setelah diam selama sekian detik. 0 berarti koneksi diam tidak pernah ditutup.",
    ),
    ("Databases", "Database"),
    (
        "Number of numbered databases (SELECT 0 … SELECT n-1).",
        "Jumlah database bernomor (SELECT 0 … SELECT n-1).",
    ),
    ("Memory limit", "Batas memori"),
    (
        "Maximum memory Redis may use, for example 256mb or 2gb. Empty means no limit.",
        "Memori maksimum yang boleh dipakai Redis, misalnya 256mb atau 2gb. Kosong berarti tanpa batas.",
    ),
    ("Eviction policy", "Kebijakan penghapusan"),
    (
        "What Redis removes when the memory limit is reached.",
        "Apa yang dihapus Redis saat batas memori tercapai.",
    ),
    ("Append-only file", "Berkas append-only"),
    (
        "Log every write to disk so data survives a restart.",
        "Catat setiap penulisan ke disk agar data bertahan setelah restart.",
    ),
    ("Log level", "Level log"),
    (
        "How much Redis writes to its log.",
        "Seberapa banyak Redis menulis ke lognya.",
    ),
    ("Slow log threshold (µs)", "Ambang slow log (µs)"),
    (
        "Commands slower than this are recorded in the slow log. Read it with SLOWLOG GET.",
        "Perintah yang lebih lambat dari ini dicatat di slow log. Bacalah dengan SLOWLOG GET.",
    ),
    ("Password", "Kata sandi"),
    ("Max connections", "Maks. koneksi"),
    (
        "Maximum number of simultaneous client connections. Requires a restart.",
        "Jumlah maksimum koneksi klien bersamaan. Perlu restart.",
    ),
    ("Shared buffers", "Shared buffers"),
    (
        "Memory used for caching data, for example 256MB. About 25% of RAM is a common choice.",
        "Memori untuk cache data, misalnya 256MB. Sekitar 25% RAM adalah pilihan umum.",
    ),
    ("Work memory", "Memori kerja"),
    (
        "Memory for each sort or hash operation before spilling to disk, for example 16MB.",
        "Memori untuk tiap operasi sort atau hash sebelum meluber ke disk, misalnya 16MB.",
    ),
    ("Maintenance memory", "Memori pemeliharaan"),
    (
        "Memory for VACUUM and index builds, for example 128MB.",
        "Memori untuk VACUUM dan pembuatan indeks, misalnya 128MB.",
    ),
    ("Effective cache size", "Ukuran cache efektif"),
    (
        "Planner's estimate of the memory available for caching, for example 2GB.",
        "Perkiraan planner tentang memori yang tersedia untuk cache, misalnya 2GB.",
    ),
    ("Slow query log (ms)", "Log query lambat (ms)"),
    (
        "Log statements that run longer than this many milliseconds. 0 logs all, -1 disables.",
        "Catat perintah yang berjalan lebih lama dari sekian milidetik. 0 mencatat semua, -1 menonaktifkan.",
    ),
    ("Log statements", "Catat perintah"),
    (
        "Which SQL statements are written to the log.",
        "Perintah SQL mana yang ditulis ke log.",
    ),
    ("Log connections", "Catat koneksi"),
    (
        "Write each new connection to the log.",
        "Tulis setiap koneksi baru ke log.",
    ),
    ("Time zone", "Zona waktu"),
    (
        "Time zone for displaying timestamps, for example Asia/Jakarta or UTC.",
        "Zona waktu untuk menampilkan cap waktu, misalnya Asia/Jakarta atau UTC.",
    ),
    (
        "Maximum number of simultaneous client connections.",
        "Jumlah maksimum koneksi klien bersamaan.",
    ),
    ("InnoDB buffer pool", "InnoDB buffer pool"),
    (
        "Memory used to cache InnoDB data and indexes, for example 256M or 1G.",
        "Memori untuk cache data dan indeks InnoDB, misalnya 256M atau 1G.",
    ),
    ("Max packet size", "Ukuran paket maks."),
    (
        "Largest single query or row the server accepts, for example 64M.",
        "Query atau baris tunggal terbesar yang diterima server, misalnya 64M.",
    ),
    ("Character set", "Set karakter"),
    (
        "Default character set for new databases, for example utf8mb4.",
        "Set karakter bawaan untuk database baru, misalnya utf8mb4.",
    ),
    ("Collation", "Collation"),
    (
        "Default collation for new databases, for example utf8mb4_unicode_ci.",
        "Collation bawaan untuk database baru, misalnya utf8mb4_unicode_ci.",
    ),
    ("SQL mode", "Mode SQL"),
    (
        "Comma-separated SQL modes, for example STRICT_TRANS_TABLES,NO_ENGINE_SUBSTITUTION.",
        "Mode SQL dipisah koma, misalnya STRICT_TRANS_TABLES,NO_ENGINE_SUBSTITUTION.",
    ),
    (
        "Close a connection after this many idle seconds.",
        "Tutup koneksi setelah diam selama sekian detik.",
    ),
    ("Slow query log", "Log query lambat"),
    (
        "Record slow queries. Read them in the Logs & processes tab.",
        "Catat query yang lambat. Bacalah di tab Log & Proses.",
    ),
    (
        "Slow query threshold (seconds)",
        "Ambang query lambat (detik)",
    ),
    (
        "Queries slower than this are written to the slow query log.",
        "Query yang lebih lambat dari ini ditulis ke log query lambat.",
    ),
    ("Log verbosity", "Kerincian log"),
    (
        "0 logs informational messages only. Higher values add debug detail.",
        "0 hanya mencatat pesan informasi. Nilai lebih tinggi menambah detail debug.",
    ),
    ("Profiler", "Profiler"),
    (
        "off records nothing, slowOp records operations slower than the threshold, all records everything.",
        "off tidak mencatat apa pun, slowOp mencatat operasi yang lebih lambat dari ambang, all mencatat semuanya.",
    ),
    (
        "Slow operation threshold (ms)",
        "Ambang operasi lambat (ms)",
    ),
    (
        "Operations slower than this are logged as slow.",
        "Operasi yang lebih lambat dari ini dicatat sebagai lambat.",
    ),
    ("WiredTiger cache (GB)", "Cache WiredTiger (GB)"),
    (
        "Memory for the storage engine cache. Defaults to about half of RAM.",
        "Memori untuk cache mesin penyimpanan. Bawaannya sekitar setengah RAM.",
    ),
    (
        "Maximum number of simultaneous incoming connections.",
        "Jumlah maksimum koneksi masuk bersamaan.",
    ),
    (
        "How much Qdrant writes to its log.",
        "Seberapa banyak Qdrant menulis ke lognya.",
    ),
    ("Max request size (MB)", "Ukuran permintaan maks. (MB)"),
    (
        "Largest HTTP request body Qdrant accepts.",
        "Isi permintaan HTTP terbesar yang diterima Qdrant.",
    ),
    ("Worker threads", "Thread pekerja"),
    (
        "Number of HTTP worker threads. Empty uses the number of CPU cores.",
        "Jumlah thread pekerja HTTP. Kosong memakai jumlah inti CPU.",
    ),
    ("Allow CORS", "Izinkan CORS"),
    (
        "Let web pages from other origins call Qdrant directly.",
        "Izinkan halaman web dari origin lain memanggil Qdrant langsung.",
    ),
    ("Search threads", "Thread pencarian"),
    (
        "Threads used for a single search. 0 chooses automatically.",
        "Thread yang dipakai untuk satu pencarian. 0 memilih otomatis.",
    ),
    ("Disable telemetry", "Matikan telemetri"),
    (
        "Stop Qdrant from sending anonymous usage statistics.",
        "Hentikan Qdrant mengirim statistik pemakaian anonim.",
    ),
    // Elasticsearch
    ("Cluster name", "Nama klaster"),
    (
        "Name of the cluster this node belongs to.",
        "Nama klaster tempat node ini bergabung.",
    ),
    ("Create indices automatically", "Buat indeks otomatis"),
    (
        "Create an index when a document is written to one that does not exist.",
        "Buat indeks saat dokumen ditulis ke indeks yang belum ada.",
    ),
    ("Max request size", "Ukuran permintaan maks."),
    (
        "Largest HTTP request body Elasticsearch accepts, for example 100mb.",
        "Isi permintaan HTTP terbesar yang diterima Elasticsearch, misalnya 100mb.",
    ),
    ("Download GeoIP databases", "Unduh database GeoIP"),
    (
        "Let Elasticsearch download GeoIP databases from Elastic in the background.",
        "Izinkan Elasticsearch mengunduh database GeoIP dari Elastic di latar belakang.",
    ),
    (
        "DB Run sets the port and folders through the DBRUN_ES_ variables in this file. Keep them. Memory is set in config/jvm.options.d/dbrun.options.",
        "DB Run mengatur port dan folder lewat variabel DBRUN_ES_ di berkas ini. Biarkan apa adanya. Memori diatur di config/jvm.options.d/dbrun.options.",
    ),
];
