//! Klien kawat MongoDB minimal (OP_MSG) untuk klien data bawaan: hanya TCP ke 127.0.0.1,
//! tanpa dependensi tambahan. Instance lokal DB Run berjalan tanpa autentikasi.

use std::{io, net::Ipv4Addr, time::Duration};

use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::TcpStream,
    time::timeout,
};

use crate::{
    core::{browse::MAX_OUTPUT_BYTES, config::InstanceConfig, engine::EngineResult},
    i18n::t,
};

use super::mongo_bson::{self as bson, Bson, Doc};

const TIMEOUT: Duration = Duration::from_secs(30);
const OP_MSG: i32 = 2013;
/// Header (16) + flag (4) + tipe seksi (1) + dokumen.
const MAX_REPLY: usize = MAX_OUTPUT_BYTES + 1024 * 1024;
const MAX_REQUEST: usize = 16 * 1024 * 1024;

pub(super) struct Connection<S> {
    io: S,
    request_id: i32,
}

fn protocol(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, t(message))
}

/// Susun pesan OP_MSG berisi satu dokumen perintah (`$db` ditambahkan di sini).
pub(super) fn frame(request_id: i32, database: &str, command: &Doc) -> EngineResult<Vec<u8>> {
    let mut command = command.clone();
    command.push("$db", database);
    let body = bson::encode(&command)?;
    let length = 16 + 4 + 1 + body.len();
    if length > MAX_REQUEST {
        return Err(t("The command is too large").into());
    }
    let mut out = Vec::with_capacity(length);
    out.extend_from_slice(&(length as i32).to_le_bytes());
    out.extend_from_slice(&request_id.to_le_bytes());
    out.extend_from_slice(&0_i32.to_le_bytes());
    out.extend_from_slice(&OP_MSG.to_le_bytes());
    out.extend_from_slice(&0_u32.to_le_bytes());
    out.push(0);
    out.extend_from_slice(&body);
    Ok(out)
}

/// Baca satu balasan OP_MSG dan ambil dokumen seksi tipe 0.
pub(super) async fn read_reply<R: AsyncRead + Unpin>(reader: &mut R) -> EngineResult<Doc> {
    let mut header = [0u8; 16];
    reader.read_exact(&mut header).await?;
    let length = i32::from_le_bytes(header[..4].try_into().unwrap());
    let opcode = i32::from_le_bytes(header[12..].try_into().unwrap());
    let length = usize::try_from(length).map_err(|_| protocol("Invalid reply from MongoDB"))?;
    if length > MAX_REPLY {
        return Err(t("The MongoDB reply is larger than the client limit").into());
    }
    if opcode != OP_MSG || length < 16 + 4 + 1 + 5 {
        return Err(protocol("Invalid reply from MongoDB").into());
    }
    let mut body = vec![0u8; length - 16];
    reader.read_exact(&mut body).await?;
    // flagBits (4) lalu seksi; balasan perintah hanya memakai seksi tipe 0.
    if body[4] != 0 {
        return Err(protocol("Invalid reply from MongoDB").into());
    }
    bson::decode(&body[5..]).map_err(|_| protocol("Invalid reply from MongoDB").into())
}

impl<S: AsyncRead + AsyncWrite + Unpin + Send> Connection<S> {
    pub fn new(io: S) -> Self {
        Self { io, request_id: 0 }
    }

    /// Jalankan perintah di `database`; `ok: 0` menjadi `Err(errmsg)`.
    pub async fn command(&mut self, database: &str, command: Doc) -> EngineResult<Doc> {
        self.request_id = self.request_id.wrapping_add(1);
        let message = frame(self.request_id, database, &command)?;
        let work = async {
            self.io.write_all(&message).await?;
            self.io.flush().await?;
            read_reply(&mut self.io).await
        };
        let reply = match timeout(TIMEOUT, work).await {
            Ok(reply) => reply?,
            Err(_) => return Err(t("MongoDB did not answer within 30 seconds").into()),
        };
        check(reply)
    }

