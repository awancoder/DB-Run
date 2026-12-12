//! Uji ujung ke ujung untuk server yang dijalankan lewat `Generic` (ClickHouse, Dolt, Dragonfly, H2,
//! HSQLDB, InfluxDB, Meilisearch, NATS, Neo4j, rqlite, SurrealDB, Typesense, VictoriaMetrics,
//! Weaviate): pasang, jalankan, tulis data lewat protokol aslinya, hentikan, jalankan lagi dan
//! pastikan data bertahan, cadangkan dan pulihkan, atur ulang data, dan ambil alih proses yatim.
//!
//! ```text
//! DBRUN_HOME=<folder uji> cargo test --test servers_e2e -- --ignored --nocapture --test-threads=1 [nama]
//! ```
//! Setiap langkah dicatat; temuan dicetak sebagai `FINDING` dan uji gagal di akhir bila ada.
//! `DBRUN_HOME` harus folder uji sendiri. Engine yang tidak punya paket untuk platform ini dilewati.

use std::{
    net::TcpStream,
    num::NonZeroU16,
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
    time::{Duration, Instant},
};

use dbrun::{
    core::{
        config::{AppPaths, EngineId},
        engine::{EngineStatus, latest_stable},
        manager::DatabaseManager,
    },
    engines,
};

type Error = Box<dyn std::error::Error + Send + Sync>;

fn port_of(id: EngineId) -> u16 {
    match id {
        EngineId::ClickHouse => 28123,
        EngineId::Dolt => 23308,
        EngineId::Dragonfly => 26380,
        EngineId::H2 => 29092,
        EngineId::Hsqldb => 29001,
        EngineId::InfluxDb => 28086,
        EngineId::Meilisearch => 27700,
        EngineId::Nats => 24222,
        EngineId::Neo4j => 27687,
        EngineId::Rqlite => 24001,
        EngineId::SurrealDb => 28000,
        EngineId::Typesense => 28108,
        EngineId::VictoriaMetrics => 28428,
        EngineId::Weaviate => 28080,
        other => unreachable!("{other:?} is not a generic server"),
    }
}

/// Hasil uji: tiap kegagalan jadi satu temuan, uji tetap berjalan bila memungkinkan.
struct Report {
    id: EngineId,
    findings: Vec<String>,
}

impl Report {
    fn note(&self, text: impl std::fmt::Display) {
        eprintln!("[{:?}] {text}", self.id);
    }

    fn fail(&mut self, step: &str, detail: impl std::fmt::Display) {
        let line = format!("{step}: {detail}");
        eprintln!("FINDING [{:?}] {line}", self.id);
        self.findings.push(line);
    }

    fn check(&mut self, step: &str, result: Result<(), String>) -> bool {
        match result {
            Ok(()) => {
                self.note(format!("ok   {step}"));
                true
            }
            Err(detail) => {
                self.fail(step, detail);
                false
            }
        }
    }
}

struct Ctx {
    id: EngineId,
    port: u16,
    secret: String,
    binary_dir: PathBuf,
    client: reqwest::Client,
}

fn plain(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(&text).to_owned())
}

async fn context(manager: &DatabaseManager, id: EngineId) -> Result<Ctx, Error> {
    let config = manager.configuration().await;
    let instance = config.databases[&id].instance();
    let info = manager.connection_info(id).await?;
    Ok(Ctx {
        id,
        port: instance.port.get(),
        secret: info.password.unwrap_or_default(),
        binary_dir: plain(&instance.binary_dir),
        client: reqwest::Client::builder()
            .no_proxy()
            .pool_max_idle_per_host(0)
            .timeout(Duration::from_secs(150))
            .build()?,
    })
}

// ---- Pembantu protokol --------------------------------------------------------------------------

async fn http(
    ctx: &Ctx,
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&str>,
) -> Result<(u16, String), String> {
    let mut request = ctx
        .client
        .request(reqwest::Method::from_bytes(method.as_bytes()).unwrap(), url);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    if let Some(body) = body {
        request = request.body(body.to_owned());
    }
    let response = request.send().await.map_err(|error| error.to_string())?;
    let status = response.status().as_u16();
    let text = response.text().await.map_err(|error| error.to_string())?;
    Ok((status, text))
}

fn local(ctx: &Ctx, path: &str) -> String {
    format!("http://127.0.0.1:{}{path}", ctx.port)
}

fn expect_contains(what: &str, status: u16, body: &str, needle: &str) -> Result<(), String> {
    if (200..300).contains(&status) && body.contains(needle) {
        Ok(())
    } else {
        Err(format!(
            "{what}: HTTP {status}, expected to contain {needle:?}: {}",
            body.chars().take(400).collect::<String>()
        ))
    }
}

