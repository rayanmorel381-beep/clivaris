use super::{backend, Card, WAIT};
use crate::runtime::platform::{Context, Result};
use std::{
    fs,
    io::{self, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    os::unix::net::UnixStream,
    path::Path,
    thread,
    time::{Duration, Instant},
};

pub(in crate::services::transport::client) fn asset(
    path: &str,
    control: bool,
) -> Result<(&'static str, Vec<u8>)> {
    if path == "/" {
        return Ok((
            "text/html; charset=utf-8",
            include_str!("view.html")
                .replace("CONTROL_ALLOWED", if control { "true" } else { "false" })
                .into_bytes(),
        ));
    }
    if !((path.starts_with("/core/") || path.starts_with("/vendor/"))
        && path.ends_with(".js")
        && !path.contains("..")
        && !path.contains("//"))
    {
        return Err(std::io::Error::other("Path denied").into());
    }
    let root = Path::new("/usr/share/novnc");
    let file = root.join(&path[1..]).canonicalize()?;
    if !(file.starts_with(root)) {
        return Err(std::io::Error::other("External module denied").into());
    }
    Ok(("text/javascript", fs::read(file)?))
}

pub(in crate::services::transport::client) fn request(
    mut s: TcpStream,
    host: &str,
    pin: &str,
    control: bool,
) -> Result<Option<BrowserSocket>> {
    s.set_read_timeout(Some(Duration::from_millis(650)))?;
    s.set_write_timeout(Some(Duration::from_secs(2)))?;
    let mut buf = [0; 8192];
    let start = Instant::now();
    let header = loop {
        let n = s.peek(&mut buf)?;
        if !(n > 0 && n < buf.len() && start.elapsed() < Duration::from_secs(2)) {
            return Err(std::io::Error::other("Incomplete request").into());
        }
        if let Some(end) = buf[..n].windows(4).position(|w| w == b"\r\n\r\n") {
            break std::str::from_utf8(&buf[..end])?;
        }
        thread::sleep(Duration::from_millis(5));
    };
    let path = header
        .lines()
        .next()
        .and_then(|l| l.strip_prefix("GET "))
        .and_then(|l| l.strip_suffix(" HTTP/1.1"))
        .context("Invalid request")?;
    let field = |key: &str| {
        let mut values = header
            .lines()
            .skip(1)
            .filter_map(|line| line.split_once(':'))
            .filter(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v.trim());
        let value = values.next()?;
        values.next().is_none().then_some(value)
    };
    if field("Host") != Some(host) {
        return Err(protocol_error("Invalid host").into());
    }
    if path == format!("/session/{pin}") {
        if field("Origin") != Some(format!("http://{host}").as_str()) {
            return Err(protocol_error("Invalid origin").into());
        }
        let upgrade = field("Upgrade").is_some_and(|v| v.eq_ignore_ascii_case("websocket"));
        let connection = field("Connection").is_some_and(|v| {
            v.split(',')
                .any(|p| p.trim().eq_ignore_ascii_case("upgrade"))
        });
        if !upgrade || !connection || field("Sec-WebSocket-Version") != Some("13") {
            return Err(protocol_error("Invalid WebSocket upgrade").into());
        }
        let key = field("Sec-WebSocket-Key").context("Missing WebSocket key")?;
        let accept = websocket_accept(key)?;
        let mut consumed = vec![0; header.len() + 4];
        s.read_exact(&mut consumed)?;
        write!(s,"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n")?;
        return Ok(Some(BrowserSocket {
            stream: s,
            pending: Vec::new(),
            fragmented: None,
        }));
    }
    let mut consumed = vec![0; header.len() + 4];
    s.read_exact(&mut consumed)?;
    let (ty, data) = asset(path, control)?;
    write!(s,"HTTP/1.1 200 OK\r\nContent-Type: {ty}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Frame-Options: DENY\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n",data.len())?;
    s.write_all(&data)?;
    Ok(None)
}
pub(in crate::services::transport::client) fn relay(
    mut ws: BrowserSocket,
    mut local: UnixStream,
    active: &mut dyn FnMut() -> Result<bool>,
) -> Result<()> {
    ws.stream.set_read_timeout(Some(Duration::from_millis(6)))?;
    local.set_read_timeout(Some(Duration::from_millis(6)))?;
    local.set_write_timeout(Some(Duration::from_secs(1)))?;
    let mut buf = [0; 65536];
    let idle = |e: &io::Error| {
        matches!(
            e.kind(),
            io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
        )
    };
    let mut last = Instant::now();
    loop {
        if last.elapsed() >= Duration::from_millis(100) {
            if !active()? {
                break;
            }
            last = Instant::now();
        }
        match ws.next_binary() {
            Ok(Some(data)) => local.write_all(&data)?,
            Ok(None) => (),
            Err(e) if e.kind() == io::ErrorKind::ConnectionAborted => break,
            Err(e) => return Err(e.into()),
        }
        match local.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => ws.send(2, buf[..n].to_vec())?,
            Err(e) if idle(&e) => (),
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}

pub(super) fn serve(
    ip: Ipv4Addr,
    card: &Card,
    name: &str,
    control: bool,
    check: impl Fn() -> Result<()>,
) -> Result<()> {
    asset("/core/rfb.js", control).context("Install noVNC on this computer")?;
    let listener = TcpListener::bind((ip, 0))?;
    listener.set_nonblocking(true)?;
    let host = listener.local_addr()?.to_string();
    let secret = crate::platform::id().replace('-', "");
    let pin = &secret[..12];
    let mut notice=backend::notice(&format!("{name} · Open http://{host} on the phone\nOne-time code · {pin}\nValid for two minutes"),"Cancel")?;
    let start = Instant::now();
    let mut attempts = 0;
    let ws = loop {
        if !(start.elapsed() < WAIT && attempts < 10) {
            return Err(std::io::Error::other("Invitation expired").into());
        }
        check()?;
        if !notice.running()? {
            return Ok(());
        }
        match listener.accept() {
            Ok((s, a)) if a.ip() == card.ip => match request(s, &host, pin, control) {
                Ok(Some(ws)) => break ws,
                Ok(None) => (),
                Err(_) => attempts += 1,
            },
            Ok(_) => continue,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(15))
            }
            Err(e) => return Err(e.into()),
        }
    };
    if !(start.elapsed() < WAIT && notice.running()?) {
        return Err(std::io::Error::other("Invitation closed").into());
    }
    drop(listener);
    drop(notice);
    check()?;
    super::tailscale::verify(card, &super::tailscale::network()?)?;
    let mode = if control {
        "view and control"
    } else {
        "view only"
    };
    backend::with_display(
        true,
        control,
        &format!("{name} can {mode} your screen"),
        check,
        |local, active| relay(ws, local, active),
    )
}