    /// Kumpulkan dokumen dari balasan berkursor (`cursor.firstBatch` + `getMore`) sampai
    /// `max_docs`; kursor yang tersisa ditutup. `Ok(docs, terpotong)`.
    pub async fn collect(
        &mut self,
        database: &str,
        collection: &str,
        reply: &Doc,
        max_docs: usize,
    ) -> EngineResult<(Vec<Doc>, bool)> {
        let Some(cursor) = reply.get_doc("cursor") else {
            return Ok((Vec::new(), false));
        };
        let mut docs = batch(cursor, "firstBatch");
        let mut id = cursor.get("id").and_then(Bson::as_i64).unwrap_or(0);
        let mut bytes = 0usize;
        while id != 0 && docs.len() < max_docs && bytes < MAX_OUTPUT_BYTES {
            let more = self
                .command(
                    database,
                    Doc::new()
                        .with("getMore", id)
                        .with("collection", collection),
                )
                .await?;
            let Some(cursor) = more.get_doc("cursor") else {
                break;
            };
            let next = batch(cursor, "nextBatch");
            bytes += next.iter().map(|doc| doc.to_json().len()).sum::<usize>();
            docs.extend(next);
            id = cursor.get("id").and_then(Bson::as_i64).unwrap_or(0);
        }
        let truncated = docs.len() > max_docs || id != 0;
        if id != 0 {
            let _ = self
                .command(
                    database,
                    Doc::new()
                        .with("killCursors", collection)
                        .with("cursors", Bson::Array(vec![Bson::Int64(id)])),
                )
                .await;
        }
        docs.truncate(max_docs);
        Ok((docs, truncated))
    }
}

fn batch(cursor: &Doc, key: &str) -> Vec<Doc> {
    cursor
        .get_array(key)
        .unwrap_or(&[])
        .iter()
        .filter_map(|item| item.as_doc().cloned())
        .collect()
}

/// `ok` selain 1 menjadi galat berisi `errmsg`.
pub(super) fn check(reply: Doc) -> EngineResult<Doc> {
    let ok = reply.get("ok").and_then(Bson::as_f64).unwrap_or(0.0);
    if ok == 1.0 {
        return Ok(reply);
    }
    let message = reply
        .get_str("errmsg")
        .map_or_else(|| t("MongoDB returned an error").to_owned(), str::to_owned);
    Err(message.into())
}

