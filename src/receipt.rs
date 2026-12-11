//! Receipt renderer. A design (elements positioned in mm) plus a sale becomes
//! one bitmap at 203 dpi. The same bitmap is the on-screen preview and what the
//! printer gets (ESC/POS raster), so the receipt prints exactly as designed.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use ab_glyph::{Font, FontArc, PxScale, ScaleFont};

use crate::model::*;
use crate::money::{format_money, format_number};

pub const DOTS_PER_MM: f32 = 8.0;
const PX_PER_PT: f32 = 203.0 / 72.0;

static FONTS: OnceLock<[FontArc; 4]> = OnceLock::new();

fn fonts() -> &'static [FontArc; 4] {
    FONTS.get_or_init(|| {
        let f = |b: &'static [u8]| FontArc::try_from_slice(b).expect("bundled font");
        [
            f(include_bytes!("../assets/fonts/Inter-Regular.ttf")),
            f(include_bytes!("../assets/fonts/Inter-Bold.ttf")),
            f(include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf")),
            f(include_bytes!("../assets/fonts/JetBrainsMono-Bold.ttf")),
        ]
    })
}

fn font(bold: bool, mono: bool) -> &'static FontArc {
    &fonts()[(mono as usize) * 2 + bold as usize]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Real receipt: empty elements disappear and the layout closes up.
    Print,
    /// Designer canvas: everything at its designed spot, placeholders shown.
    Design,
}

/// The finished bitmap (8-bit grey, 255 = paper).
pub struct Rendered {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl Rendered {
    pub fn to_png(&self) -> Vec<u8> {
        let img = image::GrayImage::from_raw(self.width, self.height, self.pixels.clone()).unwrap();
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    pub fn to_raster(&self) -> Raster {
        Raster { width: self.width, height: self.height, bits: self.pixels.iter().map(|p| *p < 140).collect() }
    }
}

struct Canvas {
    w: i32,
    h: i32,
    px: Vec<u8>,
}

impl Canvas {
    fn new(w: u32, h: u32) -> Self {
        Canvas { w: w as i32, h: h as i32, px: vec![255; (w * h) as usize] }
    }

    fn blend(&mut self, x: i32, y: i32, ink: u8, cov: f32) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h || cov <= 0.0 {
            return;
        }
        let i = (y * self.w + x) as usize;
        let c = cov.min(1.0);
        self.px[i] = (self.px[i] as f32 * (1.0 - c) + ink as f32 * c).round() as u8;
    }

    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, ink: u8) {
        for yy in y.max(0)..(y + h).min(self.h) {
            for xx in x.max(0)..(x + w).min(self.w) {
                self.px[(yy * self.w + xx) as usize] = ink;
            }
        }
    }

    fn outline(&mut self, x: i32, y: i32, w: i32, h: i32, t: i32, ink: u8, dashed: bool) {
        let dash = |p: i32| !dashed || (p / 12) % 3 != 2;
        for xx in x..x + w {
            if dash(xx - x) {
                self.rect(xx, y, 1, t, ink);
                self.rect(xx, y + h - t, 1, t, ink);
            }
        }
        for yy in y..y + h {
            if dash(yy - y) {
                self.rect(x, yy, t, 1, ink);
                self.rect(x + w - t, yy, t, 1, ink);
            }
        }
    }

    /// Draw one line of text with its top at `y`.
    fn text(&mut self, x: f32, y: f32, s: &str, f: &FontArc, size: f32, ink: u8, clip: Option<(i32, i32, i32, i32)>) {
        let sf = f.as_scaled(PxScale::from(size));
        let base = y + sf.ascent();
        let mut caret = x;
        let mut prev = None;
        for ch in s.chars() {
            let id = sf.glyph_id(ch);
            if id.0 == 0 && !ch.is_whitespace() {
                continue; // no glyph (emoji etc.)
            }
            if let Some(p) = prev {
                caret += sf.kern(p, id);
            }
            let g = id.with_scale_and_position(PxScale::from(size), ab_glyph::point(caret, base));
            caret += sf.h_advance(id);
            prev = Some(id);
            if let Some(o) = f.outline_glyph(g) {
                let b = o.px_bounds();
                o.draw(|gx, gy, c| {
                    let px = b.min.x as i32 + gx as i32;
                    let py = b.min.y as i32 + gy as i32;
                    if let Some((cx, cy, cw, ch)) = clip {
                        if px < cx || py < cy || px >= cx + cw || py >= cy + ch {
                            return;
                        }
                    }
                    self.blend(px, py, ink, c);
                });
            }
        }
    }
}

