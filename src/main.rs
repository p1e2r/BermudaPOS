// Hide the console window on Windows release builds.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod assets;
mod ui;

use gpui_kit::*;

fn main() {
    kasir::tls::init();
    let dir = kasir::store::data_dir();
    // Language first, so first-run defaults (receipt labels etc.) come out in it.
    kasir::i18n::set_lang(kasir::i18n::Lang::from_code(&kasir::store::initial_language(&dir)));
    let store = kasir::store::Store::open(dir);
    kasir::i18n::set_lang(kasir::i18n::Lang::from_code(&store.settings.language));
    let dark = store.settings.dark_mode;

    gpui_kit::application().with_assets(assets::AppAssets).run(move |cx| {
        gpui_kit::init(cx);
        // Bundle Inter so the app looks the same on every PC.
        let _ = cx.text_system().add_fonts(vec![
            std::borrow::Cow::Borrowed(include_bytes!("../assets/fonts/Roboto-Regular.ttf").as_slice()),
            std::borrow::Cow::Borrowed(include_bytes!("../assets/fonts/Roboto-Medium.ttf").as_slice()),
            std::borrow::Cow::Borrowed(include_bytes!("../assets/fonts/Roboto-Bold.ttf").as_slice()),
        ]);
        ui::apply_theme(dark, None, cx);
        cx.bind_keys([KeyBinding::new("f11", ui::ToggleFullscreen, None)]);

        let bounds = Bounds::centered(None, size(px(1320.), px(840.)), cx);
        let options = WindowOptions {
            window_bounds: Some(if store.settings.kiosk { WindowBounds::Fullscreen(bounds) } else { WindowBounds::Windowed(bounds) }),
            window_min_size: Some(size(px(1000.), px(660.))),
            // Our own Chrome-style top bar replaces the system title bar
            // (Windows, macOS; Linux keeps its own unless KASIR_CUSTOM_TITLEBAR is set).
            titlebar: Some(TitlebarOptions {
                title: Some(store.settings.store.name.clone().into()),
                appears_transparent: ui::custom_titlebar(),
                traffic_light_position: Some(point(px(14.), px(13.))),
            }),
            window_decorations: Some(if ui::custom_titlebar() { WindowDecorations::Client } else { WindowDecorations::Server }),
            app_id: Some("bermudapos".into()),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, move |window, cx| cx.new(|cx| ui::Kasir::new(store, window, cx)))
            .detach_and_log_err(cx);
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        cx.activate(true);
    });
}
