//! Cloudflare Tunnel connector, written in Rust.
//!
//! Speaks the same protocol as Cloudflare's `cloudflared`, so no extra program
//! is downloaded or run: the POS dials Cloudflare's edge over QUIC, registers
//! with the owner's tunnel token (Cap'n Proto RPC on the first stream), and then
//! answers each visitor request the edge sends on a new stream by forwarding it
//! to the local web dashboard.
//!
//! Protocol notes (from cloudflared's source):
//! * Edge: `region1.v2.argotunnel.com` / `region2…` port 7844, TLS SNI
//!   `quic.cftunnel.com`, ALPN `argotunnel`, certificates from Cloudflare's
//!   origin CA.
//! * The first stream we open is the control stream: plain Cap'n Proto RPC,
//!   bootstrap = `RegistrationServer`, we call `registerConnection`.
//! * Streams the edge opens start with a 6-byte signature: data streams are then
//!   `"01"` + a `ConnectRequest` message + the request body; we reply with the
//!   signature, `"01"`, a `ConnectResponse` and the response body. RPC streams
//!   carry `CloudflaredServer` calls (remote config updates).

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use base64::Engine as _;
use capnp_rpc::{RpcSystem, rpc_twoparty_capnp, twoparty};
use futures::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio_util::compat::{TokioAsyncReadCompatExt, TokioAsyncWriteCompatExt};

use crate::quic_metadata_protocol_capnp as qmp;
use crate::tunnelrpc_capnp as rpc;

const EDGE_SNI: &str = "quic.cftunnel.com";
const ALPN: &[u8] = b"argotunnel";
const DATA_SIG: [u8; 6] = [0x0A, 0x36, 0xCD, 0x12, 0xA1, 0x3E];
const RPC_SIG: [u8; 6] = [0x52, 0xBB, 0x82, 0x5C, 0xDB, 0x65];
const VERSION_01: &[u8; 2] = b"01";
/// Two connections (to both edge regions), like cloudflared's HA setup.
const CONNECTIONS: u8 = 2;
const MAX_BODY: usize = 16 << 20;

include!("cfgen/edge_roots.rs");

// ------------------------------------------------------------------ token

/// What's inside a tunnel token (base64 JSON from the Cloudflare dashboard).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub account_tag: String,
    pub secret: Vec<u8>,
    pub tunnel_id: [u8; 16],
}

/// People often paste the whole install command; keep just the token.
pub fn clean_token(token: &str) -> String {
    let t = token.trim();
    t.rsplit(char::is_whitespace).next().unwrap_or(t).trim().to_string()
}

fn parse_uuid(s: &str) -> Option<[u8; 16]> {
    let hex: String = s.chars().filter(|c| *c != '-').collect();
    if hex.len() != 32 {
        return None;
    }
    let mut out = [0u8; 16];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

pub fn parse_token(token: &str) -> Result<Token> {
    use base64::engine::general_purpose::{STANDARD, URL_SAFE};
    let t = clean_token(token);
    let t = t.trim_end_matches('=');
    let raw = base64::engine::general_purpose::STANDARD_NO_PAD
        .decode(t)
        .or_else(|_| base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(t))
        .map_err(|_| anyhow!("That doesn't look like a Cloudflare Tunnel token"))?;
    #[derive(serde::Deserialize)]
    struct Raw {
        a: String,
        s: String,
        t: String,
    }
    let r: Raw = serde_json::from_slice(&raw).map_err(|_| anyhow!("That doesn't look like a Cloudflare Tunnel token"))?;
    let secret = STANDARD.decode(&r.s).or_else(|_| URL_SAFE.decode(&r.s)).context("Tunnel token has a bad secret")?;
    let tunnel_id = parse_uuid(&r.t).context("Tunnel token has a bad tunnel ID")?;
    if r.a.is_empty() || secret.is_empty() {
        bail!("Tunnel token is incomplete");
    }
    Ok(Token { account_tag: r.a, secret, tunnel_id })
}

pub fn token_looks_valid(token: &str) -> bool {
    parse_token(token).is_ok()
}

// ------------------------------------------------------------------ status

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Off,
    Connecting,
    /// Connected; the Cloudflare locations we're attached to (e.g. "CGK").
    Online(Vec<String>),
    Error(String),
}

