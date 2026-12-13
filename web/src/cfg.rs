//! Form fields bound straight to the POS settings (JSON), by JSON pointer.
//! Every page that edits settings shares these, so each is just a list of
//! fields.

use leptos::prelude::*;
use leptos::task::spawn_local;
use serde_json::{Value, json};

use crate::{api, ctx, icon};

/// The settings being edited (None while loading).
pub type Cfg = RwSignal<Option<Value>>;

pub fn get(c: Cfg, p: &str) -> Value {
    c.with(|v| v.as_ref().and_then(|v| v.pointer(p).cloned()).unwrap_or(Value::Null))
}

pub fn get_untracked(c: Cfg, p: &str) -> Value {
    c.with_untracked(|v| v.as_ref().and_then(|v| v.pointer(p).cloned()).unwrap_or(Value::Null))
}

pub fn set(c: Cfg, p: &str, val: Value) {
    c.update(|v| {
        if let Some(slot) = v.as_mut().and_then(|v| v.pointer_mut(p)) {
            *slot = val;
        }
    });
}

pub fn text_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        Value::Number(n) => n.to_string(),
        other => other.to_string(),
    }
}

/// Whether a secret is stored (the POS never sends secrets back).
pub fn secret_set(c: Cfg, p: &str) -> bool {
    c.with(|v| v.as_ref().and_then(|v| v.get("_secrets")).and_then(|s| s.get(p)).and_then(|b| b.as_bool()).unwrap_or(false))
}

/// Load settings into `c`; `orig` keeps the saved copy to show unsaved changes.
pub fn load(c: Cfg, orig: RwSignal<Option<Value>>) {
    let x = ctx();
    spawn_local(async move {
        match api::get::<Value>("/api/config").await {
            Ok(v) => {
                orig.set(Some(v.clone()));
                c.set(Some(v));
            }
            Err(e) => x.fail(e),
        }
    });
}

/// Save `c`; on success both copies become the saved settings.
pub fn save(c: Cfg, orig: RwSignal<Option<Value>>, busy: RwSignal<bool>) {
    let x = ctx();
    let Some(body) = c.get_untracked() else { return };
    busy.set(true);
    spawn_local(async move {
        match api::put::<Value>("/api/config", &body).await {
            Ok(v) => {
                if let Some(lang) = v["language"].as_str() {
                    x.lang.set(lang.to_string());
                }
                if let Ok(me) = api::get::<api::Me>("/api/me").await {
                    x.me.set(Some(me));
                }
                orig.set(Some(v.clone()));
                c.set(Some(v));
                x.toast(x.tu("saved"));
            }
            Err(api::ApiError::Code(_, code)) if code == "bad_tunnel_token" => x.toast(x.tu("bad_token")),
            Err(e) => x.fail(e),
        }
        busy.set(false);
    });
}

/// "Save changes" bar, shown while there are unsaved edits.
#[component]
pub fn SaveBar(c: Cfg, orig: RwSignal<Option<Value>>) -> impl IntoView {
    let x = ctx();
    let busy = RwSignal::new(false);
    let dirty = move || c.with(|a| orig.with(|b| a != b));
    view! {
        <Show when=dirty>
            <div class="savebar">
                <span class="grow label-l">{move || x.t("unsaved")}</span>
                <button class="btn text" on:click=move |_| c.set(orig.get_untracked())>{move || x.t("discard")}</button>
                <button class="btn filled" disabled=move || busy.get() on:click=move |_| save(c, orig, busy)>{icon("check")}{move || x.t("save")}</button>
            </div>
        </Show>
    }
}

pub fn text(c: Cfg, ptr: impl Into<String>, label: &'static str) -> impl IntoView {
    text_hint(c, ptr, label, None)
}

pub fn text_hint(c: Cfg, ptr: impl Into<String>, label: &'static str, hint: Option<&'static str>) -> impl IntoView {
    let x = ctx();
    let (p1, p2) = {
        let p: String = ptr.into();
        (p.clone(), p)
    };
    view! {
        <div class="field">
            <input prop:value=move || text_of(&get(c, &p1)) on:input=move |e| set(c, &p2, json!(event_target_value(&e)))/>
            <label>{move || x.t(label)}</label>
            {hint.map(|h| view! { <span class="support">{move || x.t(h)}</span> })}
        </div>
    }
}

/// Number field; `int` stores whole numbers.
pub fn num(c: Cfg, ptr: impl Into<String>, label: &'static str, int: bool) -> impl IntoView {
    let x = ctx();
    let p: String = ptr.into();
    let p2 = p.clone();
    view! {
        <div class="field">
            <input type="number" inputmode="decimal" step=if int { "1" } else { "0.1" } prop:value=move || text_of(&get(c, &p))
                on:change=move |e| {
                    let t = event_target_value(&e).replace(',', ".");
                    if let Ok(f) = t.trim().parse::<f64>() {
                        set(c, &p2, if int { json!(f.round() as i64) } else { json!(f) });
                    }
                }/>
            <label>{move || x.t(label)}</label>
        </div>
    }
}