pub fn measure(s: &str, f: &FontArc, size: f32) -> f32 {
    let sf = f.as_scaled(PxScale::from(size));
    let mut w = 0.0;
    let mut prev = None;
    for ch in s.chars() {
        let id = sf.glyph_id(ch);
        if id.0 == 0 && !ch.is_whitespace() {
            continue;
        }
        if let Some(p) = prev {
            w += sf.kern(p, id);
        }
        w += sf.h_advance(id);
        prev = Some(id);
    }
    w
}

/// Word-wrap by measured width.
pub fn wrap_px(text: &str, f: &FontArc, size: f32, max_w: f32) -> Vec<String> {
    let mut lines = Vec::new();
    for para in text.split('\n') {
        let mut cur = String::new();
        for word in para.split_whitespace() {
            let candidate = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
            if measure(&candidate, f, size) <= max_w || cur.is_empty() {
                cur = candidate;
                // Hard-split a single word that is still too long.
                while measure(&cur, f, size) > max_w && cur.chars().count() > 1 {
                    let mut head = String::new();
                    for ch in cur.chars() {
                        if measure(&format!("{head}{ch}"), f, size) > max_w {
                            break;
                        }
                        head.push(ch);
                    }
                    if head.is_empty() {
                        break;
                    }
                    let rest: String = cur.chars().skip(head.chars().count()).collect();
                    lines.push(head);
                    cur = rest;
                }
            } else {
                lines.push(std::mem::replace(&mut cur, word.to_string()));
            }
        }
        lines.push(cur);
    }
    while lines.len() > 1 && lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    lines
}

fn ellipsize(s: &str, f: &FontArc, size: f32, max_w: f32) -> String {
    if measure(s, f, size) <= max_w {
        return s.to_string();
    }
    let mut out: String = s.to_string();
    while !out.is_empty() && measure(&format!("{out}…"), f, size) > max_w {
        out.pop();
    }
    format!("{}…", out.trim_end())
}

fn pretty_time(ts: &str, fmt: &str) -> String {
    let fmt = if fmt.trim().is_empty() { "%d/%m/%Y %H:%M" } else { fmt };
    chrono::DateTime::parse_from_rfc3339(ts)
        .map(|d| {
            use std::fmt::Write;
            let mut s = String::new();
            if write!(s, "{}", d.format(fmt)).is_err() {
                return d.format("%d/%m/%Y %H:%M").to_string();
            }
            s
        })
        .unwrap_or_else(|_| ts.to_string())
}

/// Fill {placeholders} in custom text.
pub fn fill(t: &str, sale: &Sale, s: &Settings) -> String {
    let date = chrono::DateTime::parse_from_rfc3339(&sale.timestamp).ok();
    t.replace("{store}", &s.store.name)
        .replace("{address}", &s.store.address)
        .replace("{phone}", &s.store.phone)
        .replace("{receipt}", &sale.receipt_no(&s.receipt.receipt_prefix))
        .replace("{date}", &date.map(|d| d.format("%d/%m/%Y").to_string()).unwrap_or_default())
        .replace("{time}", &date.map(|d| d.format("%H:%M").to_string()).unwrap_or_default())
        .replace("{total}", &format_money(sale.totals.total, &s.currency))
        .replace("{items}", &sale.lines.iter().map(|l| l.qty).sum::<u32>().to_string())
        .replace("{payment}", &sale.payment.label())
}

/// A believable sale for the designer and the test print.
pub fn sample_sale(s: &Settings) -> Sale {
    let lines = vec![
        CartLine { item_id: 1, name: "Kopi Susu".into(), unit_price: 18_000, qty: 2, discount_pct: 0.0 },
        CartLine { item_id: 2, name: "Croissant".into(), unit_price: 22_000, qty: 1, discount_pct: 0.0 },
        CartLine { item_id: 0, name: "Service".into(), unit_price: 15_000, qty: 1, discount_pct: 20.0 },
    ];
    let sub: i64 = lines.iter().map(|l| l.total()).sum();
    let totals = compute_totals(sub, &s.tax);
    Sale {
        number: 128,
        timestamp: chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false),
        lines,
        totals,
        paid: 100_000,
        change: 100_000 - totals.total,
        payment: Payment::Cash,
    }
}

