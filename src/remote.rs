//! Web dashboard served by the POS itself.
//!
//! A small HTTP server listens on 127.0.0.1 only; a Cloudflare Tunnel makes it
//! reachable from the internet at the owner's domain. Everything the browser
//! loads comes from this file: the page and boot script are written here, the
//! dashboard is the Rust/WASM app in `web/`, compiled at build time.
//!
//! The server thread only serves static files. API calls are passed to the UI
//! thread (which owns the data) as [`Job`]s and answered by [`handle`].

use std::collections::HashMap;
use std::io::Read;
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use hmac::{KeyInit, Mac};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::Sha256;

use crate::export::Range;
use crate::model::*;
use crate::store::Store;

// ------------------------------------------------------------------ static files

static WASM_JS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/web/bermuda_web.js"));
static WASM_BIN: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/web/bermuda_web_bg.wasm"));
static ROBOTO_REGULAR: &[u8] = include_bytes!("../assets/fonts/Roboto-Regular.ttf");
static ROBOTO_MEDIUM: &[u8] = include_bytes!("../assets/fonts/Roboto-Medium.ttf");
static ROBOTO_BOLD: &[u8] = include_bytes!("../assets/fonts/Roboto-Bold.ttf");

/// Whether this build contains the web dashboard (it's built by `cargo xtask web`).
pub fn web_app_built() -> bool {
    !WASM_BIN.is_empty()
}

fn index_html() -> String {
    // The only HTML: a shell that loads the WASM app.
    "<!doctype html><html lang=\"id\"><head><meta charset=\"utf-8\">\
<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
<meta name=\"color-scheme\" content=\"light dark\"><title>Dashboard</title>\
<link rel=\"icon\" href=\"data:,\"></head><body>\
<noscript>JavaScript and WebAssembly are needed.</noscript>\
<script type=\"module\" src=\"/boot.js\"></script></body></html>"
        .to_string()
}

fn boot_js() -> &'static str {
    "import init from '/pkg/bermuda_web.js'; init({ module_or_path: '/pkg/bermuda_web_bg.wasm' });"
}

fn missing_app_html() -> String {
    "<!doctype html><meta charset=utf-8><body style=\"font-family:sans-serif;padding:40px\">\
<h2>Dashboard not included in this build</h2><p>Build it with <code>cargo xtask web</code>, then rebuild the app.</p>"
        .to_string()
}

// ------------------------------------------------------------------ passwords

const PBKDF2_ITER: u32 = 120_000;

fn pbkdf2_sha256(password: &[u8], salt: &[u8], iter: u32) -> [u8; 32] {
    // One 32-byte block of PBKDF2-HMAC-SHA256.
    let mac = hmac::Hmac::<Sha256>::new_from_slice(password).expect("any key length");
    let mut m = mac.clone();
    m.update(salt);
    m.update(&1u32.to_be_bytes());
    let mut u: [u8; 32] = m.finalize().into_bytes().into();
    let mut out = u;
    for _ in 1..iter {
        let mut m = mac.clone();
        m.update(&u);
        u = m.finalize().into_bytes().into();
        for (o, x) in out.iter_mut().zip(u.iter()) {
            *o ^= x;
        }
    }
    out
}

fn random_bytes<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).expect("system random source");
    b
}

pub fn hash_password(password: &str) -> String {
    let salt: [u8; 16] = random_bytes();
    let h = pbkdf2_sha256(password.as_bytes(), &salt, PBKDF2_ITER);
    format!("pbkdf2-sha256${PBKDF2_ITER}${}${}", B64.encode(salt), B64.encode(h))
}

pub fn verify_password(password: &str, stored: &str) -> bool {
    let parts: Vec<&str> = stored.split('$').collect();
    if parts.len() != 4 || parts[0] != "pbkdf2-sha256" {
        return false;
    }
    let (Ok(iter), Ok(salt), Ok(want)) = (parts[1].parse::<u32>(), B64.decode(parts[2]), B64.decode(parts[3])) else {
        return false;
    };
    let got = pbkdf2_sha256(password.as_bytes(), &salt, iter.clamp(1, 10_000_000));
    // constant-time compare
    want.len() == got.len() && want.iter().zip(got.iter()).fold(0u8, |a, (x, y)| a | (x ^ y)) == 0
}

// ------------------------------------------------------------------ sessions

const SESSION_TTL: Duration = Duration::from_secs(12 * 3600);
const COOKIE: &str = "bpos_session";

#[derive(Default)]
pub struct Sessions {
    tokens: HashMap<String, Instant>,
    failures: Vec<Instant>,
}

impl Sessions {
    fn create(&mut self) -> String {
        let t = hex(&random_bytes::<32>());
        self.tokens.retain(|_, exp| *exp > Instant::now());
        self.tokens.insert(t.clone(), Instant::now() + SESSION_TTL);
        t
    }

    fn valid(&mut self, token: &str) -> bool {
        match self.tokens.get(token) {
            Some(exp) if *exp > Instant::now() => true,
            Some(_) => {
                self.tokens.remove(token);
                false
            }
            None => false,
        }
    }

    pub fn clear(&mut self) {
        self.tokens.clear();
    }

