//! BermudaPOS web dashboard: Material Design 3, written in Rust (Leptos),
//! compiled to WebAssembly and served by the POS itself.

mod api;
mod i18n;
mod icons;
mod style;

use api::{ApiError, Currency, Dashboard, Item, Me, Settings};
use leptos::prelude::*;
use leptos::task::spawn_local;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(start)]
pub fn start() {
    let doc = document();
    if let Ok(style) = doc.create_element("style") {
        style.set_text_content(Some(style::CSS));
        if let Some(head) = doc.head() {
            let _ = head.append_child(&style);
        }
    }
    apply_theme(initial_dark());
    leptos::mount::mount_to_body(App);
}

// ------------------------------------------------------------------ app state

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Page {
    Dashboard,
    Items,
    Sales,
    Settings,
}

impl Page {
    const ALL: [Page; 4] = [Page::Dashboard, Page::Items, Page::Sales, Page::Settings];
    fn key(self) -> &'static str {
        match self {
            Page::Dashboard => "dashboard",
            Page::Items => "items",
            Page::Sales => "sales",
            Page::Settings => "settings",
        }
    }
    fn icon(self) -> &'static str {
        match self {
            Page::Dashboard => "layout-dashboard",
            Page::Items => "package",
            Page::Sales => "receipt-text",
            Page::Settings => "settings",
        }
    }
    fn from_hash(h: &str) -> Page {
        Page::ALL.into_iter().find(|p| h.trim_start_matches('#') == p.key()).unwrap_or(Page::Dashboard)
    }
}

#[derive(Clone, Copy)]
struct Ctx {
    me: RwSignal<Option<Me>>,
    lang: RwSignal<String>,
    snack: RwSignal<Option<String>>,
    dark: RwSignal<bool>,
}

impl Ctx {
    fn t(&self, key: &str) -> &'static str {
        i18n::t(&self.lang.get(), key)
    }
    fn tu(&self, key: &str) -> &'static str {
        i18n::t(&self.lang.get_untracked(), key)
    }
    fn toast(&self, msg: impl Into<String>) {
        let msg = msg.into();
        self.snack.set(Some(msg.clone()));
        let snack = self.snack;
        spawn_local(async move {
            gloo_timers::future::TimeoutFuture::new(3500).await;
            if snack.get_untracked().as_deref() == Some(msg.as_str()) {
                snack.set(None);
            }
        });
    }
    fn currency(&self) -> Currency {
        self.me.get().map(|m| m.currency).unwrap_or_default()
    }
    /// Handle an API error: back to sign-in, or a message.
    fn fail(&self, e: ApiError) {
        match e {
            ApiError::Login => self.me.set(None),
            ApiError::Network => self.toast(self.tu("offline")),
            ApiError::Code(_, code) => {
                let msg = match code.as_str() {
                    "name_required" => self.tu("name_required"),
                    "wrong_password" => self.tu("wrong_password"),
                    "password_too_short" => self.tu("password_short"),
                    _ => self.tu("error"),
                };
                self.toast(msg);
            }
        }
    }
}

fn ctx() -> Ctx {
    expect_context::<Ctx>()
}

fn initial_dark() -> bool {
    let w = window();
    if let Ok(Some(s)) = w.local_storage() {
        if let Ok(Some(v)) = s.get_item("theme") {
            return v == "dark";
        }
    }
    w.match_media("(prefers-color-scheme: dark)").ok().flatten().is_some_and(|m| m.matches())
}

fn apply_theme(dark: bool) {
    if let Some(root) = document().document_element() {
        let _ = root.set_attribute("class", if dark { "dark" } else { "" });
    }
}

fn icon(name: &'static str) -> impl IntoView {
    view! { <svg class="i" viewBox="0 0 24 24" inner_html=icons::svg(name)></svg> }
}

// ------------------------------------------------------------------ root

#[component]
fn App() -> impl IntoView {
    let c = Ctx { me: RwSignal::new(None), lang: RwSignal::new("id".into()), snack: RwSignal::new(None), dark: RwSignal::new(initial_dark()) };
    provide_context(c);
    let checked = RwSignal::new(false);
    spawn_local(async move {
        if let Ok(me) = api::get::<Me>("/api/me").await {
            c.lang.set(me.language.clone());
            c.me.set(Some(me));
        }
        checked.set(true);
    });
    view! {
        <Show when=move || checked.get() fallback=|| view! { <div class="progress" style="position:fixed;top:0;left:0;right:0"></div> }>
            <Show when=move || c.me.get().is_some() fallback=|| view! { <Login/> }>
                <Shell/>
            </Show>
        </Show>
        {move || c.snack.get().map(|m| view! { <div class="snackbar" role="status">{m}</div> })}
    }
}

