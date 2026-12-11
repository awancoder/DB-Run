//! Terjemahan untuk tab Kelola (database, kata sandi, ekstensi) dan penyaring log.
pub(super) const ENTRIES: &[(&str, &str)] = &[
    (
        "Create or delete the databases on this server.",
        "Buat atau hapus database di server ini.",
    ),
    (
        "Start {name} to manage its databases.",
        "Jalankan {name} untuk mengelola databasenya.",
    ),
    ("Refresh", "Muat ulang"),
    ("System", "Sistem"),
    ("Delete database", "Hapus database"),
    ("Delete database {name}?", "Hapus database {name}?"),
    (
        "The database and all of its data will be permanently deleted.",
        "Database beserta seluruh datanya akan dihapus permanen.",
    ),
    ("Create database", "Buat database"),
    (
        "Set a new password for the {user} account.",
        "Atur kata sandi baru untuk akun {user}.",
    ),
    (
        "Set a new password for {name}.",
        "Atur kata sandi baru untuk {name}.",
    ),
    (
        "Start {name} to change its password.",
        "Jalankan {name} untuk mengganti kata sandinya.",
    ),
    (
        "Redis applies the change right away when it is running and saves it in its configuration file.",
        "Redis menerapkan perubahan langsung saat berjalan dan menyimpannya di berkas konfigurasinya.",
    ),
    ("Generate password", "Buat kata sandi"),
    ("Change password", "Ganti kata sandi"),
    (
        "Use 6–64 letters, digits or . _ ~ -.",
        "Gunakan 6–64 huruf, angka, atau . _ ~ -.",
    ),
    (
        "Could not generate a random password.",
        "Tidak dapat membuat kata sandi acak.",
    ),
    ("Extensions", "Ekstensi"),
    (
        "Turn PostgreSQL extensions on or off for one database.",
        "Aktifkan atau nonaktifkan ekstensi PostgreSQL untuk satu database.",
    ),
    (
        "Start {name} to manage its extensions.",
        "Jalankan {name} untuk mengelola ekstensinya.",
    ),
    ("No extensions found.", "Ekstensi tidak ditemukan."),
];
