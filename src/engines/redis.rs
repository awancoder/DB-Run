use std::{
    collections::{BTreeMap, HashSet},
    num::NonZeroU16,
};

use async_trait::async_trait;
use tokio::{fs, net::TcpStream, process::Child};

use crate::core::{
    browse::{
        BrowseFeatures, BrowseKind, BrowseObject, Container, Grid, MAX_GRID_ROWS, RowRequest,
    },
    config::{EngineId, InstanceConfig},
    config_edit::{self, Field, Kind, Syntax},
    downloader::ArchiveFormat,
    engine::{
        AdminFeatures, Catalog, Channel, ConnectionInfo, DbEngine, EngineResult, InstallProgress,
        Release, engine_command, major,
    },
};

use crate::i18n::t;

use super::{
    portable, process,
    redis_client::{self, Connection, Reply, text},
};

/// Dari yang terbaru.
const WINDOWS_X64: &[Release] = &[
    Release::new(
        "8.12.2",
        Channel::Stable,
        15,
        "885bbe7c561448d65b7330a74b173a215a9003ef6299eaf765d6e0f9f775c16a",
    ),
    Release::new(
        "8.4.7",
        Channel::Stable,
        12,
        "3a42871a878976ea372db25f8f04190e82403854255a44aa39c349dceec6aea3",
    ),
    Release::new(
        "8.0.6",
        Channel::Stable,
        12,
        "031801d2b2019cf1fd80d4130598483e89bc1476db6c4c13e731b815e9a21191",
    ),
    Release::new(
        "7.4.11",
        Channel::Stable,
        11,
        "ec629971d76756dd040204297f1a92f43848e7a5f4862d39426beeafcca2a2a9",
    ),
    Release::new(
        "7.2.16",
        Channel::Stable,
        10,
        "bcbfda1dda027beaea4d616f8992f9b6353613c1b1f4d0e4a6776940bb036347",
    ),
    Release::new(
        "6.2.24",
        Channel::Stable,
        11,
        "6eb3345be4bccc37660d72b88db56464a0526098e2a249e649ecee160a15d1d2",
    ),
];

pub(super) const CATALOG: Catalog = Catalog {
    windows_x64: WINDOWS_X64,
    linux_x64: &[],
    linux_arm64: &[],
    macos_arm64: &[],
    macos_x64: &[],
};
pub(super) const RELEASES: &[Release] = CATALOG.current();

fn url(version: &str) -> String {
    format!(
        "https://github.com/redis-windows/redis-windows/releases/download/{version}/Redis-{version}-Windows-x64-msys2.zip"
    )
}
const SERVER: &str = "redis-server.exe";
const CONTROL: &str = "redis-cli.exe";
const SETTINGS: &str = "dbrun-redis.conf";
const INITIALIZED: &str = "store/dbrun-redis.conf";

/// Isi bawaan berkas konfigurasi. `requirepass` dipakai DB Run untuk menghubungi dan menghentikan Redis.
fn default_settings(password: &str) -> String {
    format!(
        "# Redis configuration managed by DB Run.\n# The port is passed on the command line by DB Run.\n# Restart Redis to apply changes.\n\nbind 127.0.0.1\nprotected-mode yes\ndaemonize no\nappendonly yes\nrequirepass {password}\n"
    )
}

const FIELDS: &[Field] = &[
    Field {
        key: "maxclients",
        label: "Max clients",
        tip: "Maximum number of clients connected at the same time.",
        kind: Kind::Number {
            min: 1.0,
            max: 100000.0,
            integer: true,
        },
        default: "10000",
    },
    Field {
        key: "timeout",
        label: "Idle timeout (seconds)",
        tip: "Close a connection after this many idle seconds. 0 never closes idle connections.",
        kind: Kind::Number {
            min: 0.0,
            max: 86400.0,
            integer: true,
        },
        default: "0",
    },
    Field {
        key: "databases",
        label: "Databases",
        tip: "Number of numbered databases (SELECT 0 … SELECT n-1).",
        kind: Kind::Number {
            min: 1.0,
            max: 1024.0,
            integer: true,
        },
        default: "16",
    },
    Field {
        key: "maxmemory",
        label: "Memory limit",
        tip: "Maximum memory Redis may use, for example 256mb or 2gb. Empty means no limit.",
        kind: Kind::Text,
        default: "",
    },
    Field {
        key: "maxmemory-policy",
        label: "Eviction policy",
        tip: "What Redis removes when the memory limit is reached.",
        kind: Kind::Choice(&[
            "noeviction",
            "allkeys-lru",
            "volatile-lru",
            "allkeys-lfu",
            "volatile-lfu",
            "allkeys-random",
            "volatile-random",
            "volatile-ttl",
        ]),
        default: "noeviction",
    },
    Field {
        key: "appendonly",
        label: "Append-only file",
        tip: "Log every write to disk so data survives a restart.",
        kind: Kind::Toggle {
            on: "yes",
            off: "no",
        },
        default: "no",
    },
    Field {
        key: "loglevel",
        label: "Log level",
        tip: "How much Redis writes to its log.",
        kind: Kind::Choice(&["debug", "verbose", "notice", "warning"]),
        default: "notice",
    },
    Field {
        key: "slowlog-log-slower-than",
        label: "Slow log threshold (µs)",
        tip: "Commands slower than this are recorded in the slow log. Read it with SLOWLOG GET.",
        kind: Kind::Number {
            min: -1.0,
            max: 600000000.0,
            integer: true,
        },
        default: "10000",
    },
];