#[component]
fn Login() -> impl IntoView {
    let c = ctx();
    let user = RwSignal::new(String::new());
    let pass = RwSignal::new(String::new());
    let busy = RwSignal::new(false);
    let err = RwSignal::new(None::<&'static str>);
    let submit = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        busy.set(true);
        err.set(None);
        spawn_local(async move {
            let body = serde_json::json!({ "username": user.get_untracked(), "password": pass.get_untracked() });
            match api::post::<serde_json::Value>("/api/login", &body).await {
                Ok(_) => match api::get::<Me>("/api/me").await {
                    Ok(me) => {
                        c.lang.set(me.language.clone());
                        c.me.set(Some(me));
                    }
                    Err(_) => err.set(Some(c.tu("offline"))),
                },
                Err(ApiError::Code(429, _)) => err.set(Some(c.tu("too_many"))),
                Err(ApiError::Code(401, _)) => err.set(Some(c.tu("wrong_login"))),
                Err(_) => err.set(Some(c.tu("offline"))),
            }
            busy.set(false);
        });
    };
    view! {
        <div class="login">
            <form class="card" on:submit=submit>
                <div>
                    <h1 class="headline-s">{move || c.t("sign_in")}</h1>
                    <p class="muted" style="margin:8px 0 0">{move || c.t("sign_in_hint")}</p>
                </div>
                <div class="field" class:err=move || err.get().is_some()>
                    <input autocomplete="username" required prop:value=move || user.get() on:input=move |e| user.set(event_target_value(&e))/>
                    <label>{move || c.t("username")}</label>
                </div>
                <div class="field" class:err=move || err.get().is_some()>
                    <input type="password" autocomplete="current-password" required prop:value=move || pass.get() on:input=move |e| pass.set(event_target_value(&e))/>
                    <label>{move || c.t("password")}</label>
                    {move || err.get().map(|e| view! { <span class="support">{e}</span> })}
                </div>
                <button class="btn filled" type="submit" disabled=move || busy.get()>{move || c.t("sign_in")}</button>
                <Show when=move || busy.get()><div class="progress"></div></Show>
            </form>
        </div>
    }
}

#[component]
fn Shell() -> impl IntoView {
    let c = ctx();
    let page = RwSignal::new(Page::from_hash(&window().location().hash().unwrap_or_default()));
    Effect::new(move |_| {
        let _ = window().location().set_hash(page.get().key());
    });
    Effect::new(move |_| {
        let d = c.dark.get();
        apply_theme(d);
        if let Ok(Some(s)) = window().local_storage() {
            let _ = s.set_item("theme", if d { "dark" } else { "light" });
        }
    });
    let sign_out = move |_| {
        spawn_local(async move {
            let _ = api::post::<serde_json::Value>("/api/logout", &serde_json::json!({})).await;
            c.me.set(None);
        });
    };
    view! {
        <div class="app">
            <nav class="rail">
                {Page::ALL.into_iter().map(|p| view! {
                    <button class="rail-item" class:active=move || page.get() == p on:click=move |_| page.set(p)>
                        <span class="ind">{icon(p.icon())}</span>
                        <span class="label-m">{move || c.t(p.key())}</span>
                    </button>
                }).collect_view()}
                <div class="spacer"></div>
                <button class="rail-item rail-extra" title=move || c.t(if c.dark.get() { "light" } else { "dark" }) on:click=move |_| c.dark.update(|d| *d = !*d)>
                    <span class="ind">{move || if c.dark.get() { icon("sun").into_any() } else { icon("moon").into_any() }}</span>
                </button>
                <button class="rail-item rail-extra" on:click=sign_out>
                    <span class="ind">{icon("x")}</span>
                    <span class="label-m">{move || c.t("sign_out")}</span>
                </button>
            </nav>
            <main>
                {move || match page.get() {
                    Page::Dashboard => view! { <DashboardPage/> }.into_any(),
                    Page::Items => view! { <ItemsPage/> }.into_any(),
                    Page::Sales => view! { <SalesPage/> }.into_any(),
                    Page::Settings => view! { <SettingsPage/> }.into_any(),
                }}
            </main>
        </div>
    }
}

// ------------------------------------------------------------------ shared bits

