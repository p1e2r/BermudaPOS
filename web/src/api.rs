//! Calls to the POS's `/api/*` endpoints.

use gloo_net::http::{Request, RequestBuilder};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub enum ApiError {
    /// Not signed in (or the session ended).
    Login,
    /// The server answered with an error code like "wrong_password".
    Code(u16, String),
    /// Couldn't reach the POS.
    Network,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Currency {
    pub symbol: String,
    pub decimals: u8,
    pub dot_thousands: bool,
}

impl Currency {
    pub fn fmt(&self, minor: i64) -> String {
        let neg = minor < 0;
        let v = minor.unsigned_abs();
        let scale = 10u64.pow(self.decimals as u32);
        let (whole, frac) = (v / scale, v % scale);
        let (th, dec) = if self.dot_thousands { ('.', ',') } else { (',', '.') };
        let digits = whole.to_string();
        let mut grouped = String::new();
        for (i, c) in digits.chars().enumerate() {
            if i > 0 && (digits.len() - i) % 3 == 0 {
                grouped.push(th);
            }
            grouped.push(c);
        }
        let mut s = format!("{}{}{}", if neg { "-" } else { "" }, self.symbol, grouped);
        if self.decimals > 0 {
            s.push(dec);
            s.push_str(&format!("{:0width$}", frac, width = self.decimals as usize));
        }
        s
    }

    pub fn scale(&self) -> i64 {
        10i64.pow(self.decimals as u32)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct ScreenInfo {
    pub supported: bool,
    pub enabled: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Me {
    pub username: String,
    pub language: String,
    pub store_name: String,
    pub currency: Currency,
    pub version: String,
    pub screen: ScreenInfo,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Item {
    pub id: u64,
    pub name: String,
    pub note: String,
    pub price: i64,
    pub sku: String,
    pub track_stock: bool,
    pub stock: i64,
    pub low_stock: i64,
}

#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Chart {
    pub labels: Vec<String>,
    pub values: Vec<i64>,
}

#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Top {
    pub name: String,
    pub qty: i64,
    pub revenue: i64,
}

#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Low {
    pub name: String,
    pub stock: i64,
}

#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Recent {
    pub no: String,
    pub time: String,
    pub items: String,
    pub payment: String,
    pub total: i64,
}

#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Dashboard {
    pub range_label: String,
    pub currency: Currency,
    pub revenue: i64,
    pub customers: i64,
    pub average: i64,
    pub items_sold: i64,
    pub discounts: i64,
    pub cash: i64,
    pub qris: i64,
    pub chart: Chart,
    pub top: Vec<Top>,
    pub low_stock: Vec<Low>,
    pub recent: Vec<Recent>,
}

async fn check(resp: gloo_net::http::Response) -> Result<gloo_net::http::Response, ApiError> {
    let status = resp.status();
    if status == 401 {
        let v: Value = resp.json().await.unwrap_or_default();
        let code = v["error"].as_str().unwrap_or("").to_string();
        return Err(if code == "wrong_login" { ApiError::Code(401, code) } else { ApiError::Login });
    }
    if !(200..300).contains(&status) {
        let v: Value = resp.json().await.unwrap_or_default();
        return Err(ApiError::Code(status, v["error"].as_str().unwrap_or("error").to_string()));
    }
    Ok(resp)
}

/// Upload raw bytes (images, backups).
pub async fn post_bytes(url: &str, bytes: &[u8]) -> Result<Value, ApiError> {
    let arr = js_sys::Uint8Array::from(bytes);
    let req = with_headers(Request::post(url)).header("Content-Type", "application/octet-stream").body(arr).map_err(|_| ApiError::Network)?;
    let resp = check(req.send().await.map_err(|_| ApiError::Network)?).await?;
    resp.json::<Value>().await.map_err(|_| ApiError::Network)
}

/// A binary response (PNG/JPEG) as an object URL for <img>, with its headers.
/// `None` for 204 (nothing new).
pub async fn fetch_image(url: &str, json_body: Option<&Value>) -> Result<Option<(String, gloo_net::http::Headers)>, ApiError> {
    let req = match json_body {
        Some(b) => with_headers(Request::post(url)).json(b).map_err(|_| ApiError::Network)?,
        None => with_headers(Request::get(url)).build().map_err(|_| ApiError::Network)?,
    };
    let resp = req.send().await.map_err(|_| ApiError::Network)?;
    if resp.status() == 204 {
        return Ok(None);
    }
    let resp = check(resp).await?;
    let headers = resp.headers();
    let ctype = headers.get("content-type").unwrap_or_else(|| "image/png".into());
    let bytes = resp.binary().await.map_err(|_| ApiError::Network)?;
    let arr = js_sys::Uint8Array::from(bytes.as_slice());
    let parts = js_sys::Array::of1(&arr);
    let opts = web_sys::BlobPropertyBag::new();
    opts.set_type(&ctype);
    let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &opts).map_err(|_| ApiError::Network)?;
    let url = web_sys::Url::create_object_url_with_blob(&blob).map_err(|_| ApiError::Network)?;
    Ok(Some((url, headers)))
}

async fn send<T: DeserializeOwned>(req: Result<Request, gloo_net::Error>) -> Result<T, ApiError> {
    let req = req.map_err(|_| ApiError::Network)?;
    let resp = req.send().await.map_err(|_| ApiError::Network)?;
    let status = resp.status();
    if status == 401 {
        let v: Value = resp.json().await.unwrap_or_default();
        let code = v["error"].as_str().unwrap_or("").to_string();
        return Err(if code == "wrong_login" { ApiError::Code(401, code) } else { ApiError::Login });
    }
    if !(200..300).contains(&status) {
        let v: Value = resp.json().await.unwrap_or_default();
        return Err(ApiError::Code(status, v["error"].as_str().unwrap_or("error").to_string()));
    }
    resp.json::<T>().await.map_err(|_| ApiError::Network)
}

fn with_headers(b: RequestBuilder) -> RequestBuilder {
    b.header("X-Requested-With", "bermuda")
}

pub async fn get<T: DeserializeOwned>(url: &str) -> Result<T, ApiError> {
    send(with_headers(Request::get(url)).build()).await
}

pub async fn post<T: DeserializeOwned>(url: &str, body: &impl Serialize) -> Result<T, ApiError> {
    send(with_headers(Request::post(url)).json(body)).await
}

pub async fn put<T: DeserializeOwned>(url: &str, body: &impl Serialize) -> Result<T, ApiError> {
    send(with_headers(Request::put(url)).json(body)).await
}

pub async fn delete(url: &str) -> Result<Value, ApiError> {
    send(with_headers(Request::delete(url)).build()).await
}

/// Query string for a range choice ("today", … or custom dates).
pub fn range_query(range: &str, from: &str, to: &str) -> String {
    if range == "custom" { format!("range=custom&from={from}&to={to}") } else { format!("range={range}") }
}
