//! The Kasir window: Sell, Items, Inventory, Sales, Receipt designer, Settings.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::date_picker::{DatePicker, DatePickerEvent, DatePickerState, DateRangePreset};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme, Disableable, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use kasir::export;
use kasir::model::*;
use kasir::model::Element;
use kasir::i18n::{ftr, tr};
use kasir::money::{format_money, format_number, parse_amount, quick_cash};
use kasir::payments::{self, PayStatus, QrisCharge};
use kasir::printer;
use kasir::receipt::{self, Mode};
use kasir::store::Store;

pub const ORANGE: u32 = 0x0a84ff; // accent (blue)

/// Switch light/dark and apply the Kasir orange to primary buttons and focus rings.
gpui::actions!(kasir, [ToggleFullscreen]);

/// Draw our own top bar instead of the system title bar.
pub fn custom_titlebar() -> bool {
    cfg!(any(windows, target_os = "macos")) || std::env::var("KASIR_CUSTOM_TITLEBAR").is_ok()
}

pub const TITLEBAR_H: f32 = 40.;

pub fn apply_theme(dark: bool, window: Option<&mut Window>, cx: &mut App) {
    use gpui_kit::component::{Theme, ThemeMode};
    Theme::change(if dark { ThemeMode::Dark } else { ThemeMode::Light }, window, cx);
    let p = pal(cx, dark);
    let t = Theme::global_mut(cx);
    t.font_family = "Roboto".into();
    t.radius = px(20.);
    t.radius_lg = px(16.);
    t.background = p.bg;
    t.foreground = p.fg;
    t.muted_foreground = p.muted;
    t.border = p.border;
    t.input = p.outline;
    t.primary = p.accent;
    t.primary_hover = p.accent.opacity(0.92);
    t.primary_active = p.accent.opacity(0.85);
    t.primary_foreground = p.on_accent;
    t.button_primary = p.accent;
    t.button_primary_hover = p.accent.opacity(0.92);
    t.button_primary_active = p.accent.opacity(0.85);
    t.button_primary_foreground = p.on_accent;
    t.secondary = p.secondary_container;
    t.secondary_foreground = p.on_secondary_container;
    t.secondary_hover = p.secondary_container.opacity(0.9);
    t.danger = p.danger;
    t.ring = p.accent;
    t.caret = p.accent;
    t.switch = p.high;
    t.popover = p.high;
    t.selection = p.accent.opacity(0.3);
    let set = |t: &mut Theme| {
        t.tokens.primary = p.accent.into();
        t.tokens.primary_hover = p.accent.opacity(0.92).into();
        t.tokens.primary_active = p.accent.opacity(0.85).into();
        t.tokens.primary_foreground = p.on_accent.into();
        t.tokens.button_primary = p.accent.into();
        t.tokens.button_primary_hover = p.accent.opacity(0.92).into();
        t.tokens.button_primary_active = p.accent.opacity(0.85).into();
        t.tokens.button_primary_foreground = p.on_accent.into();
        t.tokens.secondary = p.secondary_container.into();
        t.tokens.secondary_foreground = p.on_secondary_container.into();
        t.tokens.background = p.bg.into();
        t.tokens.foreground = p.fg.into();
        t.tokens.border = p.border.into();
        t.tokens.input = p.outline.into();
        t.tokens.ring = p.accent.into();
        t.tokens.caret = p.accent.into();
        t.tokens.switch = p.high.into();
        t.tokens.danger = p.danger.into();
    };
    set(t);
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Dashboard,
    Sell,
    Items,
    Inventory,
    Sales,
    Receipt,
    Settings,
}

impl Tab {
    const ALL: [Tab; 7] = [Tab::Sell, Tab::Dashboard, Tab::Items, Tab::Inventory, Tab::Sales, Tab::Receipt, Tab::Settings];
    fn icon(self) -> &'static str {
        match self {
            Tab::Dashboard => "app-icons/layout-dashboard.svg",
            Tab::Sell => "app-icons/shopping-cart.svg",
            Tab::Items => "app-icons/tag.svg",
            Tab::Inventory => "app-icons/package.svg",
            Tab::Sales => "app-icons/chart-column.svg",
            Tab::Receipt => "app-icons/receipt-text.svg",
            Tab::Settings => "app-icons/settings.svg",
        }
    }
    fn label(self) -> &'static str {
        match self {
            Tab::Dashboard => tr("Dashboard"),
            Tab::Sell => tr("Sell"),
            Tab::Items => tr("Items"),
            Tab::Inventory => tr("Inventory"),
            Tab::Sales => tr("Sales"),
            Tab::Receipt => tr("Receipt design"),
            Tab::Settings => tr("Settings"),
        }
    }
}