const PASSWORD_FIELD: Field = Field {
    key: "requirepass",
    label: "Password",
    tip: "",
    kind: Kind::Text,
    default: "",
};

pub struct Redis;

#[async_trait]
impl DbEngine for Redis {
    fn id(&self) -> EngineId {
        EngineId::Redis
    }

    fn default_port(&self) -> NonZeroU16 {
        NonZeroU16::new(6379).unwrap()
    }

    fn releases(&self) -> &'static [Release] {
        RELEASES
    }

    /// Format RDB/AOF Redis ditulis maju saja, jadi data dipisah per versi mayor.
    fn data_key(&self, version: &str) -> String {
        major(version)
    }

    async fn install(
        &self,
        config: &InstanceConfig,
        release: &Release,
        progress: &(dyn Fn(InstallProgress) + Send + Sync),
    ) -> EngineResult<()> {
        portable::require_supported()?;
        portable::install(
            &config.binary_dir,
            &url(release.version),
            ArchiveFormat::Zip,
            Some(release.sha256),
            &[SERVER, CONTROL, "msys-2.0.dll"],
            progress,
        )
        .await
    }

    async fn init(&self, config: &InstanceConfig) -> EngineResult<()> {
        portable::require_supported()?;
        let Some(instance) = portable::NewInstance::prepare(&config.data_dir, INITIALIZED)? else {
            return Ok(());
        };
        fs::create_dir(instance.data_path()).await?;
        fs::write(
            instance.data_path().join(SETTINGS),
            default_settings(&instance.password),
        )
        .await?;
        instance.commit(&config.data_dir, INITIALIZED)
    }

    fn config_file(&self, config: &InstanceConfig) -> Option<std::path::PathBuf> {
        let path = config.data_dir.join("store").join(SETTINGS);
        path.is_file().then_some(path)
    }

    async fn default_config(&self, config: &InstanceConfig) -> EngineResult<String> {
        Ok(default_settings(&portable::read_password(
            &config.data_dir,
        )?))
    }

    fn config_hint(&self) -> Option<&'static str> {
        Some(
            "Keep the requirepass line: DB Run uses it to connect to and stop Redis. The port is set by DB Run and overrides this file.",
        )
    }

    fn config_syntax(&self) -> Option<Syntax> {
        Some(Syntax::Space)
    }

    fn config_fields(&self) -> &'static [Field] {
        FIELDS
    }

    fn admin_features(&self) -> AdminFeatures {
        AdminFeatures {
            password: true,
            ..AdminFeatures::default()
        }
    }

    async fn set_password(
        &self,
        config: &InstanceConfig,
        password: &str,
        running: bool,
    ) -> EngineResult<()> {
        if let Some(problem) = portable::password_problem(password) {
            return Err(problem.into());
        }
        let old = portable::read_password(&config.data_dir)?;
        if running {
            // Redis menjawab galat dengan kode keluar 0, jadi balasannya diperiksa.
            let reply = process::output(
                engine_command(config.binary_dir.join(CONTROL))
                    .env("REDISCLI_AUTH", &old)
                    .args(["-h", "127.0.0.1", "-p"])
                    .arg(config.port.to_string()),
                t("Changing the Redis password"),
                Some(password),
                Some(&format!("CONFIG SET requirepass {password}\n")),
            )
            .await?;
            if !reply.trim().lines().any(|line| line.trim() == "OK") {
                return Err(crate::tf!(
                    "Redis did not accept the new password ({reply})",
                    reply = reply.trim()
                )
                .into());
            }
        }

        let file = config.data_dir.join("store").join(SETTINGS);
        let previous = fs::read_to_string(&file).await.ok();
        if let Some(text) = &previous {
            let updated = config_edit::set(Syntax::Space, text, &PASSWORD_FIELD, password);
            fs::write(&file, updated).await?;
        }
        if let Err(error) = portable::write_password(&config.data_dir, password) {
            if let Some(text) = previous {
                let _ = fs::write(&file, text).await;
            }
            return Err(error);
        }
        Ok(())
    }

    fn client_command(&self, config: &InstanceConfig) -> Option<String> {
        let password = portable::read_password(&config.data_dir).ok()?;
        Some(format!(
            "redis-cli -h 127.0.0.1 -p {} --user default --pass {password}",
            config.port
        ))
    }

    fn client_environment(&self, config: &InstanceConfig) -> EngineResult<Vec<(String, String)>> {
        Ok(vec![(
            "REDISCLI_AUTH".into(),
            portable::read_password(&config.data_dir)?,
        )])
    }

    fn bin_dir(&self) -> Option<&'static str> {
        Some("")
    }

    async fn start(&self, config: &InstanceConfig) -> EngineResult<Child> {
        portable::require_supported()?;
        let program = fs::canonicalize(config.binary_dir.join(SERVER)).await?;
        let mut command = engine_command(program);
        command
            .current_dir(config.data_dir.join("store"))
            .args([SETTINGS, "--port"])
            .arg(config.port.to_string());
        Ok(process::spawn_server(&mut command)?)
    }

    async fn stop(&self, config: &InstanceConfig, _pid: u32) -> EngineResult<()> {
        let password = portable::read_password(&config.data_dir)?;
        process::checked_output(
            engine_command(config.binary_dir.join(CONTROL))
                .env("REDISCLI_AUTH", &password)
                .args(["-h", "127.0.0.1", "-p"])
                .arg(config.port.to_string())
                .arg("shutdown"),
            t("Stopping Redis"),
            Some(&password),
        )
        .await
    }

    fn connection_info(&self, config: &InstanceConfig) -> EngineResult<ConnectionInfo> {
        let password = portable::read_password(&config.data_dir)?;
        Ok(portable::connection(
            config,
            "redis",
            Some(("default", password)),
            "/0",
        ))
    }

    fn browse_features(&self) -> Option<BrowseFeatures> {
        Some(BrowseFeatures {
            kind: BrowseKind::Redis,
            console: true,
            containers: true,
            where_filter: false,
            sorting: false,
        })
    }

    async fn browse_containers(&self, config: &InstanceConfig) -> EngineResult<Vec<Container>> {
        containers(config).await
    }

    async fn browse_objects(
        &self,
        config: &InstanceConfig,
        container: &str,
        search: &str,
    ) -> EngineResult<Vec<BrowseObject>> {
        objects(config, container, search).await
    }

    async fn browse_rows(
        &self,
        config: &InstanceConfig,
        container: &str,
        object: &BrowseObject,
        request: &RowRequest,
    ) -> EngineResult<Grid> {
        rows(config, container, object, request).await
    }

    async fn browse_structure(
        &self,
        config: &InstanceConfig,
        container: &str,
        object: &BrowseObject,
    ) -> EngineResult<Grid> {
        structure(config, container, object).await
    }

    async fn run_console(
        &self,
        config: &InstanceConfig,
        container: &str,
        input: &str,
    ) -> EngineResult<Grid> {
        console(config, container, input).await
    }

    async fn run_console_read_only(
        &self,
        config: &InstanceConfig,
        container: &str,
        input: &str,
    ) -> EngineResult<Grid> {
        let commands = parse_console(input)?;
        for command in &commands {
            check_read_only(command)?;
        }
        run_commands(config, container, &commands).await
    }
}