#[component]
fn RangeChips(range: RwSignal<String>, from: RwSignal<String>, to: RwSignal<String>) -> impl IntoView {
    let c = ctx();
    const KEYS: [&str; 8] = ["today", "yesterday", "last7", "thismonth", "lastmonth", "thisyear", "all", "custom"];
    view! {
        <div class="chips">
            {KEYS.into_iter().map(|k| view! {
                <button class="chip" class:on=move || range.get() == k on:click=move |_| range.set(k.to_string())>
                    {move || (range.get() == k).then(|| icon("check"))}
                    {move || c.t(k)}
                </button>
            }).collect_view()}
        </div>
        <Show when=move || range.get() == "custom">
            <div class="form" style="max-width:480px">
                <div class="field"><input type="date" prop:value=move || from.get() on:change=move |e| from.set(event_target_value(&e))/><label>{move || c.t("from")}</label></div>
                <div class="field"><input type="date" prop:value=move || to.get() on:change=move |e| to.set(event_target_value(&e))/><label>{move || c.t("to")}</label></div>
            </div>
        </Show>
    }
}

fn today() -> String {
    let d = js_sys::Date::new_0();
    format!("{:04}-{:02}-{:02}", d.get_full_year(), d.get_month() + 1, d.get_date())
}

/// Loads `/api/dashboard` whenever the range changes.
fn dashboard_resource(range: RwSignal<String>, from: RwSignal<String>, to: RwSignal<String>) -> RwSignal<Option<Dashboard>> {
    let c = ctx();
    let data = RwSignal::new(None::<Dashboard>);
    Effect::new(move |_| {
        let q = api::range_query(&range.get(), &from.get(), &to.get());
        spawn_local(async move {
            match api::get::<Dashboard>(&format!("/api/dashboard?{q}")).await {
                Ok(d) => data.set(Some(d)),
                Err(e) => c.fail(e),
            }
        });
    });
    data
}

// ------------------------------------------------------------------ dashboard

#[component]
fn DashboardPage() -> impl IntoView {
    let c = ctx();
    let range = RwSignal::new("today".to_string());
    let (from, to) = (RwSignal::new(today()), RwSignal::new(today()));
    let data = dashboard_resource(range, from, to);
    let cur = move || data.get().map(|d| d.currency).unwrap_or_else(|| c.currency());
    let kpi = move |label: &'static str, v: Box<dyn Fn() -> String + Send + Sync>, ic: &'static str, hero: bool| {
        view! {
            <div class="card kpi" class:hero=hero>
                <div style="display:flex;align-items:center;gap:8px" class="muted">{icon(ic)}<span class="label-l">{move || c.t(label)}</span></div>
                <div class="value">{v}</div>
            </div>
        }
    };
    view! {
        <div class="page">
            <div class="top">
                <h1 class="headline-m grow">{move || c.me.get().map(|m| m.store_name).filter(|s| !s.is_empty()).unwrap_or_else(|| c.t("dashboard").to_string())}</h1>
            </div>
            <RangeChips range=range from=from to=to/>
            <Show when=move || data.get().is_some() fallback=|| view! { <div class="progress"></div> }>
                <div class="grid kpis">
                    {kpi("revenue", Box::new(move || cur().fmt(data.get().map(|d| d.revenue).unwrap_or(0))), "trending-up", true)}
                    {kpi("customers", Box::new(move || data.get().map(|d| d.customers).unwrap_or(0).to_string()), "users", false)}
                    {kpi("average", Box::new(move || cur().fmt(data.get().map(|d| d.average).unwrap_or(0))), "wallet", false)}
                    {kpi("items_sold", Box::new(move || data.get().map(|d| d.items_sold).unwrap_or(0).to_string()), "shopping-cart", false)}
                </div>
                <div class="grid two">
                    <div class="card">
                        <h2 class="title-m">{move || c.t("revenue_over_time")}</h2>
                        <Chart data=data/>
                        <div class="chips">
                            <span class="chip">{icon("banknote")}{move || format!("{} {}", c.t("cash"), cur().fmt(data.get().map(|d| d.cash).unwrap_or(0)))}</span>
                            <span class="chip">{icon("qr-code")}{move || format!("{} {}", c.t("qris"), cur().fmt(data.get().map(|d| d.qris).unwrap_or(0)))}</span>
                            <span class="chip">{icon("percent")}{move || format!("{} {}", c.t("discounts"), cur().fmt(data.get().map(|d| d.discounts).unwrap_or(0)))}</span>
                        </div>
                    </div>
                    <div class="grid" style="align-content:start">
                        <div class="card">
                            <h2 class="title-m">{move || c.t("top_sellers")}</h2>
                            <div class="list">
                                {move || {
                                    let d = data.get().unwrap_or_default();
                                    if d.top.is_empty() {
                                        return view! { <div class="empty">{c.t("nothing_yet")}</div> }.into_any();
                                    }
                                    d.top.into_iter().map(|t| view! {
                                        <div class="list-item">
                                            <div class="avatar">{t.name.chars().next().unwrap_or('?').to_uppercase().to_string()}</div>
                                            <div class="grow"><div class="title-s">{t.name.clone()}</div><div class="body-s muted">{format!("{}×", t.qty)}</div></div>
                                            <div class="num label-l">{cur().fmt(t.revenue)}</div>
                                        </div>
                                    }).collect_view().into_any()
                                }}
                            </div>
                        </div>
                        <div class="card">
                            <h2 class="title-m">{move || c.t("low_stock")}</h2>
                            <div class="list">
                                {move || {
                                    let d = data.get().unwrap_or_default();
                                    if d.low_stock.is_empty() {
                                        return view! { <div class="empty">{c.t("all_stocked")}</div> }.into_any();
                                    }
                                    d.low_stock.into_iter().map(|l| view! {
                                        <div class="list-item">
                                            <div class="grow title-s">{l.name.clone()}</div>
                                            <span class=if l.stock <= 0 { "badge out" } else { "badge low" }>{l.stock}</span>
                                        </div>
                                    }).collect_view().into_any()
                                }}
                            </div>
                        </div>
                    </div>
                </div>
            </Show>
        </div>
    }
}

