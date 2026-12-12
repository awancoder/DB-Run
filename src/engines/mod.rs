//! Database-specific implementations of `DbEngine`.

/// Name of an executable inside an engine package: `exe!("bin/psql")` is `bin/psql.exe` on Windows
/// and `bin/psql` elsewhere.
#[cfg(windows)]
macro_rules! exe {
    ($name:literal) => {
        concat!($name, ".exe")
    };
}
#[cfg(not(windows))]
macro_rules! exe {
    ($name:literal) => {
        $name
    };
}

pub mod elasticsearch;
pub mod mariadb;
pub mod mongodb;
pub mod postgres;
pub mod qdrant;
pub mod redis;

mod elastic_client;
mod generic;
mod mongo_browse;
mod mongo_bson;
mod mongo_client;
mod mysql;
mod portable;
mod process;
mod redis_client;
mod servers;
mod sqlgrid;

/// Aturan kata sandi yang boleh dipakai; mengembalikan alasan penolakan atau `None`.
pub use portable::password_problem;

use crate::core::{
    config::EngineId,
    engine::{Catalog, DbEngine, Release},
};

#[cfg(windows)]
#[doc(hidden)]
pub use process::{STOP_HELPER_ARGUMENT, stop_from_console_helper};

pub fn registered() -> Vec<Box<dyn DbEngine>> {
    let mut engines: Vec<Box<dyn DbEngine>> = vec![
        Box::new(qdrant::Qdrant),
        Box::new(postgres::Postgres),
        Box::new(mariadb::MySqlFamily::mariadb()),
        Box::new(mongodb::MongoDb),
        Box::new(mariadb::MySqlFamily::mysql()),
        Box::new(redis::Redis),
        Box::new(elasticsearch::Elasticsearch),
    ];
    engines.extend(servers::engines());
    engines
}

/// The versions of an engine for every platform.
pub fn catalog(id: EngineId) -> &'static Catalog {
    if let Some(catalog) = servers::catalog(id) {
        return catalog;
    }
    match id {
        EngineId::Qdrant => &qdrant::CATALOG,
        EngineId::Postgres => &postgres::CATALOG,
        EngineId::MariaDb => &mariadb::CATALOG,
        EngineId::MongoDb => &mongodb::CATALOG,
        EngineId::MySql => &mysql::CATALOG,
        EngineId::Redis => &redis::CATALOG,
        EngineId::Elasticsearch => &elasticsearch::CATALOG,
        _ => unreachable!("engines built from a server spec are handled above"),
    }
}

/// The versions of an engine that can be installed on this computer, newest first.
pub fn releases(id: EngineId) -> &'static [Release] {
    catalog(id).current()
}

/// Whether the engine has a package for this computer.
pub fn supported(id: EngineId) -> bool {
    !releases(id).is_empty()
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_release_has_a_pinned_sha256() {
        for id in crate::core::config::EngineId::ALL {
            for release in catalog(id).all().into_iter().flatten() {
                assert!(
                    release.sha256.len() == 64
                        && release
                            .sha256
                            .bytes()
                            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
                    "{id:?} {} has no valid SHA-256",
                    release.version
                );
            }
        }
    }

    #[test]
    fn config_hints_are_translated() {
        for engine in registered() {
            if let Some(hint) = engine.config_hint() {
                assert!(crate::i18n::has_translation(hint), "{hint}");
            }
        }
    }

    #[test]
    fn config_fields_are_translated_and_have_unique_keys() {
        for engine in registered() {
            let mut keys = std::collections::HashSet::new();
            for field in engine.config_fields() {
                assert!(keys.insert(field.key), "{:?}: {}", engine.id(), field.key);
                assert!(crate::i18n::has_translation(field.label), "{}", field.label);
                assert!(crate::i18n::has_translation(field.tip), "{}", field.tip);
                assert!(
                    engine.config_syntax().is_some(),
                    "{:?} has fields but no syntax",
                    engine.id()
                );
            }
        }
    }

    use std::collections::HashSet;

    use super::*;
    use crate::core::engine::latest_stable;

    #[test]
    fn catalogs_keep_the_versions_older_installs_depend_on() {
        for id in EngineId::ALL {
            for releases in catalog(id).all() {
                let versions: HashSet<_> = releases.iter().map(|release| release.version).collect();
                assert_eq!(
                    versions.len(),
                    releases.len(),
                    "{id:?} has duplicate versions"
                );
                assert!(
                    releases.is_empty() || latest_stable(releases).is_some(),
                    "{id:?} has no stable release"
                );
            }
            let windows: HashSet<_> = catalog(id)
                .windows_x64
                .iter()
                .map(|release| release.version)
                .collect();
            // Hanya engine yang sudah ada di Windows sebelum pemilihan versi punya konfigurasi lama.
            assert!(
                windows.is_empty() || windows.contains(id.legacy_version()),
                "{id:?} lost the version that existing installs were migrated to"
            );
        }
    }

    #[test]
    fn registered_engines_expose_their_catalog() {
        for engine in registered() {
            assert_eq!(engine.releases().len(), releases(engine.id()).len());
            if let Some(release) = engine.releases().first() {
                assert!(!engine.data_key(release.version).is_empty());
            }
        }
    }
}
