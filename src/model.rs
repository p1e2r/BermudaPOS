//! Plain data types: items, settings, cart and sales. No UI code here.

use serde::{Deserialize, Serialize};

use crate::i18n::tr;

/// A product or service on the sell screen.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Item {
    pub id: u64,
    pub name: String,
    /// Price in minor units (whole rupiah when `decimals == 0`).
    /// 0 means "open price": the cashier types the amount when selling.
    pub price: i64,
    /// An emoji or a short text (1-3 chars) shown on the tile.
    pub icon: String,
    /// Tile colour as 0xRRGGBB.
    pub color: u32,
    /// Optional second line on the tile, e.g. "30 min" or "Large".
    #[serde(default)]
    pub note: String,
    /// Optional code (SKU) shown in inventory and exports.
    #[serde(default)]
    pub sku: String,
    /// When true, stock is counted and deducted on every sale.
    #[serde(default)]
    pub track_stock: bool,
    #[serde(default)]
    pub stock: i64,
    /// Warn when stock is at or below this level.
    #[serde(default)]
    pub low_stock: i64,
}

impl Item {
    pub fn stock_state(&self) -> StockState {
        if !self.track_stock {
            StockState::Untracked
        } else if self.stock <= 0 {
            StockState::Out
        } else if self.stock <= self.low_stock {
            StockState::Low
        } else {
            StockState::Ok
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StockState {
    Untracked,
    Ok,
    Low,
    Out,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum StockReason {
    Sale,
    Restock,
    Adjust,
}

impl StockReason {
    pub fn label(self) -> &'static str {
        match self {
            StockReason::Sale => tr("Sale"),
            StockReason::Restock => tr("Restock"),
            StockReason::Adjust => tr("Adjustment"),
        }
    }
}

/// One change to an item's stock level.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct StockMove {
    pub timestamp: String,
    pub item_id: u64,
    pub item_name: String,
    pub delta: i64,
    pub stock_after: i64,
    pub reason: StockReason,
    /// Receipt number for sales, free text otherwise.
    #[serde(default)]
    pub note: String,
}

pub const TILE_COLORS: &[u32] = &[
    0xff5a1f, 0xf59e0b, 0x22c55e, 0x14b8a6, 0x3b82f6, 0x6366f1, 0xa855f7, 0xec4899, 0xef4444,
    0x64748b,
];

pub const ICON_PRESETS: &[&str] = &[
    "☕", "🍵", "🧋", "🥤", "🧃", "🍺", "🍔", "🍟", "🍕", "🍜", "🍛", "🍚", "🍗", "🥪", "🥐", "🍰",
    "🍩", "🍪", "🍦", "🍎", "✂️", "💇", "💅", "🧼", "🧺", "🚗", "🔧", "🧾", "📦", "📸", "🎁", "⭐",
];

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum SeparatorStyle {
    /// 1.000.000,00 (Indonesia, most of Europe)
    #[default]
    DotThousands,
    /// 1,000,000.00 (US/UK)
    CommaThousands,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Currency {
    pub symbol: String,
    /// 0 or 2.
    pub decimals: u8,
    pub separators: SeparatorStyle,
}

impl Default for Currency {
    fn default() -> Self {
        Self { symbol: "Rp".into(), decimals: 0, separators: SeparatorStyle::DotThousands }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct StoreInfo {
    pub name: String,
    pub address: String,
    pub phone: String,
    pub footer: String,
}

impl Default for StoreInfo {
    fn default() -> Self {
        Self {
            name: tr("My Store").into(),
            address: String::new(),
            phone: String::new(),
            footer: tr("Thank you for your visit!").into(),
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

/// What a receipt element shows.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum ElKind {
    /// Free text with {placeholders}.
    Text,
    /// Store logo; prints the store name instead when no logo is set.
    Logo,
    /// Any picture from the Images library.
    Image,
    StoreName,
    Address,
    Phone,
    DateTime,
    ReceiptNo,
    /// The item list: name on the left, price on the right.
    Items,
    ItemCount,
    Subtotal,
    /// Whole-order discount and line savings (hidden when none).
    Discount,
    Tax,
    Total,
    PaymentMethod,
    /// Amount the customer handed over (cash only).
    Paid,
    /// Change (cash only; hidden when there's none).
    Change,
    /// QRIS reference (hidden for cash).
    Reference,
    Line,
    Box,
    /// QR code of `text` ({placeholders} allowed).
    Qr,
    /// CODE128 barcode of `text` ({receipt} by default).
    Barcode,
}

impl ElKind {
    pub const PALETTE: &'static [ElKind] = &[
        ElKind::Text, ElKind::Logo, ElKind::Image, ElKind::StoreName, ElKind::Address, ElKind::Phone,
        ElKind::Items, ElKind::Total, ElKind::PaymentMethod, ElKind::Paid, ElKind::Change,
        ElKind::Subtotal, ElKind::Discount, ElKind::Tax, ElKind::ItemCount, ElKind::DateTime, ElKind::ReceiptNo,
        ElKind::Reference, ElKind::Line, ElKind::Box, ElKind::Qr, ElKind::Barcode,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ElKind::Text => tr("Text"),
            ElKind::Logo => tr("Logo"),
            ElKind::Image => tr("Image"),
            ElKind::StoreName => tr("Store name"),
            ElKind::Address => tr("Address"),
            ElKind::Phone => tr("Phone"),
            ElKind::DateTime => tr("Date & time"),
            ElKind::ReceiptNo => tr("Receipt number"),
            ElKind::Items => tr("Items & prices"),
            ElKind::ItemCount => tr("Number of items"),
            ElKind::Subtotal => tr("Subtotal"),
            ElKind::Discount => tr("Discount"),
            ElKind::Tax => tr("Tax"),
            ElKind::Total => tr("Total"),
            ElKind::PaymentMethod => tr("Payment method"),
            ElKind::Paid => tr("Paid by customer"),
            ElKind::Change => tr("Change"),
            ElKind::Reference => tr("QRIS reference"),
            ElKind::Line => tr("Line"),
            ElKind::Box => tr("Box"),
            ElKind::Qr => tr("QR code"),
            ElKind::Barcode => tr("Barcode"),
        }
    }

    /// "Label ...... value" elements.
    pub fn is_value(self) -> bool {
        matches!(
            self,
            ElKind::ItemCount | ElKind::Subtotal | ElKind::Discount | ElKind::Tax | ElKind::Total | ElKind::PaymentMethod
                | ElKind::Paid | ElKind::Change | ElKind::Reference
        )
    }

    pub fn has_font(self) -> bool {
        !matches!(self, ElKind::Image | ElKind::Line | ElKind::Box | ElKind::Qr)
    }

    pub fn default_label(self) -> &'static str {
        match self {
            ElKind::ItemCount => tr("Items"),
            ElKind::Subtotal => tr("Subtotal"),
            ElKind::Discount => tr("Discount"),
            ElKind::Tax => tr("Tax"),
            ElKind::Total => tr("Total"),
            ElKind::PaymentMethod => tr("Payment"),
            ElKind::Paid => tr("Cash"),
            ElKind::Change => tr("Change"),
            ElKind::Reference => tr("Ref"),
            _ => "",
        }
    }
}

/// One element on the receipt canvas. Positions and sizes are in millimetres
/// from the top-left of the printable area.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Element {
    pub id: u64,
    pub kind: ElKind,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// Points.
    pub font_size: f32,
    pub bold: bool,
    pub mono: bool,
    pub align: Align,
    /// White text on a black band.
    pub invert: bool,
    /// Text body, QR/barcode data.
    pub text: String,
    /// Label for value elements ("Total").
    pub label: String,
    /// Image file name in the Images library.
    pub image: String,
    /// Line / box thickness in mm.
    pub thickness: f32,
    pub dashed: bool,
    /// Items: prefix the quantity ("2x").
    pub show_qty: bool,
    /// Items: second line with "qty x unit price".
    pub show_unit_price: bool,
    /// Value elements: hide (and close the gap) when the amount is zero.
    pub hide_when_zero: bool,
}

impl Default for Element {
    fn default() -> Self {
        Element::new(ElKind::Text, 0)
    }
}

impl Element {
    pub fn new(kind: ElKind, id: u64) -> Self {
        let (w, h, size, bold, align) = match kind {
            ElKind::Logo => (36.0, 18.0, 16.0, true, Align::Center),
            ElKind::Image => (30.0, 15.0, 9.0, false, Align::Center),
            ElKind::StoreName => (72.0, 8.0, 15.0, true, Align::Center),
            ElKind::Address | ElKind::Phone => (72.0, 5.0, 8.0, false, Align::Center),
            ElKind::Items => (72.0, 14.0, 9.0, false, Align::Left),
            ElKind::Total => (72.0, 7.0, 13.0, true, Align::Left),
            ElKind::Line => (72.0, 3.0, 9.0, false, Align::Left),
            ElKind::Box => (40.0, 12.0, 9.0, false, Align::Left),
            ElKind::Qr => (22.0, 22.0, 9.0, false, Align::Center),
            ElKind::Barcode => (50.0, 12.0, 8.0, false, Align::Center),
            ElKind::Text => (72.0, 5.0, 9.0, false, Align::Center),
            _ => (72.0, 5.0, 9.0, false, Align::Left),
        };
        Element {
            id,
            kind,
            x: 0.0,
            y: 0.0,
            w,
            h,
            font_size: size,
            bold,
            mono: false,
            align,
            invert: false,
            text: match kind {
                ElKind::Text => tr("Thank you!").into(),
                ElKind::Qr => "https://instagram.com/".into(),
                ElKind::Barcode => "{receipt}".into(),
                _ => String::new(),
            },
            label: kind.default_label().into(),
            image: String::new(),
            thickness: 0.3,
            dashed: kind == ElKind::Line,
            show_qty: true,
            show_unit_price: false,
            hide_when_zero: matches!(kind, ElKind::Change | ElKind::Tax | ElKind::Paid | ElKind::Reference | ElKind::Discount),
        }
    }

    fn at(mut self, x: f32, y: f32, w: f32, h: f32) -> Self {
        self.x = x;
        self.y = y;
        self.w = w;
        self.h = h;
        self
    }
}

/// A receipt design: paper plus elements.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ReceiptDesign {
    pub paper: PaperWidth,
    /// Blank paper after the last element, mm.
    pub bottom_margin: f32,
    pub elements: Vec<Element>,
}

impl Default for ReceiptDesign {
    fn default() -> Self {
        ReceiptDesign::template(Template::Default, PaperWidth::Mm58)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Template {
    Default,
    Classic,
    Minimal,
}

impl Template {
    pub const ALL: &'static [Template] = &[Template::Default, Template::Classic, Template::Minimal];
    pub fn label(self) -> &'static str {
        match self {
            Template::Default => tr("Default"),
            Template::Classic => tr("Classic"),
            Template::Minimal => tr("Minimal"),
        }
    }
}

impl ReceiptDesign {
    pub fn width_mm(&self) -> f32 {
        self.paper.printable_mm()
    }

    pub fn next_id(&self) -> u64 {
        self.elements.iter().map(|e| e.id).max().unwrap_or(0) + 1
    }

    /// Built-in starting points. Designed at 72 mm and scaled to the paper.
    pub fn template(t: Template, paper: PaperWidth) -> Self {
        use ElKind::*;
        let mut els: Vec<Element> = match t {
            Template::Default => vec![
                Element::new(Logo, 1).at(18.0, 1.0, 36.0, 18.0),
                Element::new(Line, 2).at(0.0, 20.0, 72.0, 3.0),
                Element::new(Items, 3).at(0.0, 24.0, 72.0, 14.0),
                Element::new(Line, 4).at(0.0, 39.0, 72.0, 3.0),
                Element::new(Discount, 8).at(0.0, 42.5, 72.0, 5.0),
                Element::new(Total, 5).at(0.0, 48.0, 72.0, 7.0),
                Element::new(PaymentMethod, 6).at(0.0, 56.0, 72.0, 5.0),
                Element::new(Change, 7).at(0.0, 61.0, 72.0, 5.0),
            ],
            Template::Classic => vec![
                Element::new(StoreName, 1).at(0.0, 1.0, 72.0, 8.0),
                Element::new(Address, 2).at(0.0, 9.0, 72.0, 4.5),
                Element::new(Phone, 3).at(0.0, 13.5, 72.0, 4.5),
                Element::new(Line, 4).at(0.0, 18.0, 72.0, 3.0),
                Element { align: Align::Left, ..Element::new(ReceiptNo, 5).at(0.0, 21.0, 36.0, 4.5) },
                Element { align: Align::Right, ..Element::new(DateTime, 6).at(36.0, 21.0, 36.0, 4.5) },
                Element::new(Line, 7).at(0.0, 25.5, 72.0, 3.0),
                Element { show_unit_price: true, show_qty: false, ..Element::new(Items, 8).at(0.0, 29.0, 72.0, 20.0) },
                Element::new(Line, 9).at(0.0, 50.0, 72.0, 3.0),
                Element { hide_when_zero: true, ..Element::new(Subtotal, 10).at(0.0, 53.0, 72.0, 4.5) },
                Element::new(Discount, 19).at(0.0, 57.5, 72.0, 4.5),
                Element::new(Tax, 11).at(0.0, 62.0, 72.0, 4.5),
                Element::new(Total, 12).at(0.0, 66.5, 72.0, 7.0),
                Element::new(Paid, 13).at(0.0, 73.5, 72.0, 4.5),
                Element::new(Change, 14).at(0.0, 78.0, 72.0, 4.5),
                Element::new(PaymentMethod, 15).at(0.0, 82.5, 72.0, 4.5),
                Element::new(Line, 16).at(0.0, 87.0, 72.0, 3.0),
                Element { text: tr("Thank you for your visit!").into(), ..Element::new(Text, 17).at(0.0, 90.0, 72.0, 5.0) },
                Element::new(Barcode, 18).at(11.0, 96.0, 50.0, 12.0),
            ],
            Template::Minimal => vec![
                Element { font_size: 18.0, ..Element::new(StoreName, 1).at(0.0, 1.0, 72.0, 10.0) },
                Element { align: Align::Center, ..Element::new(DateTime, 2).at(0.0, 11.0, 72.0, 4.5) },
                Element { dashed: false, ..Element::new(Line, 3).at(0.0, 16.0, 72.0, 3.0) },
                Element::new(Items, 4).at(0.0, 20.0, 72.0, 14.0),
                Element::new(Discount, 8).at(0.0, 35.0, 72.0, 5.0),
                Element { invert: true, ..Element::new(Total, 5).at(0.0, 41.0, 72.0, 8.0) },
                Element::new(PaymentMethod, 6).at(0.0, 50.0, 72.0, 5.0),
                Element::new(Change, 7).at(0.0, 55.0, 72.0, 5.0),
            ],
        };
        let k = paper.printable_mm() / 72.0;
        for e in &mut els {
            e.x *= k;
            e.w *= k;
            if matches!(e.kind, ElKind::Qr) {
                e.h *= k;
            }
        }
        ReceiptDesign { paper, bottom_margin: 4.0, elements: els }
    }

    /// Change paper width, scaling the layout horizontally.
    pub fn set_paper(&mut self, paper: PaperWidth) {
        let k = paper.printable_mm() / self.paper.printable_mm();
        for e in &mut self.elements {
            e.x *= k;
            e.w *= k;
        }
        self.paper = paper;
    }
}

/// The receipt settings.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ReceiptConfig {
    pub design: ReceiptDesign,
    pub receipt_prefix: String,
    /// chrono format, e.g. "%d/%m/%Y %H:%M".
    pub date_format: String,
    /// Logo file name in the Images library.
    pub logo: String,
}

impl Default for ReceiptConfig {
    fn default() -> Self {
        Self {
            design: ReceiptDesign::default(),
            receipt_prefix: "INV-".into(),
            date_format: "%d/%m/%Y %H:%M".into(),
            logo: String::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum PrinterKind {
    /// Don't print; sales still save.
    #[default]
    None,
    /// LAN/Wi-Fi printer, raw TCP (usually port 9100).
    Network,
    /// Device path / port: /dev/usb/lp0, /dev/ttyUSB0, COM3, \\PC\SharedPrinter
    Device,
    /// Installed OS printer, sent as RAW (CUPS `lp` on macOS/Linux, spooler on Windows).
    System,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum PaperWidth {
    #[default]
    Mm58,
    Mm80,
}

impl PaperWidth {
    pub fn label(self) -> &'static str {
        match self {
            PaperWidth::Mm58 => "58 mm",
            PaperWidth::Mm80 => "80 mm",
        }
    }

    /// Printable width in millimetres (8 dots per mm).
    pub fn printable_mm(self) -> f32 {
        self.dots() as f32 / 8.0
    }

    /// Printable dots per line at 203 dpi.
    pub fn dots(self) -> u32 {
        match self {
            PaperWidth::Mm58 => 384,
            PaperWidth::Mm80 => 576,
        }
    }

}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct PrinterConfig {
    pub kind: PrinterKind,
    pub host: String,
    pub port: u16,
    pub device_path: String,
    pub system_name: String,
    pub copies: u8,
    pub feed_lines: u8,
    pub cut_paper: bool,
    pub open_drawer: bool,
    pub auto_print: bool,
}

impl Default for PrinterConfig {
    fn default() -> Self {
        Self {
            kind: PrinterKind::None,
            host: "192.168.1.100".into(),
            port: 9100,
            device_path: default_device_path().into(),
            system_name: String::new(),
            copies: 1,
            feed_lines: 3,
            cut_paper: true,
            open_drawer: false,
            auto_print: true,
        }
    }
}

fn default_device_path() -> &'static str {
    if cfg!(windows) {
        "COM3"
    } else if cfg!(target_os = "macos") {
        "/dev/cu.usbserial"
    } else {
        "/dev/usb/lp0"
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Tax {
    pub percent: f64,
    /// true: prices already include tax (shown as "incl."), false: tax is added on top.
    pub inclusive: bool,
    pub label: String,
}

impl Default for Tax {
    fn default() -> Self {
        Self { percent: 0.0, inclusive: false, label: "PPN".into() }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum QrisGateway {
    #[default]
    None,
    Doku,
    Midtrans,
    Netzme,
}

impl QrisGateway {
    pub fn label(self) -> &'static str {
        match self {
            QrisGateway::None => tr("Off"),
            QrisGateway::Doku => "DOKU",
            QrisGateway::Midtrans => "Midtrans",
            QrisGateway::Netzme => "Netzme",
        }
    }
}

/// Credentials for a BI-SNAP QRIS acquirer (DOKU, Netzme).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct SnapCredentials {
    /// Client ID / X-PARTNER-ID / X-CLIENT-KEY.
    pub client_id: String,
    /// Client secret used for HMAC-SHA512 transaction signatures.
    pub client_secret: String,
    /// Your RSA private key (PEM, PKCS#8 or PKCS#1) for the access-token signature.
    pub private_key_pem: String,
    pub merchant_id: String,
    pub terminal_id: String,
    pub store_id: String,
    pub postal_code: String,
    /// Sandbox and production base URLs (only editable for Netzme).
    pub sandbox_url: String,
    pub production_url: String,
    pub token_path: String,
    pub generate_path: String,
    pub query_path: String,
    pub channel_id: String,
}

impl SnapCredentials {
    pub fn doku_defaults() -> Self {
        Self {
            sandbox_url: "https://api-sandbox.doku.com".into(),
            production_url: "https://api.doku.com".into(),
            token_path: "/authorization/v1/access-token/b2b".into(),
            generate_path: "/snap-adapter/b2b/v1.0/qr/qr-mpm-generate".into(),
            query_path: "/snap-adapter/b2b/v1.0/qr/qr-mpm-query".into(),
            channel_id: "H2H".into(),
            terminal_id: "K01".into(),
            postal_code: "10110".into(),
            ..Default::default()
        }
    }

    /// Netzme follows the BI SNAP QRIS MPM standard; base URLs come with your Netzme onboarding.
    pub fn netzme_defaults() -> Self {
        Self {
            sandbox_url: String::new(),
            production_url: String::new(),
            token_path: "/v1.0/access-token/b2b".into(),
            generate_path: "/v1.0/qr/qr-mpm-generate".into(),
            query_path: "/v1.0/qr/qr-mpm-query".into(),
            channel_id: "95221".into(),
            terminal_id: "K01".into(),
            postal_code: "10110".into(),
            ..Default::default()
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct MidtransCredentials {
    pub server_key: String,
    /// "gopay" or "airpay shopee".
    pub acquirer: String,
}

impl Default for MidtransCredentials {
    fn default() -> Self {
        Self { server_key: String::new(), acquirer: "gopay".into() }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct PaymentSettings {
    /// Accept cash. Turn off for QRIS-only counters.
    pub cash_enabled: bool,
    pub gateway: QrisGateway,
    pub production: bool,
    pub expiry_minutes: u32,
    pub doku: SnapCredentials,
    pub midtrans: MidtransCredentials,
    pub netzme: SnapCredentials,
}

impl Default for PaymentSettings {
    fn default() -> Self {
        Self {
            cash_enabled: true,
            gateway: QrisGateway::None,
            production: false,
            expiry_minutes: 10,
            doku: SnapCredentials::doku_defaults(),
            midtrans: MidtransCredentials::default(),
            netzme: SnapCredentials::netzme_defaults(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct InventorySettings {
    /// Refuse to sell tracked items that have no stock left.
    pub block_out_of_stock: bool,
}

impl Default for InventorySettings {
    fn default() -> Self {
        Self { block_out_of_stock: true }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct DiscountSettings {
    /// Quick buttons, in percent.
    pub presets: Vec<f32>,
    /// Highest discount staff may give.
    pub max_pct: f32,
}

impl Default for DiscountSettings {
    fn default() -> Self {
        Self { presets: vec![10.0, 20.0, 25.0, 50.0], max_pct: 100.0 }
    }
}

/// What the top-left corner of the app shows.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum HeaderStyle {
    #[default]
    Text,
    Logo,
    LogoAndText,
    Nothing,
}

impl HeaderStyle {
    pub const ALL: [HeaderStyle; 4] = [HeaderStyle::Text, HeaderStyle::Logo, HeaderStyle::LogoAndText, HeaderStyle::Nothing];
    pub fn label(self) -> &'static str {
        match self {
            HeaderStyle::Text => tr("Store name"),
            HeaderStyle::Logo => tr("Logo"),
            HeaderStyle::LogoAndText => tr("Logo + name"),
            HeaderStyle::Nothing => tr("Nothing"),
        }
    }
}

/// Web dashboard reached through a Cloudflare Tunnel.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct RemoteSettings {
    pub enabled: bool,
    pub username: String,
    /// "pbkdf2-sha256$iterations$salt_b64$hash_b64"; empty = not set yet.
    pub password_hash: String,
    /// Cloudflare Tunnel token (from Zero Trust → Networks → Tunnels).
    pub tunnel_token: String,
    /// Public hostname routed to this PC, e.g. pos.example.com.
    pub domain: String,
    /// Local port the dashboard listens on (127.0.0.1 only).
    pub port: u16,
    /// Let the web dashboard see and control this computer's screen.
    /// Only changeable in the POS itself.
    pub screen_enabled: bool,
}

impl Default for RemoteSettings {
    fn default() -> Self {
        Self { enabled: false, username: "admin".into(), password_hash: String::new(), tunnel_token: String::new(), domain: String::new(), port: 17865, screen_enabled: false }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub remote: RemoteSettings,
    /// "id" (Bahasa Indonesia) or "en".
    pub language: String,
    /// The welcome tutorial has been finished or skipped.
    pub onboarded: bool,
    /// Check GitHub for new versions on start.
    pub auto_update: bool,
    /// Sidebar shows labels (drawer) instead of the slim rail.
    pub sidebar_expanded: bool,
    /// Kiosk mode: the app fills the whole screen (F11 leaves it for a moment).
    pub kiosk: bool,
    /// Open the app when the computer starts.
    pub autostart: bool,
    pub header: HeaderStyle,
    /// Image (in the Images library) shown in the top bar.
    pub header_logo: String,
    pub payments: PaymentSettings,
    pub inventory: InventorySettings,
    pub discounts: DiscountSettings,
    pub store: StoreInfo,
    pub currency: Currency,
    pub tax: Tax,
    pub receipt: ReceiptConfig,
    pub printer: PrinterConfig,
    pub dark_mode: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            remote: RemoteSettings::default(),
            language: "id".into(),
            onboarded: false,
            auto_update: true,
            sidebar_expanded: true,
            kiosk: false,
            autostart: false,
            header: HeaderStyle::Text,
            header_logo: String::new(),
            store: StoreInfo::default(),
            currency: Currency::default(),
            tax: Tax::default(),
            receipt: ReceiptConfig::default(),
            printer: PrinterConfig::default(),
            payments: PaymentSettings::default(),
            inventory: InventorySettings::default(),
            discounts: DiscountSettings::default(),
            dark_mode: true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct CartLine {
    pub item_id: u64,
    pub name: String,
    pub unit_price: i64,
    pub qty: u32,
    /// Line discount in percent (0-100).
    #[serde(default)]
    pub discount_pct: f32,
}

impl CartLine {
    /// Price before the discount.
    pub fn gross(&self) -> i64 {
        self.unit_price * self.qty as i64
    }
    pub fn discount(&self) -> i64 {
        pct_of(self.gross(), self.discount_pct)
    }
    /// Price after the discount.
    pub fn total(&self) -> i64 {
        self.gross() - self.discount()
    }
}

/// The discount % that brings `gross` down to `target` (0 when target >= gross).
pub fn pct_for_price(gross: i64, target: i64) -> f32 {
    if gross <= 0 || target >= gross {
        return 0.0;
    }
    let pct = (1.0 - target.max(0) as f64 / gross as f64) * 100.0;
    // Keep enough precision that the price lands exactly after rounding.
    (pct * 10_000.0).round() as f32 / 10_000.0
}

pub fn pct_of(amount: i64, pct: f32) -> i64 {
    (amount as f64 * pct.clamp(0.0, 100.0) as f64 / 100.0).round() as i64
}

/// "25%" / "12.5%"
pub fn pct_label(p: f32) -> String {
    let s = format!("{p:.1}");
    format!("{}%", s.trim_end_matches('0').trim_end_matches('.'))
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cart {
    pub lines: Vec<CartLine>,
    /// Whole-order discount in percent, applied after line discounts.
    pub discount_pct: f32,
}

impl Cart {
    /// Add one of `item` at its own price.
    pub fn add(&mut self, item: &Item) {
        self.add_priced(item.id, &item.name, item.price);
    }

    /// Add a line at a given price (open-price items, custom amounts).
    /// Same item at the same price merges into one line.
    pub fn add_priced(&mut self, item_id: u64, name: &str, price: i64) {
        if let Some(line) = self
            .lines
            .iter_mut()
            .find(|l| l.item_id == item_id && l.unit_price == price && l.name == name && l.discount_pct == 0.0)
        {
            line.qty += 1;
        } else {
            self.lines.push(CartLine { item_id, name: name.to_string(), unit_price: price, qty: 1, discount_pct: 0.0 });
        }
    }

    pub fn change_qty(&mut self, index: usize, delta: i32) {
        if let Some(line) = self.lines.get_mut(index) {
            let q = line.qty as i64 + delta as i64;
            if q <= 0 {
                self.lines.remove(index);
            } else {
                line.qty = q as u32;
            }
        }
    }

    pub fn remove(&mut self, index: usize) {
        if index < self.lines.len() {
            self.lines.remove(index);
        }
    }

    pub fn qty_of(&self, item_id: u64) -> u32 {
        self.lines.iter().filter(|l| l.item_id == item_id).map(|l| l.qty).sum()
    }

    pub fn item_count(&self) -> u32 {
        self.lines.iter().map(|l| l.qty).sum()
    }

    pub fn subtotal(&self) -> i64 {
        self.lines.iter().map(CartLine::total).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }
}

/// Subtotal / discount / tax / total for a cart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Totals {
    /// Sum of the lines (after line discounts).
    pub subtotal: i64,
    /// Whole-order discount amount.
    #[serde(default)]
    pub discount: i64,
    pub tax: i64,
    pub total: i64,
}

pub fn compute_totals(subtotal: i64, tax: &Tax) -> Totals {
    compute_totals_with_discount(subtotal, 0.0, tax)
}

pub fn compute_totals_with_discount(subtotal: i64, discount_pct: f32, tax: &Tax) -> Totals {
    let discount = pct_of(subtotal, discount_pct);
    let base = subtotal - discount;
    if tax.percent <= 0.0 {
        return Totals { subtotal, discount, tax: 0, total: base };
    }
    let p = tax.percent / 100.0;
    if tax.inclusive {
        let t = (base as f64 - base as f64 / (1.0 + p)).round() as i64;
        Totals { subtotal, discount, tax: t, total: base }
    } else {
        let t = (base as f64 * p).round() as i64;
        Totals { subtotal, discount, tax: t, total: base + t }
    }
}

impl Cart {
    pub fn totals(&self, tax: &Tax) -> Totals {
        compute_totals_with_discount(self.subtotal(), self.discount_pct, tax)
    }

    /// Total of all line and order discounts.
    pub fn savings(&self, tax: &Tax) -> i64 {
        self.lines.iter().map(CartLine::discount).sum::<i64>() + self.totals(tax).discount
    }
}

impl Sale {
    /// Everything taken off this sale.
    pub fn savings(&self) -> i64 {
        self.lines.iter().map(CartLine::discount).sum::<i64>() + self.totals.discount
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Sale {
    pub number: u64,
    /// RFC 3339 local time.
    pub timestamp: String,
    pub lines: Vec<CartLine>,
    pub totals: Totals,
    pub paid: i64,
    pub change: i64,
    #[serde(default)]
    pub payment: Payment,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub enum Payment {
    #[default]
    Cash,
    Qris { gateway: QrisGateway, reference: String },
}

impl Payment {
    pub fn label(&self) -> String {
        match self {
            Payment::Cash => tr("Cash").into(),
            Payment::Qris { gateway, .. } => format!("QRIS ({})", gateway.label()),
        }
    }
    pub fn reference(&self) -> &str {
        match self {
            Payment::Cash => "",
            Payment::Qris { reference, .. } => reference,
        }
    }
}

impl Sale {
    pub fn receipt_no(&self, prefix: &str) -> String {
        format!("{prefix}{:05}", self.number)
    }
}

pub fn demo_items() -> Vec<Item> {
    let raw: [(&str, i64, &str, u32); 8] = [
        ("Kopi Susu", 18_000, "☕", 0xa16207),
        ("Teh Manis", 8_000, "🍵", 0x22c55e),
        ("Es Jeruk", 12_000, "🥤", 0xf59e0b),
        ("Nasi Goreng", 25_000, "🍛", 0xef4444),
        ("Mie Ayam", 20_000, "🍜", 0xff5a1f),
        ("Croissant", 22_000, "🥐", 0xa855f7),
        ("Brownies", 15_000, "🍰", 0xec4899),
        ("Air Mineral", 5_000, "💧", 0x3b82f6),
    ];
    raw.iter()
        .enumerate()
        .map(|(i, (n, p, ic, c))| Item {
            id: i as u64 + 1,
            name: n.to_string(),
            price: *p,
            icon: ic.to_string(),
            color: *c,
            note: String::new(),
            sku: format!("SKU-{:03}", i + 1),
            track_stock: i % 2 == 1,
            stock: if i % 2 == 1 { 24 } else { 0 },
            low_stock: 5,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cart_merges_and_removes() {
        let items = demo_items();
        let mut c = Cart::default();
        c.add(&items[0]);
        c.add(&items[0]);
        c.add(&items[1]);
        assert_eq!(c.lines.len(), 2);
        assert_eq!(c.item_count(), 3);
        assert_eq!(c.subtotal(), 18_000 * 2 + 8_000);
        c.change_qty(0, -2);
        assert_eq!(c.lines.len(), 1);
        c.add_priced(0, "Service", 75_000);
        c.add_priced(0, "Service", 50_000);
        assert_eq!(c.lines.len(), 3);
        c.remove(0);
        assert_eq!(c.subtotal(), 125_000);
    }

    #[test]
    fn line_discounts() {
        let mut c = Cart::default();
        c.add_priced(1, "Cut", 150_000);
        c.lines[0].discount_pct = 20.0;
        assert_eq!(c.lines[0].total(), 120_000);
        c.add_priced(1, "Cut", 150_000); // discounted line isn't merged into
        assert_eq!(c.lines.len(), 2);
        c.discount_pct = 10.0;
        let t = c.totals(&Tax::default());
        assert_eq!(t.subtotal, 270_000);
        assert_eq!(t.discount, 27_000);
        assert_eq!(t.total, 243_000);
        assert_eq!(c.savings(&Tax::default()), 30_000 + 27_000);
        assert_eq!(pct_label(12.5), "12.5%");
        // Cashier types the price they want; the % follows.
        let p = pct_for_price(85_000, 70_000);
        assert_eq!(85_000 - pct_of(85_000, p), 70_000);
        assert_eq!(pct_for_price(85_000, 90_000), 0.0);
        assert_eq!(pct_label(25.0), "25%");
    }

    #[test]
    fn tax_added_and_inclusive() {
        let added = compute_totals(100_000, &Tax { percent: 11.0, inclusive: false, label: "PPN".into() });
        assert_eq!(added, Totals { subtotal: 100_000, discount: 0, tax: 11_000, total: 111_000 });
        let incl = compute_totals(111_000, &Tax { percent: 11.0, inclusive: true, label: "PPN".into() });
        assert_eq!(incl, Totals { subtotal: 111_000, discount: 0, tax: 11_000, total: 111_000 });
        let d = compute_totals_with_discount(100_000, 25.0, &Tax { percent: 10.0, inclusive: false, label: "T".into() });
        assert_eq!(d, Totals { subtotal: 100_000, discount: 25_000, tax: 7_500, total: 82_500 });
        let none = compute_totals(5_000, &Tax::default());
        assert_eq!(none.total, 5_000);
    }

    #[test]
    fn old_settings_files_still_load() {
        let s: Settings = serde_json::from_str(r#"{"store":{"name":"X"}}"#).unwrap();
        assert_eq!(s.store.name, "X");
        assert_eq!(s.printer.port, 9100);
    }
}