#[component]
fn Chart(data: RwSignal<Option<Dashboard>>) -> impl IntoView {
    view! {
        <div class="chart">
            {move || {
                let d = data.get().unwrap_or_default();
                let max = d.chart.values.iter().copied().max().unwrap_or(0).max(1);
                let n = d.chart.labels.len();
                let every = (n / 12).max(1);
                let cur = d.currency.clone();
                d.chart.labels.into_iter().zip(d.chart.values).enumerate().map(|(i, (l, v))| {
                    let pct = (v as f64 / max as f64 * 100.0).max(1.0);
                    let title = format!("{l}: {}", cur.fmt(v));
                    view! {
                        <div class="bar" title=title>
                            <div class="fill" class:zero=v == 0 style=format!("height:{pct:.1}%")></div>
                            <div class="tick">{if i % every == 0 { l } else { String::new() }}</div>
                        </div>
                    }
                }).collect_view()
            }}
        </div>
    }
}

// ------------------------------------------------------------------ items

#[component]
fn ItemsPage() -> impl IntoView {
    let c = ctx();
    let items = RwSignal::new(None::<Vec<Item>>);
    let query = RwSignal::new(String::new());
    let editing = RwSignal::new(None::<Item>);
    let reload = move || {
        spawn_local(async move {
            match api::get::<Vec<Item>>("/api/items").await {
                Ok(v) => items.set(Some(v)),
                Err(e) => c.fail(e),
            }
        })
    };
    reload();
    let filtered = move || {
        let q = query.get().to_lowercase();
        items.get().unwrap_or_default().into_iter().filter(|i| q.is_empty() || i.name.to_lowercase().contains(&q) || i.sku.to_lowercase().contains(&q)).collect::<Vec<_>>()
    };
    view! {
        <div class="page">
            <div class="top">
                <h1 class="headline-m grow">{move || c.t("items")}</h1>
                <div class="field" style="width:min(320px,100%)">
                    <input type="search" prop:value=move || query.get() on:input=move |e| query.set(event_target_value(&e))/>
                    <label>{move || c.t("search")}</label>
                </div>
            </div>
            <div class="card">
                <Show when=move || items.get().is_some() fallback=|| view! { <div class="progress"></div> }>
                    <Show when=move || !filtered().is_empty() fallback=move || view! { <div class="empty">{c.t("no_items")}</div> }>
                        <div class="table-wrap"><table>
                            <thead><tr>
                                <th>{move || c.t("name")}</th><th>{move || c.t("sku")}</th>
                                <th class="num">{move || c.t("stock")}</th><th class="num">{move || c.t("price")}</th>
                            </tr></thead>
                            <tbody>
                                {move || filtered().into_iter().map(|it| {
                                    let cur = c.currency();
                                    let edit = it.clone();
                                    view! {
                                        <tr on:click=move |_| editing.set(Some(edit.clone()))>
                                            <td><div class="title-s">{it.name.clone()}</div><div class="body-s muted">{it.note.clone()}</div></td>
                                            <td class="muted">{it.sku.clone()}</td>
                                            <td class="num">{if it.track_stock {
                                                let cls = if it.stock <= 0 { "badge out" } else if it.stock <= it.low_stock { "badge low" } else { "" };
                                                view! { <span class=cls>{it.stock}</span> }.into_any()
                                            } else { view! { <span class="muted">"—"</span> }.into_any() }}</td>
                                            <td class="num">{if it.price == 0 { c.t("open_price").to_string() } else { cur.fmt(it.price) }}</td>
                                        </tr>
                                    }
                                }).collect_view()}
                            </tbody>
                        </table></div>
                    </Show>
                </Show>
            </div>
            <button class="btn fab" on:click=move |_| editing.set(Some(Item { low_stock: 5, ..Default::default() }))>
                {icon("plus")}<span>{move || c.t("new_item")}</span>
            </button>
            {move || editing.get().map(|it| view! { <ItemDialog item=it editing=editing on_saved=Callback::new(move |_| reload())/> })}
        </div>
    }
}

