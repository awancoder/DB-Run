//! Transport HTTP minimal untuk server MCP ("Streamable HTTP": satu endpoint `POST /mcp`, balasan
//! JSON biasa). Ditulis di atas `tokio` supaya tidak menambah dependensi, dan sengaja sempit:
//! hanya `127.0.0.1`, satu permintaan per sambungan, ukuran dan waktu dibatasi.
//!
//! Pertahanan berlapis, karena yang mengakses adalah agen AI dan halaman web lokal:
//! 1. hanya mendengarkan loopback dan menolak peer non-loopback;
//! 2. `Host` dan `Origin` harus loopback (melawan DNS rebinding dan halaman web usil);
//! 3. token `Authorization: Bearer` wajib, dibandingkan dalam waktu tetap;
//! 4. batas ukuran kepala/badan dan batas waktu baca, serta batas sambungan serentak.

use std::{io, net::SocketAddr, sync::Arc, time::Duration};

use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    sync::{Notify, Semaphore},
    task::JoinHandle,
    time::timeout,
};

use crate::core::manager::DatabaseManager;

use super::{protocol, shared::Shared};

const MAX_HEAD: usize = 32 * 1024;
const MAX_BODY: usize = 1024 * 1024;
const MAX_HEADERS: usize = 100;
const MAX_CONNECTIONS: usize = 32;
const READ_TIMEOUT: Duration = Duration::from_secs(15);
/// Jalur satu-satunya endpoint MCP.
pub const ENDPOINT: &str = "/mcp";

/// Server yang sedang berjalan. Berhenti (dan melepas port) saat dibuang.
pub struct McpServer {
    port: u16,
    task: JoinHandle<()>,
}

impl McpServer {
    /// Dengarkan `127.0.0.1:port` (0 = port bebas). Gagal bila port dipakai. `changed`
    /// dibangunkan setiap kali MCP mengubah pengaturan atau keadaan database.
    pub async fn start(
        manager: Arc<DatabaseManager>,
        port: u16,
        changed: Arc<Notify>,
    ) -> io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", port)).await?;
        let port = listener.local_addr()?.port();
        let shared = Arc::new(Shared::new(manager, changed));
        let task = tokio::spawn(accept_loop(listener, shared));
        Ok(Self { port, task })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// Hentikan dan tunggu sampai port benar-benar dilepas, supaya port yang sama bisa langsung
    /// dipakai lagi (membuang saja hanya meminta tugasnya berhenti).
    pub async fn stop(mut self) {
        self.task.abort();
        let _ = (&mut self.task).await;
    }
}

impl Drop for McpServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn accept_loop(listener: TcpListener, shared: Arc<Shared>) {
    let limit = Arc::new(Semaphore::new(MAX_CONNECTIONS));
    loop {
        let Ok((stream, peer)) = listener.accept().await else {
            // Galat sementara (mis. kehabisan descriptor): jeda sebentar, jangan berputar cepat.
            tokio::time::sleep(Duration::from_millis(100)).await;
            continue;
        };
        if !peer.ip().is_loopback() {
            continue;
        }
        let Ok(permit) = Arc::clone(&limit).try_acquire_owned() else {
            continue;
        };
        let shared = Arc::clone(&shared);
        tokio::spawn(async move {
            serve(&shared, stream, peer).await;
            drop(permit);
        });
    }
}

async fn serve(shared: &Arc<Shared>, stream: TcpStream, _peer: SocketAddr) {
    let (reader, mut writer) = stream.into_split();
    let mut reader = BufReader::new(reader);
    let response = match timeout(READ_TIMEOUT, read_request(&mut reader, &mut writer)).await {
        Ok(Ok(request)) => handle(shared, request).await,
        Ok(Err((status, message))) => Response::error(status, message),
        Err(_) => Response::error(408, "Request timeout"),
    };
    let _ = writer.write_all(&response.to_bytes()).await;
    let _ = writer.shutdown().await;
}

// ---- Permintaan ---------------------------------------------------------------------------

struct Request {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    fn header_count(&self, name: &str) -> usize {
        self.headers
            .iter()
            .filter(|(key, _)| key.eq_ignore_ascii_case(name))
            .count()
    }
}