/// Text for simple text-like elements.
fn text_of(e: &Element, sale: &Sale, s: &Settings) -> String {
    match e.kind {
        ElKind::Text => fill(&e.text, sale, s),
        ElKind::StoreName | ElKind::Logo => s.store.name.clone(),
        ElKind::Address => s.store.address.clone(),
        ElKind::Phone => s.store.phone.clone(),
        ElKind::DateTime => pretty_time(&sale.timestamp, &s.receipt.date_format),
        ElKind::ReceiptNo => sale.receipt_no(&s.receipt.receipt_prefix),
        _ => String::new(),
    }
}

/// (label, value, amount-for-zero-check) for value elements; None = not applicable to this sale.
fn value_of(e: &Element, sale: &Sale, s: &Settings) -> Option<(String, String, i64)> {
    let c = &s.currency;
    let t = &sale.totals;
    let cash = matches!(sale.payment, Payment::Cash);
    Some(match e.kind {
        ElKind::ItemCount => {
            let n: u32 = sale.lines.iter().map(|l| l.qty).sum();
            (e.label.clone(), n.to_string(), n as i64)
        }
        ElKind::Subtotal => (e.label.clone(), format_number(t.subtotal, c), t.tax + t.discount),
        ElKind::Discount => {
            let saved = sale.savings();
            let label = if t.discount > 0 && t.subtotal > 0 {
                let pct = t.discount as f64 * 100.0 / t.subtotal as f64;
                format!("{} {}", e.label, pct_label(pct.round() as f32))
            } else {
                e.label.clone()
            };
            // Order discount if there is one, otherwise the total saved on lines.
            let amount = if t.discount > 0 { t.discount } else { saved };
            (label, format!("-{}", format_number(amount, c)), amount)
        }
        ElKind::Tax => {
            let pct = format!("{:.2}", s.tax.percent);
            let pct = pct.trim_end_matches('0').trim_end_matches('.');
            (format!("{} {}%", e.label, pct), format_number(t.tax, c), t.tax)
        }
        ElKind::Total => (e.label.clone(), format_money(t.total, c), t.total),
        ElKind::PaymentMethod => (e.label.clone(), sale.payment.label(), 1),
        ElKind::Paid => {
            if !cash {
                return None;
            }
            (e.label.clone(), format_number(sale.paid, c), sale.paid)
        }
        ElKind::Change => {
            if !cash {
                return None;
            }
            (e.label.clone(), format_number(sale.change, c), sale.change)
        }
        ElKind::Reference => {
            let r = sale.payment.reference().to_string();
            let n = r.len() as i64;
            (e.label.clone(), r, n)
        }
        _ => return None,
    })
}

fn line_h(size_px: f32) -> f32 {
    (size_px * 1.28).ceil()
}

fn size_px(e: &Element) -> f32 {
    e.font_size.clamp(4.0, 72.0) * PX_PER_PT
}

/// Image cache: (file, width, height) -> dithered bitmap.
static IMAGES: OnceLock<Mutex<HashMap<(PathBuf, u32, u32), Option<Raster>>>> = OnceLock::new();

fn load_image(path: &Path, max_w: u32, max_h: u32) -> Option<Raster> {
    let cache = IMAGES.get_or_init(Default::default);
    let key = (path.to_path_buf(), max_w, max_h);
    if let Some(v) = cache.lock().unwrap().get(&key) {
        return v.clone();
    }
    let r = image::open(path).ok().map(|img| {
        let scale = (max_w as f32 / img.width().max(1) as f32).min(max_h as f32 / img.height().max(1) as f32);
        let tw = ((img.width() as f32 * scale).round() as u32).max(1);
        Raster::from_image(&img, tw)
    });
    cache.lock().unwrap().insert(key, r.clone());
    r
}

/// Forget cached pictures (after the user replaces an image).
pub fn clear_image_cache() {
    if let Some(c) = IMAGES.get() {
        c.lock().unwrap().clear();
    }
}

