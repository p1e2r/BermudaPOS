//! Saves everything as JSON in the app data folder:
//! macOS `~/Library/Application Support/PointOfSale`, Windows `%APPDATA%\PointOfSale`,
//! Linux `~/.local/share/PointOfSale`. Set `KASIR_DATA` to use another folder.

use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::model::*;

pub fn data_dir() -> PathBuf {
    if let Ok(p) = std::env::var("KASIR_DATA") {
        return PathBuf::from(p);
    }
    dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")).join("BermudaPOS")
}

/// Language to start with: saved settings, else what the installer picked
/// (`language.txt`), else Indonesian.
pub fn initial_language(dir: &Path) -> String {
    if let Ok(t) = std::fs::read_to_string(dir.join("settings.json")) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&t) {
            if let Some(l) = v["language"].as_str() {
                return l.to_string();
            }
        }
    }
    std::fs::read_to_string(dir.join("language.txt")).map(|s| s.trim().to_string()).unwrap_or_else(|_| "id".into())
}

pub fn export_dir() -> PathBuf {
    dirs::document_dir().or_else(dirs::home_dir).unwrap_or_else(|| PathBuf::from(".")).join("BermudaPOS Exports")
}

fn load<T: DeserializeOwned>(dir: &Path, name: &str) -> Option<T> {
    let text = std::fs::read_to_string(dir.join(name)).ok()?;
    match serde_json::from_str(&text) {
        Ok(v) => Some(v),
        Err(e) => {
            // Keep the unreadable file instead of overwriting it.
            let _ = std::fs::copy(dir.join(name), dir.join(format!("{name}.broken")));
            eprintln!("kasir: couldn't read {name}: {e}");
            None
        }
    }
}

fn save<T: Serialize>(dir: &Path, name: &str, v: &T) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!("{name}.tmp"));
    std::fs::write(&tmp, serde_json::to_vec_pretty(v)?)?;
    std::fs::rename(tmp, dir.join(name))?;
    Ok(())
}

/// Everything in one file: settings (incl. receipt design and keys), items,
/// sales, stock history and the image library.
#[derive(Serialize, serde::Deserialize)]
pub struct ConfigBundle {
    pub format: String,
    pub version: u32,
    pub exported_at: String,
    pub settings: Settings,
    pub items: Vec<Item>,
    #[serde(default)]
    pub sales: Vec<Sale>,
    #[serde(default)]
    pub moves: Vec<StockMove>,
    /// file name -> base64 bytes
    #[serde(default)]
    pub images: std::collections::BTreeMap<String, String>,
}

pub const BUNDLE_FORMAT: &str = "pos-config";
pub const BUNDLE_EXT: &str = "posconfig";

pub struct Store {
    pub dir: PathBuf,
    pub items: Vec<Item>,
    pub settings: Settings,
    pub sales: Vec<Sale>,
    pub moves: Vec<StockMove>,
}

impl Store {
    pub fn open(dir: PathBuf) -> Self {
        let first_run = !dir.join("items.json").exists();
        let items = load(&dir, "items.json").unwrap_or_else(|| if first_run { demo_items() } else { vec![] });
        let s = Self {
            items,
            settings: load(&dir, "settings.json").unwrap_or_else(|| Settings {
                language: initial_language(&dir),
                ..Default::default()
            }),
            sales: load(&dir, "sales.json").unwrap_or_default(),
            moves: load(&dir, "stock_moves.json").unwrap_or_default(),
            dir,
        };
        if first_run {
            let _ = s.save_items();
            let _ = s.save_settings();
        }
        s
    }

    pub fn save_items(&self) -> Result<()> {
        save(&self.dir, "items.json", &self.items)
    }
    pub fn save_settings(&self) -> Result<()> {
        save(&self.dir, "settings.json", &self.settings)
    }
    pub fn save_sales(&self) -> Result<()> {
        save(&self.dir, "sales.json", &self.sales)
    }
    pub fn save_moves(&self) -> Result<()> {
        save(&self.dir, "stock_moves.json", &self.moves)
    }

