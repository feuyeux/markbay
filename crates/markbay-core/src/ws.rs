//! Minimal `#![forbid(unsafe_code)]` RFC 6455 WebSocket server over `127.0.0.1`.
//!
//! Only loopback connections from MarkBay's companion browser extension (or
//! local unit tests) are accepted. No external network crate is required.

use std::io::{self, BufReader, Read, Write};
use std::net::TcpStream;
use std::sync::Mutex;
use std::time::Duration;

use base64::Engine as _;

const WS_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
const MAX_HEADER_LINE_BYTES: usize = 4096;
const MAX_HEADER_COUNT: usize = 48;
const MAX_FRAME_BYTES: usize = 32 * 1024 * 1024;

/// Controls which `Origin` headers are accepted during the HTTP Upgrade handshake.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OriginPolicy {
    /// Require `Origin: chrome-extension://<extension_id>`.
    ExtensionOnly(&'static str),
    /// Permit empty or loopback origins in Rust unit tests.
    AllowLoopbackTest,
}

/// Thread-safe writer half of an upgraded RFC 6455 server connection.
#[derive(Debug)]
pub struct WsWriter {
    inner: Mutex<TcpStream>,
}

/// Reader half of an upgraded RFC 6455 server connection.
#[derive(Debug)]
pub struct WsReader {
    reader: BufReader<TcpStream>,
}

impl WsWriter {
    pub fn send_text(&self, text: &str) -> io::Result<()> {
        self.write_frame(0x1, text.as_bytes())
    }

    pub fn send_pong(&self, payload: &[u8]) -> io::Result<()> {
        self.write_frame(0xA, payload)
    }

    pub fn send_close(&self) -> io::Result<()> {
        self.write_frame(0x8, &[])
    }

    fn write_frame(&self, opcode: u8, payload: &[u8]) -> io::Result<()> {
        let mut header = Vec::with_capacity(10);
        header.push(0x80 | (opcode & 0x0F));
        let len = payload.len();
        if let Ok(short) = u8::try_from(len) {
            if short <= 125 {
                header.push(short);
            } else {
                let len16 = u16::try_from(len).unwrap_or(u16::MAX);
                header.push(126);
                header.extend_from_slice(&len16.to_be_bytes());
            }
        } else if let Ok(len16) = u16::try_from(len) {
            header.push(126);
            header.extend_from_slice(&len16.to_be_bytes());
        } else {
            let len64 = u64::try_from(len).unwrap_or(u64::MAX);
            header.push(127);
            header.extend_from_slice(&len64.to_be_bytes());
        }

        let mut guard = self
            .inner
            .lock()
            .map_err(|_| io::Error::other("websocket writer lock poisoned"))?;
        guard.write_all(&header)?;
        guard.write_all(payload)?;
        guard.flush()
    }

    pub fn shutdown(&self) {
        if let Ok(guard) = self.inner.lock() {
            if let Err(_err) = guard.shutdown(std::net::Shutdown::Both) {
                // Socket may already be closed by peer.
            }
        }
    }
}

impl WsReader {
    pub(crate) fn set_idle_timeout(&self, timeout: Duration) -> io::Result<()> {
        self.reader.get_ref().set_read_timeout(Some(timeout))
    }

    /// Read the next complete UTF-8 text message, automatically replying to
    /// control pings and returning `Ok(None)` on clean close or EOF.
    pub fn next_message(&mut self, writer: &WsWriter) -> io::Result<Option<String>> {
        let mut message_buf: Vec<u8> = Vec::new();
        let mut collecting_text = false;

        loop {
            let mut first_two = [0u8; 2];
            match self.reader.read_exact(&mut first_two) {
                Ok(()) => {}
                Err(err) if err.kind() == io::ErrorKind::UnexpectedEof && !collecting_text => {
                    return Ok(None);
                }
                Err(err) => return Err(err),
            }

            let fin = (first_two[0] & 0x80) != 0;
            let opcode = first_two[0] & 0x0F;
            let masked = (first_two[1] & 0x80) != 0;
            if !masked {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "client websocket frame must be masked",
                ));
            }