fn money_text(cur: &Currency, minor: i64) -> String {
    let s = cur.scale();
    if s == 1 { minor.to_string() } else { format!("{}.{:0w$}", minor / s, minor % s, w = cur.decimals as usize) }
}

fn parse_money(cur: &Currency, text: &str) -> i64 {
    let cleaned: String = text.chars().filter(|c| c.is_ascii_digit() || *c == '.' || *c == ',').collect();
    if cur.decimals == 0 {
        return cleaned.chars().filter(|c| c.is_ascii_digit()).collect::<String>().parse().unwrap_or(0);
    }
    let normalized = cleaned.replace(',', ".");
    let v: f64 = normalized.parse().unwrap_or(0.0);
    (v * cur.scale() as f64).round() as i64
}

#[component]
fn ItemDialog(item: Item, editing: RwSignal<Option<Item>>, on_saved: Callback<()>) -> impl IntoView {
    let c = ctx();
    let cur = c.currency();
    let is_new = item.id == 0;
    let id = item.id;
    let name = RwSignal::new(item.name.clone());
    let price = RwSignal::new(if item.price == 0 && is_new { String::new() } else { money_text(&cur, item.price) });
    let note = RwSignal::new(item.note.clone());
    let sku = RwSignal::new(item.sku.clone());
    let track = RwSignal::new(item.track_stock);
    let stock = RwSignal::new(item.stock.to_string());
    let low = RwSignal::new(item.low_stock.to_string());
    let busy = RwSignal::new(false);
    let confirm_delete = RwSignal::new(false);
    let cur2 = cur.clone();
    let save = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        if name.get_untracked().trim().is_empty() {
            c.toast(c.tu("name_required"));
            return;
        }
        let body = Item {
            id,
            name: name.get_untracked(),
            note: note.get_untracked(),
            price: parse_money(&cur2, &price.get_untracked()),
            sku: sku.get_untracked(),
            track_stock: track.get_untracked(),
            stock: stock.get_untracked().trim().parse().unwrap_or(0),
            low_stock: low.get_untracked().trim().parse().unwrap_or(0),
        };
        busy.set(true);
        spawn_local(async move {
            let r = if is_new { api::post::<Item>("/api/items", &body).await } else { api::put::<Item>(&format!("/api/items/{id}"), &body).await };
            busy.set(false);
            match r {
                Ok(_) => {
                    c.toast(c.tu("saved"));
                    editing.set(None);
                    on_saved.run(());
                }
                Err(e) => c.fail(e),
            }
        });
    };
    let delete = move |_| {
        if !confirm_delete.get_untracked() {
            confirm_delete.set(true);
            return;
        }
        spawn_local(async move {
            match api::delete(&format!("/api/items/{id}")).await {
                Ok(_) => {
                    c.toast(c.tu("deleted"));
                    editing.set(None);
                    on_saved.run(());
                }
                Err(e) => c.fail(e),
            }
        });
    };
    let field = move |label: &'static str, sig: RwSignal<String>, kind: &'static str| {
        view! {
            <div class="field">
                <input type=kind inputmode=if kind == "number" { "decimal" } else { "text" } prop:value=move || sig.get() on:input=move |e| sig.set(event_target_value(&e))/>
                <label>{move || c.t(label)}</label>
            </div>
        }
    };
    view! {
        <div class="scrim" on:click=move |_| editing.set(None)>
            <form class="dialog" on:click=|e| e.stop_propagation() on:submit=save>
                <h2 class="headline-s">{move || c.t(if is_new { "new_item" } else { "edit_item" })}</h2>
                {field("name", name, "text")}
                <div class="field">
                    <input inputmode="decimal" placeholder=cur.fmt(0) prop:value=move || price.get() on:input=move |e| price.set(event_target_value(&e))/>
                    <label>{move || format!("{} ({})", c.t("price"), cur.symbol.trim())}</label>
                    <span class="support">{move || c.t("price_hint")}</span>
                </div>
                <div class="form">
                    {field("note", note, "text")}
                    {field("sku", sku, "text")}
                </div>
                <SwitchRow label="track_stock" value=track/>
                <Show when=move || track.get()>
                    <div class="form">
                        {field("stock", stock, "number")}
                        {field("low_at", low, "number")}
                    </div>
                </Show>
                <div class="actions">
                    {(!is_new).then(|| view! {
                        <button type="button" class="btn" class:text=move || !confirm_delete.get() class:danger=move || confirm_delete.get() on:click=delete>
                            {move || c.t(if confirm_delete.get() { "delete_q" } else { "delete" })}
                        </button>
                    })}
                    <span class="grow"></span>
                    <button type="button" class="btn text" on:click=move |_| editing.set(None)>{move || c.t("cancel")}</button>
                    <button type="submit" class="btn filled" disabled=move || busy.get()>{move || c.t("save")}</button>
                </div>
            </form>
        </div>
    }
}

