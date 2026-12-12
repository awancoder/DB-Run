//! Terjemahan antarmuka. Teks sumber ditulis dalam bahasa Inggris dan dipakai sebagai kunci;
//! bahasa Indonesia dicari di katalog `id_*`. Teks yang belum diterjemahkan tampil apa adanya
//! (Inggris), jadi kekurangan katalog tidak pernah merusak tampilan.
//!
//! Pemakaian:
//! * `t("Start")` untuk teks tetap;
//! * `tf!("Stop {name} first", name = x)` untuk teks dengan nilai di dalamnya.
//!
//! Bahasa disimpan global agar kode inti (manager, engine) dan UI memakai bahasa yang sama.

mod id_admin;
mod id_backup;
mod id_browse;
mod id_config;
mod id_core;
mod id_form;
mod id_kv;
mod id_lang;
mod id_manage;
mod id_mcp;
mod id_mongo;
mod id_sql;
mod id_ui;
mod id_view;

use std::{
    collections::HashMap,
    sync::{
        OnceLock,
        atomic::{AtomicU8, Ordering},
    },
};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    En,
    Id,
}

impl Language {
    pub const ALL: [Self; 2] = [Self::En, Self::Id];

    pub const fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Id => "id",
        }
    }

    /// Nama bahasa dalam bahasanya sendiri.
    pub const fn native_name(self) -> &'static str {
        match self {
            Self::En => "English",
            Self::Id => "Bahasa Indonesia",
        }
    }

    /// Bahasa untuk pengguna yang belum memilih: Indonesia jika sistem memakai bahasa atau
    /// wilayah Indonesia, selain itu Inggris.
    pub fn detect() -> Self {
        system_locale()
            .as_deref()
            .map_or(Self::En, Self::from_locale)
    }

    /// Terima bentuk `id-ID`, `id_ID.UTF-8`, `en-ID`, dan sejenisnya.
    pub fn from_locale(locale: &str) -> Self {
        let locale = locale.split(['.', '@']).next().unwrap_or(locale);
        let mut parts = locale.split(['-', '_']);
        let language = parts.next().unwrap_or_default().to_ascii_lowercase();
        let indonesian_region = parts.any(|part| part.eq_ignore_ascii_case("id"));
        if language == "id" || language == "in" || indonesian_region {
            Self::Id
        } else {
            Self::En
        }
    }
}

#[cfg(windows)]
fn system_locale() -> Option<String> {
    use windows_sys::Win32::Globalization::GetUserDefaultLocaleName;

    let mut buffer = [0u16; 85];
    let length = unsafe { GetUserDefaultLocaleName(buffer.as_mut_ptr(), buffer.len() as i32) };
    let length = usize::try_from(length).ok()?.checked_sub(1)?;
    String::from_utf16(buffer.get(..length)?).ok()
}

#[cfg(not(windows))]
fn system_locale() -> Option<String> {
    ["LC_ALL", "LC_MESSAGES", "LANGUAGE", "LANG"]
        .into_iter()
        .filter_map(|name| std::env::var(name).ok())
        .find(|value| !value.is_empty() && value != "C" && value != "POSIX")
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn current() -> Language {
    if CURRENT.load(Ordering::Relaxed) == 1 {
        Language::Id
    } else {
        Language::En
    }
}

pub fn set(language: Language) {
    CURRENT.store(u8::from(language == Language::Id), Ordering::Relaxed);
}

fn indonesian() -> &'static HashMap<&'static str, &'static str> {
    static TABLE: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    TABLE.get_or_init(|| {
        [
            id_admin::ENTRIES,
            id_backup::ENTRIES,
            id_browse::ENTRIES,
            id_kv::ENTRIES,
            id_mongo::ENTRIES,
            id_sql::ENTRIES,
            id_config::ENTRIES,
            id_form::ENTRIES,
            id_lang::ENTRIES,
            id_manage::ENTRIES,
            id_mcp::ENTRIES,
            id_view::ENTRIES,
            id_ui::ENTRIES,
            id_core::ENTRIES,
        ]
        .into_iter()
        .flatten()
        .copied()
        .collect()
    })
}