/// How tall an element really is for this sale (0 = hidden).
fn actual_height(e: &Element, sale: &Sale, s: &Settings, images: &Path) -> f32 {
    let px = size_px(e);
    let wpx = e.w * DOTS_PER_MM;
    let _ = &wpx;
    let to_mm = |dots: f32| dots / DOTS_PER_MM;
    match e.kind {
        ElKind::Items => {
            let unit_px = px * 0.85;
            let mut h = 0.0;
            for l in &sale.lines {
                h += line_h(px);
                if e.show_unit_price || l.discount_pct > 0.0 {
                    h += line_h(unit_px);
                }
            }
            to_mm(h) + 0.5
        }
        ElKind::Logo => {
            if !s.receipt.logo.is_empty() && images.join(&s.receipt.logo).exists() {
                e.h
            } else {
                let lines = wrap_px(&s.store.name, font(e.bold, e.mono), px, s.receipt.design.paper.dots() as f32 - 8.0);
                if s.store.name.trim().is_empty() { 0.0 } else { e.h.min(to_mm(lines.len() as f32 * line_h(px))).max(to_mm(line_h(px))) }
            }
        }
        ElKind::Image => {
            if !e.image.is_empty() && images.join(&e.image).exists() { e.h } else { 0.0 }
        }
        k if k.is_value() => match value_of(e, sale, s) {
            None => 0.0,
            Some((_, v, amount)) => {
                if (e.hide_when_zero && amount == 0) || (k == ElKind::Reference && v.is_empty()) { 0.0 } else { e.h }
            }
        },
        ElKind::Text | ElKind::StoreName | ElKind::Address | ElKind::Phone | ElKind::DateTime | ElKind::ReceiptNo => {
            let t = text_of(e, sale, s);
            if t.trim().is_empty() {
                return 0.0;
            }
            let n = wrap_px(&t, font(e.bold, e.mono), px, wpx - 4.0).len();
            e.h.max(to_mm(n as f32 * line_h(px)))
        }
        ElKind::Qr | ElKind::Barcode => {
            if fill(&e.text, sale, s).trim().is_empty() { 0.0 } else { e.h }
        }
        _ => e.h,
    }
}

/// Render a receipt.
pub fn render(design: &ReceiptDesign, sale: &Sale, s: &Settings, images: &Path, mode: Mode) -> Rendered {
    let width = design.paper.dots();
    // Work out where everything lands.
    let mut placed: Vec<(&Element, f32, f32)> = Vec::new(); // element, y, height (mm)
    for e in &design.elements {
        if mode == Mode::Design {
            placed.push((e, e.y, e.h));
            continue;
        }
        let h = actual_height(e, sale, s, images);
        placed.push((e, e.y, h));
    }
    if mode == Mode::Print {
        // Elements below a grown/shrunk element move with it.
        let growth: Vec<(f32, f32)> = design
            .elements
            .iter()
            .zip(&placed)
            .map(|(e, p)| (e.y + e.h, p.2 - e.h))
            .collect();
        for p in placed.iter_mut() {
            let e = p.0;
            let shift: f32 = design
                .elements
                .iter()
                .zip(&growth)
                .filter(|(o, (bottom, _))| o.id != e.id && *bottom <= e.y + 0.01)
                .map(|(_, (_, g))| *g)
                .sum();
            p.1 = e.y + shift;
        }
    }
    let content_bottom = placed.iter().filter(|p| p.2 > 0.0).map(|p| p.1 + p.2).fold(0.0f32, f32::max);
    let height_mm = if mode == Mode::Design {
        content_bottom.max(60.0) + design.bottom_margin
    } else {
        content_bottom + design.bottom_margin
    };
    let height = (height_mm * DOTS_PER_MM).ceil().max(8.0) as u32;
    let mut cv = Canvas::new(width, height);

    for (e, y_mm, h_mm) in &placed {
        if *h_mm <= 0.0 {
            continue;
        }
        draw_element(&mut cv, e, *y_mm, *h_mm, sale, s, images, mode);
    }
    Rendered { width, height, pixels: cv.px }
}