fn basic(user: &str, password: &str) -> String {
    use std::fmt::Write;
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let data = format!("{user}:{password}");
    let mut out = String::new();
    for chunk in data.as_bytes().chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, b)| n | (u32::from(*b) << (16 - 8 * i)));
        for i in 0..4 {
            if i <= chunk.len() {
                let _ = out.write_char(TABLE[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    format!("Basic {out}")
}

fn tcp_exchange(port: u16, send: &[u8], wait_for: &str) -> Result<String, String> {
    use std::io::{Read, Write};
    let mut stream = TcpStream::connect(("127.0.0.1", port)).map_err(|error| error.to_string())?;
    stream
        .set_read_timeout(Some(Duration::from_millis(500)))
        .map_err(|error| error.to_string())?;
    // Server yang langsung menyapa (NATS) dibaca dulu.
    let mut received = String::new();
    let mut buffer = [0u8; 4096];
    let deadline = Instant::now() + Duration::from_secs(8);
    let mut sent = false;
    loop {
        if !sent && (wait_for.is_empty() || received.contains("INFO ") || !received.is_empty()) {
            stream.write_all(send).map_err(|error| error.to_string())?;
            sent = true;
        }
        match stream.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => received.push_str(&String::from_utf8_lossy(&buffer[..n])),
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) => {}
            Err(error) => return Err(error.to_string()),
        }
        if sent && !wait_for.is_empty() && received.contains(wait_for) {
            break;
        }
        if Instant::now() > deadline {
            break;
        }
        if sent && wait_for.is_empty() && !received.is_empty() {
            break;
        }
    }
    Ok(received)
}

fn run_tool(program: &Path, args: &[String], env: &[(&str, String)]) -> Result<String, String> {
    let output = Command::new(program)
        .args(args)
        .envs(env.iter().map(|(k, v)| (*k, v.as_str())))
        .output()
        .map_err(|error| format!("{}: {error}", program.display()))?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    if output.status.success() {
        Ok(text)
    } else {
        Err(format!(
            "{} exited with {}: {}",
            program.display(),
            output.status,
            text.chars().take(600).collect::<String>()
        ))
    }
}

/// Klien JDBC sekali pakai untuk H2 dan HSQLDB, dikompilasi dengan JDK di komputer uji.
fn jdbc_client(ctx: &Ctx) -> Result<PathBuf, String> {
    let dir = std::env::temp_dir().join("dbrun-e2e-jdbc");
    std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    let source = dir.join("Q.java");
    if !dir.join("Q.class").is_file() {
        std::fs::write(
            &source,
            r#"import java.sql.*;
public class Q {
  public static void main(String[] a) throws Exception {
    try (Connection c = DriverManager.getConnection(a[0], a[1], a[2]); Statement s = c.createStatement()) {
      for (int i = 3; i < a.length; i++) {
        if (s.execute(a[i])) {
          ResultSet r = s.getResultSet();
          int n = r.getMetaData().getColumnCount();
          while (r.next()) {
            StringBuilder b = new StringBuilder();
            for (int k = 1; k <= n; k++) { if (k > 1) b.append('|'); b.append(r.getString(k)); }
            System.out.println(b);
          }
        }
      }
    }
  }
}
"#,
        )
        .map_err(|error| error.to_string())?;
        run_tool(
            Path::new("javac"),
            &[
                "-d".into(),
                dir.to_string_lossy().into_owned(),
                source.to_string_lossy().into_owned(),
            ],
            &[],
        )?;
    }
    let _ = ctx;
    Ok(dir)
}

fn jdbc(ctx: &Ctx, url: &str, user: &str, sql: &[&str]) -> Result<String, String> {
    let dir = jdbc_client(ctx)?;
    let jar = ctx.binary_dir.join(match ctx.id {
        EngineId::H2 => "h2.jar",
        _ => "hsqldb.jar",
    });
    let class_path = std::env::join_paths([jar, dir]).map_err(|error| error.to_string())?;
    let mut args = vec![
        "-cp".to_owned(),
        class_path.to_string_lossy().into_owned(),
        "Q".to_owned(),
        url.to_owned(),
        user.to_owned(),
        String::new(),
    ];
    args.extend(sql.iter().map(|text| (*text).to_owned()));
    run_tool(Path::new("java"), &args, &[])
}

fn dolt(ctx: &Ctx, sql: &str) -> Result<String, String> {
    let exe = ctx.binary_dir.join(if cfg!(windows) {
        "bin/dolt.exe"
    } else {
        "bin/dolt"
    });
    let scratch = std::env::temp_dir().join("dbrun-e2e-dolt-client");
    let _ = std::fs::create_dir_all(&scratch);
    run_tool(
        &exe,
        &[
            "--host".into(),
            "127.0.0.1".into(),
            "--port".into(),
            ctx.port.to_string(),
            "--user".into(),
            "root".into(),
            "--no-tls".into(),
            "sql".into(),
            "-q".into(),
            sql.into(),
        ],
        &[
            ("DOLT_ROOT_PATH", scratch.to_string_lossy().into_owned()),
            ("DOLT_CLI_PASSWORD", String::new()),
            // Klien Dolt juga menelurkan `send-metrics` yang akan dikira server yatim.
            ("DOLT_DISABLE_EVENT_FLUSH", "1".to_owned()),
        ],
    )
}

fn resp(port: u16, password: &str, commands: &[&[&str]]) -> Result<String, String> {
    let mut payload = String::new();
    let mut all = vec![vec!["AUTH", password]];
    all.extend(commands.iter().map(|command| command.to_vec()));
    for command in &all {
        payload.push_str(&format!("*{}\r\n", command.len()));
        for part in command {
            payload.push_str(&format!("${}\r\n{part}\r\n", part.len()));
        }
    }
    let expected = all.len();
    let mut received = String::new();
    let mut stream = TcpStream::connect(("127.0.0.1", port)).map_err(|error| error.to_string())?;
    use std::io::{Read, Write};
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok();
    stream
        .write_all(payload.as_bytes())
        .map_err(|error| error.to_string())?;
    let mut buffer = [0u8; 4096];
    let deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < deadline {
        match stream.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => received.push_str(&String::from_utf8_lossy(&buffer[..n])),
            Err(_) => break,
        }
        // Sederhana: balasan terakhir selesai bila jumlah baris awal tanda (+ - : $ *) cukup.
        let replies = received
            .lines()
            .filter(|line| matches!(line.chars().next(), Some('+' | '-' | ':' | '*')))
            .count();
        if replies >= expected && received.ends_with("\r\n") {
            break;
        }
    }
    Ok(received)
}

// ---- Skenario per engine ------------------------------------------------------------------------

