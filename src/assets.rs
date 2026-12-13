//! App icons (Lucide, ISC licence) plus the component library's own assets.

use std::borrow::Cow;

use gpui_kit::{AssetSource, Result, SharedString};

static ICONS: &[(&str, &[u8])] = &[
    ("app-icons/banknote.svg", include_bytes!("../assets/app-icons/banknote.svg")),
    ("app-icons/chart-column.svg", include_bytes!("../assets/app-icons/chart-column.svg")),
    ("app-icons/check.svg", include_bytes!("../assets/app-icons/check.svg")),
    ("app-icons/copy.svg", include_bytes!("../assets/app-icons/copy.svg")),
    ("app-icons/download.svg", include_bytes!("../assets/app-icons/download.svg")),
    ("app-icons/image.svg", include_bytes!("../assets/app-icons/image.svg")),
    ("app-icons/layout-dashboard.svg", include_bytes!("../assets/app-icons/layout-dashboard.svg")),
    ("app-icons/minus.svg", include_bytes!("../assets/app-icons/minus.svg")),
    ("app-icons/moon.svg", include_bytes!("../assets/app-icons/moon.svg")),
    ("app-icons/package.svg", include_bytes!("../assets/app-icons/package.svg")),
    ("app-icons/panel-left-close.svg", include_bytes!("../assets/app-icons/panel-left-close.svg")),
    ("app-icons/panel-left.svg", include_bytes!("../assets/app-icons/panel-left.svg")),
    ("app-icons/percent.svg", include_bytes!("../assets/app-icons/percent.svg")),
    ("app-icons/plus.svg", include_bytes!("../assets/app-icons/plus.svg")),
    ("app-icons/printer.svg", include_bytes!("../assets/app-icons/printer.svg")),
    ("app-icons/qr-code.svg", include_bytes!("../assets/app-icons/qr-code.svg")),
    ("app-icons/receipt-text.svg", include_bytes!("../assets/app-icons/receipt-text.svg")),
    ("app-icons/search.svg", include_bytes!("../assets/app-icons/search.svg")),
    ("app-icons/settings.svg", include_bytes!("../assets/app-icons/settings.svg")),
    ("app-icons/shopping-cart.svg", include_bytes!("../assets/app-icons/shopping-cart.svg")),
    ("app-icons/square.svg", include_bytes!("../assets/app-icons/square.svg")),
    ("app-icons/globe.svg", include_bytes!("../assets/app-icons/globe.svg")),
    ("app-icons/sun.svg", include_bytes!("../assets/app-icons/sun.svg")),
    ("app-icons/tag.svg", include_bytes!("../assets/app-icons/tag.svg")),
    ("app-icons/trending-up.svg", include_bytes!("../assets/app-icons/trending-up.svg")),
    ("app-icons/upload.svg", include_bytes!("../assets/app-icons/upload.svg")),
    ("app-icons/users.svg", include_bytes!("../assets/app-icons/users.svg")),
    ("app-icons/wallet.svg", include_bytes!("../assets/app-icons/wallet.svg")),
    ("app-icons/x.svg", include_bytes!("../assets/app-icons/x.svg")),
];

pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some((_, b)) = ICONS.iter().find(|(p, _)| *p == path) {
            return Ok(Some(Cow::Borrowed(b)));
        }
        gpui_kit::assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut v: Vec<SharedString> = ICONS.iter().filter(|(p, _)| p.starts_with(path)).map(|(p, _)| (*p).into()).collect();
        v.extend(gpui_kit::assets::Assets.list(path)?);
        Ok(v)
    }
}