// ---- Klien data bawaan ----------------------------------------------------------------------

type Conn = Connection<TcpStream>;
type Cell = Option<String>;

/// Jumlah key yang dikumpulkan SCAN sebelum berhenti.
const KEY_TARGET: usize = 500;
const SCAN_COUNT: &str = "500";
const SCAN_ROUNDS: usize = 50;
/// Nilai string lebih panjang dari ini dibaca sebagian (GETRANGE).
const MAX_VALUE_BYTES: usize = 1024 * 1024;
/// Batas teks satu sel pada koleksi.
const MAX_CELL_BYTES: usize = 64 * 1024;
/// Koleksi sekecil ini diambil utuh (diurutkan) lalu diiris; yang lebih besar dijelajahi dengan *SCAN.
const FULL_FETCH_LIMIT: i64 = 20_000;
const WALK_COUNT: &str = "1000";
const WALK_ROUNDS: usize = 200;
const WALK_STEP: u64 = 1000;
/// Berapa perintah dikirim sekaligus dalam satu pipeline.
const PIPELINE_CHUNK: usize = 250;

fn database_index(container: &str) -> EngineResult<u32> {
    if container.trim().is_empty() {
        return Ok(0);
    }
    container
        .trim()
        .parse()
        .map_err(|_| crate::tf!("Invalid Redis database index {name}", name = container).into())
}

async fn open(config: &InstanceConfig, container: &str) -> EngineResult<Conn> {
    redis_client::connect(config, database_index(container)?).await
}

/// Baris `INFO keyspace`: `db3:keys=10,expires=0,avg_ttl=0` -> `(3, 10)`.
fn parse_keyspace(info: &str) -> Vec<(u32, u64)> {
    info.lines()
        .filter_map(|line| {
            let (name, stats) = line.trim().split_once(':')?;
            let index = name.strip_prefix("db")?.parse().ok()?;
            let keys = stats
                .split(',')
                .find_map(|part| part.strip_prefix("keys="))?
                .parse()
                .ok()?;
            Some((index, keys))
        })
        .collect()
}

/// Pola SCAN: kosong = semua; tanpa karakter glob dibungkus `*teks*`.
fn scan_pattern(search: &str) -> String {
    let search = search.trim();
    if search.is_empty() {
        "*".to_owned()
    } else if search.contains(['*', '?', '[']) {
        search.to_owned()
    } else {
        format!("*{search}*")
    }
}

fn size_command(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "string" => "STRLEN",
        "hash" => "HLEN",
        "list" => "LLEN",
        "set" => "SCARD",
        "zset" => "ZCARD",
        "stream" => "XLEN",
        _ => return None,
    })
}

fn size_label(kind: &str) -> &'static str {
    match kind {
        "string" => t("Length (bytes)"),
        "hash" => t("Fields"),
        "list" => t("Items"),
        "stream" => t("Entries"),
        _ => t("Members"),
    }
}

fn to_usize(value: u64) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}

/// Sel teks, dipotong di `limit` byte (pada batas karakter UTF-8) dan menandai pemotongan.
fn cell(bytes: &[u8], limit: usize, truncated: &mut bool) -> Cell {
    if bytes.len() <= limit {
        return Some(text(bytes));
    }
    *truncated = true;
    let mut cut = limit;
    while cut > 0 && (bytes[cut] & 0xC0) == 0x80 {
        cut -= 1;
    }
    Some(text(&bytes[..cut]))
}

fn bulks(items: Vec<Reply>) -> Vec<Vec<u8>> {
    items
        .into_iter()
        .map(|item| item.bytes().unwrap_or_default())
        .collect()
}

fn pairs(items: Vec<Reply>) -> Vec<(Vec<u8>, Vec<u8>)> {
    bulks(items)
        .chunks(2)
        .filter(|pair| pair.len() == 2)
        .map(|pair| (pair[0].clone(), pair[1].clone()))
        .collect()
}

