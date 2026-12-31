//! Loopback HTTP command transport. The host supplies the listener and connections.
use core::{alloc::GlobalAlloc, time::Duration};
use omnifile::desktop::json::document;
pub use omnifile::network::http::{
    parse_request, parse_response, write_request, write_response, HttpMessage, HttpRequest,
    HttpResponse,
};
use primaris::{
    scratch::{
        set::Set,
        stream::{ByteRead, ByteWrite, StreamError},
        string::Utf8String,
    },
    GateAllocError, Vector,
};

pub trait LocalListener {
    type Connection: ByteRead + ByteWrite;
    fn is_loopback(&self) -> bool;
    /// Accept a connection with the specified read and write timeout. None ends the batch.
    fn accept(&mut self, timeout: Duration) -> Result<Option<Self::Connection>, StreamError>;
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServeError {
    NonLoopback,
    InvalidToken,
    Allocation(GateAllocError),
}

/// The listener must represent a loopback endpoint. No socket is opened here.
pub fn serve_local<A: GlobalAlloc + Copy>(
    listener: &mut impl LocalListener,
    token: &str,
    dispatch: impl Fn(&[Utf8String<A>]) -> Option<Utf8String<A>>,
    allocator: A,
) -> Result<(), ServeError> {
    if !listener.is_loopback() {
        return Err(ServeError::NonLoopback);
    }
    if token.is_empty() || !token.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(ServeError::InvalidToken);
    }
    let mut authorization =
        Utf8String::try_from_str("Bearer ", allocator).map_err(ServeError::Allocation)?;
    authorization
        .try_push_str(token)
        .map_err(ServeError::Allocation)?;
    for _ in 0..64 {
        let mut stream = match listener.accept(Duration::from_secs(8)) {
            Ok(Some(stream)) => stream,
            Ok(None) => break,
            Err(_) => continue,
        };
        let response = match read_request(&mut stream, allocator) {
            Ok(request) if request.target.as_str() == "/" => response(
                200,
                "OK",
                Some("text/html; charset=utf-8"),
                Vector::new(allocator),
                allocator,
            ),
            Ok(request) => match route(&request, &authorization, &dispatch, allocator) {
                Ok(Some(reply)) => Ok(reply),
                Ok(None) => response(404, "Not Found", None, Vector::new(allocator), allocator),
                Err(error) => Err(error),
            },
            Err((status, reason)) => {
                response(status, reason, None, Vector::new(allocator), allocator)
            }
        };
        if let Ok(response) = response {
            if let Ok(bytes) = write_response(&response, allocator) {
                let _ = stream.write_all(&bytes);
            }
        }
    }
    Ok(())
}

