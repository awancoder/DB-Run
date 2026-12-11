# Keamanan / Security

## Model ancaman

DB Run adalah alat **lokal untuk satu pengguna**. Semua server database dan server MCP hanya
mendengarkan `127.0.0.1`. Program lain milik pengguna yang sama di komputer itu dianggap tepercaya,
sama seperti terhadap berkas di profil pengguna.

## Yang dilindungi

* **Server MCP** (mati secara bawaan): hanya loopback, token bearer 256-bit wajib, `Host` dan
  `Origin` harus loopback (melawan DNS rebinding), batas ukuran dan waktu. Izin tulis dan izin
  pengelolaan terpisah dan mati secara bawaan. Mode baca-saja memakai pemeriksaan teks **dan**
  transaksi baca-saja di server.
* **Unduhan engine**: HTTPS saja, SHA-256 setiap arsip disematkan di katalog dan diperiksa
  sebelum diekstrak, ekstraksi menolak path traversal, tautan simbolis, nama perangkat Windows,
  dan arsip yang melebihi batas ukuran.
* **PostgreSQL, MariaDB, Redis** memakai kata sandi acak per pemasangan.

## Batasan yang perlu diketahui

* **Kredensial disimpan sebagai teks polos** di profil pengguna: token MCP di `config.toml`, dan
  kata sandi database di `.dbrun-password` dalam folder data (ikut masuk berkas cadangan). Lindungi
  profil Windows Anda dan perlakukan cadangan sebagai rahasia.
* **MongoDB dan Qdrant berjalan tanpa autentikasi** (hanya di `127.0.0.1`). Qdrant mendukung
  `service.api_key` di berkas konfigurasinya; DB Run akan memakainya bila diisi.
* **Kata sandi MariaDB terlihat di baris perintah beberapa detik** saat inisialisasi pertama,
  karena `mariadb-install-db.exe` tidak menyediakan cara lain untuk menerimanya. Hanya proses
  milik pengguna yang sama yang dapat melihatnya, dan proses itu juga dapat membaca
  `.dbrun-password`.
* PostgreSQL dijalankan dengan pengguna `postgres` (superuser) agar DB Run dapat mengelola
  database. Daftar tolak mode baca-saja MCP menutup fungsi administrasi yang umum, tetapi
  lapisan yang diandalkan adalah transaksi baca-saja di server.
* Izin "Izinkan pengelolaan" memberi agen AI kendali penuh atas engine (termasuk menulis berkas
  konfigurasi server). Aktifkan hanya untuk agen yang Anda percayai.
* Binary rilis resmi ditandatangani hanya bila tertulis di catatan rilis; bila tidak, Windows
  SmartScreen akan memperingatkan. Cocokkan SHA-256 di halaman rilis sebelum menjalankan.
* Redis dipasang dari build komunitas `redis-windows`, bukan dari Redis Ltd (tidak ada build
  Windows resmi).

## Melaporkan kerentanan

Kirim laporan secara privat lewat *GitHub Security Advisories* di repositori ini (tab
**Security → Report a vulnerability**), jangan lewat issue publik. Sertakan versi DB Run, langkah
untuk mereproduksi, dan dampaknya.
