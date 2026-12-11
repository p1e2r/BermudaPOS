//! Formatting and parsing of amounts stored as integer minor units.

use crate::model::{Currency, SeparatorStyle};

fn seps(c: &Currency) -> (char, char) {
    match c.separators {
        SeparatorStyle::DotThousands => ('.', ','),
        SeparatorStyle::CommaThousands => (',', '.'),
    }
}

/// Number without the symbol: `18.000` or `1,234.50`.
pub fn format_number(amount: i64, c: &Currency) -> String {
    let (thousands, decimal) = seps(c);
    let neg = amount < 0;
    let a = amount.unsigned_abs();
    let scale = 10u64.pow(c.decimals as u32);
    let whole = a / scale;
    let frac = a % scale;

    let digits = whole.to_string();
    let mut grouped = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            grouped.push(thousands);
        }
        grouped.push(ch);
    }
    let mut out = String::new();
    if neg {
        out.push('-');
    }
    out.push_str(&grouped);
    if c.decimals > 0 {
        out.push(decimal);
        out.push_str(&format!("{:0width$}", frac, width = c.decimals as usize));
    }
    out
}

/// With the symbol: `Rp 18.000`.
pub fn format_money(amount: i64, c: &Currency) -> String {
    if c.symbol.trim().is_empty() {
        format_number(amount, c)
    } else {
        format!("{} {}", c.symbol.trim(), format_number(amount, c))
    }
}

/// Parse what a cashier types ("18000", "18.000", "Rp 18.000", "12,50") into minor units.
/// Returns None when there are no digits at all.
pub fn parse_amount(input: &str, c: &Currency) -> Option<i64> {
    let (thousands, decimal) = seps(c);
    let mut whole = String::new();
    let mut frac = String::new();
    let mut in_frac = false;
    for ch in input.chars() {
        if ch.is_ascii_digit() {
            if in_frac { frac.push(ch) } else { whole.push(ch) }
        } else if ch == decimal && c.decimals > 0 && !in_frac {
            in_frac = true;
        } else if ch == thousands || ch.is_whitespace() || ch.is_alphabetic() || ch == '$' {
            continue;
        }
    }
    if whole.is_empty() && frac.is_empty() {
        return None;
    }
    let scale = 10i64.pow(c.decimals as u32);
    let w: i64 = if whole.is_empty() { 0 } else { whole.parse().ok()? };
    let mut f = 0i64;
    if c.decimals > 0 {
        let mut fs: String = frac.chars().take(c.decimals as usize).collect();
        while fs.len() < c.decimals as usize {
            fs.push('0');
        }
        f = fs.parse().ok()?;
    }
    w.checked_mul(scale)?.checked_add(f)
}

/// Handy cash buttons for a total: exact plus the next round notes.
pub fn quick_cash(total: i64, c: &Currency) -> Vec<i64> {
    let unit = 10i64.pow(c.decimals as u32);
    let notes: &[i64] = if c.decimals == 0 && c.symbol.to_lowercase().starts_with("rp") {
        &[2_000, 5_000, 10_000, 20_000, 50_000, 100_000]
    } else {
        &[1, 5, 10, 20, 50, 100]
    };
    let mut out = vec![total];
    for n in notes {
        let n = n * unit;
        let rounded = ((total + n - 1) / n) * n;
        if rounded > total && !out.contains(&rounded) {
            out.push(rounded);
        }
        if out.len() >= 5 {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn idr() -> Currency {
        Currency::default()
    }
    fn usd() -> Currency {
        Currency { symbol: "$".into(), decimals: 2, separators: SeparatorStyle::CommaThousands }
    }

    #[test]
    fn formats() {
        assert_eq!(format_money(18_000, &idr()), "Rp 18.000");
        assert_eq!(format_money(1_250_000, &idr()), "Rp 1.250.000");
        assert_eq!(format_money(0, &idr()), "Rp 0");
        assert_eq!(format_money(123_456, &usd()), "$ 1,234.56");
        assert_eq!(format_number(-5_000, &idr()), "-5.000");
    }

    #[test]
    fn parses() {
        assert_eq!(parse_amount("18000", &idr()), Some(18_000));
        assert_eq!(parse_amount("Rp 18.000", &idr()), Some(18_000));
        assert_eq!(parse_amount("", &idr()), None);
        assert_eq!(parse_amount("12.5", &usd()), Some(1_250));
        assert_eq!(parse_amount("1,234.56", &usd()), Some(123_456));
    }

    #[test]
    fn quick_cash_idr() {
        assert_eq!(quick_cash(43_000, &idr()), vec![43_000, 44_000, 45_000, 50_000, 60_000]);
        assert_eq!(quick_cash(100_000, &idr())[0], 100_000);
    }
}