pub fn switch(c: Cfg, ptr: impl Into<String>, label: &'static str) -> impl IntoView {
    let x = ctx();
    let p: String = ptr.into();
    let p2 = p.clone();
    let on = move || get(c, &p).as_bool().unwrap_or(false);
    let on2 = on.clone();
    view! {
        <div class="switch-row">
            <span class="grow label-l">{move || x.t(label)}</span>
            <button type="button" role="switch" class="switch" class:on=on
                on:click=move |_| { let v = !on2(); set(c, &p2, json!(v)); }></button>
        </div>
    }
}

/// Dropdown over string values: (value, label key or literal text).
pub fn select(c: Cfg, ptr: impl Into<String>, label: &'static str, opts: Vec<(&'static str, &'static str)>) -> impl IntoView {
    let x = ctx();
    let p: String = ptr.into();
    let p2 = p.clone();
    view! {
        <div class="field">
            <select prop:value=move || text_of(&get(c, &p)) on:change=move |e| set(c, &p2, json!(event_target_value(&e)))>
                {opts.into_iter().map(|(v, l)| view! { <option value=v>{move || x.t_or(l)}</option> }).collect_view()}
            </select>
            <label>{move || x.t(label)}</label>
        </div>
    }
}

/// Secret: write-only. Empty keeps the stored value.
pub fn secret(c: Cfg, ptr: &'static str, label: &'static str, multiline: bool) -> impl IntoView {
    let x = ctx();
    let support = move || if secret_set(c, ptr) { x.t("secret_set") } else { x.t("secret_unset") };
    let input = if multiline {
        view! { <textarea autocomplete="off" spellcheck="false" prop:value=move || text_of(&get(c, ptr)) on:input=move |e| set(c, ptr, json!(event_target_value(&e)))></textarea> }.into_any()
    } else {
        view! { <input type="password" autocomplete="new-password" prop:value=move || text_of(&get(c, ptr)) on:input=move |e| set(c, ptr, json!(event_target_value(&e)))/> }.into_any()
    };
    view! {
        <div class="field">
            {input}
            <label>{move || x.t(label)}</label>
            <span class="support">{support}</span>
        </div>
    }
}

// ------------------------------------------------------------------ images

/// The POS's images library (receipt logo, top-bar logo, image elements).
#[derive(Clone, Copy)]
pub struct Images(pub RwSignal<Vec<String>>);

impl Images {
    pub fn new() -> Self {
        let s = Images(RwSignal::new(vec![]));
        s.reload();
        s
    }
    pub fn reload(self) {
        let x = ctx();
        spawn_local(async move {
            match api::get::<Vec<Value>>("/api/images").await {
                Ok(v) => self.0.set(v.iter().filter_map(|i| i["name"].as_str().map(String::from)).collect()),
                Err(e) => x.fail(e),
            }
        });
    }
}

/// Read a file chosen in an <input type=file> and upload it.
pub fn upload_file(ev: &leptos::ev::Event, url: String, done: impl FnOnce(Result<Value, api::ApiError>) + 'static) {
    use wasm_bindgen::JsCast;
    let Some(input) = ev.target().and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok()) else { return };
    let Some(file) = input.files().and_then(|f| f.get(0)) else { return };
    input.set_value("");
    spawn_local(async move {
        let buf = match wasm_bindgen_futures::JsFuture::from(file.array_buffer()).await {
            Ok(b) => js_sys::Uint8Array::new(&b).to_vec(),
            Err(_) => return done(Err(api::ApiError::Network)),
        };
        done(api::post_bytes(&url, &buf).await);
    });
}

/// Pick an image from the library (or upload a new one) into `ptr`.
pub fn image_picker(c: Cfg, ptr: impl Into<String>, label: &'static str, imgs: Images) -> impl IntoView {
    let x = ctx();
    let p: String = ptr.into();
    let (p1, p2, p3) = (p.clone(), p.clone(), p);
    let current = move || text_of(&get(c, &p1));
    let current2 = current.clone();
    view! {
        <div class="picker">
            <div class="thumb">
                {move || {
                    let n = current2();
                    if n.is_empty() { view! { <span class="muted body-s">{x.t("none")}</span> }.into_any() }
                    else { view! { <img src=format!("/api/images/{n}") alt=""/> }.into_any() }
                }}
            </div>
            <div class="field grow">
                <select prop:value=current on:change=move |e| set(c, &p2, json!(event_target_value(&e)))>
                    <option value="">{move || x.t("none")}</option>
                    {move || imgs.0.get().into_iter().map(|n| view! { <option value=n.clone()>{n.clone()}</option> }).collect_view()}
                </select>
                <label>{move || x.t(label)}</label>
            </div>
            <label class="btn tonal">
                {icon("download")}{move || x.t("upload")}
                <input type="file" accept="image/png,image/jpeg,image/gif,image/bmp,image/webp" hidden
                    on:change=move |e| {
                        let p3 = p3.clone();
                        upload_file(&e, "/api/images".into(), move |r| match r {
                            Ok(v) => {
                                if let Some(n) = v["name"].as_str() { set(c, &p3, json!(n)); }
                                imgs.reload();
                            }
                            Err(api::ApiError::Code(_, _)) => x.toast(x.tu("not_image")),
                            Err(e) => x.fail(e),
                        });
                    }/>
            </label>
        </div>
    }
}