/// Typing a price for an open-price item or a custom amount.
struct PriceEntry {
    item_id: u64,
    name: String,
    custom: bool,
    /// Some = entering a discount % (None = whole order, Some(i) = line i).
    discount_for: Option<Option<usize>>,
    /// Discount entry: type the final price instead of a %.
    by_price: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PayMethod {
    Cash,
    Qris,
}

enum QrisState {
    Idle,
    Creating,
    Waiting { charge: QrisCharge, size: usize, cells: Vec<bool> },
    Error(String),
}

struct Checkout {
    method: PayMethod,
    qris: QrisState,
    /// Bumped to cancel stale QRIS polling.
    generation: u64,
}

struct Toast {
    text: String,
    error: bool,
    id: u64,
}

#[derive(Clone, Copy)]
enum DragMode {
    Move,
    Resize,
}

struct Drag {
    id: u64,
    mode: DragMode,
    start: Point<Pixels>,
    orig: (f32, f32, f32, f32),
    before: ReceiptDesign,
}

/// The receipt designer's state.
struct Designer {
    draft: ReceiptDesign,
    selected: Option<u64>,
    undo: Vec<ReceiptDesign>,
    redo: Vec<ReceiptDesign>,
    drag: Option<Drag>,
    zoom: f32,
    preview_sale: bool,
    image: Option<Arc<Image>>,
    dirty: bool,
}

pub struct Kasir {
    store: Store,
    tab: Tab,
    cart: Cart,
    inputs: HashMap<&'static str, Entity<InputState>>,
    _subs: Vec<Subscription>,
    price_entry: Option<PriceEntry>,
    checkout: Option<Checkout>,
    done: Option<(Sale, Arc<Image>)>,
    toast: Option<Toast>,
    toast_seq: u64,
    // items tab
    edit_item: Option<Item>,
    // inventory tab
    inv_selected: Option<u64>,
    inv_filter: u8,
    // sales tab
    sales_range: export::Range,
    dash_range: export::Range,
    range_picker: Entity<DatePickerState>,
    sale_selected: Option<u64>,
    // settings tab
    draft: Settings,
    system_printers: Vec<String>,
    designer: Designer,
    pay_method: PayMethod,
    selected_line: Option<usize>,
    show_order_discount: bool,
    canvas_focus: FocusHandle,
    printing: bool,
    /// Welcome tutorial step (None = hidden).
    tour: Option<u8>,
    update: UpdateState,
    remote: RemoteState,
}

/// The web dashboard server and its Cloudflare tunnel.
#[derive(Default)]
struct RemoteState {
    server: Option<kasir::remote::Server>,
    sessions: kasir::remote::Sessions,
    tunnel: kasir::tunnel::Tunnel,
    /// Token + port the tunnel was started with.
    tunnel_for: Option<(String, u16)>,
    last_status: Option<kasir::tunnel::Status>,
    error: Option<String>,
    /// The web dashboard changed data: refresh the settings inputs on next render.
    reload_inputs: bool,
}

/// "https://pos.example.com/" → "pos.example.com"
fn clean_domain(d: &str) -> String {
    let d = d.trim();
    let d = d.strip_prefix("https://").or_else(|| d.strip_prefix("http://")).unwrap_or(d);
    d.trim_end_matches('/').to_string()
}

#[derive(Clone)]
enum UpdateState {
    Idle,
    Checking,
    Available(kasir::updater::Release),
    Installing,
    UpToDate,
    Failed(String),
}

/// Input fields, created once. (key, placeholder, masked)
const FIELDS: &[(&str, &str, bool)] = &[
    ("search", "Search items…", false),
    ("price", "Amount", false),
    ("pct", "Discount %", false),
    ("disc_price", "New price", false),
    ("disc_presets", "10, 20, 25, 50", false),
    ("disc_max", "100", false),
    ("custom_name", "Description (optional)", false),
    ("cash", "Cash received", false),
    // items
    ("it_name", "e.g. Kopi Susu", false),
    ("it_price", "Leave empty: cashier types the price", false),
    ("it_icon", "Emoji or 1-3 letters", false),
    ("it_note", "e.g. 30 min, Large, With rice", false),
    ("it_sku", "Optional code", false),
    ("it_stock", "0", false),
    ("it_low", "5", false),
    // inventory
    ("inv_qty", "Quantity", false),
    ("inv_note", "Note (supplier, reason…)", false),
    // settings: store
    ("st_name", "Store name", false),
    ("st_address", "Address", false),
    ("st_phone", "Phone", false),
    ("st_footer", "Thank-you message", false),
    ("cur_symbol", "Rp", false),
    ("tax_pct", "0", false),
    ("tax_label", "Tax", false),
    ("rc_prefix", "INV-", false),
    ("rc_datefmt", "%d/%m/%Y %H:%M", false),
    // printer
    ("pr_host", "192.168.1.100", false),
    ("pr_port", "9100", false),
    ("pr_device", "/dev/usb/lp0 or COM3", false),
    ("pr_system", "Printer name", false),
    ("pr_copies", "1", false),
    ("pr_feed", "3", false),
    // remote dashboard
    ("rm_user", "admin", false),
    ("rm_pass", "New password (min. 8 characters)", true),
    ("rm_token", "eyJhIjoi…", true),
    ("rm_domain", "pos.example.com", false),
    ("rm_port", "17865", false),
    // payments
    ("pay_expiry", "10", false),
    ("doku_client", "Client ID (BRN-…)", false),
    ("doku_secret", "Secret key", true),
    ("doku_key", "Private key (paste PEM)", true),
    ("doku_merchant", "Merchant ID", false),
    ("doku_terminal", "Terminal ID", false),
    ("doku_postal", "Postal code", false),
    ("mt_server", "Server key", true),
    ("mt_acquirer", "gopay", false),
    ("nz_client", "Client ID / Partner ID", false),
    ("nz_secret", "Client secret", true),
    ("nz_key", "Private key (paste PEM)", true),
    ("nz_merchant", "Merchant ID", false),
    ("nz_terminal", "Terminal ID", false),
    ("nz_store", "Store ID (optional)", false),
    ("nz_postal", "Postal code", false),
    ("nz_sandbox", "https://… (from Netzme)", false),
    ("nz_production", "https://… (from Netzme)", false),
    ("nz_token", "/v1.0/access-token/b2b", false),
    ("nz_generate", "/v1.0/qr/qr-mpm-generate", false),
    ("nz_query", "/v1.0/qr/qr-mpm-query", false),
    ("nz_channel", "Channel ID", false),
    // designer element properties
    ("el_x", "X", false),
    ("el_y", "Y", false),
    ("el_w", "W", false),
    ("el_h", "H", false),
    ("el_font", "pt", false),
    ("el_text", "Text", false),
    ("el_label", "Label", false),
    ("el_thick", "mm", false),
];

/// Fields that update the designer element as you type.
const EL_FIELDS: &[&str] = &["el_x", "el_y", "el_w", "el_h", "el_font", "el_text", "el_label", "el_thick"];

fn hex(c: u32) -> Hsla {
    rgb(c).into()
}

fn px_text(t: impl Into<SharedString>) -> Div {
    div().child(t.into())
}

impl Kasir {
    pub fn new(store: Store, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut inputs = HashMap::new();
        let mut subs = Vec::new();
        for (key, placeholder, masked) in FIELDS {
            let state = cx.new(|cx| InputState::new(window, cx).placeholder(tr(placeholder)).masked(*masked));
            let k: &'static str = key;
            subs.push(cx.subscribe_in(&state, window, move |this: &mut Self, _s, ev: &InputEvent, window, cx| {
                match ev {
                    InputEvent::Change => this.on_input_change(k, window, cx),
                    InputEvent::PressEnter { .. } => this.on_enter(k, window, cx),
                    _ => {}
                }
            }));
            inputs.insert(k, state);
        }
        let draft = store.settings.clone();
        let range_picker = cx.new(|cx| DatePickerState::range(window, cx).date_format("%d/%m/%Y"));
        subs.push(cx.subscribe_in(&range_picker, window, |this: &mut Self, _, ev: &DatePickerEvent, _, cx| {
            let DatePickerEvent::Change(v) = ev;
            let conv = |d: jiff::civil::DateTime| chrono::NaiveDate::from_ymd_opt(d.year() as i32, d.month() as u32, d.day() as u32);
            if let (Some(a), Some(b)) = (v.start().and_then(conv), v.end().and_then(conv)) {
                this.sales_range = export::Range::Custom(a, b);
                this.sale_selected = None;
                cx.notify();
            } else if let (Some(a), None) = (v.start().and_then(conv), v.end()) {
                this.sales_range = export::Range::Day(a);
                cx.notify();
            }
        }));
        let designer = Designer {
            draft: store.settings.receipt.design.clone(),
            selected: None,
            undo: vec![],
            redo: vec![],
            drag: None,
            zoom: 1.0,
            preview_sale: false,
            image: None,
            dirty: true,
        };
        let mut this = Kasir {
            store,
            tab: Tab::Sell,
            cart: Cart::default(),
            inputs,
            _subs: subs,
            price_entry: None,
            checkout: None,
            done: None,
            toast: None,
            toast_seq: 0,
            edit_item: None,
            inv_selected: None,
            inv_filter: 0,
            sales_range: export::Range::Today,
            dash_range: export::Range::Today,
            range_picker,
            sale_selected: None,
            draft,
            system_printers: vec![],
            designer,
            pay_method: PayMethod::Cash,
            selected_line: None,
            show_order_discount: false,
            canvas_focus: cx.focus_handle(),
            printing: false,
            tour: None,
            update: UpdateState::Idle,
            remote: RemoteState::default(),
        };
        this.load_settings_inputs(window, cx);
        if !this.store.settings.onboarded {
            this.tour = Some(0);
        }
        if this.store.settings.auto_update && std::env::var("KASIR_NO_UPDATE").is_err() {
            this.check_updates(false, cx);
        }
        this.sync_remote(cx);
        // Keep the clock in the top bar current.
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_secs(20)).await;
            if this.update(cx, |_, cx| cx.notify()).is_err() {
                break;
            }
        })
        .detach();
        if let Ok(tab) = std::env::var("KASIR_TAB") {
            // Used for screenshots / demos: open straight on a tab.
            this.tab = match tab.as_str() {
                "dashboard" => Tab::Dashboard,
                "items" => Tab::Items,
                "inventory" => Tab::Inventory,
                "sales" => Tab::Sales,
                "receipt" => Tab::Receipt,
                "settings" => Tab::Settings,
                _ => Tab::Sell,
            };
        }
        this
    }

    // ------------------------------------------------------------ helpers

    fn input(&self, k: &str) -> &Entity<InputState> {
        &self.inputs[k]
    }

    fn val(&self, k: &str, cx: &App) -> String {
        self.inputs[k].read(cx).value().to_string()
    }

    fn set(&self, k: &str, v: impl Into<String>, window: &mut Window, cx: &mut Context<Self>) {
        let v: String = v.into();
        self.inputs[k].update(cx, |s, cx| s.set_value(v, window, cx));
    }

    fn toast(&mut self, text: impl Into<String>, error: bool, cx: &mut Context<Self>) {
        self.toast_seq += 1;
        let id = self.toast_seq;
        self.toast = Some(Toast { text: text.into(), error, id });
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(if error { 6000 } else { 3000 })).await;
            let _ = this.update(cx, |this, cx| {
                if this.toast.as_ref().is_some_and(|t| t.id == id) {
                    this.toast = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// Run blocking work off the UI thread, then come back with the result.
    fn background<R: Send + 'static>(
        &mut self,
        cx: &mut Context<Self>,
        work: impl FnOnce() -> R + Send + 'static,
        done: impl FnOnce(&mut Self, R, &mut Context<Self>) + 'static,
    ) {
        cx.spawn(async move |this, cx| {
            let r = cx.background_executor().spawn(async move { work() }).await;
            let _ = this.update(cx, |this, cx| {
                done(this, r, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Start/stop the web dashboard server and tunnel to match the settings.
    fn sync_remote(&mut self, cx: &mut Context<Self>) {
        let rs = self.store.settings.remote.clone();
        let want = rs.enabled && !rs.password_hash.is_empty();
        if !want {
            self.remote.server = None;
            self.remote.tunnel.stop();
            self.remote.tunnel_for = None;
            self.remote.sessions.clear();
            self.remote.error = None;
            return;
        }
        if self.remote.server.as_ref().map(|s| s.port) != Some(rs.port) {
            self.remote.server = None;
            let (tx, rx) = async_channel::unbounded::<kasir::remote::Job>();
            match kasir::remote::start(rs.port, tx) {
                Ok(server) => {
                    self.remote.server = Some(server);
                    self.remote.error = None;
                    // Answer API calls here, on the UI thread, with the live data.
                    cx.spawn(async move |this, cx| {
                        while let Ok(job) = rx.recv().await {
                            let alive = this.update(cx, |this, cx| {
                                let mut r = kasir::remote::handle(&mut this.store, &mut this.remote.sessions, &job.req);
                                let changed = r.changed;
                                match r.later.take() {
                                    // Printing, screen capture…: off the UI thread.
                                    Some(work) => {
                                        let reply = job.reply;
                                        std::thread::spawn(move || {
                                            let _ = reply.send(work());
                                        });
                                    }
                                    None => {
                                        let _ = job.reply.send(r);
                                    }
                                }
                                if changed {
                                    this.on_remote_change(cx);
                                }
                            });
                            if alive.is_err() {
                                break;
                            }
                        }
                    })
                    .detach();
                    self.watch_screen(cx);
                }
                Err(e) => self.remote.error = Some(e.to_string()),
            }
        }
        let tunnel_key = (!rs.tunnel_token.is_empty()).then(|| (rs.tunnel_token.clone(), rs.port));
        if tunnel_key != self.remote.tunnel_for {
            self.remote.tunnel.stop();
            self.remote.tunnel_for = None;
            if let Some((token, port)) = tunnel_key.clone() {
                match self.remote.tunnel.start(&token, port) {
                    Ok(()) => {
                        self.remote.tunnel_for = tunnel_key;
                        self.watch_tunnel(cx);
                    }
                    Err(e) => self.remote.error = Some(e.to_string()),
                }
            }
        }
    }

    /// Repaint when the tunnel's status changes.
    fn watch_tunnel(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(700)).await;
                let keep = this.update(cx, |this, cx| {
                    let st = this.remote.tunnel.status();
                    if this.remote.last_status.as_ref() != Some(&st) {
                        this.remote.last_status = Some(st);
                        cx.notify();
                    }
                    this.remote.tunnel.is_running()
                });
                if !matches!(keep, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    /// Items or settings were changed from the web dashboard.
    fn on_remote_change(&mut self, cx: &mut Context<Self>) {
        kasir::i18n::set_lang(if self.store.settings.language == "en" { kasir::i18n::Lang::En } else { kasir::i18n::Lang::Id });
        if self.draft.autostart != self.store.settings.autostart {
            self.apply_autostart(cx);
        }
        self.draft = self.store.settings.clone();
        self.designer.draft = self.store.settings.receipt.design.clone();
        self.designer.selected = None;
        self.designer.dirty = true;
        self.remote.reload_inputs = true;
        // A new tunnel token or domain from the web takes effect now.
        self.sync_remote(cx);
        cx.notify();
    }

    /// Repaint when the "someone is viewing this screen" notice changes.
    fn watch_screen(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let mut shown = false;
            loop {
                cx.background_executor().timer(Duration::from_millis(1000)).await;
                let keep = this.update(cx, |this, cx| {
                    let now = kasir::screen::in_use();
                    if now != shown {
                        shown = now;
                        cx.notify();
                    }
                    this.remote.server.is_some()
                });
                if !matches!(keep, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    fn cur(&self) -> &Currency {
        &self.store.settings.currency
    }

    fn money(&self, v: i64) -> String {
        format_money(v, self.cur())
    }

    fn images_dir(&self) -> PathBuf {
        self.store.dir.join("images")
    }

    fn totals(&self) -> Totals {
        self.cart.totals(&self.store.settings.tax)
    }

    fn set_discount(&mut self, target: Option<usize>, pct: f32, cx: &mut Context<Self>) {
        let pct = pct.clamp(0.0, self.store.settings.discounts.max_pct.clamp(0.0, 100.0));
        match target {
            Some(i) => {
                if let Some(l) = self.cart.lines.get_mut(i) {
                    l.discount_pct = pct;
                }
            }
            None => self.cart.discount_pct = pct,
        }
        cx.notify();
    }

    fn open_custom_discount(&mut self, target: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let name = match target {
            Some(i) => ftr("Discount · {}", &[&self.cart.lines.get(i).map(|l| l.name.clone()).unwrap_or_default() as &dyn std::fmt::Display]),
            None => tr("Discount on whole order").to_string(),
        };
        self.price_entry = Some(PriceEntry { item_id: 0, name, custom: false, discount_for: Some(target), by_price: false });
        self.set("pct", "", window, cx);
        self.set("disc_price", "", window, cx);
        self.input("pct").update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    /// Price before the discount for a discount target.
    fn discount_base(&self, target: Option<usize>) -> i64 {
        match target {
            Some(i) => self.cart.lines.get(i).map(|l| l.gross()).unwrap_or(0),
            None => self.cart.subtotal(),
        }
    }

    fn render_png(&self, design: &ReceiptDesign, sale: &Sale, settings: &Settings, mode: Mode) -> Arc<Image> {
        let r = receipt::render(design, sale, settings, &self.images_dir(), mode);
        Arc::new(Image::from_bytes(ImageFormat::Png, r.to_png()))
    }

    // ------------------------------------------------------------ input events

    fn on_input_change(&mut self, k: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        if EL_FIELDS.contains(&k) {
            self.apply_element_fields(k, window, cx);
        }
        cx.notify();
    }

    fn on_enter(&mut self, k: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        match k {
            "cash" => self.complete_cash(window, cx),
            "price" | "custom_name" | "pct" | "disc_price" => self.confirm_price(window, cx),
            "search" => {
                let q = self.val("search", cx).to_lowercase();
                if let Some(item) = self.store.items.iter().find(|i| i.name.to_lowercase().contains(&q)).cloned() {
                    self.tap_item(&item, window, cx);
                }
            }
            "inv_qty" => self.inventory_apply(StockReason::Restock, window, cx),
            _ => {}
        }
    }

    // ------------------------------------------------------------ selling

    fn tap_item(&mut self, item: &Item, window: &mut Window, cx: &mut Context<Self>) {
        if item.track_stock
            && self.store.settings.inventory.block_out_of_stock
            && self.cart.qty_of(item.id) as i64 >= item.stock
        {
            self.toast(ftr("{} is out of stock", &[&item.name as &dyn std::fmt::Display]), true, cx);
            return;
        }
        if item.price <= 0 {
            self.price_entry = Some(PriceEntry { item_id: item.id, name: item.name.clone(), custom: false, discount_for: None, by_price: false });
            self.set("price", "", window, cx);
            self.input("price").update(cx, |s, cx| s.focus(window, cx));
        } else {
            self.cart.add(item);
        }
        cx.notify();
    }

    fn open_custom_amount(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.price_entry = Some(PriceEntry { item_id: 0, name: String::new(), custom: true, discount_for: None, by_price: false });
        self.set("price", "", window, cx);
        self.set("custom_name", "", window, cx);
        self.input("price").update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    fn keypad(&mut self, field: &'static str, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        if field == "pct" {
            let mut v = self.val("pct", cx);
            match key {
                "⌫" => {
                    v.pop();
                }
                "000" => {}
                k => v.push_str(k),
            }
            self.set("pct", v, window, cx);
            cx.notify();
            return;
        }
        let mut v: String = self.val(field, cx).chars().filter(|c| c.is_ascii_digit()).collect();
        match key {
            "⌫" => {
                v.pop();
            }
            "C" => v.clear(),
            k => v.push_str(k),
        }
        let shown = match v.parse::<i64>() {
            Ok(n) if !v.is_empty() => format_number(n * 10i64.pow(self.cur().decimals as u32), self.cur()),
            _ => String::new(),
        };
        self.set(field, shown, window, cx);
        cx.notify();
    }

    fn confirm_price(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pe) = self.price_entry.take() else { return };
        if let Some(target) = pe.discount_for {
            if pe.by_price {
                match parse_amount(&self.val("disc_price", cx), self.cur()) {
                    Some(price) if price >= 0 => {
                        let pct = pct_for_price(self.discount_base(target), price);
                        self.set_discount(target, pct, cx);
                    }
                    _ => {
                        self.price_entry = Some(pe);
                        self.toast(tr("Type the new price"), true, cx);
                    }
                }
                return;
            }
            match self.val("pct", cx).trim().trim_end_matches('%').replace(',', ".").parse::<f32>() {
                Ok(v) if (0.0..=100.0).contains(&v) => self.set_discount(target, v, cx),
                _ => {
                    self.price_entry = Some(pe);
                    self.toast(tr("Type a percentage between 0 and 100"), true, cx);
                }
            }
            return;
        }
        let amount = parse_amount(&self.val("price", cx), self.cur()).unwrap_or(0);
        if amount <= 0 {
            self.price_entry = Some(pe);
            self.toast(tr("Type an amount first"), true, cx);
            return;
        }
        let name = if pe.custom {
            let n = self.val("custom_name", cx);
            if n.trim().is_empty() { tr("Custom amount").to_string() } else { n.trim().to_string() }
        } else {
            pe.name
        };
        self.cart.add_priced(pe.item_id, &name, amount);
        let _ = window;
        cx.notify();
    }

    /// The payment method to use, given what's switched on.
    fn effective_method(&self) -> Option<PayMethod> {
        let p = &self.store.settings.payments;
        let qris = p.gateway != QrisGateway::None;
        match (self.pay_method, p.cash_enabled, qris) {
            (PayMethod::Qris, _, true) => Some(PayMethod::Qris),
            (_, true, _) => Some(PayMethod::Cash),
            (_, false, true) => Some(PayMethod::Qris),
            _ => None,
        }
    }

    fn start_checkout(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.cart.is_empty() {
            return;
        }
        let Some(method) = self.effective_method() else {
            self.toast(tr("No payment method is switched on. Turn on cash or QRIS in Settings."), true, cx);
            return;
        };
        self.pay_method = method;
        self.checkout = Some(Checkout { method: PayMethod::Cash, qris: QrisState::Idle, generation: 0 });
        if self.pay_method == PayMethod::Qris && self.store.settings.payments.gateway != QrisGateway::None {
            self.start_qris(cx);
            return;
        }
        self.set("cash", "", window, cx);
        self.input("cash").update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    fn close_checkout(&mut self, cx: &mut Context<Self>) {
        if let Some(co) = self.checkout.take() {
            if let QrisState::Waiting { charge, .. } = co.qris {
                let p = self.store.settings.payments.clone();
                self.background(cx, move || payments::cancel(&p, &charge), |_, _, _| {});
            }
        }
        cx.notify();
    }

    fn cash_received(&self, cx: &App) -> Option<i64> {
        parse_amount(&self.val("cash", cx), self.cur())
    }

    fn complete_cash(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let total = self.totals().total;
        // Empty cash field = exact amount.
        let paid = self.cash_received(cx).unwrap_or(total);
        if paid < total {
            self.toast(ftr("Short by {}", &[&self.money(total - paid) as &dyn std::fmt::Display]), true, cx);
            return;
        }
        let _ = window;
        self.finish_sale(paid, Payment::Cash, cx);
    }

    fn finish_sale(&mut self, paid: i64, payment: Payment, cx: &mut Context<Self>) {
        match self.store.record_sale(&self.cart, paid, payment) {
            Ok(sale) => {
                self.cart = Cart::default();
                self.selected_line = None;
                self.show_order_discount = false;
                if let Some(co) = self.checkout.as_mut() {
                    co.generation += 1;
                }
                self.checkout = None;
                let s = &self.store.settings;
                let img = self.render_png(&s.receipt.design, &sale, s, Mode::Print);
                let auto = s.printer.auto_print && s.printer.kind != PrinterKind::None;
                self.done = Some((sale.clone(), img));
                if auto {
                    self.print_sale(&sale, cx);
                }
            }
            Err(e) => self.toast(ftr("Couldn't save the sale: {}", &[&e as &dyn std::fmt::Display]), true, cx),
        }
        cx.notify();
    }

    fn print_sale(&mut self, sale: &Sale, cx: &mut Context<Self>) {
        let s = self.store.settings.clone();
        let sale = sale.clone();
        let dir = self.images_dir();
        self.printing = true;
        self.background(
            cx,
            move || printer::send(&s.printer, &receipt::print_job(&sale, &s, &dir)),
            |this, r, cx| {
                this.printing = false;
                match r {
                    Ok(()) => this.toast(tr("Receipt printed"), false, cx),
                    Err(e) => this.toast(ftr("Print failed: {}", &[&format!("{e:#}") as &dyn std::fmt::Display]), true, cx),
                }
            },
        );
    }

    fn start_qris(&mut self, cx: &mut Context<Self>) {
        let Some(co) = self.checkout.as_mut() else { return };
        co.method = PayMethod::Qris;
        co.generation += 1;
        co.qris = QrisState::Creating;
        let generation = co.generation;
        let s = self.store.settings.clone();
        let total = self.cart.totals(&s.tax).total;
        let order_id = format!(
            "{}{:05}-{}",
            s.receipt.receipt_prefix,
            self.store.next_sale_number(),
            chrono::Local::now().format("%H%M%S")
        );
        self.background(
            cx,
            move || payments::create(&s.payments, &s.currency, &order_id, total),
            move |this, r, cx| {
                let Some(co) = this.checkout.as_mut() else { return };
                if co.generation != generation {
                    return;
                }
                match r.and_then(|c| payments::qr_matrix(&c.qr_string).map(|(n, cells)| (c, n, cells))) {
                    Ok((charge, size, cells)) => {
                        co.qris = QrisState::Waiting { charge, size, cells };
                        this.poll_qris(generation, cx);
                    }
                    Err(e) => co.qris = QrisState::Error(format!("{e:#}")),
                }
            },
        );
        cx.notify();
    }

    fn poll_qris(&mut self, generation: u64, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(3)).await;
                let job = this.update(cx, |this, _| match this.checkout.as_ref() {
                    Some(Checkout { qris: QrisState::Waiting { charge, .. }, generation: g, .. }) if *g == generation => {
                        Some((this.store.settings.payments.clone(), charge.clone()))
                    }
                    _ => None,
                });
                let Ok(Some((p, charge))) = job else { break };
                let c2 = charge.clone();
                let status = cx.background_executor().spawn(async move { payments::status(&p, &c2) }).await;
                let keep_going = this
                    .update(cx, |this, cx| {
                        if !this.checkout.as_ref().is_some_and(|c| c.generation == generation) {
                            return false;
                        }
                        match status {
                            Ok(PayStatus::Pending) | Err(_) => true,
                            Ok(PayStatus::Paid) => {
                                let paid = this.totals().total;
                                let payment = Payment::Qris { gateway: charge.gateway, reference: charge.reference.clone() };
                                this.finish_sale(paid, payment, cx);
                                false
                            }
                            Ok(PayStatus::Failed(msg)) => {
                                if let Some(co) = this.checkout.as_mut() {
                                    co.qris = QrisState::Error(msg);
                                }
                                cx.notify();
                                false
                            }
                        }
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        })
        .detach();
    }

    // ------------------------------------------------------------ items

    fn edit(&mut self, item: Option<Item>, window: &mut Window, cx: &mut Context<Self>) {
        let item = item.unwrap_or_else(|| Item {
            id: 0,
            name: String::new(),
            price: 0,
            icon: "⭐".into(),
            color: TILE_COLORS[self.store.items.len() % TILE_COLORS.len()],
            note: String::new(),
            sku: String::new(),
            track_stock: false,
            stock: 0,
            low_stock: 5,
        });
        self.set("it_name", item.name.clone(), window, cx);
        self.set("it_price", if item.price > 0 { format_number(item.price, self.cur()) } else { String::new() }, window, cx);
        self.set("it_icon", item.icon.clone(), window, cx);
        self.set("it_note", item.note.clone(), window, cx);
        self.set("it_sku", item.sku.clone(), window, cx);
        self.set("it_stock", item.stock.to_string(), window, cx);
        self.set("it_low", item.low_stock.to_string(), window, cx);
        self.edit_item = Some(item);
        cx.notify();
    }

    fn save_item(&mut self, cx: &mut Context<Self>) {
        let Some(mut item) = self.edit_item.clone() else { return };
        let name = self.val("it_name", cx).trim().to_string();
        if name.is_empty() {
            self.toast(tr("Give the item a name"), true, cx);
            return;
        }
        item.name = name;
        item.price = parse_amount(&self.val("it_price", cx), self.cur()).unwrap_or(0);
        let icon = self.val("it_icon", cx);
        item.icon = if icon.trim().is_empty() { "⭐".into() } else { icon.trim().chars().take(3).collect() };
        item.sku = self.val("it_sku", cx).trim().to_string();
        item.note = self.val("it_note", cx).trim().to_string();
        item.low_stock = self.val("it_low", cx).trim().parse().unwrap_or(0);
        let new_stock: i64 = self.val("it_stock", cx).trim().parse().unwrap_or(0);
        let is_new = item.id == 0;
        if is_new {
            item.id = self.store.next_item_id();
            item.stock = 0;
            self.store.items.push(item.clone());
        } else if let Some(slot) = self.store.items.iter_mut().find(|i| i.id == item.id) {
            let keep_stock = slot.stock;
            *slot = item.clone();
            slot.stock = keep_stock;
        }
        let _ = self.store.save_items();
        let current = self.store.items.iter().find(|i| i.id == item.id).map(|i| i.stock).unwrap_or(0);
        if item.track_stock && new_stock != current {
            let _ = self.store.adjust_stock(item.id, new_stock - current, StockReason::Adjust, tr("Set in item editor"));
        }
        self.edit_item = self.store.items.iter().find(|i| i.id == item.id).cloned();
        self.toast(if is_new { tr("Item added") } else { tr("Item saved") }, false, cx);
    }

    fn delete_item(&mut self, cx: &mut Context<Self>) {
        if let Some(item) = self.edit_item.take() {
            self.store.items.retain(|i| i.id != item.id);
            let _ = self.store.save_items();
            self.toast(ftr("Deleted {}", &[&item.name as &dyn std::fmt::Display]), false, cx);
        }
    }

    // ------------------------------------------------------------ inventory

    fn inventory_apply(&mut self, reason: StockReason, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.inv_selected else { return };
        let Ok(q) = self.val("inv_qty", cx).trim().parse::<i64>() else {
            self.toast(tr("Type a quantity"), true, cx);
            return;
        };
        let note = self.val("inv_note", cx);
        let current = self.store.items.iter().find(|i| i.id == id).map(|i| i.stock).unwrap_or(0);
        let delta = match reason {
            StockReason::Restock => q,
            // "Set count": q is the counted amount
            _ => q - current,
        };
        if delta == 0 {
            return;
        }
        if let Some(it) = self.store.items.iter_mut().find(|i| i.id == id) {
            it.track_stock = true;
        }
        match self.store.adjust_stock(id, delta, reason, note.trim()) {
            Ok(()) => {
                self.set("inv_qty", "", window, cx);
                self.set("inv_note", "", window, cx);
                self.toast(if reason == StockReason::Restock { tr("Stock added") } else { tr("Stock count saved") }, false, cx);
            }
            Err(e) => self.toast(ftr("Couldn't save: {}", &[&e as &dyn std::fmt::Display]), true, cx),
        }
    }

    fn export_xlsx(&mut self, range: export::Range, cx: &mut Context<Self>) {
        let path = export::default_path(range);
        let (sales, items, moves, settings) =
            (self.store.sales.clone(), self.store.items.clone(), self.store.moves.clone(), self.store.settings.clone());
        let p2 = path.clone();
        self.background(
            cx,
            move || export::export(&p2, range, &sales, &items, &moves, &settings),
            move |this, r, cx| match r {
                Ok(()) => {
                    export::reveal(&path);
                    this.toast(ftr("Exported to {}", &[&path.display() as &dyn std::fmt::Display]), false, cx);
                }
                Err(e) => this.toast(ftr("Export failed: {}", &[&format!("{e:#}") as &dyn std::fmt::Display]), true, cx),
            },
        );
    }

    // ------------------------------------------------------------ settings

    fn load_settings_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let s = self.store.settings.clone();
        let p = &s.payments;
        let pairs: Vec<(&str, String)> = vec![
            ("st_name", s.store.name.clone()),
            ("st_address", s.store.address.clone()),
            ("st_phone", s.store.phone.clone()),
            ("st_footer", s.store.footer.clone()),
            ("cur_symbol", s.currency.symbol.clone()),
            ("tax_pct", if s.tax.percent == 0.0 { String::new() } else { s.tax.percent.to_string() }),
            ("tax_label", s.tax.label.clone()),
            ("rc_prefix", s.receipt.receipt_prefix.clone()),
            ("rc_datefmt", s.receipt.date_format.clone()),
            ("pr_host", s.printer.host.clone()),
            ("pr_port", s.printer.port.to_string()),
            ("pr_device", s.printer.device_path.clone()),
            ("pr_system", s.printer.system_name.clone()),
            ("pr_copies", s.printer.copies.to_string()),
            ("pr_feed", s.printer.feed_lines.to_string()),
            ("pay_expiry", p.expiry_minutes.to_string()),
            ("rm_user", s.remote.username.clone()),
            ("rm_pass", String::new()),
            ("rm_token", s.remote.tunnel_token.clone()),
            ("rm_domain", s.remote.domain.clone()),
            ("rm_port", s.remote.port.to_string()),
            ("disc_presets", s.discounts.presets.iter().map(|v| pct_label(*v).trim_end_matches('%').to_string()).collect::<Vec<_>>().join(", ")),
            ("disc_max", pct_label(s.discounts.max_pct).trim_end_matches('%').to_string()),
            ("doku_client", p.doku.client_id.clone()),
            ("doku_secret", p.doku.client_secret.clone()),
            ("doku_key", p.doku.private_key_pem.clone()),
            ("doku_merchant", p.doku.merchant_id.clone()),
            ("doku_terminal", p.doku.terminal_id.clone()),
            ("doku_postal", p.doku.postal_code.clone()),
            ("mt_server", p.midtrans.server_key.clone()),
            ("mt_acquirer", p.midtrans.acquirer.clone()),
            ("nz_client", p.netzme.client_id.clone()),
            ("nz_secret", p.netzme.client_secret.clone()),
            ("nz_key", p.netzme.private_key_pem.clone()),
            ("nz_merchant", p.netzme.merchant_id.clone()),
            ("nz_terminal", p.netzme.terminal_id.clone()),
            ("nz_store", p.netzme.store_id.clone()),
            ("nz_postal", p.netzme.postal_code.clone()),
            ("nz_sandbox", p.netzme.sandbox_url.clone()),
            ("nz_production", p.netzme.production_url.clone()),
            ("nz_token", p.netzme.token_path.clone()),
            ("nz_generate", p.netzme.generate_path.clone()),
            ("nz_query", p.netzme.query_path.clone()),
            ("nz_channel", p.netzme.channel_id.clone()),
        ];
        for (k, v) in pairs {
            self.set(k, v, window, cx);
        }
        self.draft = s;
    }

    /// Settings as currently typed (not saved yet).
    fn collect_settings(&self, cx: &App) -> Settings {
        let mut s = self.draft.clone();
        let v = |k: &str| self.val(k, cx).trim().to_string();
        s.store.name = v("st_name");
        s.store.address = v("st_address");
        s.store.phone = v("st_phone");
        s.store.footer = v("st_footer");
        s.currency.symbol = v("cur_symbol");
        s.tax.percent = v("tax_pct").replace(',', ".").parse().unwrap_or(0.0f64).clamp(0.0, 100.0);
        s.tax.label = v("tax_label");
        s.receipt.receipt_prefix = v("rc_prefix");
        s.receipt.date_format = v("rc_datefmt");
        s.printer.host = v("pr_host");
        s.printer.port = v("pr_port").parse().unwrap_or(9100);
        s.printer.device_path = v("pr_device");
        s.printer.system_name = v("pr_system");
        s.printer.copies = v("pr_copies").parse().unwrap_or(1).clamp(1, 5);
        s.printer.feed_lines = v("pr_feed").parse().unwrap_or(3).min(10);
        let presets: Vec<f32> = v("disc_presets")
            .split([',', ' ', ';'])
            .filter_map(|x| x.trim().trim_end_matches('%').parse::<f32>().ok())
            .filter(|x| *x > 0.0 && *x <= 100.0)
            .take(8)
            .collect();
        s.discounts.presets = presets;
        s.discounts.max_pct = v("disc_max").parse::<f32>().unwrap_or(100.0).clamp(0.0, 100.0);
        s.remote.username = v("rm_user");
        s.remote.tunnel_token = kasir::tunnel::clean_token(&v("rm_token"));
        s.remote.domain = clean_domain(&v("rm_domain"));
        s.remote.port = v("rm_port").parse().ok().filter(|p: &u16| *p >= 1024).unwrap_or(17865);
        let p = &mut s.payments;
        p.expiry_minutes = v("pay_expiry").parse().unwrap_or(10).clamp(1, 120);
        p.doku.client_id = v("doku_client");
        p.doku.client_secret = v("doku_secret");
        p.doku.private_key_pem = self.val("doku_key", cx);
        p.doku.merchant_id = v("doku_merchant");
        p.doku.terminal_id = v("doku_terminal");
        p.doku.postal_code = v("doku_postal");
        p.midtrans.server_key = v("mt_server");
        p.midtrans.acquirer = v("mt_acquirer");
        p.netzme.client_id = v("nz_client");
        p.netzme.client_secret = v("nz_secret");
        p.netzme.private_key_pem = self.val("nz_key", cx);
        p.netzme.merchant_id = v("nz_merchant");
        p.netzme.terminal_id = v("nz_terminal");
        p.netzme.store_id = v("nz_store");
        p.netzme.postal_code = v("nz_postal");
        p.netzme.sandbox_url = v("nz_sandbox");
        p.netzme.production_url = v("nz_production");
        p.netzme.token_path = v("nz_token");
        p.netzme.generate_path = v("nz_generate");
        p.netzme.query_path = v("nz_query");
        p.netzme.channel_id = v("nz_channel");
        // Receipt design is saved from the designer, never here.
        s.receipt.design = self.store.settings.receipt.design.clone();
        s.receipt.logo = self.store.settings.receipt.logo.clone();
        s.header_logo = self.store.settings.header_logo.clone();
        s
    }

    fn save_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut s = self.collect_settings(cx);
        let new_pass = self.val("rm_pass", cx);
        if !new_pass.is_empty() {
            if new_pass.chars().count() < 8 {
                self.toast(tr("The dashboard password needs at least 8 characters."), true, cx);
                return;
            }
            s.remote.password_hash = kasir::remote::hash_password(&new_pass);
            self.remote.sessions.clear();
            self.set("rm_pass", "", window, cx);
        }
        if s.remote.enabled && s.remote.password_hash.is_empty() {
            self.toast(tr("Set a dashboard password first."), true, cx);
            return;
        }
        if s.remote.enabled && !s.remote.tunnel_token.is_empty() && !kasir::tunnel::token_looks_valid(&s.remote.tunnel_token) {
            self.toast(tr("That doesn't look like a Cloudflare Tunnel token."), true, cx);
            return;
        }
        let dark_changed = s.dark_mode != self.store.settings.dark_mode;
        let autostart_changed = s.autostart != self.store.settings.autostart;
        self.store.settings = s.clone();
        self.draft = s;
        match self.store.save_settings() {
            Ok(()) => self.toast(tr("Settings saved"), false, cx),
            Err(e) => self.toast(ftr("Couldn't save settings: {}", &[&e as &dyn std::fmt::Display]), true, cx),
        }
        if dark_changed {
            apply_theme(self.store.settings.dark_mode, Some(window), cx);
        }
        self.apply_kiosk(window);
        if autostart_changed {
            self.apply_autostart(cx);
        }
        self.designer.dirty = true;
        self.sync_remote(cx);
    }

    /// Fullscreen when kiosk mode is on, a normal window when it's off.
    fn apply_kiosk(&self, window: &mut Window) {
        if window.is_fullscreen() != self.store.settings.kiosk {
            window.toggle_fullscreen();
        }
    }

    fn apply_autostart(&mut self, cx: &mut Context<Self>) {
        if let Err(e) = kasir::autostart::set(self.store.settings.autostart) {
            self.toast(ftr("Couldn't change start-up setting: {}", &[&e as &dyn std::fmt::Display]), true, cx);
        }
    }

    fn export_config(&mut self, cx: &mut Context<Self>) {
        let dir = kasir::store::export_dir();
        let _ = std::fs::create_dir_all(&dir);
        let name = format!("pos-config-{}.{}", chrono::Local::now().format("%Y%m%d"), kasir::store::BUNDLE_EXT);
        let rx = cx.prompt_for_new_path(&dir, Some(&name));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = rx.await else { return };
            let _ = this.update(cx, |this, cx| match this.store.export_bundle(&path) {
                Ok(()) => {
                    export::reveal(&path);
                    this.toast(ftr("Exported everything to {}", &[&path.display() as &dyn std::fmt::Display]), false, cx);
                }
                Err(e) => this.toast(ftr("Export failed: {}", &[&format!("{e:#}") as &dyn std::fmt::Display]), true, cx),
            });
        })
        .detach();
    }

    fn import_config(&mut self, with_sales: bool, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Import config".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let _ = this.update_in(cx, |this, window, cx| match this.store.import_bundle(&path, with_sales) {
                Ok(()) => {
                    receipt::clear_image_cache();
                    this.load_settings_inputs(window, cx);
        if !this.store.settings.onboarded {
            this.tour = Some(0);
        }
        if this.store.settings.auto_update && std::env::var("KASIR_NO_UPDATE").is_err() {
            this.check_updates(false, cx);
        }
                    this.designer.draft = this.store.settings.receipt.design.clone();
                    this.designer.undo.clear();
                    this.designer.redo.clear();
                    this.designer.selected = None;
                    this.designer.dirty = true;
                    this.cart = Cart::default();
                    this.edit_item = None;
                    apply_theme(this.store.settings.dark_mode, Some(window), cx);
                    this.toast(tr("Imported. Your previous data was backed up in the data folder."), false, cx);
                }
                Err(e) => this.toast(ftr("Import failed: {}", &[&format!("{e:#}") as &dyn std::fmt::Display]), true, cx),
            });
        })
        .detach();
    }

    // ------------------------------------------------------------ language, tour, updates

    fn set_language(&mut self, l: kasir::i18n::Lang, window: &mut Window, cx: &mut Context<Self>) {
        kasir::i18n::set_lang(l);
        self.store.settings.language = l.code().into();
        self.draft.language = l.code().into();
        let _ = self.store.save_settings();
        for (key, placeholder, _) in FIELDS {
            let ph = tr(placeholder).to_string();
            self.inputs[key].update(cx, |s, cx| s.set_placeholder(ph, window, cx));
        }
        self.designer.dirty = true;
        cx.notify();
    }

    fn finish_tour(&mut self, save: bool, window: &mut Window, cx: &mut Context<Self>) {
        if save {
            let mut s = self.collect_settings(cx);
            s.onboarded = true;
            self.store.settings = s.clone();
            self.draft = s;
            let _ = self.store.save_settings();
        } else {
            self.store.settings.onboarded = true;
            self.draft.onboarded = true;
            let _ = self.store.save_settings();
        }
        self.tour = None;
        self.tab = Tab::Sell;
        let _ = window;
        cx.notify();
    }

    /// Missing required fields for the chosen QRIS gateway.
    fn missing_payment_fields(&self, cx: &App) -> Vec<&'static str> {
        let need: &[(&str, &str)] = match self.draft.payments.gateway {
            QrisGateway::None => &[],
            QrisGateway::Midtrans => &[("mt_server", "Server key")],
            QrisGateway::Doku => &[("doku_client", "Client ID"), ("doku_secret", "Secret key"), ("doku_key", "Your private key (PEM)"), ("doku_merchant", "Merchant ID")],
            QrisGateway::Netzme => &[
                ("nz_client", "Client ID / Partner ID"),
                ("nz_secret", "Client secret"),
                ("nz_key", "Your private key (PEM)"),
                ("nz_merchant", "Merchant ID"),
                ("nz_sandbox", "Sandbox base URL"),
            ],
        };
        need.iter().filter(|(k, _)| self.val(k, cx).trim().is_empty()).map(|(_, l)| *l).collect()
    }

    fn check_updates(&mut self, manual: bool, cx: &mut Context<Self>) {
        self.update = UpdateState::Checking;
        cx.notify();
        self.background(cx, kasir::updater::check, move |this, r, cx| {
            this.update = match r {
                Ok(Some(rel)) => UpdateState::Available(rel),
                Ok(None) => {
                    if manual {
                        this.toast(tr("You have the latest version"), false, cx);
                    }
                    UpdateState::UpToDate
                }
                Err(e) => {
                    if manual {
                        this.toast(ftr("Couldn't check for updates: {}", &[&format!("{e:#}") as &dyn std::fmt::Display]), true, cx);
                    }
                    UpdateState::Failed(format!("{e:#}"))
                }
            };
        });
    }

    fn install_update(&mut self, cx: &mut Context<Self>) {
        let UpdateState::Available(rel) = self.update.clone() else { return };
        self.update = UpdateState::Installing;
        cx.notify();
        let r2 = rel.clone();
        self.background(cx, move || kasir::updater::install(&r2), move |this, r, cx| match r {
            Ok(()) => cx.quit(),
            Err(e) => {
                this.update = UpdateState::Available(rel);
                this.toast(ftr("Update failed: {}", &[&format!("{e:#}") as &dyn std::fmt::Display]), true, cx);
            }
        });
    }

    fn test_print(&mut self, cx: &mut Context<Self>) {
        let s = self.collect_settings(cx);
        let sale = receipt::sample_sale(&s);
        let dir = self.images_dir();
        self.background(
            cx,
            move || printer::send(&s.printer, &receipt::print_job(&sale, &s, &dir)),
            |this, r, cx| match r {
                Ok(()) => this.toast(tr("Test receipt sent to the printer"), false, cx),
                Err(e) => this.toast(ftr("Print failed: {}", &[&format!("{e:#}") as &dyn std::fmt::Display]), true, cx),
            },
        );
    }

    // ------------------------------------------------------------ designer

    fn designer_settings(&self) -> Settings {
        let mut s = self.store.settings.clone();
        s.receipt.design = self.designer.draft.clone();
        s
    }

    fn ensure_canvas(&mut self) {
        if self.designer.dirty || self.designer.image.is_none() {
            let s = self.designer_settings();
            let sale = receipt::sample_sale(&s);
            let mode = if self.designer.preview_sale { Mode::Print } else { Mode::Design };
            self.designer.image = Some(self.render_png(&s.receipt.design, &sale, &s, mode));
            self.designer.dirty = false;
        }
    }

    fn snapshot(&mut self) {
        self.designer.undo.push(self.designer.draft.clone());
        if self.designer.undo.len() > 100 {
            self.designer.undo.remove(0);
        }
        self.designer.redo.clear();
    }

    fn design_changed(&mut self, cx: &mut Context<Self>) {
        self.designer.dirty = true;
        cx.notify();
    }

    fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(prev) = self.designer.undo.pop() {
            self.designer.redo.push(std::mem::replace(&mut self.designer.draft, prev));
            self.sync_element_fields(window, cx);
            self.design_changed(cx);
        }
    }

    fn redo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(next) = self.designer.redo.pop() {
            self.designer.undo.push(std::mem::replace(&mut self.designer.draft, next));
            self.sync_element_fields(window, cx);
            self.design_changed(cx);
        }
    }

    fn selected_el(&self) -> Option<&Element> {
        let id = self.designer.selected?;
        self.designer.draft.elements.iter().find(|e| e.id == id)
    }

    fn selected_el_mut(&mut self) -> Option<&mut Element> {
        let id = self.designer.selected?;
        self.designer.draft.elements.iter_mut().find(|e| e.id == id)
    }

    fn select(&mut self, id: Option<u64>, window: &mut Window, cx: &mut Context<Self>) {
        self.designer.selected = id;
        self.sync_element_fields(window, cx);
        cx.notify();
    }

    /// Copy the selected element into the property inputs.
    fn sync_element_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(e) = self.selected_el().cloned() else { return };
        let f = |v: f32| {
            let s = format!("{v:.1}");
            s.trim_end_matches('0').trim_end_matches('.').to_string()
        };
        self.set("el_x", f(e.x), window, cx);
        self.set("el_y", f(e.y), window, cx);
        self.set("el_w", f(e.w), window, cx);
        self.set("el_h", f(e.h), window, cx);
        self.set("el_font", f(e.font_size), window, cx);
        self.set("el_text", e.text.clone(), window, cx);
        self.set("el_label", e.label.clone(), window, cx);
        self.set("el_thick", f(e.thickness), window, cx);
    }

    fn apply_element_fields(&mut self, k: &'static str, _window: &mut Window, cx: &mut Context<Self>) {
        let raw = self.val(k, cx);
        let num = raw.trim().replace(',', ".").parse::<f32>().ok();
        let width = self.designer.draft.width_mm();
        let before = self.designer.draft.clone();
        let Some(e) = self.selected_el_mut() else { return };
        match (k, num) {
            ("el_x", Some(v)) => e.x = v.clamp(0.0, width - 1.0),
            ("el_y", Some(v)) => e.y = v.clamp(0.0, 2000.0),
            ("el_w", Some(v)) => e.w = v.clamp(1.0, width),
            ("el_h", Some(v)) => e.h = v.clamp(0.5, 300.0),
            ("el_font", Some(v)) => e.font_size = v.clamp(4.0, 72.0),
            ("el_thick", Some(v)) => e.thickness = v.clamp(0.1, 5.0),
            ("el_text", _) => e.text = raw,
            ("el_label", _) => e.label = raw,
            _ => return,
        }
        if self.designer.draft != before {
            self.designer.undo.push(before);
            self.designer.redo.clear();
            self.designer.dirty = true;
        }
    }

    fn update_el(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Element)) {
        if self.designer.selected.is_none() {
            return;
        }
        self.snapshot();
        if let Some(e) = self.selected_el_mut() {
            f(e);
        }
        self.design_changed(cx);
    }

    fn add_element(&mut self, kind: ElKind, window: &mut Window, cx: &mut Context<Self>) {
        self.snapshot();
        let d = &mut self.designer.draft;
        let mut e = Element::new(kind, d.next_id());
        let width = d.width_mm();
        e.w = e.w.min(width);
        e.x = ((width - e.w) / 2.0).max(0.0);
        // Drop it under everything else.
        e.y = d.elements.iter().map(|o| o.y + o.h).fold(0.0f32, f32::max) + 1.0;
        let id = e.id;
        d.elements.push(e);
        self.select(Some(id), window, cx);
        self.design_changed(cx);
    }

    fn delete_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.designer.selected else { return };
        self.snapshot();
        self.designer.draft.elements.retain(|e| e.id != id);
        self.select(None, window, cx);
        self.design_changed(cx);
    }

    fn duplicate_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(e) = self.selected_el().cloned() else { return };
        self.snapshot();
        let mut c = e.clone();
        c.id = self.designer.draft.next_id();
        c.y += e.h + 1.0;
        let id = c.id;
        self.designer.draft.elements.push(c);
        self.select(Some(id), window, cx);
        self.design_changed(cx);
    }

    fn save_design(&mut self, cx: &mut Context<Self>) {
        self.store.settings.receipt.design = self.designer.draft.clone();
        self.draft.receipt.design = self.designer.draft.clone();
        match self.store.save_settings() {
            Ok(()) => self.toast(tr("Receipt design saved"), false, cx),
            Err(e) => self.toast(ftr("Couldn't save: {}", &[&e as &dyn std::fmt::Display]), true, cx),
        }
    }

    fn pick_image(&mut self, target: u8, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose image".into()),
        });
        let dir = self.images_dir();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            let Some(src) = paths.into_iter().next() else { return };
            let result = (|| -> anyhow::Result<String> {
                image::open(&src)?; // make sure it's a picture we can read
                std::fs::create_dir_all(&dir)?;
                let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("png").to_lowercase();
                let name = format!("img-{}.{ext}", chrono::Local::now().format("%Y%m%d%H%M%S"));
                std::fs::copy(&src, dir.join(&name))?;
                Ok(name)
            })();
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(name) => {
                        receipt::clear_image_cache();
                        if target == 2 {
                            this.store.settings.header_logo = name.clone();
                            this.draft.header_logo = name;
                            if this.store.settings.header == HeaderStyle::Text {
                                this.store.settings.header = HeaderStyle::LogoAndText;
                                this.draft.header = HeaderStyle::LogoAndText;
                            }
                            let _ = this.store.save_settings();
                            this.toast(tr("Top bar logo updated"), false, cx);
                        } else if target == 1 {
                            this.store.settings.receipt.logo = name;
                            let _ = this.store.save_settings();
                            this.toast(tr("Logo updated"), false, cx);
                        } else {
                            this.update_el(cx, |e| e.image = name);
                        }
                    }
                    Err(e) => this.toast(ftr("Couldn't use that file: {}", &[&e as &dyn std::fmt::Display]), true, cx),
                }
                this.designer.dirty = true;
                cx.notify();
            });
        })
        .detach();
    }
}