    /// At most 8 failed logins per 5 minutes.
    fn throttled(&mut self) -> bool {
        let cutoff = Instant::now() - Duration::from_secs(300);
        self.failures.retain(|t| *t > cutoff);
        self.failures.len() >= 8
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

// ------------------------------------------------------------------ request / response

#[derive(Clone, Debug)]
pub struct ApiRequest {
    pub method: String,
    pub path: String,
    pub query: HashMap<String, String>,
    pub body: Vec<u8>,
    pub session: Option<String>,
    pub https: bool,
}

impl ApiRequest {
    fn json<T: serde::de::DeserializeOwned>(&self) -> Option<T> {
        serde_json::from_slice(&self.body).ok()
    }
}

/// Work that mustn't run on the UI thread (printing, screen capture): the
/// POS runs it on a worker thread and replies with its result.
pub type Later = Box<dyn FnOnce() -> ApiResponse + Send>;

pub struct ApiResponse {
    pub status: u16,
    pub content_type: String,
    pub body: Vec<u8>,
    pub headers: Vec<(String, String)>,
    /// The store changed: the POS window should refresh.
    pub changed: bool,
    pub later: Option<Later>,
}

impl ApiResponse {
    fn json(status: u16, v: Value) -> Self {
        Self { status, content_type: "application/json".into(), body: v.to_string().into_bytes(), headers: vec![], changed: false, later: None }
    }
    fn bytes(content_type: &str, body: Vec<u8>) -> Self {
        Self { status: 200, content_type: content_type.into(), body, headers: vec![], changed: false, later: None }
    }
    fn later(f: impl FnOnce() -> ApiResponse + Send + 'static) -> Self {
        let mut r = Self::json(202, json!({}));
        r.later = Some(Box::new(f));
        r
    }
    fn download(mut self, name: &str) -> Self {
        self.headers.push(("Content-Disposition".into(), format!("attachment; filename=\"{name}\"")));
        self
    }
    fn ok(v: Value) -> Self {
        Self::json(200, v)
    }
    fn err(status: u16, msg: &str) -> Self {
        Self::json(status, json!({ "error": msg }))
    }
    fn changed(mut self) -> Self {
        self.changed = true;
        self
    }
}

/// One API call waiting for the UI thread.
pub struct Job {
    pub req: ApiRequest,
    pub reply: std::sync::mpsc::Sender<ApiResponse>,
}

// ------------------------------------------------------------------ DTOs (shared shape with web/)

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct ItemDto {
    pub id: u64,
    pub name: String,
    pub note: String,
    pub price: i64,
    pub sku: String,
    pub track_stock: bool,
    pub stock: i64,
    pub low_stock: i64,
}

fn currency_json(c: &Currency) -> Value {
    json!({ "symbol": c.symbol, "decimals": c.decimals, "dot_thousands": c.separators == SeparatorStyle::DotThousands })
}

// ------------------------------------------------------------------ full settings ("config")
//
// The web edits the same `Settings` the POS saves, as JSON. Secrets go one
// way: the web can set them but never reads them back (it sees only whether
// each one is set). Things that could lock the owner out of the web
// dashboard (turning it off, its port, the password hash, remote screen)
// are only changed in the POS itself.

/// JSON pointers of secret settings.
pub const SECRETS: &[&str] = &[
    "/payments/doku/client_secret",
    "/payments/doku/private_key_pem",
    "/payments/netzme/client_secret",
    "/payments/netzme/private_key_pem",
    "/payments/midtrans/server_key",
    "/remote/tunnel_token",
];

/// Settings as the web sees them.
pub fn config_json(s: &Settings) -> Value {
    let mut v = serde_json::to_value(s).unwrap_or_default();
    let mut set = serde_json::Map::new();
    for ptr in SECRETS {
        if let Some(x) = v.pointer_mut(ptr) {
            set.insert(ptr.to_string(), json!(x.as_str().is_some_and(|t| !t.is_empty())));
            *x = json!("");
        }
    }
    if let Some(x) = v.pointer_mut("/remote/password_hash") {
        *x = json!("");
    }
    v["_secrets"] = Value::Object(set);
    v
}

/// Apply settings sent by the web on top of the current ones.
pub fn apply_config(current: &Settings, mut v: Value) -> Result<Settings, String> {
    if let Some(o) = v.as_object_mut() {
        o.remove("_secrets");
    }
    let cur = serde_json::to_value(current).unwrap_or_default();
    // Empty secret = keep the current one.
    for ptr in SECRETS {
        let keep = v.pointer(ptr).and_then(|x| x.as_str()).is_none_or(|t| t.trim().is_empty());
        if keep {
            if let (Some(old), Some(slot)) = (cur.pointer(ptr).cloned(), v.pointer_mut(ptr)) {
                *slot = old;
            }
        }
    }
    let mut s: Settings = serde_json::from_value(v).map_err(|e| format!("bad_settings: {e}"))?;
    // POS-only.
    s.remote.enabled = current.remote.enabled;
    s.remote.port = current.remote.port;
    s.remote.password_hash = current.remote.password_hash.clone();
    s.remote.screen_enabled = current.remote.screen_enabled;
    s.remote.username = current.remote.username.clone();
    s.remote.tunnel_token = crate::tunnel::clean_token(&s.remote.tunnel_token);
    if !s.remote.tunnel_token.is_empty() && !crate::tunnel::token_looks_valid(&s.remote.tunnel_token) {
        return Err("bad_tunnel_token".into());
    }
    // Sanity.
    if s.language != "en" {
        s.language = "id".into();
    }
    if s.currency.decimals != 2 {
        s.currency.decimals = 0;
    }
    s.tax.percent = s.tax.percent.clamp(0.0, 100.0);
    s.discounts.max_pct = s.discounts.max_pct.clamp(0.0, 100.0);
    s.discounts.presets.retain(|p| *p > 0.0 && *p <= 100.0);
    s.discounts.presets.truncate(8);
    s.payments.expiry_minutes = s.payments.expiry_minutes.clamp(1, 120);
    s.printer.copies = s.printer.copies.clamp(1, 5);
    s.printer.feed_lines = s.printer.feed_lines.min(20);
    let width = s.receipt.design.width_mm();
    for e in &mut s.receipt.design.elements {
        e.w = e.w.clamp(1.0, width);
        e.h = e.h.clamp(1.0, 400.0);
        e.x = e.x.clamp(0.0, width - e.w);
        e.y = e.y.clamp(0.0, 2000.0);
        e.font_size = e.font_size.clamp(4.0, 72.0);
        e.thickness = e.thickness.clamp(0.1, 5.0);
    }
    s.receipt.design.bottom_margin = s.receipt.design.bottom_margin.clamp(0.0, 50.0);
    Ok(s)
}

fn images_dir(store: &Store) -> std::path::PathBuf {
    store.dir.join("images")
}

/// Only plain file names inside the images folder.
fn safe_image_name(name: &str) -> Option<&str> {
    let ok = !name.is_empty() && name.len() < 120 && !name.starts_with('.') && name.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    ok.then_some(name)
}

fn image_type(name: &str) -> &'static str {
    match name.rsplit('.').next().unwrap_or("").to_ascii_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "webp" => "image/webp",
        _ => "application/octet-stream",
    }
}

fn list_images(store: &Store) -> Value {
    let mut v: Vec<(String, u64)> = std::fs::read_dir(images_dir(store))
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.path().is_file())
                .map(|e| (e.file_name().to_string_lossy().to_string(), e.metadata().map(|m| m.len()).unwrap_or(0)))
                .filter(|(n, _)| safe_image_name(n).is_some())
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    json!(v.into_iter().map(|(name, size)| json!({"name": name, "size": size})).collect::<Vec<_>>())
}

fn move_json(m: &StockMove) -> Value {
    json!({
        "time": chrono::DateTime::parse_from_rfc3339(&m.timestamp).map(|t| t.with_timezone(&chrono::Local).format("%d/%m/%Y %H:%M").to_string()).unwrap_or_default(),
        "item_id": m.item_id,
        "item": m.item_name,
        "delta": m.delta,
        "after": m.stock_after,
        "reason": m.reason.label(),
        "note": m.note,
    })
}

fn kind_from(s: &str) -> Option<ElKind> {
    serde_json::from_value(json!(s)).ok()
}

fn template_from(s: &str) -> Template {
    match s {
        "classic" => Template::Classic,
        "minimal" => Template::Minimal,
        _ => Template::Default,
    }
}

