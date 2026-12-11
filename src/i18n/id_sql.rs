//! Terjemahan klien data (sql).
pub(super) const ENTRIES: &[(&str, &str)] = &[
    (
        "{operation} timed out after {seconds} seconds",
        "{operation} melewati batas waktu {seconds} detik",
    ),
    ("The client has no output", "Klien tidak memiliki keluaran"),
    (
        "Type a SQL statement first",
        "Ketik pernyataan SQL terlebih dahulu",
    ),
    (
        "Client commands such as \\! or system are not allowed in the console",
        "Perintah klien seperti \\! atau system tidak diizinkan di konsol",
    ),
    (
        "The filter cannot contain ; or comments",
        "Filter tidak boleh berisi ; atau komentar",
    ),
    (
        "The filter has an unclosed quote or comment",
        "Filter memiliki tanda kutip atau komentar yang belum ditutup",
    ),
    (
        "The database returned an error",
        "Database mengembalikan galat",
    ),
    ("1 row affected", "1 baris terpengaruh"),
    ("{count} rows affected", "{count} baris terpengaruh"),
    ("OK", "OK"),
    ("Column", "Kolom"),
    ("Nullable", "Boleh kosong"),
    ("Default", "Bawaan"),
];