/// Terjemahan `key` untuk bahasa aktif; kunci itu sendiri jika belum ada terjemahannya.
pub fn t(key: &'static str) -> &'static str {
    match current() {
        Language::En => key,
        Language::Id => indonesian().get(key).copied().unwrap_or(key),
    }
}

/// Apakah `key` punya terjemahan Indonesia; dipakai test untuk teks yang tidak ditulis `t("...")` langsung.
#[cfg(test)]
pub(crate) fn has_translation(key: &str) -> bool {
    indonesian().contains_key(key)
}

/// Terjemahkan lalu isi `{nama}` dengan nilainya. Dipakai lewat makro `tf!`.
pub fn format(key: &'static str, values: &[(&str, String)]) -> String {
    let mut text = t(key).to_owned();
    for (name, value) in values {
        text = text.replace(&format!("{{{name}}}"), value);
    }
    text
}

#[macro_export]
macro_rules! tf {
    ($key:literal $(, $name:ident = $value:expr)* $(,)?) => {
        $crate::i18n::format($key, &[$((stringify!($name), ($value).to_string())),*])
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_indonesia_by_language_or_region() {
        assert_eq!(Language::from_locale("id-ID"), Language::Id);
        assert_eq!(Language::from_locale("id_ID.UTF-8"), Language::Id);
        assert_eq!(Language::from_locale("en-ID"), Language::Id);
        assert_eq!(Language::from_locale("in_ID"), Language::Id);
    }

    #[test]
    fn everything_else_is_english() {
        for locale in [
            "en-US",
            "en_GB.UTF-8",
            "de-DE",
            "ja-JP",
            "fr-FR",
            "ms-MY",
            "",
        ] {
            assert_eq!(Language::from_locale(locale), Language::En, "{locale}");
        }
    }

    #[test]
    fn placeholders_are_filled_in_both_languages() {
        set(Language::En);
        assert_eq!(
            format("{a} and {b}", &[("a", "1".into()), ("b", "2".into())]),
            "1 and 2"
        );
        set(Language::En);
    }

    /// Setiap entri harus punya placeholder yang sama dengan kuncinya, dan tidak ada kunci ganda.
    #[test]
    fn catalog_entries_are_consistent() {
        fn placeholders(text: &str) -> Vec<String> {
            let mut found = Vec::new();
            let mut rest = text;
            while let Some(start) = rest.find('{') {
                let Some(end) = rest[start..].find('}') else {
                    break;
                };
                found.push(rest[start + 1..start + end].to_owned());
                rest = &rest[start + end + 1..];
            }
            found.sort();
            found
        }

        let mut seen = std::collections::HashSet::new();
        for (key, value) in [
            id_admin::ENTRIES,
            id_backup::ENTRIES,
            id_browse::ENTRIES,
            id_kv::ENTRIES,
            id_mongo::ENTRIES,
            id_sql::ENTRIES,
            id_config::ENTRIES,
            id_form::ENTRIES,
            id_lang::ENTRIES,
            id_manage::ENTRIES,
            id_view::ENTRIES,
            id_ui::ENTRIES,
            id_core::ENTRIES,
        ]
        .into_iter()
        .flatten()
        {
            assert!(seen.insert(*key), "kunci ganda: {key}");
            assert_eq!(
                placeholders(key),
                placeholders(value),
                "placeholder berbeda: {key}"
            );
            assert!(!value.is_empty(), "terjemahan kosong: {key}");
        }
    }

    /// Setiap `t("...")` / `tf!("...")` di kode harus punya terjemahan Indonesia, supaya tidak ada
    /// teks Inggris yang lolos saat bahasa Indonesia dipilih.
    #[test]
    fn every_literal_key_in_source_is_translated() {
        const SOURCES: &[(&str, &str)] = &[
            ("ui/view.rs", include_str!("../ui/view.rs")),
            ("ui/view/backups.rs", include_str!("../ui/view/backups.rs")),
            (
                "ui/view/config_form.rs",
                include_str!("../ui/view/config_form.rs"),
            ),
            ("ui/view/logs.rs", include_str!("../ui/view/logs.rs")),
            ("ui/view/manage.rs", include_str!("../ui/view/manage.rs")),
            ("ui/view/tools.rs", include_str!("../ui/view/tools.rs")),
            ("ui/view/data.rs", include_str!("../ui/view/data.rs")),
            (
                "ui/view/data_grid.rs",
                include_str!("../ui/view/data_grid.rs"),
            ),
            ("ui/data.rs", include_str!("../ui/data.rs")),
            ("ui/data_fmt.rs", include_str!("../ui/data_fmt.rs")),
            ("ui/data_suggest.rs", include_str!("../ui/data_suggest.rs")),
            ("core/backup.rs", include_str!("../core/backup.rs")),
            ("ui/mod.rs", include_str!("../ui/mod.rs")),
            ("ui/worker.rs", include_str!("../ui/worker.rs")),
            ("ui/tray.rs", include_str!("../ui/tray.rs")),
            ("main.rs", include_str!("../main.rs")),
            ("core/config.rs", include_str!("../core/config.rs")),
            ("core/downloader.rs", include_str!("../core/downloader.rs")),
            ("core/engine.rs", include_str!("../core/engine.rs")),
            ("core/manager.rs", include_str!("../core/manager.rs")),
            ("core/orphan.rs", include_str!("../core/orphan.rs")),
            ("engines/mod.rs", include_str!("../engines/mod.rs")),
            (
                "engines/elastic_client.rs",
                include_str!("../engines/elastic_client.rs"),
            ),
            (
                "engines/elasticsearch.rs",
                include_str!("../engines/elasticsearch.rs"),
            ),
            ("engines/mariadb.rs", include_str!("../engines/mariadb.rs")),
            ("engines/mongodb.rs", include_str!("../engines/mongodb.rs")),
            ("engines/mysql.rs", include_str!("../engines/mysql.rs")),
            (
                "engines/mongo_browse.rs",
                include_str!("../engines/mongo_browse.rs"),
            ),
            (
                "engines/mongo_client.rs",
                include_str!("../engines/mongo_client.rs"),
            ),
            (
                "engines/portable.rs",
                include_str!("../engines/portable.rs"),
            ),
            (
                "engines/postgres.rs",
                include_str!("../engines/postgres.rs"),
            ),
            ("engines/process.rs", include_str!("../engines/process.rs")),
            ("engines/qdrant.rs", include_str!("../engines/qdrant.rs")),
            ("engines/redis.rs", include_str!("../engines/redis.rs")),
            (
                "engines/redis_client.rs",
                include_str!("../engines/redis_client.rs"),
            ),
            ("engines/sqlgrid.rs", include_str!("../engines/sqlgrid.rs")),
        ];

        fn literal_after(source: &str, start: usize) -> Option<String> {
            let mut text = String::new();
            let mut chars = source[start..].chars();
            loop {
                match chars.next()? {
                    '"' => return Some(text),
                    '\\' => match chars.next()? {
                        'n' => text.push('\n'),
                        't' => text.push('\t'),
                        other => text.push(other),
                    },
                    other => text.push(other),
                }
            }
        }

        let table = indonesian();
        let mut missing = Vec::new();
        for (file, source) in SOURCES {
            for opener in ["t(\"", "tf!(\""] {
                for (at, _) in source.match_indices(opener) {
                    let before = source[..at].chars().next_back();
                    if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                        continue;
                    }
                    if let Some(key) = literal_after(source, at + opener.len())
                        && !table.contains_key(key.as_str())
                    {
                        missing.push(format!("{file}: {key}"));
                    }
                }
            }
        }
        assert!(
            missing.is_empty(),
            "belum diterjemahkan:\n{}",
            missing.join("\n")
        );
    }
}