fn paper_from(s: &str) -> PaperWidth {
    if s == "Mm80" { PaperWidth::Mm80 } else { PaperWidth::Mm58 }
}

fn png_response(r: &crate::receipt::Rendered) -> ApiResponse {
    ApiResponse::bytes("image/png", r.to_png())
}
fn item_dto(i: &Item) -> ItemDto {
    ItemDto {
        id: i.id,
        name: i.name.clone(),
        note: i.note.clone(),
        price: i.price,
        sku: i.sku.clone(),
        track_stock: i.track_stock,
        stock: i.stock,
        low_stock: i.low_stock,
    }
}

/// "today", "yesterday", ..., or "custom" with from/to = YYYY-MM-DD.
pub fn parse_range(q: &HashMap<String, String>) -> Range {
    let date = |k: &str| q.get(k).and_then(|v| chrono::NaiveDate::parse_from_str(v, "%Y-%m-%d").ok());
    match q.get("range").map(String::as_str).unwrap_or("today") {
        "yesterday" => Range::Yesterday,
        "last7" => Range::Last7Days,
        "thisweek" => Range::ThisWeek,
        "lastweek" => Range::LastWeek,
        "thismonth" => Range::ThisMonth,
        "lastmonth" => Range::LastMonth,
        "thisyear" => Range::ThisYear,
        "lastyear" => Range::LastYear,
        "all" => Range::All,
        "custom" => match (date("from"), date("to")) {
            (Some(a), Some(b)) => Range::Custom(a, b),
            (Some(a), None) => Range::Day(a),
            _ => Range::Today,
        },
        _ => Range::Today,
    }
}

fn dashboard(store: &Store, range: Range) -> Value {
    use chrono::{Datelike, Timelike};
    let sales: Vec<&Sale> = store.sales.iter().filter(|s| range.contains(&s.timestamp)).collect();
    let revenue: i64 = sales.iter().map(|s| s.totals.total).sum();
    let customers = sales.len() as i64;
    let qris: i64 = sales.iter().filter(|s| !matches!(s.payment, Payment::Cash)).map(|s| s.totals.total).sum();
    let items_sold: i64 = sales.iter().flat_map(|s| &s.lines).map(|l| l.qty as i64).sum();
    let discounts: i64 = sales.iter().map(|s| s.savings()).sum();

    // Chart: by hour for a single day, by day otherwise (max 62 bars).
    let local = |s: &Sale| chrono::DateTime::parse_from_rfc3339(&s.timestamp).ok().map(|t| t.with_timezone(&chrono::Local));
    let (labels, values): (Vec<String>, Vec<i64>) = match range.bounds() {
        Some((a, b)) if a == b => {
            let mut v = vec![0i64; 24];
            for s in &sales {
                if let Some(t) = local(s) {
                    v[t.hour() as usize] += s.totals.total;
                }
            }
            let first = v.iter().position(|x| *x > 0).unwrap_or(8).min(8);
            let last = v.iter().rposition(|x| *x > 0).unwrap_or(20).max(20);
            ((first..=last).map(|h| format!("{h:02}")).collect(), v[first..=last].to_vec())
        }
        bounds => {
            let (a, b) = bounds.unwrap_or_else(|| {
                let first = sales.iter().filter_map(|s| local(s)).map(|t| t.date_naive()).min().unwrap_or_else(|| chrono::Local::now().date_naive());
                (first, chrono::Local::now().date_naive())
            });
            let days = ((b - a).num_days() + 1).max(1);
            if days <= 62 {
                let mut v = vec![0i64; days as usize];
                for s in &sales {
                    if let Some(t) = local(s) {
                        let d = (t.date_naive() - a).num_days();
                        if d >= 0 && d < days {
                            v[d as usize] += s.totals.total;
                        }
                    }
                }
                ((0..days).map(|i| (a + chrono::Duration::days(i)).format("%d/%m").to_string()).collect(), v)
            } else {
                // By month
                let mut m: std::collections::BTreeMap<(i32, u32), i64> = Default::default();
                for s in &sales {
                    if let Some(t) = local(s) {
                        *m.entry((t.year(), t.month())).or_default() += s.totals.total;
                    }
                }
                (m.keys().map(|(y, mo)| format!("{mo:02}/{y}")).collect(), m.values().copied().collect())
            }
        }
    };

    let mut agg: Vec<(String, i64, i64)> = vec![];
    for l in sales.iter().flat_map(|s| &s.lines) {
        match agg.iter_mut().find(|a| a.0 == l.name) {
            Some(a) => {
                a.1 += l.qty as i64;
                a.2 += l.total();
            }
            None => agg.push((l.name.clone(), l.qty as i64, l.total())),
        }
    }
    agg.sort_by(|a, b| b.2.cmp(&a.2));
    let prefix = &store.settings.receipt.receipt_prefix;
    json!({
        "range_label": range.label(),
        "currency": currency_json(&store.settings.currency),
        "revenue": revenue,
        "customers": customers,
        "average": if customers > 0 { revenue / customers } else { 0 },
        "items_sold": items_sold,
        "discounts": discounts,
        "cash": revenue - qris,
        "qris": qris,
        "chart": { "labels": labels, "values": values },
        "top": agg.iter().take(8).map(|(n, q, r)| json!({"name": n, "qty": q, "revenue": r})).collect::<Vec<_>>(),
        "low_stock": store.items.iter().filter(|i| matches!(i.stock_state(), StockState::Low | StockState::Out))
            .map(|i| json!({"name": i.name, "stock": i.stock})).collect::<Vec<_>>(),
        "recent": sales.iter().rev().take(50).map(|s| json!({
            "no": s.receipt_no(prefix),
            "time": local(s).map(|t| t.format("%d/%m %H:%M").to_string()).unwrap_or_default(),
            "items": s.lines.iter().map(|l| format!("{}× {}", l.qty, l.name)).collect::<Vec<_>>().join(", "),
            "payment": s.payment.label(),
            "total": s.totals.total,
        })).collect::<Vec<_>>(),
    })
}

fn session_cookie(token: &str, https: bool, max_age: u64) -> String {
    format!(
        "{COOKIE}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age={max_age}{}",
        if https { "; Secure" } else { "" }
    )
}

