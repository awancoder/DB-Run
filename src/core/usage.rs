//! Pemakaian sumber daya database yang berjalan (RAM, CPU, disk) dan ukuran folder.
//!
//! Dipakai bersama oleh antarmuka (grafik di tab Log & proses) dan server MCP.

use std::{
    collections::BTreeMap,
    path::Path,
    time::{Duration, Instant},
};

use sysinfo::{MINIMUM_CPU_UPDATE_INTERVAL, Pid, ProcessRefreshKind, ProcessesToUpdate, System};

use super::config::EngineId;

/// Pemakaian seluruh proses (induk dan anak) satu database.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Usage {
    pub pid: u32,
    /// Jumlah proses (induk + anak). PostgreSQL membuat banyak proses.
    pub processes: u32,
    /// Total RAM (working set), byte.
    pub memory_bytes: u64,
    /// CPU sebagai persen dari total kapasitas CPU mesin (0-100).
    pub cpu_percent: f32,
    pub uptime_secs: Option<u64>,
    /// Laju baca dan tulis disk, byte per detik.
    pub read_bps: u64,
    pub write_bps: u64,
}

/// Memori mesin.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Machine {
    pub total_memory: u64,
    pub available_memory: u64,
}

/// Proses akar beserta seluruh turunannya, supaya database multi-proses terhitung utuh.
pub fn process_tree(system: &System, root: Pid) -> Vec<Pid> {
    if system.process(root).is_none() {
        return Vec::new();
    }
    let mut tree = vec![root];
    let mut index = 0;
    while index < tree.len() {
        let parent = tree[index];
        for (pid, process) in system.processes() {
            if process.parent() == Some(parent) && !tree.contains(pid) {
                tree.push(*pid);
            }
        }
        index += 1;
    }
    tree
}

/// Jumlah byte seluruh file di bawah `root`; symlink tidak diikuti.
pub fn directory_size(root: &Path) -> u64 {
    let mut total = 0;
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                pending.push(entry.path());
            } else if kind.is_file() {
                total += entry.metadata().map_or(0, |meta| meta.len());
            }
        }
    }
    total
}

/// Ukur pemakaian proses `roots` (engine dan PID induknya). CPU dan laju disk butuh dua
/// pengambilan sampel, jadi pemanggilan ini memakan sekitar 0,3 detik.
pub async fn sample(roots: Vec<(EngineId, u32)>) -> (BTreeMap<EngineId, Usage>, Machine) {
    tokio::task::spawn_blocking(move || sample_blocking(&roots))
        .await
        .unwrap_or_default()
}

fn sample_blocking(roots: &[(EngineId, u32)]) -> (BTreeMap<EngineId, Usage>, Machine) {
    let Ok(mut system) = System::new() else {
        return Default::default();
    };
    let kind = ProcessRefreshKind::nothing()
        .with_memory()
        .with_cpu()
        .with_disk_usage();
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
    let started = Instant::now();
    std::thread::sleep(MINIMUM_CPU_UPDATE_INTERVAL.max(Duration::from_millis(250)));
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
    system.refresh_memory();
    let seconds = started.elapsed().as_secs_f64().max(0.001);
    let cores = std::thread::available_parallelism().map_or(1, usize::from) as f32;

    let mut usage = BTreeMap::new();
    for &(id, pid) in roots {
        let tree = process_tree(&system, Pid::from_u32(pid));
        if tree.is_empty() {
            continue;
        }
        let (mut memory, mut cpu, mut read, mut write) = (0u64, 0f32, 0u64, 0u64);
        for item in tree.iter().filter_map(|pid| system.process(*pid)) {
            let disk = item.disk_usage();
            memory += item.memory();
            cpu += item.cpu_usage();
            read += disk.read_bytes;
            write += disk.written_bytes;
        }
        usage.insert(
            id,
            Usage {
                pid,
                processes: tree.len() as u32,
                memory_bytes: memory,
                cpu_percent: (cpu / cores).clamp(0.0, 100.0),
                uptime_secs: system
                    .process(Pid::from_u32(pid))
                    .map(|item| item.run_time()),
                read_bps: (read as f64 / seconds) as u64,
                write_bps: (write as f64 / seconds) as u64,
            },
        );
    }
    let machine = Machine {
        total_memory: system.total_memory(),
        available_memory: system.available_memory(),
    };
    (usage, machine)
}