            let len_code = first_two[1] & 0x7F;
            let payload_len: usize = match len_code {
                0..=125 => usize::from(len_code),
                126 => {
                    let mut ext = [0u8; 2];
                    self.reader.read_exact(&mut ext)?;
                    usize::from(u16::from_be_bytes(ext))
                }
                _ => {
                    let mut ext = [0u8; 8];
                    self.reader.read_exact(&mut ext)?;
                    usize::try_from(u64::from_be_bytes(ext)).map_err(|_| {
                        io::Error::new(io::ErrorKind::InvalidData, "frame too large")
                    })?
                }
            };

            if payload_len > MAX_FRAME_BYTES
                || message_buf.len().saturating_add(payload_len) > MAX_FRAME_BYTES
            {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "websocket message exceeds 32 MiB limit",
                ));
            }

            let mut mask = [0u8; 4];
            self.reader.read_exact(&mut mask)?;
            let mut payload = vec![0u8; payload_len];
            self.reader.read_exact(&mut payload)?;
            for (idx, byte) in payload.iter_mut().enumerate() {
                *byte ^= mask[idx & 3];
            }

            match opcode {
                0x8 => {
                    if let Err(_err) = writer.send_close() {
                        // Peer may have already closed its read half.
                    }
                    return Ok(None);
                }
                0x9 => {
                    writer.send_pong(&payload)?;
                }
                0xA => {}
                0x1 => {
                    if collecting_text {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "unexpected new text frame before continuation finished",
                        ));
                    }
                    if fin {
                        let text = String::from_utf8(payload).map_err(|err| {
                            io::Error::new(io::ErrorKind::InvalidData, err.to_string())
                        })?;
                        return Ok(Some(text));
                    }
                    collecting_text = true;
                    message_buf.extend_from_slice(&payload);
                }
                0x0 => {
                    if !collecting_text {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "unexpected continuation frame",
                        ));
                    }
                    message_buf.extend_from_slice(&payload);
                    if fin {
                        let text = String::from_utf8(message_buf).map_err(|err| {
                            io::Error::new(io::ErrorKind::InvalidData, err.to_string())
                        })?;
                        return Ok(Some(text));
                    }
                }
                _ => {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "unsupported websocket opcode",
                    ));
                }
            }
        }
    }
}

/// Parsed HTTP/1.1 request line and relevant security headers from a loopback peer.
#[derive(Debug, Clone)]
pub struct IncomingRequest {
    pub method: String,
    pub target: String,
    pub origin: Option<String>,
    pub sec_fetch_site: Option<String>,
    pub is_websocket_upgrade: bool,
    pub ws_key: Option<String>,
}

/// Read an HTTP/1.1 request header block on `stream` before routing it to
/// either the WebSocket upgrade path or the loopback setup helper.
pub fn read_http_request(
    stream: TcpStream,
) -> io::Result<(IncomingRequest, BufReader<TcpStream>, TcpStream)> {
    stream.set_nodelay(true)?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    stream.set_read_timeout(Some(Duration::from_secs(4)))?;

    let writer_stream = stream.try_clone()?;
    let mut reader = BufReader::new(stream);

    let mut request_line = String::new();
    read_bounded_line(&mut reader, &mut request_line)?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or_default();
    let target = parts.next().unwrap_or_default();
    if !matches!(method, "GET" | "POST") || !target.starts_with('/') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid HTTP request line",
        ));
    }

    let mut ws_key: Option<String> = None;
    let mut origin: Option<String> = None;
    let mut sec_fetch_site: Option<String> = None;
    let mut is_websocket_upgrade = false;

    for _ in 0..MAX_HEADER_COUNT {
        let mut line = String::new();
        read_bounded_line(&mut reader, &mut line)?;
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        if let Some((name, value)) = trimmed.split_once(':') {
            let value = value.trim();
            if name.eq_ignore_ascii_case("sec-websocket-key") {
                ws_key = Some(value.to_string());
            } else if name.eq_ignore_ascii_case("origin") {
                origin = Some(value.to_string());
            } else if name.eq_ignore_ascii_case("sec-fetch-site") {
                sec_fetch_site = Some(value.to_string());
            } else if name.eq_ignore_ascii_case("upgrade")
                && value.eq_ignore_ascii_case("websocket")
            {
                is_websocket_upgrade = true;
            }
        }
    }

    Ok((
        IncomingRequest {
            method: method.to_string(),
            target: target.to_string(),
            origin,
            sec_fetch_site,
            is_websocket_upgrade,
            ws_key,
        },
        reader,
        writer_stream,
    ))
}

