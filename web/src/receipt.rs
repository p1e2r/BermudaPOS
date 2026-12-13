//! Receipt designer: templates, paper, logo and every element's properties,
//! with a live preview drawn by the POS's own receipt renderer.

use leptos::prelude::*;
use leptos::task::spawn_local;
use serde_json::{Value, json};

use crate::cfg::{self, Cfg, Images};
use crate::{api, ctx, icon};

#[derive(Clone, PartialEq)]
struct Kind {
    kind: String,
    label: String,
    font: bool,
    value: bool,
}

#[component]
pub fn ReceiptPage() -> impl IntoView {
    let x = ctx();
    let c: Cfg = RwSignal::new(None);
    let orig = RwSignal::new(None::<Value>);
    cfg::load(c, orig);
    let imgs = Images::new();
    let kinds = RwSignal::new(Vec::<Kind>::new());
    spawn_local(async move {
        if let Ok(v) = api::get::<Vec<Value>>("/api/receipt/kinds").await {
            kinds.set(
                v.iter()
                    .map(|k| Kind {
                        kind: k["kind"].as_str().unwrap_or("").into(),
                        label: k["label"].as_str().unwrap_or("").into(),
                        font: k["font"].as_bool().unwrap_or(true),
                        value: k["value"].as_bool().unwrap_or(false),
                    })
                    .collect(),
            );
        }
    });

    // Live preview, redrawn a moment after each change.
    let preview = RwSignal::new(None::<String>);
    let design_mode = RwSignal::new(false);
    let seq = StoredValue::new(0u32);
    Effect::new(move |_| {
        let Some(rc) = c.with(|v| v.as_ref().map(|v| v["receipt"].clone())) else { return };
        let mode = if design_mode.get() { "design" } else { "print" };
        let my = seq.get_value() + 1;
        seq.set_value(my);
        spawn_local(async move {
            gloo_timers::future::TimeoutFuture::new(300).await;
            if seq.get_value() != my {
                return;
            }
            if let Ok(Some((url, _))) = api::fetch_image(&format!("/api/receipt/preview?mode={mode}"), Some(&rc)).await {
                if let Some(old) = preview.get_untracked() {
                    let _ = web_sys::Url::revoke_object_url(&old);
                }
                preview.set(Some(url));
            }
        });
    });

    let paper = Memo::new(move |_| cfg::get(c, "/receipt/design/paper").as_str().unwrap_or("Mm58").to_string());
    let set_paper = move |new: String| {
        let old_mm = if paper.get_untracked() == "Mm80" { 72.0 } else { 48.0 };
        let new_mm = if new == "Mm80" { 72.0 } else { 48.0 };
        let k = new_mm / old_mm;
        c.update(|v| {
            let Some(d) = v.as_mut().and_then(|v| v.pointer_mut("/receipt/design")) else { return };
            d["paper"] = json!(new);
            if let Some(els) = d["elements"].as_array_mut() {
                for e in els {
                    for f in ["x", "w"] {
                        if let Some(n) = e[f].as_f64() {
                            e[f] = json!((n * k * 10.0).round() / 10.0);
                        }
                    }
                }
            }
        });
    };
    let use_template = move |name: &'static str| {
        let p = paper.get_untracked();
        spawn_local(async move {
            match api::get::<Value>(&format!("/api/receipt/template?name={name}&paper={p}")).await {
                Ok(d) => cfg::set(c, "/receipt/design", d),
                Err(e) => x.fail(e),
            }
        });
    };

    // Element ids in print order; only changes when elements are added,
    // removed or moved, so typing in a field doesn't rebuild the list.
    let order = Memo::new(move |_| {
        let mut v: Vec<(u64, String, usize, f64)> = cfg::get(c, "/receipt/design/elements")
            .as_array()
            .map(|a| a.iter().enumerate().map(|(i, e)| (e["id"].as_u64().unwrap_or(0), e["kind"].as_str().unwrap_or("").to_string(), i, e["y"].as_f64().unwrap_or(0.0))).collect())
            .unwrap_or_default();
        v.sort_by(|a, b| a.3.partial_cmp(&b.3).unwrap_or(std::cmp::Ordering::Equal));
        v.into_iter().map(|(id, k, i, _)| (id, k, i)).collect::<Vec<_>>()
    });
    let open = RwSignal::new(None::<u64>);
    let new_kind = RwSignal::new("Text".to_string());
    let add = move |_| {
        let kind = new_kind.get_untracked();
        let p = paper.get_untracked();
        let els = cfg::get_untracked(c, "/receipt/design/elements");
        let next = els.as_array().map(|a| a.iter().filter_map(|e| e["id"].as_u64()).max().unwrap_or(0) + 1).unwrap_or(1);
        let bottom = els.as_array().map(|a| a.iter().map(|e| e["y"].as_f64().unwrap_or(0.0) + e["h"].as_f64().unwrap_or(0.0)).fold(0.0, f64::max)).unwrap_or(0.0);
        spawn_local(async move {
            match api::get::<Value>(&format!("/api/receipt/element?kind={kind}&id={next}&paper={p}")).await {
                Ok(mut e) => {
                    e["y"] = json!((bottom + 1.0).round());
                    c.update(|v| {
                        if let Some(a) = v.as_mut().and_then(|v| v.pointer_mut("/receipt/design/elements")).and_then(|a| a.as_array_mut()) {
                            a.push(e);
                        }
                    });
                    open.set(Some(next));
                }
                Err(e) => x.fail(e),
            }
        });
    };

    view! {
        <div class="page">
            <div class="top"><h1 class="headline-m grow">{move || x.t("receipt_design")}</h1></div>
            <Show when=move || c.with(|v| v.is_some()) fallback=|| view! { <div class="progress"></div> }>
                <div class="designer">
                    <div class="grid" style="align-content:start">
                        <div class="card">
                            <h2 class="title-m">{move || x.t("paper_template")}</h2>
                            <div class="chips">
                                {[("default", "t_default"), ("classic", "t_classic"), ("minimal", "t_minimal")].into_iter().map(|(n, l)| view! {
                                    <button class="chip" on:click=move |_| use_template(n)>{move || x.t(l)}</button>
                                }).collect_view()}
                            </div>
                            <p class="body-s muted" style="margin:0">{move || x.t("template_hint")}</p>
                            <div class="form">
                                <div class="field">
                                    <select prop:value=move || paper.get() on:change=move |e| set_paper(event_target_value(&e))>
                                        <option value="Mm58">"58 mm"</option>
                                        <option value="Mm80">"80 mm"</option>
                                    </select>
                                    <label>{move || x.t("paper")}</label>
                                </div>
                                {cfg::num(c, "/receipt/design/bottom_margin", "bottom_margin", false)}
                                {cfg::text(c, "/receipt/receipt_prefix", "receipt_prefix")}
                                {cfg::text_hint(c, "/receipt/date_format", "date_format", Some("date_format_hint"))}
                            </div>
                            {cfg::image_picker(c, "/receipt/logo", "receipt_logo", imgs)}
                        </div>
                        <div class="card">
                            <h2 class="title-m">{move || x.t("elements")}</h2>
                            <div class="list">
                                <For each=move || order.get() key=|e| e.clone() let:((id, kind, idx))>
                                    <ElementRow c=c id=id kind=kind idx=idx kinds=kinds open=open imgs=imgs/>
                                </For>
                            </div>
                            <div style="display:flex;gap:8px;align-items:flex-start;flex-wrap:wrap">
                                <div class="field" style="flex:1;min-width:200px">
                                    <select prop:value=move || new_kind.get() on:change=move |e| new_kind.set(event_target_value(&e))>
                                        {move || kinds.get().into_iter().map(|k| view! { <option value=k.kind.clone()>{k.label.clone()}</option> }).collect_view()}
                                    </select>
                                    <label>{move || x.t("new_element")}</label>
                                </div>
                                <button class="btn tonal" style="margin-top:8px" on:click=add>{icon("plus")}{move || x.t("add")}</button>
                            </div>
                        </div>
                    </div>
                    <div class="preview-col">
                        <div class="card preview">
                            <div class="chips">
                                <button class="chip" class:on=move || !design_mode.get() on:click=move |_| design_mode.set(false)>{move || x.t("as_printed")}</button>
                                <button class="chip" class:on=move || design_mode.get() on:click=move |_| design_mode.set(true)>{move || x.t("layout")}</button>
                            </div>
                            <div class="paper">
                                {move || match preview.get() {
                                    Some(u) => view! { <img src=u alt=""/> }.into_any(),
                                    None => view! { <div class="progress"></div> }.into_any(),
                                }}
                            </div>
                        </div>
                    </div>
                </div>
            </Show>
            <cfg::SaveBar c=c orig=orig/>
        </div>
    }
}