#[derive(Default)]
struct Shared {
    running: bool,
    conns: Vec<Option<String>>,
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
        let up: Vec<String> = self.conns.iter().flatten().cloned().collect();
        if !up.is_empty() {
            Status::Online(up)
        } else if let Some(e) = &self.last_error {
            Status::Error(e.clone())
        } else {
            Status::Connecting
        }
    }
}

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

    /// Disconnect (unregisters from Cloudflare, waits at most ~3 s).
    pub fn stop(&mut self) {
        if let Some(s) = self.stop.take() {
            let _ = s.send(true);
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        let mut sh = self.shared.lock().unwrap();
        sh.running = false;
        sh.conns.clear();
    }

    /// Connect to Cloudflare and forward visitors to `127.0.0.1:local_port`.
    /// Returns at once; progress shows in [`Tunnel::status`].
    pub fn start(&mut self, token: &str, local_port: u16) -> Result<()> {
        self.stop();
        let token = parse_token(token)?;
        {
            let mut sh = self.shared.lock().unwrap();
            *sh = Shared { running: true, conns: vec![None; CONNECTIONS as usize], ..Default::default() };
        }
        let (tx, rx) = tokio::sync::watch::channel(false);
        let shared = self.shared.clone();
        let thread = std::thread::Builder::new().name("cf-tunnel".into()).spawn(move || {
            let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                Ok(rt) => rt,
                Err(e) => {
                    shared.lock().unwrap().fatal = Some(e.to_string());
                    return;
                }
            };
            let local = tokio::task::LocalSet::new();
            local.block_on(&rt, run(token, local_port, shared.clone(), rx));
            shared.lock().unwrap().running = false;
        })?;
        self.stop = Some(tx);
        self.thread = Some(thread);
        Ok(())
    }
}

// ------------------------------------------------------------------ connection loop

fn client_config() -> Result<quinn::ClientConfig> {
    let mut roots = rustls::RootCertStore::empty();
    use rustls_pki_types::pem::PemObject;
    for cert in rustls_pki_types::CertificateDer::pem_slice_iter(CF_EDGE_ROOTS.as_bytes()) {
        roots.add(cert?)?;
    }
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut tls = rustls::ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_root_certificates(roots)
        .with_no_client_auth();
    tls.alpn_protocols = vec![ALPN.to_vec()];
    let crypto = quinn::crypto::rustls::QuicClientConfig::try_from(tls)?;
    let mut cfg = quinn::ClientConfig::new(Arc::new(crypto));
    let mut transport = quinn::TransportConfig::default();
    transport.max_idle_timeout(Some(Duration::from_secs(30).try_into()?));
    transport.keep_alive_interval(Some(Duration::from_secs(5)));
    cfg.transport_config(Arc::new(transport));
    Ok(cfg)
}

