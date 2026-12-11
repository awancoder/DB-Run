//! Klien RESP2 minimal untuk klien data bawaan: tanpa dependensi tambahan, hanya TCP ke
//! 127.0.0.1. Perintah dikirim sebagai array bulk string; balasan dibaca dengan batas ukuran.

use std::{future::Future, io, net::Ipv4Addr, pin::Pin, time::Duration};

use tokio::{
    io::{
        AsyncBufRead, AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt,
        BufReader,
    },
    net::TcpStream,
    time::timeout,
};

use crate::{
    core::{browse::MAX_OUTPUT_BYTES, config::InstanceConfig, engine::EngineResult},
    i18n::t,
};

use super::portable;

/// Batas waktu satu perintah (atau satu gelombang pipeline).
const TIMEOUT: Duration = Duration::from_secs(10);
/// Panjang maksimum satu baris header/status.
const MAX_LINE: u64 = 64 * 1024;
/// Kedalaman maksimum array bersarang.
const MAX_DEPTH: usize = 32;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Reply {
    Status(String),
    Error(String),
    Integer(i64),
    /// `None` = nil.
    Bulk(Option<Vec<u8>>),
    /// `None` = array nil.
    Array(Option<Vec<Reply>>),
}

impl Reply {
    pub fn is_nil(&self) -> bool {
        matches!(self, Self::Bulk(None) | Self::Array(None))
    }

    /// Ubah balasan galat menjadi `Err`.
    pub fn check(self) -> EngineResult<Self> {
        match self {
            Self::Error(message) => Err(message.into()),
            other => Ok(other),
        }
    }

    pub fn int(&self) -> Option<i64> {
        match self {
            Self::Integer(value) => Some(*value),
            Self::Bulk(Some(bytes)) => std::str::from_utf8(bytes).ok()?.trim().parse().ok(),
            Self::Status(text) => text.trim().parse().ok(),
            _ => None,
        }
    }

    pub fn bytes(self) -> Option<Vec<u8>> {
        match self {
            Self::Bulk(bytes) => bytes,
            Self::Status(text) => Some(text.into_bytes()),
            Self::Integer(value) => Some(value.to_string().into_bytes()),
            _ => None,
        }
    }

    pub fn items(self) -> Vec<Reply> {
        match self {
            Self::Array(Some(items)) => items,
            _ => Vec::new(),
        }
    }

    /// Teks ringkas satu baris; array bersarang menjadi `[a, b]`.
    pub fn display(&self) -> String {
        match self {
            Self::Status(text) => text.clone(),
            Self::Error(text) => format!("(error) {text}"),
            Self::Integer(value) => value.to_string(),
            Self::Bulk(None) | Self::Array(None) => "(nil)".to_owned(),
            Self::Bulk(Some(bytes)) => text(bytes),
            Self::Array(Some(items)) => {
                let parts: Vec<String> = items.iter().map(Self::display).collect();
                format!("[{}]", parts.join(", "))
            }
        }
    }
}

/// Teks untuk sel: UTF-8 apa adanya; selain itu diganti secara lossy dan diberi petunjuk.
pub(super) fn text(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => format!("{} {}", String::from_utf8_lossy(bytes), t("(binary)")),
    }
}

/// Susun perintah sebagai array bulk string RESP.
pub(super) fn encode<T: AsRef<[u8]>>(args: &[T]) -> Vec<u8> {
    let mut out =
        Vec::with_capacity(16 + args.iter().map(|a| a.as_ref().len() + 16).sum::<usize>());
    out.extend_from_slice(format!("*{}\r\n", args.len()).as_bytes());
    for arg in args {
        let arg = arg.as_ref();
        out.extend_from_slice(format!("${}\r\n", arg.len()).as_bytes());
        out.extend_from_slice(arg);
        out.extend_from_slice(b"\r\n");
    }
    out
}

fn protocol(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, t(message))
}

fn too_large() -> io::Error {
    protocol("The Redis reply is larger than the client limit")
}

