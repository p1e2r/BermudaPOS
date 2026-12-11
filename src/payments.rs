//! Dynamic QRIS through DOKU, Midtrans or Netzme.
//!
//! * DOKU and Netzme use Bank Indonesia's SNAP standard: a B2B access token
//!   (RSA-SHA256 signature over `clientId|timestamp`), then HMAC-SHA512 signed
//!   `qr-mpm-generate` / `qr-mpm-query` calls.
//! * Midtrans uses its Core API: `POST /v2/charge` with `payment_type: qris`,
//!   then `GET /v2/{order_id}/status`.
//!
//! Every call here is blocking; the UI runs them on a background thread.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use hmac::{KeyInit, Mac};
use serde_json::{Value, json};
use sha2::{Digest, Sha256, Sha512};

use crate::model::{Currency, PaymentSettings, QrisGateway, SnapCredentials};

/// A QR shown to the customer, waiting to be paid.
#[derive(Clone, Debug)]
pub struct QrisCharge {
    pub gateway: QrisGateway,
    /// Our order id (partnerReferenceNo / order_id).
    pub order_id: String,
    /// The gateway's id (referenceNo / transaction_id).
    pub reference: String,
    /// Raw QRIS payload to render as a QR code.
    pub qr_string: String,
    pub amount: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PayStatus {
    Pending,
    Paid,
    Failed(String),
}

fn agent() -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).build();
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .http_status_as_error(false)
        .tls_config(tls)
        .build()
        .into()
}

fn now_ts() -> String {
    chrono::Local::now().format("%Y-%m-%dT%H:%M:%S%:z").to_string()
}

/// Amount as SNAP wants it: "58000.00".
pub fn snap_amount(minor: i64, c: &Currency) -> String {
    let scale = 10i64.pow(c.decimals as u32);
    format!("{}.{:02}", minor / scale, if c.decimals == 2 { minor % scale } else { 0 })
}

pub fn create(p: &PaymentSettings, cur: &Currency, order_id: &str, amount: i64) -> Result<QrisCharge> {
    match p.gateway {
        QrisGateway::None => bail!("QRIS is turned off. Pick a gateway in Settings → Payments."),
        QrisGateway::Midtrans => midtrans_create(p, order_id, amount, cur),
        QrisGateway::Doku => snap_create(QrisGateway::Doku, &p.doku, p, cur, order_id, amount),
        QrisGateway::Netzme => snap_create(QrisGateway::Netzme, &p.netzme, p, cur, order_id, amount),
    }
}

pub fn status(p: &PaymentSettings, c: &QrisCharge) -> Result<PayStatus> {
    match c.gateway {
        QrisGateway::None => Ok(PayStatus::Failed("No gateway".into())),
        QrisGateway::Midtrans => midtrans_status(p, c),
        QrisGateway::Doku => snap_status(&p.doku, p, c),
        QrisGateway::Netzme => snap_status(&p.netzme, p, c),
    }
}

/// Best-effort cancel when the cashier backs out (Midtrans only; SNAP QRs just expire).
pub fn cancel(p: &PaymentSettings, c: &QrisCharge) {
    if c.gateway == QrisGateway::Midtrans {
        let _ = agent()
            .post(&format!("{}/v2/{}/cancel", midtrans_base(p), c.order_id))
            .header("Authorization", &midtrans_auth(p))
            .header("Accept", "application/json")
            .send_empty();
    }
}

// ---------------------------------------------------------------- Midtrans

fn midtrans_base(p: &PaymentSettings) -> &'static str {
    if p.production { "https://api.midtrans.com" } else { "https://api.sandbox.midtrans.com" }
}

fn midtrans_auth(p: &PaymentSettings) -> String {
    format!("Basic {}", B64.encode(format!("{}:", p.midtrans.server_key.trim())))
}