/// Complete an RFC 6455 handshake on a previously parsed request.
pub fn complete_websocket_handshake(
    request: &IncomingRequest,
    reader: BufReader<TcpStream>,
    mut write_half: TcpStream,
    origin_policy: OriginPolicy,
) -> io::Result<(WsReader, WsWriter)> {
    if request.method != "GET" || !request.is_websocket_upgrade {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "missing Upgrade: websocket header",
        ));
    }

    match origin_policy {
        OriginPolicy::ExtensionOnly(ext_id) => {
            let expected = format!("chrome-extension://{ext_id}");
            let ok = request
                .origin
                .as_deref()
                .is_some_and(|actual| actual.eq_ignore_ascii_case(&expected));
            if !ok {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "rejected unexpected websocket origin",
                ));
            }
        }
        OriginPolicy::AllowLoopbackTest => {}
    }

    let Some(ws_key) = request.ws_key.as_deref().filter(|k| !k.is_empty()) else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "missing Sec-WebSocket-Key",
        ));
    };

    let accept = websocket_accept_key(ws_key);
    let response = format!(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
    );

    write_half.write_all(response.as_bytes())?;
    write_half.flush()?;

    // Keep the handshake deadline through the authenticated hello.
    Ok((
        WsReader { reader },
        WsWriter {
            inner: Mutex::new(write_half),
        },
    ))
}

/// Perform an RFC 6455 server handshake on `stream`, enforcing `origin_policy`.
pub fn accept_websocket(
    stream: TcpStream,
    origin_policy: OriginPolicy,
) -> io::Result<(WsReader, WsWriter)> {
    let (request, reader, write_half) = read_http_request(stream)?;
    complete_websocket_handshake(&request, reader, write_half, origin_policy)
}

fn read_bounded_line(reader: &mut BufReader<TcpStream>, out: &mut String) -> io::Result<()> {
    let mut bytes = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        reader.read_exact(&mut byte)?;
        bytes.push(byte[0]);
        if byte[0] == b'\n' {
            break;
        }
        if bytes.len() > MAX_HEADER_LINE_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "HTTP header line too long",
            ));
        }
    }
    let line =
        String::from_utf8(bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    out.push_str(&line);
    Ok(())
}

pub(crate) fn websocket_accept_key(client_key: &str) -> String {
    let mut input = Vec::with_capacity(client_key.len() + WS_GUID.len());
    input.extend_from_slice(client_key.trim().as_bytes());
    input.extend_from_slice(WS_GUID.as_bytes());
    let digest = sha1_digest(&input);
    base64::engine::general_purpose::STANDARD.encode(digest)
}