async fn run(token: Token, port: u16, shared: Arc<Mutex<Shared>>, stop: tokio::sync::watch::Receiver<bool>) {
    let cfg = match client_config() {
        Ok(c) => c,
        Err(e) => {
            shared.lock().unwrap().fatal = Some(format!("TLS setup failed: {e}"));
            return;
        }
    };
    let client_id: [u8; 16] = {
        let mut b = [0u8; 16];
        let _ = getrandom::fill(&mut b);
        b
    };
    let mut tasks = vec![];
    for idx in 0..CONNECTIONS {
        let (token, shared, stop, cfg) = (token.clone(), shared.clone(), stop.clone(), cfg.clone());
        tasks.push(tokio::task::spawn_local(async move {
            let mut attempts: u8 = 0;
            let mut stop2 = stop.clone();
            loop {
                if *stop.borrow() {
                    break;
                }
                let r = connection(&token, idx, port, &cfg, client_id, attempts, &shared, stop.clone()).await;
                shared.lock().unwrap().conns[idx as usize] = None;
                if *stop.borrow() {
                    break;
                }
                match r {
                    Ok(()) => attempts = 0,
                    Err(Failure::Permanent(e)) => {
                        let mut sh = shared.lock().unwrap();
                        sh.fatal = Some(e);
                        sh.running = false;
                        break;
                    }
                    Err(Failure::Retry(e, after)) => {
                        shared.lock().unwrap().last_error = Some(e);
                        attempts = attempts.saturating_add(1);
                        let backoff = after.unwrap_or(Duration::from_secs((1u64 << attempts.min(5)).min(30)));
                        tokio::select! {
                            _ = tokio::time::sleep(backoff) => {}
                            _ = stop2.changed() => break,
                        }
                    }
                }
            }
        }));
    }
    for t in tasks {
        let _ = t.await;
    }
}

enum Failure {
    Permanent(String),
    Retry(String, Option<Duration>),
}

fn retry(e: impl std::fmt::Display) -> Failure {
    Failure::Retry(e.to_string(), None)
}

#[allow(clippy::too_many_arguments)]
async fn connection(
    token: &Token,
    idx: u8,
    port: u16,
    cfg: &quinn::ClientConfig,
    client_id: [u8; 16],
    attempts: u8,
    shared: &Arc<Mutex<Shared>>,
    mut stop: tokio::sync::watch::Receiver<bool>,
) -> std::result::Result<(), Failure> {
    // 1. Find an edge server.
    let host = format!("region{}.v2.argotunnel.com:7844", idx % 2 + 1);
    let addrs: Vec<SocketAddr> = tokio::net::lookup_host(&host)
        .await
        .map_err(|e| retry(format!("Can't reach Cloudflare (DNS: {e}). Check the internet connection.")))?
        .filter(|a| a.is_ipv4())
        .collect();
    if addrs.is_empty() {
        return Err(retry("Can't reach Cloudflare (no edge address)"));
    }
    let mut endpoint = quinn::Endpoint::client("0.0.0.0:0".parse().unwrap()).map_err(retry)?;
    endpoint.set_default_client_config(cfg.clone());

    // 2. QUIC handshake (try a few addresses).
    let mut conn = None;
    let mut last = String::new();
    for a in addrs.iter().take(4) {
        let Ok(connecting) = endpoint.connect(*a, EDGE_SNI) else { continue };
        match tokio::time::timeout(Duration::from_secs(10), connecting).await {
            Ok(Ok(c)) => {
                conn = Some(c);
                break;
            }
            Ok(Err(e)) => last = e.to_string(),
            Err(_) => last = "timed out".into(),
        }
    }
    let conn = conn.ok_or_else(|| retry(format!("Can't connect to Cloudflare on UDP port 7844 ({last}). A firewall may be blocking it.")))?;

    // 3. Control stream: register this connection.
    let (send, recv) = conn.open_bi().await.map_err(retry)?;
    let network = twoparty::VatNetwork::new(recv.compat(), send.compat_write(), rpc_twoparty_capnp::Side::Client, Default::default());
    let ours: rpc::cloudflared_server::Client = capnp_rpc::new_client(Cloudflared);
    let mut system = RpcSystem::new(Box::new(network), Some(ours.client));
    let server: rpc::registration_server::Client = system.bootstrap(rpc_twoparty_capnp::Side::Server);
    let system = tokio::task::spawn_local(system);

    let location = register(&server, token, idx, client_id, attempts).await?;
    {
        let mut sh = shared.lock().unwrap();
        sh.conns[idx as usize] = Some(location);
        sh.last_error = None;
    }

    // 4. Serve visitor requests until the connection drops or we're stopped.
    let outcome = loop {
        tokio::select! {
            s = conn.accept_bi() => match s {
                Ok((send, recv)) => {
                    tokio::task::spawn_local(async move {
                        let _ = serve_stream(send, recv, port).await;
                    });
                }
                Err(e) => break Err(retry(format!("Lost connection to Cloudflare: {e}"))),
            },
            _ = stop.changed() => {
                let _ = tokio::time::timeout(Duration::from_secs(2), server.unregister_connection_request().send().promise).await;
                break Ok(());
            }
        }
    };
    drop(server);
    system.abort();
    conn.close(0u32.into(), b"bye");
    let _ = tokio::time::timeout(Duration::from_secs(1), endpoint.wait_idle()).await;
    outcome
}

