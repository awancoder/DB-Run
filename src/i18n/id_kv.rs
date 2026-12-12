//! Terjemahan klien data (kv): Redis dan Qdrant.
pub(super) const ENTRIES: &[(&str, &str)] = &[
    // Redis: klien dan konsol
    ("(binary)", "(biner)"),
    ("(empty list or set)", "(daftar atau himpunan kosong)"),
    (
        "Blocking commands cannot run in the console",
        "Perintah yang menunggu (blocking) tidak dapat dijalankan di konsol",
    ),
    ("Enter a Redis command", "Masukkan perintah Redis"),
    (
        "Invalid Redis database index {name}",
        "Indeks database Redis tidak valid: {name}",
    ),
    (
        "Invalid command: unbalanced quotes",
        "Perintah tidak valid: tanda kutip tidak berpasangan",
    ),
    ("Invalid reply from Redis", "Balasan Redis tidak valid"),
    ("Redis closed the connection", "Redis menutup koneksi"),
    (
        "Redis did not answer within 10 seconds",
        "Redis tidak menjawab dalam 10 detik",
    ),
    (
        "Redis type {kind} cannot be browsed",
        "Tipe Redis {kind} belum bisa dijelajahi",
    ),
    (
        "The Redis reply is larger than the client limit",
        "Balasan Redis melebihi batas ukuran klien",
    ),
    ("The key no longer exists", "Key sudah tidak ada"),
    (
        "The offset is too large to reach; use a smaller offset",
        "Offset terlalu jauh untuk dicapai; gunakan offset yang lebih kecil",
    ),
    (
        "This command keeps the connection open and cannot run in the console",
        "Perintah ini menahan koneksi tetap terbuka dan tidak dapat dijalankan di konsol",
    ),
    (
        "Use the database picker instead of SELECT",
        "Gunakan pemilih database, bukan SELECT",
    ),
    ("{count} keys", "{count} key"),
    // Kolom dan properti
    ("Encoding", "Encoding"),
    ("Entries", "Entri"),
    ("Field", "Field"),
    ("Fields", "Field"),
    ("ID", "ID"),
    ("Index", "Indeks"),
    ("Items", "Item"),
    ("Key", "Key"),
    ("Length (bytes)", "Panjang (byte)"),
    ("Member", "Anggota"),
    ("Members", "Anggota"),
    ("Memory", "Memori"),
    ("No expiry", "Tanpa kedaluwarsa"),
    ("Property", "Properti"),
    ("Result", "Hasil"),
    ("Score", "Skor"),
    ("TTL", "TTL"),
    ("Type", "Tipe"),
    ("Value", "Nilai"),
    // Qdrant
    ("HNSW", "HNSW"),
    ("Indexed vectors", "Vektor terindeks"),
    ("Invalid reply from Qdrant", "Balasan Qdrant tidak valid"),
    ("Optimizer status", "Status optimizer"),
    ("Payload", "Payload"),
    ("Payload index {field}", "Indeks payload {field}"),
    ("Payload on disk", "Payload di disk"),
    ("Points", "Titik"),
    (
        "Qdrant answered {status}: {message}",
        "Qdrant menjawab {status}: {message}",
    ),
    (
        "Qdrant pages by point id, so reaching offset {offset} is too slow; use an offset up to {max}",
        "Qdrant membagi halaman berdasarkan id titik, sehingga mencapai offset {offset} terlalu lambat; gunakan offset sampai {max}",
    ),
    ("Replication factor", "Faktor replikasi"),
    ("Segments", "Segmen"),
    ("Shards", "Shard"),
    ("Sparse vector {name}", "Vektor sparse {name}"),
    ("Status", "Status"),
    ("Vector", "Vektor"),
    ("Vector {name}", "Vektor {name}"),
    ("size {size}, {distance}", "ukuran {size}, {distance}"),
    ("sparse", "sparse"),
    ("{kind} ({count} points)", "{kind} ({count} titik)"),
    // Elasticsearch
    (
        "Invalid reply from Elasticsearch",
        "Balasan Elasticsearch tidak valid",
    ),
    (
        "Elasticsearch answered {status}: {message}",
        "Elasticsearch menjawab {status}: {message}",
    ),
    (
        "Elasticsearch pages up to {max} documents. Narrow the result with a filter.",
        "Elasticsearch hanya membagi halaman sampai {max} dokumen. Persempit hasil dengan filter.",
    ),
    (
        "Write a request such as GET /_cluster/health",
        "Tulis permintaan seperti GET /_cluster/health",
    ),
    (
        "Read-only access: only searches and GET requests are allowed on Elasticsearch",
        "Akses baca saja: Elasticsearch hanya menerima pencarian dan permintaan GET",
    ),
];
