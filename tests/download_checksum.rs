//! Unduhan dengan checksum yang salah harus ditolak dan tidak meninggalkan apa pun.
//! Memakai jaringan (arsip Redis terkecil, ~11 MB), jadi dilewati secara bawaan:
//! `cargo test --test download_checksum -- --ignored --nocapture`

use dbrun::core::{
    downloader::{ArchiveFormat, Downloader},
    engine::InstallProgress,
};

const URL: &str = "https://github.com/redis-windows/redis-windows/releases/download/6.2.24/Redis-6.2.24-Windows-x64-msys2.zip";

fn progress(_: InstallProgress) {}

#[tokio::test]
#[ignore = "downloads an 11 MB archive"]
async fn wrong_checksum_is_refused_and_the_right_one_is_accepted() {
    let expected = dbrun::engines::releases(dbrun::core::config::EngineId::Redis)
        .iter()
        .find(|release| release.version == "6.2.24")
        .expect("catalog entry")
        .sha256;

    let parent = tempfile::tempdir().unwrap();
    let downloader = Downloader::new().unwrap();

    let refused = parent.path().join("refused");
    let error = downloader
        .download_and_extract(
            URL,
            ArchiveFormat::Zip,
            &refused,
            Some(&"0".repeat(64)),
            &progress,
        )
        .await
        .expect_err("a wrong checksum must fail");
    assert!(error.to_string().contains(expected), "{error}");
    assert!(
        !refused.exists(),
        "nothing may be published after a mismatch"
    );
    assert_eq!(
        std::fs::read_dir(parent.path()).unwrap().count(),
        0,
        "staging must be cleaned up"
    );

    let accepted = parent.path().join("accepted");
    downloader
        .download_and_extract(
            URL,
            ArchiveFormat::Zip,
            &accepted,
            Some(expected),
            &progress,
        )
        .await
        .expect("the catalog checksum must match the real file");
    assert!(accepted.exists());
}
