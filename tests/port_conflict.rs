//! Bentrok port: mencari pemegang port, menghentikannya dengan aman, dan memilih port bebas.
//! Memakai proses pendengar sungguhan (Windows: PowerShell; Unix: python3). Tidak butuh database.

use std::{
    fs,
    net::TcpStream,
    num::NonZeroU16,
    process::{Child, Command, Stdio},
    time::Duration,
};

use dbrun::{
    core::{config::AppPaths, manager::DatabaseManager},
    engines,
};

/// Port acak yang sedang bebas.
fn free_port() -> u16 {
    std::net::TcpListener::bind(("127.0.0.1", 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// Program lain (proses terpisah) yang mendengarkan `port` sampai dihentikan. Di Windows salinan
/// PowerShell di luar folder Windows dipakai, karena program milik sistem sengaja tidak boleh
/// dihentikan (lihat `system_programs_are_never_stopped`).
fn spawn_listener(port: u16) -> Child {
    spawn_listener_from(port, false)
}

fn spawn_listener_from(port: u16, system_copy: bool) -> Child {
    let mut command = if cfg!(windows) {
        let program = if system_copy {
            std::path::PathBuf::from("powershell")
        } else {
            let root = std::env::var_os("SystemRoot").expect("SystemRoot");
            let original =
                std::path::Path::new(&root).join("System32/WindowsPowerShell/v1.0/powershell.exe");
            let dir = std::env::temp_dir().join(format!("dbrun-listener-{port}"));
            fs::create_dir_all(&dir).unwrap();
            let copy = dir.join("listener.exe");
            fs::copy(original, &copy).unwrap();
            copy
        };
        let mut command = Command::new(program);
        command.args([
            "-NoProfile",
            "-Command",
            &format!("$l=[Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback,{port});$l.Start();Start-Sleep 120"),
        ]);
        command
    } else {
        let mut command = Command::new("python3");
        command.args([
            "-c",
            &format!("import socket,time;s=socket.socket();s.setsockopt(socket.SOL_SOCKET,socket.SO_REUSEADDR,1);s.bind(('127.0.0.1',{port}));s.listen();time.sleep(120)"),
        ]);
        command
    };
    let mut child = command
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("start a listener");
    for _ in 0..100 {
        if TcpStream::connect(("127.0.0.1", port)).is_ok() {
            return child;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = child.kill();
    let _ = child.wait();
    panic!("the listener never opened port {port}");
}

fn manager(home: &std::path::Path) -> DatabaseManager {
    DatabaseManager::load(AppPaths::in_dir(home), engines::registered()).unwrap()
}

#[tokio::test]
async fn releasing_a_port_stops_only_its_real_owner() {
    let home = tempfile::tempdir().unwrap();
    let manager = manager(home.path());
    let port = free_port();
    let mut other = spawn_listener(port);
    let port = NonZeroU16::new(port).unwrap();

    let owner = manager
        .port_owner(port)
        .await
        .expect("the listener owns the port");
    assert_eq!(owner.pid, other.id());

    // Nomor proses yang salah ditolak dan program itu tetap hidup.
    let refused = manager.release_port(port, owner.pid + 1).await;
    assert!(
        refused.is_err(),
        "a pid that does not own the port must be refused"
    );
    assert!(
        other.try_wait().unwrap().is_none(),
        "the real owner must keep running"
    );
    // DB Run tidak pernah menghentikan dirinya sendiri.
    assert!(
        manager
            .release_port(port, std::process::id())
            .await
            .is_err()
    );

    manager.release_port(port, owner.pid).await.unwrap();
    assert!(
        manager.port_owner(port).await.is_none(),
        "the port should be free afterwards"
    );
    other.wait().unwrap();

    // Port yang sudah bebas bukan kesalahan: tidak ada yang perlu dihentikan.
    manager.release_port(port, owner.pid).await.unwrap();
}

#[cfg(windows)]
#[tokio::test]
async fn system_programs_are_never_stopped() {
    let home = tempfile::tempdir().unwrap();
    let manager = manager(home.path());
    let port = free_port();
    let mut listener = spawn_listener_from(port, true);
    let port_id = NonZeroU16::new(port).unwrap();
    let owner = manager
        .port_owner(port_id)
        .await
        .expect("the listener owns the port");
    assert!(owner.is_protected(), "{owner:?}");

    assert!(manager.release_port(port_id, owner.pid).await.is_err());
    assert!(
        listener.try_wait().unwrap().is_none(),
        "a system program must keep running"
    );
    listener.kill().unwrap();
    listener.wait().unwrap();
}

#[tokio::test]
async fn a_free_port_is_chosen_nearby_and_skips_ports_other_databases_use() {
    let home = tempfile::tempdir().unwrap();
    let base = free_port();
    // Dua database yang terpasang (folder binary pura-pura): Redis di `base`, MongoDB di `base + 1`.
    let binary = home.path().join("bin");
    fs::create_dir_all(&binary).unwrap();
    let entry = |name: &str, port: u16| {
        format!(
            "[databases.{name}]\nport = {port}\nactive = '1'\n\n[databases.{name}.versions.'1']\nbinary_dir = '{b}'\ndata_dir = '{d}'\n\n",
            b = binary.display(),
            d = home.path().join(format!("data-{name}")).display()
        )
    };
    fs::create_dir_all(home.path().join("config")).unwrap();
    fs::write(
        home.path().join("config").join("config.toml"),
        format!("{}{}", entry("redis", base), entry("mongodb", base + 1)),
    )
    .unwrap();
    let manager = manager(home.path());

    let chosen = manager
        .free_port_for(dbrun::core::config::EngineId::Redis)
        .await
        .unwrap()
        .get();
    assert!(
        chosen > base + 1,
        "must skip the port MongoDB is configured on, got {chosen}"
    );
    assert!(chosen <= base + 500);
    assert!(
        std::net::TcpListener::bind(("127.0.0.1", chosen)).is_ok(),
        "the chosen port must be free"
    );
}
