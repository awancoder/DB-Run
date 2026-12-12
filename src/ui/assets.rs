use std::borrow::Cow;

use gpui_kit::{AssetSource, Result, SharedString, assets::Assets};

gpui_kit::assets::icon_assets!(
    DatabaseIcons,
    [
        Database,
        Box,
        ScanLine,
        Table2,
        Files,
        Zap,
        Power,
        Layers,
        Activity,
        PackagePlus,
        Radio,
        Terminal,
        Server,
        Leaf,
        Hexagon,
        House,
        Trash,
        CircleStop,
        FolderOpen,
        RotateCcw,
        Undo2,
        FileCog,
        Globe,
        KeyRound,
        RefreshCw,
        Save,
        SquareTerminal,
        Eye,
        Type,
        List,
        Braces,
        Hash,
        Funnel,
        Plug,
        Info
    ]
);

pub fn bundled_fonts() -> Vec<Cow<'static, [u8]>> {
    vec![
        Cow::Borrowed(include_bytes!("fonts/PlusJakartaSans-Regular.ttf")),
        Cow::Borrowed(include_bytes!("fonts/PlusJakartaSans-Medium.ttf")),
        Cow::Borrowed(include_bytes!("fonts/PlusJakartaSans-SemiBold.ttf")),
        Cow::Borrowed(include_bytes!("fonts/PlusJakartaSans-Bold.ttf")),
    ]
}

/// Logo kecil untuk sidebar (64 px, ditampilkan ±32 px agar tajam di layar HiDPI).
pub const LOGO: &str = "brand/logo-64.png";

pub struct DbrunAssets;

impl AssetSource for DbrunAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path == LOGO {
            return Ok(Some(Cow::Borrowed(include_bytes!("brand/logo-64.png"))));
        }
        let logo: Option<&'static [u8]> = match path {
            "brand/postgresql.svg" => Some(include_bytes!("brand/postgresql.svg")),
            "brand/mariadb.svg" => Some(include_bytes!("brand/mariadb.svg")),
            "brand/mongodb.svg" => Some(include_bytes!("brand/mongodb.svg")),
            "brand/mysql.svg" => Some(include_bytes!("brand/mysql.svg")),
            "brand/clickhouse.svg" => Some(include_bytes!("brand/clickhouse.svg")),
            "brand/database.svg" => Some(include_bytes!("brand/database.svg")),
            "brand/h2.svg" => Some(include_bytes!("brand/h2.svg")),
            "brand/influxdb.svg" => Some(include_bytes!("brand/influxdb.svg")),
            "brand/meilisearch.svg" => Some(include_bytes!("brand/meilisearch.svg")),
            "brand/nats.svg" => Some(include_bytes!("brand/nats.svg")),
            "brand/neo4j.svg" => Some(include_bytes!("brand/neo4j.svg")),
            "brand/surrealdb.svg" => Some(include_bytes!("brand/surrealdb.svg")),
            "brand/victoriametrics.svg" => Some(include_bytes!("brand/victoriametrics.svg")),
            "brand/redis.svg" => Some(include_bytes!("brand/redis.svg")),
            "brand/qdrant.svg" => Some(include_bytes!("brand/qdrant.svg")),
            "brand/elasticsearch.svg" => Some(include_bytes!("brand/elasticsearch.svg")),
            "brand/flag-id.png" => Some(include_bytes!("brand/flag-id.png")),
            "brand/flag-gb.png" => Some(include_bytes!("brand/flag-gb.png")),
            _ => None,
        };
        if let Some(bytes) = logo {
            return Ok(Some(Cow::Borrowed(bytes)));
        }
        match DatabaseIcons.load(path)? {
            Some(data) => Ok(Some(data)),
            None => Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = Assets.list(path)?;
        paths.extend(DatabaseIcons.list(path)?);
        paths.sort_unstable_by(|left, right| {
            let left: &str = left.as_ref();
            left.cmp(right.as_ref())
        });
        paths.dedup();
        Ok(paths)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    /// `KeyRound` -> `key-round`, `Undo2` -> `undo-2`.
    fn kebab(name: &str) -> String {
        let mut out = String::new();
        let mut prev_digit = false;
        for (index, ch) in name.chars().enumerate() {
            let digit = ch.is_ascii_digit();
            if index > 0 && (ch.is_ascii_uppercase() || (digit && !prev_digit)) {
                out.push('-');
            }
            out.push(ch.to_ascii_lowercase());
            prev_digit = digit;
        }
        out
    }

    fn rust_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                rust_files(&path, out);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                out.push(path);
            }
        }
    }

    /// Setiap `Glyph::X` / `IconName::X` di kode UI harus bisa dimuat; kalau tidak,
    /// tombol menyisakan slot ikon kosong (lihat daftar `icon_assets!`).
    #[test]
    fn every_icon_used_in_the_ui_is_registered() {
        let mut files = Vec::new();
        rust_files(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut files,
        );
        let mut missing = Vec::new();
        let mut checked = 0;
        for file in files {
            if file.ends_with("ui/assets.rs") || file.ends_with("ui\\assets.rs") {
                continue; // berisi contoh `Glyph::X` di dokumentasi tes ini
            }
            let text = std::fs::read_to_string(&file).unwrap();
            for prefix in ["Glyph::", "IconName::"] {
                for (at, _) in text.match_indices(prefix) {
                    let name: String = text[at + prefix.len()..]
                        .chars()
                        .take_while(|c| c.is_ascii_alphanumeric())
                        .collect();
                    if name.is_empty() || !name.starts_with(|c: char| c.is_ascii_uppercase()) {
                        continue;
                    }
                    let path = format!("icons/{}.svg", kebab(&name));
                    checked += 1;
                    if !matches!(DbrunAssets.load(&path), Ok(Some(_))) {
                        missing.push(format!("{name} ({path}) in {}", file.display()));
                    }
                }
            }
        }
        assert!(checked > 10, "no icons found, scan is broken");
        assert!(
            missing.is_empty(),
            "icons not registered in icon_assets!: {missing:#?}"
        );
    }

    #[test]
    fn brand_logos_load() {
        for path in [
            "brand/postgresql.svg",
            "brand/mariadb.svg",
            "brand/mongodb.svg",
            "brand/redis.svg",
            "brand/qdrant.svg",
            "brand/elasticsearch.svg",
            LOGO,
        ] {
            assert!(matches!(DbrunAssets.load(path), Ok(Some(_))), "{path}");
        }
    }
}