// ================================================================ rendering

/// Material 3 colour roles (scheme generated from a blue seed).
struct Pal {
    /// surface
    bg: Hsla,
    /// surface-container
    panel: Hsla,
    /// surface-container-low
    card: Hsla,
    /// surface-container-high
    high: Hsla,
    /// on-surface
    fg: Hsla,
    /// on-surface-variant
    muted: Hsla,
    /// outline-variant
    border: Hsla,
    /// outline
    outline: Hsla,
    /// primary
    accent: Hsla,
    on_accent: Hsla,
    primary_container: Hsla,
    on_primary_container: Hsla,
    secondary_container: Hsla,
    on_secondary_container: Hsla,
    tertiary: Hsla,
    danger: Hsla,
    success: Hsla,
    warning: Hsla,
    dark: bool,
}

fn pal(_cx: &App, dark: bool) -> Pal {
    if dark {
        Pal {
            bg: hex(0x111318),
            panel: hex(0x1d2024),
            card: hex(0x191c20),
            high: hex(0x282a2f),
            fg: hex(0xe2e2e9),
            muted: hex(0xc4c6d0),
            border: hex(0x44474e),
            outline: hex(0x8e9099),
            accent: hex(0xaac7ff),
            on_accent: hex(0x0a305f),
            primary_container: hex(0x284777),
            on_primary_container: hex(0xd6e3ff),
            secondary_container: hex(0x3e4759),
            on_secondary_container: hex(0xdae2f9),
            tertiary: hex(0xddbce0),
            danger: hex(0xffb4ab),
            success: hex(0x7fd99a),
            warning: hex(0xf5c26b),
            dark,
        }
    } else {
        Pal {
            bg: hex(0xf9f9ff),
            panel: hex(0xededf4),
            card: hex(0xf3f3fa),
            high: hex(0xe7e8ee),
            fg: hex(0x191c20),
            muted: hex(0x44474e),
            border: hex(0xc4c6d0),
            outline: hex(0x74777f),
            accent: hex(0x415f91),
            on_accent: hex(0xffffff),
            primary_container: hex(0xd6e3ff),
            on_primary_container: hex(0x001b3e),
            secondary_container: hex(0xdae2f9),
            on_secondary_container: hex(0x131c2b),
            tertiary: hex(0x705575),
            danger: hex(0xba1a1a),
            success: hex(0x1b6d3a),
            warning: hex(0x8a5100),
            dark,
        }
    }
}

fn section_title(p: &Pal, t: &str) -> Div {
    div().text_xs().font_weight(FontWeight::BOLD).text_color(p.muted).child(t.to_uppercase())
}

fn field(p: &Pal, label: &str, input: impl IntoElement) -> Div {
    v_flex().gap_1().child(div().text_sm().text_color(p.muted).child(tr(label).to_string())).child(input)
}

fn card(p: &Pal) -> Div {
    v_flex().gap_3().p_5().rounded_2xl().bg(p.card)
}

impl Render for Kasir {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.remote.reload_inputs) {
            self.load_settings_inputs(window, cx);
            apply_theme(self.store.settings.dark_mode, Some(window), cx);
            self.apply_kiosk(window);
        }
        let p = pal(cx, self.store.settings.dark_mode);
        let body = match self.tab {
            Tab::Dashboard => self.render_dashboard(&p, cx).into_any_element(),
            Tab::Sell => self.render_sell(&p, window, cx).into_any_element(),
            Tab::Items => self.render_items(&p, cx).into_any_element(),
            Tab::Inventory => self.render_inventory(&p, cx).into_any_element(),
            Tab::Sales => self.render_sales(&p, cx).into_any_element(),
            Tab::Receipt => self.render_designer(&p, window, cx).into_any_element(),
            Tab::Settings => self.render_settings(&p, cx).into_any_element(),
        };
        let mut root = div()
            .size_full()
            .relative()
            // F11 (bound in main.rs): leave or re-enter fullscreen for a moment.
            .on_action(|_: &ToggleFullscreen, window, _| window.toggle_fullscreen())
            .bg(p.bg)
            .text_color(p.fg)
            .font_family("Roboto")
            .flex()
            .flex_col()
            .when(custom_titlebar() && !window.is_fullscreen(), |r| r.child(self.render_titlebar(&p, window, cx)))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(self.render_sidebar(&p, cx))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .when(kasir::screen::in_use(), |c| c.child(self.render_screen_notice(&p)))
                            .child(self.render_update_banner(&p, cx))
                            .child(div().flex_1().min_h_0().child(body)),
                    ),
            );
        if let Some(pe) = &self.price_entry {
            root = root.child(self.render_price_entry(&p, pe, cx));
        }
        if self.checkout.is_some() {
            root = root.child(self.render_checkout(&p, cx));
        }
        if self.done.is_some() {
            root = root.child(self.render_done(&p, cx));
        }
        if let Some(step) = self.tour {
            root = root.child(self.render_tour(&p, step, window, cx));
        }
        if let Some(t) = &self.toast {
            root = root.child(
                div().absolute().bottom_6().left_0().right_0().flex().justify_center().child(
                    div()
                        .px_5()
                        .py_3()
                        .rounded_lg()
                        .shadow_lg()
                        .bg(if t.error { p.danger } else { hex(0x111317) })
                        .text_color(hex(0xffffff))
                        .text_sm()
                        .max_w(px(720.))
                        .child(t.text.clone()),
                ),
            );
        }
        root
    }
}

impl Kasir {
    /// Chrome-style top bar: current page as a tab, drag area, status, window buttons.
    fn render_titlebar(&self, p: &Pal, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let mac = cfg!(target_os = "macos");
        let bar_bg = if p.dark { hex(0x0b0d11) } else { hex(0xdfe3ea) };
        let ico = |path: &'static str, col: Hsla, size: f32| svg().path(path).size(px(size)).flex_none().text_color(col);

        // The open page, drawn like a browser tab joined to the page below.
        let tab = h_flex()
            .h(px(TITLEBAR_H - 6.))
            .mt(px(6.))
            .px_4()
            .gap_2()
            .items_center()
            .rounded_t(px(10.))
            .bg(p.bg)
            .min_w(px(160.))
            .max_w(px(260.))
            .child(ico(self.tab.icon(), p.accent, 16.))
            .child(div().text_sm().font_weight(FontWeight::MEDIUM).truncate().child(self.tab.label()));

        // Status: web dashboard and updates.
        let mut status = h_flex().gap_3().items_center().text_xs().text_color(p.muted);
        if self.store.settings.remote.enabled {
            let (dot, text) = match self.remote.tunnel.status() {
                kasir::tunnel::Status::Online(_) => (p.success, tr("Web dashboard online")),
                kasir::tunnel::Status::Connecting => (p.warning, tr("Connecting to Cloudflare…")),
                kasir::tunnel::Status::Error(_) => (p.danger, tr("Web dashboard offline")),
                kasir::tunnel::Status::Off => (p.muted, tr("Web dashboard (this computer only)")),
            };
            status = status.child(h_flex().gap_1p5().items_center().child(ico("app-icons/globe.svg", p.muted, 14.)).child(div().size(px(8.)).rounded_full().bg(dot)).child(text));
        }
        if matches!(self.update, UpdateState::Available(_)) {
            status = status.child(div().px_2().py_0p5().rounded_full().bg(p.primary_container).text_color(p.on_primary_container).child(tr("Update available")));
        }
        status = status.child(div().font_weight(FontWeight::MEDIUM).text_color(p.fg).child(chrono::Local::now().format("%H:%M").to_string()));

        // Window buttons (macOS keeps its own traffic lights on the left).
        let maximized = window.is_maximized();
        let button = |id: &'static str, path: &'static str, area: WindowControlArea, close: bool| {
            div()
                .id(id)
                .w(px(46.))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .window_control_area(area)
                .hover(move |d| if close { d.bg(hex(0xc42b1c)).text_color(gpui::white()) } else { d.bg(p.fg.opacity(0.08)) })
                .text_color(p.fg)
                .child(ico(path, p.fg, 15.))
        };
        let controls = h_flex()
            .h_full()
            .child(button("tb-min", "app-icons/minus.svg", WindowControlArea::Min, false).on_click(|_, window, _| window.minimize_window()))
            .child(
                button("tb-max", if maximized { "app-icons/copy.svg" } else { "app-icons/square.svg" }, WindowControlArea::Max, false)
                    .on_click(|_, window, _| window.zoom_window()),
            )
            .child(button("tb-close", "app-icons/x.svg", WindowControlArea::Close, true).on_click(|_, window, _| window.remove_window()));

        h_flex()
            .id("titlebar")
            .h(px(TITLEBAR_H))
            .w_full()
            .flex_none()
            .bg(bar_bg)
            .items_end()
            .child(div().w(px(if mac { 84. } else { 10. })).flex_none())
            .child(tab)
            .child(
                // Drag area (Windows: native hit test; macOS/Linux: start a move).
                div()
                    .id("titlebar-drag")
                    .flex_1()
                    .h_full()
                    .window_control_area(WindowControlArea::Drag)
                    .on_mouse_down(MouseButton::Left, |ev, window, _| {
                        if ev.click_count == 2 {
                            window.titlebar_double_click();
                        } else if !cfg!(windows) {
                            window.start_window_move();
                        }
                    }),
            )
            .child(div().h_full().flex().items_center().pr_3().child(status))
            .when(!mac, |b| b.child(controls))
            .into_any_element()
    }

    fn render_screen_notice(&self, p: &Pal) -> AnyElement {
        h_flex()
            .mx_6()
            .mt_4()
            .px_5()
            .py_3()
            .gap_3()
            .items_center()
            .rounded_2xl()
            .bg(p.danger)
            .text_color(gpui::white())
            .child(div().size(px(10.)).rounded_full().bg(gpui::white()).flex_none())
            .child(div().text_sm().font_weight(FontWeight::MEDIUM).child(tr("This screen is being viewed from the web dashboard")))
            .into_any_element()
    }