#[component]
fn SwitchRow(label: &'static str, value: RwSignal<bool>) -> impl IntoView {
    let c = ctx();
    view! {
        <div class="switch-row">
            <span class="grow label-l">{move || c.t(label)}</span>
            <button type="button" role="switch" aria-checked=move || value.get().to_string() class="switch" class:on=move || value.get() on:click=move |_| value.update(|v| *v = !*v)></button>
        </div>
    }
}

// ------------------------------------------------------------------ sales

#[component]
fn SalesPage() -> impl IntoView {
    let c = ctx();
    let range = RwSignal::new("today".to_string());
    let (from, to) = (RwSignal::new(today()), RwSignal::new(today()));
    let data = dashboard_resource(range, from, to);
    let href = move || format!("/api/export.xlsx?{}", api::range_query(&range.get(), &from.get(), &to.get()));
    let cur = move || data.get().map(|d| d.currency).unwrap_or_else(|| c.currency());
    view! {
        <div class="page">
            <div class="top">
                <h1 class="headline-m grow">{move || c.t("sales")}</h1>
                <a class="btn filled" href=href download="">{icon("download")}{move || c.t("export")}</a>
            </div>
            <RangeChips range=range from=from to=to/>
            <div class="card">
                <div style="display:flex;gap:24px;flex-wrap:wrap">
                    <div><div class="label-m muted">{move || c.t("revenue")}</div><div class="title-l">{move || cur().fmt(data.get().map(|d| d.revenue).unwrap_or(0))}</div></div>
                    <div><div class="label-m muted">{move || c.t("customers")}</div><div class="title-l">{move || data.get().map(|d| d.customers).unwrap_or(0)}</div></div>
                    <div><div class="label-m muted">{move || c.t("cash")}</div><div class="title-l">{move || cur().fmt(data.get().map(|d| d.cash).unwrap_or(0))}</div></div>
                    <div><div class="label-m muted">{move || c.t("qris")}</div><div class="title-l">{move || cur().fmt(data.get().map(|d| d.qris).unwrap_or(0))}</div></div>
                </div>
            </div>
            <div class="card">
                <Show when=move || data.get().is_some() fallback=|| view! { <div class="progress"></div> }>
                    {move || {
                        let d = data.get().unwrap_or_default();
                        if d.recent.is_empty() {
                            return view! { <div class="empty">{c.t("nothing_yet")}</div> }.into_any();
                        }
                        view! {
                            <div class="table-wrap"><table>
                                <thead><tr><th>{c.t("receipt")}</th><th>{c.t("time")}</th><th>{c.t("items")}</th><th>{c.t("payment")}</th><th class="num">{c.t("total")}</th></tr></thead>
                                <tbody>
                                    {d.recent.into_iter().map(|r| view! {
                                        <tr style="cursor:default">
                                            <td class="label-l" style="white-space:nowrap">{r.no}</td>
                                            <td class="muted" style="white-space:nowrap">{r.time}</td>
                                            <td style="max-width:360px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap">{r.items}</td>
                                            <td>{r.payment}</td>
                                            <td class="num">{cur().fmt(r.total)}</td>
                                        </tr>
                                    }).collect_view()}
                                </tbody>
                            </table></div>
                            <p class="body-s muted" style="margin:0">{c.t("showing_recent")}</p>
                        }.into_any()
                    }}
                </Show>
            </div>
        </div>
    }
}

