//! Settings page: every POS setting except selling.

use leptos::prelude::*;
use leptos::task::spawn_local;
use serde_json::{Value, json};

use crate::cfg::{self, Cfg, Images};
use crate::{ApiError, api, ctx, icon};

#[component]
pub fn SettingsPage() -> impl IntoView {
    let x = ctx();
    let c: Cfg = RwSignal::new(None);
    let orig = RwSignal::new(None::<Value>);
    cfg::load(c, orig);
    let imgs = Images::new();
    view! {
        <div class="page">
            <div class="top"><h1 class="headline-m grow">{move || x.t("settings")}</h1></div>
            <Show when=move || c.with(|v| v.is_some()) fallback=|| view! { <div class="progress"></div> }>
                <div class="grid two-even">
                    <div class="grid" style="align-content:start">
                        <StoreCard c=c/>
                        <LookCard c=c imgs=imgs/>
                        <MoneyCard c=c/>
                        <DiscountCard c=c/>
                    </div>
                    <div class="grid" style="align-content:start">
                        <PaymentsCard c=c/>
                        <PrinterCard c=c/>
                        <WebCard c=c/>
                    </div>
                </div>
            </Show>
            <ImagesCard imgs=imgs/>
            <BackupCard reload=Callback::new(move |_| cfg::load(c, orig))/>
            <PasswordCard/>
            <cfg::SaveBar c=c orig=orig/>
        </div>
    }
}

#[component]
fn StoreCard(c: Cfg) -> impl IntoView {
    let x = ctx();
    view! {
        <div class="card">
            <h2 class="title-m">{move || x.t("store")}</h2>
            <div class="form">
                {cfg::text(c, "/store/name", "store_name")}
                {cfg::text(c, "/store/phone", "phone")}
                {cfg::text(c, "/store/address", "address")}
                {cfg::text(c, "/store/footer", "footer")}
            </div>
        </div>
    }
}

#[component]
fn LookCard(c: Cfg, imgs: Images) -> impl IntoView {
    let x = ctx();
    let header_logo = Memo::new(move |_| matches!(cfg::get(c, "/header").as_str(), Some("Logo") | Some("LogoAndText")));
    view! {
        <div class="card">
            <h2 class="title-m">{move || x.t("look")}</h2>
            <p class="body-s muted" style="margin:0">{move || x.t("look_hint")}</p>
            <div class="form">
                {cfg::select(c, "/language", "language", vec![("id", "Bahasa Indonesia"), ("en", "English")])}
                {cfg::select(c, "/header", "header", vec![("Text", "h_text"), ("Logo", "h_logo"), ("LogoAndText", "h_both"), ("Nothing", "h_none")])}
            </div>
            <Show when=move || header_logo.get()>{cfg::image_picker(c, "/header_logo", "header_logo", imgs)}</Show>
            {cfg::switch(c, "/dark_mode", "pos_dark")}
            {cfg::switch(c, "/kiosk", "kiosk")}
            {cfg::switch(c, "/autostart", "autostart")}
            {cfg::switch(c, "/sidebar_expanded", "sidebar_expanded")}
            {cfg::switch(c, "/auto_update", "auto_update")}
            {cfg::switch(c, "/inventory/block_out_of_stock", "block_oos")}
            <div class="switch-row">
                <span class="grow label-l">{move || x.t("tour")}</span>
                <button class="btn outlined" disabled=move || cfg::get(c, "/onboarded") == json!(false)
                    on:click=move |_| cfg::set(c, "/onboarded", json!(false))>
                    {move || x.t(if cfg::get(c, "/onboarded") == json!(false) { "tour_next" } else { "tour_replay" })}
                </button>
            </div>
        </div>
    }
}

#[component]
fn MoneyCard(c: Cfg) -> impl IntoView {
    let x = ctx();
    let decimals = move || cfg::get(c, "/currency/decimals").as_u64().unwrap_or(0).to_string();
    view! {
        <div class="card">
            <h2 class="title-m">{move || x.t("money")}</h2>
            <div class="form">
                {cfg::text(c, "/currency/symbol", "currency_symbol")}
                <div class="field">
                    <select prop:value=decimals on:change=move |e| cfg::set(c, "/currency/decimals", json!(event_target_value(&e).parse::<u8>().unwrap_or(0)))>
                        <option value="0">"0"</option>
                        <option value="2">"2"</option>
                    </select>
                    <label>{move || x.t("decimals")}</label>
                </div>
                {cfg::select(c, "/currency/separators", "separators", vec![("DotThousands", "1.000.000,00"), ("CommaThousands", "1,000,000.00")])}
                {cfg::text(c, "/tax/label", "tax_label")}
                {cfg::num(c, "/tax/percent", "tax_percent", false)}
            </div>
            {cfg::switch(c, "/tax/inclusive", "tax_inclusive")}
        </div>
    }
}

