//! Excel export: sales, sale lines, per-item summary, inventory and stock moves.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::Result;
use chrono::{DateTime, Datelike, FixedOffset, Local, NaiveDate};
use rust_xlsxwriter::{Format, FormatAlign, Workbook, Worksheet};

use crate::model::*;

/// A period of sales. All bounds are whole local days, inclusive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Range {
    Today,
    Yesterday,
    Last7Days,
    ThisWeek,
    LastWeek,
    ThisMonth,
    LastMonth,
    ThisYear,
    LastYear,
    All,
    /// A single day.
    Day(NaiveDate),
    /// A calendar month (any day inside it).
    Month(NaiveDate),
    /// From .. to, inclusive.
    Custom(NaiveDate, NaiveDate),
}

fn month_start(d: NaiveDate) -> NaiveDate {
    d.with_day(1).unwrap()
}

fn month_end(d: NaiveDate) -> NaiveDate {
    let next = if d.month() == 12 {
        NaiveDate::from_ymd_opt(d.year() + 1, 1, 1)
    } else {
        NaiveDate::from_ymd_opt(d.year(), d.month() + 1, 1)
    };
    next.unwrap() - chrono::Duration::days(1)
}

impl Range {
    /// Quick choices shown as chips.
    pub const PRESETS: [Range; 10] = [
        Range::Today,
        Range::Yesterday,
        Range::Last7Days,
        Range::ThisWeek,
        Range::LastWeek,
        Range::ThisMonth,
        Range::LastMonth,
        Range::ThisYear,
        Range::LastYear,
        Range::All,
    ];

    /// First and last day, or None for all time.
    pub fn bounds_on(self, today: NaiveDate) -> Option<(NaiveDate, NaiveDate)> {
        let d = chrono::Duration::days;
        let monday = today - d(today.weekday().num_days_from_monday() as i64);
        Some(match self {
            Range::All => return None,
            Range::Today => (today, today),
            Range::Yesterday => (today - d(1), today - d(1)),
            Range::Last7Days => (today - d(6), today),
            Range::ThisWeek => (monday, monday + d(6)),
            Range::LastWeek => (monday - d(7), monday - d(1)),
            Range::ThisMonth => (month_start(today), month_end(today)),
            Range::LastMonth => {
                let prev = month_start(today) - d(1);
                (month_start(prev), month_end(prev))
            }
            Range::ThisYear => (NaiveDate::from_ymd_opt(today.year(), 1, 1)?, NaiveDate::from_ymd_opt(today.year(), 12, 31)?),
            Range::LastYear => (NaiveDate::from_ymd_opt(today.year() - 1, 1, 1)?, NaiveDate::from_ymd_opt(today.year() - 1, 12, 31)?),
            Range::Day(x) => (x, x),
            Range::Month(x) => (month_start(x), month_end(x)),
            Range::Custom(a, b) => (a.min(b), a.max(b)),
        })
    }

    pub fn bounds(self) -> Option<(NaiveDate, NaiveDate)> {
        self.bounds_on(Local::now().date_naive())
    }

    pub fn label(self) -> String {
        use crate::i18n::tr;
        match self {
            Range::Today => tr("Today").into(),
            Range::Yesterday => tr("Yesterday").into(),
            Range::Last7Days => tr("Last 7 days").into(),
            Range::ThisWeek => tr("This week").into(),
            Range::LastWeek => tr("Last week").into(),
            Range::ThisMonth => tr("This month").into(),
            Range::LastMonth => tr("Last month").into(),
            Range::ThisYear => tr("This year").into(),
            Range::LastYear => tr("Last year").into(),
            Range::All => tr("All time").into(),
            Range::Day(x) => x.format("%d/%m/%Y").to_string(),
            Range::Month(x) => x.format("%m/%Y").to_string(),
            Range::Custom(..) => {
                let (a, b) = self.bounds().unwrap();
                if a == b { a.format("%d/%m/%Y").to_string() } else { format!("{} – {}", a.format("%d/%m/%Y"), b.format("%d/%m/%Y")) }
            }
        }
    }

    /// Short text for file names: "2026-12-11", "2026-12", "2026-12-01_2026-12-15", "all".
    pub fn file_tag(self) -> String {
        match self.bounds() {
            None => "all".into(),
            Some((a, b)) if a == b => a.format("%Y-%m-%d").to_string(),
            Some((a, b)) if a == month_start(a) && b == month_end(a) => a.format("%Y-%m").to_string(),
            Some((a, b)) if a.month() == 1 && a.day() == 1 && b.month() == 12 && b.day() == 31 && a.year() == b.year() => a.format("%Y").to_string(),
            Some((a, b)) => format!("{}_{}", a.format("%Y-%m-%d"), b.format("%Y-%m-%d")),
        }
    }