// ------------------------------------------------------------------ settings

#[component]
fn SettingsPage() -> impl IntoView {
    let c = ctx();
    let s = RwSignal::new(None::<Settings>);
    spawn_local(async move {
        match api::get::<Settings>("/api/settings").await {
            Ok(v) => s.set(Some(v)),
            Err(e) => c.fail(e),
        }
    });
    view! {
        <div class="page">
            <div class="top"><h1 class="headline-m grow">{move || c.t("settings")}</h1></div>
            {move || match s.get() {
                None => view! { <div class="progress"></div> }.into_any(),
                Some(v) => view! { <SettingsForm initial=v/> }.into_any(),
            }}
            <PasswordCard/>
        </div>
    }
}

#[component]
fn SettingsForm(initial: Settings) -> impl IntoView {
    let c = ctx();
    let st = RwSignal::new(initial.clone());
    let presets = RwSignal::new(initial.discount_presets.iter().map(|p| format!("{p}")).collect::<Vec<_>>().join(", "));
    let busy = RwSignal::new(false);

    // Text input bound to one settings field.
    let text = move |label: &'static str, get: fn(&Settings) -> String, set: fn(&mut Settings, String)| {
        view! {
            <div class="field">
                <input prop:value=move || get(&st.get()) on:input=move |e| { let v = event_target_value(&e); st.update(|s| set(s, v)) }/>
                <label>{move || c.t(label)}</label>
            </div>
        }
    };
    let toggle = move |label: &'static str, get: fn(&Settings) -> bool, set: fn(&mut Settings, bool)| {
        view! {
            <div class="switch-row">
                <span class="grow label-l">{move || c.t(label)}</span>
                <button type="button" role="switch" class="switch" class:on=move || get(&st.get()) on:click=move |_| st.update(|s| { let v = !get(s); set(s, v) })></button>
            </div>
        }
    };
    let save = move |_| {
        let mut body = st.get_untracked();
        body.discount_presets = presets.get_untracked().split([',', ' ', ';']).filter_map(|p| p.trim().replace('%', "").parse::<f32>().ok()).collect();
        busy.set(true);
        spawn_local(async move {
            match api::put::<Settings>("/api/settings", &body).await {
                Ok(v) => {
                    c.lang.set(v.language.clone());
                    if let Ok(me) = api::get::<Me>("/api/me").await {
                        c.me.set(Some(me));
                    }
                    st.set(v);
                    c.toast(c.tu("saved"));
                }
                Err(e) => c.fail(e),
            }
            busy.set(false);
        });
    };
    view! {
        <div class="card">
            <h2 class="title-m">{move || c.t("store")}</h2>
            <div class="form">
                {text("store_name", |s| s.store_name.clone(), |s, v| s.store_name = v)}
                {text("phone", |s| s.phone.clone(), |s, v| s.phone = v)}
                {text("address", |s| s.address.clone(), |s, v| s.address = v)}
                {text("footer", |s| s.footer.clone(), |s, v| s.footer = v)}
                {text("receipt_prefix", |s| s.receipt_prefix.clone(), |s, v| s.receipt_prefix = v)}
                <div class="field">
                    <select on:change=move |e| { let v = event_target_value(&e); st.update(|s| s.language = v) } prop:value=move || st.get().language>
                        <option value="id">"Bahasa Indonesia"</option>
                        <option value="en">"English"</option>
                    </select>
                    <label>{move || c.t("language")}</label>
                </div>
            </div>
        </div>
        <div class="card">
            <h2 class="title-m">{move || c.t("money")}</h2>
            <div class="form">
                {text("currency_symbol", |s| s.currency_symbol.clone(), |s, v| s.currency_symbol = v)}
                <div class="field">
                    <select on:change=move |e| { let v = event_target_value(&e); st.update(|s| s.decimals = v.parse().unwrap_or(0)) } prop:value=move || st.get().decimals.to_string()>
                        <option value="0">"0"</option>
                        <option value="2">"2"</option>
                    </select>
                    <label>{move || c.t("decimals")}</label>
                </div>
                {text("tax_label", |s| s.tax_label.clone(), |s, v| s.tax_label = v)}
                {text("tax_percent", |s| format!("{}", s.tax_percent), |s, v| s.tax_percent = v.replace(',', ".").parse().unwrap_or(0.0))}
                <div class="field">
                    <input prop:value=move || presets.get() on:input=move |e| presets.set(event_target_value(&e))/>
                    <label>{move || c.t("discount_presets")}</label>
                </div>
                {text("max_discount", |s| format!("{}", s.max_discount), |s, v| s.max_discount = v.replace(',', ".").parse().unwrap_or(100.0))}
            </div>
            {toggle("dot_thousands", |s| s.dot_thousands, |s, v| s.dot_thousands = v)}
            {toggle("tax_inclusive", |s| s.tax_inclusive, |s, v| s.tax_inclusive = v)}
        </div>
        <div class="card">
            <h2 class="title-m">{move || c.t("payments")}</h2>
            {toggle("cash_enabled", |s| s.cash_enabled, |s, v| s.cash_enabled = v)}
            <div class="form">
                <div class="field">
                    <select on:change=move |e| { let v = event_target_value(&e); st.update(|s| s.gateway = v) } prop:value=move || st.get().gateway>
                        <option value="none">{move || c.t("none")}</option>
                        <option value="doku">"DOKU"</option>
                        <option value="midtrans">"Midtrans"</option>
                        <option value="netzme">"Netzme"</option>
                    </select>
                    <label>{move || c.t("gateway")}</label>
                </div>
            </div>
            {toggle("production", |s| s.production, |s, v| s.production = v)}
            <p class="body-s muted" style="margin:0">{move || c.t("keys_note")}</p>
            {toggle("block_oos", |s| s.block_out_of_stock, |s, v| s.block_out_of_stock = v)}
            <div style="display:flex;justify-content:flex-end">
                <button class="btn filled" disabled=move || busy.get() on:click=save>{icon("check")}{move || c.t("save")}</button>
            </div>
        </div>
    }
}

