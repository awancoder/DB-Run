//! Terjemahan klien data (browse): tab Data, daftar objek, grid, dan konsol.
pub(super) const ENTRIES: &[(&str, &str)] = &[
    // Titik masuk
    ("Browse data", "Jelajahi data"),
    ("Data", "Data"),
    (
        "Start {name} to browse its data.",
        "Jalankan {name} untuk menjelajahi datanya.",
    ),
    // Panel kiri
    ("TABLES", "TABEL"),
    ("MANAGE", "KELOLA"),
    ("KEYS", "KEY"),
    ("COLLECTIONS", "KOLEKSI"),
    ("Select database", "Pilih database"),
    ("Select database index", "Pilih indeks database"),
    ("Search tables", "Cari tabel"),
    ("Search keys (pattern)", "Cari key (pola)"),
    ("Search collections", "Cari koleksi"),
    ("No tables", "Tidak ada tabel"),
    ("No keys", "Tidak ada key"),
    ("No collections", "Tidak ada koleksi"),
    // Panel kanan
    ("Structure", "Struktur"),
    ("Console", "Konsol"),
    (
        "Select a table on the left to see its rows.",
        "Pilih tabel di sebelah kiri untuk melihat barisnya.",
    ),
    (
        "Select a key on the left to see its value.",
        "Pilih key di sebelah kiri untuk melihat nilainya.",
    ),
    (
        "Select a collection on the left to see its points.",
        "Pilih koleksi di sebelah kiri untuk melihat titiknya.",
    ),
    ("WHERE clause, e.g. id > 10", "Klausa WHERE, mis. id > 10"),
    ("Previous page", "Halaman sebelumnya"),
    ("Next page", "Halaman berikutnya"),
    ("{from}–{to} of {total}", "{from}–{to} dari {total}"),
    ("No rows", "Tidak ada baris"),
    ("Copy as CSV", "Salin sebagai CSV"),
    ("Copy as JSON", "Salin sebagai JSON"),
    (
        "Click a cell to see its full value.",
        "Klik sel untuk melihat nilai lengkapnya.",
    ),
    // Konsol
    ("Run", "Jalankan"),
    ("Running…", "Menjalankan…"),
    ("Ctrl+Enter to run", "Ctrl+Enter untuk menjalankan"),
    (
        "The result appears here after you run it.",
        "Hasil muncul di sini setelah Anda menjalankannya.",
    ),
    ("Done", "Selesai"),
    ("Done in {secs} s", "Selesai dalam {secs} dtk"),
    ("Failed after {secs} s", "Gagal setelah {secs} dtk"),
    ("{count} row · {secs} s", "{count} baris · {secs} dtk"),
    ("{count} rows · {secs} s", "{count} baris · {secs} dtk"),
    ("truncated to {max} rows", "dipotong menjadi {max} baris"),
    ("Run this statement?", "Jalankan pernyataan ini?"),
    (
        "This statement changes data. Run it?",
        "Pernyataan ini mengubah data. Jalankan?",
    ),
    // Saran ketikan (jenis yang tampil di popup)
    ("column", "kolom"),
    ("table", "tabel"),
    ("view", "view"),
    ("keyword", "kata kunci"),
    ("operator", "operator"),
    ("function", "fungsi"),
    ("command", "perintah"),
    ("key", "key"),
    // Elasticsearch
    ("INDICES", "INDEKS"),
    ("Search indices", "Cari indeks"),
    ("No indices", "Tidak ada indeks"),
    (
        "Query string, e.g. status:active AND age:>30",
        "Query string, mis. status:active AND age:>30",
    ),
    (
        "Select an index on the left to see its documents.",
        "Pilih indeks di kiri untuk melihat dokumennya.",
    ),
];