#[component]
fn DiscountCard(c: Cfg) -> impl IntoView {
    let x = ctx();
    let presets = move || {
        cfg::get(c, "/discounts/presets").as_array().map(|a| a.iter().map(cfg::text_of).collect::<Vec<_>>().join(", ")).unwrap_or_default()
    };
    view! {
        <div class="card">
            <h2 class="title-m">{move || x.t("discounts")}</h2>
            <div class="form">
                <div class="field">
                    <input prop:value=presets on:change=move |e| {
                        let v: Vec<f64> = event_target_value(&e).split([',', ' ', ';']).filter_map(|p| p.trim().trim_end_matches('%').replace(',', ".").parse().ok()).collect();
                        cfg::set(c, "/discounts/presets", json!(v));
                    }/>
                    <label>{move || x.t("discount_presets")}</label>
                </div>
                {cfg::num(c, "/discounts/max_pct", "max_discount", false)}
            </div>
        </div>
    }
}

#[component]
fn PaymentsCard(c: Cfg) -> impl IntoView {
    let x = ctx();
    // Memos: the sections below only rebuild when these change, not on every keystroke.
    let gw = Memo::new(move |_| cfg::get(c, "/payments/gateway").as_str().unwrap_or("None").to_string());
    let snap = move |k: &'static str| {
        let base = format!("/payments/{k}");
        let (cid, sec, key): (&'static str, &'static str, &'static str) = if k == "doku" {
            ("/payments/doku/client_id", "/payments/doku/client_secret", "/payments/doku/private_key_pem")
        } else {
            ("/payments/netzme/client_id", "/payments/netzme/client_secret", "/payments/netzme/private_key_pem")
        };
        view! {
            <div class="form">
                {cfg::text(c, cid, "client_id")}
                {cfg::secret(c, sec, "client_secret", false)}
                {cfg::text(c, format!("{base}/merchant_id"), "merchant_id")}
                {cfg::text(c, format!("{base}/terminal_id"), "terminal_id")}
                {cfg::text(c, format!("{base}/store_id"), "store_id")}
                {cfg::text(c, format!("{base}/postal_code"), "postal_code")}
                {cfg::text(c, format!("{base}/channel_id"), "channel_id")}
            </div>
            {cfg::secret(c, key, "private_key", true)}
            <details>
                <summary class="label-l">{move || x.t("advanced")}</summary>
                <div class="form" style="margin-top:16px">
                    {cfg::text(c, format!("{base}/sandbox_url"), "sandbox_url")}
                    {cfg::text(c, format!("{base}/production_url"), "production_url")}
                    {cfg::text(c, format!("{base}/token_path"), "token_path")}
                    {cfg::text(c, format!("{base}/generate_path"), "generate_path")}
                    {cfg::text(c, format!("{base}/query_path"), "query_path")}
                </div>
            </details>
        }
    };
    view! {
        <div class="card">
            <h2 class="title-m">{move || x.t("payments")}</h2>
            {cfg::switch(c, "/payments/cash_enabled", "cash_enabled")}
            <div class="form">
                {cfg::select(c, "/payments/gateway", "gateway", vec![("None", "none"), ("Doku", "DOKU"), ("Midtrans", "Midtrans"), ("Netzme", "Netzme")])}
                {cfg::num(c, "/payments/expiry_minutes", "expiry", true)}
            </div>
            <Show when=move || gw.get() != "None">
                {cfg::switch(c, "/payments/production", "production")}
            </Show>
            {move || match gw.get().as_str() {
                "Doku" => snap("doku").into_any(),
                "Netzme" => snap("netzme").into_any(),
                "Midtrans" => view! {
                    <div class="form">
                        {cfg::secret(c, "/payments/midtrans/server_key", "server_key", false)}
                        {cfg::select(c, "/payments/midtrans/acquirer", "acquirer", vec![("gopay", "GoPay"), ("airpay shopee", "ShopeePay")])}
                    </div>
                }.into_any(),
                _ => ().into_any(),
            }}
        </div>
    }
}