async fn read_line<R: AsyncBufRead + Unpin>(reader: &mut R) -> io::Result<Vec<u8>> {
    let mut line = Vec::new();
    let read = (&mut *reader)
        .take(MAX_LINE)
        .read_until(b'\n', &mut line)
        .await?;
    if read == 0 {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            t("Redis closed the connection"),
        ));
    }
    if !line.ends_with(b"\r\n") {
        return Err(protocol("Invalid reply from Redis"));
    }
    line.truncate(line.len() - 2);
    Ok(line)
}

fn number(bytes: &[u8]) -> io::Result<i64> {
    std::str::from_utf8(bytes)
        .ok()
        .and_then(|text| text.parse().ok())
        .ok_or_else(|| protocol("Invalid reply from Redis"))
}

type ReplyFuture<'a> = Pin<Box<dyn Future<Output = io::Result<Reply>> + Send + 'a>>;

/// Baca satu balasan. `budget` adalah sisa byte yang boleh dipakai seluruh balasan.
pub(super) fn read_reply<'a, R: AsyncBufRead + Unpin + Send>(
    reader: &'a mut R,
    budget: &'a mut usize,
    depth: usize,
) -> ReplyFuture<'a> {
    Box::pin(async move {
        if depth > MAX_DEPTH {
            return Err(protocol("Invalid reply from Redis"));
        }
        let line = read_line(reader).await?;
        // Setiap balasan dihitung minimal 1 byte, supaya `*jutaan` tidak lolos dari batas.
        *budget = budget
            .checked_sub(line.len().max(1))
            .ok_or_else(too_large)?;
        let Some((&kind, rest)) = line.split_first() else {
            return Err(protocol("Invalid reply from Redis"));
        };
        match kind {
            b'+' => Ok(Reply::Status(String::from_utf8_lossy(rest).into_owned())),
            b'-' => Ok(Reply::Error(String::from_utf8_lossy(rest).into_owned())),
            b':' => Ok(Reply::Integer(number(rest)?)),
            b'$' => {
                let length = number(rest)?;
                if length < 0 {
                    return Ok(Reply::Bulk(None));
                }
                let length = usize::try_from(length).map_err(|_| too_large())?;
                if length > *budget {
                    return Err(too_large());
                }
                *budget -= length;
                let mut data = vec![0u8; length + 2];
                reader.read_exact(&mut data).await?;
                if !data.ends_with(b"\r\n") {
                    return Err(protocol("Invalid reply from Redis"));
                }
                data.truncate(length);
                Ok(Reply::Bulk(Some(data)))
            }
            b'*' => {
                let count = number(rest)?;
                if count < 0 {
                    return Ok(Reply::Array(None));
                }
                let count = usize::try_from(count).map_err(|_| too_large())?;
                let mut items = Vec::with_capacity(count.min(1024));
                for _ in 0..count {
                    items.push(read_reply(reader, budget, depth + 1).await?);
                }
                Ok(Reply::Array(Some(items)))
            }
            _ => Err(protocol("Invalid reply from Redis")),
        }
    })
}

pub(super) struct Connection<S> {
    io: BufReader<S>,
}

impl<S: AsyncRead + AsyncWrite + Unpin + Send> Connection<S> {
    pub fn new(stream: S) -> Self {
        Self {
            io: BufReader::new(stream),
        }
    }

    /// Kirim banyak perintah sekaligus lalu baca semua balasannya (galat tetap berupa `Reply::Error`).
    pub async fn pipeline<T: AsRef<[u8]>>(
        &mut self,
        commands: &[Vec<T>],
    ) -> EngineResult<Vec<Reply>> {
        let mut out = Vec::new();
        for command in commands {
            out.extend(encode(command));
        }
        let work = async {
            let stream = self.io.get_mut();
            stream.write_all(&out).await?;
            stream.flush().await?;
            let mut budget = MAX_OUTPUT_BYTES;
            let mut replies = Vec::with_capacity(commands.len());
            for _ in commands {
                replies.push(read_reply(&mut self.io, &mut budget, 0).await?);
            }
            Ok::<_, io::Error>(replies)
        };
        match timeout(TIMEOUT, work).await {
            Ok(replies) => Ok(replies?),
            Err(_) => Err(t("Redis did not answer within 10 seconds").into()),
        }
    }