fn invalid_reply() -> Box<dyn std::error::Error + Send + Sync> {
    t("Invalid reply from Redis").into()
}

async fn containers(config: &InstanceConfig) -> EngineResult<Vec<Container>> {
    let mut connection = redis_client::connect(config, 0).await?;
    let info = connection
        .call(&["INFO", "keyspace"])
        .await?
        .bytes()
        .unwrap_or_default();
    // `INFO keyspace` hanya melaporkan db yang berisi key; tampilkan semua index
    // (0..databases) supaya db kosong tetap bisa dipilih. Jika CONFIG dinonaktifkan,
    // pakai default Redis (16).
    let total = match connection.call(&["CONFIG", "GET", "databases"]).await {
        Ok(reply) => reply
            .items()
            .into_iter()
            .nth(1)
            .and_then(Reply::bytes)
            .and_then(|value| String::from_utf8_lossy(&value).trim().parse::<u32>().ok())
            .unwrap_or(16),
        Err(_) => 16,
    };
    let mut databases: BTreeMap<u32, u64> = (0..total.max(1)).map(|index| (index, 0u64)).collect();
    databases.extend(parse_keyspace(&String::from_utf8_lossy(&info)));
    Ok(databases
        .into_iter()
        .map(|(index, keys)| Container {
            name: index.to_string(),
            detail: Some(crate::tf!("{count} keys", count = keys)),
        })
        .collect())
}

async fn objects(
    config: &InstanceConfig,
    container: &str,
    search: &str,
) -> EngineResult<Vec<BrowseObject>> {
    let mut connection = open(config, container).await?;
    let pattern = scan_pattern(search);
    let mut keys: Vec<String> = Vec::new();
    let mut seen = HashSet::new();
    let mut cursor = "0".to_owned();
    for _ in 0..SCAN_ROUNDS {
        let reply = connection
            .call(&[
                "SCAN",
                cursor.as_str(),
                "MATCH",
                pattern.as_str(),
                "COUNT",
                SCAN_COUNT,
            ])
            .await?;
        let mut parts = reply.items().into_iter();
        let next = parts
            .next()
            .and_then(Reply::bytes)
            .ok_or_else(invalid_reply)?;
        cursor = String::from_utf8_lossy(&next).into_owned();
        for key in bulks(parts.next().map(Reply::items).unwrap_or_default()) {
            // Key non-UTF-8 tidak bisa dialamatkan lewat nama teks, jadi dilewati.
            if let Ok(key) = String::from_utf8(key)
                && seen.insert(key.clone())
            {
                keys.push(key);
            }
        }
        if cursor == "0" || keys.len() >= KEY_TARGET {
            break;
        }
    }
    keys.truncate(MAX_GRID_ROWS);

    let mut result = Vec::with_capacity(keys.len());
    for chunk in keys.chunks(PIPELINE_CHUNK) {
        let commands: Vec<Vec<&str>> = chunk.iter().map(|key| vec!["TYPE", key.as_str()]).collect();
        let kinds: Vec<String> = connection
            .pipeline(&commands)
            .await?
            .into_iter()
            .map(|reply| String::from_utf8_lossy(&reply.bytes().unwrap_or_default()).into_owned())
            .collect();
        let mut sized = Vec::new();
        let mut commands = Vec::new();
        for (index, kind) in kinds.iter().enumerate() {
            if let Some(command) = size_command(kind) {
                sized.push(index);
                commands.push(vec![command, chunk[index].as_str()]);
            }
        }
        let mut sizes = connection.pipeline(&commands).await?.into_iter();
        let mut size_of = vec![None; chunk.len()];
        for index in sized {
            size_of[index] = sizes
                .next()
                .and_then(|reply| reply.int())
                .and_then(|n| u64::try_from(n).ok());
        }
        for (index, kind) in kinds.into_iter().enumerate() {
            if kind == "none" {
                continue; // kedaluwarsa di tengah jalan
            }
            result.push(BrowseObject {
                schema: None,
                name: chunk[index].clone(),
                kind,
                rows: size_of[index],
            });
        }
    }
    result.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(result)
}

async fn key_type(connection: &mut Conn, key: &str) -> EngineResult<String> {
    let kind = connection
        .call(&["TYPE", key])
        .await?
        .bytes()
        .unwrap_or_default();
    let kind = String::from_utf8_lossy(&kind).into_owned();
    if kind == "none" {
        return Err(t("The key no longer exists").into());
    }
    Ok(kind)
}

async fn int(connection: &mut Conn, args: &[&str]) -> EngineResult<i64> {
    Ok(connection.call(args).await?.int().unwrap_or(0))
}

async fn rows(
    config: &InstanceConfig,
    container: &str,
    object: &BrowseObject,
    request: &RowRequest,
) -> EngineResult<Grid> {
    let mut connection = open(config, container).await?;
    let connection = &mut connection;
    let key = object.name.as_str();
    let limit = request.limit.clamp(1, MAX_GRID_ROWS as u64);
    let offset = request.offset;
    match key_type(connection, key).await?.as_str() {
        "string" => string_rows(connection, key, offset).await,
        "hash" => hash_rows(connection, key, offset, limit).await,
        "list" => list_rows(connection, key, offset, limit).await,
        "set" => set_rows(connection, key, offset, limit).await,
        "zset" => zset_rows(connection, key, offset, limit).await,
        "stream" => stream_rows(connection, key, offset, limit).await,
        other => Err(crate::tf!("Redis type {kind} cannot be browsed", kind = other).into()),
    }
}

