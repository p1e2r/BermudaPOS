//! Remote screen: see and control the POS computer.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use leptos::prelude::*;
use leptos::task::spawn_local;
use serde_json::{Value, json};

use crate::{api, ctx, icon};

#[component]
pub fn ScreenPage() -> impl IntoView {
    let x = ctx();
    let enabled = move || x.me.get().map(|m| m.screen.enabled).unwrap_or(false);
    view! {
        <div class="page wide">
            <div class="top"><h1 class="headline-m grow">{move || x.t("screen")}</h1></div>
            <Show when=enabled fallback=move || view! {
                <div class="card"><div class="empty">{move || x.t("screen_off")}</div></div>
            }>
                <Viewer/>
            </Show>
        </div>
    }
}

#[component]
fn Viewer() -> impl IntoView {
    let x = ctx();
    let frame = RwSignal::new(None::<String>);
    let error = RwSignal::new(None::<String>);
    let control = RwSignal::new(true);
    let quality = RwSignal::new(60u8);
    let typed = RwSignal::new(String::new());
    let alive = Arc::new(AtomicBool::new(true));
    let img_ref = NodeRef::<leptos::html::Img>::new();
    let queue: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(vec![]));

    // Frame loop: ask for the next frame as soon as the last one arrived.
    {
        let alive = alive.clone();
        spawn_local(async move {
            let mut last = 0u64;
            while alive.load(Ordering::Relaxed) {
                let w = (window().inner_width().ok().and_then(|v| v.as_f64()).unwrap_or(1280.0) * window().device_pixel_ratio()).min(1920.0) as u32;
                let url = format!("/api/screen/frame?w={w}&q={}&last={last}", quality.get_untracked());
                match api::fetch_image(&url, None).await {
                    Ok(Some((u, h))) => {
                        last = h.get("x-frame").and_then(|v| v.parse().ok()).unwrap_or(0);
                        if let Some(old) = frame.get_untracked() {
                            let _ = web_sys::Url::revoke_object_url(&old);
                        }
                        frame.set(Some(u));
                        error.set(None);
                    }
                    Ok(None) => gloo_timers::future::TimeoutFuture::new(120).await,
                    Err(api::ApiError::Code(_, msg)) => {
                        error.set(Some(msg));
                        gloo_timers::future::TimeoutFuture::new(2000).await;
                    }
                    Err(e) => {
                        x.fail(e);
                        gloo_timers::future::TimeoutFuture::new(2000).await;
                    }
                }
            }
        });
    }
    // Input loop: send queued events every 40 ms.
    {
        let (alive, queue) = (alive.clone(), queue.clone());
        spawn_local(async move {
            while alive.load(Ordering::Relaxed) {
                gloo_timers::future::TimeoutFuture::new(40).await;
                let batch: Vec<Value> = queue.lock().map(|mut q| q.drain(..).collect()).unwrap_or_default();
                if !batch.is_empty() {
                    if let Err(api::ApiError::Code(_, msg)) = api::post::<Value>("/api/screen/input", &json!(batch)).await {
                        error.set(Some(msg));
                    }
                }
            }
        });
    }
    {
        let alive = alive.clone();
        on_cleanup(move || alive.store(false, Ordering::Relaxed));
    }

    let pos = move |ev: &web_sys::MouseEvent| -> Option<(f64, f64)> {
        let img = img_ref.get_untracked()?;
        let r = img.get_bounding_client_rect();
        if r.width() <= 0.0 || r.height() <= 0.0 {
            return None;
        }
        Some((((ev.client_x() as f64) - r.left()) / r.width(), ((ev.client_y() as f64) - r.top()) / r.height()))
    };
    let push = {
        let queue = queue.clone();
        move |v: Value| {
            if !control.get_untracked() {
                return;
            }
            let Ok(mut q) = queue.lock() else { return };
            // Keep only the latest mouse position.
            if v["t"] == "move" {
                if let Some(last) = q.last() {
                    if last["t"] == "move" {
                        q.pop();
                    }
                }
            }
            q.push(v);
        }
    };
    let (p1, p2, p3, p4, p5, p6, p7) = (push.clone(), push.clone(), push.clone(), push.clone(), push.clone(), push.clone(), push.clone());
    let send_text = move |_| {
        let t = typed.get_untracked();
        if !t.is_empty() {
            p7(json!({"t": "text", "s": t}));
            typed.set(String::new());
        }
    };
    view! {
        <div class="screen-bar">
            <div class="chips">
                <button class="chip" class:on=move || control.get() on:click=move |_| control.update(|c| *c = !*c)>
                    {move || control.get().then(|| icon("check"))}{move || x.t("control")}
                </button>
                {[(40u8, "q_low"), (60, "q_med"), (80, "q_high")].into_iter().map(|(q, l)| view! {
                    <button class="chip" class:on=move || quality.get() == q on:click=move |_| quality.set(q)>{move || x.t(l)}</button>
                }).collect_view()}
            </div>
            <div class="type-box">
                <div class="field" style="flex:1">
                    <input prop:value=move || typed.get() on:input=move |e| typed.set(event_target_value(&e))
                        on:keydown=move |e: leptos::ev::KeyboardEvent| { e.stop_propagation(); if e.key() == "Enter" { e.prevent_default(); } }/>
                    <label>{move || x.t("type_text")}</label>
                </div>
                <button class="btn tonal" on:click=send_text>{move || x.t("send")}</button>
            </div>
        </div>
        {move || error.get().map(|e| view! { <div class="card"><span class="error-text body-s">{e}</span></div> })}
        <div class="screen" tabindex="0"
            on:contextmenu=|e| e.prevent_default()
            on:keydown=move |e: leptos::ev::KeyboardEvent| { e.prevent_default(); p1(json!({"t": "key", "k": e.key(), "down": true})); }
            on:keyup=move |e: leptos::ev::KeyboardEvent| { e.prevent_default(); p2(json!({"t": "key", "k": e.key(), "down": false})); }>
            {move || match frame.get() {
                Some(u) => {
                    let (p3, p4, p5, p6) = (p3.clone(), p4.clone(), p5.clone(), p6.clone());
                    view! {
                    <img node_ref=img_ref src=u alt="" draggable="false"
                        on:pointermove=move |e: leptos::ev::PointerEvent| if let Some((fx, fy)) = pos(&e) { p3(json!({"t": "move", "x": fx, "y": fy})); }
                        on:pointerdown=move |e: leptos::ev::PointerEvent| {
                            e.prevent_default();
                            if let Some((fx, fy)) = pos(&e) { p4(json!({"t": "move", "x": fx, "y": fy})); }
                            p4(json!({"t": "down", "b": e.button()}));
                        }
                        on:pointerup=move |e: leptos::ev::PointerEvent| { e.prevent_default(); p5(json!({"t": "up", "b": e.button()})); }
                        on:wheel=move |e: leptos::ev::WheelEvent| {
                            e.prevent_default();
                            let step = |d: f64| if d > 0.0 { 1 } else if d < 0.0 { -1 } else { 0 };
                            p6(json!({"t": "scroll", "dx": step(e.delta_x()), "dy": step(e.delta_y())}));
                        }/>
                    }.into_any()
                }
                None => view! { <div class="progress" style="width:100%"></div> }.into_any(),
            }}
        </div>
        <p class="body-s muted">{move || x.t("screen_hint")}</p>
    }
}
