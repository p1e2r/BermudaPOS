# BermudaPOS

A native point-of-sale app written in Rust with [GPUI](https://www.gpui.rs) (via GPUI Kit), styled after Material Design 3. It runs on Windows, macOS and Linux, in Bahasa Indonesia (default) or English.

The name only appears on the icon, the installer and the OS shortcuts. Inside the app there's no branding; the top-left corner shows your store name and/or logo, or nothing, and only receipts carry your logo.

Everything stays on the computer (items, sales, stock, settings, receipt designs). The internet is used only for QRIS payments.

## Features

- **Welcome tutorial:** runs on first start and covers language, store details, payments (cash on/off and the QRIS provider's required fields) and the printer. Every step can be skipped, and Settings can replay it.
- **Languages:** Bahasa Indonesia and English for everything, including receipts' default labels and the installer.
- **Auto-update:** checks the latest release of [p1e2r/BermudaPOS](https://github.com/p1e2r/BermudaPOS) on start. On Windows it downloads `BermudaPOS-Setup.exe` and installs it silently with `--update`, keeping your data. On macOS it swaps the .app. It can be turned off in Settings, which also has a "Check now" button.
- **Dashboard:** revenue, number of customers, average sale, items sold, discounts given, revenue by hour or by day, top sellers, cash vs QRIS split, low stock and recent sales.
- **Sell:** tap items to build the order. Items without a price ask the cashier to type the amount, and a **Custom amount** tile handles one-off entries.
- **Discounts:** tap an order line for a 10/20/25/50 % or custom discount, or type the price you want and the % is worked out for you. The whole order can be discounted too. Presets and the maximum % are set in Settings.
- **Payments:** cash with change. The change only shows when there is any. Cash can be switched off in Settings.
- **QRIS:** through **DOKU** (SNAP), **Midtrans** (Core API) or **Netzme** (SNAP), with a live QR on screen and automatic payment detection. Sandbox and production modes are available.
- **Items:** name, optional subtitle (e.g. "30 min"), price or open price, SKU, and optional stock tracking.
- **Inventory:** stock is deducted on every sale. You get low-stock and out-of-stock warnings, can restock or set a counted amount, and see a full stock history. Selling out-of-stock items can be blocked.
- **Sales:** history, receipt preview and reprint.
- **Excel export (.xlsx):** pick any period: today, yesterday, last 7 days, this/last week, this/last month, this/last year, all time, or any custom day or date range from the calendar. Sheets: sales, sale lines, by item, **by day**, **by month**, inventory and stock moves.
- **Receipt designer (Canva-style):** drag elements onto the paper, then move and resize them. You can edit text, size, bold, mono, white-on-black, alignment, labels and "hide when zero", with undo/redo, three templates, 58/80 mm paper, a logo and images, QR codes, barcodes and {placeholders}. Receipts grow with the item count and empty elements collapse.
- **Printing:** any ESC/POS thermal printer over the network (port 9100), a USB/serial port, a shared printer, or an installed OS printer (raw). The receipt prints as an image, so it looks exactly like the designer. Paper cut, cash drawer, copies and auto-print are supported.
- **Config file:** export everything (settings, receipt design, images, items, sales, payment keys) to one `.posconfig` file, and import it on another PC. Your current data is backed up first.
- **Look:** Material 3 colour roles and shapes, Roboto, a collapsible navigation rail/drawer, and light and dark mode (sun/moon button).

## Where data lives

| OS | Folder |
| --- | --- |
| Windows | `%APPDATA%\BermudaPOS` |
| macOS | `~/Library/Application Support/BermudaPOS` |
| Linux | `~/.local/share/BermudaPOS` |

Set `KASIR_DATA=/some/folder` to use another folder.

## Build

Requires Rust 1.100 or newer.

**Windows (app + installer):**

```
cargo xtask dist-windows
```

This produces `dist\BermudaPOS-Setup.exe` and `dist\BermudaPOS-Portable.exe`. The setup is a custom Material 3 installer with the app embedded. It starts with a language choice, installs per user (no admin), adds Start-menu and desktop shortcuts and an "Apps & features" entry, and includes an uninstaller. Updating keeps all data, and uninstalling keeps data unless you tick the box. Command-line flags: `--update` (silent, used by auto-update) and `--uninstall`.

**macOS:**

```
cargo build --release -p kasir && cargo xtask bundle-macos
```

This produces `dist/BermudaPOS-macOS.zip`, which contains `BermudaPOS.app`.

**Linux:** `cargo build --release -p kasir`. You need `libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libfontconfig-dev libvulkan-dev libssl-dev`.

**Portable:** each release also has `BermudaPOS-Portable.exe`, the app alone with no installer. It keeps its data in the same `%APPDATA%\BermudaPOS` folder.

**CI:** `.github/workflows/build.yml` builds the Windows installer and the macOS app on every push. Each push to `main` with a new `version` in `Cargo.toml` publishes release `v<version>` with `BermudaPOS-Setup.exe`, `BermudaPOS-Portable.exe` and `BermudaPOS-macOS.zip` (what auto-update looks for). To ship an update, bump `version` in `Cargo.toml` and `installer/Cargo.toml` and push.

**Tests:** `cargo test --lib` covers money, receipts and rendering, discounts, the printer transports, the payment signatures, the store, export and the config file.

## QRIS setup notes

- **Midtrans:** server key, and acquirer `gopay` (default) or `airpay shopee`.
- **DOKU:** client ID, secret key, your RSA private key (upload the matching public key in the DOKU dashboard), and merchant ID. Uses `/snap-adapter/b2b/v1.0/qr/qr-mpm-generate` and `qr-mpm-query`.
- **Netzme:** Netzme follows Bank Indonesia's SNAP standard, but its API docs aren't public. Fill in the base URLs, paths and channel ID from your Netzme onboarding. The request signing (RSA token plus HMAC-SHA512) follows SNAP.

Keys are stored in `settings.json` on this computer and are included in exported config files, so keep those files private.

## Licence

MIT. Bundled fonts: Roboto, Inter and JetBrains Mono (SIL OFL / Apache 2.0). Icons: Lucide (ISC). Licence texts are in `assets/`.
