//! Cloudflare Tunnel, built into the app.
//!
//! Uses [libcfd](https://github.com/apersomany/libcfd) (Apache-2.0), a Rust
//! port of the connector part of Cloudflare's `cloudflared`: registration
//! with the owner's tunnel token, reconnection, and the HTTP/2 edge
//! transport over TCP port 7844 (libcfd's QUIC transport needs ring, which
//! is C/assembly, so it's left out; see vendor/libcfd). No `cloudflared` program is
//! downloaded or run.
//!
//! Each visitor request is forwarded to the local web dashboard server
//! (`127.0.0.1:<port>`). libcfd reports its progress as `tracing` events; a
//! subscriber on the tunnel's own thread turns them into [`Status`].

use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use futures::AsyncReadExt as _;

const MAX_BODY: usize = 16 << 20;

// ------------------------------------------------------------------ token

/// People often paste the whole install command; keep just the token.
pub fn clean_token(token: &str) -> String {
    let t = token.trim();
    t.rsplit(char::is_whitespace).next().unwrap_or(t).trim().to_string()
}

fn parse_token(token: &str) -> Result<libcfd::NamedTunnel> {
    libcfd::NamedTunnel::from_token(&clean_token(token)).map_err(|_| anyhow!("That doesn't look like a Cloudflare Tunnel token"))
}

pub fn token_looks_valid(token: &str) -> bool {
    !token.trim().is_empty() && parse_token(token).is_ok()
}

// ------------------------------------------------------------------ status

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Off,
    Connecting,
    /// Connected; the Cloudflare location we're attached to (e.g. "CGK").
    Online(Vec<String>),
    Error(String),
}

#[derive(Default)]
struct Shared {
    running: bool,
    /// Location of the live connection, if registered.
    online: Option<String>,
    last_error: Option<String>,
    fatal: Option<String>,
}

impl Shared {
    fn status(&self) -> Status {
        if !self.running {
            return match &self.fatal {
                Some(e) => Status::Error(e.clone()),
                None => Status::Off,
            };
        }
        match (&self.online, &self.last_error) {
            (Some(loc), _) => Status::Online(vec![loc.clone()]),
            (None, Some(e)) => Status::Error(e.clone()),
            (None, None) => Status::Connecting,
        }
    }
}

fn friendly(err: &str) -> String {
    let lc = err.to_lowercase();
    if lc.contains("unauthorized") || lc.contains("authenticat") || lc.contains("invalid tunnel") || lc.contains("not found") || lc.contains("permanent") {
        format!("Cloudflare rejected the tunnel token ({err})")
    } else if lc.contains("discovery") || lc.contains("dns") || lc.contains("resolve") {
        format!("Can't reach Cloudflare. Check the internet connection. ({err})")
    } else if lc.contains("timed out") || lc.contains("refused") || lc.contains("unreachable") {
        format!("Can't connect to Cloudflare on port 7844. A firewall may be blocking it. ({err})")
    } else {
        format!("Cloudflare: {err}")
    }
}

/// Turns libcfd's log events into tunnel status.
struct StatusLayer(Arc<Mutex<Shared>>);

#[derive(Default)]
struct Fields {
    message: String,
    location: Option<String>,
}

impl tracing::field::Visit for Fields {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        match field.name() {
            "message" => self.message = format!("{value:?}"),
            "location" => self.location = Some(format!("{value:?}").trim_matches('"').to_string()),
            _ => {}
        }
    }
    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        match field.name() {
            "message" => self.message = value.to_string(),
            "location" => self.location = Some(value.to_string()),
            _ => {}
        }
    }
}

impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for StatusLayer {
    fn on_event(&self, event: &tracing::Event<'_>, _: tracing_subscriber::layer::Context<'_, S>) {
        if !event.metadata().target().starts_with("libcfd") {
            return;
        }
        let mut f = Fields::default();
        event.record(&mut f);
        let mut sh = self.0.lock().unwrap();
        if f.message.starts_with("registered with the edge") {
            sh.online = Some(f.location.unwrap_or_else(|| "Cloudflare".into()).to_uppercase());
            sh.last_error = None;
        } else if let Some(e) = f.message.strip_prefix("edge connection failed: ").or_else(|| f.message.strip_prefix("edge discovery failed, retrying: ")) {
            sh.online = None;
            sh.last_error = Some(friendly(e));
        }
    }
}

// ------------------------------------------------------------------ tunnel

