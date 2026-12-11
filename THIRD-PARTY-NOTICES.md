# Pemberitahuan pihak ketiga / Third-party notices

DB Run sendiri berlisensi MIT (lihat `LICENSE`). Rilis ini memuat atau memakai komponen
berikut, yang tetap berada di bawah lisensinya masing-masing.

## Disertakan di dalam program

| Komponen | Lisensi | Keterangan |
| --- | --- | --- |
| Plus Jakarta Sans (`src/ui/fonts/`) | SIL Open Font License 1.1 | Teks lisensi: `src/ui/fonts/OFL.txt` |
| Lucide icons | ISC | Teks lisensi: `src/ui/LICENSE-LUCIDE` |
| Logo PostgreSQL, MariaDB, MongoDB, Redis, Qdrant (`src/ui/brand/`) | CC0 (Simple Icons) | Nama dan logo adalah merek dagang pemiliknya, dipakai hanya untuk menandai database yang dijalankan. Lihat `src/ui/brand/README.md` |
| GPUI, gpui-component, gpui-kit | Apache-2.0 | https://github.com/longbridge/gpui-kit |

## Pustaka Rust

Daftar lengkap ada di `Cargo.lock`. Ringkasan lisensi dependensi yang terkunci dan terpasang di
Windows (diperiksa dari metadata `Cargo.toml` tiap crate):

* hampir seluruhnya `MIT`, `Apache-2.0`, atau gabungannya;
* sebagian kecil `BSD-2-Clause`, `BSD-3-Clause`, `ISC`, `Zlib`, `0BSD`, `CC0-1.0`,
  `Unlicense`, `Unicode-3.0`, `BSL-1.0`;
* `MPL-2.0` (mis. `option-ext`, `dwrote`): dipakai tanpa modifikasi; kodenya tersedia di crates.io
  pada versi yang tercantum di `Cargo.lock`;
* tidak ada dependensi dengan lisensi GPL/AGPL yang wajib dipenuhi (beberapa crate menawarkan
  GPL/LGPL hanya sebagai salah satu pilihan `OR`; DB Run memakai opsi MIT/Apache).

## Tidak disertakan, diunduh atas permintaan pengguna

DB Run **tidak membawa** server database. Saat pengguna memasang sebuah versi, arsipnya diunduh
langsung dari sumbernya dan diperiksa SHA-256-nya:

| Engine | Sumber | Lisensi engine |
| --- | --- | --- |
| PostgreSQL | EnterpriseDB (`get.enterprisedb.com`) | PostgreSQL License |
| MariaDB | `archive.mariadb.org` | GPL-2.0 |
| MongoDB | `fastdl.mongodb.org` | SSPL-1.0 |
| Redis | `github.com/redis-windows/redis-windows` (build komunitas, bukan rilis resmi Redis) | BSD-3-Clause (6.2 dan 7.2); RSALv2/SSPLv1 (7.4); RSALv2/SSPLv1/AGPLv3 (8.0 ke atas) |
| Qdrant | `github.com/qdrant/qdrant` | Apache-2.0 |

Lisensi tiap engine berlaku bagi pengguna yang memasangnya; baca sebelum dipakai untuk produk
komersial.
