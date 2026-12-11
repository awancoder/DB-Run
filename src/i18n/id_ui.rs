//! Terjemahan Indonesia.
pub(super) const ENTRIES: &[(&str, &str)] = &[
    // main.rs (CLI)
    (
        "Usage: dbrun <qdrant|postgres|mariadb|mongodb|redis> <run | versions | install [version] | use <version> | remove <version>>.",
        "Gunakan dbrun <qdrant|postgres|mariadb|mongodb|redis> <run | versions | install [versi] | use <versi> | remove <versi>>.",
    ),
    (
        "Failed to load the DB Run configuration at {path} ({error})",
        "Gagal memuat konfigurasi DB Run di {path} ({error})",
    ),
    (
        "{name} {version} selected as the active version.",
        "{name} {version} dipilih sebagai versi aktif.",
    ),
    (
        "{name} {version} removed. Data was not deleted.",
        "{name} {version} dihapus. Data tidak ikut dihapus.",
    ),
    ("The {name} catalog is empty", "Katalog {name} kosong"),
    ("active", "aktif"),
    ("installed", "terpasang"),
    (
        "{name} stopped while starting. See the log output.",
        "{name} berhenti saat memulai. Lihat keluaran log.",
    ),
    (
        "{name} is starting on {host}:{port} (PID {pid}).",
        "{name} sedang memulai di {host}:{port} (PID {pid}).",
    ),
    (
        "Press Enter or Ctrl+C to stop {name}.",
        "Tekan Enter atau Ctrl+C untuk menghentikan {name}.",
    ),
    (
        "{name} stopped on its own. See the log output.",
        "{name} berhenti sendiri. Lihat keluaran log.",
    ),
    (
        "Downloading {name} ({received}/{total} bytes)",
        "Mengunduh {name} ({received}/{total} byte)",
    ),
    (
        "Downloading {name} ({received} bytes)",
        "Mengunduh {name} ({received} byte)",
    ),
    ("Preparing {name}…", "Menyiapkan {name}…"),
    ("{name} is ready.", "{name} siap dipakai."),
    (
        "{count} log entries were missed.",
        "{count} entri log terlewat.",
    ),
    // ui/mod.rs
    (
        "Starting databases with auto-start…",
        "Menjalankan database dengan auto-start…",
    ),
    ("Copied to clipboard.", "Disalin ke clipboard."),
    (
        "Enter a port between 1 and 65535.",
        "Masukkan port antara 1 dan 65535.",
    ),
    ("Installing {name} {version}…", "Memasang {name} {version}…"),
    ("Removing {name} {version}…", "Menghapus {name} {version}…"),
    (
        "Switching {name} to {version}…",
        "Mengganti {name} ke {version}…",
    ),
    ("Starting {name}…", "Menjalankan {name}…"),
    ("Stopping {name}…", "Menghentikan {name}…"),
    ("Checking port…", "Memeriksa port…"),
    ("Saving settings…", "Menyimpan pengaturan…"),
    ("Deleting {name} data…", "Menghapus data {name}…"),
    ("Closing DB Run…", "Menutup DB Run…"),
    (
        "The DB Run manager is unavailable.",
        "Manager DB Run tidak tersedia.",
    ),
    (
        "{names} stopped. See the Logs & processes tab.",
        "{names} berhenti. Lihat tab Log & Proses.",
    ),
    // ui/worker.rs
    (
        "Auto-start of {name} failed. {error}",
        "Auto-start {name} gagal. {error}",
    ),
    ("Auto-start finished.", "Auto-start selesai."),
    (
        "DB Run could not be closed yet. {error}",
        "DB Run belum bisa ditutup. {error}",
    ),
    (
        "{name} {version} is ready to use.",
        "{name} {version} siap dipakai.",
    ),
    (
        "{name} {version} is now the active version.",
        "{name} {version} dijadikan versi aktif.",
    ),
    ("{name} started.", "Proses {name} dijalankan."),
    ("{name} stopped.", "{name} berhenti."),
    ("Port saved.", "Port disimpan."),
    (
        "Auto-start setting saved.",
        "Pengaturan auto-start disimpan.",
    ),
    (
        "Background setting saved.",
        "Pengaturan latar belakang disimpan.",
    ),
    ("Dark mode enabled.", "Mode gelap diaktifkan."),
    ("Light mode enabled.", "Mode terang diaktifkan."),
    ("{name} data deleted.", "Data {name} dihapus."),
    (
        "{name} stopped while starting. See the Logs & processes tab.",
        "{name} berhenti saat memulai. Lihat tab Log & Proses.",
    ),
    // ui/tray.rs
    ("DB Run · {running} running", "DB Run · {running} aktif"),
    ("No databases installed", "Belum ada database terpasang"),
    ("Open DB Run", "Buka DB Run"),
    ("Quit", "Keluar"),
    (
        "The DB Run window is unavailable",
        "Jendela DB Run tidak tersedia",
    ),
    (
        "The DB Run window could not be hidden",
        "Jendela DB Run tidak bisa disembunyikan",
    ),
];
