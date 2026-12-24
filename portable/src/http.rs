use crate::{
    jobs::{CaptureRequest, Jobs},
    random_token,
};
use serde_json::json;
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};
const HTML: &[u8] = include_bytes!("../ui/index.html");
const SCRIPT: &[u8] = include_bytes!("../ui/app.js");
const STYLE: &[u8] = include_bytes!("../ui/styles.css");
const CHARTS: &[u8] = include_bytes!("../ui/charts.js");
const CHART_STYLE: &[u8] = include_bytes!("../ui/charts.css");
const SAMPLE: &[u8] = include_bytes!("../../bridge/synthetic-step.csv");
const MAX_HEADER: usize = 16384;
const MAX_CONNECTIONS: usize = 24;
const REQUEST_DEADLINE: Duration = Duration::from_secs(10);
type Error = (u16, String);
struct Req {
    method: String,
    path: String,
    host: String,
    origin: Option<String>,
    token: Option<String>,
    fetch_site: Option<String>,
    length: usize,
    body: Vec<u8>,
}
impl Req {
    fn new(head: &[u8]) -> Result<Self, Error> {
        let head = std::str::from_utf8(head).map_err(|_| (400, "Invalid HTTP headers".into()))?;
        if !head.is_ascii() {
            return Err((400, "Invalid HTTP headers".into()));
        }
        let mut lines = head.split("\r\n");
        let first = lines.next().unwrap_or("");
        let parts: Vec<_> = first.split(' ').collect();
        if parts.len() != 3
            || parts[2] != "HTTP/1.1"
            || !matches!(parts[0], "GET" | "POST")
            || !parts[1].starts_with('/')
            || parts[1].len() > 128
        {
            return Err((400, "Unsupported HTTP request".into()));
        }
        let mut r = Self {
            method: parts[0].into(),
            path: parts[1].into(),
            host: String::new(),
            origin: None,
            token: None,
            fetch_site: None,
            length: 0,
            body: Vec::new(),
        };
        let mut len_seen = false;
        let mut host_seen = false;
        for line in lines {
            let (key, val) = line.split_once(':').ok_or((400, "Invalid header".into()))?;
            if key.is_empty()
                || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                || val.bytes().any(|b| b < 32 && b != 9 || b == 127)
            {
                return Err((400, "Invalid header characters".into()));
            }
            let v = val.trim();
            let duplicate = match key.to_ascii_lowercase().as_str() {
                "host" => {
                    let d = host_seen;
                    host_seen = true;
                    r.host = v.into();
                    d
                }
                "origin" => r.origin.replace(v.into()).is_some(),
                "x-plustune-token" => r.token.replace(v.into()).is_some(),
                "sec-fetch-site" => r.fetch_site.replace(v.into()).is_some(),
                "content-length" => {
                    if !v.bytes().all(|b| b.is_ascii_digit()) {
                        return Err((400, "Invalid content length".into()));
                    }
                    r.length = v
                        .parse()
                        .map_err(|_| (400, "Invalid content length".into()))?;
                    let d = len_seen;
                    len_seen = true;
                    d
                }
                "transfer-encoding" | "expect" | "upgrade" => {
                    return Err((400, "Unsupported HTTP framing".into()))
                }
                _ => false,
            };
            if duplicate {
                return Err((400, "Duplicate request header".into()));
            }
        }
        if r.host.is_empty() || (r.method == "GET" && r.length != 0) {
            return Err((400, "Malformed request".into()));
        }
        Ok(r)
    }
}
pub struct Server {
    listener: TcpListener,
    host: String,
    origin: String,
    token: String,
    stop: AtomicBool,
    inflight: AtomicUsize,
    pub jobs: Arc<Jobs>,
}
impl Server {
    pub fn new() -> Result<Arc<Self>, String> {
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .map_err(|e| format!("Could not bind local workbench: {e}"))?;
        let host = listener
            .local_addr()
            .map_err(|e| e.to_string())?
            .to_string();
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        Ok(Arc::new(Self {
            listener,
            origin: format!("http://{host}"),
            host,
            token: random_token()?,
            stop: AtomicBool::new(false),
            inflight: AtomicUsize::new(0),
            jobs: Jobs::new(),
        }))
    }
    pub fn url(&self) -> String {
        format!("{}/#{}", self.origin, self.token)
    }
    fn authorize(&self, r: &Req) -> Result<(), Error> {
        if r.host != self.host
            || r.origin.as_ref().is_some_and(|o| o != &self.origin)
            || r.fetch_site
                .as_deref()
                .is_some_and(|s| s != "same-origin" && s != "none")
        {
            return Err((403, "Only this local workbench origin is allowed.".into()));
        }
        if r.path.starts_with("/api/")
            && !r.token.as_ref().is_some_and(|s| same_token(s, &self.token))
        {
            return Err((
                403,
                "Invalid local session token. Launch PlusTune again.".into(),
            ));
        }
        if self.stop.load(Ordering::Acquire) {
            return Err((503, "PlusTune is closing.".into()));
        }
        Ok(())
    }
    pub fn run(self: &Arc<Self>) -> Result<(), String> {
        while !self.stop.load(Ordering::Acquire) && !crate::interrupted() {
            match self.listener.accept() {
                Ok((stream, addr)) => {
                    if !addr.ip().is_loopback() {
                        drop(stream);
                        continue;
                    }
                    if self.inflight.fetch_add(1, Ordering::AcqRel) >= MAX_CONNECTIONS {
                        self.inflight.fetch_sub(1, Ordering::AcqRel);
                        // Do not let saturating clients block the listener.
                        let _ = stream.set_nonblocking(true);
                        let _ = send_error(&mut &stream, 503, "Local workbench busy.");
                        continue;
                    }
                    let s = Arc::clone(self);
                    let counter = Arc::clone(self);
                    if thread::Builder::new()
                        .name("local-http".into())
                        .spawn(move || {
                            struct Slot(Arc<Server>);
                            impl Drop for Slot {
                                fn drop(&mut self) {
                                    self.0.inflight.fetch_sub(1, Ordering::AcqRel);
                                }
                            }
                            let _slot = Slot(counter);
                            s.handle(stream);
                        })
                        .is_err()
                    {
                        self.inflight.fetch_sub(1, Ordering::AcqRel);
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(10))
                }
                Err(e) => return Err(e.to_string()),
            }
        }
        self.stop.store(true, Ordering::Release);
        self.jobs.cancel_all();
        let end = Instant::now() + Duration::from_secs(12);
        while (self.jobs.busy() || self.inflight.load(Ordering::Acquire) > 0)
            && Instant::now() < end
        {
            self.jobs.cancel_all();
            thread::sleep(Duration::from_millis(25));
        }
        Ok(())
    }
    fn handle(&self, mut s: TcpStream) {
        // Accepted sockets can inherit O_NONBLOCK on platforms such as Darwin.
        // Set blocking explicitly before attaching finite read/write timeouts.
        if s.set_nonblocking(false).is_err() {
            return;
        }
        let _ = s.set_read_timeout(Some(Duration::from_millis(1500)));
        let _ = s.set_write_timeout(Some(Duration::from_secs(10)));
        match self.read_request(&mut s) {
            Ok(r) => self.dispatch(&mut s, r),
            Err((n, msg)) => {
                let _ = send_error(&mut &s, n, &msg);
            }
        }
    }
    fn read_request(&self, s: &mut TcpStream) -> Result<Req, Error> {
        let deadline = Instant::now() + REQUEST_DEADLINE;
        let mut bytes = Vec::with_capacity(4096);
        let mut buf = [0u8; 4096];
        let end = loop {
            if let Some(n) = bytes.windows(4).position(|x| x == b"\r\n\r\n") {
                if n > MAX_HEADER {
                    return Err((413, "HTTP header too large.".into()));
                }
                break n;
            }
            if bytes.len() > MAX_HEADER {
                return Err((413, "HTTP header too large.".into()));
            }
            let n = read(s, &mut buf, deadline)?;
            bytes.extend_from_slice(&buf[..n]);
        };
        let mut r = Req::new(&bytes[..end])?;
        self.authorize(&r)?;
        let maximum = match (r.method.as_str(), r.path.as_str()) {
            ("POST", "/api/tune") => 64 * 1024,
            ("POST", "/api/identify") => 4 * 1024 * 1024,
            ("POST", "/api/capture/start") => 8192,
            ("POST", "/api/capture/stop" | "/api/cancel" | "/api/shutdown") => 1024,
            _ => 0,
        };
        if r.length > maximum {
            return Err((413, "Request body exceeds route limit.".into()));
        }
        if bytes.len() - end - 4 > r.length {
            return Err((400, "Unexpected extra request data.".into()));
        }
        r.body.extend_from_slice(&bytes[end + 4..]);
        while r.body.len() < r.length {
            let limit = (r.length - r.body.len()).min(buf.len());
            let n = read(s, &mut buf[..limit], deadline)?;
            r.body.extend_from_slice(&buf[..n]);
        }
        Ok(r)
    }
    fn dispatch(&self, s: &mut TcpStream, r: Req) {
        let asset = match (r.method.as_str(), r.path.as_str()) {
            ("GET", "/") | ("GET", "/index.html") => Some(("text/html; charset=utf-8", HTML)),
            ("GET", "/app.js") => Some(("application/javascript; charset=utf-8", SCRIPT)),
            ("GET", "/styles.css") => Some(("text/css; charset=utf-8", STYLE)),
            ("GET", "/charts.js") => Some(("application/javascript; charset=utf-8", CHARTS)),
            ("GET", "/charts.css") => Some(("text/css; charset=utf-8", CHART_STYLE)),
            ("GET", "/sample-step.csv") => Some(("text/csv; charset=utf-8", SAMPLE)),
            _ => None,
        };
        if let Some((content, bytes)) = asset {
            let _ = write_response(&mut &*s, 200, content, bytes);
            return;
        }
        let result: Result<Vec<u8>, Error> = match (r.method.as_str(), r.path.as_str()) {
            ("POST", "/api/tune") => self.jobs.compute(false, &r.body).map_err(|e| (422, e)),
            ("POST", "/api/identify") => self.jobs.compute(true, &r.body).map_err(|e| (422, e)),
            ("POST", "/api/cancel") => {
                self.jobs.cancel(false);
                ok()
            }
            ("POST", "/api/capture/start") => serde_json::from_slice::<CaptureRequest>(&r.body)
                .map_err(|e| (400, e.to_string()))
                .and_then(|req| self.jobs.capture_start(req).map_err(|e| (422, e)))
                .and_then(|_| ok()),
            ("GET", "/api/capture/status") => {
                serde_json::to_vec(&self.jobs.capture_status()).map_err(|e| (500, e.to_string()))
            }
            ("POST", "/api/capture/stop") => {
                self.jobs.cancel(true);
                ok()
            }
            ("POST", "/api/shutdown") => {
                self.jobs.cancel_all();
                self.stop.store(true, Ordering::Release);
                ok()
            }
            _ => Err((404, "No such local workbench route.".into())),
        };
        match result {
            Ok(body) => {
                let _ = write_response(&mut &*s, 200, "application/json; charset=utf-8", &body);
            }
            Err((n, m)) => {
                let _ = send_error(&mut &*s, n, &m);
            }
        }
    }
}
fn same_token(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.bytes().zip(b.bytes()).fold(0u8, |v, (x, y)| v | (x ^ y)) == 0
}
fn read(s: &mut TcpStream, b: &mut [u8], deadline: Instant) -> Result<usize, Error> {
    loop {
        if Instant::now() >= deadline {
            return Err((408, "Request timed out.".into()));
        }
        match s.read(b) {
            Ok(0) => return Err((400, "Connection closed during request.".into())),
            Ok(n) => return Ok(n),
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock
                        | std::io::ErrorKind::TimedOut
                        | std::io::ErrorKind::Interrupted
                ) =>
            {
                continue
            }
            Err(_) => return Err((400, "Could not receive request.".into())),
        }
    }
}
fn ok() -> Result<Vec<u8>, Error> {
    Ok(b"{\"ok\":true}".to_vec())
}
fn send_error(w: &mut impl Write, n: u16, msg: &str) -> std::io::Result<()> {
    let b = serde_json::to_vec(&json!({"error":msg})).unwrap_or_default();
    write_response(w, n, "application/json; charset=utf-8", &b)
}
fn write_response(w: &mut impl Write, n: u16, kind: &str, b: &[u8]) -> std::io::Result<()> {
    let status = match n {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        408 => "Request Timeout",
        413 => "Content Too Large",
        422 => "Unprocessable Content",
        500 => "Internal Server Error",
        503 => "Service Unavailable",
        _ => "Error",
    };
    write!(w,"HTTP/1.1 {n} {status}\r\nConnection: close\r\nContent-Length: {}\r\nContent-Type: {kind}\r\nCache-Control: no-store\r\nPragma: no-cache\r\nReferrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nCross-Origin-Resource-Policy: same-origin\r\nCross-Origin-Opener-Policy: same-origin\r\nContent-Security-Policy: default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; connect-src 'self'; img-src 'self' data:; font-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'\r\n\r\n",b.len())?;
    w.write_all(b)?;
    w.flush()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_smuggling() {
        for line in [
            "Transfer-Encoding: chunked",
            "Host: x",
            "Content-Length: 1\r\nContent-Length: 2",
            "Expect: 100-continue",
        ] {
            let message = format!("POST /api/tune HTTP/1.1\r\nHost: 127.0.0.1:1234\r\n{line}");
            assert!(Req::new(message.as_bytes()).is_err());
        }
    }
    #[test]
    fn rejects_cross_origin_or_missing_token() {
        let s = Server::new().unwrap();
        for (host, origin, token) in [
            (s.host.as_str(), s.origin.as_str(), ""),
            ("evil.test", s.origin.as_str(), s.token.as_str()),
            (s.host.as_str(), "https://evil.test", s.token.as_str()),
        ] {
            let message=format!("POST /api/tune HTTP/1.1\r\nHost: {host}\r\nOrigin: {origin}\r\nX-PlusTune-Token: {token}");
            assert_eq!(
                s.authorize(&Req::new(message.as_bytes()).unwrap())
                    .unwrap_err()
                    .0,
                403
            );
        }
    }
}