/// Satu percobaan "sudah siap melayani".
async fn ready(ctx: &Ctx) -> bool {
    match ctx.id {
        EngineId::ClickHouse => matches!(
            http(ctx, "GET", &local(ctx, "/ping"), &[], None).await,
            Ok((200, _))
        ),
        EngineId::Dolt => dolt(ctx, "select 1").is_ok(),
        EngineId::Dragonfly => {
            resp(ctx.port, &ctx.secret, &[&["PING"]]).is_ok_and(|text| text.contains("PONG"))
        }
        EngineId::H2 => jdbc(
            ctx,
            &format!("jdbc:h2:tcp://127.0.0.1:{}/dbrun", ctx.port),
            "sa",
            &["select 1"],
        )
        .is_ok(),
        EngineId::Hsqldb => jdbc(
            ctx,
            &format!("jdbc:hsqldb:hsql://127.0.0.1:{}/dbrun", ctx.port),
            "SA",
            &["select 1 from information_schema.system_users"],
        )
        .is_ok(),
        EngineId::InfluxDb => {
            matches!(http(ctx, "GET", &local(ctx, "/health"), &[], None).await, Ok((200, body)) if body.contains("pass"))
        }
        EngineId::Meilisearch => {
            matches!(http(ctx, "GET", &local(ctx, "/health"), &[], None).await, Ok((200, body)) if body.contains("available"))
        }
        EngineId::Nats => {
            tcp_exchange(ctx.port, b"PING\r\n", "PONG").is_ok_and(|text| text.contains("PONG"))
        }
        EngineId::Neo4j => {
            let url = format!("http://127.0.0.1:{}/db/neo4j/query/v2", ctx.port - 213);
            matches!(
                http(
                    ctx,
                    "POST",
                    &url,
                    &[
                        ("Authorization", &basic("neo4j", &ctx.secret)),
                        ("Content-Type", "application/json")
                    ],
                    Some(r#"{"statement":"RETURN 1 AS one"}"#)
                )
                .await,
                Ok((200 | 202, _))
            )
        }
        EngineId::Rqlite => matches!(
            http(ctx, "GET", &local(ctx, "/readyz"), &[], None).await,
            Ok((200, _))
        ),
        EngineId::SurrealDb => matches!(
            http(ctx, "GET", &local(ctx, "/health"), &[], None).await,
            Ok((200, _))
        ),
        EngineId::Typesense => {
            matches!(http(ctx, "GET", &local(ctx, "/health"), &[], None).await, Ok((200, body)) if body.contains("true"))
        }
        EngineId::VictoriaMetrics => matches!(
            http(ctx, "GET", &local(ctx, "/health"), &[], None).await,
            Ok((200, _))
        ),
        EngineId::Weaviate => matches!(
            http(ctx, "GET", &local(ctx, "/v1/.well-known/ready"), &[], None).await,
            Ok((200, _))
        ),
        _ => false,
    }
}

fn weaviate_id(round: u32) -> String {
    format!("5b6a08ba-1d46-43aa-89cc-8b070790c6{round:02x}")
}

/// Tulis data uji lewat protokol asli server.
async fn write(ctx: &Ctx, round: u32) -> Result<(), String> {
    let tag = format!("round{round}");
    match ctx.id {
        EngineId::ClickHouse => {
            let post = |sql: String| async move {
                http(ctx, "POST", &local(ctx, "/"), &[], Some(&sql)).await
            };
            if round == 1 {
                let (s, b) = post("CREATE TABLE IF NOT EXISTS items (id UInt32, name String) ENGINE = MergeTree ORDER BY id".into()).await?;
                if s != 200 {
                    return Err(format!("create: {s} {b}"));
                }
            }
            let (s, b) = post(format!("INSERT INTO items VALUES ({round}, '{tag}')")).await?;
            if s != 200 {
                return Err(format!("insert: {s} {b}"));
            }
            Ok(())
        }
        EngineId::Dolt => {
            if round == 1 {
                dolt(ctx, "CREATE DATABASE IF NOT EXISTS shop")?;
                dolt(
                    ctx,
                    "CREATE TABLE shop.items (id INT PRIMARY KEY, name VARCHAR(30))",
                )?;
            }
            dolt(
                ctx,
                &format!("INSERT INTO shop.items VALUES ({round}, '{tag}')"),
            )
            .map(drop)
        }
        EngineId::Dragonfly => {
            let out = resp(ctx.port, &ctx.secret, &[&["SET", &tag, "hello"]])?;
            if out.contains("-ERR") || out.contains("-WRONGPASS") {
                return Err(out);
            }
            Ok(())
        }
        EngineId::H2 => {
            let url = format!("jdbc:h2:tcp://127.0.0.1:{}/dbrun", ctx.port);
            if round == 1 {
                jdbc(
                    ctx,
                    &url,
                    "sa",
                    &["CREATE TABLE items (id INT PRIMARY KEY, name VARCHAR(30))"],
                )?;
            }
            jdbc(
                ctx,
                &url,
                "sa",
                &[&format!("INSERT INTO items VALUES ({round}, '{tag}')")],
            )
            .map(drop)
        }
        EngineId::Hsqldb => {
            let url = format!("jdbc:hsqldb:hsql://127.0.0.1:{}/dbrun", ctx.port);
            if round == 1 {
                jdbc(
                    ctx,
                    &url,
                    "SA",
                    &["CREATE TABLE items (id INT PRIMARY KEY, name VARCHAR(30))"],
                )?;
            }
            jdbc(
                ctx,
                &url,
                "SA",
                &[&format!("INSERT INTO items VALUES ({round}, '{tag}')")],
            )
            .map(drop)
        }
        EngineId::InfluxDb => {
            if round == 1 {
                // Tepat setelah mulai, /health sudah "pass" tetapi setup masih menjawab 503.
                let mut last = String::new();
                let mut created = false;
                for _ in 0..20 {
                    let (s, b) = http(ctx, "POST", &local(ctx, "/api/v2/setup"), &[("Content-Type", "application/json")],
                        Some(r#"{"username":"admin","password":"password1234","org":"o","bucket":"b","token":"tok-dbrun-e2e"}"#)).await?;
                    if s == 201 {
                        created = true;
                        break;
                    }
                    last = format!("{s} {b}");
                    tokio::time::sleep(Duration::from_millis(500)).await;
                }
                if !created {
                    return Err(format!("setup: {last}"));
                }
            }
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs();
            let line = format!("m,tag={tag} v={round} {now}");
            let (s, b) = http(
                ctx,
                "POST",
                &local(ctx, "/api/v2/write?org=o&bucket=b&precision=s"),
                &[("Authorization", "Token tok-dbrun-e2e")],
                Some(&line),
            )
            .await?;
            if s != 204 {
                return Err(format!("write: {s} {b}"));
            }
            Ok(())
        }
        EngineId::Meilisearch => {
            let (s, b) = http(
                ctx,
                "POST",
                &local(ctx, "/indexes/movies/documents"),
                &[
                    ("Content-Type", "application/json"),
                    ("Authorization", &format!("Bearer {}", ctx.secret)),
                ],
                Some(&format!(r#"[{{"id":{round},"title":"{tag}"}}]"#)),
            )
            .await?;
            if s != 202 {
                return Err(format!("add: {s} {b}"));
            }
            let uid = serde_json::from_str::<serde_json::Value>(&b).map_err(|e| e.to_string())?["taskUid"].as_u64().ok_or("no taskUid")?;
            for _ in 0..40 {
                let (_, task) = http(
                    ctx,
                    "GET",
                    &local(ctx, &format!("/tasks/{uid}")),
                    &[("Authorization", &format!("Bearer {}", ctx.secret))],
                    None,
                )
                .await?;
                if task.contains("\"succeeded\"") {
                    return Ok(());
                }
                if task.contains("\"failed\"") {
                    return Err(task);
                }
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
            Err("task never finished".into())
        }
        EngineId::Nats => {
            if round == 1 {
                let reply = nats_request(
                    ctx.port,
                    "$JS.API.STREAM.CREATE.ORDERS",
                    r#"{"name":"ORDERS","subjects":["orders.*"],"storage":"file"}"#,
                )?;
                if !reply.contains("\"config\"") {
                    return Err(format!("stream create: {reply}"));
                }
            }
            let reply = nats_request(ctx.port, "orders.new", &tag)?;
            if !reply.contains("\"seq\"") {
                return Err(format!("publish: {reply}"));
            }
            Ok(())
        }
        EngineId::Neo4j => {
            let url = format!("http://127.0.0.1:{}/db/neo4j/query/v2", ctx.port - 213);
            let auth = basic("neo4j", &ctx.secret);
            let body = format!(r#"{{"statement":"CREATE (:Person {{name:'{tag}'}})"}}"#);
            let (s, b) = http(
                ctx,
                "POST",
                &url,
                &[
                    ("Authorization", &auth),
                    ("Content-Type", "application/json"),
                ],
                Some(&body),
            )
            .await?;
            if !(200..300).contains(&s) {
                return Err(format!("create: {s} {b}"));
            }
            Ok(())
        }
        EngineId::Rqlite => {
            let statements = if round == 1 {
                format!(
                    r#"["CREATE TABLE items (id INTEGER NOT NULL PRIMARY KEY, name TEXT)","INSERT INTO items(id,name) VALUES({round},'{tag}')"]"#
                )
            } else {
                format!(r#"["INSERT INTO items(id,name) VALUES({round},'{tag}')"]"#)
            };
            let (s, b) = http(
                ctx,
                "POST",
                &local(ctx, "/db/execute?transaction"),
                &[("Content-Type", "application/json")],
                Some(&statements),
            )
            .await?;
            if s != 200 || b.contains("\"error\"") {
                return Err(format!("{s} {b}"));
            }
            Ok(())
        }
        EngineId::SurrealDb => {
            let auth = basic("root", &ctx.secret);
            if round == 1 {
                let (s, b) = http(ctx, "POST", &local(ctx, "/sql"), &[("Authorization", &auth), ("Accept", "application/json")],
                    Some("DEFINE NAMESPACE IF NOT EXISTS test; USE NS test; DEFINE DATABASE IF NOT EXISTS test;")).await?;
                if s != 200 || b.contains("\"ERR\"") {
                    return Err(format!("define: {s} {b}"));
                }
            }
            let (s, b) = http(
                ctx,
                "POST",
                &local(ctx, "/sql"),
                &[
                    ("Authorization", &auth),
                    ("Accept", "application/json"),
                    ("surreal-ns", "test"),
                    ("surreal-db", "test"),
                    ("NS", "test"),
                    ("DB", "test"),
                ],
                Some(&format!("CREATE person:r{round} SET name = '{tag}'")),
            )
            .await?;
            if s != 200 || b.contains("\"ERR\"") {
                return Err(format!("{s} {b}"));
            }
            Ok(())
        }
        EngineId::Typesense => {
            let key = [
                ("X-TYPESENSE-API-KEY", ctx.secret.as_str()),
                ("Content-Type", "application/json"),
            ];
            if round == 1 {
                let (s, b) = http(
                    ctx,
                    "POST",
                    &local(ctx, "/collections"),
                    &key,
                    Some(r#"{"name":"books","fields":[{"name":"title","type":"string"}]}"#),
                )
                .await?;
                if s != 201 {
                    return Err(format!("create collection: {s} {b}"));
                }
            }
            let (s, b) = http(
                ctx,
                "POST",
                &local(ctx, "/collections/books/documents"),
                &key,
                Some(&format!(r#"{{"id":"{round}","title":"{tag}"}}"#)),
            )
            .await?;
            if s != 201 {
                return Err(format!("add: {s} {b}"));
            }
            Ok(())
        }
        EngineId::VictoriaMetrics => {
            // Cap waktu lampau: VictoriaMetrics menyembunyikan data 30 detik terakhir (-search.latencyOffset).
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis()
                - 300_000;
            let (s, b) = http(
                ctx,
                "POST",
                &local(ctx, "/api/v1/import/prometheus"),
                &[],
                Some(&format!("dbrun_{tag} {round}0 {stamp}\n")),
            )
            .await?;
            if s != 204 && s != 200 {
                return Err(format!("import: {s} {b}"));
            }
            let _ = http(ctx, "GET", &local(ctx, "/internal/force_flush"), &[], None).await;
            Ok(())
        }
        EngineId::Weaviate => {
            let bearer = format!("Bearer {}", ctx.secret);
            let json = [
                ("Content-Type", "application/json"),
                ("Authorization", bearer.as_str()),
            ];
            if round == 1 {
                let (s, b) = http(ctx, "POST", &local(ctx, "/v1/schema"), &json, Some(r#"{"class":"Article","vectorizer":"none","properties":[{"name":"title","dataType":["text"]}]}"#)).await?;
                if s != 200 {
                    return Err(format!("schema: {s} {b}"));
                }
            }
            let id = weaviate_id(round);
            let (s, b) = http(ctx, "POST", &local(ctx, "/v1/objects"), &json,
                Some(&format!(r#"{{"class":"Article","id":"{id}","properties":{{"title":"{tag}"}},"vector":[0.1,0.2,0.3]}}"#))).await?;
            if s != 200 {
                return Err(format!("object: {s} {b}"));
            }
            Ok(())
        }
        _ => Err("no scenario".into()),
    }
}

/// Pastikan data `round` terbaca.
async fn verify(ctx: &Ctx, round: u32) -> Result<(), String> {
    let tag = format!("round{round}");
    match ctx.id {
        EngineId::ClickHouse => {
            let (s, b) = http(
                ctx,
                "POST",
                &local(ctx, "/"),
                &[],
                Some("SELECT name FROM items ORDER BY id FORMAT TSV"),
            )
            .await?;
            expect_contains("select", s, &b, &tag)
        }
        EngineId::Dolt => {
            let out = dolt(ctx, "SELECT name FROM shop.items")?;
            out.contains(&tag).then_some(()).ok_or(out)
        }
        EngineId::Dragonfly => {
            let out = resp(ctx.port, &ctx.secret, &[&["GET", &tag]])?;
            out.contains("hello").then_some(()).ok_or(out)
        }
        EngineId::H2 => {
            let out = jdbc(
                ctx,
                &format!("jdbc:h2:tcp://127.0.0.1:{}/dbrun", ctx.port),
                "sa",
                &["SELECT name FROM items"],
            )?;
            out.contains(&tag).then_some(()).ok_or(out)
        }
        EngineId::Hsqldb => {
            let out = jdbc(
                ctx,
                &format!("jdbc:hsqldb:hsql://127.0.0.1:{}/dbrun", ctx.port),
                "SA",
                &["SELECT name FROM items"],
            )?;
            out.contains(&tag).then_some(()).ok_or(out)
        }
        EngineId::InfluxDb => {
            let flux =
                r#"from(bucket:"b") |> range(start:-30d) |> filter(fn:(r)=>r._measurement=="m")"#;
            let (s, b) = http(
                ctx,
                "POST",
                &local(ctx, "/api/v2/query?org=o"),
                &[
                    ("Authorization", "Token tok-dbrun-e2e"),
                    ("Content-Type", "application/vnd.flux"),
                    ("Accept", "application/csv"),
                ],
                Some(flux),
            )
            .await?;
            expect_contains("flux", s, &b, &tag)
        }
        EngineId::Meilisearch => {
            let (s, b) = http(
                ctx,
                "GET",
                &local(ctx, &format!("/indexes/movies/documents/{round}")),
                &[("Authorization", &format!("Bearer {}", ctx.secret))],
                None,
            )
            .await?;
            expect_contains("document", s, &b, &tag)
        }
        EngineId::Nats => {
            let reply = nats_request(ctx.port, "$JS.API.STREAM.INFO.ORDERS", "")?;
            // Setiap putaran menerbitkan satu pesan; jumlah pesan minimal sebanyak putaran.
            let messages = reply
                .split("\"messages\":")
                .nth(1)
                .and_then(|rest| rest.split([',', '}']).next())
                .and_then(|n| n.trim().parse::<u32>().ok());
            match messages {
                Some(n) if n == round => Ok(()),
                other => Err(format!(
                    "stream has {other:?} messages, expected {round}: {reply}"
                )),
            }
        }
        EngineId::Neo4j => {
            let url = format!("http://127.0.0.1:{}/db/neo4j/query/v2", ctx.port - 213);
            let (s, b) = http(
                ctx,
                "POST",
                &url,
                &[
                    ("Authorization", &basic("neo4j", &ctx.secret)),
                    ("Content-Type", "application/json"),
                ],
                Some(r#"{"statement":"MATCH (p:Person) RETURN p.name AS name"}"#),
            )
            .await?;
            expect_contains("match", s, &b, &tag)
        }
        EngineId::Rqlite => {
            let (s, b) = http(
                ctx,
                "GET",
                &local(ctx, "/db/query?q=SELECT%20name%20FROM%20items&level=strong"),
                &[],
                None,
            )
            .await?;
            expect_contains("query", s, &b, &tag)
        }
        EngineId::SurrealDb => {
            let auth = basic("root", &ctx.secret);
            let (s, b) = http(
                ctx,
                "POST",
                &local(ctx, "/sql"),
                &[
                    ("Authorization", &auth),
                    ("Accept", "application/json"),
                    ("surreal-ns", "test"),
                    ("surreal-db", "test"),
                    ("NS", "test"),
                    ("DB", "test"),
                ],
                Some("SELECT * FROM person"),
            )
            .await?;
            expect_contains("select", s, &b, &tag)
        }
        EngineId::Typesense => {
            let (s, b) = http(
                ctx,
                "GET",
                &local(ctx, &format!("/collections/books/documents/{round}")),
                &[("X-TYPESENSE-API-KEY", &ctx.secret)],
                None,
            )
            .await?;
            expect_contains("document", s, &b, &tag)
        }
        EngineId::VictoriaMetrics => {
            let mut last = Err("no attempt".to_owned());
            for _ in 0..15 {
                let (s, b) = http(
                    ctx,
                    "GET",
                    &local(
                        ctx,
                        &format!("/api/v1/query?query=last_over_time(dbrun_{tag}[1d])"),
                    ),
                    &[],
                    None,
                )
                .await?;
                last = expect_contains("query", s, &b, &format!("{round}0"));
                if last.is_ok() {
                    break;
                }
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
            last
        }
        EngineId::Weaviate => {
            let id = weaviate_id(round);
            let (s, b) = http(
                ctx,
                "GET",
                &local(ctx, &format!("/v1/objects/Article/{id}")),
                &[("Authorization", &format!("Bearer {}", ctx.secret))],
                None,
            )
            .await?;
            expect_contains("object", s, &b, &tag)
        }
        _ => Err("no scenario".into()),
    }
}

/// Permintaan-balasan NATS lewat protokol teks: satu koneksi, satu inbox.
fn nats_request(port: u16, subject: &str, payload: &str) -> Result<String, String> {
    let message = format!(
        "CONNECT {{\"verbose\":false,\"pedantic\":false,\"headers\":false}}\r\nSUB _INBOX.dbrun 1\r\nPUB {subject} _INBOX.dbrun {}\r\n{payload}\r\nPING\r\n",
        payload.len()
    );
    let text = tcp_exchange(port, message.as_bytes(), "\r\nMSG ")?;
    // Beri waktu payload MSG tiba utuh.
    if let Some(index) = text.find("MSG ") {
        let mut out = text[index..].to_owned();
        for _ in 0..10 {
            if out.trim_end().ends_with('}') {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
            out.push_str(&tcp_exchange(port, b"", "").unwrap_or_default());
        }
        return Ok(out);
    }
    Ok(text)
}

// ---- Alur uji -----------------------------------------------------------------------------------

async fn wait_ready(ctx: &Ctx, seconds: u64) -> bool {
    let deadline = Instant::now() + Duration::from_secs(seconds);
    while Instant::now() < deadline {
        if ready(ctx).await {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    false
}

fn port_open(port: u16) -> bool {
    TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(300)).is_ok()
}

async fn wait_closed(port: u16) -> bool {
    for _ in 0..40 {
        if !port_open(port) {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    false
}

fn print_tree(pid: u32) {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    let Ok(mut system) = System::new() else {
        return;
    };
    system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing()
            .with_exe(UpdateKind::OnlyIfNotSet)
            .with_cmd(UpdateKind::OnlyIfNotSet),
    );
    for child in dbrun::core::usage::process_tree(&system, Pid::from_u32(pid)) {
        if let Some(process) = system.process(child) {
            eprintln!(
                "    tree {child} parent={:?} name={:?} exe={:?}",
                process.parent(),
                process.name(),
                process.exe()
            );
        }
    }
}

/// Proses yang berjalan dari folder binary (untuk diagnosis).
fn list_processes(dir: &Path) {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    let Ok(mut system) = System::new() else {
        return;
    };
    system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing()
            .with_exe(UpdateKind::OnlyIfNotSet)
            .with_cmd(UpdateKind::OnlyIfNotSet),
    );
    let root = dir.to_string_lossy().to_lowercase().replace('\\', "/");
    for (pid, process) in system.processes() {
        if let Some(exe) = process.exe() {
            let text = exe.to_string_lossy().to_lowercase().replace('\\', "/");
            if text.contains(&root) {
                eprintln!(
                    "    process {pid} parent={:?} exe={} cmd={:?}",
                    process.parent(),
                    exe.display(),
                    process.cmd()
                );
            }
        }
    }
}

fn dump_logs(manager: &DatabaseManager, id: EngineId, last: usize) {
    if let Ok(logs) = manager.subscribe_logs(id) {
        let skip = logs.history.len().saturating_sub(last);
        for entry in logs.history.iter().skip(skip) {
            eprintln!("    [{id:?} log] {}", entry.message);
        }
    }
}

/// Soket TCP yang didengarkan pohon proses `pid` dan tidak terikat ke loopback.
fn exposed_listeners(pid: u32) -> Vec<String> {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
    let Ok(mut system) = System::new() else {
        return Vec::new();
    };
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    let tree: Vec<u32> = dbrun::core::usage::process_tree(&system, Pid::from_u32(pid))
        .into_iter()
        .map(Pid::as_u32)
        .collect();
    let mut found = Vec::new();
    if cfg!(windows) {
        let Ok(output) = Command::new("netstat").args(["-ano", "-p", "tcp"]).output() else {
            return found;
        };
        for line in String::from_utf8_lossy(&output.stdout).lines() {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 5
                && parts[3] == "LISTENING"
                && let Ok(owner) = parts[4].parse::<u32>()
                && tree.contains(&owner)
                && !parts[1].starts_with("127.")
                && !parts[1].starts_with("[::1]")
            {
                found.push(format!("{} (PID {owner})", parts[1]));
            }
        }
        // IPv6 dengan netstat -p tcpv6.
        if let Ok(output) = Command::new("netstat")
            .args(["-ano", "-p", "tcpv6"])
            .output()
        {
            for line in String::from_utf8_lossy(&output.stdout).lines() {
                let parts: Vec<&str> = line.split_whitespace().collect();
                if parts.len() >= 5
                    && parts[3] == "LISTENING"
                    && let Ok(owner) = parts[4].parse::<u32>()
                    && tree.contains(&owner)
                    && !parts[1].starts_with("[::1]")
                {
                    found.push(format!("{} (PID {owner})", parts[1]));
                }
            }
        }
    } else if let Ok(output) = Command::new("ss").args(["-ltnpH"]).output() {
        for line in String::from_utf8_lossy(&output.stdout).lines() {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 5
                && !parts[3].starts_with("127.")
                && !parts[3].starts_with("[::1]")
                && !parts[3].starts_with("[::ffff:127.")
            {
                let owned = tree.iter().any(|pid| line.contains(&format!("pid={pid},")));
                if owned {
                    found.push(parts[3].to_owned());
                }
            }
        }
    }
    found
}

/// Satu panggilan alat MCP: `(isError, isi)`.
async fn mcp_call(
    ctx: &Ctx,
    port: u16,
    token: &str,
    name: &str,
    args: serde_json::Value,
) -> Result<(bool, serde_json::Value), String> {
    let body = serde_json::json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name,"arguments":args}}).to_string();
    let (status, text) = http(
        ctx,
        "POST",
        &format!("http://127.0.0.1:{port}/mcp"),
        &[
            ("Authorization", &format!("Bearer {token}")),
            ("Content-Type", "application/json"),
        ],
        Some(&body),
    )
    .await?;
    if status != 200 {
        return Err(format!("HTTP {status}: {text}"));
    }
    let value: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("{e}: {text}"))?;
    if let Some(error) = value.get("error") {
        return Err(format!("protocol error: {error}"));
    }
    let result = &value["result"];
    let content = result["content"][0]["text"].as_str().unwrap_or_default();
    Ok((
        result["isError"].as_bool().unwrap_or(false),
        serde_json::from_str(content).unwrap_or(serde_json::Value::String(content.to_owned())),
    ))
}

/// Alat MCP terhadap engine yang sedang berjalan: baca, kelola, dan penolakan yang sopan untuk
/// alat data pada engine tanpa klien data.
async fn mcp_steps(
    manager: &Arc<DatabaseManager>,
    ctx: &Ctx,
    report: &mut Report,
) -> Result<(), Error> {
    use dbrun::mcp::McpServer;
    let id = ctx.id;
    manager.ensure_mcp_token().await?;
    manager.set_mcp_write(true).await?;
    manager.set_mcp_manage(true).await?;
    let token = manager.configuration().await.mcp.token;
    let server =
        McpServer::start(Arc::clone(manager), 0, Arc::new(tokio::sync::Notify::new())).await?;
    let port = server.port();
    let engine = id.as_str();
    let call = |name: &'static str, args: serde_json::Value| {
        let token = token.clone();
        async move { mcp_call(ctx, port, &token, name, args).await }
    };

    match call("list_databases", serde_json::json!({})).await {
        Ok((false, value)) => {
            let entry = value["engines"]
                .as_array()
                .and_then(|list| list.iter().find(|e| e["engine"] == engine))
                .cloned();
            match entry {
                Some(e)
                    if e["running"] == true && e["port"] == ctx.port && e["installed"] == true =>
                {
                    report.note(format!(
                        "ok   mcp list_databases: kind={} can_run_query={}",
                        e["kind"], e["can_run_query"]
                    ));
                }
                other => report.fail("mcp list_databases", format!("unexpected entry: {other:?}")),
            }
        }
        other => report.fail("mcp list_databases", format!("{other:?}")),
    }
    match call("get_connection_info", serde_json::json!({"engine": engine})).await {
        Ok((false, value)) => report.note(format!(
            "ok   mcp get_connection_info: {}",
            value.to_string().chars().take(220).collect::<String>()
        )),
        other => report.fail("mcp get_connection_info", format!("{other:?}")),
    }
    match call("get_logs", serde_json::json!({"engine": engine})).await {
        Ok((false, value)) if !value.to_string().is_empty() => {
            let text = value.to_string();
            if text.contains("lines\":[]") || text.len() < 40 {
                report.fail("mcp get_logs", format!("looks empty: {text}"));
            } else {
                report.note("ok   mcp get_logs");
            }
        }
        other => report.fail("mcp get_logs", format!("{other:?}")),
    }
    match call("get_resource_usage", serde_json::json!({"engine": engine})).await {
        Ok((false, value)) => report.note(format!(
            "ok   mcp get_resource_usage: {:?}",
            format!("{value:?}").chars().take(300).collect::<String>()
        )),
        other => report.fail("mcp get_resource_usage", format!("{other:?}")),
    }
    match call("list_versions", serde_json::json!({"engine": engine})).await {
        Ok((false, _)) => report.note("ok   mcp list_versions"),
        other => report.fail("mcp list_versions", format!("{other:?}")),
    }
    // Engine tanpa klien data: harus galat yang jelas, bukan crash atau sukses palsu.
    for (name, args) in [
        ("list_containers", serde_json::json!({"engine": engine})),
        ("list_objects", serde_json::json!({"engine": engine})),
        (
            "run_query",
            serde_json::json!({"engine": engine, "statement": "SELECT 1"}),
        ),
        (
            "read_rows",
            serde_json::json!({"engine": engine, "name": "x"}),
        ),
        (
            "describe_object",
            serde_json::json!({"engine": engine, "name": "x"}),
        ),
        ("get_config", serde_json::json!({"engine": engine})),
        (
            "manage_database",
            serde_json::json!({"engine": engine, "action": "create", "name": "x"}),
        ),
        (
            "set_admin_password",
            serde_json::json!({"engine": engine, "password": "Abcdefgh123456"}),
        ),
        ("list_extensions", serde_json::json!({"engine": engine})),
    ] {
        match call(name, args).await {
            Ok((true, value)) => report.note(format!(
                "ok   mcp {name} refused: {}",
                value.to_string().chars().take(110).collect::<String>()
            )),
            Ok((false, value)) => report.note(format!(
                "note mcp {name} succeeded: {}",
                value.to_string().chars().take(110).collect::<String>()
            )),
            Err(error) => report.fail(&format!("mcp {name}"), error),
        }
    }
    // Kelola: restart lewat MCP, data tetap ada.
    match call(
        "control_engine",
        serde_json::json!({"engine": engine, "action": "restart"}),
    )
    .await
    {
        Ok((false, _)) => {
            if wait_ready(ctx, 240).await {
                let r = verify(ctx, 1).await;
                report.check("mcp restart keeps data", r);
            } else {
                report.fail("mcp control_engine", "not ready after restart");
            }
        }
        other => {
            report.fail("mcp control_engine restart", format!("{other:?}"));
            dump_logs(manager, id, 25);
        }
    }
    server.stop().await;
    manager.set_mcp_write(false).await?;
    manager.set_mcp_manage(false).await?;
    Ok(())
}

/// Tanpa kunci ditolak, dan tanpa CORS terbuka, untuk engine yang dikunci atau menolak CORS.
async fn security_checks(ctx: &Ctx, report: &mut Report) {
    let origin = [("Origin", "http://evil.example")];
    match ctx.id {
        EngineId::Meilisearch | EngineId::Weaviate => {
            let path = if ctx.id == EngineId::Meilisearch {
                "/indexes"
            } else {
                "/v1/schema"
            };
            match http(ctx, "GET", &local(ctx, path), &[], None).await {
                Ok((401 | 403, _)) => report.note("ok   unauthenticated request refused"),
                other => report.fail(
                    "auth",
                    format!("request without key was not refused: {other:?}"),
                ),
            }
        }
        EngineId::VictoriaMetrics => {
            let response = ctx
                .client
                .get(local(ctx, "/api/v1/query?query=up"))
                .header("Origin", origin[0].1)
                .send()
                .await;
            match response {
                Ok(r) if r.headers().contains_key("access-control-allow-origin") => {
                    report.fail("cors", "Access-Control-Allow-Origin is still sent");
                }
                Ok(_) => report.note("ok   no CORS header"),
                Err(error) => report.fail("cors", error),
            }
        }
        EngineId::Nats => {
            // Port monitor menjawab HTTP; web URL harus mengarah ke sana.
            match http(ctx, "GET", &local_at(ctx.port + 4000, "/varz"), &[], None).await {
                Ok((200, _)) => report.note("ok   monitor answers HTTP"),
                other => report.fail("monitor", format!("{other:?}")),
            }
        }
        _ => {}
    }
}

fn local_at(port: u16, path: &str) -> String {
    format!("http://127.0.0.1:{port}{path}")
}

async fn scenario(id: EngineId) -> Result<(), Error> {
    assert!(
        std::env::var_os("DBRUN_HOME").is_some(),
        "set DBRUN_HOME to a scratch folder before running this test"
    );
    let mut report = Report {
        id,
        findings: Vec::new(),
    };
    let manager = Arc::new(DatabaseManager::load(
        AppPaths::discover()?,
        engines::registered(),
    )?);
    let Some(release) = latest_stable(engines::releases(id)) else {
        report.note("no package for this platform: skipped");
        return Ok(());
    };

    // 1. Pasang.
    let started = Instant::now();
    if let Err(error) = manager.install(id, release.version, &|_| {}).await {
        report.fail("install", error);
        panic!("{:?}: install failed, nothing else can run", id);
    }
    report.note(format!(
        "installed {} in {:.1}s",
        release.version,
        started.elapsed().as_secs_f32()
    ));
    manager
        .set_port(id, NonZeroU16::new(port_of(id)).unwrap())
        .await?;
    // Uji port tambahan yang bentrok: port ini dipegang program lain selama uji.
    let _blocker = std::env::var("DBRUN_E2E_BLOCK_PORT")
        .ok()
        .and_then(|port| port.parse::<u16>().ok())
        .map(|port| std::net::TcpListener::bind(("127.0.0.1", port)).expect("block port"));
    // Mulai dari data bersih bila sudah pernah dijalankan.
    let _ = manager.reset_data(id).await;
    if id == EngineId::ClickHouse && std::env::var_os("DBRUN_E2E_WORKAROUNDS").is_some() {
        let config = manager.configuration().await;
        let data = config.databases[&id].instance().data_dir;
        for name in ["data", "tmp", "user_files"] {
            std::fs::create_dir_all(data.join(name))?;
        }
        report.note("workaround: pre-created ClickHouse data/tmp/user_files");
    }
    if port_open(port_of(id)) {
        panic!("port {} is already in use on this computer", port_of(id));
    }

    let info = manager.connection_info(id).await?;
    report.note(format!(
        "connection: {} user={:?} password_set={}",
        info.connection_string,
        info.username,
        info.password.is_some()
    ));
    report.note(format!("jdbc: {:?}", info.jdbc_url));
    let tools = manager.client_tools(id).await?;
    report.note(format!("client command: {:?}", tools.command));
    report.note(format!("web url: {:?}", tools.web_url));
    for log in manager.log_files(id).await? {
        report.note(format!("log file: {} -> {}", log.label, log.path.display()));
    }

    // 2. Jalankan.
    let mut ctx = context(&manager, id).await?;
    let t = Instant::now();
    if _blocker.is_some() {
        // Port tambahan dipegang program lain: start harus ditolak dengan pesan yang menyebut port itu.
        let port = std::env::var("DBRUN_E2E_BLOCK_PORT").unwrap_or_default();
        match manager.start(id).await {
            Err(error) if error.to_string().contains(&port) => {
                report.note(format!("ok   start refused: {error}"));
                return Ok(());
            }
            other => panic!("start with port {port} blocked: {other:?}"),
        }
    }
    let status = manager.start(id).await?;
    let EngineStatus::Running { pid } = status else {
        dump_logs(&manager, id, 40);
        panic!("{id:?} did not report Running");
    };
    if !wait_ready(&ctx, 240).await {
        dump_logs(&manager, id, 60);
        report.fail("start", "server never became ready");
        let _ = manager.stop(id).await;
        panic!("{id:?} never became ready: {:?}", report.findings);
    }
    report.note(format!("ready after {:.1}s", t.elapsed().as_secs_f32()));
    if !matches!(manager.status(id).await?, EngineStatus::Running { .. }) {
        report.fail("status", "manager does not report Running after start");
    }

    // 3. Keamanan: hanya loopback.
    let mut exposed = exposed_listeners(pid);
    if id == EngineId::Weaviate {
        // Sisa yang diketahui: gRPC (butuh API key) dan port data klaster tidak bisa diikat ke loopback.
        exposed.retain(|text| !text.ends_with(":50051") && !text.ends_with(":7947"));
    }
    if exposed.is_empty() {
        report.note("ok   only loopback listeners");
    } else {
        report.fail(
            "network exposure",
            format!("listening beyond loopback: {exposed:?}"),
        );
    }

    // 4. Log dan URL web.
    tokio::time::sleep(Duration::from_secs(2)).await;
    let history = manager.subscribe_logs(id)?.history.len();
    report.note(format!("{history} log lines captured"));
    if id == EngineId::ClickHouse
        && manager.subscribe_logs(id)?.history.iter().any(|entry| {
            entry
                .message
                .contains("Sending crash reports is initialized")
        })
    {
        report.fail("telemetry", "ClickHouse crash reporting is enabled");
    }
    if history == 0 {
        report.fail("logs", "no output captured from the server");
    }
    for log in manager.log_files(id).await? {
        if !log.path.is_file() {
            report.fail(
                "log file",
                format!("{} was not created at {}", log.label, log.path.display()),
            );
        }
    }
    if let Some(url) = &tools.web_url {
        let result = ctx
            .client
            .get(url)
            .send()
            .await
            .map(|r| r.status().as_u16());
        match result {
            Ok(code) if code < 400 => report.note(format!("ok   web url {url} -> {code}")),
            Ok(code) => report.fail("web url", format!("{url} answered {code}")),
            Err(error) => report.fail("web url", format!("{url}: {error}")),
        }
    }

    // 4b. Pemeriksaan keamanan khusus engine.
    security_checks(&ctx, &mut report).await;

    // 5. Tulis dan baca.
    let ok = report.check("write round 1", write(&ctx, 1).await);
    if ok {
        let r = verify(&ctx, 1).await;
        report.check("read round 1", r);
    }

    // 5b. MCP.
    if let Err(error) = mcp_steps(&manager, &ctx, &mut report).await {
        report.fail("mcp", error);
    }

    // 6. Hentikan segera setelah menulis (uji ketahanan data) dan ukur waktunya.
    if std::env::var_os("DBRUN_E2E_TREE").is_some() {
        print_tree(pid);
    }
    // ClickHouse: klien yang membiarkan koneksi HTTP terbuka tidak boleh menahan penghentian.
    let _held = (id == EngineId::ClickHouse).then(|| {
        use std::io::Write;
        let mut stream = TcpStream::connect(("127.0.0.1", ctx.port)).expect("connect");
        let _ =
            stream.write_all(b"GET /ping HTTP/1.1\r\nHost: x\r\nConnection: keep-alive\r\n\r\n");
        stream
    });
    let t = Instant::now();
    manager.stop(id).await?;
    let took = t.elapsed();
    report.note(format!("stopped in {:.1}s", took.as_secs_f32()));
    let after = manager.status(id).await?;
    if !matches!(after, EngineStatus::Stopped) {
        report.fail(
            "stop",
            format!("status is {after:?} after stop (was PID {pid})"),
        );
        list_processes(&ctx.binary_dir);
    }
    if !wait_closed(ctx.port).await {
        report.fail("stop", "port still open 10s after stop");
    }
    if took.as_secs() >= manager_timeout_secs(id) {
        report.fail(
            "stop",
            format!("stop took {took:?}, the graceful timeout was likely hit (force kill)"),
        );
    }
    let logs_after_stop = manager.subscribe_logs(id)?.history;
    if logs_after_stop
        .iter()
        .any(|entry| entry.message.contains("Forcing it to stop"))
    {
        report.fail("stop", "the manager had to force the server to stop");
        dump_logs(&manager, id, 12);
    }

    // 7. Jalankan lagi: data harus bertahan.
    manager.start(id).await?;
    if wait_ready(&ctx, 240).await {
        report.note("ok   restart");
        let r = verify(&ctx, 1).await;
        report.check("data survives restart", r);
        let r = write(&ctx, 2).await;
        report.check("write round 2", r);
    } else {
        dump_logs(&manager, id, 60);
        report.fail("restart", "server never became ready after restart");
    }
    manager.stop(id).await?;
    wait_closed(ctx.port).await;

    // 8. Cadangan: simpan keadaan ronde 2, ubah ke ronde 3, pulihkan.
    match manager.create_backup(id).await {
        Ok(backup) => {
            report.note(format!("backup {} ({} bytes)", backup.name, backup.size));
            manager.start(id).await?;
            if wait_ready(&ctx, 240).await {
                let r = write(&ctx, 3).await;
                report.check("write round 3", r);
            }
            manager.stop(id).await?;
            wait_closed(ctx.port).await;
            match manager.restore_backup(id, &backup.name).await {
                Ok(()) => {
                    ctx = context(&manager, id).await?;
                    manager.start(id).await?;
                    if wait_ready(&ctx, 240).await {
                        let r = verify(&ctx, 2).await;
                        report.check("restored data has round 2", r);
                        match verify(&ctx, 3).await {
                            Err(_) => report.note("ok   round 3 gone after restore"),
                            Ok(()) => report.fail(
                                "restore",
                                "round 3 is still present after restoring the backup",
                            ),
                        }
                    } else {
                        dump_logs(&manager, id, 60);
                        report.fail("restore", "server never became ready after restore");
                    }
                    manager.stop(id).await?;
                    wait_closed(ctx.port).await;
                }
                Err(error) => report.fail("restore", error),
            }
            let _ = manager.delete_backup(id, &backup.name).await;
        }
        Err(error) => report.fail("backup", error),
    }

    // 9. Ambil alih proses yatim: server dijalankan manajer A, manajer B (aplikasi baru) harus
    //    menemukannya, melaporkan Running, dan bisa menghentikannya.
    manager.start(id).await?;
    if wait_ready(&ctx, 240).await {
        let second = DatabaseManager::load(AppPaths::discover()?, engines::registered())?;
        match second.status(id).await? {
            EngineStatus::Running { .. } => {
                report.note("ok   second manager adopts the running server");
                if let Err(error) = second.stop(id).await {
                    report.fail("orphan stop", error);
                }
                if !wait_closed(ctx.port).await {
                    report.fail(
                        "orphan stop",
                        "port still open after the adopting manager stopped it",
                    );
                }
            }
            EngineStatus::Stopped => {
                report.fail(
                    "orphan adoption",
                    "second manager reports Stopped while the server is running",
                );
            }
        }
    } else {
        dump_logs(&manager, id, 40);
        report.fail("orphan step", "server never became ready before adoption");
    }
    manager.stop(id).await?;
    wait_closed(ctx.port).await;

    // 10. Atur ulang: data hilang, server tetap bisa dijalankan dengan rahasia baru.
    match manager.reset_data(id).await {
        Ok(()) => {
            ctx = context(&manager, id).await?;
            manager.start(id).await?;
            if wait_ready(&ctx, 240).await {
                match verify(&ctx, 1).await {
                    Err(_) => report.note("ok   data gone after reset"),
                    Ok(()) => report.fail("reset", "data survived reset_data"),
                }
                let r = write(&ctx, 1).await;
                report.check("write after reset", r);
            } else {
                dump_logs(&manager, id, 60);
                report.fail("reset", "server never became ready after reset");
            }
            manager.stop(id).await?;
            wait_closed(ctx.port).await;
        }
        Err(error) => report.fail("reset", error),
    }

    // 11. Pastikan tidak ada proses yang tertinggal.
    if port_open(ctx.port) {
        report.fail("cleanup", "port is still open at the end of the test");
    }
    // Pastikan port tambahan yang ikut diturunkan pun tertutup.
    for extra in extra_ports(id, ctx.port) {
        if port_open(extra) {
            report.fail(
                "cleanup",
                format!("secondary port {extra} is still open after stop"),
            );
        }
    }

    // 12. Lepas pasang (opsional): binary hilang, data tetap.
    if std::env::var_os("DBRUN_E2E_UNINSTALL").is_some() {
        let config = manager.configuration().await;
        let instance = config.databases[&id].instance();
        match manager.uninstall(id, release.version).await {
            Ok(()) => {
                if instance.binary_dir.exists() {
                    report.fail(
                        "uninstall",
                        format!(
                            "binary folder still exists: {}",
                            instance.binary_dir.display()
                        ),
                    );
                } else {
                    report.note("ok   uninstall removed the binaries");
                }
                if !instance.data_dir.exists() {
                    report.fail("uninstall", "data folder was removed");
                }
            }
            Err(error) => report.fail("uninstall", error),
        }
    }

    eprintln!("==== {id:?}: {} finding(s)", report.findings.len());
    for finding in &report.findings {
        eprintln!("  - {finding}");
    }
    assert!(report.findings.is_empty(), "{id:?}: {:#?}", report.findings);
    Ok(())
}

fn manager_timeout_secs(id: EngineId) -> u64 {
    engines::registered()
        .into_iter()
        .find(|engine| engine.id() == id)
        .map_or(5, |engine| engine.shutdown_timeout().as_secs())
}

fn extra_ports(id: EngineId, port: u16) -> Vec<u16> {
    match id {
        EngineId::ClickHouse => vec![port + 877],
        EngineId::Nats => vec![port + 4000],
        EngineId::Neo4j => vec![port - 213],
        EngineId::Rqlite | EngineId::Typesense => vec![port + 1],
        EngineId::Weaviate => vec![50051],
        _ => Vec::new(),
    }
}

const ALL: [(&str, EngineId); 14] = [
    ("clickhouse", EngineId::ClickHouse),
    ("dolt", EngineId::Dolt),
    ("dragonfly", EngineId::Dragonfly),
    ("h2", EngineId::H2),
    ("hsqldb", EngineId::Hsqldb),
    ("influxdb", EngineId::InfluxDb),
    ("meilisearch", EngineId::Meilisearch),
    ("nats", EngineId::Nats),
    ("neo4j", EngineId::Neo4j),
    ("rqlite", EngineId::Rqlite),
    ("surrealdb", EngineId::SurrealDb),
    ("typesense", EngineId::Typesense),
    ("victoriametrics", EngineId::VictoriaMetrics),
    ("weaviate", EngineId::Weaviate),
];

/// Tanpa harness bawaan: pembantu penghenti Windows memanggil program ini sendiri
/// (`current_exe()`), jadi program uji harus mengenali argumennya seperti `dbrun` sungguhan.
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    #[cfg(windows)]
    if let [command, pid] = args.as_slice()
        && command == engines::STOP_HELPER_ARGUMENT
    {
        if let Err(error) = engines::stop_from_console_helper(pid.parse().unwrap()) {
            eprintln!("{error}");
            std::process::exit(101);
        }
        return;
    }

    let names: Vec<&str> = args
        .iter()
        .map(String::as_str)
        .filter(|a| !a.starts_with("--"))
        .collect();
    if names.is_empty() {
        eprintln!("usage: DBRUN_HOME=<scratch> cargo test --test servers_e2e -- <all | name...>");
        eprintln!("names: {}", ALL.map(|(name, _)| name).join(" "));
        return;
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let mut failed = Vec::new();
    for (name, id) in ALL {
        if !names.contains(&"all") && !names.contains(&name) {
            continue;
        }
        let result = runtime.block_on(async { tokio::spawn(scenario(id)).await });
        match result {
            Ok(Ok(())) => eprintln!("#### {name}: PASSED"),
            Ok(Err(error)) => {
                eprintln!("#### {name}: ERROR {error}");
                failed.push(name);
            }
            Err(_) => {
                eprintln!("#### {name}: FAILED (see FINDING lines above)");
                failed.push(name);
            }
        }
    }
    if !failed.is_empty() {
        eprintln!("failed: {failed:?}");
        std::process::exit(1);
    }
}