    pub fn contains(self, ts: &str) -> bool {
        let Ok(t) = DateTime::<FixedOffset>::parse_from_rfc3339(ts) else { return false };
        let day = t.with_timezone(&Local).date_naive();
        match self.bounds() {
            None => true,
            Some((a, b)) => day >= a && day <= b,
        }
    }
}

fn excel_time(ts: &str) -> String {
    DateTime::<FixedOffset>::parse_from_rfc3339(ts)
        .map(|d| d.with_timezone(&Local).format("%Y-%m-%d %H:%M:%S").to_string())
        .unwrap_or_else(|_| ts.to_string())
}

fn headers(ws: &mut Worksheet, cols: &[(&str, f64)], bold: &Format) -> Result<()> {
    for (i, (name, width)) in cols.iter().enumerate() {
        ws.write_string_with_format(0, i as u16, *name, bold)?;
        ws.set_column_width(i as u16, *width)?;
    }
    ws.set_freeze_panes(1, 0)?;
    Ok(())
}

pub fn export(
    path: &Path,
    range: Range,
    sales: &[Sale],
    items: &[Item],
    moves: &[StockMove],
    settings: &Settings,
) -> Result<()> {
    let c = &settings.currency;
    let scale = 10f64.powi(c.decimals as i32);
    let m = |v: i64| v as f64 / scale;
    let money_fmt = if c.decimals == 0 { "#,##0" } else { "#,##0.00" };
    let money = Format::new().set_num_format(money_fmt);
    let bold = Format::new().set_bold().set_background_color(0xEEEEEE);
    let bold_money = Format::new().set_bold().set_num_format(money_fmt);
    let center = Format::new().set_align(FormatAlign::Center);
    let prefix = &settings.receipt.receipt_prefix;

    let sales: Vec<&Sale> = sales.iter().filter(|s| range.contains(&s.timestamp)).collect();
    let mut wb = Workbook::new();

    // Sales
    {
        let ws = wb.add_worksheet();
        ws.set_name("Sales")?;
        headers(
            ws,
            &[("Receipt", 14.0), ("Date", 20.0), ("Items", 8.0), ("Subtotal", 14.0), ("Tax", 12.0),
              ("Total", 14.0), ("Paid", 14.0), ("Change", 12.0), ("Payment", 16.0), ("Reference", 28.0),
              ("Discount", 14.0)],
            &bold,
        )?;
        let mut row = 1u32;
        for s in &sales {
            let qty: u32 = s.lines.iter().map(|l| l.qty).sum();
            ws.write_string(row, 0, s.receipt_no(prefix))?;
            ws.write_string(row, 1, excel_time(&s.timestamp))?;
            ws.write_number_with_format(row, 2, qty as f64, &center)?;
            ws.write_number_with_format(row, 3, m(s.totals.subtotal), &money)?;
            ws.write_number_with_format(row, 4, m(s.totals.tax), &money)?;
            ws.write_number_with_format(row, 5, m(s.totals.total), &money)?;
            ws.write_number_with_format(row, 6, m(s.paid), &money)?;
            ws.write_number_with_format(row, 7, m(s.change), &money)?;
            ws.write_string(row, 8, s.payment.label())?;
            ws.write_string(row, 9, s.payment.reference())?;
            ws.write_number_with_format(row, 10, m(s.savings()), &money)?;
            row += 1;
        }
        ws.write_string_with_format(row, 0, "TOTAL", &bold)?;
        ws.write_number_with_format(row, 2, sales.iter().flat_map(|s| &s.lines).map(|l| l.qty as f64).sum::<f64>(), &center)?;
        for (col, f) in [(3u16, 0usize), (4, 1), (5, 2)] {
            let v: i64 = sales.iter().map(|s| [s.totals.subtotal, s.totals.tax, s.totals.total][f]).sum();
            ws.write_number_with_format(row, col, m(v), &bold_money)?;
        }
        if row > 1 {
            ws.autofilter(0, 0, row - 1, 10)?;
        }
    }

    // Sale lines
    {
        let ws = wb.add_worksheet();
        ws.set_name("Sale lines")?;
        headers(ws, &[("Receipt", 14.0), ("Date", 20.0), ("Item", 28.0), ("Qty", 8.0), ("Unit price", 14.0), ("Line total", 14.0), ("Discount %", 11.0)], &bold)?;
        let mut row = 1u32;
        for s in &sales {
            for l in &s.lines {
                ws.write_string(row, 0, s.receipt_no(prefix))?;
                ws.write_string(row, 1, excel_time(&s.timestamp))?;
                ws.write_string(row, 2, &l.name)?;
                ws.write_number_with_format(row, 3, l.qty as f64, &center)?;
                ws.write_number_with_format(row, 4, m(l.unit_price), &money)?;
                ws.write_number_with_format(row, 5, m(l.total()), &money)?;
                if l.discount_pct > 0.0 {
                    ws.write_number_with_format(row, 6, l.discount_pct as f64, &center)?;
                }
                row += 1;
            }
        }
        if row > 1 {
            ws.autofilter(0, 0, row - 1, 6)?;
        }
    }

    // By item
    {
        let ws = wb.add_worksheet();
        ws.set_name("By item")?;
        headers(ws, &[("Item", 28.0), ("Qty sold", 10.0), ("Revenue", 16.0)], &bold)?;
        let mut agg: BTreeMap<String, (u64, i64)> = BTreeMap::new();
        for l in sales.iter().flat_map(|s| &s.lines) {
            let e = agg.entry(l.name.clone()).or_default();
            e.0 += l.qty as u64;
            e.1 += l.total();
        }
        let mut rows: Vec<_> = agg.into_iter().collect();
        rows.sort_by(|a, b| b.1.1.cmp(&a.1.1));
        for (i, (name, (q, rev))) in rows.iter().enumerate() {
            let r = i as u32 + 1;
            ws.write_string(r, 0, name)?;
            ws.write_number_with_format(r, 1, *q as f64, &center)?;
            ws.write_number_with_format(r, 2, m(*rev), &money)?;
        }
    }

    // By day and by month: count, revenue, cash, QRIS, discounts
    for (sheet, key_fmt, title) in [("By day", "%Y-%m-%d", "Date"), ("By month", "%Y-%m", "Month")] {
        let ws = wb.add_worksheet();
        ws.set_name(sheet)?;
        headers(
            ws,
            &[(title, 14.0), ("Sales", 9.0), ("Items sold", 11.0), ("Revenue", 16.0), ("Cash", 16.0), ("QRIS", 16.0), ("Discounts", 14.0), ("Average sale", 16.0)],
            &bold,
        )?;
        let mut agg: BTreeMap<String, (u64, u64, i64, i64, i64)> = BTreeMap::new();
        for s in &sales {
            let Ok(t) = DateTime::<FixedOffset>::parse_from_rfc3339(&s.timestamp) else { continue };
            let k = t.with_timezone(&Local).format(key_fmt).to_string();
            let e = agg.entry(k).or_default();
            e.0 += 1;
            e.1 += s.lines.iter().map(|l| l.qty as u64).sum::<u64>();
            e.2 += s.totals.total;
            if matches!(s.payment, Payment::Cash) {
                e.3 += s.totals.total;
            }
            e.4 += s.savings();
        }
        let mut r = 1u32;
        let (mut tc, mut ti, mut tr_, mut tcash, mut td) = (0u64, 0u64, 0i64, 0i64, 0i64);
        for (k, (count, items, rev, cash, disc)) in &agg {
            ws.write_string(r, 0, k)?;
            ws.write_number_with_format(r, 1, *count as f64, &center)?;
            ws.write_number_with_format(r, 2, *items as f64, &center)?;
            ws.write_number_with_format(r, 3, m(*rev), &money)?;
            ws.write_number_with_format(r, 4, m(*cash), &money)?;
            ws.write_number_with_format(r, 5, m(rev - cash), &money)?;
            ws.write_number_with_format(r, 6, m(*disc), &money)?;
            ws.write_number_with_format(r, 7, m(rev / (*count).max(1) as i64), &money)?;
            tc += count;
            ti += items;
            tr_ += rev;
            tcash += cash;
            td += disc;
            r += 1;
        }
        ws.write_string_with_format(r, 0, "TOTAL", &bold)?;
        ws.write_number_with_format(r, 1, tc as f64, &center)?;
        ws.write_number_with_format(r, 2, ti as f64, &center)?;
        ws.write_number_with_format(r, 3, m(tr_), &bold_money)?;
        ws.write_number_with_format(r, 4, m(tcash), &bold_money)?;
        ws.write_number_with_format(r, 5, m(tr_ - tcash), &bold_money)?;
        ws.write_number_with_format(r, 6, m(td), &bold_money)?;
        ws.write_number_with_format(r, 7, m(tr_ / tc.max(1) as i64), &bold_money)?;
    }

    // Inventory (current state, not filtered)
    {
        let ws = wb.add_worksheet();
        ws.set_name("Inventory")?;
        headers(
            ws,
            &[("Item", 28.0), ("SKU", 14.0), ("Price", 14.0), ("Tracked", 9.0), ("Stock", 9.0),
              ("Low at", 9.0), ("Status", 12.0), ("Stock value", 16.0)],
            &bold,
        )?;
        for (i, it) in items.iter().enumerate() {
            let r = i as u32 + 1;
            ws.write_string(r, 0, &it.name)?;
            ws.write_string(r, 1, &it.sku)?;
            ws.write_number_with_format(r, 2, m(it.price), &money)?;
            ws.write_string_with_format(r, 3, if it.track_stock { "Yes" } else { "No" }, &center)?;
            if it.track_stock {
                ws.write_number_with_format(r, 4, it.stock as f64, &center)?;
                ws.write_number_with_format(r, 5, it.low_stock as f64, &center)?;
                ws.write_number_with_format(r, 7, m(it.price * it.stock.max(0)), &money)?;
            }
            let status = match it.stock_state() {
                StockState::Untracked => "-",
                StockState::Ok => "OK",
                StockState::Low => "Low",
                StockState::Out => "Out of stock",
            };
            ws.write_string(r, 6, status)?;
        }
    }

    // Stock moves
    {
        let ws = wb.add_worksheet();
        ws.set_name("Stock moves")?;
        headers(ws, &[("Date", 20.0), ("Item", 28.0), ("Change", 9.0), ("Stock after", 11.0), ("Reason", 12.0), ("Note", 24.0)], &bold)?;
        let mut row = 1u32;
        for mv in moves.iter().filter(|mv| range.contains(&mv.timestamp)) {
            ws.write_string(row, 0, excel_time(&mv.timestamp))?;
            ws.write_string(row, 1, &mv.item_name)?;
            ws.write_number_with_format(row, 2, mv.delta as f64, &center)?;
            ws.write_number_with_format(row, 3, mv.stock_after as f64, &center)?;
            ws.write_string(row, 4, mv.reason.label())?;
            ws.write_string(row, 5, &mv.note)?;
            row += 1;
        }
    }

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    wb.save(path)?;
    Ok(())
}