async fn register(
    server: &rpc::registration_server::Client,
    token: &Token,
    idx: u8,
    client_id: [u8; 16],
    attempts: u8,
) -> std::result::Result<String, Failure> {
    let mut req = server.register_connection_request();
    {
        let mut p = req.get();
        {
            let mut auth = p.reborrow().init_auth();
            auth.set_account_tag(token.account_tag.as_str());
            auth.set_tunnel_secret(&token.secret);
        }
        p.set_tunnel_id(&token.tunnel_id);
        p.set_conn_index(idx);
        let mut o = p.init_options();
        {
            let mut c = o.reborrow().init_client();
            c.set_client_id(&client_id);
            c.reborrow().init_features(0);
            c.set_version(concat!("BermudaPOS/", env!("CARGO_PKG_VERSION")));
            c.set_arch(format!("{}_{}", std::env::consts::OS, std::env::consts::ARCH).as_str());
        }
        o.set_replace_existing(false);
        o.set_compression_quality(0);
        o.set_num_previous_attempts(attempts);
    }
    let reply = tokio::time::timeout(Duration::from_secs(20), req.send().promise)
        .await
        .map_err(|_| retry("Cloudflare didn't answer the registration"))?
        .map_err(|e| retry(format!("Registration failed: {e}")))?;
    let result = reply.get().and_then(|r| r.get_result()).map_err(retry)?;
    match result.get_result().which().map_err(|_| retry("Unexpected reply from Cloudflare"))? {
        rpc::connection_response::result::Which::Error(err) => {
            let err = err.map_err(retry)?;
            let cause = err.get_cause().ok().and_then(|c| c.to_string().ok()).unwrap_or_default();
            let lc = cause.to_lowercase();
            let friendly = if lc.contains("unauthorized") || lc.contains("authenticat") || lc.contains("invalid") || lc.contains("not found") {
                format!("Cloudflare rejected the tunnel token ({cause})")
            } else {
                format!("Cloudflare: {cause}")
            };
            if !err.get_should_retry() {
                return Err(Failure::Permanent(friendly));
            }
            let after = err.get_retry_after();
            Err(Failure::Retry(friendly, (after > 0).then(|| Duration::from_nanos(after as u64).min(Duration::from_secs(120)))))
        }
        rpc::connection_response::result::Which::ConnectionDetails(d) => {
            Ok(d.map_err(retry)?.get_location_name().ok().and_then(|l| l.to_string().ok()).unwrap_or_default())
        }
    }
}

// ------------------------------------------------------------------ edge → us RPC (remote config)

struct Cloudflared;

impl rpc::session_manager::Server for Cloudflared {}
impl rpc::cloudflared_server::Server for Cloudflared {}
impl rpc::configuration_manager::Server for Cloudflared {
    fn update_configuration(
        self: capnp::capability::Rc<Self>,
        params: rpc::configuration_manager::UpdateConfigurationParams,
        mut results: rpc::configuration_manager::UpdateConfigurationResults,
    ) -> impl std::future::Future<Output = std::result::Result<(), capnp::Error>> + 'static {
        // Ingress rules from the dashboard don't matter: everything goes to the
        // POS dashboard. Acknowledge the version so the edge is satisfied.
        let r = (|| -> std::result::Result<(), capnp::Error> {
            let version = params.get()?.get_version();
            results.get().init_result().set_latest_applied_version(version);
            Ok(())
        })();
        std::future::ready(r)
    }
}

