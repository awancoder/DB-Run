//! Keadaan yang dipakai bersama semua permintaan MCP.

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

use tokio::sync::Notify;

use crate::core::{config::EngineId, engine::InstallProgress, manager::DatabaseManager};

/// Pemasangan yang dimulai lewat MCP. Pemasangan memakan waktu (unduhan ratusan MiB), jadi
/// alat `manage_version` hanya memulainya; kemajuannya terlihat di `list_databases`.
#[derive(Clone, Debug)]
pub enum Install {
    Running {
        version: String,
        progress: InstallProgress,
    },
    Done {
        version: String,
    },
    Failed {
        version: String,
        error: String,
    },
}

pub struct Shared {
    pub manager: Arc<DatabaseManager>,
    /// Dibangunkan setelah MCP mengubah sesuatu, supaya antarmuka memuat ulang tampilannya.
    pub changed: Arc<Notify>,
    installs: Mutex<BTreeMap<EngineId, Install>>,
}

impl Shared {
    pub fn new(manager: Arc<DatabaseManager>, changed: Arc<Notify>) -> Self {
        Self {
            manager,
            changed,
            installs: Mutex::new(BTreeMap::new()),
        }
    }

    pub fn install_state(&self, id: EngineId) -> Option<Install> {
        self.installs
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .get(&id)
            .cloned()
    }

    pub fn set_install(&self, id: EngineId, state: Install) {
        self.installs
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .insert(id, state);
    }

    /// Mulai pemasangan; `false` bila engine ini sedang dipasang.
    pub fn begin_install(&self, id: EngineId, version: &str) -> bool {
        let mut installs = self
            .installs
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if matches!(installs.get(&id), Some(Install::Running { .. })) {
            return false;
        }
        installs.insert(
            id,
            Install::Running {
                version: version.to_owned(),
                progress: InstallProgress::Downloading {
                    received_bytes: 0,
                    total_bytes: None,
                },
            },
        );
        true
    }
}