    fn render_update_banner(&self, p: &Pal, cx: &mut Context<Self>) -> AnyElement {
        let (text, installing) = match &self.update {
            UpdateState::Available(r) => (ftr("A new version ({}) is available", &[&r.version as &dyn std::fmt::Display]), false),
            UpdateState::Installing => (tr("Downloading the update… the app will restart").to_string(), true),
            _ => return div().into_any_element(),
        };
        h_flex()
            .mx_6()
            .mt_4()
            .px_5()
            .py_3()
            .gap_4()
            .rounded_2xl()
            .bg(p.primary_container)
            .text_color(p.on_primary_container)
            .child(svg().path("app-icons/download.svg").size(px(20.)).text_color(p.on_primary_container))
            .child(div().flex_1().text_sm().font_weight(FontWeight::MEDIUM).child(text))
            .when(!installing, |d| {
                d.child(
                    div()
                        .id("upd-later")
                        .px_4()
                        .py_2()
                        .rounded_full()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .cursor_pointer()
                        .hover(|d| d.bg(p.on_primary_container.opacity(0.08)))
                        .child(tr("Later"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.update = UpdateState::Idle;
                            cx.notify();
                        })),
                )
                .child(
                    div()
                        .id("upd-now")
                        .px_5()
                        .py_2()
                        .rounded_full()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .cursor_pointer()
                        .bg(p.accent)
                        .text_color(p.on_accent)
                        .child(tr("Update now"))
                        .on_click(cx.listener(|this, _, _, cx| this.install_update(cx))),
                )
            })
            .into_any_element()
    }

    /// The welcome tutorial: language, store, payments, printer, done.
    fn render_tour(&self, p: &Pal, step: u8, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use kasir::i18n::Lang;
        const STEPS: u8 = 5;
        let d = &self.draft;
        let text_btn = |id: &'static str, label: &str| {
            div()
                .id(id)
                .px_4()
                .h(px(40.))
                .flex()
                .items_center()
                .rounded_full()
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .text_color(p.accent)
                .cursor_pointer()
                .hover(|d| d.bg(p.accent.opacity(0.08)))
                .child(tr(label).to_string())
        };
        let filled_btn = |id: &'static str, label: &str| {
            div()
                .id(id)
                .px_6()
                .h(px(40.))
                .flex()
                .items_center()
                .rounded_full()
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .bg(p.accent)
                .text_color(p.on_accent)
                .cursor_pointer()
                .hover(|d| d.shadow_sm())
                .child(tr(label).to_string())
        };
        let choice_card = |id: SharedString, title: String, sub: String, on: bool| {
            h_flex()
                .id(id)
                .w_full()
                .p_4()
                .gap_4()
                .rounded_2xl()
                .border_1()
                .cursor_pointer()
                .when(on, |d| d.bg(p.secondary_container).border_color(p.secondary_container).text_color(p.on_secondary_container))
                .when(!on, |d| d.border_color(p.outline).hover(|d| d.bg(p.fg.opacity(0.06))))
                .child(
                    div()
                        .size(px(20.))
                        .rounded_full()
                        .border_2()
                        .border_color(if on { p.accent } else { p.outline })
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(on, |d| d.child(div().size(px(10.)).rounded_full().bg(p.accent))),
                )
                .child(v_flex().child(div().font_weight(FontWeight::MEDIUM).child(title)).when(!sub.is_empty(), |d| d.child(div().text_sm().text_color(p.muted).child(sub))))
        };

        let (title, sub, body): (String, String, AnyElement) = match step {
            0 => {
                let lang = kasir::i18n::lang();
                (
                    tr("Welcome").into(),
                    tr("Let's set up your counter. It takes about a minute, and you can change everything later in Settings.").into(),
                    v_flex()
                        .gap_3()
                        .child(div().text_sm().font_weight(FontWeight::MEDIUM).child(tr("Language")))
                        .child(choice_card("lang-id".into(), Lang::Id.native_name().into(), String::new(), lang == Lang::Id).on_click(cx.listener(|this, _, window, cx| this.set_language(Lang::Id, window, cx))))
                        .child(choice_card("lang-en".into(), Lang::En.native_name().into(), String::new(), lang == Lang::En).on_click(cx.listener(|this, _, window, cx| this.set_language(Lang::En, window, cx))))
                        .into_any_element(),
                )
            }
            1 => (
                tr("Your store").into(),
                tr("This shows on your receipts.").into(),
                v_flex()
                    .gap_4()
                    .child(field(p, tr("Store name"), Input::new(self.input("st_name"))))
                    .child(field(p, tr("Address"), Input::new(self.input("st_address"))))
                    .child(field(p, tr("Phone"), Input::new(self.input("st_phone"))))
                    .into_any_element(),
            ),
            2 => {
                let gw = d.payments.gateway;
                let mut gws = v_flex().gap_2();
                for (i, (g, sub)) in [
                    (QrisGateway::None, tr("Only cash for now")),
                    (QrisGateway::Midtrans, "Midtrans Core API"),
                    (QrisGateway::Doku, "DOKU SNAP"),
                    (QrisGateway::Netzme, "Netzme SNAP"),
                ]
                .into_iter()
                .enumerate()
                {
                    let title = if g == QrisGateway::None { tr("No QRIS").to_string() } else { format!("QRIS · {}", g.label()) };
                    gws = gws.child(choice_card(format!("t-gw-{i}").into(), title, sub.into(), gw == g).on_click(cx.listener(move |this, _, _, cx| {
                        this.draft.payments.gateway = g;
                        cx.notify();
                    })));
                }
                let fields: AnyElement = match gw {
                    QrisGateway::None => div().into_any_element(),
                    QrisGateway::Midtrans => v_flex()
                        .gap_3()
                        .child(field(p, tr("Server key"), Input::new(self.input("mt_server")).mask_toggle()))
                        .child(field(p, tr("Acquirer (gopay or airpay shopee)"), Input::new(self.input("mt_acquirer"))))
                        .into_any_element(),
                    QrisGateway::Doku => v_flex()
                        .gap_3()
                        .child(field(p, tr("Client ID"), Input::new(self.input("doku_client"))))
                        .child(field(p, tr("Secret key"), Input::new(self.input("doku_secret")).mask_toggle()))
                        .child(field(p, tr("Your private key (PEM)"), Input::new(self.input("doku_key")).mask_toggle()))
                        .child(field(p, tr("Merchant ID"), Input::new(self.input("doku_merchant"))))
                        .into_any_element(),
                    QrisGateway::Netzme => v_flex()
                        .gap_3()
                        .child(field(p, tr("Client ID / Partner ID"), Input::new(self.input("nz_client"))))
                        .child(field(p, tr("Client secret"), Input::new(self.input("nz_secret")).mask_toggle()))
                        .child(field(p, tr("Your private key (PEM)"), Input::new(self.input("nz_key")).mask_toggle()))
                        .child(field(p, tr("Merchant ID"), Input::new(self.input("nz_merchant"))))
                        .child(field(p, tr("Sandbox base URL"), Input::new(self.input("nz_sandbox"))))
                        .child(field(p, tr("Production base URL"), Input::new(self.input("nz_production"))))
                        .into_any_element(),
                };
                let missing = self.missing_payment_fields(cx);
                (
                    tr("Payments").into(),
                    tr("Choose how customers pay. QRIS needs an account with a payment provider; fill in the fields it gives you.").into(),
                    v_flex()
                        .gap_4()
                        .child(
                            Switch::new("t-cash").label(tr("Accept cash")).checked(d.payments.cash_enabled).on_click(cx.listener(|this, v: &bool, _, cx| {
                                this.draft.payments.cash_enabled = *v;
                                cx.notify();
                            })),
                        )
                        .child(gws)
                        .child(fields)
                        .when(gw != QrisGateway::None, |c| {
                            c.child(
                                Switch::new("t-prod").label(tr("Live (production)")).checked(d.payments.production).on_click(cx.listener(|this, v: &bool, _, cx| {
                                    this.draft.payments.production = *v;
                                    cx.notify();
                                })),
                            )
                        })
                        .when(!missing.is_empty(), |c| {
                            c.child(div().text_sm().text_color(p.danger).child(ftr(
                                "Still needed: {}",
                                &[&missing.iter().map(|m| tr(m)).collect::<Vec<_>>().join(", ") as &dyn std::fmt::Display],
                            )))
                        })
                        .into_any_element(),
                )
            }
            3 => {
                let pk = d.printer.kind;
                let mut kinds = v_flex().gap_2();
                for (i, (k, l)) in [
                    (PrinterKind::None, "No printer"),
                    (PrinterKind::Network, "Network (LAN/Wi-Fi)"),
                    (PrinterKind::Device, "USB / Serial port"),
                    (PrinterKind::System, "Installed printer"),
                ]
                .into_iter()
                .enumerate()
                {
                    kinds = kinds.child(choice_card(format!("t-pk-{i}").into(), tr(l).into(), String::new(), pk == k).on_click(cx.listener(move |this, _, _, cx| {
                        this.draft.printer.kind = k;
                        cx.notify();
                    })));
                }
                (
                    tr("Receipt printer").into(),
                    tr("Optional. You can design your receipt later in Receipt design.").into(),
                    v_flex()
                        .gap_4()
                        .child(kinds)
                        .when(pk == PrinterKind::Network, |c| c.child(field(p, tr("IP address"), Input::new(self.input("pr_host")))))
                        .when(pk == PrinterKind::Device, |c| c.child(field(p, tr("Device / port"), Input::new(self.input("pr_device")))))
                        .when(pk == PrinterKind::System, |c| c.child(field(p, tr("Printer name"), Input::new(self.input("pr_system")))))
                        .into_any_element(),
                )
            }
            _ => (
                tr("You're ready").into(),
                tr("Add your services and items in Items, then start selling. You can replay this tutorial any time from Settings.").into(),
                v_flex()
                    .items_center()
                    .py_6()
                    .child(
                        div()
                            .size(px(88.))
                            .rounded_full()
                            .bg(p.primary_container)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(svg().path("app-icons/check.svg").size(px(44.)).text_color(p.on_primary_container)),
                    )
                    .into_any_element(),
            ),
        };

        let mut dots = h_flex().gap_2();
        for i in 0..STEPS {
            dots = dots.child(div().h(px(8.)).w(px(if i == step { 24. } else { 8. })).rounded_full().bg(if i == step { p.accent } else { p.border }));
        }
        let last = step + 1 >= STEPS;

        div().absolute().inset_0().bg(hex(0x000000).opacity(0.5)).flex().items_center().justify_center().child(
            v_flex()
                .id("tour")
                .occlude()
                .w(px(560.))
                .max_h(relative(0.92))
                .rounded_3xl()
                .bg(p.high)
                .shadow_2xl()
                .child(
                    h_flex()
                        .px_6()
                        .pt_6()
                        .justify_between()
                        .child(dots)
                        .when(!last, |d| d.child(text_btn("t-skip-all", "Skip tutorial").on_click(cx.listener(|this, _, window, cx| this.finish_tour(false, window, cx))))),
                )
                .child(
                    v_flex()
                        .id("tour-body")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .px_6()
                        .py_4()
                        .gap_2()
                        .child(div().text_size(px(28.)).child(title))
                        .child(div().text_sm().text_color(p.muted).pb_4().child(sub))
                        .child(body),
                )
                .child(
                    h_flex()
                        .px_6()
                        .pb_6()
                        .pt_2()
                        .gap_2()
                        .when(step > 0 && !last, |d| {
                            d.child(text_btn("t-back", "Back").on_click(cx.listener(move |this, _, _, cx| {
                                this.tour = Some(step - 1);
                                cx.notify();
                            })))
                        })
                        .child(div().flex_1())
                        .when(step > 0 && !last, |d| {
                            d.child(text_btn("t-skip", "Skip").on_click(cx.listener(move |this, _, _, cx| {
                                this.tour = Some(step + 1);
                                cx.notify();
                            })))
                        })
                        .child(if last {
                            filled_btn("t-done", "Start selling").on_click(cx.listener(|this, _, window, cx| this.finish_tour(true, window, cx)))
                        } else {
                            filled_btn("t-next", "Next").on_click(cx.listener(move |this, _, _, cx| {
                                if step == 2 && !this.missing_payment_fields(cx).is_empty() {
                                    this.toast(tr("Fill in the payment fields, or press Skip"), true, cx);
                                    return;
                                }
                                this.tour = Some(step + 1);
                                cx.notify();
                            }))
                        }),
                ),
        )
    }

    /// Material 3 navigation: a slim rail, or a drawer with labels.
    fn render_sidebar(&self, p: &Pal, cx: &mut Context<Self>) -> impl IntoElement {
        let expanded = self.store.settings.sidebar_expanded;
        let st = &self.store.settings;
        let logo = self.images_dir().join(&st.header_logo);
        let has_logo = !st.header_logo.is_empty() && logo.exists();
        let show_logo = has_logo && matches!(st.header, HeaderStyle::Logo | HeaderStyle::LogoAndText);
        let show_name = expanded
            && match st.header {
                HeaderStyle::Text | HeaderStyle::LogoAndText => true,
                HeaderStyle::Logo => !has_logo,
                HeaderStyle::Nothing => false,
            };
        let icon = |path: &'static str, col: Hsla| svg().path(path).size(px(22.)).flex_none().text_color(col);
        let on_container = p.secondary_container;

        let mut nav = v_flex().gap_1().w_full().items_center();
        for t in Tab::ALL {
            let active = self.tab == t;
            let badge = if t == Tab::Inventory {
                let low = self.store.items.iter().filter(|i| matches!(i.stock_state(), StockState::Low | StockState::Out)).count();
                (low > 0).then_some(low)
            } else {
                None
            };
            let col = if active { p.on_secondary_container } else { p.muted };
            let item = if expanded {
                h_flex()
                    .id(("nav", t as u32))
                    .w_full()
                    .h(px(52.))
                    .px_4()
                    .gap_3()
                    .rounded_full()
                    .cursor_pointer()
                    .when(active, |d| d.bg(on_container))
                    .when(!active, |d| d.hover(|d| d.bg(p.fg.opacity(0.06))))
                    .child(icon(t.icon(), col))
                    .child(div().flex_1().text_sm().font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM }).text_color(col).child(t.label()))
                    .when_some(badge, |d, n| d.child(div().px_2().rounded_full().bg(p.danger).text_color(hex(0xffffff)).text_xs().child(n.to_string())))
            } else {
                // Rail destination: pill indicator around the icon, label below.
                v_flex()
                    .id(("nav", t as u32))
                    .w_full()
                    .py_1()
                    .gap_1()
                    .items_center()
                    .cursor_pointer()
                    .child(
                        div()
                            .w(px(56.))
                            .h(px(32.))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .relative()
                            .when(active, |d| d.bg(on_container))
                            .when(!active, |d| d.hover(|d| d.bg(p.fg.opacity(0.06))))
                            .child(icon(t.icon(), col))
                            .when(badge.is_some(), |d| d.child(div().absolute().top_1().right_3().size(px(8.)).rounded_full().bg(p.danger))),
                    )
                    .child(div().text_xs().font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM }).text_color(col).child(match t {
                        Tab::Receipt => tr("Receipt"),
                        other => other.label(),
                    }))
            };
            nav = nav.child(item.on_click(cx.listener(move |this, _, _, cx| {
                this.tab = t;
                cx.notify();
            })));
        }

        let toggle = div()
            .id("sidebar-toggle")
            .size(px(44.))
            .flex_none()
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|d| d.bg(p.fg.opacity(0.08)))
            .child(icon(if expanded { ("app-icons/panel-left-close.svg") } else { ("app-icons/panel-left.svg") }, p.muted))
            .on_click(cx.listener(|this, _, _, cx| {
                this.store.settings.sidebar_expanded = !this.store.settings.sidebar_expanded;
                this.draft.sidebar_expanded = this.store.settings.sidebar_expanded;
                let _ = this.store.save_settings();
                cx.notify();
            }));
        let mode = div()
            .id("mode")
            .size(px(44.))
            .justify_center()
            .rounded_full()
            .flex()
            .items_center()
            .cursor_pointer()
            .hover(|d| d.bg(p.fg.opacity(0.08)))
            .child(icon(if p.dark { ("app-icons/sun.svg") } else { ("app-icons/moon.svg") }, p.muted))
            .on_click(cx.listener(|this, _, window, cx| {
                let dark = !this.store.settings.dark_mode;
                this.store.settings.dark_mode = dark;
                this.draft.dark_mode = dark;
                let _ = this.store.save_settings();
                apply_theme(dark, Some(window), cx);
                cx.notify();
            }));

        v_flex()
            .w(px(if expanded { 248. } else { 88. }))
            .h_full()
            .flex_none()
            .py_3()
            .px_3()
            .gap_4()
            .bg(p.card)
            .child(
                h_flex()
                    .gap_2()
                    .min_h(px(44.))
                    .when(!expanded, |d| d.justify_center())
                    .child(toggle)
                    .when(show_logo && expanded, |d| d.child(img(logo.clone()).h(px(28.)).max_w(px(120.)).object_fit(ObjectFit::Contain)))
                    .when(show_name, |d| d.child(div().flex_1().min_w_0().truncate().text_lg().font_weight(FontWeight::BOLD).child(st.store.name.clone()))),
            )
            .when(show_logo && !expanded, |d| d.child(h_flex().justify_center().child(img(logo).size(px(36.)).object_fit(ObjectFit::Contain))))
            .child(nav)
            .child(div().flex_1())
            .child(h_flex().when(!expanded, |d| d.justify_center()).when(expanded, |d| d.px_1()).child(mode))
    }

    // ------------------------------------------------------------ Dashboard

    fn render_dashboard(&self, p: &Pal, cx: &mut Context<Self>) -> impl IntoElement {
        use chrono::{Datelike, Timelike};
        let range = self.dash_range;
        let sales: Vec<&Sale> = self.store.sales.iter().filter(|s| range.contains(&s.timestamp)).collect();
        let revenue: i64 = sales.iter().map(|s| s.totals.total).sum();
        let customers = sales.len();
        let avg = if customers > 0 { revenue / customers as i64 } else { 0 };
        let items_sold: u32 = sales.iter().flat_map(|s| &s.lines).map(|l| l.qty).sum();
        let discounts: i64 = sales.iter().map(|s| s.savings()).sum();
        let qris: i64 = sales.iter().filter(|s| !matches!(s.payment, Payment::Cash)).map(|s| s.totals.total).sum();
        let cash = revenue - qris;

        // Chips
        let mut chips = h_flex().gap_2();
        for (i, r) in [export::Range::Today, export::Range::Last7Days, export::Range::ThisMonth, export::Range::All].into_iter().enumerate() {
            let on = r == range;
            chips = chips.child(
                div()
                    .id(("dr", i))
                    .px_4()
                    .h(px(32.))
                    .flex()
                    .items_center()
                    .rounded_lg()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .cursor_pointer()
                    .border_1()
                    .when(on, |d| d.bg(p.secondary_container).text_color(p.on_secondary_container).border_color(p.secondary_container))
                    .when(!on, |d| d.border_color(p.outline).text_color(p.muted).hover(|d| d.bg(p.fg.opacity(0.08))))
                    .child(if on { format!("✓  {}", r.label()) } else { r.label().to_string() })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.dash_range = r;
                        cx.notify();
                    })),
            );
        }

        let kpi = |label: &str, value: String, sub: String, icon_path: &'static str| {
            v_flex()
                .flex_1()
                .min_w(px(180.))
                .p_5()
                .gap_3()
                .rounded_3xl()
                .bg(p.panel)
                .child(
                    h_flex()
                        .justify_between()
                        .child(div().text_sm().text_color(p.muted).child(tr(label).to_string()))
                        .child(
                            div()
                                .size(px(36.))
                                .rounded_full()
                                .bg(p.primary_container)
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(svg().path(icon_path).size(px(18.)).text_color(p.on_primary_container)),
                        ),
                )
                .child(div().text_size(px(28.)).font_weight(FontWeight::BOLD).child(value))
                .child(div().text_xs().text_color(p.muted).child(sub))
        };

        // Chart: by hour for today, by day otherwise (last 14 days max).
        let (labels, values): (Vec<String>, Vec<i64>) = if range == export::Range::Today {
            let mut v = vec![0i64; 24];
            for s in &sales {
                if let Ok(t) = chrono::DateTime::parse_from_rfc3339(&s.timestamp) {
                    v[t.with_timezone(&chrono::Local).hour() as usize] += s.totals.total;
                }
            }
            let first = v.iter().position(|x| *x > 0).unwrap_or(8).min(8);
            let last = v.iter().rposition(|x| *x > 0).unwrap_or(20).max(20);
            ((first..=last).map(|h| format!("{h:02}")).collect(), v[first..=last].to_vec())
        } else {
            let days = match range {
                export::Range::Last7Days => 7,
                export::Range::ThisMonth => chrono::Local::now().day() as i64,
                _ => 14,
            };
            let today = chrono::Local::now().date_naive();
            let mut v = vec![0i64; days as usize];
            for s in &self.store.sales {
                if let Ok(t) = chrono::DateTime::parse_from_rfc3339(&s.timestamp) {
                    let d = (today - t.with_timezone(&chrono::Local).date_naive()).num_days();
                    if d >= 0 && d < days {
                        v[(days - 1 - d) as usize] += s.totals.total;
                    }
                }
            }
            let labels = (0..days).map(|i| (today - chrono::Duration::days(days - 1 - i)).format("%d").to_string()).collect();
            (labels, v)
        };
        let max = values.iter().copied().max().unwrap_or(0).max(1);
        let mut bars = h_flex().h(px(180.)).items_end().gap_1();
        for (l, v) in labels.iter().zip(&values) {
            let h = (*v as f32 / max as f32 * 150.0).max(if *v > 0 { 4.0 } else { 2.0 });
            bars = bars.child(
                v_flex()
                    .flex_1()
                    .items_center()
                    .gap_1()
                    .child(div().w_full().max_w(px(28.)).h(px(h)).rounded_t_md().bg(if *v > 0 { p.accent } else { p.border }))
                    .child(div().text_xs().text_color(p.muted).child(l.clone())),
            );
        }
        let chart = v_flex()
            .flex_1()
            .min_w(px(380.))
            .p_5()
            .gap_4()
            .rounded_3xl()
            .bg(p.panel)
            .child(
                h_flex()
                    .justify_between()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(if range == export::Range::Today { tr("Revenue by hour") } else { tr("Revenue by day") }))
                    .child(div().text_sm().text_color(p.muted).child(ftr("peak {}", &[&self.money(*values.iter().max().unwrap_or(&0)) as &dyn std::fmt::Display]))),
            )
            .child(bars);

        // Top items
        let mut agg: Vec<(String, u32, i64)> = vec![];
        for l in sales.iter().flat_map(|s| &s.lines) {
            match agg.iter_mut().find(|a| a.0 == l.name) {
                Some(a) => {
                    a.1 += l.qty;
                    a.2 += l.total();
                }
                None => agg.push((l.name.clone(), l.qty, l.total())),
            }
        }
        agg.sort_by(|a, b| b.2.cmp(&a.2));
        let top_max = agg.first().map(|a| a.2).unwrap_or(1).max(1);
        let mut top = v_flex().gap_3();
        for (name, q, rev) in agg.iter().take(6) {
            top = top.child(
                v_flex()
                    .gap_1()
                    .child(h_flex().justify_between().text_sm().child(div().truncate().child(format!("{name}  ·  {q}×"))).child(div().font_weight(FontWeight::SEMIBOLD).child(self.money(*rev))))
                    .child(div().h(px(6.)).w_full().rounded_full().bg(p.border).child(div().h_full().rounded_full().bg(p.accent).w(relative(*rev as f32 / top_max as f32)))),
            );
        }
        let top_card = v_flex()
            .w(px(360.))
            .p_5()
            .gap_4()
            .rounded_3xl()
            .bg(p.panel)
            .child(div().font_weight(FontWeight::SEMIBOLD).child(tr("Top sellers")))
            .child(if agg.is_empty() { div().text_sm().text_color(p.muted).child(tr("No sales yet")).into_any_element() } else { top.into_any_element() });

        // Payment split
        let cash_share = if revenue > 0 { cash as f32 / revenue as f32 } else { 0.0 };
        let split = v_flex()
            .flex_1()
            .min_w(px(300.))
            .p_5()
            .gap_4()
            .rounded_3xl()
            .bg(p.panel)
            .child(div().font_weight(FontWeight::SEMIBOLD).child(tr("Payment methods")))
            .child(
                h_flex()
                    .h(px(12.))
                    .w_full()
                    .rounded_full()
                    .overflow_hidden()
                    .bg(p.border)
                    .when(revenue > 0, |d| d.child(div().h_full().w(relative(cash_share)).bg(p.accent)).child(div().h_full().flex_1().bg(p.tertiary))),
            )
            .child(
                h_flex()
                    .justify_between()
                    .text_sm()
                    .child(h_flex().gap_2().items_center().child(div().size(px(10.)).rounded_full().bg(p.accent)).child(ftr("Cash  {}", &[&self.money(cash) as &dyn std::fmt::Display])))
                    .child(h_flex().gap_2().items_center().child(div().size(px(10.)).rounded_full().bg(p.tertiary)).child(ftr("QRIS  {}", &[&self.money(qris) as &dyn std::fmt::Display]))),
            );

        // Low stock
        let low: Vec<&Item> = self.store.items.iter().filter(|i| matches!(i.stock_state(), StockState::Low | StockState::Out)).collect();
        let mut low_list = v_flex().gap_2();
        for i in low.iter().take(6) {
            low_list = low_list.child(
                h_flex()
                    .justify_between()
                    .text_sm()
                    .child(i.name.clone())
                    .child(div().font_weight(FontWeight::SEMIBOLD).text_color(if i.stock <= 0 { p.danger } else { p.warning }).child(if i.stock <= 0 { tr("Out").to_string() } else { ftr("{} left", &[&i.stock as &dyn std::fmt::Display]) })),
            );
        }
        let low_card = v_flex()
            .flex_1()
            .min_w(px(300.))
            .p_5()
            .gap_4()
            .rounded_3xl()
            .bg(p.panel)
            .child(div().font_weight(FontWeight::SEMIBOLD).child(tr("Needs restocking")))
            .child(if low.is_empty() { div().text_sm().text_color(p.muted).child(tr("All stocked up")).into_any_element() } else { low_list.into_any_element() });

        // Recent
        let prefix = self.store.settings.receipt.receipt_prefix.clone();
        let mut recent = v_flex().gap_2();
        for s in self.store.sales.iter().rev().take(6) {
            let when = chrono::DateTime::parse_from_rfc3339(&s.timestamp).map(|d| d.format("%d/%m %H:%M").to_string()).unwrap_or_default();
            recent = recent.child(
                h_flex()
                    .gap_3()
                    .text_sm()
                    .child(div().w(px(96.)).text_color(p.muted).child(when))
                    .child(div().flex_1().truncate().child(s.receipt_no(&prefix)))
                    .child(div().text_color(p.muted).child(s.payment.label()))
                    .child(div().w(px(110.)).text_right().font_weight(FontWeight::SEMIBOLD).child(self.money(s.totals.total))),
            );
        }
        let recent_card = v_flex()
            .flex_1()
            .min_w(px(380.))
            .p_5()
            .gap_4()
            .rounded_3xl()
            .bg(p.panel)
            .child(div().font_weight(FontWeight::SEMIBOLD).child(tr("Recent sales")))
            .child(if self.store.sales.is_empty() { div().text_sm().text_color(p.muted).child(tr("No sales yet")).into_any_element() } else { recent.into_any_element() });

        div().id("dash").size_full().overflow_y_scroll().child(
            v_flex()
                .p_8()
                .gap_6()
                .child(
                    h_flex()
                        .justify_between()
                        .child(
                            v_flex()
                                .child(div().text_size(px(28.)).font_weight(FontWeight::BOLD).child(tr("Dashboard")))
                                .child(div().text_sm().text_color(p.muted).child(kasir::i18n::long_date(chrono::Local::now()))),
                        )
                        .child(chips),
                )
                .child(
                    h_flex()
                        .flex_wrap()
                        .gap_4()
                        .child(kpi("Revenue", self.money(revenue), ftr("{} after discounts", &[&range.label().to_lowercase() as &dyn std::fmt::Display]), "app-icons/trending-up.svg"))
                        .child(kpi("Customers", customers.to_string(), tr("number of sales").into(), "app-icons/users.svg"))
                        .child(kpi("Average sale", self.money(avg), tr("per customer").into(), "app-icons/wallet.svg"))
                        .child(kpi("Items sold", items_sold.to_string(), ftr("{} discounts given", &[&self.money(discounts) as &dyn std::fmt::Display]), "app-icons/tag.svg")),
                )
                .child(h_flex().flex_wrap().gap_4().items_start().child(chart).child(top_card))
                .child(h_flex().flex_wrap().gap_4().items_start().child(split).child(low_card))
                .child(recent_card),
        )
    }

    // ------------------------------------------------------------ Sell

    fn render_sell(&mut self, p: &Pal, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let q = self.val("search", cx).to_lowercase();
        let ink = p.on_primary_container;
        let mut grid = h_flex().flex_wrap().gap_4().p_6().pt_4();
        for item in self.store.items.iter().filter(|i| q.is_empty() || i.name.to_lowercase().contains(&q) || i.sku.to_lowercase().contains(&q)) {
            let it = item.clone();
            let in_cart = self.cart.qty_of(item.id);
            let on = in_cart > 0;
            let state = item.stock_state();
            let price = if item.price > 0 { self.money(item.price) } else { tr("Set price").to_string() };
            let sub = if !item.note.is_empty() {
                Some(item.note.clone())
            } else {
                match state {
                    StockState::Untracked => None,
                    StockState::Out => Some("Out of stock".to_string()),
                    _ => Some(ftr("{} left", &[&item.stock as &dyn std::fmt::Display])),
                }
            };
            let sub_col = if on { ink.opacity(0.6) } else if state == StockState::Out { p.danger } else if state == StockState::Low { p.warning } else { p.muted };
            grid = grid.child(
                v_flex()
                    .id(("item", item.id))
                    .w(px(196.))
                    .h(px(148.))
                    .p_4()
                    .rounded_2xl()
                    .relative()
                    .cursor_pointer()
                    .when(on, |d| d.bg(p.primary_container).text_color(ink))
                    .when(!on, |d| d.bg(p.card).hover(|d| d.bg(p.high)))
                    .active(|d| d.opacity(0.85))
                    .child(div().text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).line_height(px(22.)).line_clamp(2).child(item.name.clone()))
                    .when_some(sub, |d, s| d.child(div().mt_1().text_sm().text_color(sub_col).child(s)))
                    .child(div().flex_1())
                    .child(
                        h_flex()
                            .justify_between()
                            .items_end()
                            .child(div().when(on, |d| d.text_sm().font_weight(FontWeight::BOLD).child(format!("× {in_cart}"))))
                            .child(
                                div()
                                    .text_size(px(17.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .when(item.price <= 0 && !on, |d| d.text_color(p.muted).text_sm())
                                    .child(price),
                            ),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| this.tap_item(&it, window, cx))),
            );
        }
        grid = grid.child(
            v_flex()
                .id("custom-amount")
                .w(px(196.))
                .h(px(148.))
                .p_4()
                .rounded_2xl()
                .border_1()
                .border_dashed()
                .border_color(p.border)
                .justify_between()
                .cursor_pointer()
                .text_color(p.muted)
                .hover(|d| d.border_color(p.accent).text_color(p.accent))
                .child(div().text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).child(tr("Custom amount")))
                .child(h_flex().justify_end().child(div().text_size(px(26.)).child("+")))
                .on_click(cx.listener(|this, _, window, cx| this.open_custom_amount(window, cx))),
        );

        h_flex()
            .size_full()
            .child(
                v_flex()
                    .flex_1()
                    .h_full()
                    .min_w_0()
                    .child(
                        h_flex()
                            .px_6()
                            .pt_6()
                            .gap_4()
                            .child(div().text_size(px(28.)).font_weight(FontWeight::BOLD).child(tr("Services & items")))
                            .child(div().flex_1())
                            .child(div().w(px(300.)).child(Input::new(self.input("search")).cleanable(true))),
                    )
                    .child(div().id("grid").flex_1().min_h_0().overflow_y_scroll().child(grid)),
            )
            .child(self.render_cart(p, cx))
    }

    fn render_cart(&self, p: &Pal, cx: &mut Context<Self>) -> impl IntoElement {
        let totals = self.totals();
        let gateway = self.store.settings.payments.gateway;
        let mut lines = v_flex().gap_3();
        for (i, l) in self.cart.lines.iter().enumerate() {
            let note = self.store.items.iter().find(|it| it.id == l.item_id).map(|it| it.note.clone()).unwrap_or_default();
            let selected = self.selected_line == Some(i);
            let line_price = if l.discount_pct > 0.0 {
                v_flex()
                    .items_end()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(self.money(l.total())))
                    .child(div().text_xs().text_color(p.muted).line_through().child(self.money(l.gross())))
                    .into_any_element()
            } else {
                div().font_weight(FontWeight::SEMIBOLD).child(self.money(l.total())).into_any_element()
            };
            lines = lines.child(
                v_flex()
                    .id(("line", i))
                    .p_4()
                    .gap_3()
                    .rounded_2xl()
                    .bg(if selected { p.high } else { p.card })
                    .border_1()
                    .border_color(if selected { p.accent } else { p.card })
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.selected_line = if this.selected_line == Some(i) { None } else { Some(i) };
                        cx.notify();
                    }))
                    .child(
                        h_flex()
                            .gap_3()
                            .items_start()
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .child(div().font_weight(FontWeight::SEMIBOLD).truncate().child(l.name.clone()))
                                    .child(div().text_sm().text_color(p.muted).child({
                                        let mut t = if note.is_empty() {
                                            ftr("{} each", &[&self.money(l.unit_price) as &dyn std::fmt::Display])
                                        } else {
                                            ftr("{} · {} each", &[&note as &dyn std::fmt::Display, &self.money(l.unit_price) as &dyn std::fmt::Display])
                                        };
                                        if l.discount_pct > 0.0 {
                                            t.push_str(&ftr(" · {} off", &[&pct_label(l.discount_pct) as &dyn std::fmt::Display]));
                                        }
                                        t
                                    })),
                            )
                            .child(line_price),
                    )
                    .when(selected, |d| d.child(self.discount_chips(p, Some(i), l.discount_pct, cx)))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                div()
                                    .id(("minus", i))
                                    .size(px(30.))
                                    .rounded_full()
                                    .border_1()
                                    .border_color(p.border)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(|d| d.bg(p.bg))
                                    .child(if l.qty == 1 { "×" } else { "−" })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let before = this.cart.lines.len();
                                        this.cart.change_qty(i, -1);
                                        if this.cart.lines.len() != before {
                                            this.selected_line = None;
                                        }
                                        cx.stop_propagation();
                                        cx.notify();
                                    })),
                            )
                            .child(div().w(px(26.)).text_center().font_weight(FontWeight::SEMIBOLD).child(l.qty.to_string()))
                            .child(
                                div()
                                    .id(("plus", i))
                                    .size(px(30.))
                                    .rounded_full()
                                    .border_1()
                                    .border_color(p.border)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(|d| d.bg(p.bg))
                                    .child("+")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let line = this.cart.lines[i].clone();
                                        if let Some(item) = this.store.items.iter().find(|it| it.id == line.item_id).cloned() {
                                            if item.track_stock
                                                && this.store.settings.inventory.block_out_of_stock
                                                && this.cart.qty_of(item.id) as i64 >= item.stock
                                            {
                                                this.toast(ftr("{} is out of stock", &[&item.name as &dyn std::fmt::Display]), true, cx);
                                                return;
                                            }
                                        }
                                        this.cart.change_qty(i, 1);
                                        cx.stop_propagation();
                                        cx.notify();
                                    })),
                            ),
                    ),
            );
        }
        let empty = self.cart.is_empty();

        let eff = self.effective_method();
        let method_tile = |id: &'static str, label: &str, m: PayMethod| {
            let active = eff == Some(m);
            v_flex()
                .id(id)
                .flex_1()
                .h(px(48.))
                .rounded_full()
                .border_1()
                .border_color(if active { p.secondary_container } else { p.outline })
                .when(active, |d| d.bg(p.secondary_container).text_color(p.on_secondary_container))
                .items_center()
                .justify_center()
                .cursor_pointer()
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .child(tr(label).to_string())
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.pay_method = m;
                    cx.notify();
                }))
        };
        let cash_on = self.store.settings.payments.cash_enabled;
        let mut methods = h_flex().gap_2().when(cash_on, |d| d.child(method_tile("pm-cash", "Cash", PayMethod::Cash)));
        if gateway != QrisGateway::None {
            methods = methods.child(method_tile("pm-qris", &ftr("QRIS · {}", &[&gateway.label() as &dyn std::fmt::Display]), PayMethod::Qris));
        }

        v_flex()
            .w(px(420.))
            .h_full()
            .bg(p.bg)
            .child(
                h_flex()
                    .px_5()
                    .pt_6()
                    .pb_4()
                    .justify_between()
                    .child(div().text_size(px(28.)).font_weight(FontWeight::BOLD).child(tr("Your order")))
                    .when(!empty, |d| {
                        d.child(
                            div()
                                .id("clear")
                                .text_sm()
                                .text_color(p.muted)
                                .cursor_pointer()
                                .hover(|d| d.text_color(p.fg))
                                .child(tr("Clear"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.cart = Cart::default();
                                    this.selected_line = None;
                                    cx.notify();
                                })),
                        )
                    }),
            )
            .child(div().id("cart").flex_1().min_h_0().overflow_y_scroll().px_5().child(if empty {
                v_flex().pt_16().items_center().gap_1().text_color(p.muted).child(tr("No items yet")).child(div().text_sm().child(tr("Tap a service or item to add it"))).into_any_element()
            } else {
                lines.into_any_element()
            }))
            .child(
                v_flex()
                    .m_4()
                    .p_5()
                    .gap_4()
                    .rounded_3xl()
                    .bg(p.panel)
                    .child(
                        h_flex()
                            .justify_between()
                            .items_end()
                            .child(
                                v_flex()
                                    .child(div().font_weight(FontWeight::SEMIBOLD).child(tr("Total Price")))
                                    .child(div().text_sm().text_color(p.muted).child({
                                        let saved = self.cart.savings(&self.store.settings.tax);
                                        let mut t = if totals.tax != 0 {
                                            ftr("Including {} {}", &[&self.store.settings.tax.label as &dyn std::fmt::Display, &self.money(totals.tax) as &dyn std::fmt::Display])
                                        } else {
                                            ftr("{} items", &[&self.cart.item_count() as &dyn std::fmt::Display])
                                        };
                                        if saved > 0 {
                                            t.push_str(&ftr(" · saved {}", &[&self.money(saved) as &dyn std::fmt::Display]));
                                        }
                                        t
                                    })),
                            )
                            .child(div().text_size(px(30.)).font_weight(FontWeight::BOLD).child(self.money(totals.total))),
                    )
                    .when(!empty, |d| {
                        let open = self.show_order_discount || self.cart.discount_pct > 0.0;
                        d.child(
                            v_flex()
                                .gap_2()
                                .child(
                                    h_flex()
                                        .id("od-toggle")
                                        .justify_between()
                                        .text_sm()
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.show_order_discount = !this.show_order_discount;
                                            cx.notify();
                                        }))
                                        .child(div().text_color(p.muted).child(if open { tr("Order discount") } else { tr("+ Add order discount") }))
                                        .when(totals.discount > 0, |d| {
                                            d.child(div().text_color(p.accent).child(format!("{} · −{}", pct_label(self.cart.discount_pct), self.money(totals.discount))))
                                        }),
                                )
                                .when(open, |d| d.child(self.discount_chips(p, None, self.cart.discount_pct, cx))),
                        )
                    })
                    .child(methods)
                    .child(
                        div()
                            .id("charge")
                            .h(px(56.))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .font_weight(FontWeight::MEDIUM)
                            .text_size(px(16.))
                            .bg(if empty { p.fg.opacity(0.12) } else { p.accent })
                            .text_color(if empty { p.fg.opacity(0.38) } else { p.on_accent })
                            .when(!empty, |d| d.shadow_md())
                            .when(!empty, |d| d.cursor_pointer().hover(|d| d.opacity(0.92)).active(|d| d.opacity(0.8)))
                            .child(if empty { tr("Charge").to_string() } else { ftr("Charge {}", &[&self.money(totals.total) as &dyn std::fmt::Display]) })
                            .on_click(cx.listener(|this, _, window, cx| this.start_checkout(window, cx))),
                    ),
            )
    }

    /// None / presets / Custom chips. `target` None = whole order.
    fn discount_chips(&self, p: &Pal, target: Option<usize>, current: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let key = target.map(|i| i + 1).unwrap_or(0);
        let chip = |id: SharedString, label: String, active: bool| {
            div()
                .id(id)
                .px_2p5()
                .py_1()
                .rounded_md()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .cursor_pointer()
                .border_1()
                .rounded_lg()
                .when(active, |d| d.bg(p.secondary_container).text_color(p.on_secondary_container).border_color(p.secondary_container))
                .when(!active, |d| d.border_color(p.outline).hover(|d| d.bg(p.fg.opacity(0.08))))
                .child(label)
        };
        let presets = self.store.settings.discounts.presets.clone();
        let is_preset = presets.iter().any(|v| (*v - current).abs() < 0.01);
        let mut row = h_flex().flex_wrap().gap_2();
        row = row.child(chip(format!("d-none-{key}").into(), tr("None").into(), current == 0.0).on_click(cx.listener(move |this, _, _, cx| this.set_discount(target, 0.0, cx))));
        for (j, v) in presets.into_iter().enumerate() {
            row = row.child(
                chip(format!("d-{key}-{j}").into(), pct_label(v), (v - current).abs() < 0.01)
                    .on_click(cx.listener(move |this, _, _, cx| this.set_discount(target, v, cx))),
            );
        }
        row.child(
            chip(format!("d-custom-{key}").into(), if current > 0.0 && !is_preset { pct_label(current) } else { tr("Custom").into() }, current > 0.0 && !is_preset)
                .on_click(cx.listener(move |this, _, window, cx| this.open_custom_discount(target, window, cx))),
        )
    }

    fn overlay(&self, p: &Pal, width: f32, content: impl IntoElement) -> Div {
        div()
            .absolute()
            .inset_0()
            .bg(hex(0x000000).opacity(0.55))
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .id("modal")
                    .occlude()
                    .w(px(width))
                    .max_h(relative(0.94))
                    .overflow_y_scroll()
                    .rounded_xl()
                    .bg(p.card)
                    .border_1()
                    .border_color(p.border)
                    .shadow_2xl()
                    .p_6()
                    .child(content),
            )
    }

    fn render_keypad(&self, p: &Pal, field: &'static str, cx: &mut Context<Self>) -> impl IntoElement {
        let keys = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "000", "0", "⌫"];
        let mut grid = h_flex().flex_wrap().gap_2();
        for k in keys {
            grid = grid.child(
                div()
                    .id(SharedString::from(format!("key-{field}-{k}")))
                    .w(px(112.))
                    .h(px(54.))
                    .rounded_lg()
                    .bg(p.panel)
                    .border_1()
                    .border_color(p.border)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xl()
                    .font_weight(FontWeight::SEMIBOLD)
                    .cursor_pointer()
                    .hover(|d| d.bg(p.accent.opacity(0.12)))
                    .active(|d| d.bg(p.accent.opacity(0.25)))
                    .child(k)
                    .on_click(cx.listener(move |this, _, window, cx| this.keypad(field, k, window, cx))),
            );
        }
        grid.w(px(352.))
    }

    fn render_price_entry(&self, p: &Pal, pe: &PriceEntry, cx: &mut Context<Self>) -> impl IntoElement {
        let title = if pe.custom { tr("Custom amount").to_string() } else { pe.name.clone() };
        if let Some(target) = pe.discount_for {
            let base = self.discount_base(target);
            let by_price = pe.by_price;
            let preview = if by_price {
                parse_amount(&self.val("disc_price", cx), self.cur()).map(|price| {
                    let pct = pct_for_price(base, price);
                    ftr("{} off · was {}", &[&pct_label((pct * 10.0).round() / 10.0) as &dyn std::fmt::Display, &self.money(base) as &dyn std::fmt::Display])
                })
            } else {
                self.val("pct", cx).trim().replace(',', ".").parse::<f32>().ok().filter(|v| *v <= 100.0).map(|v| {
                    ftr("New price {} · was {}", &[&self.money(base - pct_of(base, v)) as &dyn std::fmt::Display, &self.money(base) as &dyn std::fmt::Display])
                })
            };
            let tab = |id: &'static str, label: &'static str, on: bool, val: bool| {
                div()
                    .id(id)
                    .flex_1()
                    .py_2()
                    .rounded_lg()
                    .text_center()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .cursor_pointer()
                    .when(on, |d| d.bg(p.fg).text_color(p.bg))
                    .when(!on, |d| d.text_color(p.muted))
                    .child(label)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if let Some(pe) = this.price_entry.as_mut() {
                            pe.by_price = val;
                        }
                        let field = if val { "disc_price" } else { "pct" };
                        this.input(field).update(cx, |s, cx| s.focus(window, cx));
                        cx.notify();
                    }))
            };
            let field = if by_price { "disc_price" } else { "pct" };
            return self.overlay(
                p,
                420.,
                v_flex()
                    .gap_4()
                    .items_center()
                    .child(div().text_xl().font_weight(FontWeight::BOLD).child(title))
                    .child(
                        h_flex()
                            .w_full()
                            .p_1()
                            .rounded_xl()
                            .bg(p.bg)
                            .child(tab("dm-pct", "Percent off", !by_price, false))
                            .child(tab("dm-price", "New price", by_price, true)),
                    )
                    .child(div().w_full().child(if by_price {
                        Input::new(self.input("disc_price")).large().prefix(div().text_color(p.muted).child(self.cur().symbol.clone())).into_any_element()
                    } else {
                        Input::new(self.input("pct")).large().suffix(div().text_color(p.muted).child("%")).into_any_element()
                    }))
                    .child(div().h(px(20.)).text_sm().text_color(p.muted).child(preview.unwrap_or_default()))
                    .child(self.render_keypad(p, field, cx))
                    .child(
                        h_flex()
                            .w_full()
                            .gap_2()
                            .child(Button::new("pe-cancel").label(tr("Cancel")).large().flex_1().on_click(cx.listener(|this, _, _, cx| {
                                this.price_entry = None;
                                cx.notify();
                            })))
                            .child(Button::new("pe-add").label(tr("Apply discount")).primary().large().flex_1().on_click(cx.listener(|this, _, window, cx| this.confirm_price(window, cx)))),
                    ),
            );
        }
        self.overlay(
            p,
            420.,
            v_flex()
                .gap_4()
                .items_center()
                .child(div().text_xl().font_weight(FontWeight::BOLD).child(title))
                .when(pe.custom, |d| d.child(div().w_full().child(Input::new(self.input("custom_name")))))
                .child(div().w_full().child(Input::new(self.input("price")).large().prefix(div().text_color(p.muted).child(self.cur().symbol.clone()))))
                .child(self.render_keypad(p, "price", cx))
                .child(
                    h_flex()
                        .w_full()
                        .gap_2()
                        .child(Button::new("pe-cancel").label(tr("Cancel")).large().flex_1().on_click(cx.listener(|this, _, _, cx| {
                            this.price_entry = None;
                            cx.notify();
                        })))
                        .child(Button::new("pe-add").label(tr("Add to sale")).primary().large().flex_1().on_click(cx.listener(|this, _, window, cx| this.confirm_price(window, cx)))),
                ),
        )
    }

    fn render_checkout(&self, p: &Pal, cx: &mut Context<Self>) -> impl IntoElement {
        let co = self.checkout.as_ref().unwrap();
        let total = self.totals().total;
        let gateway = self.store.settings.payments.gateway;
        let method_btn = |id: &'static str, label: String, active: bool| {
            div()
                .id(id)
                .flex_1()
                .py_3()
                .rounded_lg()
                .text_center()
                .font_weight(FontWeight::SEMIBOLD)
                .cursor_pointer()
                .border_2()
                .border_color(if active { p.accent } else { p.border })
                .when(active, |d| d.bg(p.accent.opacity(0.12)).text_color(p.accent))
                .child(label)
        };
        let mut methods = h_flex().gap_2().w_full().when(self.store.settings.payments.cash_enabled, |d| {
            d.child(method_btn("m-cash", tr("Cash").into(), co.method == PayMethod::Cash).on_click(cx.listener(|this, _, window, cx| {
                if let Some(co) = this.checkout.as_mut() {
                    co.method = PayMethod::Cash;
                    co.generation += 1;
                }
                this.input("cash").update(cx, |s, cx| s.focus(window, cx));
                cx.notify();
            })))
        });
        if gateway != QrisGateway::None {
            methods = methods.child(
                method_btn("m-qris", ftr("QRIS · {}", &[&gateway.label() as &dyn std::fmt::Display]), co.method == PayMethod::Qris)
                    .on_click(cx.listener(|this, _, _, cx| this.start_qris(cx))),
            );
        }

        let body = match co.method {
            PayMethod::Cash => {
                let received = self.cash_received(cx);
                let change = received.map(|r| r - total);
                let mut quick = h_flex().flex_wrap().gap_2();
                for (i, amount) in quick_cash(total, self.cur()).into_iter().enumerate() {
                    let label = if i == 0 { tr("Exact").to_string() } else { format_number(amount, self.cur()) };
                    quick = quick.child(Button::new(("quick", i)).label(label).on_click(cx.listener(move |this, _, window, cx| {
                        let v = format_number(amount, this.cur());
                        this.set("cash", v, window, cx);
                        cx.notify();
                    })));
                }
                v_flex()
                    .gap_3()
                    .child(Input::new(self.input("cash")).large().prefix(div().text_color(p.muted).child(self.cur().symbol.clone())))
                    .child(quick)
                    .child(div().flex().justify_center().child(self.render_keypad(p, "cash", cx)))
                    // Change only shows when there is change.
                    .when_some(change.filter(|c| *c > 0), |d, c| {
                        d.child(
                            h_flex()
                                .justify_between()
                                .p_4()
                                .rounded_lg()
                                .bg(p.success.opacity(0.12))
                                .child(div().text_color(p.success).font_weight(FontWeight::SEMIBOLD).child(tr("Change")))
                                .child(div().text_2xl().font_weight(FontWeight::BOLD).text_color(p.success).child(self.money(c))),
                        )
                    })
                    .when_some(change.filter(|c| *c < 0), |d, c| {
                        d.child(
                            h_flex()
                                .justify_between()
                                .p_4()
                                .rounded_lg()
                                .bg(p.danger.opacity(0.12))
                                .text_color(p.danger)
                                .child(tr("Not enough"))
                                .child(div().font_weight(FontWeight::BOLD).child(ftr("short {}", &[&self.money(-c) as &dyn std::fmt::Display]))),
                        )
                    })
                    .child(
                        Button::new("complete")
                            .label(if received.is_none() { tr("Paid exact amount").to_string() } else { tr("Complete sale").to_string() })
                            .primary()
                            .large()
                            .w_full()
                            .disabled(change.is_some_and(|c| c < 0))
                            .on_click(cx.listener(|this, _, window, cx| this.complete_cash(window, cx))),
                    )
                    .into_any_element()
            }
            PayMethod::Qris => match &co.qris {
                QrisState::Idle | QrisState::Creating => v_flex()
                    .h(px(360.))
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .text_color(p.muted)
                    
                    .child(tr("Creating QRIS…"))
                    .into_any_element(),
                QrisState::Error(e) => v_flex()
                    .gap_3()
                    .items_center()
                    .py_8()
                    
                    .child(div().text_color(p.danger).text_center().child(e.clone()))
                    .child(Button::new("qris-retry").label(tr("Try again")).primary().on_click(cx.listener(|this, _, _, cx| this.start_qris(cx))))
                    .into_any_element(),
                QrisState::Waiting { charge, size, cells } => {
                    let n = *size;
                    let module = (300.0 / (n as f32 + 4.0)).floor().max(2.0);
                    let mut qr = v_flex().p(px(module * 2.0)).bg(hex(0xffffff)).rounded_lg();
                    for row in 0..n {
                        let mut r = h_flex();
                        for col in 0..n {
                            r = r.child(div().size(px(module)).when(cells[row * n + col], |d| d.bg(hex(0x000000))));
                        }
                        qr = qr.child(r);
                    }
                    v_flex()
                        .gap_3()
                        .items_center()
                        .child(qr)
                        .child(div().text_color(p.muted).text_sm().child(tr("Ask the customer to scan with any QRIS app")))
                        .child(h_flex().gap_2().items_center().child(div().size(px(8.)).rounded_full().bg(p.warning)).child(tr("Waiting for payment…")))
                        .child(div().text_xs().text_color(p.muted).child(ftr("Order {}", &[&charge.order_id as &dyn std::fmt::Display])))
                        .when(!self.store.settings.payments.production, |d| {
                            d.child(div().text_xs().text_color(p.warning).child(tr("Sandbox mode — use the gateway's simulator to pay")))
                        })
                        .into_any_element()
                }
            },
        };

        self.overlay(
            p,
            460.,
            v_flex()
                .gap_4()
                .child(
                    h_flex()
                        .justify_between()
                        .child(div().text_lg().font_weight(FontWeight::BOLD).child(tr("Payment")))
                        .child(Button::new("co-close").label("✕").ghost().on_click(cx.listener(|this, _, _, cx| this.close_checkout(cx)))),
                )
                .child(
                    v_flex()
                        .items_center()
                        .py_2()
                        .child(div().text_sm().text_color(p.muted).child(tr("Total")))
                        .child(div().text_size(px(40.)).font_weight(FontWeight::BOLD).child(self.money(total))),
                )
                .child(methods)
                .child(body),
        )
    }

    fn render_done(&self, p: &Pal, cx: &mut Context<Self>) -> impl IntoElement {
        let (sale, img) = self.done.as_ref().unwrap();
        let can_print = self.store.settings.printer.kind != PrinterKind::None;
        let preview_w = 260.0;
        let r = self.store.settings.receipt.design.paper.dots() as f32;
        self.overlay(
            p,
            720.,
            h_flex()
                .gap_6()
                .items_start()
                .child(
                    v_flex()
                        .flex_1()
                        .gap_3()
                        .items_center()
                        .pt_6()
                        .child(
                            div()
                                .size(px(72.))
                                .rounded_full()
                                .bg(p.success.opacity(0.15))
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(36.))
                                .text_color(p.success)
                                .child("✓"),
                        )
                        .child(div().text_xl().font_weight(FontWeight::BOLD).child(tr("Payment complete")))
                        .child(div().text_color(p.muted).child(format!("{} · {}", sale.payment.label(), self.money(sale.totals.total))))
                        .when(sale.change > 0, |d| {
                            d.child(
                                v_flex()
                                    .items_center()
                                    .mt_2()
                                    .p_4()
                                    .w_full()
                                    .rounded_lg()
                                    .bg(p.success.opacity(0.12))
                                    .child(div().text_sm().text_color(p.success).child(tr("Change")))
                                    .child(div().text_size(px(34.)).font_weight(FontWeight::BOLD).text_color(p.success).child(self.money(sale.change))),
                            )
                        })
                        .child(
                            v_flex()
                                .w_full()
                                .gap_2()
                                .mt_4()
                                .when(can_print, |d| {
                                    let s2 = sale.clone();
                                    d.child(
                                        Button::new("reprint")
                                            .label(if self.printing { tr("Printing…") } else { tr("Print receipt") })
                                            .large()
                                            .w_full()
                                            .loading(self.printing)
                                            .on_click(cx.listener(move |this, _, _, cx| this.print_sale(&s2, cx))),
                                    )
                                })
                                .child(Button::new("new-sale").label(tr("New sale")).primary().large().w_full().on_click(cx.listener(|this, _, _, cx| {
                                    this.done = None;
                                    cx.notify();
                                }))),
                        ),
                )
                .child(
                    div()
                        .id("done-receipt")
                        .w(px(preview_w + 24.))
                        .max_h(px(560.))
                        .overflow_y_scroll()
                        .p_3()
                        .rounded_lg()
                        .bg(hex(0xe5e7eb))
                        .child(img_el(img.clone(), preview_w, r)),
                ),
        )
    }

    // ------------------------------------------------------------ Items

    fn render_items(&self, p: &Pal, cx: &mut Context<Self>) -> impl IntoElement {
        let mut list = v_flex().gap_2();
        for item in &self.store.items {
            let it = item.clone();
            let selected = self.edit_item.as_ref().is_some_and(|e| e.id == item.id);
            list = list.child(
                h_flex()
                    .id(("it-row", item.id))
                    .gap_3()
                    .p_3()
                    .rounded_lg()
                    .bg(p.card)
                    .border_1()
                    .border_color(if selected { p.accent } else { p.border })
                    .cursor_pointer()
                    .child(
                        v_flex()
                            .flex_1()
                            .child(div().font_weight(FontWeight::SEMIBOLD).child(item.name.clone()))
                            .child(div().text_sm().text_color(p.muted).child(
                                [item.note.clone(), item.sku.clone()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · "),
                            )),
                    )
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(if item.price > 0 { self.money(item.price) } else { tr("Open price").into() }))
                    .on_click(cx.listener(move |this, _, window, cx| this.edit(Some(it.clone()), window, cx))),
            );
        }

        let editor = if let Some(item) = &self.edit_item {
            card(p)
                .w(px(460.))
                .child(div().text_lg().font_weight(FontWeight::BOLD).child(if item.id == 0 { tr("New item") } else { tr("Edit item") }))
                .child(field(p, tr("Name"), Input::new(self.input("it_name"))))
                .child(field(p, tr("Subtitle (optional)"), Input::new(self.input("it_note"))))
                .child(field(p, tr("Price"), Input::new(self.input("it_price")).prefix(div().text_color(p.muted).child(self.cur().symbol.clone()))))
                .child(div().text_xs().text_color(p.muted).child(tr("No price = the cashier types the amount at checkout (handy for services).")))
                .child(field(p, tr("SKU / code"), Input::new(self.input("it_sku"))))
                .child(
                    Switch::new("track")
                        .label(tr("Track stock for this item"))
                        .checked(item.track_stock)
                        .on_click(cx.listener(|this, v: &bool, _, cx| {
                            if let Some(e) = this.edit_item.as_mut() {
                                e.track_stock = *v;
                            }
                            cx.notify();
                        })),
                )
                .when(item.track_stock, |d| {
                    d.child(
                        h_flex()
                            .gap_3()
                            .child(div().flex_1().child(field(p, tr("In stock"), Input::new(self.input("it_stock")))))
                            .child(div().flex_1().child(field(p, tr("Warn when at or below"), Input::new(self.input("it_low"))))),
                    )
                })
                .child(
                    h_flex()
                        .gap_2()
                        .pt_2()
                        .when(item.id != 0, |d| d.child(Button::new("it-del").label(tr("Delete")).danger().on_click(cx.listener(|this, _, _, cx| this.delete_item(cx)))))
                        .child(div().flex_1())
                        .child(Button::new("it-cancel").label(tr("Close")).ghost().on_click(cx.listener(|this, _, _, cx| {
                            this.edit_item = None;
                            cx.notify();
                        })))
                        .child(Button::new("it-save").label(tr("Save item")).primary().on_click(cx.listener(|this, _, _, cx| this.save_item(cx)))),
                )
                .into_any_element()
        } else {
            v_flex()
                .w(px(460.))
                .items_center()
                .pt_24()
                .gap_2()
                .text_color(p.muted)
                
                .child(tr("Pick an item to edit, or add a new one"))
                .into_any_element()
        };

        h_flex()
            .size_full()
            .gap_4()
            .p_4()
            .items_start()
            .child(
                v_flex()
                    .flex_1()
                    .h_full()
                    .gap_3()
                    .child(
                        h_flex()
                            .justify_between()
                            .child(div().text_xl().font_weight(FontWeight::BOLD).child(ftr("Items ({})", &[&self.store.items.len() as &dyn std::fmt::Display])))
                            .child(Button::new("new-item").label(tr("＋ New item")).primary().on_click(cx.listener(|this, _, window, cx| this.edit(None, window, cx)))),
                    )
                    .child(div().id("items-list").flex_1().min_h_0().overflow_y_scroll().child(list)),
            )
            .child(div().id("items-editor").h_full().overflow_y_scroll().child(editor))
    }

    // ------------------------------------------------------------ Inventory

    fn render_inventory(&self, p: &Pal, cx: &mut Context<Self>) -> impl IntoElement {
        let filters = ["All", "Tracked", "Low stock", "Out of stock"];
        let mut fbar = h_flex().gap_1();
        for (i, f) in filters.iter().enumerate() {
            let active = self.inv_filter == i as u8;
            fbar = fbar.child(
                Button::new(("inv-f", i))
                    .label(tr(f))
                    .small()
                    .when(active, |b| b.primary())
                    .when(!active, |b| b.ghost())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.inv_filter = i as u8;
                        cx.notify();
                    })),
            );
        }
        let value: i64 = self.store.items.iter().filter(|i| i.track_stock).map(|i| i.price * i.stock.max(0)).sum();
        let low = self.store.items.iter().filter(|i| i.stock_state() == StockState::Low).count();
        let out = self.store.items.iter().filter(|i| i.stock_state() == StockState::Out).count();
        let stat = |label: &str, v: String, col: Hsla| {
            card(p).flex_1().gap_1().child(div().text_sm().text_color(p.muted).child(tr(label).to_string())).child(div().text_2xl().font_weight(FontWeight::BOLD).text_color(col).child(v))
        };

        let mut rows = v_flex();
        rows = rows.child(
            h_flex()
                .px_3()
                .py_2()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(p.muted)
                .child(div().flex_1().child(tr("ITEM")))
                .child(div().w(px(110.)).child(tr("SKU")))
                .child(div().w(px(80.)).text_right().child(tr("STOCK")))
                .child(div().w(px(80.)).text_right().child(tr("LOW AT")))
                .child(div().w(px(120.)).text_right().child(tr("STATUS"))),
        );
        for item in self.store.items.iter().filter(|i| match self.inv_filter {
            1 => i.track_stock,
            2 => i.stock_state() == StockState::Low,
            3 => i.stock_state() == StockState::Out,
            _ => true,
        }) {
            let id = item.id;
            let (status, col) = match item.stock_state() {
                StockState::Untracked => (tr("Not tracked"), p.muted),
                StockState::Ok => ("OK", p.success),
                StockState::Low => (tr("Low"), p.warning),
                StockState::Out => (tr("Out of stock"), p.danger),
            };
            let sel = self.inv_selected == Some(id);
            rows = rows.child(
                h_flex()
                    .id(("inv", id))
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .cursor_pointer()
                    .when(sel, |d| d.bg(p.accent.opacity(0.12)))
                    .hover(|d| d.bg(p.panel))
                    .child(div().flex_1().child(item.name.clone()))
                    .child(div().w(px(110.)).text_color(p.muted).text_sm().child(item.sku.clone()))
                    .child(div().w(px(80.)).text_right().font_weight(FontWeight::SEMIBOLD).child(if item.track_stock { item.stock.to_string() } else { "—".into() }))
                    .child(div().w(px(80.)).text_right().text_color(p.muted).child(if item.track_stock { item.low_stock.to_string() } else { "—".into() }))
                    .child(h_flex().w(px(120.)).justify_end().child(div().px_2().py_0p5().rounded_full().text_xs().bg(col.opacity(0.15)).text_color(col).child(status)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.inv_selected = Some(id);
                        cx.notify();
                    })),
            );
        }

        let side = if let Some(item) = self.inv_selected.and_then(|id| self.store.items.iter().find(|i| i.id == id)) {
            let mut hist = v_flex().gap_1();
            for mv in self.store.moves.iter().rev().filter(|m| m.item_id == item.id).take(14) {
                let when = chrono::DateTime::parse_from_rfc3339(&mv.timestamp).map(|d| d.format("%d/%m %H:%M").to_string()).unwrap_or_default();
                hist = hist.child(
                    h_flex()
                        .text_sm()
                        .gap_2()
                        .child(div().w(px(84.)).text_color(p.muted).child(when))
                        .child(div().flex_1().child(format!("{} {}", mv.reason.label(), if mv.note.is_empty() { String::new() } else { format!("· {}", mv.note) })))
                        .child(div().font_weight(FontWeight::SEMIBOLD).text_color(if mv.delta < 0 { p.danger } else { p.success }).child(format!("{:+}", mv.delta)))
                        .child(div().w(px(44.)).text_right().text_color(p.muted).child(mv.stock_after.to_string())),
                );
            }
            card(p)
                .w(px(420.))
                .child(h_flex().gap_3().child(
                    v_flex()
                        .child(div().text_lg().font_weight(FontWeight::BOLD).child(item.name.clone()))
                        .child(div().text_sm().text_color(p.muted).child(if item.track_stock { ftr("{} in stock", &[&item.stock as &dyn std::fmt::Display]) } else { tr("Stock not tracked yet").into() })),
                ))
                .child(field(p, tr("Quantity"), Input::new(self.input("inv_qty"))))
                .child(field(p, tr("Note"), Input::new(self.input("inv_note"))))
                .child(
                    h_flex()
                        .gap_2()
                        .child(Button::new("restock").label(tr("＋ Add stock")).primary().flex_1().on_click(cx.listener(|this, _, window, cx| this.inventory_apply(StockReason::Restock, window, cx))))
                        .child(Button::new("count").label(tr("Set counted amount")).flex_1().on_click(cx.listener(|this, _, window, cx| this.inventory_apply(StockReason::Adjust, window, cx)))),
                )
                .child(section_title(p, tr("History")))
                .child(hist)
                .into_any_element()
        } else {
            v_flex().w(px(420.)).items_center().pt_24().gap_2().text_color(p.muted).child(tr("Select an item to restock or count it")).into_any_element()
        };

        h_flex()
            .size_full()
            .gap_4()
            .p_4()
            .items_start()
            .child(
                v_flex()
                    .flex_1()
                    .h_full()
                    .gap_3()
                    .child(
                        h_flex()
                            .justify_between()
                            .child(div().text_xl().font_weight(FontWeight::BOLD).child(tr("Inventory")))
                            .child(h_flex().gap_2().child(fbar).child(Button::new("inv-xlsx").label(tr("Export Excel")).on_click(cx.listener(|this, _, _, cx| this.export_xlsx(export::Range::All, cx))))),
                    )
                    .child(
                        h_flex()
                            .gap_3()
                            .child(stat("Stock value", self.money(value), p.fg))
                            .child(stat("Low stock", low.to_string(), if low > 0 { p.warning } else { p.fg }))
                            .child(stat("Out of stock", out.to_string(), if out > 0 { p.danger } else { p.fg })),
                    )
                    .child(div().id("inv-rows").flex_1().min_h_0().overflow_y_scroll().rounded_lg().bg(p.card).border_1().border_color(p.border).p_2().child(rows)),
            )
            .child(side)
    }

    // ------------------------------------------------------------ Sales

    fn render_sales(&mut self, p: &Pal, cx: &mut Context<Self>) -> impl IntoElement {
        let range = self.sales_range;
        let sales: Vec<&Sale> = self.store.sales.iter().rev().filter(|s| range.contains(&s.timestamp)).collect();
        let revenue: i64 = sales.iter().map(|s| s.totals.total).sum();
        let cash: i64 = sales.iter().filter(|s| matches!(s.payment, Payment::Cash)).map(|s| s.totals.total).sum();
        let items: u32 = sales.iter().flat_map(|s| &s.lines).map(|l| l.qty).sum();

        let mut rbar = h_flex().flex_wrap().gap_2().items_center();
        for (i, r) in export::Range::PRESETS.into_iter().enumerate() {
            let on = r == range;
            rbar = rbar.child(
                div()
                    .id(("range", i))
                    .px_3()
                    .h(px(32.))
                    .flex()
                    .items_center()
                    .rounded_lg()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .cursor_pointer()
                    .border_1()
                    .when(on, |d| d.bg(p.secondary_container).text_color(p.on_secondary_container).border_color(p.secondary_container))
                    .when(!on, |d| d.border_color(p.outline).text_color(p.muted).hover(|d| d.bg(p.fg.opacity(0.08))))
                    .child(if on { format!("✓  {}", r.label()) } else { r.label() })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.sales_range = r;
                        this.sale_selected = None;
                        cx.notify();
                    })),
            );
        }
        let today = chrono::Local::now().date_naive();
        let jd = |d: chrono::NaiveDate| {
            use chrono::Datelike;
            jiff::civil::date(d.year() as i16, d.month() as i8, d.day() as i8)
        };
        let presets: Vec<DateRangePreset> = [export::Range::ThisWeek, export::Range::LastWeek, export::Range::ThisMonth, export::Range::LastMonth, export::Range::ThisYear]
            .into_iter()
            .filter_map(|r| r.bounds_on(today).map(|(a, b)| DateRangePreset::range(r.label(), jd(a), jd(b))))
            .collect();
        let custom_on = matches!(range, export::Range::Custom(..) | export::Range::Day(_) | export::Range::Month(_));
        rbar = rbar.child(
            div()
                .w(px(250.))
                .child(DatePicker::new(&self.range_picker).placeholder(if custom_on { range.label() } else { tr("Custom dates…").to_string() }).number_of_months(2).presets(presets)),
        );
        let stat = |label: &str, v: String| {
            card(p).flex_1().gap_1().child(div().text_sm().text_color(p.muted).child(tr(label).to_string())).child(div().text_2xl().font_weight(FontWeight::BOLD).child(v))
        };
        let prefix = self.store.settings.receipt.receipt_prefix.clone();
        let mut list = v_flex();
        for s in &sales {
            let n = s.number;
            let sel = self.sale_selected == Some(n);
            let when = chrono::DateTime::parse_from_rfc3339(&s.timestamp).map(|d| d.format("%d/%m %H:%M").to_string()).unwrap_or_default();
            list = list.child(
                h_flex()
                    .id(("sale", n))
                    .px_3()
                    .py_2()
                    .gap_3()
                    .rounded_md()
                    .cursor_pointer()
                    .when(sel, |d| d.bg(p.accent.opacity(0.12)))
                    .hover(|d| d.bg(p.panel))
                    .child(div().w(px(110.)).font_weight(FontWeight::SEMIBOLD).child(s.receipt_no(&prefix)))
                    .child(div().w(px(100.)).text_color(p.muted).child(when))
                    .child(div().flex_1().text_sm().text_color(p.muted).truncate().child(s.lines.iter().map(|l| format!("{}× {}", l.qty, l.name)).collect::<Vec<_>>().join(", ")))
                    .child(div().w(px(110.)).text_sm().child(s.payment.label()))
                    .child(div().w(px(120.)).text_right().font_weight(FontWeight::BOLD).child(self.money(s.totals.total)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.sale_selected = Some(n);
                        cx.notify();
                    })),
            );
        }
        let selected = self.sale_selected.and_then(|n| self.store.sales.iter().find(|s| s.number == n)).cloned();
        let side = if let Some(sale) = selected {
            let s = &self.store.settings;
            let img = self.render_png(&s.receipt.design, &sale, s, Mode::Print);
            let dots = s.receipt.design.paper.dots() as f32;
            let can_print = s.printer.kind != PrinterKind::None;
            v_flex()
                .w(px(340.))
                .gap_3()
                .child(div().id("sale-rcpt").max_h(px(560.)).overflow_y_scroll().p_3().rounded_lg().bg(hex(0xe5e7eb)).child(img_el(img, 300., dots)))
                .when(can_print, |d| d.child(Button::new("sale-reprint").label(tr("Reprint")).w_full().on_click(cx.listener(move |this, _, _, cx| this.print_sale(&sale, cx)))))
                .into_any_element()
        } else {
            v_flex().w(px(340.)).items_center().pt_24().gap_2().text_color(p.muted).child(tr("Select a sale to see its receipt")).into_any_element()
        };
        h_flex()
            .size_full()
            .gap_4()
            .p_4()
            .items_start()
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .gap_3()
                    .child(
                        h_flex()
                            .justify_between()
                            .child(div().text_xl().font_weight(FontWeight::BOLD).child(tr("Sales")))
                            .child(Button::new("xlsx").label(ftr("Export Excel ({})", &[&range.label() as &dyn std::fmt::Display])).primary().on_click(cx.listener(move |this, _, _, cx| this.export_xlsx(range, cx)))),
                    )
                    .child(rbar)
                    .child(
                        h_flex()
                            .gap_3()
                            .child(stat("Revenue", self.money(revenue)))
                            .child(stat("Sales", sales.len().to_string()))
                            .child(stat("Items sold", items.to_string()))
                            .child(stat("Cash / QRIS", format!("{} / {}", format_number(cash, self.cur()), format_number(revenue - cash, self.cur())))),
                    )
                    .child(
                        div().id("sales-list").flex_1().min_h_0().overflow_y_scroll().rounded_lg().bg(p.card).border_1().border_color(p.border).p_2().child(if sales.is_empty() {
                            v_flex().items_center().py_16().text_color(p.muted).child(tr("No sales in this period yet")).into_any_element()
                        } else {
                            list.into_any_element()
                        }),
                    ),
            )
            .child(side)
    }

    // ------------------------------------------------------------ Receipt designer

    fn render_designer(&mut self, p: &Pal, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.ensure_canvas();
        let d = &self.designer;
        let paper = d.draft.paper;
        let dots = paper.dots() as f32;
        // Screen pixels per receipt dot.
        let scale = (if paper == PaperWidth::Mm58 { 1.15 } else { 0.85 }) * d.zoom;
        let mm = scale * 8.0;
        let canvas_w = dots * scale;
        let margin = 4.0 * mm;

        // Toolbar
        let toolbar = h_flex()
            .gap_2()
            .p_2()
            .border_b_1()
            .border_color(p.border)
            .bg(p.panel)
            .child(Button::new("d-save").label(tr("Save")).primary().on_click(cx.listener(|this, _, _, cx| this.save_design(cx))))
            .child(Button::new("d-undo").label(tr("↶ Undo")).disabled(d.undo.is_empty()).on_click(cx.listener(|this, _, window, cx| this.undo(window, cx))))
            .child(Button::new("d-redo").label(tr("↷ Redo")).disabled(d.redo.is_empty()).on_click(cx.listener(|this, _, window, cx| this.redo(window, cx))))
            .child(Button::new("d-test").label(tr("Test print")).on_click(cx.listener(|this, _, _, cx| {
                let mut s = this.store.settings.clone();
                s.receipt.design = this.designer.draft.clone();
                let sale = receipt::sample_sale(&s);
                let dir = this.images_dir();
                this.background(
                    cx,
                    move || printer::send(&s.printer, &receipt::print_job(&sale, &s, &dir)),
                    |this, r, cx| match r {
                        Ok(()) => this.toast(tr("Test receipt printed"), false, cx),
                        Err(e) => this.toast(ftr("Print failed: {}", &[&format!("{e:#}") as &dyn std::fmt::Display]), true, cx),
                    },
                );
            })))
            .child(Button::new("d-logo").label(tr("Receipt logo…")).on_click(cx.listener(|this, _, _, cx| this.pick_image(1, cx))))
            .child(div().w(px(1.)).h(px(24.)).bg(p.border))
            .child(
                h_flex().gap_1().children([PaperWidth::Mm58, PaperWidth::Mm80].into_iter().enumerate().map(|(i, pw)| {
                    Button::new(("paper", i))
                        .label(pw.label())
                        .small()
                        .when(pw == paper, |b| b.primary())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if this.designer.draft.paper != pw {
                                this.snapshot();
                                this.designer.draft.set_paper(pw);
                                this.design_changed(cx);
                            }
                        }))
                })),
            )
            .child(div().w(px(1.)).h(px(24.)).bg(p.border))
            .child(div().text_sm().text_color(p.muted).child(tr("Template")))
            .children(Template::ALL.iter().enumerate().map(|(i, t)| {
                let t = *t;
                Button::new(("tpl", i)).label(t.label()).small().ghost().on_click(cx.listener(move |this, _, window, cx| {
                    this.snapshot();
                    let paper = this.designer.draft.paper;
                    this.designer.draft = ReceiptDesign::template(t, paper);
                    this.select(None, window, cx);
                    this.design_changed(cx);
                }))
            }))
            .child(div().flex_1())
            .child(
                Switch::new("d-preview").label(tr("Preview with a sale")).checked(d.preview_sale).on_click(cx.listener(|this, v: &bool, _, cx| {
                    this.designer.preview_sale = *v;
                    this.design_changed(cx);
                })),
            )
            .child(Button::new("d-zoom-out").label("−").small().on_click(cx.listener(|this, _, _, cx| {
                this.designer.zoom = (this.designer.zoom - 0.15).max(0.6);
                cx.notify();
            })))
            .child(div().text_sm().w(px(44.)).text_center().child(format!("{:.0}%", d.zoom * 100.)))
            .child(Button::new("d-zoom-in").label("+").small().on_click(cx.listener(|this, _, _, cx| {
                this.designer.zoom = (this.designer.zoom + 0.15).min(2.2);
                cx.notify();
            })));

        // Palette
        let mut palette = v_flex().gap_1();
        for (i, k) in ElKind::PALETTE.iter().enumerate() {
            let k = *k;
            palette = palette.child(
                h_flex()
                    .id(("pal", i))
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .text_sm()
                    .cursor_pointer()
                    .hover(|d| d.bg(p.accent.opacity(0.12)).text_color(p.accent))
                    .child(div().flex_1().child(k.label()))
                    .child(div().text_color(p.muted).child("＋"))
                    .on_click(cx.listener(move |this, _, window, cx| this.add_element(k, window, cx))),
            );
        }

        // Canvas: rendered receipt + clickable boxes on top.
        let img = d.image.clone().unwrap();
        let mut overlay = div().absolute().top_0().left_0().size_full();
        if !d.preview_sale {
            for e in &d.draft.elements {
                let id = e.id;
                let sel = d.selected == Some(id);
                overlay = overlay.child(
                    div()
                        .id(("el", id))
                        .absolute()
                        .left(px(e.x * mm))
                        .top(px(e.y * mm))
                        .w(px(e.w * mm))
                        .h(px(e.h * mm))
                        .border_1()
                        .border_dashed()
                        .border_color(if sel { p.accent } else { hex(0x94a3b8).opacity(0.45) })
                        .when(sel, |d| d.border_2())
                        .hover(|s| s.border_color(hex(0x3b82f6)))
                        .when(sel, |d| d.bg(p.accent.opacity(0.06)))
                        .cursor_move()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                                window.focus(&this.canvas_focus, cx);
                                this.select(Some(id), window, cx);
                                let el = this.selected_el().cloned().unwrap();
                                this.designer.drag = Some(Drag {
                                    id,
                                    mode: DragMode::Move,
                                    start: ev.position,
                                    orig: (el.x, el.y, el.w, el.h),
                                    before: this.designer.draft.clone(),
                                });
                                cx.stop_propagation();
                            }),
                        )
                        .when(sel, |d| {
                            d.child(
                                div()
                                    .id(("handle", id))
                                    .absolute()
                                    .right(px(-5.))
                                    .bottom(px(-5.))
                                    .size(px(10.))
                                    .rounded_sm()
                                    .bg(p.accent)
                                    .cursor(CursorStyle::ResizeUpLeftDownRight)
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                            let el = this.selected_el().cloned().unwrap();
                                            this.designer.drag = Some(Drag {
                                                id,
                                                mode: DragMode::Resize,
                                                start: ev.position,
                                                orig: (el.x, el.y, el.w, el.h),
                                                before: this.designer.draft.clone(),
                                            });
                                            cx.stop_propagation();
                                        }),
                                    ),
                            )
                        }),
                );
            }
        }
        let width_mm = d.draft.width_mm();
        let canvas = div()
            .id("canvas-scroll")
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .bg(if p.dark { hex(0x0d0f12) } else { hex(0xe2e5ea) })
            .track_focus(&self.canvas_focus)
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                let step = if ev.keystroke.modifiers.shift { 5.0 } else { 0.5 };
                let (dx, dy) = match ev.keystroke.key.as_str() {
                    "left" => (-step, 0.0),
                    "right" => (step, 0.0),
                    "up" => (0.0, -step),
                    "down" => (0.0, step),
                    "delete" | "backspace" => {
                        this.delete_selected(window, cx);
                        return;
                    }
                    "z" if (ev.keystroke.modifiers.control || ev.keystroke.modifiers.platform) => {
                        if ev.keystroke.modifiers.shift { this.redo(window, cx) } else { this.undo(window, cx) }
                        return;
                    }
                    "d" if (ev.keystroke.modifiers.control || ev.keystroke.modifiers.platform) => {
                        this.duplicate_selected(window, cx);
                        return;
                    }
                    _ => return,
                };
                let w = this.designer.draft.width_mm();
                this.update_el(cx, |e| {
                    e.x = (e.x + dx).clamp(0.0, (w - e.w).max(0.0));
                    e.y = (e.y + dy).max(0.0);
                });
                this.sync_element_fields(window, cx);
            }))
            .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, window, cx| {
                let Some(drag) = this.designer.drag.as_ref() else { return };
                if ev.pressed_button != Some(MouseButton::Left) {
                    return;
                }
                let dx = f32::from(ev.position.x - drag.start.x) / mm;
                let dy = f32::from(ev.position.y - drag.start.y) / mm;
                let snap = |v: f32| (v * 2.0).round() / 2.0;
                let (ox, oy, ow, oh) = drag.orig;
                let (id, mode) = (drag.id, drag.mode);
                if let Some(e) = this.designer.draft.elements.iter_mut().find(|e| e.id == id) {
                    match mode {
                        DragMode::Move => {
                            e.x = snap(ox + dx).clamp(0.0, (width_mm - e.w).max(0.0));
                            e.y = snap(oy + dy).max(0.0);
                        }
                        DragMode::Resize => {
                            e.w = snap(ow + dx).clamp(2.0, width_mm - e.x);
                            e.h = snap(oh + dy).max(1.0);
                        }
                    }
                }
                this.designer.dirty = true;
                this.sync_element_fields(window, cx);
                cx.notify();
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if let Some(drag) = this.designer.drag.take() {
                        if drag.before != this.designer.draft {
                            this.designer.undo.push(drag.before);
                            this.designer.redo.clear();
                        }
                    }
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    window.focus(&this.canvas_focus, cx);
                    this.select(None, window, cx);
                }),
            )
            .child(
                v_flex().items_center().py_8().child(
                    // The paper, with a little margin so it reads as a roll of paper.
                    div().p(px(margin)).bg(hex(0xffffff)).shadow_lg().rounded_sm().child(
                        div().w(px(canvas_w)).relative().child(img_el(img, canvas_w, dots)).child(overlay),
                    ),
                ),
            )
            .child(div().text_center().text_xs().text_color(p.muted).pb_6().child(
                tr("Drag to move · drag the corner to resize · arrows nudge (Shift = 5 mm) · Delete removes · Ctrl/Cmd+Z undo"),
            ));

        let props = self.render_props(p, window, cx);

        v_flex().size_full().child(toolbar).child(
            h_flex()
                .flex_1()
                .min_h_0()
                .child(
                    v_flex()
                        .w(px(210.))
                        .h_full()
                        .border_r_1()
                        .border_color(p.border)
                        .bg(p.panel)
                        .child(div().p_3().child(section_title(p, tr("Add to receipt"))))
                        .child(div().id("palette").flex_1().min_h_0().overflow_y_scroll().px_2().pb_3().child(palette)),
                )
                .child(canvas)
                .child(
                    div()
                        .id("props")
                        .w(px(300.))
                        .h_full()
                        .overflow_y_scroll()
                        .border_l_1()
                        .border_color(p.border)
                        .bg(p.panel)
                        .p_4()
                        .child(props),
                ),
        )
    }

    fn render_props(&self, p: &Pal, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(e) = self.selected_el().cloned() else {
            let d = &self.designer.draft;
            return v_flex()
                .gap_3()
                .child(section_title(p, tr("Paper")))
                .child(div().text_sm().child(format!("{} roll · {:.0} mm printable", d.paper.label(), d.width_mm())))
                .child(div().text_sm().text_color(p.muted).child(tr("Receipts grow with the number of items. Empty things (like Change when the customer paid exact) are left out and the rest moves up.")))
                .child(section_title(p, tr("Logo")))
                .child(div().text_sm().text_color(p.muted).child(if self.store.settings.receipt.logo.is_empty() {
                    tr("No logo yet — the Logo element prints your store name instead.").to_string()
                } else {
                    tr("Logo set. Use Logo… to replace it.").to_string()
                }))
                .child(Button::new("p-logo").label(tr("Choose logo…")).on_click(cx.listener(|this, _, _, cx| this.pick_image(1, cx))))
                .child(section_title(p, tr("Text placeholders")))
                .child(div().text_sm().text_color(p.muted).child(tr("{store} {address} {phone} {receipt} {date} {time} {total} {items} {payment}")))
                .child(div().text_sm().text_color(p.muted).pt_4().child(tr("Select an element on the receipt to edit it.")))
                .into_any_element();
        };
        let k = e.kind;
        let toggle = |id: &'static str, label: &'static str, on: bool, f: fn(&mut Element, bool)| {
            Switch::new(id).label(tr(label)).checked(on).on_click(cx.listener(move |this, v: &bool, _, cx| {
                let v = *v;
                this.update_el(cx, |e| f(e, v));
            }))
        };
        let mut aligns = h_flex().gap_1();
        for (i, (a, l)) in [(Align::Left, "Left"), (Align::Center, "Center"), (Align::Right, "Right")].into_iter().enumerate() {
            aligns = aligns.child(
                Button::new(("al", i)).label(tr(l)).small().when(e.align == a, |b| b.primary()).on_click(cx.listener(move |this, _, _, cx| this.update_el(cx, |e| e.align = a))),
            );
        }
        let num = |label: &str, key: &'static str| div().flex_1().child(field(p, tr(label), Input::new(self.input(key)).small()));

        v_flex()
            .gap_3()
            .child(h_flex().justify_between().child(div().text_lg().font_weight(FontWeight::BOLD).child(k.label())).child(div().text_xs().text_color(p.muted).child(format!("#{}", e.id))))
            .child(section_title(p, tr("Position (mm)")))
            .child(h_flex().gap_2().child(num("X", "el_x")).child(num("Y", "el_y")))
            .child(h_flex().gap_2().child(num("Width", "el_w")).child(num("Height", "el_h")))
            .when(k == ElKind::Text, |d| d.child(field(p, tr("Text"), Input::new(self.input("el_text")))))
            .when(k.is_value(), |d| d.child(field(p, tr("Label"), Input::new(self.input("el_label")))))
            .when(matches!(k, ElKind::Qr | ElKind::Barcode), |d| d.child(field(p, if k == ElKind::Qr { tr("QR content") } else { tr("Barcode content") }, Input::new(self.input("el_text")))))
            .when(k.has_font(), |d| {
                d.child(section_title(p, tr("Text style")))
                    .child(h_flex().gap_2().child(num("Size (pt)", "el_font")).child(div().flex_1()))
                    .child(toggle("p-bold", "Bold", e.bold, |e, v| e.bold = v))
                    .child(toggle("p-mono", "Monospace font", e.mono, |e, v| e.mono = v))
                    .child(toggle("p-invert", "White on black", e.invert, |e, v| e.invert = v))
            })
            .when(!matches!(k, ElKind::Line | ElKind::Box), |d| d.child(field(p, tr("Alignment"), aligns)))
            .when(matches!(k, ElKind::Line | ElKind::Box), |d| {
                d.child(h_flex().gap_2().child(num("Thickness (mm)", "el_thick")).child(div().flex_1())).child(toggle("p-dash", "Dashed", e.dashed, |e, v| e.dashed = v))
            })
            .when(k == ElKind::Items, |d| {
                d.child(section_title(p, tr("Item list")))
                    .child(toggle("p-qty", "Show quantity (2x)", e.show_qty, |e, v| e.show_qty = v))
                    .child(toggle("p-unit", "Show unit price line", e.show_unit_price, |e, v| e.show_unit_price = v))
            })
            .when(k.is_value(), |d| d.child(toggle("p-zero", "Hide when zero", e.hide_when_zero, |e, v| e.hide_when_zero = v)))
            .when(k == ElKind::Image, |d| d.child(Button::new("p-img").label(if e.image.is_empty() { tr("Choose image…") } else { tr("Replace image…") }).on_click(cx.listener(|this, _, _, cx| this.pick_image(0, cx)))))
            .when(k == ElKind::Logo, |d| d.child(Button::new("p-logo2").label(tr("Choose logo…")).on_click(cx.listener(|this, _, _, cx| this.pick_image(1, cx)))))
            .child(section_title(p, tr("Arrange")))
            .child(
                h_flex()
                    .gap_2()
                    .child(Button::new("p-dup").label(tr("Duplicate")).small().on_click(cx.listener(|this, _, window, cx| this.duplicate_selected(window, cx))))
                    .child(Button::new("p-center").label(tr("Center")).small().on_click(cx.listener(|this, _, window, cx| {
                        let w = this.designer.draft.width_mm();
                        this.update_el(cx, |e| e.x = ((w - e.w) / 2.0).max(0.0));
                        this.sync_element_fields(window, cx);
                    })))
                    .child(Button::new("p-full").label(tr("Full width")).small().on_click(cx.listener(|this, _, window, cx| {
                        let w = this.designer.draft.width_mm();
                        this.update_el(cx, |e| {
                            e.x = 0.0;
                            e.w = w;
                        });
                        this.sync_element_fields(window, cx);
                    }))),
            )
            .child(Button::new("p-del").label(tr("Delete element")).danger().w_full().on_click(cx.listener(|this, _, window, cx| this.delete_selected(window, cx))))
            .into_any_element()
    }

    // ------------------------------------------------------------ Settings

    fn render_settings(&mut self, p: &Pal, cx: &mut Context<Self>) -> impl IntoElement {
        let d = self.draft.clone();
        let choice = |id: &'static str, i: usize, label: &str, active: bool| Button::new((id, i)).label(tr(label).to_string()).small().when(active, |b| b.primary());

        // Store & money
        let store = card(p)
            .child(div().text_lg().font_weight(FontWeight::BOLD).child(tr("Store")))
            .child(field(p, tr("Store name"), Input::new(self.input("st_name"))))
            .child(field(p, tr("Address"), Input::new(self.input("st_address"))))
            .child(field(p, tr("Phone"), Input::new(self.input("st_phone"))))
            .child(field(p, tr("Thank-you message (for receipt text)"), Input::new(self.input("st_footer"))))
            .child(
                h_flex()
                    .gap_3()
                    .child(div().w(px(110.)).child(field(p, tr("Currency"), Input::new(self.input("cur_symbol")))))
                    .child(field(
                        p,
                        tr("Number style"),
                        h_flex()
                            .gap_1()
                            .child(choice("sep", 0, "1.000,00", d.currency.separators == SeparatorStyle::DotThousands).on_click(cx.listener(|this, _, _, cx| {
                                this.draft.currency.separators = SeparatorStyle::DotThousands;
                                cx.notify();
                            })))
                            .child(choice("sep", 1, "1,000.00", d.currency.separators == SeparatorStyle::CommaThousands).on_click(cx.listener(|this, _, _, cx| {
                                this.draft.currency.separators = SeparatorStyle::CommaThousands;
                                cx.notify();
                            }))),
                    ))
                    .child(field(
                        p,
                        tr("Decimals"),
                        h_flex()
                            .gap_1()
                            .child(choice("dec", 0, "0", d.currency.decimals == 0).on_click(cx.listener(|this, _, _, cx| {
                                this.draft.currency.decimals = 0;
                                cx.notify();
                            })))
                            .child(choice("dec", 1, "2", d.currency.decimals == 2).on_click(cx.listener(|this, _, _, cx| {
                                this.draft.currency.decimals = 2;
                                cx.notify();
                            }))),
                    )),
            )
            .child(
                h_flex()
                    .gap_3()
                    .child(div().w(px(110.)).child(field(p, tr("Tax %"), Input::new(self.input("tax_pct")))))
                    .child(div().w(px(140.)).child(field(p, tr("Tax name"), Input::new(self.input("tax_label")))))
                    .child(
                        Switch::new("tax-incl").label(tr("Prices include tax")).checked(d.tax.inclusive).on_click(cx.listener(|this, v: &bool, _, cx| {
                            this.draft.tax.inclusive = *v;
                            cx.notify();
                        })),
                    ),
            )
            .child(div().text_xs().text_color(p.muted).child(tr("Leave tax empty if you don't charge tax.")))
            .child(
                h_flex()
                    .gap_3()
                    .child(div().w(px(140.)).child(field(p, tr("Receipt number prefix"), Input::new(self.input("rc_prefix")))))
                    .child(div().flex_1().child(field(p, tr("Date format"), Input::new(self.input("rc_datefmt"))))),
            );

        // Printer
        let pk = d.printer.kind;
        let mut kinds = h_flex().gap_1();
        for (i, (k, l)) in [(PrinterKind::None, "None"), (PrinterKind::Network, "Network (LAN/Wi-Fi)"), (PrinterKind::Device, "USB / Serial port"), (PrinterKind::System, "Installed printer")]
            .into_iter()
            .enumerate()
        {
            kinds = kinds.child(choice("pk", i, l, pk == k).on_click(cx.listener(move |this, _, _, cx| {
                this.draft.printer.kind = k;
                cx.notify();
            })));
        }
        let printer = card(p)
            .child(div().text_lg().font_weight(FontWeight::BOLD).child(tr("Receipt printer")))
            .child(div().text_sm().text_color(p.muted).child(tr("Any ESC/POS thermal printer (Epson, Xprinter, EPPOS, Rongta, Zjiang…). Paper size is set in Receipt design.")))
            .child(kinds)
            .when(pk == PrinterKind::Network, |c| {
                c.child(h_flex().gap_3().child(div().flex_1().child(field(p, tr("IP address"), Input::new(self.input("pr_host"))))).child(div().w(px(110.)).child(field(p, tr("Port"), Input::new(self.input("pr_port"))))))
            })
            .when(pk == PrinterKind::Device, |c| {
                c.child(field(p, tr("Device / port"), Input::new(self.input("pr_device"))))
                    .child(div().text_xs().text_color(p.muted).child(tr("Windows: COM3 or a shared printer like \\\\PC-NAME\\Receipt. macOS: /dev/cu.usbserial-…  Linux: /dev/usb/lp0")))
            })
            .when(pk == PrinterKind::System, |c| {
                let mut list = h_flex().flex_wrap().gap_1();
                for (i, name) in self.system_printers.iter().enumerate() {
                    let n = name.clone();
                    list = list.child(Button::new(("sysp", i)).label(name.clone()).small().on_click(cx.listener(move |this, _, window, cx| {
                        this.set("pr_system", n.clone(), window, cx);
                        cx.notify();
                    })));
                }
                c.child(h_flex().gap_2().items_end().child(div().flex_1().child(field(p, tr("Printer name"), Input::new(self.input("pr_system"))))).child(
                    Button::new("detect").label(tr("Find printers")).on_click(cx.listener(|this, _, _, cx| {
                        this.background(cx, printer::list_system_printers, |this, list, cx| {
                            if list.is_empty() {
                                this.toast(tr("No installed printers found"), true, cx);
                            }
                            this.system_printers = list;
                        });
                    })),
                ))
                .child(list)
            })
            .when(pk != PrinterKind::None, |c| {
                c.child(h_flex().gap_3().child(div().w(px(100.)).child(field(p, tr("Copies"), Input::new(self.input("pr_copies"))))).child(div().w(px(120.)).child(field(p, tr("Feed lines"), Input::new(self.input("pr_feed"))))))
                    .child(Switch::new("pr-auto").label(tr("Print automatically after each sale")).checked(d.printer.auto_print).on_click(cx.listener(|this, v: &bool, _, cx| {
                        this.draft.printer.auto_print = *v;
                        cx.notify();
                    })))
                    .child(Switch::new("pr-cut").label(tr("Cut paper")).checked(d.printer.cut_paper).on_click(cx.listener(|this, v: &bool, _, cx| {
                        this.draft.printer.cut_paper = *v;
                        cx.notify();
                    })))
                    .child(Switch::new("pr-drawer").label(tr("Open cash drawer")).checked(d.printer.open_drawer).on_click(cx.listener(|this, v: &bool, _, cx| {
                        this.draft.printer.open_drawer = *v;
                        cx.notify();
                    })))
                    .child(Button::new("pr-test").label(tr("Test print")).on_click(cx.listener(|this, _, _, cx| this.test_print(cx))))
            });

        // Payments
        let gw = d.payments.gateway;
        let mut gws = h_flex().gap_1();
        for (i, g) in [QrisGateway::None, QrisGateway::Doku, QrisGateway::Midtrans, QrisGateway::Netzme].into_iter().enumerate() {
            gws = gws.child(choice("gw", i, if g == QrisGateway::None { "No QRIS (cash only)" } else { g.label() }, gw == g).on_click(cx.listener(move |this, _, _, cx| {
                this.draft.payments.gateway = g;
                cx.notify();
            })));
        }
        let payments = card(p)
            .child(div().text_lg().font_weight(FontWeight::BOLD).child(tr("Payments")))
            .child(Switch::new("cash-on").label(tr("Accept cash")).checked(d.payments.cash_enabled).on_click(cx.listener(|this, v: &bool, _, cx| {
                this.draft.payments.cash_enabled = *v;
                cx.notify();
            })))
            .when(!d.payments.cash_enabled && gw == QrisGateway::None, |c| {
                c.child(div().text_sm().text_color(p.danger).child(tr("Turn on cash or pick a QRIS gateway, otherwise you can't take payments.")))
            })
            .child(section_title(p, tr("QRIS")))
            .child(div().text_sm().text_color(p.muted).child(tr("Cash works offline. QRIS needs internet and an account with one of these gateways. Keys stay on this computer.")))
            .child(gws)
            .when(gw != QrisGateway::None, |c| {
                c.child(
                    h_flex()
                        .gap_3()
                        .child(Switch::new("prod").label(tr("Live (production)")).checked(d.payments.production).on_click(cx.listener(|this, v: &bool, _, cx| {
                            this.draft.payments.production = *v;
                            cx.notify();
                        })))
                        .child(div().w(px(150.)).child(field(p, tr("QR expires (min)"), Input::new(self.input("pay_expiry"))))),
                )
            })
            .when(gw == QrisGateway::Doku, |c| {
                c.child(field(p, tr("Client ID"), Input::new(self.input("doku_client"))))
                    .child(field(p, tr("Secret key"), Input::new(self.input("doku_secret")).mask_toggle()))
                    .child(field(p, tr("Your private key (PEM)"), Input::new(self.input("doku_key")).mask_toggle()))
                    .child(h_flex().gap_3().child(div().flex_1().child(field(p, tr("Merchant ID"), Input::new(self.input("doku_merchant"))))).child(div().w(px(110.)).child(field(p, tr("Terminal"), Input::new(self.input("doku_terminal"))))).child(div().w(px(110.)).child(field(p, tr("Postal code"), Input::new(self.input("doku_postal"))))))
                    .child(div().text_xs().text_color(p.muted).child(tr("DOKU SNAP QRIS. Upload the matching public key in the DOKU dashboard.")))
            })
            .when(gw == QrisGateway::Midtrans, |c| {
                c.child(field(p, tr("Server key"), Input::new(self.input("mt_server")).mask_toggle()))
                    .child(field(p, tr("Acquirer (gopay or airpay shopee)"), Input::new(self.input("mt_acquirer"))))
                    .child(div().text_xs().text_color(p.muted).child(tr("Midtrans Core API, payment_type qris.")))
            })
            .when(gw == QrisGateway::Netzme, |c| {
                c.child(field(p, tr("Client ID / Partner ID"), Input::new(self.input("nz_client"))))
                    .child(field(p, tr("Client secret"), Input::new(self.input("nz_secret")).mask_toggle()))
                    .child(field(p, tr("Your private key (PEM)"), Input::new(self.input("nz_key")).mask_toggle()))
                    .child(h_flex().gap_3().child(div().flex_1().child(field(p, tr("Merchant ID"), Input::new(self.input("nz_merchant"))))).child(div().w(px(110.)).child(field(p, tr("Terminal"), Input::new(self.input("nz_terminal"))))).child(div().w(px(110.)).child(field(p, tr("Postal"), Input::new(self.input("nz_postal"))))))
                    .child(field(p, tr("Store ID"), Input::new(self.input("nz_store"))))
                    .child(field(p, tr("Sandbox base URL"), Input::new(self.input("nz_sandbox"))))
                    .child(field(p, tr("Production base URL"), Input::new(self.input("nz_production"))))
                    .child(h_flex().gap_3().child(div().flex_1().child(field(p, tr("Token path"), Input::new(self.input("nz_token"))))).child(div().flex_1().child(field(p, tr("Channel ID"), Input::new(self.input("nz_channel"))))))
                    .child(h_flex().gap_3().child(div().flex_1().child(field(p, tr("Generate path"), Input::new(self.input("nz_generate"))))).child(div().flex_1().child(field(p, tr("Query path"), Input::new(self.input("nz_query"))))))
                    .child(div().text_xs().text_color(p.muted).child(tr("Netzme uses the Bank Indonesia SNAP standard. Base URLs and paths come with your Netzme API onboarding.")))
            });

        let mut hs = h_flex().gap_1().flex_wrap();
        for (i, h) in HeaderStyle::ALL.into_iter().enumerate() {
            hs = hs.child(choice("hdr", i, h.label(), d.header == h).on_click(cx.listener(move |this, _, _, cx| {
                this.draft.header = h;
                cx.notify();
            })));
        }
        let lang_now = kasir::i18n::lang();
        let look = card(p)
            .child(div().text_lg().font_weight(FontWeight::BOLD).child(tr("Look")))
            .child(field(
                p,
                tr("Language"),
                h_flex()
                    .gap_1()
                    .child(Button::new("lang-id").label("Bahasa Indonesia").small().when(lang_now == kasir::i18n::Lang::Id, |b| b.primary()).on_click(cx.listener(|this, _, window, cx| this.set_language(kasir::i18n::Lang::Id, window, cx))))
                    .child(Button::new("lang-en").label("English").small().when(lang_now == kasir::i18n::Lang::En, |b| b.primary()).on_click(cx.listener(|this, _, window, cx| this.set_language(kasir::i18n::Lang::En, window, cx)))),
            ))
            .child(Button::new("replay").label(tr("Replay welcome tutorial")).small().on_click(cx.listener(|this, _, _, cx| {
                this.tour = Some(0);
                cx.notify();
            })))
            .child(field(p, tr("Top-left corner shows"), hs))
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(Button::new("hdr-logo").label(if self.store.settings.header_logo.is_empty() { tr("Choose top bar logo…") } else { tr("Replace top bar logo…") }).small().on_click(cx.listener(|this, _, _, cx| this.pick_image(2, cx))))
                    .when(!self.store.settings.header_logo.is_empty(), |d| {
                        d.child(Button::new("hdr-logo-rm").label(tr("Remove logo")).small().ghost().on_click(cx.listener(|this, _, _, cx| {
                            this.store.settings.header_logo.clear();
                            this.draft.header_logo.clear();
                            let _ = this.store.save_settings();
                            cx.notify();
                        })))
                    }),
            )
            .child(div().text_xs().text_color(p.muted).child(tr("This logo is only for the app's top bar. The receipt logo is set in Receipt design.")))
            .child(Switch::new("dark").label(tr("Dark mode")).checked(d.dark_mode).on_click(cx.listener(|this, v: &bool, _, cx| {
                this.draft.dark_mode = *v;
                cx.notify();
            })))
            .child(Switch::new("kiosk").label(tr("Kiosk mode (fullscreen)")).checked(d.kiosk).on_click(cx.listener(|this, v: &bool, window, cx| {
                // Applies right away; no need to press Save.
                this.draft.kiosk = *v;
                this.store.settings.kiosk = *v;
                let _ = this.store.save_settings();
                this.apply_kiosk(window);
                cx.notify();
            })))
            .child(Switch::new("autostart").label(tr("Open when the computer starts")).checked(d.autostart).on_click(cx.listener(|this, v: &bool, _, cx| {
                this.draft.autostart = *v;
                this.store.settings.autostart = *v;
                let _ = this.store.save_settings();
                this.apply_autostart(cx);
                cx.notify();
            })))
            .child(div().text_xs().text_color(p.muted).child(tr("Kiosk mode fills the whole screen and hides the window frame. Press F11 to leave fullscreen for a moment.")));
        let checking = matches!(self.update, UpdateState::Checking | UpdateState::Installing);
        let updates = card(p)
            .child(div().text_lg().font_weight(FontWeight::BOLD).child(tr("Updates")))
            .child(div().text_sm().text_color(p.muted).child(ftr("Version {}", &[&kasir::updater::VERSION as &dyn std::fmt::Display])))
            .child(Switch::new("auto-upd").label(tr("Check for updates automatically")).checked(d.auto_update).on_click(cx.listener(|this, v: &bool, _, cx| {
                this.draft.auto_update = *v;
                this.store.settings.auto_update = *v;
                let _ = this.store.save_settings();
                cx.notify();
            })))
            .child(
                h_flex()
                    .gap_2()
                    .child(Button::new("check-upd").label(tr("Check now")).small().loading(checking).on_click(cx.listener(|this, _, _, cx| this.check_updates(true, cx))))
                    .when(matches!(self.update, UpdateState::Available(_)), |d| {
                        d.child(Button::new("do-upd").label(tr("Update now")).primary().small().on_click(cx.listener(|this, _, _, cx| this.install_update(cx))))
                    }),
            );
        let other = card(p)
            .child(div().text_lg().font_weight(FontWeight::BOLD).child(tr("Other")))
            .child(
                h_flex()
                    .gap_3()
                    .child(div().flex_1().child(field(p, tr("Discount buttons (%)"), Input::new(self.input("disc_presets")))))
                    .child(div().w(px(130.)).child(field(p, tr("Max discount %"), Input::new(self.input("disc_max"))))),
            )
            .child(Switch::new("block-oos").label(tr("Don't allow selling tracked items that are out of stock")).checked(d.inventory.block_out_of_stock).on_click(cx.listener(|this, v: &bool, _, cx| {
                this.draft.inventory.block_out_of_stock = *v;
                cx.notify();
            })))
            .child(div().text_sm().text_color(p.muted).child(ftr("Your data is stored on this computer in {}", &[&self.store.dir.display() as &dyn std::fmt::Display])))
            .child(section_title(p, tr("Config file")))
            .child(div().text_sm().text_color(p.muted).child(tr("Export everything (items, settings, receipt design, logo and images, payment keys, sales history) into one file. Import it on another PC or to restore a backup.")))
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .child(Button::new("cfg-export").label(tr("Export everything…")).primary().on_click(cx.listener(|this, _, _, cx| this.export_config(cx))))
                    .child(Button::new("cfg-import").label(tr("Import (keep my sales)…")).on_click(cx.listener(|this, _, _, cx| this.import_config(false, cx))))
                    .child(Button::new("cfg-import-all").label(tr("Import incl. sales…")).ghost().on_click(cx.listener(|this, _, _, cx| this.import_config(true, cx)))),
            )
            .child(Button::new("open-data").label(tr("Open data folder")).small().on_click(cx.listener(|this, _, _, cx| {
                let d = this.store.dir.clone();
                cx.open_url(&format!("file://{}", d.display()));
            })));

        // Web dashboard over Cloudflare Tunnel
        let rs = &self.store.settings.remote;
        let port = rs.port;
        let (status_text, status_color): (String, Hsla) = if !rs.enabled {
            (tr("Off").to_string(), p.muted)
        } else if let Some(e) = &self.remote.error {
            (e.clone(), p.danger)
        } else if rs.tunnel_token.is_empty() {
            (ftr("Running on this computer only: http://localhost:{}", &[&port as &dyn std::fmt::Display]), p.muted)
        } else {
            match self.remote.tunnel.status() {
                kasir::tunnel::Status::Online(locs) => (ftr("Online through Cloudflare ({})", &[&locs.join(", ") as &dyn std::fmt::Display]), p.success),
                kasir::tunnel::Status::Connecting => (tr("Connecting to Cloudflare…").to_string(), p.muted),
                kasir::tunnel::Status::Error(e) => (e, p.danger),
                kasir::tunnel::Status::Off => (tr("Off").to_string(), p.muted),
            }
        };
        let link = if rs.enabled && !rs.domain.is_empty() && !rs.tunnel_token.is_empty() {
            format!("https://{}", rs.domain)
        } else {
            format!("http://localhost:{port}")
        };
        let remote = card(p)
            .child(div().text_lg().font_weight(FontWeight::BOLD).child(tr("Web dashboard (Cloudflare)")))
            .child(div().text_sm().text_color(p.muted).child(tr("Check sales, edit items and prices, and change settings from any browser. Signs in with the username and password below.")))
            .when(!kasir::remote::web_app_built(), |c| c.child(div().text_sm().text_color(p.danger).child(tr("This build doesn't include the web dashboard."))))
            .child(Switch::new("rm-on").label(tr("Turn on web dashboard")).checked(d.remote.enabled).on_click(cx.listener(|this, v: &bool, _, cx| {
                this.draft.remote.enabled = *v;
                cx.notify();
            })))
            .when(kasir::screen::supported(), |c| {
                c.child(Switch::new("rm-screen").label(tr("Allow remote screen (see and control this computer)")).checked(d.remote.screen_enabled).on_click(cx.listener(|this, v: &bool, _, cx| {
                    this.draft.remote.screen_enabled = *v;
                    cx.notify();
                })))
                .child(div().text_xs().text_color(p.muted).child(tr("Anyone signed in to the web dashboard can then use this computer. A red notice shows here while they do. Can only be switched on here, not from the web.")))
            })
            .child(
                h_flex()
                    .gap_3()
                    .child(div().flex_1().child(field(p, tr("Username"), Input::new(self.input("rm_user")))))
                    .child(div().flex_1().child(field(
                        p,
                        if rs.password_hash.is_empty() { tr("Password") } else { tr("New password (leave empty to keep)") },
                        Input::new(self.input("rm_pass")).mask_toggle(),
                    ))),
            )
            .child(section_title(p, tr("Cloudflare Tunnel")))
            .child(field(p, tr("Tunnel token"), Input::new(self.input("rm_token")).mask_toggle()))
            .child(
                h_flex()
                    .gap_3()
                    .child(div().flex_1().child(field(p, tr("Domain"), Input::new(self.input("rm_domain")))))
                    .child(div().w(px(110.)).child(field(p, tr("Local port"), Input::new(self.input("rm_port"))))),
            )
            .child(div().text_xs().text_color(p.muted).child(ftr(
                "In Cloudflare Zero Trust → Networks → Tunnels: create a tunnel and copy its token, then add a public hostname for your domain with service HTTP and URL localhost:{}. Paste both here and save. Nothing else needs to be installed.",
                &[&port as &dyn std::fmt::Display],
            )))
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(div().size(px(10.)).rounded_full().bg(status_color).flex_none())
                    .child(div().flex_1().min_w_0().text_sm().text_color(status_color).child(status_text))
                    .when(rs.enabled, |d| {
                        d.child(Button::new("rm-open").label(tr("Open")).small().on_click(cx.listener(move |_, _, _, cx| cx.open_url(&link))))
                    }),
            );

        v_flex()
            .size_full()
            .child(
                h_flex()
                    .px_6()
                    .py_3()
                    .justify_between()
                    .border_b_1()
                    .border_color(p.border)
                    .bg(p.panel)
                    .child(div().text_xl().font_weight(FontWeight::BOLD).child(tr("Settings")))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(Button::new("revert").label(tr("Revert")).ghost().on_click(cx.listener(|this, _, window, cx| {
                                this.load_settings_inputs(window, cx);
                                cx.notify();
                            })))
                            .child(Button::new("save-settings").label(tr("Save settings")).primary().on_click(cx.listener(|this, _, window, cx| this.save_settings(window, cx)))),
                    ),
            )
            .child(
                div().id("settings-scroll").flex_1().min_h_0().overflow_y_scroll().child(
                    h_flex()
                        .p_6()
                        .gap_6()
                        .items_start()
                        .child(v_flex().flex_1().min_w_0().gap_6().child(store).child(look).child(updates).child(other))
                        .child(v_flex().flex_1().min_w_0().gap_6().child(printer).child(payments).child(remote)),
                ),
            )
    }
}

/// A rendered receipt bitmap shown `w` px wide.
fn img_el(image: Arc<Image>, w: f32, dots: f32) -> impl IntoElement {
    let _ = dots;
    img(image).w(px(w)).object_fit(ObjectFit::Contain)
}

#[allow(dead_code)]
fn _unused(_: Div) {
    let _ = px_text("");
}