/// Answer one API call. Runs on the UI thread with the live data.
pub fn handle(store: &mut Store, sessions: &mut Sessions, req: &ApiRequest) -> ApiResponse {
    let path = req.path.trim_end_matches('/');
    let m = req.method.as_str();
    let rs = store.settings.remote.clone();

    if path == "/api/login" && m == "POST" {
        if sessions.throttled() {
            return ApiResponse::err(429, "too_many_attempts");
        }
        #[derive(Deserialize)]
        struct Login {
            username: String,
            password: String,
        }
        let Some(l) = req.json::<Login>() else { return ApiResponse::err(400, "bad_request") };
        let ok = !rs.password_hash.is_empty() && l.username.trim() == rs.username.trim() && verify_password(&l.password, &rs.password_hash);
        if !ok {
            sessions.failures.push(Instant::now());
            return ApiResponse::err(401, "wrong_login");
        }
        let token = sessions.create();
        let mut r = ApiResponse::ok(json!({"ok": true, "username": rs.username}));
        r.headers.push(("Set-Cookie".into(), session_cookie(&token, req.https, SESSION_TTL.as_secs())));
        return r;
    }

    // Everything else needs a valid session.
    let authed = req.session.as_deref().is_some_and(|t| sessions.valid(t));
    if !authed {
        return ApiResponse::err(401, "login_required");
    }

    let item_id = path.strip_prefix("/api/items/").and_then(|v| v.parse::<u64>().ok());
    match (m, path) {
        ("POST", "/api/logout") => {
            if let Some(t) = &req.session {
                sessions.tokens.remove(t);
            }
            let mut r = ApiResponse::ok(json!({"ok": true}));
            r.headers.push(("Set-Cookie".into(), session_cookie("", req.https, 0)));
            r
        }
        ("GET", "/api/me") => ApiResponse::ok(json!({
            "username": rs.username,
            "language": store.settings.language,
            "store_name": store.settings.store.name,
            "currency": currency_json(&store.settings.currency),
            "version": env!("CARGO_PKG_VERSION"),
            "screen": { "supported": crate::screen::supported(), "enabled": store.settings.remote.screen_enabled },
        })),
        ("GET", "/api/dashboard") => ApiResponse::ok(dashboard(store, parse_range(&req.query))),
        ("GET", "/api/items") => ApiResponse::ok(json!(store.items.iter().map(item_dto).collect::<Vec<_>>())),
        ("POST", "/api/items") | ("PUT", _) if m == "POST" || item_id.is_some() => {
            let Some(d) = req.json::<ItemDto>() else { return ApiResponse::err(400, "bad_request") };
            if d.name.trim().is_empty() {
                return ApiResponse::err(400, "name_required");
            }
            let id = if m == "POST" { store.next_item_id() } else { item_id.unwrap() };
            let existing = store.items.iter().position(|i| i.id == id);
            if m == "PUT" && existing.is_none() {
                return ApiResponse::err(404, "not_found");
            }
            let old_stock = existing.map(|i| store.items[i].stock).unwrap_or(0);
            let mut item = existing.map(|i| store.items[i].clone()).unwrap_or(Item {
                id,
                name: String::new(),
                price: 0,
                icon: String::new(),
                color: TILE_COLORS[store.items.len() % TILE_COLORS.len()],
                note: String::new(),
                sku: String::new(),
                track_stock: false,
                stock: 0,
                low_stock: 5,
            });
            item.name = d.name.trim().to_string();
            item.note = d.note.trim().to_string();
            item.price = d.price.max(0);
            item.sku = d.sku.trim().to_string();
            item.track_stock = d.track_stock;
            item.low_stock = d.low_stock.max(0);
            match existing {
                Some(i) => store.items[i] = item.clone(),
                None => store.items.push(item.clone()),
            }
            if store.save_items().is_err() {
                return ApiResponse::err(500, "save_failed");
            }
            if item.track_stock && d.stock != old_stock {
                let _ = store.adjust_stock(id, d.stock - old_stock, StockReason::Adjust, "Web dashboard");
            }
            let saved = store.items.iter().find(|i| i.id == id).map(item_dto).unwrap_or_default();
            ApiResponse::ok(json!(saved)).changed()
        }
        ("DELETE", _) if item_id.is_some() => {
            let id = item_id.unwrap();
            let before = store.items.len();
            store.items.retain(|i| i.id != id);
            if store.items.len() == before {
                return ApiResponse::err(404, "not_found");
            }
            let _ = store.save_items();
            ApiResponse::ok(json!({"ok": true})).changed()
        }
        // ---- full settings
        ("GET", "/api/config") => ApiResponse::ok(config_json(&store.settings)),
        ("PUT", "/api/config") => {
            let Some(v) = req.json::<Value>() else { return ApiResponse::err(400, "bad_request") };
            match apply_config(&store.settings, v) {
                Ok(s) => {
                    store.settings = s;
                    if store.save_settings().is_err() {
                        return ApiResponse::err(500, "save_failed");
                    }
                    crate::receipt::clear_image_cache();
                    ApiResponse::ok(config_json(&store.settings)).changed()
                }
                Err(e) => ApiResponse::err(400, &e),
            }
        }

        // ---- inventory
        ("GET", "/api/stock/moves") => {
            let limit = req.query.get("limit").and_then(|v| v.parse::<usize>().ok()).unwrap_or(200).min(2000);
            ApiResponse::ok(json!(store.moves.iter().rev().take(limit).map(move_json).collect::<Vec<_>>()))
        }
        ("POST", "/api/stock") => {
            #[derive(Deserialize)]
            struct Adj {
                item_id: u64,
                #[serde(default)]
                delta: Option<i64>,
                #[serde(default)]
                set: Option<i64>,
                #[serde(default)]
                restock: bool,
                #[serde(default)]
                note: String,
            }
            let Some(a) = req.json::<Adj>() else { return ApiResponse::err(400, "bad_request") };
            let Some(item) = store.items.iter_mut().find(|i| i.id == a.item_id) else { return ApiResponse::err(404, "not_found") };
            if !item.track_stock {
                item.track_stock = true;
                item.stock = 0;
            }
            let delta = match (a.set, a.delta) {
                (Some(target), _) => target - item.stock,
                (None, Some(d)) => d,
                _ => return ApiResponse::err(400, "bad_request"),
            };
            let reason = if a.restock && delta > 0 { StockReason::Restock } else { StockReason::Adjust };
            let note = if a.note.trim().is_empty() { "Web dashboard".to_string() } else { a.note.trim().chars().take(200).collect() };
            if delta != 0 && store.adjust_stock(a.item_id, delta, reason, &note).is_err() {
                return ApiResponse::err(500, "save_failed");
            }
            let _ = store.save_items();
            ApiResponse::ok(json!(store.items.iter().find(|i| i.id == a.item_id).map(item_dto))).changed()
        }

        // ---- images library (receipt logo, top-bar logo, image elements)
        ("GET", "/api/images") => ApiResponse::ok(list_images(store)),
        ("POST", "/api/images") => {
            if req.body.len() > 8 << 20 {
                return ApiResponse::err(413, "too_large");
            }
            let Ok(fmt) = image::guess_format(&req.body) else { return ApiResponse::err(400, "not_an_image") };
            if image::load_from_memory_with_format(&req.body, fmt).is_err() {
                return ApiResponse::err(400, "not_an_image");
            }
            let ext = fmt.extensions_str().first().copied().unwrap_or("png");
            let name = format!("img-{}-{}.{ext}", chrono::Local::now().format("%Y%m%d%H%M%S"), hex(&random_bytes::<2>()));
            let dir = images_dir(store);
            if std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(dir.join(&name), &req.body)).is_err() {
                return ApiResponse::err(500, "save_failed");
            }
            crate::receipt::clear_image_cache();
            ApiResponse::ok(json!({"name": name})).changed()
        }
        ("GET", p) if p.starts_with("/api/images/") => match safe_image_name(&p["/api/images/".len()..]) {
            Some(n) => match std::fs::read(images_dir(store).join(n)) {
                Ok(b) => {
                    let mut r = ApiResponse::bytes(image_type(n), b);
                    r.headers.push(("Cache-Control".into(), "private, max-age=3600".into()));
                    r
                }
                Err(_) => ApiResponse::err(404, "not_found"),
            },
            None => ApiResponse::err(400, "bad_name"),
        },
        ("DELETE", p) if p.starts_with("/api/images/") => match safe_image_name(&p["/api/images/".len()..]) {
            Some(n) => {
                let _ = std::fs::remove_file(images_dir(store).join(n));
                crate::receipt::clear_image_cache();
                ApiResponse::ok(json!({"ok": true})).changed()
            }
            None => ApiResponse::err(400, "bad_name"),
        },

        // ---- receipt designer
        ("GET", "/api/receipt/kinds") => ApiResponse::ok(json!(ElKind::PALETTE
            .iter()
            .map(|k| json!({"kind": k, "label": k.label(), "font": k.has_font(), "value": k.is_value()}))
            .collect::<Vec<_>>())),
        ("GET", "/api/receipt/element") => {
            let Some(kind) = req.query.get("kind").and_then(|k| kind_from(k)) else { return ApiResponse::err(400, "bad_kind") };
            let id = req.query.get("id").and_then(|v| v.parse().ok()).unwrap_or(1);
            let mut e = Element::new(kind, id);
            let width = paper_from(req.query.get("paper").map(String::as_str).unwrap_or("")).printable_mm();
            e.w = e.w.min(width);
            e.x = ((width - e.w) / 2.0).max(0.0);
            ApiResponse::ok(json!(e))
        }
        ("GET", "/api/receipt/template") => {
            let t = template_from(req.query.get("name").map(String::as_str).unwrap_or(""));
            let paper = paper_from(req.query.get("paper").map(String::as_str).unwrap_or(""));
            ApiResponse::ok(json!(ReceiptDesign::template(t, paper)))
        }
        ("POST", "/api/receipt/preview") => {
            // Body: the receipt part of the settings being edited.
            let Some(rc) = req.json::<ReceiptConfig>() else { return ApiResponse::err(400, "bad_request") };
            let mut s = store.settings.clone();
            s.receipt = rc;
            let sale = crate::receipt::sample_sale(&s);
            let mode = if req.query.get("mode").map(String::as_str) == Some("design") { crate::receipt::Mode::Design } else { crate::receipt::Mode::Print };
            let r = crate::receipt::render(&s.receipt.design, &sale, &s, &images_dir(store), mode);
            png_response(&r)
        }

        // ---- printer
        ("GET", "/api/printers") => ApiResponse::later(|| ApiResponse::ok(json!(crate::printer::list_system_printers()))),
        ("POST", "/api/printer/test") => {
            // Body: the settings being edited (printer + receipt), so it can be tried before saving.
            let Some(v) = req.json::<Value>() else { return ApiResponse::err(400, "bad_request") };
            let s = match apply_config(&store.settings, v) {
                Ok(s) => s,
                Err(e) => return ApiResponse::err(400, &e),
            };
            let dir = images_dir(store);
            ApiResponse::later(move || {
                let sale = crate::receipt::sample_sale(&s);
                match crate::printer::send(&s.printer, &crate::receipt::print_job(&sale, &s, &dir)) {
                    Ok(()) => ApiResponse::ok(json!({"ok": true})),
                    Err(e) => ApiResponse::err(502, &format!("{e:#}")),
                }
            })
        }

        // ---- backup (.posconfig, same file as the POS's Settings → Export)
        ("GET", "/api/backup") => {
            let tmp = std::env::temp_dir().join(format!("bpos-web-backup-{}.posconfig", hex(&random_bytes::<6>())));
            let r = store.export_bundle(&tmp).ok().and_then(|_| std::fs::read(&tmp).ok());
            let _ = std::fs::remove_file(&tmp);
            // This computer's web access doesn't belong in a backup.
            let r = r.and_then(|b| serde_json::from_slice::<Value>(&b).ok()).map(|mut v| {
                if let Some(rm) = v.pointer_mut("/settings/remote") {
                    rm["password_hash"] = json!("");
                    rm["tunnel_token"] = json!("");
                    rm["enabled"] = json!(false);
                }
                serde_json::to_vec_pretty(&v).unwrap_or_default()
            });
            match r {
                Some(b) => ApiResponse::bytes("application/json", b)
                    .download(&format!("bermudapos-{}.{}", chrono::Local::now().format("%Y%m%d-%H%M"), crate::store::BUNDLE_EXT)),
                None => ApiResponse::err(500, "export_failed"),
            }
        }
        ("POST", "/api/backup") => {
            let with_sales = req.query.get("sales").is_some_and(|v| v == "1");
            let tmp = std::env::temp_dir().join(format!("bpos-web-import-{}.posconfig", hex(&random_bytes::<6>())));
            if std::fs::write(&tmp, &req.body).is_err() {
                return ApiResponse::err(500, "save_failed");
            }
            let keep = store.settings.remote.clone();
            let r = store.import_bundle(&tmp, with_sales);
            let _ = std::fs::remove_file(&tmp);
            // Keep this computer's web access as it is.
            store.settings.remote = keep;
            let _ = store.save_settings();
            crate::receipt::clear_image_cache();
            match r {
                Ok(()) => ApiResponse::ok(json!({"ok": true})).changed(),
                Err(e) => ApiResponse::err(400, &format!("{e:#}")),
            }
        }

        // ---- remote screen (only when switched on in the POS)
        ("GET", "/api/screen/frame") | ("POST", "/api/screen/input") if !store.settings.remote.screen_enabled => {
            ApiResponse::err(403, "screen_off")
        }
        ("GET", "/api/screen/frame") => {
            let w = req.query.get("w").and_then(|v| v.parse::<u32>().ok()).unwrap_or(1280).clamp(320, 2560);
            let q = req.query.get("q").and_then(|v| v.parse::<u8>().ok()).unwrap_or(60);
            let last = req.query.get("last").and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
            ApiResponse::later(move || match crate::screen::capture(w, q, last) {
                Ok(Some(f)) => {
                    let mut r = ApiResponse::bytes("image/jpeg", f.jpeg);
                    r.headers.push(("X-Screen".into(), format!("{}x{}", f.width, f.height)));
                    r.headers.push(("X-Frame".into(), f.hash.to_string()));
                    r
                }
                Ok(None) => {
                    let mut r = ApiResponse::bytes("image/jpeg", vec![]);
                    r.status = 204;
                    r
                }
                Err(e) => ApiResponse::err(500, &e.to_string()),
            })
        }
        ("POST", "/api/screen/input") => {
            let Some(evs) = req.json::<Vec<crate::screen::Input>>() else { return ApiResponse::err(400, "bad_request") };
            ApiResponse::later(move || match crate::screen::send_input(&evs) {
                Ok(()) => ApiResponse::ok(json!({"ok": true})),
                Err(e) => ApiResponse::err(500, &e.to_string()),
            })
        }
        ("POST", "/api/password") => {
            #[derive(Deserialize)]
            struct Pw {
                current: String,
                new: String,
                #[serde(default)]
                username: String,
            }
            let Some(p) = req.json::<Pw>() else { return ApiResponse::err(400, "bad_request") };
            if !verify_password(&p.current, &rs.password_hash) {
                return ApiResponse::err(403, "wrong_password");
            }
            if p.new.chars().count() < 8 {
                return ApiResponse::err(400, "password_too_short");
            }
            store.settings.remote.password_hash = hash_password(&p.new);
            if !p.username.trim().is_empty() {
                store.settings.remote.username = p.username.trim().to_string();
            }
            let _ = store.save_settings();
            // Sign out every other device.
            let keep = req.session.clone();
            sessions.tokens.retain(|t, _| Some(t) == keep.as_ref());
            ApiResponse::ok(json!({"ok": true})).changed()
        }
        ("GET", "/api/export.xlsx") => {
            let range = parse_range(&req.query);
            let tmp = std::env::temp_dir().join(format!("bpos-web-export-{}.xlsx", hex(&random_bytes::<6>())));
            let r = crate::export::export(&tmp, range, &store.sales, &store.items, &store.moves, &store.settings);
            let bytes = r.ok().and_then(|_| std::fs::read(&tmp).ok());
            let _ = std::fs::remove_file(&tmp);
            match bytes {
                Some(b) => {
                    let name = crate::export::default_path(range).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "export.xlsx".into());
                    ApiResponse::bytes("application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", b).download(&name)
                }
                None => ApiResponse::err(500, "export_failed"),
            }
        }
        _ => ApiResponse::err(404, "not_found"),
    }
}