// ------------------------------------------------------------------ data streams

async fn serve_stream(send: quinn::SendStream, recv: quinn::RecvStream, port: u16) -> Result<()> {
    let mut r = recv.compat();
    let mut w = send.compat_write();
    let mut sig = [0u8; 6];
    r.read_exact(&mut sig).await?;
    if sig == RPC_SIG {
        let network = twoparty::VatNetwork::new(r, w, rpc_twoparty_capnp::Side::Server, Default::default());
        let ours: rpc::cloudflared_server::Client = capnp_rpc::new_client(Cloudflared);
        let system = RpcSystem::new(Box::new(network), Some(ours.client));
        let _ = tokio::time::timeout(Duration::from_secs(30), system).await;
        return Ok(());
    }
    if sig != DATA_SIG {
        bail!("unknown stream");
    }
    let mut ver = [0u8; 2];
    r.read_exact(&mut ver).await?;
    let msg = capnp_futures::serialize::read_message(&mut r, capnp::message::ReaderOptions::new()).await?;
    let req = parse_connect_request(&msg)?;

    let result = match req.kind {
        Kind::Http => {
            let body = read_request_body(&mut r, &req).await?;
            forward(port, &req, body).await
        }
        Kind::Websocket | Kind::Tcp => Err(anyhow!("not supported")),
    };
    match result {
        Ok(resp) => {
            let mut meta = vec![("HttpStatus".to_string(), resp.status.to_string())];
            for (k, v) in &resp.headers {
                meta.push((format!("HttpHeader:{k}"), v.clone()));
            }
            write_connect_response(&mut w, "", &meta).await?;
            w.write_all(&resp.body).await?;
        }
        Err(e) => write_connect_response(&mut w, &e.to_string(), &[]).await?,
    }
    w.flush().await?;
    w.close().await?;
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
enum Kind {
    Http,
    Websocket,
    Tcp,
}

#[derive(Debug)]
struct ConnectRequest {
    dest: String,
    kind: Kind,
    meta: Vec<(String, String)>,
}

impl ConnectRequest {
    fn get(&self, k: &str) -> Option<&str> {
        self.meta.iter().find(|m| m.0 == k).map(|m| m.1.as_str())
    }
    fn headers(&self) -> impl Iterator<Item = (&str, &str)> {
        self.meta.iter().filter_map(|(k, v)| k.strip_prefix("HttpHeader:").map(|n| (n, v.as_str())))
    }
    fn header(&self, name: &str) -> Option<&str> {
        self.headers().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v)
    }
}

fn parse_connect_request<S: capnp::message::ReaderSegments>(msg: &capnp::message::Reader<S>) -> Result<ConnectRequest> {
    let root: qmp::connect_request::Reader = msg.get_root()?;
    let kind = match root.get_type()? {
        qmp::ConnectionType::Http => Kind::Http,
        qmp::ConnectionType::Websocket => Kind::Websocket,
        qmp::ConnectionType::Tcp => Kind::Tcp,
    };
    let mut meta = vec![];
    for m in root.get_metadata()?.iter() {
        meta.push((m.get_key()?.to_string()?, m.get_val()?.to_string()?));
    }
    Ok(ConnectRequest { dest: root.get_dest()?.to_string()?, kind, meta })
}

