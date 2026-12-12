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
    pub body: String,
    pub session: Option<String>,
    pub https: bool,
}

#[derive(Clone, Debug)]
pub struct ApiResponse {
    pub status: u16,
    pub content_type: String,
    pub body: Vec<u8>,
    pub headers: Vec<(String, String)>,
    /// The store changed: the POS window should refresh.
    pub changed: bool,
}

impl ApiResponse {
    fn json(status: u16, v: Value) -> Self {
        Self { status, content_type: "application/json".into(), body: v.to_string().into_bytes(), headers: vec![], changed: false }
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

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct SettingsDto {
    pub language: String,
    pub store_name: String,
    pub address: String,
    pub phone: String,
    pub footer: String,
    pub currency_symbol: String,
    pub decimals: u8,
    pub dot_thousands: bool,
    pub tax_percent: f64,
    pub tax_inclusive: bool,
    pub tax_label: String,
    pub discount_presets: Vec<f32>,
    pub max_discount: f32,
    pub cash_enabled: bool,
    pub gateway: String,
    pub production: bool,
    pub receipt_prefix: String,
    pub block_out_of_stock: bool,
}

fn currency_json(c: &Currency) -> Value {
    json!({ "symbol": c.symbol, "decimals": c.decimals, "dot_thousands": c.separators == SeparatorStyle::DotThousands })
}

fn gateway_code(g: QrisGateway) -> &'static str {
    match g {
        QrisGateway::None => "none",
        QrisGateway::Doku => "doku",
        QrisGateway::Midtrans => "midtrans",
        QrisGateway::Netzme => "netzme",
    }
}

fn settings_dto(s: &Settings) -> SettingsDto {
    SettingsDto {
        language: s.language.clone(),
        store_name: s.store.name.clone(),
        address: s.store.address.clone(),
        phone: s.store.phone.clone(),
        footer: s.store.footer.clone(),
        currency_symbol: s.currency.symbol.clone(),
        decimals: s.currency.decimals,
        dot_thousands: s.currency.separators == SeparatorStyle::DotThousands,
        tax_percent: s.tax.percent,
        tax_inclusive: s.tax.inclusive,
        tax_label: s.tax.label.clone(),
        discount_presets: s.discounts.presets.clone(),
        max_discount: s.discounts.max_pct,
        cash_enabled: s.payments.cash_enabled,
        gateway: gateway_code(s.payments.gateway).into(),
        production: s.payments.production,
        receipt_prefix: s.receipt.receipt_prefix.clone(),
        block_out_of_stock: s.inventory.block_out_of_stock,
    }
}

fn apply_settings(s: &mut Settings, d: &SettingsDto) {
    if d.language == "en" || d.language == "id" {
        s.language = d.language.clone();
    }
    s.store.name = d.store_name.trim().to_string();
    s.store.address = d.address.trim().to_string();
    s.store.phone = d.phone.trim().to_string();
    s.store.footer = d.footer.trim().to_string();
    s.currency.symbol = d.currency_symbol.trim().to_string();
    s.currency.decimals = if d.decimals == 2 { 2 } else { 0 };
    s.currency.separators = if d.dot_thousands { SeparatorStyle::DotThousands } else { SeparatorStyle::CommaThousands };
    s.tax.percent = d.tax_percent.clamp(0.0, 100.0);
    s.tax.inclusive = d.tax_inclusive;
    s.tax.label = d.tax_label.trim().to_string();
    s.discounts.presets = d.discount_presets.iter().copied().filter(|v| *v > 0.0 && *v <= 100.0).take(8).collect();
    s.discounts.max_pct = d.max_discount.clamp(0.0, 100.0);
    s.payments.cash_enabled = d.cash_enabled;
    s.payments.gateway = match d.gateway.as_str() {
        "doku" => QrisGateway::Doku,
        "midtrans" => QrisGateway::Midtrans,
        "netzme" => QrisGateway::Netzme,
        _ => QrisGateway::None,
    };
    s.payments.production = d.production;
    s.receipt.receipt_prefix = d.receipt_prefix.trim().to_string();
    s.inventory.block_out_of_stock = d.block_out_of_stock;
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
        let Ok(l) = serde_json::from_str::<Login>(&req.body) else { return ApiResponse::err(400, "bad_request") };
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
        })),
        ("GET", "/api/dashboard") => ApiResponse::ok(dashboard(store, parse_range(&req.query))),
        ("GET", "/api/items") => ApiResponse::ok(json!(store.items.iter().map(item_dto).collect::<Vec<_>>())),
        ("POST", "/api/items") | ("PUT", _) if m == "POST" || item_id.is_some() => {
            let Ok(d) = serde_json::from_str::<ItemDto>(&req.body) else { return ApiResponse::err(400, "bad_request") };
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
        ("GET", "/api/settings") => ApiResponse::ok(json!(settings_dto(&store.settings))),
        ("PUT", "/api/settings") => {
            let Ok(d) = serde_json::from_str::<SettingsDto>(&req.body) else { return ApiResponse::err(400, "bad_request") };
            apply_settings(&mut store.settings, &d);
            if store.save_settings().is_err() {
                return ApiResponse::err(500, "save_failed");
            }
            ApiResponse::ok(json!(settings_dto(&store.settings))).changed()
        }
        ("POST", "/api/password") => {
            #[derive(Deserialize)]
            struct Pw {
                current: String,
                new: String,
                #[serde(default)]
                username: String,
            }
            let Ok(p) = serde_json::from_str::<Pw>(&req.body) else { return ApiResponse::err(400, "bad_request") };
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
                    ApiResponse {
                        status: 200,
                        content_type: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet".into(),
                        body: b,
                        headers: vec![("Content-Disposition".into(), format!("attachment; filename=\"{name}\""))],
                        changed: false,
                    }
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
        "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; font-src 'self'; connect-src 'self'; frame-ancestors 'none'".into(),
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
                    let mut body = String::new();
                    let _ = rq.as_reader().take(2 << 20).read_to_string(&mut body);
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

        let r = handle(&mut st, &mut ss, &req("GET", "/api/settings", "", s));
        let mut d: SettingsDto = serde_json::from_slice(&r.body).unwrap();
        d.store_name = "Toko Web".into();
        d.tax_percent = 11.0;
        let r = handle(&mut st, &mut ss, &req("PUT", "/api/settings", &serde_json::to_string(&d).unwrap(), s));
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