    /// Satu perintah; balasan galat tetap dikembalikan sebagai `Reply::Error`.
    pub async fn raw<T: AsRef<[u8]>>(&mut self, args: &[T]) -> EngineResult<Reply> {
        let command: Vec<&[u8]> = args.iter().map(AsRef::as_ref).collect();
        let mut replies = self.pipeline(&[command]).await?;
        Ok(replies.remove(0))
    }

    /// Satu perintah; balasan galat menjadi `Err`.
    pub async fn call<T: AsRef<[u8]>>(&mut self, args: &[T]) -> EngineResult<Reply> {
        self.raw(args).await?.check()
    }

    /// `AUTH` (bila ada kata sandi) lalu `SELECT`.
    pub async fn handshake(&mut self, password: Option<&str>, database: u32) -> EngineResult<()> {
        if let Some(password) = password {
            match self.raw(&["AUTH", password]).await? {
                Reply::Error(message) if message.contains("without any password") => {}
                Reply::Error(message) => return Err(message.into()),
                _ => {}
            }
        }
        if database != 0 {
            self.call(&["SELECT".to_owned(), database.to_string()])
                .await?;
        }
        Ok(())
    }
}

/// Sambung ke instance lokal dan pilih database `database`. Bila kata sandi lokal tidak terbaca
/// atau server tidak memakai kata sandi, tetap mencoba tanpa `AUTH`.
pub(super) async fn connect(
    config: &InstanceConfig,
    database: u32,
) -> EngineResult<Connection<TcpStream>> {
    let password = portable::read_password(&config.data_dir).ok();
    let address = (Ipv4Addr::LOCALHOST, config.port.get());
    let stream = match timeout(TIMEOUT, TcpStream::connect(address)).await {
        Ok(stream) => stream?,
        Err(_) => return Err(t("Redis did not answer within 10 seconds").into()),
    };
    let _ = stream.set_nodelay(true);
    let mut connection = Connection::new(stream);
    connection.handshake(password.as_deref(), database).await?;
    Ok(connection)
}