/// Pure-Rust FIPS 180-4 SHA-1 used exclusively for RFC 6455 `Sec-WebSocket-Accept`.
#[expect(
    clippy::chunks_exact_to_as_chunks,
    reason = "Fixed-size chunk iteration is clearer and stays within the project's Rust 1.95 minimum for this small SHA-1 implementation."
)]
fn sha1_digest(data: &[u8]) -> [u8; 20] {
    let mut h0: u32 = 0x6745_2301;
    let mut h1: u32 = 0xEFCD_AB89;
    let mut h2: u32 = 0x98BA_DCFE;
    let mut h3: u32 = 0x1032_5476;
    let mut h4: u32 = 0xC3D2_E1F0;

    let bit_len = u64::try_from(data.len())
        .unwrap_or(u64::MAX / 8)
        .saturating_mul(8);
    let mut padded = Vec::with_capacity(data.len() + 72);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.chunks_exact(64) {
        let mut w = [0u32; 80];
        for (i, word_bytes) in chunk.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([word_bytes[0], word_bytes[1], word_bytes[2], word_bytes[3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }

        let mut a = h0;
        let mut b = h1;
        let mut c = h2;
        let mut d = h3;
        let mut e = h4;

        for (i, &word) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A82_7999),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(word);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }

        h0 = h0.wrapping_add(a);
        h1 = h1.wrapping_add(b);
        h2 = h2.wrapping_add(c);
        h3 = h3.wrapping_add(d);
        h4 = h4.wrapping_add(e);
    }

    let mut out = [0u8; 20];
    out[0..4].copy_from_slice(&h0.to_be_bytes());
    out[4..8].copy_from_slice(&h1.to_be_bytes());
    out[8..12].copy_from_slice(&h2.to_be_bytes());
    out[12..16].copy_from_slice(&h3.to_be_bytes());
    out[16..20].copy_from_slice(&h4.to_be_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::BufRead;
    use std::net::TcpListener;
    use std::thread;

    #[test]
    fn rfc6455_accept_vector_matches() {
        assert_eq!(
            hex::encode(sha1_digest(b"abc")),
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
        assert_eq!(
            websocket_accept_key("dGhlIHNhbXBsZSBub25jZQ=="),
            "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
        );
    }

    #[test]
    fn websocket_roundtrip_and_origin_enforcement() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        let server = thread::spawn(move || {
            let (bad_stream, _) = listener.accept().unwrap();
            assert!(
                accept_websocket(bad_stream, OriginPolicy::ExtensionOnly("expectedid")).is_err()
            );

            let (ok_stream, _) = listener.accept().unwrap();
            let (mut reader, writer) =
                accept_websocket(ok_stream, OriginPolicy::ExtensionOnly("expectedid")).unwrap();
            let msg = reader.next_message(&writer).unwrap().unwrap();
            assert_eq!(msg, "hello markbay");
            writer.send_text("ack markbay").unwrap();
            assert!(reader.next_message(&writer).unwrap().is_none());
        });

        // 1. Wrong origin is rejected.
        {
            let mut bad = TcpStream::connect(addr).unwrap();
            write!(
                bad,
                "GET /ws HTTP/1.1\r\nHost: 127.0.0.1\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nOrigin: https://evil.example\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n"
            )
            .unwrap();
        }

        // 2. Expected extension origin upgrades and exchanges frames.
        let mut client = TcpStream::connect(addr).unwrap();
        write!(
            client,
            "GET /ws HTTP/1.1\r\nHost: 127.0.0.1\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nOrigin: chrome-extension://expectedid\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n"
        )
        .unwrap();
        let mut reader = BufReader::new(client.try_clone().unwrap());
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            if line == "\r\n" {
                break;
            }
        }
        // Send masked text frame "hello markbay"
        let text = b"hello markbay";
        let mask = [0x12, 0x34, 0x56, 0x78];
        let mut frame = vec![0x81, 0x80 | u8::try_from(text.len()).unwrap()];
        frame.extend_from_slice(&mask);
        for (i, b) in text.iter().enumerate() {
            frame.push(b ^ mask[i & 3]);
        }
        client.write_all(&frame).unwrap();

        let mut hdr = [0u8; 2];
        reader.read_exact(&mut hdr).unwrap();
        assert_eq!(hdr[0], 0x81);
        let len = usize::from(hdr[1]);
        let mut reply = vec![0u8; len];
        reader.read_exact(&mut reply).unwrap();
        assert_eq!(&reply, b"ack markbay");

        // Send masked close frame.
        client.write_all(&[0x88, 0x80, 1, 2, 3, 4]).unwrap();
        server.join().unwrap();
    }
}