type Rejection = (u16, &'static str);

fn io_rejection(_: io::Error) -> Rejection {
    (400, "Malformed request")
}

/// Satu baris (tanpa akhir baris) dengan batas panjang.
async fn read_limited_line<R: AsyncRead + Unpin>(
    reader: &mut BufReader<R>,
    limit: usize,
) -> Result<String, Rejection> {
    let mut line = String::new();
    let mut limited = (&mut *reader).take(limit as u64 + 1);
    let read = limited.read_line(&mut line).await.map_err(io_rejection)?;
    if read == 0 {
        return Err((400, "Unexpected end of request"));
    }
    if read > limit {
        return Err((431, "Header too large"));
    }
    Ok(line.trim_end_matches(['\r', '\n']).to_owned())
}

async fn read_request<R, W>(reader: &mut BufReader<R>, writer: &mut W) -> Result<Request, Rejection>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let request_line = read_limited_line(reader, 8 * 1024).await?;
    let mut parts = request_line.split_whitespace();
    let (Some(method), Some(target), Some(version)) = (parts.next(), parts.next(), parts.next())
    else {
        return Err((400, "Malformed request line"));
    };
    if !version.starts_with("HTTP/1.") {
        return Err((505, "HTTP version not supported"));
    }
    let path = target.split(['?', '#']).next().unwrap_or(target).to_owned();

    let mut headers = Vec::new();
    let mut head_bytes = request_line.len();
    loop {
        let line = read_limited_line(reader, MAX_HEAD).await?;
        if line.is_empty() {
            break;
        }
        head_bytes += line.len() + 2;
        if head_bytes > MAX_HEAD || headers.len() >= MAX_HEADERS {
            return Err((431, "Header too large"));
        }
        let (name, value) = line.split_once(':').ok_or((400, "Malformed header"))?;
        headers.push((name.trim().to_owned(), value.trim().to_owned()));
    }

    let mut request = Request {
        method: method.to_owned(),
        path,
        headers,
        body: Vec::new(),
    };
    let chunked = request
        .header("transfer-encoding")
        .is_some_and(|value| value.to_ascii_lowercase().contains("chunked"));
    let length = request.header("content-length");
    // Dua cara menyatakan panjang badan sekaligus adalah celah penyelundupan permintaan.
    if (chunked && length.is_some()) || request.header_count("content-length") > 1 {
        return Err((400, "Conflicting body length"));
    }
    let expect_continue = request
        .header("expect")
        .is_some_and(|value| value.eq_ignore_ascii_case("100-continue"));
    if chunked {
        if expect_continue {
            let _ = writer.write_all(b"HTTP/1.1 100 Continue\r\n\r\n").await;
        }
        request.body = read_chunked(reader).await?;
    } else if let Some(length) = length {
        let length: usize = length
            .parse()
            .map_err(|_| (400, "Invalid Content-Length"))?;
        if length > MAX_BODY {
            return Err((413, "Body too large"));
        }
        if expect_continue && length > 0 {
            let _ = writer.write_all(b"HTTP/1.1 100 Continue\r\n\r\n").await;
        }
        request.body = vec![0; length];
        reader
            .read_exact(&mut request.body)
            .await
            .map_err(io_rejection)?;
    } else if request.method == "POST" {
        return Err((411, "Length required"));
    }
    Ok(request)
}

async fn read_chunked<R: AsyncRead + Unpin>(
    reader: &mut BufReader<R>,
) -> Result<Vec<u8>, Rejection> {
    let mut body = Vec::new();
    loop {
        let line = read_limited_line(reader, 1024).await?;
        let size = line.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(size, 16).map_err(|_| (400, "Invalid chunk size"))?;
        if size == 0 {
            // Trailer sampai baris kosong.
            while !read_limited_line(reader, MAX_HEAD).await?.is_empty() {}
            return Ok(body);
        }
        if body.len() + size > MAX_BODY {
            return Err((413, "Body too large"));
        }
        let start = body.len();
        body.resize(start + size, 0);
        reader
            .read_exact(&mut body[start..])
            .await
            .map_err(io_rejection)?;
        if !read_limited_line(reader, 8).await?.is_empty() {
            return Err((400, "Malformed chunk"));
        }
    }
}

// ---- Balasan ------------------------------------------------------------------------------

struct Response {
    status: u16,
    headers: Vec<(&'static str, String)>,
    body: Vec<u8>,
}

impl Response {
    fn json(status: u16, value: &serde_json::Value) -> Self {
        Self {
            status,
            headers: vec![("Content-Type", "application/json".to_owned())],
            body: value.to_string().into_bytes(),
        }
    }

    fn empty(status: u16) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body: Vec::new(),
        }
    }

    fn error(status: u16, message: &str) -> Self {
        Self::json(status, &serde_json::json!({ "error": message }))
    }

    fn to_bytes(&self) -> Vec<u8> {
        let reason = match self.status {
            200 => "OK",
            202 => "Accepted",
            400 => "Bad Request",
            401 => "Unauthorized",
            403 => "Forbidden",
            404 => "Not Found",
            405 => "Method Not Allowed",
            408 => "Request Timeout",
            411 => "Length Required",
            413 => "Payload Too Large",
            431 => "Request Header Fields Too Large",
            505 => "HTTP Version Not Supported",
            _ => "Error",
        };
        let mut head = format!("HTTP/1.1 {} {reason}\r\n", self.status);
        for (name, value) in &self.headers {
            head.push_str(&format!("{name}: {value}\r\n"));
        }
        head.push_str(&format!(
            "Content-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
            self.body.len()
        ));
        let mut bytes = head.into_bytes();
        bytes.extend_from_slice(&self.body);
        bytes
    }
}

// ---- Penanganan ---------------------------------------------------------------------------