fn grid(columns: [&str; 2], rows: Vec<Vec<Cell>>, total: i64, truncated: bool) -> Grid {
    Grid {
        columns: columns.iter().map(|c| (*c).to_owned()).collect(),
        rows,
        truncated,
        total: u64::try_from(total).ok(),
        message: None,
    }
}

async fn string_rows(connection: &mut Conn, key: &str, offset: u64) -> EngineResult<Grid> {
    let length = int(connection, &["STRLEN", key]).await?;
    let huge = usize::try_from(length).is_ok_and(|length| length > MAX_VALUE_BYTES);
    let last = (MAX_VALUE_BYTES - 1).to_string();
    let reply = if huge {
        connection
            .call(&["GETRANGE", key, "0", last.as_str()])
            .await?
    } else {
        connection.call(&["GET", key]).await?
    };
    let bytes = reply.bytes().unwrap_or_default();
    let mut truncated = huge;
    let rows = if offset == 0 {
        vec![vec![cell(&bytes, MAX_VALUE_BYTES, &mut truncated)]]
    } else {
        Vec::new()
    };
    Ok(Grid {
        columns: vec![t("Value").to_owned()],
        rows,
        truncated,
        total: Some(1),
        message: None,
    })
}

/// Jelajahi HSCAN/SSCAN: lewati `offset` entri lalu ambil `limit` entri (tiap entri `width` nilai).
async fn scan_walk(
    connection: &mut Conn,
    command: &str,
    key: &str,
    offset: u64,
    limit: u64,
    width: usize,
) -> EngineResult<Vec<Vec<Vec<u8>>>> {
    let mut cursor = "0".to_owned();
    let mut skipped = 0u64;
    let mut page: Vec<Vec<Vec<u8>>> = Vec::new();
    for _ in 0..WALK_ROUNDS {
        let reply = connection
            .call(&[command, key, cursor.as_str(), "COUNT", WALK_COUNT])
            .await?;
        let mut parts = reply.items().into_iter();
        let next = parts
            .next()
            .and_then(Reply::bytes)
            .ok_or_else(invalid_reply)?;
        cursor = String::from_utf8_lossy(&next).into_owned();
        let flat = bulks(parts.next().map(Reply::items).unwrap_or_default());
        for entry in flat.chunks(width) {
            if skipped < offset {
                skipped += 1;
            } else if (page.len() as u64) < limit {
                page.push(entry.to_vec());
            }
        }
        if cursor == "0" || page.len() as u64 >= limit {
            return Ok(page);
        }
    }
    Err(t("The offset is too large to reach; use a smaller offset").into())
}

async fn hash_rows(
    connection: &mut Conn,
    key: &str,
    offset: u64,
    limit: u64,
) -> EngineResult<Grid> {
    let total = int(connection, &["HLEN", key]).await?;
    let page: Vec<(Vec<u8>, Vec<u8>)> = if total <= FULL_FETCH_LIMIT {
        let mut all = pairs(connection.call(&["HGETALL", key]).await?.items());
        all.sort();
        all.into_iter()
            .skip(to_usize(offset))
            .take(to_usize(limit))
            .collect()
    } else {
        scan_walk(connection, "HSCAN", key, offset, limit, 2)
            .await?
            .into_iter()
            .filter(|entry| entry.len() == 2)
            .map(|entry| (entry[0].clone(), entry[1].clone()))
            .collect()
    };
    let mut truncated = false;
    let rows = page
        .iter()
        .map(|(field, value)| {
            vec![
                cell(field, MAX_CELL_BYTES, &mut truncated),
                cell(value, MAX_CELL_BYTES, &mut truncated),
            ]
        })
        .collect();
    Ok(grid([t("Field"), t("Value")], rows, total, truncated))
}

async fn list_rows(
    connection: &mut Conn,
    key: &str,
    offset: u64,
    limit: u64,
) -> EngineResult<Grid> {
    let total = int(connection, &["LLEN", key]).await?;
    let first = offset.to_string();
    let last = offset.saturating_add(limit - 1).to_string();
    let items = bulks(
        connection
            .call(&["LRANGE", key, first.as_str(), last.as_str()])
            .await?
            .items(),
    );
    let mut truncated = false;
    let rows = items
        .iter()
        .enumerate()
        .map(|(index, value)| {
            vec![
                Some((offset + index as u64).to_string()),
                cell(value, MAX_CELL_BYTES, &mut truncated),
            ]
        })
        .collect();
    Ok(grid([t("Index"), t("Value")], rows, total, truncated))
}

async fn set_rows(connection: &mut Conn, key: &str, offset: u64, limit: u64) -> EngineResult<Grid> {
    let total = int(connection, &["SCARD", key]).await?;
    let page: Vec<Vec<u8>> = if total <= FULL_FETCH_LIMIT {
        let mut all = bulks(connection.call(&["SMEMBERS", key]).await?.items());
        all.sort();
        all.into_iter()
            .skip(to_usize(offset))
            .take(to_usize(limit))
            .collect()
    } else {
        scan_walk(connection, "SSCAN", key, offset, limit, 1)
            .await?
            .into_iter()
            .filter_map(|entry| entry.into_iter().next())
            .collect()
    };
    let mut truncated = false;
    let rows = page
        .iter()
        .map(|member| vec![cell(member, MAX_CELL_BYTES, &mut truncated)])
        .collect();
    Ok(Grid {
        columns: vec![t("Member").to_owned()],
        rows,
        truncated,
        total: u64::try_from(total).ok(),
        message: None,
    })
}

