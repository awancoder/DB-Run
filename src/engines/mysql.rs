//! MySQL Community Server: paket resmi dari Oracle (`cdn.mysql.com`), dijalankan seperti MariaDB.
//! Protokol, klien baris perintah, dan penjelajah datanya dipakai bersama lewat `mariadb.rs`;
//! di sini hanya katalog versi, alamat unduhan, dan inisialisasi data yang berbeda.
//!
//! Oracle tidak menerbitkan paket Linux dalam bentuk `.tar.gz` (hanya `.tar.xz`), jadi Linux belum
//! didukung. macOS memakai build `macos15`, sehingga butuh macOS 15 atau lebih baru.

use std::{io::Write as _, path::Path};

use crate::core::{
    config::InstanceConfig,
    downloader::ArchiveFormat,
    engine::{Catalog, Channel, EngineResult, Release, engine_command, major_minor},
};

use crate::i18n::t;

use super::{mariadb::path_option, process};

/// Hanya seri LTS 8.4. Seri 9.x belum dicantumkan karena saya belum memastikan status dukungannya.
const WINDOWS_X64: &[Release] = &[Release::new(
    "8.4.13",
    Channel::Lts,
    268,
    "e9cd98b1d23f122987b1afca26ad942efec5891481103d48ae3cde237fa3ea54",
)];

const MACOS_ARM64: &[Release] = &[Release::new(
    "8.4.13",
    Channel::Lts,
    158,
    "f324f8950e24d4147470bbc6a6ef0b90ef93b91d3fc74154b3d2ba085b44912a",
)];

pub(super) const CATALOG: Catalog = Catalog {
    windows_x64: WINDOWS_X64,
    linux_x64: &[],
    linux_arm64: &[],
    macos_arm64: MACOS_ARM64,
    macos_x64: &[],
};

/// Alamat unduhan dan format arsip sebuah versi untuk platform ini. Folder `archives` menyimpan
/// semua versi, termasuk yang terbaru.
pub(super) fn package(version: &str) -> (String, ArchiveFormat) {
    let series = major_minor(version);
    let (file, format) = if cfg!(windows) {
        (format!("mysql-{version}-winx64.zip"), ArchiveFormat::Zip)
    } else if cfg!(target_arch = "aarch64") {
        (
            format!("mysql-{version}-macos15-arm64.tar.gz"),
            ArchiveFormat::TarGz,
        )
    } else {
        (
            format!("mysql-{version}-macos15-x86_64.tar.gz"),
            ArchiveFormat::TarGz,
        )
    };
    (
        format!("https://cdn.mysql.com/archives/mysql-{series}/{file}"),
        format,
    )
}

/// Buat folder data baru dengan kata sandi root. `--initialize-insecure` membuat root tanpa kata
/// sandi; berkas `--init-file` yang dijalankan server pada saat itu juga memasangnya, dan membuat
/// akun `127.0.0.1` dan `::1` yang dipakai klien lewat TCP.
pub(super) async fn initialize(
    config: &InstanceConfig,
    data_dir: &Path,
    password: &str,
) -> EngineResult<()> {
    // Kata sandi hanya berisi heksadesimal, jadi aman di dalam literal SQL.
    let sql = format!(
        "ALTER USER 'root'@'localhost' IDENTIFIED BY '{password}';\n\
         CREATE USER IF NOT EXISTS 'root'@'127.0.0.1' IDENTIFIED BY '{password}';\n\
         CREATE USER IF NOT EXISTS 'root'@'::1' IDENTIFIED BY '{password}';\n\
         GRANT ALL PRIVILEGES ON *.* TO 'root'@'127.0.0.1' WITH GRANT OPTION;\n\
         GRANT ALL PRIVILEGES ON *.* TO 'root'@'::1' WITH GRANT OPTION;\n"
    );
    // Berkas ini memuat kata sandi: hanya pemilik yang bisa membacanya dan dihapus saat selesai.
    let mut file = tempfile::Builder::new()
        .prefix("dbrun-mysql-init-")
        .suffix(".sql")
        .tempfile()?;
    file.write_all(sql.as_bytes())?;
    file.flush()?;
    let (handle, path) = file.into_parts();
    drop(handle);

    process::checked_output(
        engine_command(config.binary_dir.join(super::mariadb::MYSQL_SERVER))
            .arg("--no-defaults")
            .arg("--initialize-insecure")
            .arg("--console")
            .arg(path_option("--init-file=", &path))
            .arg(path_option("--basedir=", &config.binary_dir))
            .arg(path_option("--datadir=", data_dir)),
        t("MySQL initialization"),
        Some(password),
    )
    .await
}