fn midtrans_create(p: &PaymentSettings, order_id: &str, amount: i64, cur: &Currency) -> Result<QrisCharge> {
    if p.midtrans.server_key.trim().is_empty() {
        bail!("Enter your Midtrans server key in Settings → Payments.");
    }
    // Midtrans takes whole rupiah.
    let gross = amount / 10i64.pow(cur.decimals as u32);
    let acquirer = if p.midtrans.acquirer.trim().is_empty() { "gopay" } else { p.midtrans.acquirer.trim() };
    let body = json!({
        "payment_type": "qris",
        "transaction_details": { "order_id": order_id, "gross_amount": gross },
        "qris": { "acquirer": acquirer },
        "custom_expiry": { "expiry_duration": p.expiry_minutes.max(1), "unit": "minute" }
    });
    let mut resp = agent()
        .post(&format!("{}/v2/charge", midtrans_base(p)))
        .header("Authorization", &midtrans_auth(p))
        .header("Accept", "application/json")
        .send_json(&body)
        .context("Can't reach Midtrans")?;
    let v: Value = resp.body_mut().read_json().context("Bad response from Midtrans")?;
    let code = v["status_code"].as_str().unwrap_or("");
    let qr = v["qr_string"].as_str().unwrap_or("");
    if !code.starts_with('2') || qr.is_empty() {
        bail!("Midtrans: {}", v["status_message"].as_str().unwrap_or("charge failed"));
    }
    Ok(QrisCharge {
        gateway: QrisGateway::Midtrans,
        order_id: order_id.into(),
        reference: v["transaction_id"].as_str().unwrap_or("").into(),
        qr_string: qr.into(),
        amount,
    })
}

fn midtrans_status(p: &PaymentSettings, c: &QrisCharge) -> Result<PayStatus> {
    let mut resp = agent()
        .get(&format!("{}/v2/{}/status", midtrans_base(p), c.order_id))
        .header("Authorization", &midtrans_auth(p))
        .header("Accept", "application/json")
        .call()
        .context("Can't reach Midtrans")?;
    let v: Value = resp.body_mut().read_json()?;
    Ok(midtrans_parse_status(&v))
}

pub fn midtrans_parse_status(v: &Value) -> PayStatus {
    match v["transaction_status"].as_str().unwrap_or("") {
        "settlement" | "capture" => PayStatus::Paid,
        "pending" | "" => PayStatus::Pending,
        other => PayStatus::Failed(format!("Payment {other}")),
    }
}

// ---------------------------------------------------------------- BI SNAP (DOKU / Netzme)

struct CachedToken {
    key: String,
    token: String,
    until: Instant,
}

static TOKEN: Mutex<Option<CachedToken>> = Mutex::new(None);

fn snap_base(c: &SnapCredentials, p: &PaymentSettings) -> Result<String> {
    let url = if p.production { &c.production_url } else { &c.sandbox_url };
    let url = url.trim().trim_end_matches('/');
    if url.is_empty() {
        bail!(
            "Enter the {} base URL in Settings → Payments.",
            if p.production { "production" } else { "sandbox" }
        );
    }
    Ok(url.to_string())
}

/// RSA-SHA256 over `clientId|timestamp`, base64. Accepts PKCS#8 or PKCS#1 PEM.
pub fn asymmetric_signature(private_key_pem: &str, client_id: &str, ts: &str) -> Result<String> {
    use rsa::pkcs1::DecodeRsaPrivateKey;
    use rsa::pkcs8::DecodePrivateKey;
    let pem = private_key_pem.trim();
    let key = rsa::PrivateKey::from_pkcs8_pem(pem)
        .or_else(|_| rsa::PrivateKey::from_pkcs1_pem(pem))
        .map_err(|_| anyhow!("Your private key isn't a valid RSA PEM key."))?;
    let sig = key
        .pkcs1v15_sign::<Sha256>(format!("{client_id}|{ts}").as_bytes())
        .map_err(|e| anyhow!("Signing failed: {e}"))?;
    Ok(B64.encode(sig.as_ref() as &[u8]))
}