async fn zset_rows(
    connection: &mut Conn,
    key: &str,
    offset: u64,
    limit: u64,
) -> EngineResult<Grid> {
    let total = int(connection, &["ZCARD", key]).await?;
    let first = offset.to_string();
    let last = offset.saturating_add(limit - 1).to_string();
    let reply = connection
        .call(&["ZRANGE", key, first.as_str(), last.as_str(), "WITHSCORES"])
        .await?;
    let mut truncated = false;
    let rows = pairs(reply.items())
        .iter()
        .map(|(member, score)| {
            vec![
                cell(member, MAX_CELL_BYTES, &mut truncated),
                Some(text(score)),
            ]
        })
        .collect();
    Ok(grid([t("Member"), t("Score")], rows, total, truncated))
}

async fn stream_rows(
    connection: &mut Conn,
    key: &str,
    offset: u64,
    limit: u64,
) -> EngineResult<Grid> {
    let total = int(connection, &["XLEN", key]).await?;
    let mut start = "-".to_owned();
    let mut skipped = 0u64;
    let mut page: Vec<(String, String)> = Vec::new();
    let mut finished = false;
    for _ in 0..WALK_ROUNDS {
        let want = if skipped < offset {
            (offset - skipped).min(WALK_STEP)
        } else {
            limit - page.len() as u64
        };
        let want_text = want.to_string();
        let reply = connection
            .call(&[
                "XRANGE",
                key,
                start.as_str(),
                "+",
                "COUNT",
                want_text.as_str(),
            ])
            .await?;
        let entries = reply.items();
        let received = entries.len() as u64;
        let mut last_id = None;
        for entry in entries {
            let mut parts = entry.items().into_iter();
            let id = parts
                .next()
                .and_then(Reply::bytes)
                .map(|id| text(&id))
                .unwrap_or_default();
            let fields = pairs(parts.next().map(Reply::items).unwrap_or_default());
            last_id = Some(id.clone());
            if skipped < offset {
                skipped += 1;
            } else {
                let fields: Vec<String> = fields
                    .iter()
                    .map(|(name, value)| format!("{}: {}", text(name), text(value)))
                    .collect();
                page.push((id, fields.join(", ")));
            }
        }
        match last_id {
            Some(id) if received >= want => start = format!("({id}"),
            _ => finished = true,
        }
        if finished || (skipped >= offset && page.len() as u64 >= limit) {
            finished = true;
            break;
        }
    }
    if !finished {
        return Err(t("The offset is too large to reach; use a smaller offset").into());
    }
    let mut truncated = false;
    let rows = page
        .iter()
        .map(|(id, fields)| {
            vec![
                Some(id.clone()),
                cell(fields.as_bytes(), MAX_CELL_BYTES, &mut truncated),
            ]
        })
        .collect();
    Ok(grid([t("ID"), t("Fields")], rows, total, truncated))
}

async fn structure(
    config: &InstanceConfig,
    container: &str,
    object: &BrowseObject,
) -> EngineResult<Grid> {
    let mut connection = open(config, container).await?;
    let key = object.name.as_str();
    let kind = key_type(&mut connection, key).await?;
    let mut commands = vec![
        vec!["TTL", key],
        vec!["OBJECT", "ENCODING", key],
        vec!["MEMORY", "USAGE", key],
    ];
    let size = size_command(&kind);
    if let Some(command) = size {
        commands.push(vec![command, key]);
    }
    let mut replies = connection.pipeline(&commands).await?.into_iter();
    let ttl = replies.next();
    let encoding = replies.next();
    let memory = replies.next();
    let size_reply = replies.next();

    let mut rows: Vec<(String, String)> = vec![
        (t("Key").to_owned(), key.to_owned()),
        (t("Type").to_owned(), kind.clone()),
    ];
    match ttl.and_then(|reply| reply.int()) {
        Some(seconds) if seconds >= 0 => rows.push((t("TTL").to_owned(), format!("{seconds} s"))),
        Some(_) => rows.push((t("TTL").to_owned(), t("No expiry").to_owned())),
        None => {}
    }
    if let Some(Reply::Bulk(Some(bytes))) = encoding {
        rows.push((t("Encoding").to_owned(), text(&bytes)));
    }
    if let Some(bytes) = memory.and_then(|reply| reply.int()) {
        rows.push((t("Memory").to_owned(), format!("{bytes} B")));
    }
    if let Some(count) = size_reply.and_then(|reply| reply.int()) {
        rows.push((size_label(&kind).to_owned(), count.to_string()));
    }
    Ok(Grid {
        columns: vec![t("Property").to_owned(), t("Value").to_owned()],
        rows: rows
            .into_iter()
            .map(|(name, value)| vec![Some(name), Some(value)])
            .collect(),
        ..Grid::default()
    })
}

/// Alasan penolakan (sudah diterjemahkan) bila perintah tidak cocok untuk konsol sekali-jalan.
fn refusal(args: &[Vec<u8>]) -> Option<&'static str> {
    let name = String::from_utf8_lossy(args.first()?).to_ascii_uppercase();
    match name.as_str() {
        "SELECT" => Some(t("Use the database picker instead of SELECT")),
        "SUBSCRIBE" | "PSUBSCRIBE" | "SSUBSCRIBE" | "MONITOR" | "SYNC" | "PSYNC" => Some(t(
            "This command keeps the connection open and cannot run in the console",
        )),
        "BLPOP" | "BRPOP" | "BLMOVE" | "BRPOPLPUSH" | "BZPOPMIN" | "BZPOPMAX" | "BLMPOP"
        | "BZMPOP" => Some(t("Blocking commands cannot run in the console")),
        "XREAD" | "XREADGROUP"
            if args
                .iter()
                .skip(1)
                .any(|arg| arg.eq_ignore_ascii_case(b"BLOCK")) =>
        {
            Some(t("Blocking commands cannot run in the console"))
        }
        _ => None,
    }
}