pub(super) async fn connect(config: &InstanceConfig) -> EngineResult<Connection<TcpStream>> {
    let address = (Ipv4Addr::LOCALHOST, config.port.get());
    let stream = match timeout(Duration::from_secs(10), TcpStream::connect(address)).await {
        Ok(stream) => stream?,
        Err(_) => return Err(t("MongoDB did not answer within 30 seconds").into()),
    };
    let _ = stream.set_nodelay(true);
    Ok(Connection::new(stream))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Balas OP_MSG dari sisi "server" palsu.
    async fn reply_with<S: AsyncWrite + Unpin>(server: &mut S, doc: &Doc) {
        let body = bson::encode(doc).unwrap();
        let length = (16 + 4 + 1 + body.len()) as i32;
        let mut out = Vec::new();
        out.extend_from_slice(&length.to_le_bytes());
        out.extend_from_slice(&[0; 4]);
        out.extend_from_slice(&[0; 4]);
        out.extend_from_slice(&OP_MSG.to_le_bytes());
        out.extend_from_slice(&[0; 4]);
        out.push(0);
        out.extend_from_slice(&body);
        server.write_all(&out).await.unwrap();
    }

    #[test]
    fn frame_has_op_msg_layout() {
        let message = frame(7, "shop", &Doc::new().with("ping", 1)).unwrap();
        assert_eq!(
            i32::from_le_bytes(message[..4].try_into().unwrap()) as usize,
            message.len()
        );
        assert_eq!(i32::from_le_bytes(message[4..8].try_into().unwrap()), 7);
        assert_eq!(
            i32::from_le_bytes(message[12..16].try_into().unwrap()),
            2013
        );
        assert_eq!(&message[16..20], &[0, 0, 0, 0]);
        assert_eq!(message[20], 0);
        let doc = bson::decode(&message[21..]).unwrap();
        assert_eq!(doc.get("ping"), Some(&Bson::Int32(1)));
        assert_eq!(doc.get_str("$db"), Some("shop"));
    }

    #[tokio::test]
    async fn command_round_trips_over_a_stream() {
        let (client, mut server) = tokio::io::duplex(64 * 1024);
        let task = tokio::spawn(async move {
            let mut header = [0u8; 16];
            server.read_exact(&mut header).await.unwrap();
            let length = i32::from_le_bytes(header[..4].try_into().unwrap()) as usize;
            let mut rest = vec![0u8; length - 16];
            server.read_exact(&mut rest).await.unwrap();
            let request = bson::decode(&rest[5..]).unwrap();
            assert_eq!(request.get_str("$db"), Some("admin"));
            reply_with(
                &mut server,
                &Doc::new()
                    .with("ok", Bson::Double(1.0))
                    .with("echo", "pong"),
            )
            .await;
        });
        let mut connection = Connection::new(client);
        let reply = connection
            .command("admin", Doc::new().with("ping", 1))
            .await
            .unwrap();
        assert_eq!(reply.get_str("echo"), Some("pong"));
        task.await.unwrap();
    }

    #[tokio::test]
    async fn server_errors_become_err_with_errmsg() {
        let (client, mut server) = tokio::io::duplex(64 * 1024);
        tokio::spawn(async move {
            let mut sink = [0u8; 4096];
            let _ = server.read(&mut sink).await;
            reply_with(
                &mut server,
                &Doc::new()
                    .with("ok", Bson::Double(0.0))
                    .with("errmsg", "no such command: 'nope'"),
            )
            .await;
        });
        let mut connection = Connection::new(client);
        let error = connection
            .command("admin", Doc::new().with("nope", 1))
            .await
            .unwrap_err();
        assert_eq!(error.to_string(), "no such command: 'nope'");
    }

    #[tokio::test]
    async fn rejects_garbage_and_oversized_replies() {
        for bytes in [
            // Opcode salah.
            [30i32.to_le_bytes(), [0; 4], [0; 4], 1i32.to_le_bytes()].concat(),
            // Panjang melewati batas.
            [i32::MAX.to_le_bytes(), [0; 4], [0; 4], OP_MSG.to_le_bytes()].concat(),
            // Panjang negatif.
            [(-5i32).to_le_bytes(), [0; 4], [0; 4], OP_MSG.to_le_bytes()].concat(),
        ] {
            let mut reader: &[u8] = &bytes;
            assert!(read_reply(&mut reader).await.is_err());
        }
    }

    #[tokio::test]
    async fn collect_follows_cursors_and_truncates() {
        let (client, mut server) = tokio::io::duplex(64 * 1024);
        tokio::spawn(async move {
            // getMore -> sisa dokumen dan kursor selesai.
            let mut sink = [0u8; 4096];
            let _ = server.read(&mut sink).await;
            let cursor = Doc::new().with("id", Bson::Int64(0)).with(
                "nextBatch",
                Bson::Array(vec![
                    Doc::new().with("n", 3).into(),
                    Doc::new().with("n", 4).into(),
                ]),
            );
            reply_with(
                &mut server,
                &Doc::new()
                    .with("ok", Bson::Double(1.0))
                    .with("cursor", cursor),
            )
            .await;
        });
        let first = Doc::new().with(
            "cursor",
            Doc::new().with("id", Bson::Int64(55)).with(
                "firstBatch",
                Bson::Array(vec![
                    Doc::new().with("n", 1).into(),
                    Doc::new().with("n", 2).into(),
                ]),
            ),
        );
        let mut connection = Connection::new(client);
        let (docs, truncated) = connection
            .collect("shop", "users", &first, 3)
            .await
            .unwrap();
        assert_eq!(docs.len(), 3);
        assert!(truncated);
    }
}