#[component]
fn PrinterCard(c: Cfg) -> impl IntoView {
    let x = ctx();
    let kind = Memo::new(move |_| cfg::get(c, "/printer/kind").as_str().unwrap_or("None").to_string());
    let printers = RwSignal::new(Vec::<String>::new());
    let testing = RwSignal::new(false);
    let load_printers = move || {
        spawn_local(async move {
            if let Ok(v) = api::get::<Vec<String>>("/api/printers").await {
                printers.set(v);
            }
        })
    };
    let test = move |_| {
        let Some(body) = c.get_untracked() else { return };
        testing.set(true);
        spawn_local(async move {
            match api::post::<Value>("/api/printer/test", &body).await {
                Ok(_) => x.toast(x.tu("test_sent")),
                Err(ApiError::Code(_, msg)) => x.toast(format!("{} {msg}", x.tu("print_failed"))),
                Err(e) => x.fail(e),
            }
            testing.set(false);
        });
    };
    view! {
        <div class="card">
            <h2 class="title-m">{move || x.t("printer")}</h2>
            <div class="form">
                {cfg::select(c, "/printer/kind", "printer_kind", vec![("None", "p_none"), ("Network", "p_network"), ("Device", "p_device"), ("System", "p_system")])}
                {move || match kind.get().as_str() {
                    "Network" => view! { {cfg::text(c, "/printer/host", "host")}{cfg::num(c, "/printer/port", "port", true)} }.into_any(),
                    "Device" => cfg::text_hint(c, "/printer/device_path", "device_path", Some("device_hint")).into_any(),
                    "System" => {
                        if printers.get_untracked().is_empty() { load_printers(); }
                        view! {
                            <div class="field">
                                <select prop:value=move || cfg::text_of(&cfg::get(c, "/printer/system_name"))
                                    on:change=move |e| cfg::set(c, "/printer/system_name", json!(event_target_value(&e)))>
                                    <option value="">{move || x.t("choose")}</option>
                                    {move || {
                                        let mut list = printers.get();
                                        let cur = cfg::text_of(&cfg::get(c, "/printer/system_name"));
                                        if !cur.is_empty() && !list.contains(&cur) { list.push(cur); }
                                        list.into_iter().map(|n| view! { <option value=n.clone()>{n.clone()}</option> }).collect_view()
                                    }}
                                </select>
                                <label>{move || x.t("system_printer")}</label>
                            </div>
                        }.into_any()
                    }
                    _ => ().into_any(),
                }}
            </div>
            <Show when=move || kind.get() != "None">
                <div class="form">
                    {cfg::num(c, "/printer/copies", "copies", true)}
                    {cfg::num(c, "/printer/feed_lines", "feed_lines", true)}
                </div>
                {cfg::switch(c, "/printer/auto_print", "auto_print")}
                {cfg::switch(c, "/printer/cut_paper", "cut_paper")}
                {cfg::switch(c, "/printer/open_drawer", "open_drawer")}
                <div style="display:flex;justify-content:flex-end">
                    <button class="btn tonal" disabled=move || testing.get() on:click=test>{icon("receipt-text")}{move || x.t("test_print")}</button>
                </div>
            </Show>
        </div>
    }
}

#[component]
fn WebCard(c: Cfg) -> impl IntoView {
    let x = ctx();
    view! {
        <div class="card">
            <h2 class="title-m">{move || x.t("web_access")}</h2>
            <div class="form">
                {cfg::text(c, "/remote/domain", "domain")}
            </div>
            {cfg::secret(c, "/remote/tunnel_token", "tunnel_token", false)}
            <p class="body-s muted" style="margin:0">{move || x.t("web_access_hint")}</p>
        </div>
    }
}

#[component]
fn ImagesCard(imgs: Images) -> impl IntoView {
    let x = ctx();
    let remove = move |name: String| {
        spawn_local(async move {
            match api::delete(&format!("/api/images/{name}")).await {
                Ok(_) => imgs.reload(),
                Err(e) => x.fail(e),
            }
        });
    };
    view! {
        <div class="card">
            <div style="display:flex;align-items:center;gap:16px">
                <h2 class="title-m grow" style="flex:1">{move || x.t("images")}</h2>
                <label class="btn tonal">
                    {icon("plus")}{move || x.t("upload")}
                    <input type="file" accept="image/*" hidden on:change=move |e| cfg::upload_file(&e, "/api/images".into(), move |r| match r {
                        Ok(_) => imgs.reload(),
                        Err(ApiError::Code(_, _)) => x.toast(x.tu("not_image")),
                        Err(e) => x.fail(e),
                    })/>
                </label>
            </div>
            <p class="body-s muted" style="margin:0">{move || x.t("images_hint")}</p>
            <div class="gallery">
                {move || {
                    let list = imgs.0.get();
                    if list.is_empty() { return view! { <div class="empty">{x.t("no_images")}</div> }.into_any(); }
                    list.into_iter().map(|n| {
                        let n2 = n.clone();
                        view! {
                            <div class="tile">
                                <img src=format!("/api/images/{n}") alt=n.clone()/>
                                <div class="body-s muted name">{n.clone()}</div>
                                <button class="btn icon text" title=move || x.t("delete") on:click=move |_| remove(n2.clone())>{icon("x")}</button>
                            </div>
                        }
                    }).collect_view().into_any()
                }}
            </div>
        </div>
    }
}