/// Pecah teks konsol menjadi perintah (satu per baris; baris kosong dan `#` diabaikan).
fn parse_console(input: &str) -> EngineResult<Vec<Vec<Vec<u8>>>> {
    let mut commands = Vec::new();
    for line in input
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
    {
        let args =
            redis_client::tokenize(line).map_err(|()| t("Invalid command: unbalanced quotes"))?;
        if args.is_empty() {
            continue;
        }
        if let Some(reason) = refusal(&args) {
            return Err(reason.into());
        }
        commands.push(args);
    }
    if commands.is_empty() {
        return Err(t("Enter a Redis command").into());
    }
    Ok(commands)
}

async fn console(config: &InstanceConfig, container: &str, input: &str) -> EngineResult<Grid> {
    let commands = parse_console(input)?;
    run_commands(config, container, &commands).await
}

/// Perintah yang hanya membaca. Daftar putih: perintah baru atau tak dikenal ditolak.
const READ_ONLY_COMMANDS: &[&str] = &[
    "GET",
    "MGET",
    "GETRANGE",
    "STRLEN",
    "EXISTS",
    "TYPE",
    "TTL",
    "PTTL",
    "EXPIRETIME",
    "PEXPIRETIME",
    "KEYS",
    "SCAN",
    "RANDOMKEY",
    "DBSIZE",
    "HGET",
    "HMGET",
    "HGETALL",
    "HKEYS",
    "HVALS",
    "HLEN",
    "HEXISTS",
    "HSTRLEN",
    "HSCAN",
    "HRANDFIELD",
    "LRANGE",
    "LLEN",
    "LINDEX",
    "LPOS",
    "SMEMBERS",
    "SCARD",
    "SISMEMBER",
    "SMISMEMBER",
    "SRANDMEMBER",
    "SSCAN",
    "SINTER",
    "SUNION",
    "SDIFF",
    "SINTERCARD",
    "ZRANGE",
    "ZRANGEBYSCORE",
    "ZREVRANGE",
    "ZREVRANGEBYSCORE",
    "ZRANGEBYLEX",
    "ZREVRANGEBYLEX",
    "ZCARD",
    "ZCOUNT",
    "ZLEXCOUNT",
    "ZSCORE",
    "ZMSCORE",
    "ZRANK",
    "ZREVRANK",
    "ZSCAN",
    "ZRANDMEMBER",
    "XRANGE",
    "XREVRANGE",
    "XLEN",
    "XINFO",
    "XREAD",
    "GETBIT",
    "BITCOUNT",
    "BITPOS",
    "GEOPOS",
    "GEODIST",
    "GEOHASH",
    "GEOSEARCH",
    "OBJECT",
    "SORT_RO",
    "INFO",
    "PING",
    "ECHO",
    "TIME",
    "LASTSAVE",
];

/// Tolak perintah di luar daftar baca. `CONFIG` hanya `GET`, `MEMORY` hanya `USAGE`.
fn check_read_only(args: &[Vec<u8>]) -> EngineResult<()> {
    let upper = |index: usize| {
        args.get(index)
            .map(|arg| String::from_utf8_lossy(arg).to_ascii_uppercase())
            .unwrap_or_default()
    };
    let name = upper(0);
    let allowed = READ_ONLY_COMMANDS.contains(&name.as_str())
        || (name == "CONFIG" && upper(1) == "GET")
        || (name == "MEMORY" && upper(1) == "USAGE");
    if allowed {
        Ok(())
    } else {
        Err(crate::tf!(
            "Read-only mode: the command {name} is not allowed. Allow data changes in DB Run Settings to run it.",
            name = name
        )
        .into())
    }
}

async fn run_commands(
    config: &InstanceConfig,
    container: &str,
    commands: &[Vec<Vec<u8>>],
) -> EngineResult<Grid> {
    let mut connection = open(config, container).await?;
    let mut last = None;
    for command in commands {
        last = Some(connection.call(command).await?);
    }
    Ok(reply_grid(last.unwrap_or(Reply::Bulk(None))))
}

/// Ubah balasan perintah menjadi tabel.
fn reply_grid(reply: Reply) -> Grid {
    match reply {
        Reply::Bulk(None) | Reply::Array(None) => Grid::message("(nil)"),
        Reply::Error(message) => Grid::message(message),
        Reply::Integer(value) => single(format!("(integer) {value}")),
        Reply::Status(status) => single(status),
        Reply::Bulk(Some(bytes)) => {
            let mut truncated = false;
            let value = cell(&bytes, MAX_VALUE_BYTES, &mut truncated);
            Grid {
                truncated,
                ..single_cell(value)
            }
        }
        Reply::Array(Some(items)) if items.is_empty() => Grid::message(t("(empty list or set)")),
        Reply::Array(Some(items)) => {
            let truncated = items.len() > MAX_GRID_ROWS;
            let rows = items
                .into_iter()
                .take(MAX_GRID_ROWS)
                .enumerate()
                .map(|(index, item)| {
                    let value = if item.is_nil() {
                        None
                    } else {
                        Some(item.display())
                    };
                    vec![Some((index + 1).to_string()), value]
                })
                .collect();
            Grid {
                columns: vec![t("Index").to_owned(), t("Value").to_owned()],
                rows,
                truncated,
                ..Grid::default()
            }
        }
    }
}