    pub fn next_item_id(&self) -> u64 {
        self.items.iter().map(|i| i.id).max().unwrap_or(0) + 1
    }

    pub fn next_sale_number(&self) -> u64 {
        self.sales.iter().map(|s| s.number).max().unwrap_or(0) + 1
    }

    /// Records a finished sale and deducts stock. Returns the saved sale.
    pub fn record_sale(&mut self, cart: &Cart, paid: i64, payment: Payment) -> Result<Sale> {
        let totals = cart.totals(&self.settings.tax);
        let now = chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false);
        let sale = Sale {
            number: self.next_sale_number(),
            timestamp: now.clone(),
            lines: cart.lines.clone(),
            totals,
            paid,
            change: (paid - totals.total).max(0),
            payment,
        };
        let receipt_no = sale.receipt_no(&self.settings.receipt.receipt_prefix);
        let mut stock_changed = false;
        for line in &sale.lines {
            if let Some(item) = self.items.iter_mut().find(|i| i.id == line.item_id && i.track_stock) {
                item.stock -= line.qty as i64;
                self.moves.push(StockMove {
                    timestamp: now.clone(),
                    item_id: item.id,
                    item_name: item.name.clone(),
                    delta: -(line.qty as i64),
                    stock_after: item.stock,
                    reason: StockReason::Sale,
                    note: receipt_no.clone(),
                });
                stock_changed = true;
            }
        }
        self.sales.push(sale.clone());
        self.save_sales()?;
        if stock_changed {
            self.save_items()?;
            self.save_moves()?;
        }
        Ok(sale)
    }

    pub fn export_bundle(&self, path: &Path) -> Result<()> {
        use base64::Engine as _;
        let mut images = std::collections::BTreeMap::new();
        if let Ok(rd) = std::fs::read_dir(self.dir.join("images")) {
            for e in rd.flatten() {
                if e.path().is_file() {
                    let bytes = std::fs::read(e.path())?;
                    images.insert(
                        e.file_name().to_string_lossy().to_string(),
                        base64::engine::general_purpose::STANDARD.encode(bytes),
                    );
                }
            }
        }
        let bundle = ConfigBundle {
            format: BUNDLE_FORMAT.into(),
            version: 1,
            exported_at: chrono::Local::now().to_rfc3339(),
            settings: self.settings.clone(),
            items: self.items.clone(),
            sales: self.sales.clone(),
            moves: self.moves.clone(),
            images,
        };
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, serde_json::to_vec_pretty(&bundle)?)?;
        Ok(())
    }

    /// Replace everything with a bundle. The current data is copied to a
    /// `backup-<time>` folder first. `with_sales` = also replace sales history.
    pub fn import_bundle(&mut self, path: &Path, with_sales: bool) -> Result<()> {
        use base64::Engine as _;
        let text = std::fs::read_to_string(path)?;
        let b: ConfigBundle = serde_json::from_str(&text)
            .map_err(|e| anyhow::anyhow!("This isn't a config file this app can read ({e})"))?;
        if b.format != BUNDLE_FORMAT {
            anyhow::bail!("This isn't a POS config file");
        }
        // Back up first.
        let backup = self.dir.join(format!("backup-{}", chrono::Local::now().format("%Y%m%d-%H%M%S")));
        std::fs::create_dir_all(&backup)?;
        for name in ["items.json", "settings.json", "sales.json", "stock_moves.json"] {
            let src = self.dir.join(name);
            if src.exists() {
                std::fs::copy(&src, backup.join(name))?;
            }
        }
        let img_dir = self.dir.join("images");
        std::fs::create_dir_all(&img_dir)?;
        for (name, data) in &b.images {
            let safe = Path::new(name).file_name().map(|n| n.to_owned());
            if let Some(safe) = safe {
                let bytes = base64::engine::general_purpose::STANDARD.decode(data)?;
                std::fs::write(img_dir.join(safe), bytes)?;
            }
        }
        self.settings = b.settings;
        self.items = b.items;
        self.save_settings()?;
        self.save_items()?;
        if with_sales {
            self.sales = b.sales;
            self.moves = b.moves;
            self.save_sales()?;
            self.save_moves()?;
        }
        Ok(())
    }

    /// Restock (+) or correct (any sign) an item's stock.
    pub fn adjust_stock(&mut self, item_id: u64, delta: i64, reason: StockReason, note: &str) -> Result<()> {
        let now = chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false);
        let Some(item) = self.items.iter_mut().find(|i| i.id == item_id) else { return Ok(()) };
        item.stock += delta;
        self.moves.push(StockMove {
            timestamp: now,
            item_id,
            item_name: item.name.clone(),
            delta,
            stock_after: item.stock,
            reason,
            note: note.to_string(),
        });
        self.save_items()?;
        self.save_moves()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("kasir-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn first_run_seeds_and_sale_deducts_stock() {
        let dir = tmp("sale");
        let mut s = Store::open(dir.clone());
        assert!(!s.items.is_empty());
        let tracked = s.items.iter().find(|i| i.track_stock).unwrap().clone();
        let mut cart = Cart::default();
        cart.add(&tracked);
        cart.add(&tracked);
        let sale = s.record_sale(&cart, 1_000_000, Payment::Cash).unwrap();
        assert_eq!(sale.number, 1);
        assert_eq!(sale.change, 1_000_000 - tracked.price * 2);
        let after = s.items.iter().find(|i| i.id == tracked.id).unwrap();
        assert_eq!(after.stock, tracked.stock - 2);
        assert_eq!(s.moves.len(), 1);

        // Reopen from disk.
        let s2 = Store::open(dir);
        assert_eq!(s2.sales.len(), 1);
        assert_eq!(s2.items.iter().find(|i| i.id == tracked.id).unwrap().stock, tracked.stock - 2);
        assert_eq!(s2.next_sale_number(), 2);
    }

    #[test]
    fn restock_logs_move() {
        let mut s = Store::open(tmp("restock"));
        let id = s.items[0].id;
        let before = s.items[0].stock;
        s.adjust_stock(id, 10, StockReason::Restock, "supplier").unwrap();
        assert_eq!(s.items[0].stock, before + 10);
        assert_eq!(s.moves.last().unwrap().stock_after, before + 10);
    }

    #[test]
    fn config_round_trip() {
        let mut a = Store::open(tmp("bundle-a"));
        a.settings.store.name = "Exported".into();
        a.settings.receipt.logo = "logo.png".into();
        std::fs::create_dir_all(a.dir.join("images")).unwrap();
        std::fs::write(a.dir.join("images/logo.png"), b"PNGDATA").unwrap();
        let mut cart = Cart::default();
        cart.add(&a.items[0]);
        a.record_sale(&cart, 100_000, Payment::Cash).unwrap();
        let file = std::env::temp_dir().join(format!("bundle-{}.posconfig", std::process::id()));
        a.export_bundle(&file).unwrap();

        let mut b = Store::open(tmp("bundle-b"));
        b.import_bundle(&file, true).unwrap();
        assert_eq!(b.settings.store.name, "Exported");
        assert_eq!(b.sales.len(), 1);
        assert_eq!(std::fs::read(b.dir.join("images/logo.png")).unwrap(), b"PNGDATA");
        assert!(std::fs::read_dir(&b.dir).unwrap().flatten().any(|e| e.file_name().to_string_lossy().starts_with("backup-")));
        let reopened = Store::open(b.dir.clone());
        assert_eq!(reopened.settings.store.name, "Exported");
        assert!(b.import_bundle(Path::new("/nonexistent"), false).is_err());
    }

    #[test]
    fn deleting_all_items_does_not_reseed() {
        let dir = tmp("empty");
        let mut s = Store::open(dir.clone());
        s.items.clear();
        s.save_items().unwrap();
        assert!(Store::open(dir).items.is_empty());
    }
}