#[component]
fn BackupCard(reload: Callback<()>) -> impl IntoView {
    let x = ctx();
    let with_sales = RwSignal::new(false);
    let busy = RwSignal::new(false);
    view! {
        <div class="card">
            <h2 class="title-m">{move || x.t("backup")}</h2>
            <p class="body-s muted" style="margin:0">{move || x.t("backup_hint")}</p>
            <div class="switch-row">
                <span class="grow label-l">{move || x.t("import_sales")}</span>
                <button type="button" role="switch" class="switch" class:on=move || with_sales.get() on:click=move |_| with_sales.update(|v| *v = !*v)></button>
            </div>
            <div style="display:flex;gap:8px;justify-content:flex-end;flex-wrap:wrap">
                <a class="btn outlined" href="/api/backup" download="">{icon("download")}{move || x.t("export_config")}</a>
                <label class="btn tonal" class:disabled=move || busy.get()>
                    {icon("plus")}{move || x.t("import_config")}
                    <input type="file" accept=".posconfig,application/json" hidden on:change=move |e| {
                        busy.set(true);
                        let url = format!("/api/backup?sales={}", if with_sales.get_untracked() { 1 } else { 0 });
                        cfg::upload_file(&e, url, move |r| {
                            busy.set(false);
                            match r {
                                Ok(_) => { x.toast(x.tu("imported")); reload.run(()); }
                                Err(ApiError::Code(_, msg)) => x.toast(msg),
                                Err(e) => x.fail(e),
                            }
                        });
                    }/>
                </label>
            </div>
        </div>
    }
}

#[component]
fn PasswordCard() -> impl IntoView {
    let x = ctx();
    let username = RwSignal::new(x.me.get_untracked().map(|m| m.username).unwrap_or_default());
    let (cur, new, again) = (RwSignal::new(String::new()), RwSignal::new(String::new()), RwSignal::new(String::new()));
    let err = RwSignal::new(None::<&'static str>);
    let submit = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        err.set(None);
        if new.get_untracked().chars().count() < 8 {
            return err.set(Some(x.tu("password_short")));
        }
        if new.get_untracked() != again.get_untracked() {
            return err.set(Some(x.tu("password_mismatch")));
        }
        let body = json!({ "current": cur.get_untracked(), "new": new.get_untracked(), "username": username.get_untracked() });
        spawn_local(async move {
            match api::post::<Value>("/api/password", &body).await {
                Ok(_) => {
                    cur.set(String::new());
                    new.set(String::new());
                    again.set(String::new());
                    x.toast(x.tu("password_changed"));
                }
                Err(ApiError::Code(403, _)) => err.set(Some(x.tu("wrong_password"))),
                Err(e) => x.fail(e),
            }
        });
    };
    let pw = move |label: &'static str, sig: RwSignal<String>, ac: &'static str| {
        view! {
            <div class="field" class:err=move || err.get().is_some()>
                <input type="password" autocomplete=ac prop:value=move || sig.get() on:input=move |e| sig.set(event_target_value(&e))/>
                <label>{move || x.t(label)}</label>
            </div>
        }
    };
    view! {
        <form class="card" on:submit=submit>
            <h2 class="title-m">{move || x.t("account")}</h2>
            <div class="form">
                <div class="field">
                    <input autocomplete="username" prop:value=move || username.get() on:input=move |e| username.set(event_target_value(&e))/>
                    <label>{move || x.t("username")}</label>
                </div>
                {pw("current_password", cur, "current-password")}
                {pw("new_password", new, "new-password")}
                {pw("confirm_password", again, "new-password")}
            </div>
            {move || err.get().map(|e| view! { <span class="body-s error-text">{e}</span> })}
            <div style="display:flex;justify-content:flex-end">
                <button type="submit" class="btn tonal">{move || x.t("change_password")}</button>
            </div>
        </form>
    }
}
