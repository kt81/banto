//! Just enough HTTP/1.1 for a model endpoint stand-in, over `std::net`.
//!
//! No HTTP crate: a dev-dependency lands in `Cargo.lock` and `audit.yml`, and
//! the two clients (Claude's fetch, Codex's reqwest) send plain JSON POSTs.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// How long an idle connection waits before it looks at the stop flag again.
const IDLE_POLL: Duration = Duration::from_millis(200);
/// A request that has started must finish arriving within this.
const BODY_TIMEOUT: Duration = Duration::from_secs(30);
/// Far above any request an agent sends (the largest measured is 70 KB); a
/// bound so a broken client cannot make the test process allocate without end.
const MAX_BODY: usize = 64 * 1024 * 1024;

pub struct HttpRequest {
    pub method: String,
    /// The request target as sent: a path with its query, or `host:port`
    /// for a `CONNECT`.
    pub target: String,
    headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl HttpRequest {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    pub fn path(&self) -> &str {
        self.target.split('?').next().unwrap_or("")
    }

    /// What follows the `?` of the target, or nothing.
    pub fn query(&self) -> &str {
        self.target.split_once('?').map_or("", |(_, query)| query)
    }

    pub fn wants_close(&self) -> bool {
        self.header("connection")
            .is_some_and(|v| v.eq_ignore_ascii_case("close"))
    }
}

/// Reads the next request from a connection. `Ok(None)` is a clean close, or
/// the stop flag being raised while the connection sat idle.
pub fn read_request(
    reader: &mut BufReader<TcpStream>,
    stop: &AtomicBool,
) -> io::Result<Option<HttpRequest>> {
    reader.get_ref().set_read_timeout(Some(IDLE_POLL))?;
    loop {
        if stop.load(Ordering::SeqCst) {
            return Ok(None);
        }
        match reader.fill_buf() {
            Ok([]) => return Ok(None),
            Ok(_) => break,
            Err(e) if is_timeout(&e) => continue,
            Err(e) => return Err(e),
        }
    }
    // Once a request has started, a blocking read bounded by BODY_TIMEOUT is
    // simpler than resuming a half-read line after every poll timeout.
    reader.get_ref().set_read_timeout(Some(BODY_TIMEOUT))?;

    let mut line = String::new();
    reader.read_line(&mut line)?;
    let mut parts = line.split_whitespace();
    let (Some(method), Some(target)) = (parts.next(), parts.next()) else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "malformed request line",
        ));
    };
    let (method, target) = (method.to_string(), target.to_string());

    let mut headers = Vec::new();
    loop {
        let mut h = String::new();
        if reader.read_line(&mut h)? == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        let h = h.trim_end_matches(['\r', '\n']);
        if h.is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            headers.push((k.trim().to_string(), v.trim().to_string()));
        }
    }
    let mut req = HttpRequest {
        method,
        target,
        headers,
        body: Vec::new(),
    };

    if req
        .header("expect")
        .is_some_and(|v| v.eq_ignore_ascii_case("100-continue"))
    {
        reader
            .get_mut()
            .write_all(b"HTTP/1.1 100 Continue\r\n\r\n")?;
    }
    if req
        .header("transfer-encoding")
        .is_some_and(|v| v.to_ascii_lowercase().contains("chunked"))
    {
        req.body = read_chunked(reader)?;
    } else if let Some(len) = req.header("content-length").and_then(|v| v.parse().ok()) {
        req.body = read_exact_bounded(reader, len)?;
    }
    Ok(Some(req))
}

fn read_exact_bounded(reader: &mut impl Read, len: usize) -> io::Result<Vec<u8>> {
    if len > MAX_BODY {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "body too large"));
    }
    let mut body = vec![0; len];
    reader.read_exact(&mut body)?;
    Ok(body)
}

fn read_chunked(reader: &mut BufReader<TcpStream>) -> io::Result<Vec<u8>> {
    let mut body = Vec::new();
    loop {
        let mut size_line = String::new();
        reader.read_line(&mut size_line)?;
        let size_text = size_line.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(size_text, 16)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "bad chunk size"))?;
        if size == 0 {
            // Trailers, if any, up to the blank line.
            loop {
                let mut t = String::new();
                if reader.read_line(&mut t)? == 0 || t.trim_end_matches(['\r', '\n']).is_empty() {
                    return Ok(body);
                }
            }
        }
        if body.len() + size > MAX_BODY {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "body too large"));
        }
        let start = body.len();
        body.resize(start + size, 0);
        reader.read_exact(&mut body[start..])?;
        let mut crlf = [0; 2];
        reader.read_exact(&mut crlf)?;
    }
}

fn is_timeout(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
    )
}

/// One whole response. `Content-Length`, never chunked: the clients read an
/// SSE body to its end the same either way, and a length is one fewer thing
/// to get wrong by hand.
pub fn write_response(
    stream: &mut TcpStream,
    status: u16,
    content_type: &str,
    extra_headers: &[(&str, &str)],
    body: &[u8],
    close: bool,
) -> io::Result<()> {
    let reason = match status {
        200 => "OK",
        404 => "Not Found",
        502 => "Bad Gateway",
        _ => "Status",
    };
    let mut head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\n",
        body.len()
    );
    for (k, v) in extra_headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    if close {
        head.push_str("Connection: close\r\n");
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}

/// Ends a connection the polite way: send FIN, then drain what the peer still
/// sends until it closes too.
///
/// Dropping the socket instead made a client that read the response to its end
/// fail with `ConnectionReset` on Windows, about half the runs of this
/// module's own tests while the real-agent tests ran in the same process, and
/// none of the runs once this was in place (23 passed, 10 runs of 10). The
/// cause is an inference: a close with bytes still unread in the receive queue
/// is answered with a reset, and a reset discards what the peer has not read.
/// Socket handle inheritance by the spawned agents was checked and ruled out
/// (the inherit flag was already clear on every socket).
pub fn close_gracefully(stream: &TcpStream) {
    let _ = stream.shutdown(Shutdown::Write);
    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
    let mut sink = [0u8; 1024];
    let mut reader = stream;
    // Bounded: a peer that never closes costs this much and no more.
    for _ in 0..64 {
        match reader.read(&mut sink) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
    }
}
