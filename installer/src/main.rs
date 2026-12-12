//! BermudaPOS Setup: custom Material 3 installer / uninstaller / updater.
//!
//! * First screen: language (Bahasa Indonesia default, or English). The app
//!   starts in the language picked here.
//! * Installs per user into %LOCALAPPDATA%\Programs\BermudaPOS (no admin).
//! * Start-menu / desktop shortcuts, "Apps & features" entry with uninstaller.
//! * Never touches the app's data unless the uninstaller is asked to.
//! * `--uninstall`: uninstall. `--update`: silent update started by the app
//!   (keeps data and shortcuts, reopens the app).
//! * On macOS/Linux it runs as a preview (nothing is installed).
#![cfg_attr(windows, windows_subsystem = "windows")]

mod ops;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

pub const APP_NAME: &str = "BermudaPOS";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// The app, attached to the end of this setup program by `cargo xtask
/// dist-windows`: `[app.exe as XZ][unpacked size: u64][packed size: u64][PAYLOAD_MAGIC]`.
/// Empty for a plain `cargo build` (preview installer).
pub struct Payload {
    pub packed: Vec<u8>,
    pub size: u64,
    /// Length of the setup program without the attached app.
    pub stub_len: u64,
}

pub const PAYLOAD_MAGIC: &[u8; 8] = b"BPOSAPP1";

pub fn payload() -> &'static Payload {
    static P: std::sync::OnceLock<Payload> = std::sync::OnceLock::new();
    P.get_or_init(|| read_payload().unwrap_or(Payload { packed: vec![], size: 0, stub_len: 0 }))
}

fn read_payload() -> Option<Payload> {
    read_payload_from(&std::env::current_exe().ok()?)
}

fn read_payload_from(path: &std::path::Path) -> Option<Payload> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    if len < 24 {
        return None;
    }
    let mut footer = [0u8; 24];
    f.seek(SeekFrom::Start(len - 24)).ok()?;
    f.read_exact(&mut footer).ok()?;
    if &footer[16..] != PAYLOAD_MAGIC {
        return None;
    }
    let size = u64::from_le_bytes(footer[0..8].try_into().ok()?);
    let packed_len = u64::from_le_bytes(footer[8..16].try_into().ok()?);
    let stub_len = len.checked_sub(24 + packed_len)?;
    let mut packed = vec![0u8; packed_len as usize];
    f.seek(SeekFrom::Start(stub_len)).ok()?;
    f.read_exact(&mut packed).ok()?;
    Some(Payload { packed, size, stub_len })
}
static ICON: &[u8] = include_bytes!("../../assets/icon/icon-256.png");

fn hex(c: u32) -> Hsla {
    rgb(c).into()
}

// Material 3 dark scheme (blue seed), same as the app.
const SURFACE: u32 = 0x111318;
const SURFACE_HIGH: u32 = 0x282a2f;
const SURFACE_LOW: u32 = 0x191c20;
const ON_SURFACE: u32 = 0xe2e2e9;
const ON_SURFACE_VAR: u32 = 0xc4c6d0;
const OUTLINE: u32 = 0x8e9099;
const OUTLINE_VAR: u32 = 0x44474e;
const PRIMARY: u32 = 0xaac7ff;
const ON_PRIMARY: u32 = 0x0a305f;
const SECONDARY_CONTAINER: u32 = 0x3e4759;
const ON_SECONDARY_CONTAINER: u32 = 0xdae2f9;
const PRIMARY_CONTAINER: u32 = 0x284777;
const ERROR: u32 = 0xffb4ab;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Lang {
    Id,
    En,
}