fn read_request<A: GlobalAlloc + Copy>(
    stream: &mut impl ByteRead,
    allocator: A,
) -> Result<HttpRequest<A>, (u16, &'static str)> {
    const MAX_HEADERS: usize = 32 * 1024;
    const MAX_BODY: usize = 16 * 1024 * 1024;
    let bad = (400, "Bad Request");
    let unavailable = (500, "Internal Server Error");
    let mut bytes = Vector::new(allocator);
    let mut chunk = [0u8; 8192];
    let end = loop {
        let start = bytes.len().saturating_sub(3);
        let size = stream.read(&mut chunk).map_err(|_| bad)?;
        if size == 0 {
            return Err(bad);
        }
        bytes
            .try_extend_from_slice(&chunk[..size])
            .map_err(|_| unavailable)?;
        if let Some(pos) = bytes[start..].windows(4).position(|w| w == b"\r\n\r\n") {
            break start + pos + 4;
        }
        if bytes.len() >= MAX_HEADERS {
            return Err((431, "Headers Too Large"));
        }
    };
    if end > MAX_HEADERS {
        return Err((431, "Headers Too Large"));
    }
    let mut request = parse_request(&bytes[..end], allocator).map_err(|_| bad)?;
    let mut seen = Set::new(usize::MAX, allocator);
    for (name, value) in &request.headers {
        let mut key = Utf8String::new(allocator);
        for byte in name.bytes() {
            key.try_push(char::from(byte.to_ascii_lowercase()))
                .map_err(|_| unavailable)?;
        }
        if key.as_str() == "transfer-encoding" || value.contains(['\r', '\n', '\0']) {
            return Err(bad);
        }
        if (matches!(
            key.as_str(),
            "host" | "origin" | "content-length" | "content-type"
        ) || key.starts_with("x-omnifile-"))
            && !seen.try_insert(key).map_err(|_| unavailable)?
        {
            return Err(bad);
        }
    }
    let length = header(&request, "Content-Length")
        .unwrap_or("0")
        .parse::<usize>()
        .map_err(|_| bad)?;
    if length > MAX_BODY {
        return Err((413, "Payload Too Large"));
    }
    let received = &bytes[end..];
    if received.len() > length {
        return Err(bad);
    }
    request
        .body
        .try_extend_from_slice(received)
        .map_err(|_| unavailable)?;
    while request.body.len() < length {
        let remaining = (length - request.body.len()).min(chunk.len());
        let n = stream.read(&mut chunk[..remaining]).map_err(|_| bad)?;
        if n == 0 {
            return Err(bad);
        }
        request
            .body
            .try_extend_from_slice(&chunk[..n])
            .map_err(|_| unavailable)?;
    }
    Ok(request)
}

fn header<'a, A: GlobalAlloc>(request: &'a HttpRequest<A>, name: &str) -> Option<&'a str> {
    request
        .headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

fn route<A: GlobalAlloc + Copy>(
    request: &HttpRequest<A>,
    authorization: &str,
    dispatch: &impl Fn(&[Utf8String<A>]) -> Option<Utf8String<A>>,
    allocator: A,
) -> Result<Option<HttpResponse<A>>, GateAllocError> {
    if request.target.as_str() != "/command" {
        return Ok(None);
    }
    let reply = |status, reason, text| reply(status, reason, text, allocator).map(Some);
    if request.method.as_str() != "POST" {
        return reply(405, "Method Not Allowed", "POST required");
    }
    let mut credentials = request
        .headers
        .iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case("authorization"));
    if credentials.next().map(|pair| pair.1.as_str()) != Some(authorization)
        || credentials.next().is_some()
    {
        return reply(401, "Unauthorized", "invalid credentials");
    }
    if !header(request, "Content-Type").is_some_and(|v| {
        v.split(';')
            .next()
            .is_some_and(|mime| mime.trim().eq_ignore_ascii_case("application/json"))
    }) {
        return reply(415, "Unsupported Media Type", "JSON required");
    }
    if request.body.len() > 16384 {
        return reply(413, "Payload Too Large", "command too long");
    }
    let Ok(args) = document::from_slice::<Vector<Utf8String<A>, A>, _>(&request.body, allocator)
    else {
        return reply(400, "Bad Request", "expected an array of strings");
    };
    if args.first().is_none_or(|name| name.trim().is_empty()) {
        return reply(400, "Bad Request", "missing command");
    }
    match dispatch(&args) {
        Some(output) => reply(200, "OK", output.as_str()),
        None => reply(404, "Not Found", "unknown command"),
    }
}