async fn write_connect_response<W: futures::AsyncWrite + Unpin>(w: &mut W, error: &str, meta: &[(String, String)]) -> Result<()> {
    w.write_all(&DATA_SIG).await?;
    w.write_all(VERSION_01).await?;
    let mut message = capnp::message::Builder::new_default();
    {
        let mut root: qmp::connect_response::Builder = message.init_root();
        root.set_error(error);
        let mut list = root.init_metadata(meta.len() as u32);
        for (i, (k, v)) in meta.iter().enumerate() {
            let mut e = list.reborrow().get(i as u32);
            e.set_key(k.as_str());
            e.set_val(v.as_str());
        }
    }
    capnp_futures::serialize::write_message(&mut *w, &message).await?;
    Ok(())
}

async fn read_request_body<R: futures::AsyncRead + Unpin>(r: &mut R, req: &ConnectRequest) -> Result<Vec<u8>> {
    let mut body = vec![];
    if let Some(n) = req.header("Content-Length").and_then(|v| v.trim().parse::<usize>().ok()) {
        if n > MAX_BODY {
            bail!("request too large");
        }
        body.resize(n, 0);
        r.read_exact(&mut body).await?;
    } else if req.header("Transfer-Encoding").is_some_and(|v| v.to_ascii_lowercase().contains("chunked")) {
        // The edge sends the plain body bytes and then closes its side.
        r.take(MAX_BODY as u64 + 1).read_to_end(&mut body).await?;
        if body.len() > MAX_BODY {
            bail!("request too large");
        }
    }
    Ok(body)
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

/// Path + query from the edge's absolute URL ("https://host/a?b" → "/a?b").
fn path_of(dest: &str) -> String {
    match dest.split_once("://") {
        Some((_, rest)) => match rest.find('/') {
            Some(i) => rest[i..].to_string(),
            None => "/".into(),
        },
        None if dest.starts_with('/') => dest.to_string(),
        None => "/".into(),
    }
}

fn build_local_request(req: &ConnectRequest, body: &[u8]) -> Vec<u8> {
    let method = req.get("HttpMethod").unwrap_or("GET");
    let host = req.get("HttpHost").unwrap_or("localhost");
    let mut out = format!("{method} {} HTTP/1.1\r\nHost: {host}\r\n", path_of(&req.dest));
    for (k, v) in req.headers() {
        if hop_by_hop(k) || k.eq_ignore_ascii_case("x-forwarded-proto") || k.contains(['\r', '\n']) || v.contains(['\r', '\n']) {
            continue;
        }
        out.push_str(&format!("{k}: {v}\r\n"));
    }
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

async fn forward(port: u16, req: &ConnectRequest, body: Vec<u8>) -> Result<LocalResponse> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut s = tokio::time::timeout(Duration::from_secs(5), tokio::net::TcpStream::connect(("127.0.0.1", port)))
        .await
        .context("dashboard not responding")??;
    s.write_all(&build_local_request(req, &body)).await?;
    let mut raw = vec![];
    tokio::time::timeout(Duration::from_secs(60), (&mut s).take(64 << 20).read_to_end(&mut raw))
        .await
        .context("dashboard timed out")??;
    parse_local_response(&raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_token() -> String {
        let json = r#"{"a":"0123456789abcdef0123456789abcdef","t":"12345678-1234-1234-1234-1234567890ab","s":"c2VjcmV0LXNlY3JldC1zZWNyZXQtc2VjcmV0LXNlY3JldA=="}"#;
        base64::engine::general_purpose::STANDARD.encode(json)
    }

    #[test]
    fn tokens() {
        let tok = sample_token();
        let t = parse_token(&tok).unwrap();
        assert_eq!(t.account_tag, "0123456789abcdef0123456789abcdef");
        assert_eq!(t.tunnel_id[0], 0x12);
        assert_eq!(t.tunnel_id[15], 0xab);
        assert_eq!(t.secret, b"secret-secret-secret-secret-secret");
        assert_eq!(parse_token(&format!("sudo cloudflared service install {tok}")).unwrap(), t);
        assert!(parse_token("hello").is_err());
        assert!(!token_looks_valid(""));
        assert!(client_config().is_ok());
    }

    #[test]
    fn paths_and_requests() {
        assert_eq!(path_of("https://pos.example.com/api/items?x=1"), "/api/items?x=1");
        assert_eq!(path_of("https://pos.example.com"), "/");
        let req = ConnectRequest {
            dest: "https://pos.example.com/api/login".into(),
            kind: Kind::Http,
            meta: vec![
                ("HttpMethod".into(), "POST".into()),
                ("HttpHost".into(), "pos.example.com".into()),
                ("HttpHeader:Cookie".into(), "a=b".into()),
                ("HttpHeader:Connection".into(), "keep-alive".into()),
                ("HttpHeader:X-Evil".into(), "x\r\nInjected: 1".into()),
            ],
        };
        let raw = String::from_utf8(build_local_request(&req, b"{}")).unwrap();
        assert!(raw.starts_with("POST /api/login HTTP/1.1\r\nHost: pos.example.com\r\n"));
        assert!(raw.contains("Cookie: a=b\r\n") && raw.contains("X-Forwarded-Proto: https"));
        assert!(!raw.contains("keep-alive") && !raw.contains("Injected"));
        assert!(raw.ends_with("Content-Length: 2\r\nConnection: close\r\n\r\n{}"));
    }

    #[test]
    fn local_responses() {
        let r = parse_local_response(b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n").unwrap();
        assert_eq!(r.body, b"hello world");
        assert!(r.headers.iter().any(|h| h.0 == "Content-Length" && h.1 == "11"));
        assert!(!r.headers.iter().any(|h| h.0.eq_ignore_ascii_case("transfer-encoding")));
        let r = parse_local_response(b"HTTP/1.1 404 Not Found\r\nContent-Length: 3\r\n\r\nabc").unwrap();
        assert_eq!((r.status, r.body.as_slice()), (404, &b"abc"[..]));
    }

    /// Our registerConnection call, over a real two-party RPC connection
    /// (in-memory pipe) to a fake edge that checks what we sent.
    #[test]
    fn registration_rpc() {
        struct FakeEdge {
            reject: bool,
        }
        impl rpc::registration_server::Server for FakeEdge {
            fn register_connection(
                self: capnp::capability::Rc<Self>,
                params: rpc::registration_server::RegisterConnectionParams,
                mut results: rpc::registration_server::RegisterConnectionResults,
            ) -> impl std::future::Future<Output = std::result::Result<(), capnp::Error>> + 'static {
                let r = (|| -> std::result::Result<(), capnp::Error> {
                    let p = params.get()?;
                    assert_eq!(p.get_auth()?.get_account_tag()?.to_str()?, "0123456789abcdef0123456789abcdef");
                    assert_eq!(p.get_auth()?.get_tunnel_secret()?, b"secret-secret-secret-secret-secret");
                    assert_eq!(p.get_tunnel_id()?.len(), 16);
                    assert_eq!(p.get_conn_index(), 1);
                    assert!(p.get_options()?.get_client()?.get_version()?.to_str()?.starts_with("BermudaPOS/"));
                    let res = results.get().init_result().init_result();
                    if self.reject {
                        let mut e = res.init_error();
                        e.set_cause("Unauthorized: invalid tunnel secret");
                        e.set_should_retry(false);
                    } else {
                        res.init_connection_details().set_location_name("cgk01");
                    }
                    Ok(())
                })();
                std::future::ready(r)
            }
        }
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let local = tokio::task::LocalSet::new();
        for reject in [false, true] {
            local.block_on(&rt, async {
                let (a, b) = tokio::io::duplex(1 << 16);
                let (ar, aw) = tokio::io::split(a);
                let (br, bw) = tokio::io::split(b);
                let edge: rpc::registration_server::Client = capnp_rpc::new_client(FakeEdge { reject });
                let edge_net = twoparty::VatNetwork::new(br.compat(), bw.compat_write(), rpc_twoparty_capnp::Side::Server, Default::default());
                tokio::task::spawn_local(RpcSystem::new(Box::new(edge_net), Some(edge.client)));
                let net = twoparty::VatNetwork::new(ar.compat(), aw.compat_write(), rpc_twoparty_capnp::Side::Client, Default::default());
                let ours: rpc::cloudflared_server::Client = capnp_rpc::new_client(Cloudflared);
                let mut sys = RpcSystem::new(Box::new(net), Some(ours.client));
                let server: rpc::registration_server::Client = sys.bootstrap(rpc_twoparty_capnp::Side::Server);
                tokio::task::spawn_local(sys);
                let tok = parse_token(&sample_token()).unwrap();
                match register(&server, &tok, 1, [7; 16], 0).await {
                    Ok(loc) => assert!(!reject && loc == "cgk01"),
                    Err(Failure::Permanent(e)) => assert!(reject && e.contains("rejected the tunnel token")),
                    Err(Failure::Retry(e, _)) => panic!("unexpected retry: {e}"),
                }
            });
        }
    }

    /// A full data stream round trip through the real framing, against a live
    /// local HTTP server (the edge side is simulated with an in-memory pipe).
    #[test]
    fn data_stream_roundtrip() {
        let srv = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let port = srv.server_addr().to_ip().unwrap().port();
        std::thread::spawn(move || {
            let mut rq = srv.recv().unwrap();
            let mut body = String::new();
            rq.as_reader().read_to_string(&mut body).unwrap();
            let proto = rq.headers().iter().find(|h| h.field.equiv("X-Forwarded-Proto")).map(|h| h.value.to_string());
            let reply = format!("{} {} {} {:?}", rq.method(), rq.url(), body, proto);
            rq.respond(tiny_http::Response::from_string(reply)).unwrap();
        });
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async move {
            let mut msg = capnp::message::Builder::new_default();
            {
                let mut root: qmp::connect_request::Builder = msg.init_root();
                root.set_dest("https://pos.example.com/api/items?x=1");
                root.set_type(qmp::ConnectionType::Http);
                let mut m = root.init_metadata(3);
                let kv = [("HttpMethod", "PUT"), ("HttpHost", "pos.example.com"), ("HttpHeader:Content-Length", "4")];
                for (i, (k, v)) in kv.iter().enumerate() {
                    m.reborrow().get(i as u32).set_key(*k);
                    m.reborrow().get(i as u32).set_val(*v);
                }
            }
            let mut wire = vec![];
            wire.extend_from_slice(&DATA_SIG);
            wire.extend_from_slice(VERSION_01);
            capnp::serialize::write_message(&mut wire, &msg).unwrap();
            wire.extend_from_slice(b"body");

            let mut r = futures::io::Cursor::new(wire);
            let mut sig = [0u8; 8];
            r.read_exact(&mut sig).await.unwrap();
            let m = capnp_futures::serialize::read_message(&mut r, Default::default()).await.unwrap();
            let req = parse_connect_request(&m).unwrap();
            assert_eq!(req.kind, Kind::Http);
            let body = read_request_body(&mut r, &req).await.unwrap();
            let resp = forward(port, &req, body).await.unwrap();
            assert_eq!(resp.status, 200);
            assert_eq!(String::from_utf8(resp.body.clone()).unwrap(), "PUT /api/items?x=1 body Some(\"https\")");

            let mut out = futures::io::Cursor::new(vec![]);
            write_connect_response(&mut out, "", &[("HttpStatus".into(), "200".into())]).await.unwrap();
            let bytes = out.into_inner();
            assert_eq!(&bytes[..6], &DATA_SIG);
            let mut rr = futures::io::Cursor::new(bytes[8..].to_vec());
            let m = capnp_futures::serialize::read_message(&mut rr, Default::default()).await.unwrap();
            let root: qmp::connect_response::Reader = m.get_root().unwrap();
            assert_eq!(root.get_metadata().unwrap().get(0).get_val().unwrap().to_str().unwrap(), "200");
        });
    }
}