// ------------------------------------------------------------------ the server thread

pub struct Server {
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    pub port: u16,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn parse_query(q: &str) -> HashMap<String, String> {
    q.split('&')
        .filter_map(|kv| {
            let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
            (!k.is_empty()).then(|| (k.to_string(), v.replace('+', " ")))
        })
        .collect()
}

fn security_headers(resp: &mut Vec<(String, String)>) {
    resp.push((
        "Content-Security-Policy".into(),
        "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self'; connect-src 'self'; frame-ancestors 'none'".into(),
    ));
    resp.push(("X-Content-Type-Options".into(), "nosniff".into()));
    resp.push(("Referrer-Policy".into(), "no-referrer".into()));
    resp.push(("Cache-Control".into(), "no-store".into()));
}

/// Start listening on 127.0.0.1:`port`. API calls arrive on `jobs`.
pub fn start(port: u16, jobs: async_channel::Sender<Job>) -> anyhow::Result<Server> {
    let server = tiny_http::Server::http(("127.0.0.1", port)).map_err(|e| anyhow::anyhow!("Port {port} is busy or blocked: {e}"))?;
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stop2 = stop.clone();
    let thread = std::thread::spawn(move || {
        while !stop2.load(std::sync::atomic::Ordering::SeqCst) {
            let Ok(Some(mut rq)) = server.recv_timeout(Duration::from_millis(250)) else { continue };
            let url = rq.url().to_string();
            let (path, query) = url.split_once('?').unwrap_or((url.as_str(), ""));
            let path = path.to_string();
            let header = |name: &str| {
                rq.headers().iter().find(|h| h.field.as_str().as_str().eq_ignore_ascii_case(name)).map(|h| h.value.as_str().to_string())
            };
            let https = header("X-Forwarded-Proto").is_some_and(|v| v.contains("https")) || header("Cf-Visitor").is_some_and(|v| v.contains("https"));
            let session = header("Cookie").and_then(|c| {
                c.split(';').map(str::trim).find_map(|kv| kv.strip_prefix(&format!("{COOKIE}=")).map(String::from))
            });

            let (status, ctype, body, mut headers): (u16, String, Vec<u8>, Vec<(String, String)>) = if path.starts_with("/api/") {
                // Basic CSRF guard: state-changing calls must come from our app.
                let method = rq.method().as_str().to_string();
                if method != "GET" && header("X-Requested-With").as_deref() != Some("bermuda") {
                    (403, "application/json".into(), br#"{"error":"forbidden"}"#.to_vec(), vec![])
                } else {
                    let mut body = Vec::new();
                    let _ = rq.as_reader().take(64 << 20).read_to_end(&mut body);
                    let (tx, rx) = std::sync::mpsc::channel();
                    let req = ApiRequest { method, path: path.clone(), query: parse_query(query), body, session, https };
                    if jobs.send_blocking(Job { req, reply: tx }).is_err() {
                        (503, "application/json".into(), br#"{"error":"unavailable"}"#.to_vec(), vec![])
                    } else {
                        match rx.recv_timeout(Duration::from_secs(30)) {
                            Ok(r) => (r.status, r.content_type, r.body, r.headers),
                            Err(_) => (504, "application/json".into(), br#"{"error":"timeout"}"#.to_vec(), vec![]),
                        }
                    }
                }
            } else {
                match path.as_str() {
                    "/" | "/index.html" | "/login" | "/items" | "/sales" | "/settings" => {
                        let html = if web_app_built() { index_html() } else { missing_app_html() };
                        (200, "text/html; charset=utf-8".into(), html.into_bytes(), vec![])
                    }
                    "/boot.js" => (200, "text/javascript".into(), boot_js().as_bytes().to_vec(), vec![]),
                    "/pkg/bermuda_web.js" => (200, "text/javascript".into(), WASM_JS.to_vec(), vec![]),
                    "/pkg/bermuda_web_bg.wasm" => (200, "application/wasm".into(), WASM_BIN.to_vec(), vec![]),
                    "/fonts/Roboto-Regular.ttf" => (200, "font/ttf".into(), ROBOTO_REGULAR.to_vec(), vec![]),
                    "/fonts/Roboto-Medium.ttf" => (200, "font/ttf".into(), ROBOTO_MEDIUM.to_vec(), vec![]),
                    "/fonts/Roboto-Bold.ttf" => (200, "font/ttf".into(), ROBOTO_BOLD.to_vec(), vec![]),
                    _ => (404, "text/plain".into(), b"Not found".to_vec(), vec![]),
                }
            };
            security_headers(&mut headers);
            let mut resp = tiny_http::Response::from_data(body).with_status_code(status);
            if let Ok(h) = tiny_http::Header::from_bytes("Content-Type", ctype.as_bytes()) {
                resp.add_header(h);
            }
            for (k, v) in headers {
                if let Ok(h) = tiny_http::Header::from_bytes(k.as_bytes(), v.as_bytes()) {
                    resp.add_header(h);
                }
            }
            let _ = rq.respond(resp);
        }
    });
    Ok(Server { stop, thread: Some(thread), port })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> Store {
        let d = std::env::temp_dir().join(format!("bpos-remote-{}-{}", std::process::id(), hex(&random_bytes::<4>())));
        let mut s = Store::open(d);
        s.settings.remote.username = "owner".into();
        s.settings.remote.password_hash = hash_password("s3cret-pass");
        s
    }

    fn req(method: &str, path: &str, body: &str, session: Option<&str>) -> ApiRequest {
        ApiRequest { method: method.into(), path: path.into(), query: HashMap::new(), body: body.into(), session: session.map(String::from), https: true }
    }

    fn login(st: &mut Store, ss: &mut Sessions) -> String {
        let r = handle(st, ss, &req("POST", "/api/login", r#"{"username":"owner","password":"s3cret-pass"}"#, None));
        assert_eq!(r.status, 200);
        let cookie = &r.headers.iter().find(|h| h.0 == "Set-Cookie").unwrap().1;
        assert!(cookie.contains("HttpOnly") && cookie.contains("Secure") && cookie.contains("SameSite=Strict"));
        cookie.split(';').next().unwrap().split('=').nth(1).unwrap().to_string()
    }

    #[test]
    fn passwords() {
        let h = hash_password("hello world");
        assert!(verify_password("hello world", &h));
        assert!(!verify_password("hello worlD", &h));
        assert!(!verify_password("x", "garbage"));
    }

    #[test]
    fn login_required_and_wrong_password() {
        let (mut st, mut ss) = (store(), Sessions::default());
        assert_eq!(handle(&mut st, &mut ss, &req("GET", "/api/items", "", None)).status, 401);
        assert_eq!(handle(&mut st, &mut ss, &req("GET", "/api/items", "", Some("forged"))).status, 401);
        let bad = handle(&mut st, &mut ss, &req("POST", "/api/login", r#"{"username":"owner","password":"nope"}"#, None));
        assert_eq!(bad.status, 401);
        for _ in 0..8 {
            handle(&mut st, &mut ss, &req("POST", "/api/login", r#"{"username":"owner","password":"nope"}"#, None));
        }
        assert_eq!(handle(&mut st, &mut ss, &req("POST", "/api/login", r#"{"username":"owner","password":"s3cret-pass"}"#, None)).status, 429);
    }

    #[test]
    fn items_settings_dashboard_export() {
        let (mut st, mut ss) = (store(), Sessions::default());
        let t = login(&mut st, &mut ss);
        let s = Some(t.as_str());
        let r = handle(&mut st, &mut ss, &req("POST", "/api/items", r#"{"name":"Potong rambut","price":75000,"note":"30 min"}"#, s));
        assert_eq!(r.status, 200);
        assert!(r.changed);
        let created: ItemDto = serde_json::from_slice(&r.body).unwrap();
        assert!(st.items.iter().any(|i| i.name == "Potong rambut" && i.price == 75_000));
        let r = handle(&mut st, &mut ss, &req("PUT", &format!("/api/items/{}", created.id), r#"{"name":"Potong","price":80000,"track_stock":true,"stock":7}"#, s));
        assert_eq!(r.status, 200);
        let it = st.items.iter().find(|i| i.id == created.id).unwrap();
        assert_eq!((it.price, it.stock), (80_000, 7));
        assert_eq!(handle(&mut st, &mut ss, &req("DELETE", &format!("/api/items/{}", created.id), "", s)).status, 200);
        assert!(!st.items.iter().any(|i| i.id == created.id));

        let r = handle(&mut st, &mut ss, &req("GET", "/api/config", "", s));
        let mut d: Value = serde_json::from_slice(&r.body).unwrap();
        d["store"]["name"] = json!("Toko Web");
        d["tax"]["percent"] = json!(11.0);
        let r = handle(&mut st, &mut ss, &req("PUT", "/api/config", &d.to_string(), s));
        assert_eq!(r.status, 200);
        assert_eq!(st.settings.store.name, "Toko Web");
        assert_eq!(st.settings.tax.percent, 11.0);
        assert!(!st.settings.remote.password_hash.is_empty(), "settings save must not wipe the password");

        let mut cart = Cart::default();
        cart.add(&st.items[0]);
        st.record_sale(&cart, 1_000_000, Payment::Cash).unwrap();
        let r = handle(&mut st, &mut ss, &req("GET", "/api/dashboard", "", s));
        let v: Value = serde_json::from_slice(&r.body).unwrap();
        assert_eq!(v["customers"], 1);
        assert!(v["revenue"].as_i64().unwrap() > 0);
        let r = handle(&mut st, &mut ss, &req("GET", "/api/export.xlsx", "", s));
        assert_eq!(r.status, 200);
        assert_eq!(&r.body[..2], b"PK");
    }

    #[test]
    fn config_secrets_and_pos_only_fields() {
        let (mut st, mut ss) = (store(), Sessions::default());
        st.settings.payments.midtrans.server_key = "SB-Mid-server-SECRET".into();
        st.settings.remote.enabled = true;
        st.settings.remote.port = 17865;
        let t = login(&mut st, &mut ss);
        let s = Some(t.as_str());
        let r = handle(&mut st, &mut ss, &req("GET", "/api/config", "", s));
        let text = String::from_utf8(r.body.clone()).unwrap();
        assert!(!text.contains("SECRET") && !text.contains("pbkdf2"), "secrets must not leave the POS");
        let mut v: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["_secrets"]["/payments/midtrans/server_key"], json!(true));
        assert_eq!(v["_secrets"]["/payments/doku/client_secret"], json!(false));
        // Empty secret keeps the old one; a new one replaces it.
        v["printer"]["copies"] = json!(2);
        v["remote"]["enabled"] = json!(false);
        v["remote"]["port"] = json!(80);
        v["remote"]["screen_enabled"] = json!(true);
        v["payments"]["doku"]["client_secret"] = json!("new-doku-secret");
        v["receipt"]["design"]["elements"][0]["font_size"] = json!(500.0);
        assert_eq!(handle(&mut st, &mut ss, &req("PUT", "/api/config", &v.to_string(), s)).status, 200);
        assert_eq!(st.settings.payments.midtrans.server_key, "SB-Mid-server-SECRET");
        assert_eq!(st.settings.payments.doku.client_secret, "new-doku-secret");
        assert_eq!(st.settings.printer.copies, 2);
        assert!(st.settings.remote.enabled && st.settings.remote.port == 17865 && !st.settings.remote.screen_enabled);
        assert_eq!(st.settings.receipt.design.elements[0].font_size, 72.0);
        // Bad token and bad types are refused.
        v["remote"]["tunnel_token"] = json!("not-a-token");
        assert_eq!(handle(&mut st, &mut ss, &req("PUT", "/api/config", &v.to_string(), s)).status, 400);
        assert_eq!(handle(&mut st, &mut ss, &req("PUT", "/api/config", r#"{"tax":{"percent":"lots"}}"#, s)).status, 400);
    }

    #[test]
    fn stock_images_receipt_backup_screen() {
        let (mut st, mut ss) = (store(), Sessions::default());
        let t = login(&mut st, &mut ss);
        let s = Some(t.as_str());
        let id = st.items[0].id;
        let r = handle(&mut st, &mut ss, &req("POST", "/api/stock", &format!(r#"{{"item_id":{id},"set":12,"note":"count"}}"#), s));
        assert_eq!(r.status, 200);
        let r = handle(&mut st, &mut ss, &req("POST", "/api/stock", &format!(r#"{{"item_id":{id},"delta":5,"restock":true}}"#), s));
        assert_eq!(r.status, 200);
        assert_eq!(st.items[0].stock, 17);
        let r = handle(&mut st, &mut ss, &req("GET", "/api/stock/moves", "", s));
        let moves: Value = serde_json::from_slice(&r.body).unwrap();
        assert_eq!(moves[0]["delta"], 5);
        assert_eq!(moves[0]["after"], 17);

        // Images: upload a real PNG, list, fetch, reject junk and path tricks.
        let mut png = vec![];
        image::RgbaImage::from_pixel(4, 4, image::Rgba([0, 0, 0, 255])).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let mut up = req("POST", "/api/images", "", s);
        up.body = png.clone();
        let r = handle(&mut st, &mut ss, &up);
        let name = serde_json::from_slice::<Value>(&r.body).unwrap()["name"].as_str().unwrap().to_string();
        assert!(name.ends_with(".png"));
        let r = handle(&mut st, &mut ss, &req("GET", &format!("/api/images/{name}"), "", s));
        assert_eq!(r.body, png);
        assert_eq!(handle(&mut st, &mut ss, &req("GET", "/api/images/..%2Fsettings.json", "", s)).status, 400);
        assert_eq!(handle(&mut st, &mut ss, &req("POST", "/api/images", "hello", s)).status, 400);

        // Receipt: preview renders a PNG, templates and new elements come back.
        let rc = serde_json::to_string(&st.settings.receipt).unwrap();
        let r = handle(&mut st, &mut ss, &req("POST", "/api/receipt/preview", &rc, s));
        assert_eq!(&r.body[1..4], b"PNG");
        let mut q = req("GET", "/api/receipt/element", "", s);
        q.query.insert("kind".into(), "Qr".into());
        let e: Element = serde_json::from_slice(&handle(&mut st, &mut ss, &q).body).unwrap();
        assert_eq!(e.kind, ElKind::Qr);
        let mut q = req("GET", "/api/receipt/template", "", s);
        q.query.insert("name".into(), "classic".into());
        q.query.insert("paper".into(), "Mm80".into());
        let d: ReceiptDesign = serde_json::from_slice(&handle(&mut st, &mut ss, &q).body).unwrap();
        assert_eq!(d.paper, PaperWidth::Mm80);

        // Backup round trip; web access settings stay out of the file and stay as they are.
        st.settings.remote.tunnel_token = "TOKEN-SHOULD-NOT-LEAK".into();
        let r = handle(&mut st, &mut ss, &req("GET", "/api/backup", "", s));
        let file = r.body.clone();
        assert!(!String::from_utf8_lossy(&file).contains("TOKEN-SHOULD-NOT-LEAK"));
        st.settings.store.name = "Changed".into();
        let mut imp = req("POST", "/api/backup", "", s);
        imp.body = file;
        assert_eq!(handle(&mut st, &mut ss, &imp).status, 200);
        assert_ne!(st.settings.store.name, "Changed");
        assert_eq!(st.settings.remote.tunnel_token, "TOKEN-SHOULD-NOT-LEAK");

        // Remote screen is refused until switched on in the POS.
        assert_eq!(handle(&mut st, &mut ss, &req("GET", "/api/screen/frame", "", s)).status, 403);
        st.settings.remote.screen_enabled = true;
        let r = handle(&mut st, &mut ss, &req("GET", "/api/screen/frame", "", s));
        assert!(r.later.is_some());
    }

    #[test]
    fn password_change_signs_out_others() {
        let (mut st, mut ss) = (store(), Sessions::default());
        let a = login(&mut st, &mut ss);
        let b = login(&mut st, &mut ss);
        let r = handle(&mut st, &mut ss, &req("POST", "/api/password", r#"{"current":"s3cret-pass","new":"newpass123"}"#, Some(&a)));
        assert_eq!(r.status, 200);
        assert_eq!(handle(&mut st, &mut ss, &req("GET", "/api/me", "", Some(&b))).status, 401);
        assert_eq!(handle(&mut st, &mut ss, &req("GET", "/api/me", "", Some(&a))).status, 200);
        assert!(verify_password("newpass123", &st.settings.remote.password_hash));
    }

    #[test]
    fn ranges_from_query() {
        let mut q = HashMap::new();
        q.insert("range".to_string(), "custom".to_string());
        q.insert("from".to_string(), "2026-12-01".to_string());
        q.insert("to".to_string(), "2026-12-05".to_string());
        assert!(matches!(parse_range(&q), Range::Custom(..)));
        q.insert("range".to_string(), "lastmonth".to_string());
        assert_eq!(parse_range(&q), Range::LastMonth);
    }

    #[test]
    fn serves_over_http() {
        let port = 18000 + (std::process::id() % 1000) as u16;
        let (tx, _rx) = async_channel::unbounded::<Job>();
        let _srv = start(port, tx).unwrap();
        let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        use std::io::Write;
        s.write_all(b"GET / HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n").unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        assert!(out.starts_with("HTTP/1.1 200"));
        assert!(out.contains("Content-Security-Policy"));
    }
}