#[allow(clippy::too_many_arguments)]
fn draw_element(cv: &mut Canvas, e: &Element, y_mm: f32, h_mm: f32, sale: &Sale, s: &Settings, images: &Path, mode: Mode) {
    let d = DOTS_PER_MM;
    let (x, y, w, h) = ((e.x * d).round() as i32, (y_mm * d).round() as i32, (e.w * d).round() as i32, (h_mm * d).round() as i32);
    let px = size_px(e);
    let f = font(e.bold, e.mono);
    let (ink, paper) = if e.invert { (255u8, 0u8) } else { (0u8, 255u8) };
    if e.invert {
        cv.rect(x, y, w, h, 0);
    }
    let pad = if e.invert { 8.0 } else { 0.0 };
    let clip = Some((x, y, w, h));

    // x for a line of text of width tw inside the box
    let ax = |tw: f32, align: Align| -> f32 {
        match align {
            Align::Left => x as f32 + pad,
            Align::Center => x as f32 + (w as f32 - tw) / 2.0,
            Align::Right => (x + w) as f32 - tw - pad,
        }
    };
    let _ = paper;

    match e.kind {
        ElKind::Line => {
            let t = (e.thickness * d).round().max(1.0) as i32;
            let cy = y + h / 2 - t / 2;
            for xx in x..x + w {
                if !e.dashed || ((xx - x) / 12) % 3 != 2 {
                    cv.rect(xx, cy, 1, t, 0);
                }
            }
        }
        ElKind::Box => {
            let t = (e.thickness * d).round().max(1.0) as i32;
            cv.outline(x, y, w, h, t, 0, e.dashed);
        }
        ElKind::Items => {
            let unit_px = px * 0.85;
            let fu = font(false, e.mono);
            let mut yy = y as f32;
            let c = &s.currency;
            for l in &sale.lines {
                let price = format_number(l.total(), c);
                let pw = measure(&price, f, px);
                let name = if e.show_qty && !e.show_unit_price { format!("{}x  {}", l.qty, l.name) } else { l.name.clone() };
                let name = ellipsize(&name, f, px, w as f32 - pw - 16.0 - pad * 2.0);
                cv.text(x as f32 + pad, yy, &name, f, px, ink, clip);
                cv.text((x + w) as f32 - pw - pad, yy, &price, f, px, ink, clip);
                yy += line_h(px);
                if e.show_unit_price || l.discount_pct > 0.0 {
                    let mut unit = if e.show_unit_price { format!("{} x {}", l.qty, format_number(l.unit_price, c)) } else { String::new() };
                    if l.discount_pct > 0.0 {
                        if !unit.is_empty() {
                            unit.push_str("   ");
                        }
                        unit.push_str(&format!("disc {} (-{})", pct_label(l.discount_pct), format_number(l.discount(), c)));
                    }
                    cv.text(x as f32 + pad + 12.0, yy, &unit, fu, unit_px, ink, clip);
                    yy += line_h(unit_px);
                }
                if yy > (y + h) as f32 && mode == Mode::Design {
                    break;
                }
            }
        }
        k if k.is_value() => {
            let (label, value) = match value_of(e, sale, s) {
                Some((l, v, _)) => (l, v),
                None => (e.label.clone(), "—".into()), // design mode for card payments etc.
            };
            let ty = y as f32 + (h as f32 - line_h(px)) / 2.0;
            match e.align {
                Align::Center => {
                    let t = format!("{label}  {value}");
                    let tw = measure(&t, f, px);
                    cv.text(ax(tw, Align::Center), ty, &t, f, px, ink, clip);
                }
                _ => {
                    let vw = measure(&value, f, px);
                    cv.text(x as f32 + pad, ty, &label, f, px, ink, clip);
                    cv.text((x + w) as f32 - vw - pad, ty, &value, f, px, ink, clip);
                }
            }
        }
        ElKind::Logo | ElKind::Image => {
            let file = if e.kind == ElKind::Logo { &s.receipt.logo } else { &e.image };
            let path = images.join(file);
            if !file.is_empty() && path.exists() {
                if let Some(r) = load_image(&path, w as u32, h as u32) {
                    let ox = match e.align {
                        Align::Left => x,
                        Align::Center => x + (w - r.width as i32) / 2,
                        Align::Right => x + w - r.width as i32,
                    };
                    let oy = y + (h - r.height as i32) / 2;
                    for (i, bit) in r.bits.iter().enumerate() {
                        if *bit {
                            let (ix, iy) = ((i as u32 % r.width) as i32, (i as u32 / r.width) as i32);
                            cv.rect(ox + ix, oy + iy, 1, 1, ink);
                        }
                    }
                    return;
                }
            }
            if e.kind == ElKind::Logo && !s.store.name.trim().is_empty() {
                // No logo yet: print the store name across the paper instead.
                let full = cv.w as f32;
                let lines = wrap_px(&s.store.name, f, px, full - 8.0);
                let total = lines.len() as f32 * line_h(px);
                let mut yy = y as f32 + ((h as f32 - total) / 2.0).max(0.0);
                for l in lines {
                    let tw = measure(&l, f, px);
                    cv.text((full - tw) / 2.0, yy, &l, f, px, ink, None);
                    yy += line_h(px);
                }
            } else if mode == Mode::Design {
                cv.outline(x, y, w, h, 2, 170, true);
                let tw = measure("Image", font(false, false), 22.0);
                cv.text(x as f32 + (w as f32 - tw) / 2.0, y as f32 + h as f32 / 2.0 - 12.0, "Image", font(false, false), 22.0, 150, clip);
            }
        }
        ElKind::Qr => {
            let data = fill(&e.text, sale, s);
            if let Ok(code) = qrcode::QrCode::with_error_correction_level(data.as_bytes(), qrcode::EcLevel::M) {
                let n = code.width() as i32;
                let side = w.min(h);
                let m = (side / n).max(1);
                let size = m * n;
                let ox = match e.align {
                    Align::Left => x,
                    Align::Center => x + (w - size) / 2,
                    Align::Right => x + w - size,
                };
                let oy = y + (h - size) / 2;
                for (i, c) in code.to_colors().iter().enumerate() {
                    if *c == qrcode::Color::Dark {
                        let (cx, cy) = (i as i32 % n, i as i32 / n);
                        cv.rect(ox + cx * m, oy + cy * m, m, m, ink);
                    }
                }
            }
        }
        ElKind::Barcode => {
            let data: String = fill(&e.text, sale, s).chars().filter(|c| c.is_ascii() && !c.is_ascii_control()).take(40).collect();
            if let Ok(code) = barcoders::sym::code128::Code128::new(format!("Ɓ{data}")) {
                let bars = code.encode();
                let n = bars.len() as i32;
                let m = (w / n.max(1)).clamp(1, 4);
                let bw = m * n;
                let ox = match e.align {
                    Align::Left => x,
                    Align::Center => x + (w - bw) / 2,
                    Align::Right => x + w - bw,
                };
                let tpx = px.min(h as f32 * 0.35);
                let bar_h = (h as f32 - line_h(tpx)).max(8.0) as i32;
                for (i, b) in bars.iter().enumerate() {
                    if *b == 1 {
                        cv.rect(ox + i as i32 * m, y, m, bar_h, ink);
                    }
                }
                let fr = font(false, true);
                let tw = measure(&data, fr, tpx);
                cv.text(x as f32 + (w as f32 - tw) / 2.0, (y + bar_h) as f32 + 1.0, &data, fr, tpx, ink, clip);
            }
        }
        _ => {
            let t = text_of(e, sale, s);
            let lines = wrap_px(&t, f, px, w as f32 - 4.0 - pad * 2.0);
            let total = lines.len() as f32 * line_h(px);
            let mut yy = y as f32 + ((h as f32 - total) / 2.0).max(0.0);
            for l in lines {
                let tw = measure(&l, f, px);
                cv.text(ax(tw, e.align), yy, &l, f, px, ink, None);
                yy += line_h(px);
            }
        }
    }
}