pub fn default_path(range: Range) -> PathBuf {
    let name = if crate::i18n::lang() == crate::i18n::Lang::En { "sales" } else { "penjualan" };
    crate::store::export_dir().join(format!("{name}-{}-{}.xlsx", range.file_tag(), Local::now().format("%H%M%S")))
}

/// Show a file in Finder / Explorer / the file manager.
pub fn reveal(path: &Path) {
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg("-R").arg(path).spawn();
    #[cfg(windows)]
    let _ = std::process::Command::new("explorer").arg(format!("/select,{}", path.display())).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(path.parent().unwrap_or(path)).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_a_workbook() {
        let items = demo_items();
        let mut cart = Cart::default();
        cart.add(&items[0]);
        let sale = Sale {
            number: 1,
            timestamp: Local::now().to_rfc3339(),
            lines: cart.lines.clone(),
            totals: compute_totals(cart.subtotal(), &Tax::default()),
            paid: 20_000,
            change: 2_000,
            payment: Payment::Cash,
        };
        let p = std::env::temp_dir().join(format!("kasir-export-{}.xlsx", std::process::id()));
        export(&p, Range::Today, &[sale], &items, &[], &Settings::default()).unwrap();
        let bytes = std::fs::read(&p).unwrap();
        assert_eq!(&bytes[..2], b"PK");
        assert!(Range::All.contains("2020-01-01T00:00:00+07:00"));
        let d = |y, m, dd| NaiveDate::from_ymd_opt(y, m, dd).unwrap();
        let today = d(2026, 12, 11); // a Friday
        assert_eq!(Range::Yesterday.bounds_on(today), Some((d(2026, 12, 10), d(2026, 12, 10))));
        assert_eq!(Range::ThisWeek.bounds_on(today), Some((d(2026, 12, 7), d(2026, 12, 13))));
        assert_eq!(Range::LastWeek.bounds_on(today), Some((d(2026, 11, 30), d(2026, 12, 6))));
        assert_eq!(Range::LastMonth.bounds_on(today), Some((d(2026, 11, 1), d(2026, 11, 30))));
        assert_eq!(Range::Month(d(2024, 2, 10)).bounds_on(today), Some((d(2024, 2, 1), d(2024, 2, 29))));
        assert_eq!(Range::Custom(d(2026, 12, 5), d(2026, 12, 1)).bounds_on(today), Some((d(2026, 12, 1), d(2026, 12, 5))));
        assert_eq!(Range::Month(d(2026, 3, 9)).file_tag(), "2026-03");
        assert_eq!(Range::Day(d(2026, 3, 9)).file_tag(), "2026-03-09");
        assert_eq!(Range::Custom(d(2026, 3, 1), d(2026, 3, 9)).file_tag(), "2026-03-01_2026-03-09");
        assert!(Range::Custom(d(2020, 1, 1), d(2020, 1, 1)).contains("2020-01-01T23:00:00+07:00"));
        assert!(!Range::Today.contains("2020-01-01T00:00:00+07:00"));
    }
}
