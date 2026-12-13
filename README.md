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
- **Web dashboard (optional):** sign in from any browser with a username and password and do everything except selling: dashboard and sales with Excel export, items and prices, inventory (restock, stock counts, history), the receipt designer (templates, paper, logo, every element, live preview drawn by the POS's own renderer), every setting (store, POS look, money and tax, discounts, payments, printer with test print, images, web access) and backup / restore. Secret keys can be set from the web but are never sent back to it. Turning the dashboard off, its port and remote screen can only be changed in the POS, so you can't lock yourself out from the browser.
- **Kiosk mode:** fills the whole screen with no window frame (Settings → look, or from the web dashboard). F11 leaves fullscreen for a moment. "Open when the computer starts" adds the app to start-up (Windows Run key, macOS LaunchAgent, Linux autostart), per user.
- **Custom top bar:** a Chrome-style bar replaces the system title bar on Windows and macOS: the current page as a tab, web-dashboard and update status, a clock, and the window buttons (macOS keeps its traffic lights). Dragging, Snap and double-click to maximise work as usual.
- **Remote screen (optional, Windows and macOS):** see and control the POS computer from the web dashboard (screen capture with `xcap`, input with `enigo`, both pure-Rust bindings to the OS). Off by default and only switched on in the POS itself; the POS shows a red notice while someone is viewing. On macOS, allow the app under Screen Recording and Accessibility. It's a Material 3 web app written in Rust and compiled to WebAssembly, served by the POS itself on `127.0.0.1` only.
- **Cloudflare Tunnel, built in:** paste your tunnel token and domain in Settings and the dashboard is reachable at `https://your-domain`. The tunnel client is [libcfd](https://github.com/apersomany/libcfd) (Apache-2.0), a Rust port of `cloudflared`'s connector, built into the app, so nothing else is installed or run. It connects over HTTP/2 on TCP port 7844 (libcfd's QUIC mode needs the `ring` C/assembly crypto library, so it's left out).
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

This produces `dist\BermudaPOS-Setup.exe` and `dist\BermudaPOS-Portable.exe`. The setup is a custom Material 3 installer. The app is attached to it XZ-compressed (pure-Rust `lzma-rust2`) and unpacked during install, so the download is about a third of the size. The portable exe is not compressed. The app and installer are built in one cargo run, so shared crates compile once. It starts with a language choice, installs per user (no admin), adds Start-menu and desktop shortcuts and an "Apps & features" entry, and includes an uninstaller. Updating keeps all data, and uninstalling keeps data unless you tick the box. Command-line flags: `--update` (silent, used by auto-update) and `--uninstall`.

Both build commands first build the web dashboard (`cargo xtask web`), which needs `rustup target add wasm32-unknown-unknown` and `cargo install wasm-bindgen-cli --version 0.2.130`. A plain `cargo build` without it works too: the app then says the web dashboard isn't included.

**macOS:**

```
cargo xtask bundle-macos
```

This produces `dist/BermudaPOS-macOS.zip`, which contains `BermudaPOS.app`.

**Linux:** `cargo build --release -p kasir`. You need `libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libfontconfig-dev libvulkan-dev libssl-dev`.

**Portable:** each release also has `BermudaPOS-Portable.exe`, the app alone with no installer. It keeps its data in the same `%APPDATA%\BermudaPOS` folder.

**CI:** `.github/workflows/build.yml` builds the Windows installer and the macOS app on every push. Each push to `main` with a new `version` in `Cargo.toml` publishes release `v<version>` with `BermudaPOS-Setup.exe`, `BermudaPOS-Portable.exe` and `BermudaPOS-macOS.zip` (what auto-update looks for). To ship an update, bump `version` in `Cargo.toml` and `installer/Cargo.toml` and push.

**Tests:** `cargo test --lib` covers money, receipts and rendering, discounts, the printer transports, the payment signatures, the store, export, the config file, the web API (login, sessions, items, settings, export) and the tunnel glue (token parsing, status from libcfd's events, forwarding visitor requests to the dashboard).

**No C in the app:** encryption for HTTPS and the tunnel is rustls with RustCrypto's pure-Rust algorithms (`rustls-rustcrypto`), not ring, OpenSSL or the OS's TLS. The Windows icon and version info are written by our own Rust code (`winres/`) instead of Microsoft's resource compiler. `vendor/libcfd` is libcfd 0.4.0 with only its `ring` feature removed. One build-time exception remains on Windows: GPUI compiles its app manifest with the `embed-resource` helper. On Linux, GPUI also uses the system's FreeType, Fontconfig and Wayland libraries.

**Code layout:** everything is Rust. `src/` is the app, `web/` the WebAssembly dashboard, `installer/` the setup, `xtask/` the build helpers.

## Web dashboard setup

1. In Cloudflare Zero Trust → **Networks → Tunnels**, create a tunnel ("Cloudflared" type) and copy its token. You don't need to run the install command it shows.
2. In the tunnel's **Public hostnames**, add your domain (e.g. `pos.yourstore.com`) with service **HTTP** and URL `localhost:17865` (or the port set in the app).
3. In the POS: **Settings → Web dashboard (Cloudflare)**: set a username and password (8+ characters), paste the token, enter the domain, turn it on and **Save settings**. The status turns to *Online* when Cloudflare accepts the connection.

Without a token the dashboard still runs, but only at `http://localhost:17865` on that computer. Passwords are stored as PBKDF2-SHA256 hashes. Sessions use an HttpOnly, SameSite=Strict cookie, and failed logins are rate-limited. Payment API keys can't be seen or changed from the web.

## QRIS setup notes

- **Midtrans:** server key, and acquirer `gopay` (default) or `airpay shopee`.
- **DOKU:** client ID, secret key, your RSA private key (upload the matching public key in the DOKU dashboard), and merchant ID. Uses `/snap-adapter/b2b/v1.0/qr/qr-mpm-generate` and `qr-mpm-query`.
- **Netzme:** Netzme follows Bank Indonesia's SNAP standard, but its API docs aren't public. Fill in the base URLs, paths and channel ID from your Netzme onboarding. The request signing (RSA token plus HMAC-SHA512) follows SNAP.

Keys are stored in `settings.json` on this computer and are included in exported config files, so keep those files private.

## Licence

MIT. Bundled fonts: Roboto, Inter and JetBrains Mono (SIL OFL / Apache 2.0). Icons: Lucide (ISC). Licence texts are in `assets/`.