pub(in crate::services::transport::client) struct BrowserSocket {
    stream: TcpStream,
    pending: Vec<u8>,
    fragmented: Option<(u8, Vec<u8>)>,
}

const MAX_FRAME: usize = 1024 * 1024;

fn protocol_error(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn websocket_accept(key: &str) -> io::Result<String> {
    use crate::runtime::platform::{decode_base64, encode_base64};
    if key.len() != 24 || decode_base64(key)?.len() != 16 {
        return Err(protocol_error("Invalid WebSocket key"));
    }
    let mut bytes = Vec::with_capacity(64);
    bytes.extend_from_slice(key.as_bytes());
    bytes.extend_from_slice(b"258EAFA5-E914-47DA-95CA-C5AB0DC85B11");
    let bit_len = (bytes.len() as u64) * 8;
    bytes.push(128);
    while bytes.len() % 64 != 56 {
        bytes.push(0);
    }
    bytes.extend_from_slice(&bit_len.to_be_bytes());
    let mut h = [
        0x67452301u32,
        0xefcdab89,
        0x98badcfe,
        0x10325476,
        0xc3d2e1f0,
    ];
    for block in bytes.chunks_exact(64) {
        let mut words = [0u32; 80];
        for (i, w) in block.chunks_exact(4).enumerate() {
            words[i] = u32::from_be_bytes(w.try_into().unwrap());
        }
        for i in 16..80 {
            words[i] = (words[i - 3] ^ words[i - 8] ^ words[i - 14] ^ words[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, w) in words.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | (!b & d), 0x5a827999),
                20..=39 => (b ^ c ^ d, 0x6ed9eba1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8f1bbcdc),
                _ => (b ^ c ^ d, 0xca62c1d6),
            };
            let next = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(*w);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = next;
        }
        for (slot, value) in h.iter_mut().zip([a, b, c, d, e]) {
            *slot = slot.wrapping_add(value);
        }
    }
    let digest: Vec<u8> = h.iter().flat_map(|x| x.to_be_bytes()).collect();
    Ok(encode_base64(&digest))
}

