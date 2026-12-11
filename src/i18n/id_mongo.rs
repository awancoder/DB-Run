//! Terjemahan klien data MongoDB.
pub(super) const ENTRIES: &[(&str, &str)] = &[
    ("Average document size", "Rata-rata ukuran dokumen"),
    ("Capped", "Capped"),
    ("Data size", "Ukuran data"),
    ("Documents", "Dokumen"),
    ("Field {name}", "Field {name}"),
    ("collection", "koleksi"),
    ("field", "field"),
    (
        "Filter, e.g. {age: {$gt: 18}}",
        "Filter, mis. {age: {$gt: 18}}",
    ),
    ("Index size", "Ukuran indeks"),
    ("Index {name}", "Indeks {name}"),
    ("Invalid command: {error}", "Perintah tidak valid: {error}"),
    ("Invalid filter: {error}", "Filter tidak valid: {error}"),
    ("Invalid reply from MongoDB", "Balasan MongoDB tidak valid"),
    (
        "MongoDB did not answer within 30 seconds",
        "MongoDB tidak menjawab dalam 30 detik",
    ),
    ("MongoDB returned an error", "MongoDB mengembalikan galat"),
    ("No documents", "Tidak ada dokumen"),
    (
        "Select a collection on the left to see its documents.",
        "Pilih koleksi di sebelah kiri untuk melihat dokumennya.",
    ),
    ("Select a database first", "Pilih database terlebih dahulu"),
    ("Storage size", "Ukuran penyimpanan"),
    (
        "The MongoDB reply is larger than the client limit",
        "Balasan MongoDB melebihi batas ukuran klien",
    ),
    ("The command is too large", "Perintah terlalu besar"),
    (
        " ({present} of {total} sampled)",
        " ({present} dari {total} sampel)",
    ),
    ("Yes", "Ya"),
];
