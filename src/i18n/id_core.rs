//! Terjemahan Indonesia.
pub(super) const ENTRIES: &[(&str, &str)] = &[
    (
        "The {engine} configuration has no installed version",
        "Konfigurasi {engine} tidak memuat versi terpasang",
    ),
    (
        "Active version {engine} {version} is not in the list of installed versions",
        "Versi aktif {engine} {version} tidak ada di daftar versi terpasang",
    ),
    (
        "DB Run local folder not found",
        "Folder lokal DB Run tidak ditemukan",
    ),
    (
        "The download server returned status {status}",
        "Server unduhan memberikan status {status}",
    ),
    ("Download is incomplete", "Unduhan belum lengkap"),
    (
        "The downloaded file does not match its expected checksum (SHA-256 {actual}). It was discarded.",
        "Berkas yang diunduh tidak cocok dengan checksum yang diharapkan (SHA-256 {actual}). Berkas dibuang.",
    ),
    (
        "Not enough free disk space: {needed} MiB needed, {free} MiB available",
        "Ruang disk tidak cukup: butuh {needed} MiB, tersedia {free} MiB",
    ),
    (
        "The archive is larger than allowed",
        "Arsip lebih besar dari yang diizinkan",
    ),
    (
        "{name} is part of the operating system and cannot be stopped from DB Run.",
        "{name} bagian dari sistem operasi dan tidak bisa dihentikan dari DB Run.",
    ),
    (
        "Could not update launch at startup. {error}",
        "Pengaturan \"Jalankan saat komputer menyala\" gagal diperbarui. {error}",
    ),
    (
        "The destination folder already exists ({path})",
        "Folder tujuan sudah ada ({path})",
    ),
    (
        "Invalid file path in archive ({path})",
        "Lokasi berkas dalam arsip tidak valid ({path})",
    ),
    (
        "Unsupported file type in archive ({path})",
        "Jenis berkas dalam arsip tidak didukung ({path})",
    ),
    (
        "Engine {engine} is registered twice",
        "Engine {engine} terdaftar dua kali",
    ),
    (
        "{engine} {version} is not in the catalog",
        "{engine} {version} tidak ada di katalog",
    ),
    (
        "{engine} {version} is not installed",
        "{engine} {version} belum dipasang",
    ),
    (
        "Stop {engine} before removing the active version",
        "Hentikan {engine} sebelum menghapus versi aktif",
    ),
    (
        "Make another version active before removing this one",
        "Jadikan versi lain aktif sebelum menghapus versi ini",
    ),
    (
        "Only binaries managed by DB Run can be removed",
        "Hanya binary yang dikelola DB Run yang dapat dihapus",
    ),
    (
        "The version was released, but the folder {path} could not be deleted ({error})",
        "Versi dilepas, tetapi folder {path} belum terhapus ({error})",
    ),
    (
        "Stop {engine} before switching versions",
        "Hentikan {engine} sebelum mengganti versi",
    ),
    (
        "Stop the database before changing the port",
        "Hentikan database sebelum mengganti port",
    ),
    ("The database is not installed", "Database belum dipasang"),
    (
        "Stop the database before deleting its data",
        "Hentikan database sebelum menghapus data",
    ),
    (
        "Reset is only available for data folders managed by DB Run",
        "Reset hanya tersedia untuk folder data yang dikelola DB Run",
    ),
    (
        "The DB Run data folder points to another location",
        "Folder data DB Run mengarah ke lokasi lain",
    ),
    (
        "Reset failed ({error}). The previous data is kept at {path} ({restore})",
        "Reset gagal ({error}). Data lama tersimpan di {path} ({restore})",
    ),
    (
        "The data was reset. The temporary folder {path} could not be deleted ({error})",
        "Data telah direset. Folder sementara {path} belum terhapus ({error})",
    ),
    (
        "Failed to ask the database to stop ({error})",
        "Gagal meminta database berhenti ({error})",
    ),
    (
        "The database did not stop after {seconds} seconds. Forcing it to stop.",
        "Database belum berhenti setelah {seconds} detik. Menghentikan paksa.",
    ),
    (
        "Reconnected to the process that was already running (PID {pid}). Earlier logs are not available.",
        "Terhubung kembali ke proses yang sudah berjalan (PID {pid}). Log lama tidak tersedia.",
    ),
    (
        "Engine {engine} is not available",
        "Engine {engine} belum tersedia",
    ),
    ("DB Run is closing", "DB Run sedang ditutup"),
    ("Invalid data folder", "Folder data tidak valid"),
    (
        "The data folder is in use by another DB Run session or cannot be locked ({error})",
        "Folder data sedang digunakan oleh sesi DB Run lain atau tidak dapat dikunci ({error})",
    ),
    (
        "Database {engine} is not installed",
        "Database {engine} belum dipasang",
    ),
    (
        "Port {port} is already chosen for another database. Change the port in Settings.",
        "Port {port} sudah dipilih untuk database lain. Ganti port di Pengaturan.",
    ),
    (
        "DB Run cannot stop itself.",
        "DB Run tidak bisa menghentikan dirinya sendiri.",
    ),
    (
        "{name} is managed by DB Run. Stop it from its own page.",
        "{name} dikelola DB Run. Hentikan dari halamannya sendiri.",
    ),
    (
        "Port {port} is now used by {name}. Check the port again.",
        "Port {port} kini dipakai {name}. Periksa port itu lagi.",
    ),
    (
        "Port {port} is still in use. The program may need administrator rights to be stopped.",
        "Port {port} masih dipakai. Program itu mungkin butuh hak administrator untuk dihentikan.",
    ),
    (
        "No free port was found nearby. Choose a port yourself.",
        "Tidak ada port bebas di dekat sini. Pilih port sendiri.",
    ),
    (
        "Port {port} is also needed by {engine} and is being used by another application. Change the port in Settings.",
        "Port {port} juga dibutuhkan {engine} dan sedang dipakai aplikasi lain. Ganti port di Pengaturan.",
    ),
    (
        "Port {port} is being used by another application. Change the port in Settings.",
        "Port {port} sedang dipakai aplikasi lain. Ganti port di Pengaturan.",
    ),
    (
        "Port {port} cannot be used. Choose another port in Settings ({error}).",
        "Port {port} tidak bisa digunakan. Pilih port lain di Pengaturan ({error}).",
    ),
    (
        "Failed to read {source} ({error})",
        "Gagal membaca {source} ({error})",
    ),
    ("[hidden]", "[disembunyikan]"),
    (
        "{operation} failed ({status}). {detail}",
        "{operation} gagal ({status}). {detail}",
    ),
    (
        "Sending Ctrl+C to the database",
        "Pengiriman Ctrl+C ke database",
    ),
    ("Invalid database PID", "PID database tidak valid"),
    (
        "The database console is also used by another process",
        "Konsol database juga dipakai proses lain",
    ),
    (
        "Database shutdown is not available yet",
        "Shutdown database belum tersedia",
    ),
    (
        "The portable package for this engine is not available for this computer",
        "Paket portable engine ini tidak tersedia untuk komputer ini",
    ),
    (
        "This database needs glibc {needed} or newer (for example Debian 12 or Ubuntu 24.04). This computer has glibc {found}.",
        "Database ini butuh glibc {needed} atau lebih baru (misalnya Debian 12 atau Ubuntu 24.04). Komputer ini memakai glibc {found}.",
    ),
    (
        "MariaDB did not become ready during initialization",
        "MariaDB tidak siap selama inisialisasi",
    ),
    (
        "The archive contains more than one matching binary folder",
        "Arsip memuat lebih dari satu folder binary yang cocok",
    ),
    (
        "Incomplete binaries in the archive ({files})",
        "Binary tidak lengkap dalam arsip ({files})",
    ),
    (
        "The data folder already exists and is incomplete ({path})",
        "Folder data sudah ada dan belum lengkap ({path})",
    ),
    (
        "Database initialization did not produce the required data",
        "Inisialisasi database tidak menghasilkan data yang diperlukan",
    ),
    (
        "Could not read the database credentials at {path} ({error})",
        "Kredensial database tidak dapat dibaca di {path} ({error})",
    ),
    (
        "The local database credentials are invalid",
        "Kredensial database lokal tidak valid",
    ),
    (
        "The {engine} package is not available for {os} {arch}",
        "Paket {engine} tidak tersedia untuk {os} {arch}",
    ),
    (
        "The Qdrant package is not available for {os} {arch}",
        "Paket Qdrant belum tersedia untuk {os} {arch}",
    ),
    (
        "The {engine} data file (ibdata1) is in use by another process. Stop the other {engine} instance that uses this data folder, then try again.",
        "File data {engine} (ibdata1) sedang dipakai proses lain. Hentikan instance {engine} lain yang memakai folder data ini, lalu coba lagi.",
    ),
    ("MariaDB initialization", "Inisialisasi MariaDB"),
    ("MySQL initialization", "Inisialisasi MySQL"),
    ("Stopping {engine}", "Penghentian {engine}"),
    (
        "{engine} cannot open {path} for writing ({error}).",
        "{engine} tidak dapat membuka {path} untuk ditulis ({error}).",
    ),
    ("PostgreSQL initialization", "Inisialisasi PostgreSQL"),
    ("Stopping PostgreSQL", "Penghentian PostgreSQL"),
    ("Stopping Redis", "Penghentian Redis"),
    (
        "The Elasticsearch package is not available for {os} {arch}",
        "Paket Elasticsearch belum tersedia untuk {os} {arch}",
    ),
];