/// One element; `idx` is its position in the settings (rows are rebuilt when it shifts).
#[component]
fn ElementRow(c: Cfg, id: u64, kind: String, idx: usize, kinds: RwSignal<Vec<Kind>>, open: RwSignal<Option<u64>>, imgs: Images) -> impl IntoView {
    let x = ctx();
    let base = format!("/receipt/design/elements/{idx}");
    let p = move |f: &str| format!("{base}/{f}");
    let kind = std::sync::Arc::new(kind);
    let meta = {
        let kind = kind.clone();
        Memo::new(move |_| kinds.get().into_iter().find(|k| k.kind == *kind))
    };
    let label = {
        let kind = kind.clone();
        move || meta.get().map(|m| m.label).unwrap_or_else(|| kind.to_string())
    };
    let summary = {
        let pt = p("text");
        let pl = p("label");
        move || {
            let t = cfg::text_of(&cfg::get(c, &pt));
            let l = cfg::text_of(&cfg::get(c, &pl));
            let s = if !t.is_empty() { t } else { l };
            s.chars().take(40).collect::<String>()
        }
    };
    let remove = move |_: leptos::ev::MouseEvent| {
        c.update(|v| {
            if let Some(a) = v.as_mut().and_then(|v| v.pointer_mut("/receipt/design/elements")).and_then(|a| a.as_array_mut()) {
                a.retain(|e| e["id"].as_u64() != Some(id));
            }
        });
    };
    let k = kind.as_str();
    let has_text = matches!(k, "Text" | "Qr" | "Barcode");
    let is_line = matches!(k, "Line" | "Box");
    let is_items = k == "Items";
    let font = Memo::new(move |_| meta.get().map(|m| m.font).unwrap_or(true));
    let value = Memo::new(move |_| meta.get().map(|m| m.value).unwrap_or(false));
    view! {
        <div class="el">
            <div class="el-head" on:click=move |_| open.update(|o| *o = if *o == Some(id) { None } else { Some(id) })>
                <div class="grow">
                    <div class="title-s">{label}</div>
                    <div class="body-s muted">{summary}</div>
                </div>
                <button class="btn icon text" title=move || x.t("delete") on:click=move |e| { e.stop_propagation(); remove(e) }>{icon("x")}</button>
            </div>
            <Show when=move || open.get() == Some(id)>
                {
                let p = p.clone();
                let kind = kind.clone();
                view! {
                <div class="el-body">
                    {has_text.then(|| cfg::text(c, p("text"), if kind.as_str() == "Text" { "el_text" } else { "el_data" }))}
                    {
                        let pl = p("label");
                        view! { <Show when=move || value.get()>{cfg::text(c, pl.clone(), "el_label")}</Show> }
                    }
                    {(kind.as_str() == "Image").then(|| cfg::image_picker(c, p("image"), "image", imgs))}
                    <div class="form four">
                        {cfg::num(c, p("x"), "el_x", false)}
                        {cfg::num(c, p("y"), "el_y", false)}
                        {cfg::num(c, p("w"), "el_w", false)}
                        {cfg::num(c, p("h"), "el_h", false)}
                    </div>
                    {
                        let (fs, al, bo, mo, inv) = (p("font_size"), p("align"), p("bold"), p("mono"), p("invert"));
                        view! {
                            <Show when=move || font.get()>
                                <div class="form">
                                    {cfg::num(c, fs.clone(), "font_size", false)}
                                    {cfg::select(c, al.clone(), "align", vec![("Left", "a_left"), ("Center", "a_center"), ("Right", "a_right")])}
                                </div>
                                {cfg::switch(c, bo.clone(), "bold")}
                                {cfg::switch(c, mo.clone(), "mono")}
                                {cfg::switch(c, inv.clone(), "invert")}
                            </Show>
                        }
                    }
                    {is_line.then(|| view! {
                        <div class="form">{cfg::num(c, p("thickness"), "thickness", false)}</div>
                        {cfg::switch(c, p("dashed"), "dashed")}
                    })}
                    {is_items.then(|| view! {
                        {cfg::switch(c, p("show_qty"), "show_qty")}
                        {cfg::switch(c, p("show_unit_price"), "show_unit_price")}
                    })}
                    {
                        let hz = p("hide_when_zero");
                        view! { <Show when=move || value.get()>{cfg::switch(c, hz.clone(), "hide_when_zero")}</Show> }
                    }
                </div>
                }
                }
            </Show>
        </div>
    }
}