/// `host[:port]`, `[::1]:port`, atau `http://host:port` -> `host` huruf kecil.
fn host_of(value: &str) -> String {
    let value = value.split_once("://").map_or(value, |(_, rest)| rest);
    let authority = value.split(['/', '?']).next().unwrap_or(value);
    let host = match authority.strip_prefix('[') {
        Some(rest) => format!("[{}", rest.split(']').next().unwrap_or("")) + "]",
        None => authority.split(':').next().unwrap_or("").to_owned(),
    };
    host.to_ascii_lowercase()
}

fn is_loopback_host(host: &str) -> bool {
    matches!(host, "127.0.0.1" | "localhost" | "[::1]")
}

/// Perbandingan waktu tetap: lamanya tidak bergantung pada posisi byte pertama yang berbeda.
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter()
        .zip(b)
        .fold(0u8, |difference, (x, y)| difference | (x ^ y))
        == 0
}

fn token_matches(header: Option<&str>, token: &str) -> bool {
    if token.is_empty() {
        return false;
    }
    let Some(header) = header else { return false };
    let Some((scheme, value)) = header.split_once(' ') else {
        return false;
    };
    scheme.eq_ignore_ascii_case("bearer")
        && constant_time_eq(value.trim().as_bytes(), token.as_bytes())
}

async fn handle(shared: &Arc<Shared>, request: Request) -> Response {
    if request.path != ENDPOINT {
        return Response::error(404, "Not found");
    }
    if !request
        .header("host")
        .is_some_and(|host| is_loopback_host(&host_of(host)))
    {
        return Response::error(403, "Forbidden host");
    }
    if request
        .header("origin")
        .is_some_and(|origin| !is_loopback_host(&host_of(origin)))
    {
        return Response::error(403, "Forbidden origin");
    }
    let config = shared.manager.configuration().await;
    if !token_matches(request.header("authorization"), &config.mcp.token) {
        let mut response = Response::error(401, "Missing or invalid bearer token");
        response
            .headers
            .push(("WWW-Authenticate", "Bearer realm=\"dbrun\"".to_owned()));
        return response;
    }
    if request.method != "POST" {
        // Server ini tidak menawarkan aliran SSE (GET) maupun sesi (DELETE).
        let mut response = Response::error(405, "Use POST");
        response.headers.push(("Allow", "POST".to_owned()));
        return response;
    }
    let message: serde_json::Value = match serde_json::from_slice(&request.body) {
        Ok(message) => message,
        Err(_) => {
            return Response::json(
                400,
                &protocol::error_reply(serde_json::Value::Null, -32700, "Parse error"),
            );
        }
    };
    match protocol::handle_message(shared, &config.mcp, message).await {
        Some(reply) => Response::json(200, &reply),
        None => Response::empty(202),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_are_normalised() {
        assert_eq!(host_of("127.0.0.1:7400"), "127.0.0.1");
        assert_eq!(host_of("LocalHost:80"), "localhost");
        assert_eq!(host_of("[::1]:7400"), "[::1]");
        assert_eq!(host_of("http://localhost:3000"), "localhost");
        assert_eq!(host_of("https://evil.example/x"), "evil.example");
        assert!(!is_loopback_host(&host_of("127.0.0.1.evil.example")));
        assert!(!is_loopback_host(&host_of("null")));
    }

    #[test]
    fn bearer_tokens_must_match_exactly() {
        assert!(token_matches(Some("Bearer abc"), "abc"));
        assert!(token_matches(Some("bearer  abc "), "abc"));
        assert!(!token_matches(Some("Bearer abd"), "abc"));
        assert!(!token_matches(Some("Bearer abcd"), "abc"));
        assert!(!token_matches(Some("Basic abc"), "abc"));
        assert!(!token_matches(None, "abc"));
        assert!(!token_matches(Some("Bearer "), ""));
    }

    #[tokio::test]
    async fn chunked_bodies_are_decoded() {
        let raw = b"POST /mcp HTTP/1.1\r\nHost: localhost\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nwiki\r\n5;x=1\r\npedia\r\n0\r\n\r\n";
        let mut reader = BufReader::new(&raw[..]);
        let mut sink = Vec::new();
        let request = read_request(&mut reader, &mut sink).await.unwrap();
        assert_eq!(request.body, b"wikipedia");
        assert_eq!(request.path, "/mcp");
    }

    #[tokio::test]
    async fn smuggling_and_oversize_are_rejected() {
        let both = b"POST /mcp HTTP/1.1\r\nContent-Length: 1\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n";
        let mut sink = Vec::new();
        assert_eq!(
            read_request(&mut BufReader::new(&both[..]), &mut sink)
                .await
                .err()
                .map(|e| e.0),
            Some(400)
        );
        let big = format!(
            "POST /mcp HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
            MAX_BODY + 1
        );
        assert_eq!(
            read_request(&mut BufReader::new(big.as_bytes()), &mut sink)
                .await
                .err()
                .map(|e| e.0),
            Some(413)
        );
        let none = b"POST /mcp HTTP/1.1\r\nHost: x\r\n\r\n";
        assert_eq!(
            read_request(&mut BufReader::new(&none[..]), &mut sink)
                .await
                .err()
                .map(|e| e.0),
            Some(411)
        );
    }
}