/// HMAC-SHA512 over `METHOD:path:token:hex(sha256(body)):timestamp`, base64.
pub fn symmetric_signature(secret: &str, method: &str, path: &str, token: &str, body: &str, ts: &str) -> String {
    let body_hash = hex(&Sha256::digest(body.as_bytes()));
    let to_sign = format!("{method}:{path}:{token}:{body_hash}:{ts}");
    let mut mac = hmac::Hmac::<Sha512>::new_from_slice(secret.as_bytes()).expect("any key length works");
    mac.update(to_sign.as_bytes());
    B64.encode(mac.finalize().into_bytes())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn snap_token(c: &SnapCredentials, p: &PaymentSettings) -> Result<String> {
    let base = snap_base(c, p)?;
    let key = format!("{base}|{}", c.client_id);
    if let Some(t) = TOKEN.lock().unwrap().as_ref() {
        if t.key == key && t.until > Instant::now() {
            return Ok(t.token.clone());
        }
    }
    if c.client_id.trim().is_empty() || c.private_key_pem.trim().is_empty() {
        bail!("Enter the client ID and private key in Settings → Payments.");
    }
    let ts = now_ts();
    let sig = asymmetric_signature(&c.private_key_pem, c.client_id.trim(), &ts)?;
    let mut resp = agent()
        .post(&format!("{base}{}", c.token_path))
        .header("X-CLIENT-KEY", c.client_id.trim())
        .header("X-TIMESTAMP", &ts)
        .header("X-SIGNATURE", &sig)
        .send_json(json!({ "grantType": "client_credentials" }))
        .context("Can't reach the payment gateway")?;
    let v: Value = resp.body_mut().read_json().context("Bad token response")?;
    let token = v["accessToken"].as_str().unwrap_or("").to_string();
    if token.is_empty() {
        bail!("Access token refused: {}", v["responseMessage"].as_str().unwrap_or("unknown error"));
    }
    let secs = v["expiresIn"].as_u64().or_else(|| v["expiresIn"].as_str().and_then(|s| s.parse().ok())).unwrap_or(900);
    *TOKEN.lock().unwrap() = Some(CachedToken {
        key,
        token: token.clone(),
        until: Instant::now() + Duration::from_secs(secs.saturating_sub(60).max(30)),
    });
    Ok(token)
}

fn snap_post(c: &SnapCredentials, p: &PaymentSettings, path: &str, body: &Value) -> Result<Value> {
    let base = snap_base(c, p)?;
    let token = snap_token(c, p)?;
    let ts = now_ts();
    let body_str = serde_json::to_string(body)?; // minified
    let sig = symmetric_signature(c.client_secret.trim(), "POST", path, &token, &body_str, &ts);
    let external_id = format!("{}{:04}", chrono::Local::now().format("%H%M%S%f"), std::process::id() % 10_000);
    let mut resp = agent()
        .post(&format!("{base}{path}"))
        .header("Content-Type", "application/json")
        .header("Authorization", &format!("Bearer {token}"))
        .header("X-TIMESTAMP", &ts)
        .header("X-SIGNATURE", &sig)
        .header("X-PARTNER-ID", c.client_id.trim())
        .header("X-EXTERNAL-ID", &external_id)
        .header("CHANNEL-ID", c.channel_id.trim())
        .send(body_str)
        .context("Can't reach the payment gateway")?;
    if resp.status().as_u16() == 401 {
        *TOKEN.lock().unwrap() = None;
    }
    resp.body_mut().read_json().context("Bad response from the payment gateway")
}

fn snap_create(
    gw: QrisGateway,
    c: &SnapCredentials,
    p: &PaymentSettings,
    cur: &Currency,
    order_id: &str,
    amount: i64,
) -> Result<QrisCharge> {
    if c.merchant_id.trim().is_empty() {
        bail!("Enter your {} merchant ID in Settings → Payments.", gw.label());
    }
    let valid = (chrono::Local::now() + chrono::Duration::minutes(p.expiry_minutes.max(1) as i64))
        .format("%Y-%m-%dT%H:%M:%S%:z")
        .to_string();
    let mut body = json!({
        "partnerReferenceNo": order_id,
        "amount": { "value": snap_amount(amount, cur), "currency": "IDR" },
        "merchantId": c.merchant_id.trim(),
        "terminalId": c.terminal_id.trim(),
        "validityPeriod": valid,
        "additionalInfo": { "postalCode": c.postal_code.trim(), "feeType": "1" }
    });
    if !c.store_id.trim().is_empty() {
        body["storeId"] = json!(c.store_id.trim());
    }
    let v = snap_post(c, p, &c.generate_path, &body)?;
    let code = v["responseCode"].as_str().unwrap_or("");
    let qr = v["qrContent"].as_str().unwrap_or("");
    if !code.starts_with("200") || qr.is_empty() {
        bail!("{}: {} ({code})", gw.label(), v["responseMessage"].as_str().unwrap_or("generate failed"));
    }
    Ok(QrisCharge {
        gateway: gw,
        order_id: order_id.into(),
        reference: v["referenceNo"].as_str().unwrap_or("").into(),
        qr_string: qr.into(),
        amount,
    })
}

fn snap_status(c: &SnapCredentials, p: &PaymentSettings, ch: &QrisCharge) -> Result<PayStatus> {
    let body = json!({
        "originalReferenceNo": ch.reference,
        "originalPartnerReferenceNo": ch.order_id,
        "serviceCode": "47",
        "merchantId": c.merchant_id.trim(),
    });
    let v = snap_post(c, p, &c.query_path, &body)?;
    Ok(snap_parse_status(&v))
}

/// SNAP latestTransactionStatus: 00 success, 01 initiated, 02 paying, 03 pending,
/// 04 refunded, 05 cancelled, 06 failed, 07 not found.
pub fn snap_parse_status(v: &Value) -> PayStatus {
    match v["latestTransactionStatus"].as_str().unwrap_or("") {
        "00" => PayStatus::Paid,
        "" | "01" | "02" | "03" | "07" => PayStatus::Pending,
        "04" => PayStatus::Failed("Refunded".into()),
        "05" => PayStatus::Failed("Cancelled".into()),
        _ => PayStatus::Failed(
            v["transactionStatusDesc"].as_str().unwrap_or("Payment failed").to_string(),
        ),
    }
}

/// QR modules (true = dark) for drawing on screen.
pub fn qr_matrix(payload: &str) -> Result<(usize, Vec<bool>)> {
    let code = qrcode::QrCode::with_error_correction_level(payload.as_bytes(), qrcode::EcLevel::M)
        .map_err(|e| anyhow!("Can't draw QR: {e}"))?;
    let w = code.width();
    let cells = code.to_colors().into_iter().map(|c| c == qrcode::Color::Dark).collect();
    Ok((w, cells))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts() {
        let idr = Currency::default();
        assert_eq!(snap_amount(58_000, &idr), "58000.00");
    }

    #[test]
    fn hmac_signature_is_stable() {
        let a = symmetric_signature("secret", "POST", "/p", "tok", "{\"a\":1}", "2026-01-01T00:00:00+07:00");
        let b = symmetric_signature("secret", "POST", "/p", "tok", "{\"a\":1}", "2026-01-01T00:00:00+07:00");
        assert_eq!(a, b);
        assert_eq!(B64.decode(a).unwrap().len(), 64);
    }

    #[test]
    fn rsa_signature_round_trip() {
        use rsa::Generate;
        use rsa::pkcs8::{EncodePrivateKey, LineEnding};
        let key = rsa::PrivateKey::generate();
        let pem = key.to_pkcs8_pem(LineEnding::LF).unwrap();
        let sig = asymmetric_signature(&pem, "BRN-1", "2026-01-01T00:00:00+07:00").unwrap();
        let raw = B64.decode(sig).unwrap();
        key.to_public_key()
            .pkcs1v15_verify::<Sha256>(b"BRN-1|2026-01-01T00:00:00+07:00", &raw)
            .unwrap();
        assert!(asymmetric_signature("not a key", "x", "y").is_err());
    }

    #[test]
    fn statuses() {
        assert_eq!(snap_parse_status(&json!({"latestTransactionStatus":"00"})), PayStatus::Paid);
        assert_eq!(snap_parse_status(&json!({"latestTransactionStatus":"03"})), PayStatus::Pending);
        assert!(matches!(snap_parse_status(&json!({"latestTransactionStatus":"06"})), PayStatus::Failed(_)));
        assert_eq!(midtrans_parse_status(&json!({"transaction_status":"settlement"})), PayStatus::Paid);
        assert_eq!(midtrans_parse_status(&json!({"transaction_status":"pending"})), PayStatus::Pending);
        assert!(matches!(midtrans_parse_status(&json!({"transaction_status":"expire"})), PayStatus::Failed(_)));
    }

    #[test]
    fn qr_draws() {
        let (w, cells) = qr_matrix("00020101021226620014COM.GO-JEK.WWW").unwrap();
        assert_eq!(cells.len(), w * w);
    }
}