/// Pecah satu baris perintah seperti `redis-cli`: spasi memisahkan argumen; tanda petik ganda
/// mendukung `\n \r \t \b \a \xHH \\ \"`; tanda petik tunggal hanya mendukung `\'`.
/// `Err(())` bila tanda petik tidak seimbang atau tidak diikuti spasi.
pub(super) fn tokenize(line: &str) -> Result<Vec<Vec<u8>>, ()> {
    let bytes = line.as_bytes();
    let mut args = Vec::new();
    let mut i = 0;
    let is_space = |b: u8| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c);
    loop {
        while i < bytes.len() && is_space(bytes[i]) {
            i += 1;
        }
        if i >= bytes.len() {
            return Ok(args);
        }
        let mut current = Vec::new();
        match bytes[i] {
            b'"' => {
                i += 1;
                loop {
                    let Some(&byte) = bytes.get(i) else {
                        return Err(());
                    };
                    if byte == b'\\' && bytes.get(i + 1).is_some() {
                        let next = bytes[i + 1];
                        let hex = |b: u8| (b as char).to_digit(16);
                        if next == b'x'
                            && let (Some(high), Some(low)) = (
                                bytes.get(i + 2).copied().and_then(hex),
                                bytes.get(i + 3).copied().and_then(hex),
                            )
                        {
                            current.push((high * 16 + low) as u8);
                            i += 4;
                            continue;
                        }
                        current.push(match next {
                            b'n' => b'\n',
                            b'r' => b'\r',
                            b't' => b'\t',
                            b'b' => 0x08,
                            b'a' => 0x07,
                            other => other,
                        });
                        i += 2;
                    } else if byte == b'"' {
                        i += 1;
                        if bytes.get(i).is_some_and(|&b| !is_space(b)) {
                            return Err(());
                        }
                        break;
                    } else {
                        current.push(byte);
                        i += 1;
                    }
                }
            }
            b'\'' => {
                i += 1;
                loop {
                    let Some(&byte) = bytes.get(i) else {
                        return Err(());
                    };
                    if byte == b'\\' && bytes.get(i + 1) == Some(&b'\'') {
                        current.push(b'\'');
                        i += 2;
                    } else if byte == b'\'' {
                        i += 1;
                        if bytes.get(i).is_some_and(|&b| !is_space(b)) {
                            return Err(());
                        }
                        break;
                    } else {
                        current.push(byte);
                        i += 1;
                    }
                }
            }
            _ => {
                while i < bytes.len() && !is_space(bytes[i]) {
                    current.push(bytes[i]);
                    i += 1;
                }
            }
        }
        args.push(current);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::{io::duplex, net::TcpListener};

    async fn parse(input: &[u8]) -> io::Result<Reply> {
        let mut reader = BufReader::new(input);
        let mut budget = MAX_OUTPUT_BYTES;
        read_reply(&mut reader, &mut budget, 0).await
    }

    #[test]
    fn encodes_commands_as_bulk_arrays() {
        assert_eq!(encode(&["GET", "key"]), b"*2\r\n$3\r\nGET\r\n$3\r\nkey\r\n");
        assert_eq!(
            encode(&[b"SET".to_vec(), b"a\r\nb".to_vec()]),
            b"*2\r\n$3\r\nSET\r\n$4\r\na\r\nb\r\n"
        );
        assert_eq!(encode::<&str>(&[]), b"*0\r\n");
    }

    #[tokio::test]
    async fn parses_every_reply_type() {
        assert_eq!(parse(b"+OK\r\n").await.unwrap(), Reply::Status("OK".into()));
        assert_eq!(
            parse(b"-ERR boom\r\n").await.unwrap(),
            Reply::Error("ERR boom".into())
        );
        assert_eq!(parse(b":-42\r\n").await.unwrap(), Reply::Integer(-42));
        assert_eq!(
            parse(b"$5\r\nhello\r\n").await.unwrap(),
            Reply::Bulk(Some(b"hello".to_vec()))
        );
        assert_eq!(
            parse(b"$0\r\n\r\n").await.unwrap(),
            Reply::Bulk(Some(Vec::new()))
        );
        assert_eq!(parse(b"$-1\r\n").await.unwrap(), Reply::Bulk(None));
        assert_eq!(parse(b"*-1\r\n").await.unwrap(), Reply::Array(None));
        assert_eq!(parse(b"*0\r\n").await.unwrap(), Reply::Array(Some(vec![])));
        // Bulk berisi CRLF dan byte biner.
        assert_eq!(
            parse(b"$4\r\n\xff\r\n\x00\r\n").await.unwrap(),
            Reply::Bulk(Some(vec![0xff, b'\r', b'\n', 0]))
        );
    }

    #[tokio::test]
    async fn parses_nested_arrays() {
        let reply = parse(b"*3\r\n:1\r\n*2\r\n$1\r\na\r\n$-1\r\n+x\r\n")
            .await
            .unwrap();
        assert_eq!(
            reply,
            Reply::Array(Some(vec![
                Reply::Integer(1),
                Reply::Array(Some(vec![
                    Reply::Bulk(Some(b"a".to_vec())),
                    Reply::Bulk(None)
                ])),
                Reply::Status("x".into()),
            ]))
        );
        assert_eq!(reply.display(), "[1, [a, (nil)], x]");
    }

    #[tokio::test]
    async fn rejects_malformed_and_oversized_replies() {
        assert!(parse(b"?what\r\n").await.is_err());
        assert!(parse(b":abc\r\n").await.is_err());
        assert!(parse(b"$3\r\nabcXY").await.is_err());
        assert!(parse(b"$3\r\nab").await.is_err());
        assert!(parse(b"").await.is_err());
        let mut reader = BufReader::new(&b"$100\r\n"[..]);
        let mut budget = 50;
        assert!(read_reply(&mut reader, &mut budget, 0).await.is_err());
        // Array raksasa tidak dialokasikan di muka.
        let mut reader = BufReader::new(&b"*999999999\r\n:1\r\n"[..]);
        let mut budget = MAX_OUTPUT_BYTES;
        assert!(read_reply(&mut reader, &mut budget, 0).await.is_err());
        // Terlalu dalam.
        let deep = "*1\r\n".repeat(100);
        assert!(parse(deep.as_bytes()).await.is_err());
    }

    #[tokio::test]
    async fn reads_replies_delivered_in_tiny_pieces() {
        let payload = b"*2\r\n$5\r\nhello\r\n*1\r\n:7\r\n".to_vec();
        let (mut writer, reader) = duplex(64);
        let sender = tokio::spawn(async move {
            for byte in payload {
                writer.write_all(&[byte]).await.unwrap();
                writer.flush().await.unwrap();
                tokio::task::yield_now().await;
            }
        });
        let mut reader = BufReader::new(reader);
        let mut budget = MAX_OUTPUT_BYTES;
        let reply = read_reply(&mut reader, &mut budget, 0).await.unwrap();
        sender.await.unwrap();
        assert_eq!(reply.display(), "[hello, [7]]");
    }

    #[tokio::test]
    async fn handshake_authenticates_and_selects_against_a_fake_server() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let (read, mut write) = tokio::io::split(stream);
            let mut reader = BufReader::new(read);
            let mut seen = Vec::new();
            for _ in 0..3 {
                let mut budget = MAX_OUTPUT_BYTES;
                let command = read_reply(&mut reader, &mut budget, 0).await.unwrap();
                seen.push(command.display());
                write.write_all(b"+OK\r\n").await.unwrap();
            }
            seen
        });
        let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port))
            .await
            .unwrap();
        let mut connection = Connection::new(stream);
        connection.handshake(Some("secret"), 3).await.unwrap();
        let reply = connection.call(&["PING"]).await.unwrap();
        assert_eq!(reply, Reply::Status("OK".into()));
        assert_eq!(
            server.await.unwrap(),
            ["[AUTH, secret]", "[SELECT, 3]", "[PING]"]
        );
    }

    #[tokio::test]
    async fn auth_without_configured_password_is_ignored_and_errors_surface() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let (read, mut write) = tokio::io::split(stream);
            let mut reader = BufReader::new(read);
            let replies: [&[u8]; 2] = [
                b"-ERR AUTH <password> called without any password configured for the default user\r\n",
                b"-WRONGTYPE nope\r\n",
            ];
            for reply in replies {
                let mut budget = MAX_OUTPUT_BYTES;
                read_reply(&mut reader, &mut budget, 0).await.unwrap();
                write.write_all(reply).await.unwrap();
            }
        });
        let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port))
            .await
            .unwrap();
        let mut connection = Connection::new(stream);
        connection.handshake(Some("secret"), 0).await.unwrap();
        let error = connection.call(&["GET", "a"]).await.unwrap_err();
        assert_eq!(error.to_string(), "WRONGTYPE nope");
        server.await.unwrap();
    }

    #[test]
    fn binary_values_are_marked() {
        assert_eq!(text("héllo".as_bytes()), "héllo");
        assert_eq!(text(&[0xff, b'a']), "\u{fffd}a (binary)");
    }

    fn words(line: &str) -> Vec<String> {
        tokenize(line)
            .unwrap()
            .into_iter()
            .map(|arg| String::from_utf8_lossy(&arg).into_owned())
            .collect()
    }

    #[test]
    fn tokenizer_follows_redis_cli() {
        assert_eq!(words("  GET   key "), ["GET", "key"]);
        assert_eq!(words(r#"SET k "hello world""#), ["SET", "k", "hello world"]);
        assert_eq!(words(r#"SET k "a\"b\n\x41\\""#), ["SET", "k", "a\"b\nA\\"]);
        assert_eq!(words("SET k 'it\\'s a \\n'"), ["SET", "k", "it's a \\n"]);
        assert_eq!(words(r#"SET k """#), ["SET", "k", ""]);
        assert_eq!(words(""), Vec::<String>::new());
        assert_eq!(tokenize(r#"SET k "\xff""#).unwrap()[2], vec![0xff]);
    }

    #[test]
    fn tokenizer_rejects_unbalanced_quotes() {
        assert!(tokenize(r#"SET k "open"#).is_err());
        assert!(tokenize("SET k 'open").is_err());
        assert!(tokenize(r#"SET k "a"b"#).is_err());
        assert!(tokenize("SET k 'a'b").is_err());
    }
}