#[component]
fn PasswordCard() -> impl IntoView {
    let c = ctx();
    let username = RwSignal::new(c.me.get_untracked().map(|m| m.username).unwrap_or_default());
    let (cur, new, again) = (RwSignal::new(String::new()), RwSignal::new(String::new()), RwSignal::new(String::new()));
    let err = RwSignal::new(None::<&'static str>);
    let submit = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        err.set(None);
        if new.get_untracked().chars().count() < 8 {
            return err.set(Some(c.tu("password_short")));
        }
        if new.get_untracked() != again.get_untracked() {
            return err.set(Some(c.tu("password_mismatch")));
        }
        let body = serde_json::json!({ "current": cur.get_untracked(), "new": new.get_untracked(), "username": username.get_untracked() });
        spawn_local(async move {
            match api::post::<serde_json::Value>("/api/password", &body).await {
                Ok(_) => {
                    cur.set(String::new());
                    new.set(String::new());
                    again.set(String::new());
                    c.toast(c.tu("password_changed"));
                }
                Err(ApiError::Code(403, _)) => err.set(Some(c.tu("wrong_password"))),
                Err(e) => c.fail(e),
            }
        });
    };
    let pw = move |label: &'static str, sig: RwSignal<String>, ac: &'static str| {
        view! {
            <div class="field" class:err=move || err.get().is_some()>
                <input type="password" autocomplete=ac prop:value=move || sig.get() on:input=move |e| sig.set(event_target_value(&e))/>
                <label>{move || c.t(label)}</label>
            </div>
        }
    };
    view! {
        <form class="card" on:submit=submit>
            <h2 class="title-m">{move || c.t("account")}</h2>
            <div class="form">
                <div class="field">
                    <input autocomplete="username" prop:value=move || username.get() on:input=move |e| username.set(event_target_value(&e))/>
                    <label>{move || c.t("username")}</label>
                </div>
                {pw("current_password", cur, "current-password")}
                {pw("new_password", new, "new-password")}
                {pw("confirm_password", again, "new-password")}
            </div>
            {move || err.get().map(|e| view! { <span class="body-s error-text">{e}</span> })}
            <div style="display:flex;justify-content:flex-end">
                <button type="submit" class="btn tonal">{move || c.t("change_password")}</button>
            </div>
        </form>
    }
}