fn response<A: GlobalAlloc + Copy>(
    status: u16,
    reason: &str,
    content_type: Option<&str>,
    body: Vector<u8, A>,
    allocator: A,
) -> Result<HttpResponse<A>, GateAllocError> {
    use core::fmt::Write as _;
    let mut headers = Vector::new(allocator);
    if let Some(content_type) = content_type {
        headers.try_push((
            Utf8String::try_from_str("Content-Type", allocator)?,
            Utf8String::try_from_str(content_type, allocator)?,
        ))?;
    }
    let mut length = Utf8String::new(allocator);
    write!(&mut length, "{}", body.len())
        .map_err(|_| primaris::GateAllocError::AllocationFailed)?;
    headers.try_push((
        Utf8String::try_from_str("Content-Length", allocator)?,
        length,
    ))?;
    headers.try_push((
        Utf8String::try_from_str("Connection", allocator)?,
        Utf8String::try_from_str("close", allocator)?,
    ))?;
    Ok(HttpResponse {
        version: Utf8String::try_from_str("HTTP/1.1", allocator)?,
        status,
        reason: Utf8String::try_from_str(reason, allocator)?,
        headers,
        body,
    })
}
fn reply<A: GlobalAlloc + Copy>(
    status: u16,
    reason: &str,
    text: &str,
    allocator: A,
) -> Result<HttpResponse<A>, GateAllocError> {
    let mut response = response(
        status,
        reason,
        Some("application/json"),
        document::to_vec(&text, allocator).map_err(|_| GateAllocError::AllocationFailed)?,
        allocator,
    )?;
    response.headers.try_push((
        Utf8String::try_from_str("Cache-Control", allocator)?,
        Utf8String::try_from_str("no-store", allocator)?,
    ))?;
    Ok(response)
}

#[test]
fn only_authenticated_commands_reach_the_application() {
    let a = std::alloc::System;
    let mut request=parse_request(b"POST /command HTTP/1.1\r\nContent-Type: application/json; charset=utf-8\r\n\r\n[\"echo\",\"hello world\"]",a).unwrap();
    let auth = "Bearer test";
    let reject = |args: &[Utf8String<std::alloc::System>]| panic!("unexpected dispatch: {args:?}");
    assert_eq!(
        route(&request, auth, &reject, a).unwrap().unwrap().status,
        401
    );
    request
        .headers
        .try_push((
            Utf8String::try_from_str("Authorization", a).unwrap(),
            Utf8String::try_from_str(auth, a).unwrap(),
        ))
        .unwrap();
    let response = route(
        &request,
        auth,
        &|args| {
            assert_eq!(args[0].as_str(), "echo");
            assert_eq!(args[1].as_str(), "hello world");
            Some(Utf8String::try_from_str(&args[1], a).unwrap())
        },
        a,
    )
    .unwrap()
    .unwrap();
    assert_eq!(response.status, 200);
    assert_eq!(
        document::from_slice::<Utf8String<_>, _>(&response.body, a)
            .unwrap()
            .as_str(),
        "hello world"
    );
    request
        .headers
        .try_push((
            Utf8String::try_from_str("Authorization", a).unwrap(),
            Utf8String::try_from_str(auth, a).unwrap(),
        ))
        .unwrap();
    assert_eq!(
        route(&request, auth, &reject, a).unwrap().unwrap().status,
        401
    );
    request.headers.pop();
    request.body = Vector::try_from_iter(*b"[]", a).unwrap();
    assert_eq!(
        route(&request, auth, &reject, a).unwrap().unwrap().status,
        400
    );
    request.method = Utf8String::try_from_str("GET", a).unwrap();
    assert_eq!(
        route(&request, auth, &reject, a).unwrap().unwrap().status,
        405
    );
}

#[test]
fn rejects_ambiguous_request_framing() {
    let a = std::alloc::System;
    let mut duplicate = primaris::scratch::stream::ReadCursor::new(b"POST /command HTTP/1.1\r\nContent-Length: 2\r\nContent-Length: 2\r\n\r\n[]");
    assert!(matches!(read_request(&mut duplicate, a), Err((400, _))));
    let mut transfer = primaris::scratch::stream::ReadCursor::new(
        b"POST /command HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n",
    );
    assert!(matches!(read_request(&mut transfer, a), Err((400, _))));
    let mut valid = primaris::scratch::stream::ReadCursor::new(
        b"POST /command HTTP/1.1\r\nContent-Length: 2\r\n\r\n[]",
    );
    assert_eq!(read_request(&mut valid, a).unwrap().body.as_slice(), b"[]");
}