fn single(value: String) -> Grid {
    single_cell(Some(value))
}

fn single_cell(value: Cell) -> Grid {
    Grid {
        columns: vec![t("Result").to_owned()],
        rows: vec![vec![value]],
        ..Grid::default()
    }
}

#[cfg(test)]
mod browse_tests {
    use super::*;

    #[test]
    fn scan_patterns_are_wrapped_only_without_globs() {
        assert_eq!(scan_pattern(""), "*");
        assert_eq!(scan_pattern("  "), "*");
        assert_eq!(scan_pattern("user"), "*user*");
        assert_eq!(scan_pattern("user:*"), "user:*");
        assert_eq!(scan_pattern("k?y"), "k?y");
        assert_eq!(scan_pattern("[ab]c"), "[ab]c");
    }

    #[test]
    fn read_only_allows_reads_and_refuses_writes() {
        let args = |line: &str| redis_client::tokenize(line).unwrap();
        assert!(check_read_only(&args("get a")).is_ok());
        assert!(check_read_only(&args("SCAN 0 MATCH x*")).is_ok());
        assert!(check_read_only(&args("config get maxmemory")).is_ok());
        assert!(check_read_only(&args("memory usage a")).is_ok());
        for write in [
            "set a 1",
            "del a",
            "flushall",
            "config set maxmemory 1",
            "eval 'return 1' 0",
            "memory purge",
            "sort a store b",
            "xreadgroup group g c streams s >",
            "publish c m",
            "client kill id 1",
        ] {
            assert!(
                check_read_only(&args(write)).is_err(),
                "{write} should be refused"
            );
        }
    }

    #[test]
    fn keyspace_is_parsed() {
        let info =
            "# Keyspace\r\ndb0:keys=12,expires=1,avg_ttl=500\r\ndb5:keys=3,expires=0,avg_ttl=0\r\n";
        assert_eq!(parse_keyspace(info), [(0, 12), (5, 3)]);
        assert!(parse_keyspace("# Keyspace\r\n").is_empty());
    }

    #[test]
    fn database_index_accepts_empty_and_numbers() {
        assert_eq!(database_index("").unwrap(), 0);
        assert_eq!(database_index("7").unwrap(), 7);
        assert!(database_index("x").is_err());
    }

    #[test]
    fn size_commands_follow_the_type() {
        assert_eq!(size_command("hash"), Some("HLEN"));
        assert_eq!(size_command("stream"), Some("XLEN"));
        assert_eq!(size_command("ReJSON-RL"), None);
    }

    #[test]
    fn cells_are_clipped_on_character_boundaries() {
        let mut truncated = false;
        assert_eq!(cell(b"abc", 10, &mut truncated).as_deref(), Some("abc"));
        assert!(!truncated);
        let text = "aé".as_bytes(); // 'é' occupies bytes 1..3
        assert_eq!(cell(text, 2, &mut truncated).as_deref(), Some("a"));
        assert!(truncated);
    }

    fn args(line: &str) -> Vec<Vec<u8>> {
        redis_client::tokenize(line).unwrap()
    }

    #[test]
    fn unsuitable_commands_are_refused() {
        for line in [
            "select 3",
            "SUBSCRIBE news",
            "psubscribe n*",
            "MONITOR",
            "sync",
            "BLPOP q 0",
            "xread block 0 streams s $",
        ] {
            assert!(refusal(&args(line)).is_some(), "{line}");
        }
        for line in ["GET a", "xread count 1 streams s 0", "LPOP q", "keys *"] {
            assert!(refusal(&args(line)).is_none(), "{line}");
        }
    }

    #[test]
    fn console_input_is_split_per_line() {
        let commands = parse_console("# comment\n\nSET a 'x y'\nGET a\n").unwrap();
        assert_eq!(commands.len(), 2);
        assert_eq!(commands[0][2], b"x y");
        assert!(parse_console("   \n").is_err());
        assert!(parse_console("SET a \"unterminated").is_err());
        assert!(parse_console("GET a\nSELECT 1").is_err());
    }

    #[test]
    fn replies_become_grids() {
        let nil = reply_grid(Reply::Bulk(None));
        assert_eq!(nil.message.as_deref(), Some("(nil)"));
        let integer = reply_grid(Reply::Integer(5));
        assert_eq!(integer.columns, ["Result"]);
        assert_eq!(integer.rows[0][0].as_deref(), Some("(integer) 5"));
        let status = reply_grid(Reply::Status("OK".into()));
        assert_eq!(status.rows[0][0].as_deref(), Some("OK"));
        let array = reply_grid(Reply::Array(Some(vec![
            Reply::Bulk(Some(b"a".to_vec())),
            Reply::Bulk(None),
            Reply::Array(Some(vec![
                Reply::Integer(1),
                Reply::Bulk(Some(b"b".to_vec())),
            ])),
        ])));
        assert_eq!(array.columns, ["Index", "Value"]);
        assert_eq!(array.rows[0], [Some("1".to_owned()), Some("a".to_owned())]);
        assert_eq!(array.rows[1], [Some("2".to_owned()), None]);
        assert_eq!(array.rows[2][1].as_deref(), Some("[1, b]"));
        let big = reply_grid(Reply::Array(Some(vec![
            Reply::Integer(1);
            MAX_GRID_ROWS + 5
        ])));
        assert_eq!(big.rows.len(), MAX_GRID_ROWS);
        assert!(big.truncated);
        assert!(reply_grid(Reply::Array(Some(vec![]))).message.is_some());
    }
}