/// Installer text in both languages.
fn t(l: Lang, en: &str) -> &str {
    if l == Lang::En {
        return en;
    }
    match en {
        "Choose your language" => "Pilih bahasa",
        "You can change it later in the app's Settings." => "Bisa diubah nanti di Pengaturan aplikasi.",
        "Continue" => "Lanjut",
        "Install" => "Pasang",
        "Uninstall" => "Copot",
        "Options" => "Opsi",
        "Back" => "Kembali",
        "Close" => "Tutup",
        "Finish" => "Selesai",
        "Try again" => "Coba lagi",
        "Install options" => "Opsi pemasangan",
        "Uninstall options" => "Opsi pencopotan",
        "Install location" => "Lokasi pemasangan",
        "Browse…" => "Telusuri…",
        "Add to Start menu" => "Tambahkan ke menu Start",
        "Create a desktop shortcut" => "Buat pintasan di desktop",
        "Open the app when setup finishes" => "Buka aplikasi setelah selesai",
        "No administrator rights needed. Your data stays in your user profile and is kept across updates." => "Tidak perlu hak administrator. Data Anda tersimpan di profil pengguna dan tetap aman saat pembaruan.",
        "Also delete my data (items, sales, settings)" => "Hapus juga data saya (item, penjualan, pengaturan)",
        "Your sales history will be gone for good. Export a config file first if you might need it." => "Riwayat penjualan akan hilang selamanya. Ekspor file konfigurasi dulu jika mungkin dibutuhkan.",
        "A fast, simple point of sale for your counter." => "Aplikasi kasir yang cepat dan sederhana.",
        "An earlier version is installed. This updates it and keeps all your data." => "Versi sebelumnya sudah terpasang. Ini akan memperbaruinya dan menyimpan semua data Anda.",
        "This removes the app and its shortcuts. Your sales, items and settings are kept unless you choose otherwise." => "Ini menghapus aplikasi dan pintasannya. Penjualan, item, dan pengaturan tetap disimpan kecuali Anda memilih lain.",
        "Installing…" => "Memasang…",
        "Updating…" => "Memperbarui…",
        "Uninstalling…" => "Mencopot…",
        "You're all set" => "Semua siap",
        "is installed." => "sudah terpasang.",
        "Open it now" => "Buka sekarang",
        "Uninstalled" => "Sudah dicopot",
        "The app and its data were removed." => "Aplikasi dan datanya sudah dihapus.",
        "The app was removed. Your data is still on this PC if you reinstall." => "Aplikasi sudah dihapus. Data Anda masih ada di PC ini jika dipasang ulang.",
        "Something went wrong" => "Terjadi kesalahan",
        "Preview build: no app inside this installer." => "Build pratinjau: tidak ada aplikasi di dalam installer ini.",
        "Version" => "Versi",
        "Setup" => "Penyiapan",
        // progress steps from ops.rs
        "Closing the app if it's open…" => "Menutup aplikasi jika terbuka…",
        "Preparing folder…" => "Menyiapkan folder…",
        "Copying files…" => "Menyalin file…",
        "Creating shortcuts…" => "Membuat pintasan…",
        "Registering with Windows…" => "Mendaftarkan ke Windows…",
        "Registering…" => "Mendaftarkan…",
        "Removing shortcuts…" => "Menghapus pintasan…",
        "Removing the app…" => "Menghapus aplikasi…",
        "Removing from Apps & features…" => "Menghapus dari Aplikasi & fitur…",
        "Deleting your data…" => "Menghapus data Anda…",
        "Cleaning up…" => "Membersihkan…",
        "Done" => "Selesai",
        other => other,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Language,
    Welcome,
    Options,
    Working,
    Done,
    Failed,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Install,
    Uninstall,
    Update,
}

struct Setup {
    mode: Mode,
    lang: Lang,
    step: Step,
    dir: Entity<InputState>,
    desktop: bool,
    start_menu: bool,
    launch: bool,
    remove_data: bool,
    progress: f32,
    status: String,
    error: String,
    icon: Arc<Image>,
}

impl Setup {
    fn new(mode: Mode, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let default_dir = ops::installed_dir().unwrap_or_else(ops::default_dir);
        let dir = cx.new(|cx| InputState::new(window, cx).default_value(default_dir.display().to_string()));
        let lang = std::fs::read_to_string(ops::data_dir().join("language.txt"))
            .map(|s| if s.trim() == "en" { Lang::En } else { Lang::Id })
            .unwrap_or(Lang::Id);
        let mut s = Setup {
            mode,
            lang,
            step: if mode == Mode::Install { Step::Language } else { Step::Welcome },
            dir,
            desktop: true,
            start_menu: true,
            launch: true,
            remove_data: false,
            progress: 0.0,
            status: String::new(),
            error: String::new(),
            icon: Arc::new(Image::from_bytes(ImageFormat::Png, ICON.to_vec())),
        };
        if mode == Mode::Update {
            s.run(cx);
        }
        s
    }

    fn tr<'a>(&self, en: &'a str) -> &'a str {
        t(self.lang, en)
    }

    fn target(&self, cx: &App) -> PathBuf {
        PathBuf::from(self.dir.read(cx).value().trim().to_string())
    }

    fn run(&mut self, cx: &mut Context<Self>) {
        self.step = Step::Working;
        self.progress = 0.0;
        let (tx, rx) = std::sync::mpsc::channel::<ops::Progress>();
        let mode = self.mode;
        let opts = ops::Options {
            language: if self.lang == Lang::En { "en".into() } else { "id".into() },
            update: mode == Mode::Update,
            dir: self.target(cx),
            desktop: self.desktop,
            start_menu: self.start_menu,
            remove_data: self.remove_data,
        };
        std::thread::spawn(move || {
            let r = if mode == Mode::Uninstall { ops::uninstall(&opts, &tx) } else { ops::install(&opts, &tx) };
            let _ = tx.send(ops::Progress::Finished(r.map_err(|e| format!("{e:#}"))));
        });
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(40)).await;
                let mut finished = false;
                let alive = this.update(cx, |this, cx| {
                    while let Ok(msg) = rx.try_recv() {
                        match msg {
                            ops::Progress::Step(p, s) => {
                                this.progress = p;
                                this.status = s;
                            }
                            ops::Progress::Finished(Ok(())) => {
                                this.progress = 1.0;
                                this.step = Step::Done;
                                finished = true;
                                if this.mode == Mode::Update {
                                    // Silent update: reopen the app and go.
                                    this.launch = true;
                                    this.finish(cx);
                                }
                            }
                            ops::Progress::Finished(Err(e)) => {
                                this.error = e;
                                this.step = Step::Failed;
                                finished = true;
                            }
                        }
                    }
                    cx.notify();
                });
                if finished || alive.is_err() {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    fn finish(&mut self, cx: &mut Context<Self>) {
        if self.mode != Mode::Uninstall && self.launch {
            ops::launch(&self.target(cx));
        }
        if self.mode == Mode::Uninstall {
            ops::schedule_self_delete(&self.target(cx));
        }
        cx.quit();
    }
}

