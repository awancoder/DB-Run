//! Terjemahan untuk tab Cadangan dan aksi cepat di tab Koneksi.
pub(super) const ENTRIES: &[(&str, &str)] = &[
    (
        "A backup is a zip of the whole data folder. {name} is stopped while it runs and started again afterwards.",
        "Cadangan adalah zip dari seluruh folder data. {name} dihentikan selama proses berjalan dan dijalankan lagi setelahnya.",
    ),
    ("Back up now", "Cadangkan sekarang"),
    ("No backups yet.", "Belum ada cadangan."),
    ("Safety copy", "Salinan pengaman"),
    ("Different version", "Versi berbeda"),
    ("Restore", "Pulihkan"),
    ("Delete", "Hapus"),
    (
        "Restore {name} from this backup?",
        "Pulihkan {name} dari cadangan ini?",
    ),
    (
        "The current data is saved as a safety backup first. {name} is stopped and started again if it is running.",
        "Data saat ini disimpan dulu sebagai cadangan pengaman. {name} dihentikan dan dijalankan lagi jika sedang berjalan.",
    ),
    ("Delete backup {name}?", "Hapus cadangan {name}?"),
    (
        "The backup file is permanently deleted.",
        "Berkas cadangan dihapus secara permanen.",
    ),
    ("Quick actions", "Aksi cepat"),
    ("Copy command", "Salin perintah"),
    ("Open terminal", "Buka terminal"),
    ("Open dashboard", "Buka dasbor"),
    (
        "The command includes the password for this local database.",
        "Perintah ini memuat kata sandi database lokal ini.",
    ),
    ("Live output", "Keluaran langsung"),
    ("Errors only", "Hanya galat"),
    ("Clear", "Bersihkan"),
    (
        "No slow queries recorded yet.",
        "Belum ada query lambat yang tercatat.",
    ),
    ("No matching log lines.", "Tidak ada baris log yang cocok."),
];