// ESC/POS command bytes.
const ESC: u8 = 0x1b;
const GS: u8 = 0x1d;

/// Full print job for a rendered receipt.
pub fn to_escpos(r: &Rendered, p: &PrinterConfig) -> Vec<u8> {
    let mut one = Vec::new();
    one.extend_from_slice(&[ESC, b'@']); // initialize
    one.extend_from_slice(&[ESC, b'a', 0]);
    one.extend_from_slice(&r.to_raster().escpos());
    one.extend_from_slice(&[ESC, b'd', p.feed_lines.min(10)]);
    if p.cut_paper {
        one.extend_from_slice(&[GS, b'V', 66, 0]); // feed + partial cut
    }
    let mut job = Vec::new();
    if p.open_drawer {
        job.extend_from_slice(&[ESC, b'p', 0, 25, 250]);
    }
    for _ in 0..p.copies.clamp(1, 5) {
        job.extend_from_slice(&one);
    }
    job
}

/// Render and encode a sale in one go.
pub fn print_job(sale: &Sale, s: &Settings, images: &Path) -> Vec<u8> {
    let r = render(&s.receipt.design, sale, s, images, Mode::Print);
    to_escpos(&r, &s.printer)
}

/// A 1-bit image ready for the printer (true = black).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Raster {
    pub width: u32,
    pub height: u32,
    pub bits: Vec<bool>,
}
impl Raster {
    /// Load a picture, scale it to `target_width` dots and dither it (Floyd-Steinberg).
    pub fn from_image(img: &image::DynamicImage, target_width: u32) -> Raster {
        let w = target_width.max(8);
        let h = ((img.height() as f64 * w as f64 / img.width().max(1) as f64).round() as u32).clamp(1, 1200);
        let rgba = img.resize_exact(w, h, image::imageops::FilterType::Lanczos3).to_rgba8();
        // Transparent pixels count as white paper.
        let mut lum: Vec<f32> = rgba
            .pixels()
            .map(|p| {
                let a = p[3] as f32 / 255.0;
                let l = 0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32;
                l * a + 255.0 * (1.0 - a)
            })
            .collect();
        let (wu, hu) = (w as usize, h as usize);
        let mut bits = vec![false; wu * hu];
        for y in 0..hu {
            for x in 0..wu {
                let i = y * wu + x;
                let old = lum[i];
                let new = if old < 128.0 { 0.0 } else { 255.0 };
                bits[i] = new == 0.0;
                let err = old - new;
                if x + 1 < wu { lum[i + 1] += err * 7.0 / 16.0; }
                if y + 1 < hu {
                    if x > 0 { lum[i + wu - 1] += err * 3.0 / 16.0; }
                    lum[i + wu] += err * 5.0 / 16.0;
                    if x + 1 < wu { lum[i + wu + 1] += err * 1.0 / 16.0; }
                }
            }
        }
        Raster { width: w, height: h, bits }
    }