fn frame_length(data: &[u8]) -> io::Result<Option<usize>> {
    if data.len() < 2 {
        return Ok(None);
    }
    if data[0] & 0x70 != 0 || data[1] & 0x80 == 0 || !matches!(data[0] & 15, 0 | 1 | 2 | 8 | 9 | 10)
    {
        return Err(protocol_error("Invalid WebSocket frame header"));
    }
    let marker = data[1] & 127;
    let (length, start) = match marker {
        126 => {
            if data.len() < 4 {
                return Ok(None);
            }
            let n = u16::from_be_bytes([data[2], data[3]]) as u64;
            if n < 126 {
                return Err(protocol_error("Noncanonical frame length"));
            }
            (n, 4)
        }
        127 => {
            if data.len() < 10 {
                return Ok(None);
            }
            let n = u64::from_be_bytes(data[2..10].try_into().unwrap());
            if n <= 65535 {
                return Err(protocol_error("Noncanonical frame length"));
            }
            (n, 10)
        }
        n => (u64::from(n), 2),
    };
    if length > MAX_FRAME as u64 || ((data[0] & 8) != 0 && (length > 125 || data[0] & 128 == 0)) {
        return Err(protocol_error("Frame limit exceeded"));
    }
    Ok(Some(start + 4 + length as usize))
}

impl BrowserSocket {
    fn send(&mut self, opcode: u8, payload: Vec<u8>) -> io::Result<()> {
        let allocator = std::alloc::System;
        let payload = primaris::Vector::try_from_iter(payload, allocator)
            .map_err(|e| io::Error::other(format!("{e:?}")))?;
        let frame = omnifile::network::websocket::parser::Frame {
            fin: true,
            opcode,
            masked: false,
            payload,
        };
        let encoded = omnifile::network::websocket::parser::write(&frame, None, allocator)
            .map_err(io::Error::other)?;
        self.stream.write_all(&encoded)
    }
    fn next_frame(
        &mut self,
    ) -> io::Result<Option<omnifile::network::websocket::parser::Frame<std::alloc::System>>> {
        if let Some(size) = frame_length(&self.pending)? {
            if self.pending.len() >= size {
                let frame = omnifile::network::websocket::parser::parse(
                    &self.pending[..size],
                    std::alloc::System,
                )
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
                self.pending.drain(..size);
                return Ok(Some(frame));
            }
        }
        let mut chunk = [0u8; 65536];
        match self.stream.read(&mut chunk) {
            Ok(0) if self.pending.is_empty() => {
                Err(io::Error::from(io::ErrorKind::ConnectionAborted))
            }
            Ok(0) => Err(protocol_error("Truncated WebSocket frame")),
            Ok(n) => {
                self.pending.extend_from_slice(&chunk[..n]);
                Ok(None)
            }
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                Ok(None)
            }
            Err(e) => Err(e),
        }
    }
    fn next_binary(&mut self) -> io::Result<Option<Vec<u8>>> {
        let Some(frame) = self.next_frame()? else {
            return Ok(None);
        };
        let payload = frame.payload.as_slice().to_vec();
        let message = match frame.opcode {
            8 => {
                if payload.len() == 1 {
                    return Err(protocol_error("Invalid close frame"));
                }
                if payload.len() >= 2 {
                    let code = u16::from_be_bytes([payload[0], payload[1]]);
                    if !(matches!(code,1000..=1003|1007..=1014|3000..=4999))
                        || std::str::from_utf8(&payload[2..]).is_err()
                    {
                        return Err(protocol_error("Invalid close payload"));
                    }
                }
                self.send(8, payload)?;
                return Err(io::Error::from(io::ErrorKind::ConnectionAborted));
            }
            9 => {
                self.send(10, payload)?;
                return Ok(None);
            }
            10 => return Ok(None),
            1 | 2 => {
                if self.fragmented.is_some() {
                    return Err(protocol_error("Overlapping WebSocket messages"));
                }
                if frame.fin {
                    (frame.opcode, payload)
                } else {
                    self.fragmented = Some((frame.opcode, payload));
                    return Ok(None);
                }
            }
            0 => {
                let Some((opcode, mut parts)) = self.fragmented.take() else {
                    return Err(protocol_error("Unexpected continuation"));
                };
                if parts.len().saturating_add(payload.len()) > MAX_FRAME {
                    return Err(protocol_error("Message limit exceeded"));
                }
                parts.extend(payload);
                if frame.fin {
                    (opcode, parts)
                } else {
                    self.fragmented = Some((opcode, parts));
                    return Ok(None);
                }
            }
            _ => return Err(protocol_error("Unsupported WebSocket opcode")),
        };
        if message.0 == 1 {
            std::str::from_utf8(&message.1).map_err(|_| protocol_error("Invalid UTF-8 message"))?;
            Ok(None)
        } else {
            Ok(Some(message.1))
        }
    }
}