pub struct Tunnel {
    shared: Arc<Mutex<Shared>>,
    stop: Option<tokio::sync::watch::Sender<bool>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Default for Tunnel {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for Tunnel {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Tunnel {
    pub fn new() -> Self {
        Tunnel { shared: Default::default(), stop: None, thread: None }
    }

    pub fn status(&self) -> Status {
        self.shared.lock().unwrap().status()
    }

    pub fn is_running(&self) -> bool {
        self.stop.is_some()
    }

    /// Disconnect (unregisters from Cloudflare first).
    pub fn stop(&mut self) {
        if let Some(s) = self.stop.take() {
            let _ = s.send(true);
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        let mut sh = self.shared.lock().unwrap();
        sh.running = false;
        sh.online = None;
    }

    /// Connect to Cloudflare and forward visitors to `127.0.0.1:local_port`.
    /// Returns at once; progress shows in [`Tunnel::status`].
    pub fn start(&mut self, token: &str, local_port: u16) -> Result<()> {
        self.stop();
        crate::tls::init();
        let tunnel = parse_token(token)?;
        *self.shared.lock().unwrap() = Shared { running: true, ..Default::default() };
        let (tx, mut rx) = tokio::sync::watch::channel(false);
        let shared = self.shared.clone();
        let thread = std::thread::Builder::new().name("cf-tunnel".into()).spawn(move || {
            use tracing_subscriber::layer::SubscriberExt as _;
            let _log = tracing::subscriber::set_default(tracing_subscriber::registry().with(StatusLayer(shared.clone())));
            let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                Ok(rt) => rt,
                Err(e) => {
                    let mut sh = shared.lock().unwrap();
                    sh.fatal = Some(e.to_string());
                    sh.running = false;
                    return;
                }
            };
            let result = rt.block_on(async move {
                let connector = libcfd::EdgeConnector::new(libcfd::EdgeOptions {
                    connect_timeout: Duration::from_secs(10),
                    grace_period: Duration::from_secs(3),
                    ..libcfd::EdgeOptions::default()
                });
                let shutdown = async move {
                    let _ = rx.wait_for(|stop| *stop).await;
                };
                connector.run(libcfd::Tunnel::named(tunnel), libcfd::Origin::http(Forward { port: local_port }), shutdown).await
            });
            let mut sh = shared.lock().unwrap();
            if let Err(e) = result {
                sh.fatal = Some(friendly(&e.to_string()));
            }
            sh.running = false;
            sh.online = None;
        })?;
        self.stop = Some(tx);
        self.thread = Some(thread);
        Ok(())
    }
}

// ------------------------------------------------------------------ forwarding to the local dashboard

struct Forward {
    port: u16,
}

impl libcfd::HttpOrigin for Forward {
    fn handle(&self, request: libcfd::Request, respond: libcfd::HttpResponder) {
        let port = self.port;
        tokio::spawn(async move {
            let response = match proxy(port, request).await {
                Ok(r) => r,
                Err(_) => libcfd::Response::new(http::StatusCode::BAD_GATEWAY, http::HeaderMap::new(), libcfd::Body::from_bytes(b"POS not responding".to_vec())),
            };
            respond.send(response);
        });
    }
}

async fn proxy(port: u16, mut request: libcfd::Request) -> Result<libcfd::Response> {
    let mut body = vec![];
    (&mut request.body).take(MAX_BODY as u64 + 1).read_to_end(&mut body).await?;
    if body.len() > MAX_BODY {
        bail!("request too large");
    }
    let raw = build_local_request(&request.method, &request.uri, &request.headers, &body);
    let local = parse_local_response(&send_local(port, &raw).await?)?;
    let mut headers = http::HeaderMap::new();
    for (k, v) in &local.headers {
        if let (Ok(k), Ok(v)) = (http::HeaderName::from_bytes(k.as_bytes()), http::HeaderValue::from_str(v)) {
            headers.append(k, v);
        }
    }
    let status = http::StatusCode::from_u16(local.status).unwrap_or(http::StatusCode::BAD_GATEWAY);
    Ok(libcfd::Response::new(status, headers, libcfd::Body::from_bytes(local.body)))
}

async fn send_local(port: u16, raw: &[u8]) -> Result<Vec<u8>> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut s = tokio::time::timeout(Duration::from_secs(5), tokio::net::TcpStream::connect(("127.0.0.1", port)))
        .await
        .context("dashboard not responding")??;
    s.write_all(raw).await?;
    let mut out = vec![];
    tokio::time::timeout(Duration::from_secs(60), (&mut s).take(64 << 20).read_to_end(&mut out))
        .await
        .context("dashboard timed out")??;
    Ok(out)
}

struct LocalResponse {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

fn hop_by_hop(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "connection" | "keep-alive" | "proxy-connection" | "transfer-encoding" | "te" | "trailer" | "upgrade" | "content-length" | "host"
    )
}

fn build_local_request(method: &http::Method, uri: &http::Uri, headers: &http::HeaderMap, body: &[u8]) -> Vec<u8> {
    let path = uri.path_and_query().map(|p| p.as_str()).filter(|p| p.starts_with('/')).unwrap_or("/");
    let host = uri
        .authority()
        .map(|a| a.to_string())
        .or_else(|| headers.get(http::header::HOST).and_then(|h| h.to_str().ok()).map(String::from))
        .unwrap_or_else(|| "localhost".into());
    let mut out = format!("{method} {path} HTTP/1.1\r\nHost: {host}\r\n");
    for (k, v) in headers {
        let Ok(v) = v.to_str() else { continue };
        if hop_by_hop(k.as_str()) || k.as_str().eq_ignore_ascii_case("x-forwarded-proto") || v.contains(['\r', '\n']) {
            continue;
        }
        out.push_str(&format!("{}: {v}\r\n", k.as_str()));
    }
    // Everything through the tunnel arrived over HTTPS at Cloudflare.
    out.push_str("X-Forwarded-Proto: https\r\n");
    out.push_str(&format!("Content-Length: {}\r\nConnection: close\r\n\r\n", body.len()));
    let mut bytes = out.into_bytes();
    bytes.extend_from_slice(body);
    bytes
}

fn dechunk(mut data: &[u8]) -> Result<Vec<u8>> {
    let mut out = vec![];
    loop {
        let line_end = data.windows(2).position(|w| w == b"\r\n").context("bad chunk")?;
        let size_str = std::str::from_utf8(&data[..line_end])?.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(size_str, 16)?;
        data = &data[line_end + 2..];
        if size == 0 {
            return Ok(out);
        }
        if data.len() < size + 2 {
            bail!("truncated chunk");
        }
        out.extend_from_slice(&data[..size]);
        data = &data[size + 2..];
    }
}

fn parse_local_response(raw: &[u8]) -> Result<LocalResponse> {
    let mut headers = [httparse::EMPTY_HEADER; 64];
    let mut resp = httparse::Response::new(&mut headers);
    let httparse::Status::Complete(head_len) = resp.parse(raw)? else { bail!("incomplete response from dashboard") };
    let status = resp.code.unwrap_or(502);
    let mut chunked = false;
    let mut length = None;
    let mut out_headers = vec![];
    for h in resp.headers.iter() {
        let v = String::from_utf8_lossy(h.value).to_string();
        if h.name.eq_ignore_ascii_case("transfer-encoding") && v.to_ascii_lowercase().contains("chunked") {
            chunked = true;
        }
        if h.name.eq_ignore_ascii_case("content-length") {
            length = v.trim().parse::<usize>().ok();
        }
        if !hop_by_hop(h.name) {
            out_headers.push((h.name.to_string(), v));
        }
    }
    let rest = &raw[head_len..];
    let body = if chunked {
        dechunk(rest)?
    } else if let Some(n) = length {
        rest[..n.min(rest.len())].to_vec()
    } else {
        rest.to_vec()
    };
    out_headers.push(("Content-Length".into(), body.len().to_string()));
    Ok(LocalResponse { status, headers: out_headers, body })
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine as _;

    fn sample_token() -> String {
        let json = r#"{"a":"0123456789abcdef0123456789abcdef","t":"12345678-1234-1234-1234-1234567890ab","s":"c2VjcmV0LXNlY3JldC1zZWNyZXQtc2VjcmV0LXNlY3JldA=="}"#;
        base64::engine::general_purpose::STANDARD.encode(json)
    }

    #[test]
    fn tokens() {
        let tok = sample_token();
        assert!(token_looks_valid(&tok));
        assert!(token_looks_valid(&format!("sudo cloudflared service install {tok}")));
        assert!(!token_looks_valid("hello"));
        assert!(!token_looks_valid(""));
    }

    #[test]
    fn requests_and_responses() {
        let mut h = http::HeaderMap::new();
        h.insert("cookie", "a=b".parse().unwrap());
        h.insert("connection", "keep-alive".parse().unwrap());
        let uri: http::Uri = "https://pos.example.com/api/login?x=1".parse().unwrap();
        let raw = String::from_utf8(build_local_request(&http::Method::POST, &uri, &h, b"{}")).unwrap();
        assert!(raw.starts_with("POST /api/login?x=1 HTTP/1.1\r\nHost: pos.example.com\r\n"));
        assert!(raw.contains("cookie: a=b\r\n") && raw.contains("X-Forwarded-Proto: https"));
        assert!(!raw.contains("keep-alive"));
        assert!(raw.ends_with("Content-Length: 2\r\nConnection: close\r\n\r\n{}"));

        let r = parse_local_response(b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n").unwrap();
        assert_eq!(r.body, b"hello world");
        assert!(!r.headers.iter().any(|h| h.0.eq_ignore_ascii_case("transfer-encoding")));
        let r = parse_local_response(b"HTTP/1.1 404 Not Found\r\nContent-Length: 3\r\n\r\nabc").unwrap();
        assert_eq!((r.status, r.body.as_slice()), (404, &b"abc"[..]));
    }

    #[test]
    fn status_from_libcfd_events() {
        use tracing_subscriber::layer::SubscriberExt as _;
        let shared = Arc::new(Mutex::new(Shared { running: true, ..Default::default() }));
        let sub = tracing_subscriber::registry().with(StatusLayer(shared.clone()));
        tracing::subscriber::with_default(sub, || {
            assert_eq!(shared.lock().unwrap().status(), Status::Connecting);
            tracing::warn!(target: "libcfd::edge::connector", "edge connection failed: {}", "connection timed out");
            assert!(matches!(shared.lock().unwrap().status(), Status::Error(e) if e.contains("7844")));
            tracing::info!(target: "libcfd::edge::connector::runtime", tunnel_is_remotely_managed = true, location = %"cgk01", "registered with the edge");
            assert_eq!(shared.lock().unwrap().status(), Status::Online(vec!["CGK01".into()]));
            tracing::info!(target: "someone_else", "edge connection failed: ignored");
            assert_eq!(shared.lock().unwrap().status(), Status::Online(vec!["CGK01".into()]));
        });
    }

    /// Live start/stop: with no route to Cloudflare the status must turn into
    /// a readable error, and stop must return promptly. (Uses the network.)
    #[test]
    #[ignore]
    fn live_start_stop() {
        let mut t = Tunnel::new();
        t.start(&sample_token(), 17999).unwrap();
        let mut seen = Status::Connecting;
        for _ in 0..60 {
            std::thread::sleep(Duration::from_millis(500));
            seen = t.status();
            if !matches!(seen, Status::Connecting) {
                break;
            }
        }
        eprintln!("status: {seen:?}");
        let started = std::time::Instant::now();
        t.stop();
        assert!(started.elapsed() < Duration::from_secs(15));
        assert_eq!(t.status(), Status::Off);
    }

    /// The origin handler, end to end against a live local HTTP server.
    #[test]
    fn proxies_to_dashboard() {
        let srv = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let port = srv.server_addr().to_ip().unwrap().port();
        std::thread::spawn(move || {
            let mut rq = srv.recv().unwrap();
            let mut body = String::new();
            rq.as_reader().read_to_string(&mut body).unwrap();
            let proto = rq.headers().iter().find(|h| h.field.equiv("X-Forwarded-Proto")).map(|h| h.value.to_string());
            let reply = format!("{} {} {} {:?}", rq.method(), rq.url(), body, proto);
            let resp = tiny_http::Response::from_string(reply).with_header(tiny_http::Header::from_bytes("Set-Cookie", "s=1; HttpOnly").unwrap());
            rq.respond(resp).unwrap();
        });
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async move {
            let req = libcfd::Request::new(
                http::Method::PUT,
                "https://pos.example.com/api/items/3".parse().unwrap(),
                http::HeaderMap::new(),
                libcfd::Body::from_bytes(b"body".to_vec()),
            );
            let mut resp = proxy(port, req).await.unwrap();
            assert_eq!(resp.status, http::StatusCode::OK);
            assert_eq!(resp.headers["set-cookie"], "s=1; HttpOnly");
            let body = resp.body.collect().await.unwrap();
            assert_eq!(String::from_utf8(body).unwrap(), "PUT /api/items/3 body Some(\"https\")");
        });
    }
}