    /// Load the prepared black/white logo PNG (as saved by `to_png`).
    pub fn load_png(path: &std::path::Path) -> Option<Raster> {
        let img = image::open(path).ok()?.to_luma8();
        let (w, h) = img.dimensions();
        Some(Raster { width: w, height: h, bits: img.pixels().map(|p| p[0] < 128).collect() })
    }

    pub fn save_png(&self, path: &std::path::Path) -> anyhow::Result<()> {
        let img = image::GrayImage::from_fn(self.width, self.height, |x, y| {
            image::Luma([if self.bits[(y * self.width + x) as usize] { 0 } else { 255 }])
        });
        img.save(path)?;
        Ok(())
    }

    /// GS v 0 raster command, sent in bands so small printer buffers cope.
    pub fn escpos(&self) -> Vec<u8> {
        let bytes_w = self.width.div_ceil(8) as usize;
        let mut out = Vec::new();
        for band in (0..self.height).step_by(128) {
            let rows = (self.height - band).min(128);
            out.extend_from_slice(&[GS, b'v', b'0', 0]);
            out.extend_from_slice(&[(bytes_w % 256) as u8, (bytes_w / 256) as u8]);
            out.extend_from_slice(&[(rows % 256) as u8, (rows / 256) as u8]);
            for y in band..band + rows {
                for bx in 0..bytes_w {
                    let mut byte = 0u8;
                    for bit in 0..8 {
                        let x = bx * 8 + bit;
                        if x < self.width as usize && self.bits[y as usize * self.width as usize + x] {
                            byte |= 0x80 >> bit;
                        }
                    }
                    out.push(byte);
                }
            }
        }
        out.push(b'\n');
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir() -> PathBuf {
        std::env::temp_dir().join("kasir-render-test")
    }

    fn dark_rows(r: &Rendered) -> Vec<bool> {
        (0..r.height)
            .map(|y| (0..r.width).any(|x| r.pixels[(y * r.width + x) as usize] < 128))
            .collect()
    }

    #[test]
    fn default_receipt_renders() {
        let s = Settings::default();
        let sale = sample_sale(&s);
        let r = render(&s.receipt.design, &sale, &s, &dir(), Mode::Print);
        assert_eq!(r.width, 384);
        assert!(r.height > 200 && r.height < 1000, "height {}", r.height);
        assert!(dark_rows(&r).iter().filter(|d| **d).count() > 50);
        let job = to_escpos(&r, &s.printer);
        assert!(job.windows(4).any(|w| w == [GS, b'v', b'0', 0]));
    }

    #[test]
    fn change_hidden_when_exact_and_layout_closes_up() {
        let s = Settings::default();
        let mut sale = sample_sale(&s);
        let with_change = render(&s.receipt.design, &sale, &s, &dir(), Mode::Print).height;
        sale.paid = sale.totals.total;
        sale.change = 0;
        let exact = render(&s.receipt.design, &sale, &s, &dir(), Mode::Print).height;
        assert!(exact < with_change, "{exact} !< {with_change}");
    }

    #[test]
    fn more_items_make_a_longer_receipt() {
        let s = Settings::default();
        let mut sale = sample_sale(&s);
        let h1 = render(&s.receipt.design, &sale, &s, &dir(), Mode::Print).height;
        for i in 0..10 {
            sale.lines.push(CartLine { item_id: 9 + i, name: format!("Item {i}"), unit_price: 1000, qty: 1, discount_pct: 0.0 });
        }
        let h2 = render(&s.receipt.design, &sale, &s, &dir(), Mode::Print).height;
        assert!(h2 > h1 + 100);
    }

    #[test]
    fn all_templates_and_elements_render() {
        let mut s = Settings::default();
        s.tax.percent = 11.0;
        let mut sale = sample_sale(&s);
        sale.payment = Payment::Qris { gateway: QrisGateway::Doku, reference: "REF123".into() };
        for t in Template::ALL {
            for paper in [PaperWidth::Mm58, PaperWidth::Mm80] {
                let mut d = ReceiptDesign::template(*t, paper);
                let mut y = 120.0;
                for k in ElKind::PALETTE {
                    let mut e = Element::new(*k, d.next_id());
                    e.y = y;
                    e.w = e.w.min(paper.printable_mm());
                    y += e.h + 1.0;
                    d.elements.push(e);
                }
                for mode in [Mode::Print, Mode::Design] {
                    let r = render(&d, &sale, &s, &dir(), mode);
                    assert_eq!(r.pixels.len(), (r.width * r.height) as usize);
                }
            }
        }
    }

    #[test]
    fn wraps_by_width() {
        let f = font(false, false);
        let lines = wrap_px("the quick brown fox jumps over the lazy dog", f, 25.0, 150.0);
        assert!(lines.len() > 2);
        for l in &lines {
            assert!(measure(l, f, 25.0) <= 150.0);
        }
    }

    #[test]
    fn png_preview() {
        let s = Settings::default();
        let r = render(&s.receipt.design, &sample_sale(&s), &s, &dir(), Mode::Design);
        assert_eq!(&r.to_png()[1..4], b"PNG");
    }

    #[test]
    fn logo_image_is_used() {
        let d = dir();
        std::fs::create_dir_all(&d).unwrap();
        let img = image::RgbaImage::from_fn(200, 100, |x, _| if x < 100 { image::Rgba([0, 0, 0, 255]) } else { image::Rgba([255, 255, 255, 0]) });
        img.save(d.join("logo.png")).unwrap();
        let mut s = Settings::default();
        s.receipt.logo = "logo.png".into();
        let r = render(&s.receipt.design, &sample_sale(&s), &s, &d, Mode::Print);
        // The left half of the logo area should be solid black somewhere.
        let y = (10.0 * DOTS_PER_MM) as u32;
        let row = &r.pixels[(y * r.width) as usize..((y + 1) * r.width) as usize];
        assert!(row.iter().filter(|p| **p < 128).count() > 40);
    }

    #[test]
    fn discount_line_appears_only_with_discount() {
        let s = Settings::default();
        let mut sale = sample_sale(&s);
        for l in &mut sale.lines {
            l.discount_pct = 0.0;
        }
        sale.totals = compute_totals(sale.lines.iter().map(|l| l.total()).sum(), &s.tax);
        let plain = render(&s.receipt.design, &sale, &s, &dir(), Mode::Print).height;
        sale.lines[0].discount_pct = 20.0;
        sale.totals = compute_totals_with_discount(sale.lines.iter().map(|l| l.total()).sum(), 10.0, &s.tax);
        let disc = render(&s.receipt.design, &sale, &s, &dir(), Mode::Print).height;
        assert!(disc > plain + 30, "{disc} vs {plain}");
        assert!(sale.savings() > 0);
    }

    #[test]
    fn placeholders() {
        let mut s = Settings::default();
        s.store.name = "My Store".into();
        let sale = sample_sale(&s);
        let t = fill("{store} {receipt} {items}", &sale, &s);
        let _ = &sale;
        assert_eq!(t, "My Store INV-00128 4");
    }
}
