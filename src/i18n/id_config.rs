//! Terjemahan untuk editor berkas konfigurasi.
pub(super) const ENTRIES: &[(&str, &str)] = &[
    (
        "This database has no editable configuration file",
        "Database ini tidak punya berkas konfigurasi yang bisa diedit",
    ),
    (
        "The configuration file is too large to edit here",
        "Berkas konfigurasi terlalu besar untuk diedit di sini",
    ),
    (
        "The configuration file is not valid UTF-8 text",
        "Berkas konfigurasi bukan teks UTF-8 yang valid",
    ),
    ("The data folder is invalid", "Folder data tidak valid"),
    (
        "DB Run sets the listen address and port on the command line, so they override this file.",
        "DB Run menetapkan alamat dan port lewat command line, sehingga keduanya menimpa isi berkas ini.",
    ),
    (
        "Keep the requirepass line: DB Run uses it to connect to and stop Redis. The port is set by DB Run and overrides this file.",
        "Pertahankan baris requirepass: DB Run memakainya untuk terhubung ke dan menghentikan Redis. Port ditetapkan DB Run dan menimpa isi berkas ini.",
    ),
    (
        "The HTTP port is set by DB Run and overrides this file.",
        "Port HTTP ditetapkan DB Run dan menimpa isi berkas ini.",
    ),
    (
        "DB Run sets the host, port and folders on the command line, so they override this file.",
        "DB Run menetapkan host, port, dan folder lewat command line, sehingga semuanya menimpa isi berkas ini.",
    ),
    (
        "DB Run sets the bind address, port and data path on the command line, so they override this file.",
        "DB Run menetapkan alamat bind, port, dan lokasi data lewat command line, sehingga semuanya menimpa isi berkas ini.",
    ),
    ("Configuration file", "Berkas konfigurasi"),
    ("Unsaved changes", "Belum disimpan"),
    ("Loading…", "Memuat…"),
    ("Open folder", "Buka folder"),
    ("Reset to default", "Reset ke bawaan"),
    ("Discard changes", "Buang perubahan"),
    ("Reset {name} configuration?", "Reset konfigurasi {name}?"),
    (
        "The file is replaced with the default configuration and your edits are lost.",
        "Berkas diganti dengan konfigurasi bawaan dan perubahan Anda hilang.",
    ),
    (
        "Changes take effect the next time {name} starts.",
        "Perubahan berlaku saat {name} dijalankan berikutnya.",
    ),
    (
        "Changes take effect when the database starts.",
        "Perubahan berlaku saat database dijalankan.",
    ),
    (
        "{name} configuration saved.",
        "Konfigurasi {name} disimpan.",
    ),
    (
        "{name} configuration saved. Restart {name} to apply the changes.",
        "Konfigurasi {name} disimpan. Jalankan ulang {name} agar perubahan berlaku.",
    ),
    (
        "{name} configuration reset to default.",
        "Konfigurasi {name} dikembalikan ke bawaan.",
    ),
    (
        "{name} configuration reset to default. Restart {name} to apply the changes.",
        "Konfigurasi {name} dikembalikan ke bawaan. Jalankan ulang {name} agar perubahan berlaku.",
    ),
];