fn filled_btn(id: &'static str, label: &str) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(40.))
        .px_6()
        .rounded_full()
        .bg(hex(PRIMARY))
        .text_color(hex(ON_PRIMARY))
        .text_sm()
        .font_weight(FontWeight::MEDIUM)
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|d| d.shadow_md())
        .active(|d| d.opacity(0.88))
        .child(label.to_string())
}

fn outlined_btn(id: &'static str, label: &str) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(40.))
        .px_6()
        .rounded_full()
        .border_1()
        .border_color(hex(OUTLINE))
        .text_color(hex(PRIMARY))
        .text_sm()
        .font_weight(FontWeight::MEDIUM)
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|d| d.bg(hex(PRIMARY).opacity(0.08)))
        .child(label.to_string())
}

impl Render for Setup {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let fg = hex(ON_SURFACE);
        let muted = hex(ON_SURFACE_VAR);
        let verb = if self.mode == Mode::Uninstall { self.tr("Uninstall") } else { self.tr("Install") };

        let header = h_flex()
            .h(px(48.))
            .px_4()
            .gap_3()
            .window_control_area(WindowControlArea::Drag)
            .child(img(self.icon.clone()).size(px(20.)))
            .child(div().text_sm().text_color(muted).child(format!("{APP_NAME} {}", self.tr("Setup"))))
            .child(div().flex_1())
            .child(
                div()
                    .id("close")
                    .size(px(32.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(muted)
                    .cursor_pointer()
                    .hover(|d| d.bg(fg.opacity(0.08)))
                    .when(self.step != Step::Working, |d| d.on_click(cx.listener(|_, _, _, cx| cx.quit())))
                    .child("✕"),
            );

        let hero = |title: String, sub: String| {
            v_flex()
                .items_center()
                .gap_3()
                .child(img(self.icon.clone()).size(px(96.)))
                .child(div().text_size(px(28.)).child(title))
                .child(div().text_color(muted).text_sm().text_center().max_w(px(460.)).child(sub))
        };

        let body = match self.step {
            Step::Language => {
                let card = |id: &'static str, title: &'static str, on: bool, l: Lang| {
                    h_flex()
                        .id(id)
                        .w(px(380.))
                        .p_4()
                        .gap_4()
                        .rounded_2xl()
                        .border_1()
                        .cursor_pointer()
                        .when(on, |d| d.bg(hex(SECONDARY_CONTAINER)).border_color(hex(SECONDARY_CONTAINER)).text_color(hex(ON_SECONDARY_CONTAINER)))
                        .when(!on, |d| d.border_color(hex(OUTLINE)).hover(|d| d.bg(fg.opacity(0.06))))
                        .child(
                            div()
                                .size(px(20.))
                                .rounded_full()
                                .border_2()
                                .border_color(hex(if on { PRIMARY } else { OUTLINE }))
                                .flex()
                                .items_center()
                                .justify_center()
                                .when(on, |d| d.child(div().size(px(10.)).rounded_full().bg(hex(PRIMARY)))),
                        )
                        .child(div().font_weight(FontWeight::MEDIUM).child(title))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.lang = l;
                            cx.notify();
                        }))
                };
                v_flex()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .child(img(self.icon.clone()).size(px(72.)))
                    .child(div().text_size(px(26.)).child(self.tr("Choose your language")))
                    .child(div().text_sm().text_color(muted).pb_3().child(self.tr("You can change it later in the app's Settings.")))
                    .child(card("l-id", "Bahasa Indonesia", self.lang == Lang::Id, Lang::Id))
                    .child(card("l-en", "English", self.lang == Lang::En, Lang::En))
                    .child(div().pt_4().child(filled_btn("lang-next", self.tr("Continue")).w(px(200.)).on_click(cx.listener(|this, _, _, cx| {
                        this.step = Step::Welcome;
                        cx.notify();
                    }))))
                    .into_any_element()
            }
            Step::Welcome => v_flex()
                .flex_1()
                .items_center()
                .justify_center()
                .gap_8()
                .child(hero(
                    if self.mode == Mode::Uninstall { format!("{} {APP_NAME}", self.tr("Uninstall")) } else { APP_NAME.to_string() },
                    if self.mode == Mode::Uninstall {
                        self.tr("This removes the app and its shortcuts. Your sales, items and settings are kept unless you choose otherwise.").into()
                    } else if ops::installed_dir().is_some() {
                        format!("{} {VERSION}. {}", self.tr("Version"), self.tr("An earlier version is installed. This updates it and keeps all your data."))
                    } else {
                        format!("{} {VERSION}. {}", self.tr("Version"), self.tr("A fast, simple point of sale for your counter."))
                    },
                ))
                .child(
                    h_flex()
                        .gap_3()
                        .when(self.mode == Mode::Install, |d| {
                            d.child(outlined_btn("back0", self.tr("Back")).on_click(cx.listener(|this, _, _, cx| {
                                this.step = Step::Language;
                                cx.notify();
                            })))
                        })
                        .child(outlined_btn("opts", self.tr("Options")).on_click(cx.listener(|this, _, _, cx| {
                            this.step = Step::Options;
                            cx.notify();
                        })))
                        .child(filled_btn("go", verb).w(px(180.)).on_click(cx.listener(|this, _, _, cx| this.run(cx)))),
                )
                .when(payload().packed.is_empty() && self.mode != Mode::Uninstall, |d| {
                    d.child(div().text_xs().text_color(hex(0xf5c26b)).child(self.tr("Preview build: no app inside this installer.").to_string()))
                })
                .into_any_element(),
            Step::Options => {
                let lang = self.lang;
                let toggle = |id: &'static str, label: &'static str, on: bool, f: fn(&mut Setup, bool)| {
                    Switch::new(id).label(t(lang, label).to_string()).checked(on).on_click(cx.listener(move |this, v: &bool, _, cx| {
                        f(this, *v);
                        cx.notify();
                    }))
                };
                let uninstall = self.mode == Mode::Uninstall;
                v_flex()
                    .flex_1()
                    .px_10()
                    .py_4()
                    .gap_5()
                    .child(div().text_size(px(24.)).child(if uninstall { self.tr("Uninstall options").to_string() } else { self.tr("Install options").to_string() }))
                    .when(!uninstall, |d| {
                        d.child(
                            v_flex()
                                .gap_2()
                                .child(div().text_sm().text_color(muted).child(self.tr("Install location").to_string()))
                                .child(
                                    h_flex()
                                        .gap_2()
                                        .child(div().flex_1().child(Input::new(&self.dir)))
                                        .child(outlined_btn("browse", self.tr("Browse…")).h(px(36.)).on_click(cx.listener(|_, _, window, cx| {
                                            let rx = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: None });
                                            cx.spawn_in(window, async move |this, cx| {
                                                let Ok(Ok(Some(paths))) = rx.await else { return };
                                                let Some(dir) = paths.into_iter().next() else { return };
                                                let _ = this.update_in(cx, |this, window, cx| {
                                                    let v = dir.join(APP_NAME).display().to_string();
                                                    this.dir.update(cx, |s, cx| s.set_value(v, window, cx));
                                                });
                                            })
                                            .detach();
                                        }))),
                                ),
                        )
                        .child(
                            v_flex()
                                .gap_3()
                                .p_4()
                                .rounded_2xl()
                                .bg(hex(SURFACE_LOW))
                                .child(toggle("sm", "Add to Start menu", self.start_menu, |s, v| s.start_menu = v))
                                .child(toggle("dt", "Create a desktop shortcut", self.desktop, |s, v| s.desktop = v))
                                .child(toggle("ln", "Open the app when setup finishes", self.launch, |s, v| s.launch = v)),
                        )
                        .child(div().text_xs().text_color(muted).child(self.tr("No administrator rights needed. Your data stays in your user profile and is kept across updates.").to_string()))
                    })
                    .when(uninstall, |d| {
                        d.child(
                            v_flex()
                                .gap_3()
                                .p_4()
                                .rounded_2xl()
                                .bg(hex(SURFACE_LOW))
                                .child(toggle("rd", "Also delete my data (items, sales, settings)", self.remove_data, |s, v| s.remove_data = v)),
                        )
                        .when(self.remove_data, |d| {
                            d.child(div().text_sm().text_color(hex(ERROR)).child(self.tr("Your sales history will be gone for good. Export a config file first if you might need it.").to_string()))
                        })
                    })
                    .child(div().flex_1())
                    .child(
                        h_flex()
                            .justify_end()
                            .gap_3()
                            .child(outlined_btn("back", self.tr("Back")).on_click(cx.listener(|this, _, _, cx| {
                                this.step = Step::Welcome;
                                cx.notify();
                            })))
                            .child(filled_btn("go2", verb).w(px(160.)).on_click(cx.listener(|this, _, _, cx| this.run(cx)))),
                    )
                    .into_any_element()
            }
            Step::Working => {
                let title = match self.mode {
                    Mode::Install => self.tr("Installing…"),
                    Mode::Update => self.tr("Updating…"),
                    Mode::Uninstall => self.tr("Uninstalling…"),
                };
                let status = t(self.lang, &self.status).to_string();
                v_flex()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap_6()
                    .child(hero(title.into(), status))
                    .child(
                        div()
                            .w(px(360.))
                            .h(px(4.))
                            .rounded_full()
                            .bg(hex(PRIMARY_CONTAINER))
                            .child(div().h_full().rounded_full().bg(hex(PRIMARY)).w(px(360. * self.progress.clamp(0.02, 1.0)))),
                    )
                    .into_any_element()
            }
            Step::Done => {
                let uninstall = self.mode == Mode::Uninstall;
                v_flex()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap_8()
                    .child(hero(
                        if uninstall { self.tr("Uninstalled").into() } else { self.tr("You're all set").into() },
                        if uninstall {
                            if self.remove_data { self.tr("The app and its data were removed.").into() } else { self.tr("The app was removed. Your data is still on this PC if you reinstall.").into() }
                        } else {
                            format!("{APP_NAME} {}", self.tr("is installed."))
                        },
                    ))
                    .when(!uninstall, |d| {
                        d.child(Switch::new("ln2").label(self.tr("Open it now").to_string()).checked(self.launch).on_click(cx.listener(|this, v: &bool, _, cx| {
                            this.launch = *v;
                            cx.notify();
                        })))
                    })
                    .child(filled_btn("finish", self.tr("Finish")).w(px(200.)).on_click(cx.listener(|this, _, _, cx| this.finish(cx))))
                    .into_any_element()
            }
            Step::Failed => v_flex()
                .flex_1()
                .items_center()
                .justify_center()
                .gap_6()
                .child(hero(self.tr("Something went wrong").into(), self.error.clone()))
                .child(
                    h_flex()
                        .gap_3()
                        .child(outlined_btn("quit", self.tr("Close")).on_click(cx.listener(|_, _, _, cx| cx.quit())))
                        .child(filled_btn("retry", self.tr("Try again")).w(px(160.)).on_click(cx.listener(|this, _, _, cx| this.run(cx)))),
                )
                .into_any_element(),
        };

        v_flex()
            .size_full()
            .bg(hex(SURFACE))
            .text_color(fg)
            .font_family("Roboto")
            .border_1()
            .border_color(hex(OUTLINE_VAR))
            .child(header)
            .child(div().flex_1().min_h_0().mx_3().mb_3().rounded_3xl().bg(hex(SURFACE_HIGH)).flex().flex_col().child(body))
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mode = if args.iter().any(|a| a == "--uninstall") {
        Mode::Uninstall
    } else if args.iter().any(|a| a == "--update") {
        Mode::Update
    } else {
        Mode::Install
    };
    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        let _ = cx.text_system().add_fonts(vec![
            std::borrow::Cow::Borrowed(include_bytes!("../../assets/fonts/Roboto-Regular.ttf").as_slice()),
            std::borrow::Cow::Borrowed(include_bytes!("../../assets/fonts/Roboto-Medium.ttf").as_slice()),
        ]);
        gpui_kit::component::Theme::change(gpui_kit::component::ThemeMode::Dark, None, cx);
        {
            let th = gpui_kit::component::Theme::global_mut(cx);
            let a: Hsla = rgb(PRIMARY).into();
            th.primary = a;
            th.tokens.primary = a.into();
            th.primary_foreground = rgb(ON_PRIMARY).into();
            th.tokens.primary_foreground = th.primary_foreground.into();
            th.ring = a;
            th.tokens.ring = a.into();
            th.switch = rgb(0x33353a).into();
            th.tokens.switch = th.switch.into();
            th.input = rgb(OUTLINE).into();
            th.tokens.input = th.input.into();
            th.radius = px(12.);
        }
        let (w, h) = if mode == Mode::Update { (480., 360.) } else { (720., 520.) };
        let bounds = Bounds::centered(None, size(px(w), px(h)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some(format!("{APP_NAME} Setup").into()),
                appears_transparent: true,
                traffic_light_position: Some(point(px(14.), px(16.))),
            }),
            is_resizable: false,
            window_decorations: Some(WindowDecorations::Client),
            app_id: Some("bermudapos-setup".into()),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, move |window, cx| cx.new(|cx| Setup::new(mode, window, cx))).detach_and_log_err(cx);
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        cx.activate(true);
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_attached_payload() {
        use std::io::Read;
        let dir = std::env::temp_dir().join(format!("bpos-setup-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let app = b"hello app ".repeat(1000);
        // Same bytes the installer would get from `cargo xtask dist-windows`, made with the xz tool.
        let raw = dir.join("app.bin");
        std::fs::write(&raw, &app).unwrap();
        let ok = std::process::Command::new("xz").args(["-k", "-f", "-6"]).arg(&raw).status();
        if !matches!(ok, Ok(s) if s.success()) {
            eprintln!("xz not installed; skipping");
            return;
        }
        let packed = std::fs::read(dir.join("app.bin.xz")).unwrap();
        let mut setup = b"MZ-stub".to_vec();
        setup.extend_from_slice(&packed);
        setup.extend_from_slice(&(app.len() as u64).to_le_bytes());
        setup.extend_from_slice(&(packed.len() as u64).to_le_bytes());
        setup.extend_from_slice(super::PAYLOAD_MAGIC);
        let path = dir.join("setup.exe");
        std::fs::write(&path, &setup).unwrap();
        let p = super::read_payload_from(&path).unwrap();
        assert_eq!((p.size, p.stub_len), (app.len() as u64, 7));
        let mut out = vec![];
        lzma_rust2::XzReader::new(&p.packed[..], false).read_to_end(&mut out).unwrap();
        assert_eq!(out, app);
        std::fs::write(&path, b"MZ-no-payload-here-at-all-xxxxxxxx").unwrap();
        assert!(super::read_payload_from(&path).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
