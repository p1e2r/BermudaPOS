//! Inventory: stock levels, restock / count, history.

use leptos::prelude::*;
use leptos::task::spawn_local;
use serde_json::{Value, json};

use crate::api::{self, Item};
use crate::{ctx, icon};

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Restock,
    Count,
}

#[component]
pub fn InventoryPage() -> impl IntoView {
    let x = ctx();
    let items = RwSignal::new(None::<Vec<Item>>);
    let moves = RwSignal::new(Vec::<Value>::new());
    let show_all = RwSignal::new(false);
    let dialog = RwSignal::new(None::<(Item, Mode)>);
    let reload = move || {
        spawn_local(async move {
            match api::get::<Vec<Item>>("/api/items").await {
                Ok(v) => items.set(Some(v)),
                Err(e) => x.fail(e),
            }
            if let Ok(v) = api::get::<Vec<Value>>("/api/stock/moves?limit=200").await {
                moves.set(v);
            }
        })
    };
    reload();
    let rows = move || {
        let all = show_all.get();
        let mut v: Vec<Item> = items.get().unwrap_or_default().into_iter().filter(|i| all || i.track_stock).collect();
        v.sort_by_key(|i| (!i.track_stock, i.stock > i.low_stock, i.name.to_lowercase()));
        v
    };
    view! {
        <div class="page">
            <div class="top">
                <h1 class="headline-m grow">{move || x.t("inventory")}</h1>
                <button class="chip" class:on=move || show_all.get() on:click=move |_| show_all.update(|v| *v = !*v)>
                    {move || show_all.get().then(|| icon("check"))}{move || x.t("show_untracked")}
                </button>
            </div>
            <div class="card">
                <Show when=move || items.get().is_some() fallback=|| view! { <div class="progress"></div> }>
                    <Show when=move || !rows().is_empty() fallback=move || view! { <div class="empty">{x.t("no_tracked")}</div> }>
                        <div class="table-wrap"><table>
                            <thead><tr>
                                <th>{move || x.t("name")}</th><th class="hide-sm">{move || x.t("sku")}</th>
                                <th class="num">{move || x.t("stock")}</th><th class="num hide-sm">{move || x.t("low_at")}</th><th></th>
                            </tr></thead>
                            <tbody>
                                {move || rows().into_iter().map(|it| {
                                    let (a, b) = (it.clone(), it.clone());
                                    let cls = if !it.track_stock { "muted" } else if it.stock <= 0 { "badge out" } else if it.stock <= it.low_stock { "badge low" } else { "" };
                                    view! {
                                        <tr style="cursor:default">
                                            <td class="title-s">{it.name.clone()}</td>
                                            <td class="muted hide-sm">{it.sku.clone()}</td>
                                            <td class="num"><span class=cls>{if it.track_stock { it.stock.to_string() } else { "—".into() }}</span></td>
                                            <td class="num muted hide-sm">{if it.track_stock { it.low_stock.to_string() } else { String::new() }}</td>
                                            <td class="num actions-cell">
                                                <button class="btn text" on:click=move |_| dialog.set(Some((a.clone(), Mode::Restock)))>{icon("plus")}{move || x.t("restock")}</button>
                                                <button class="btn text" on:click=move |_| dialog.set(Some((b.clone(), Mode::Count)))>{move || x.t("count")}</button>
                                            </td>
                                        </tr>
                                    }
                                }).collect_view()}
                            </tbody>
                        </table></div>
                    </Show>
                </Show>
            </div>
            <div class="card">
                <h2 class="title-m">{move || x.t("stock_history")}</h2>
                {move || {
                    let m = moves.get();
                    if m.is_empty() { return view! { <div class="empty">{x.t("no_moves")}</div> }.into_any(); }
                    view! {
                        <div class="table-wrap"><table>
                            <thead><tr><th>{x.t("time")}</th><th>{x.t("name")}</th><th class="num">{x.t("change")}</th><th class="num">{x.t("stock")}</th><th>{x.t("reason")}</th><th>{x.t("note")}</th></tr></thead>
                            <tbody>
                                {m.into_iter().map(|mv| {
                                    let d = mv["delta"].as_i64().unwrap_or(0);
                                    let cls = if d > 0 { "num pos" } else if d < 0 { "num neg" } else { "num" };
                                    view! {
                                        <tr style="cursor:default">
                                            <td class="muted" style="white-space:nowrap">{mv["time"].as_str().unwrap_or("").to_string()}</td>
                                            <td>{mv["item"].as_str().unwrap_or("").to_string()}</td>
                                            <td class=cls>{if d > 0 { format!("+{d}") } else { d.to_string() }}</td>
                                            <td class="num">{mv["after"].as_i64().unwrap_or(0)}</td>
                                            <td>{mv["reason"].as_str().unwrap_or("").to_string()}</td>
                                            <td class="muted">{mv["note"].as_str().unwrap_or("").to_string()}</td>
                                        </tr>
                                    }
                                }).collect_view()}
                            </tbody>
                        </table></div>
                    }.into_any()
                }}
            </div>
            {move || dialog.get().map(|(it, mode)| view! { <StockDialog item=it mode=mode dialog=dialog on_done=Callback::new(move |_| reload())/> })}
        </div>
    }
}

#[component]
fn StockDialog(item: Item, mode: Mode, dialog: RwSignal<Option<(Item, Mode)>>, on_done: Callback<()>) -> impl IntoView {
    let x = ctx();
    let amount = RwSignal::new(if mode == Mode::Count { item.stock.max(0).to_string() } else { String::new() });
    let note = RwSignal::new(String::new());
    let busy = RwSignal::new(false);
    let id = item.id;
    let submit = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        let Ok(n) = amount.get_untracked().trim().parse::<i64>() else { return x.toast(x.tu("enter_number")) };
        let body = match mode {
            Mode::Restock => json!({"item_id": id, "delta": n, "restock": true, "note": note.get_untracked()}),
            Mode::Count => json!({"item_id": id, "set": n, "note": note.get_untracked()}),
        };
        busy.set(true);
        spawn_local(async move {
            match api::post::<Value>("/api/stock", &body).await {
                Ok(_) => {
                    x.toast(x.tu("saved"));
                    dialog.set(None);
                    on_done.run(());
                }
                Err(e) => x.fail(e),
            }
            busy.set(false);
        });
    };
    view! {
        <div class="scrim" on:click=move |_| dialog.set(None)>
            <form class="dialog" on:click=|e| e.stop_propagation() on:submit=submit>
                <h2 class="headline-s">{move || x.t(if mode == Mode::Restock { "restock" } else { "count" })}" · "{item.name.clone()}</h2>
                <p class="body-s muted" style="margin:0">{move || format!("{} {}", x.t("stock_now"), item.stock)}</p>
                <div class="field">
                    <input type="number" inputmode="numeric" autofocus prop:value=move || amount.get() on:input=move |e| amount.set(event_target_value(&e))/>
                    <label>{move || x.t(if mode == Mode::Restock { "add_qty" } else { "counted_qty" })}</label>
                </div>
                <div class="field">
                    <input prop:value=move || note.get() on:input=move |e| note.set(event_target_value(&e))/>
                    <label>{move || x.t("note")}</label>
                </div>
                <div class="actions">
                    <button type="button" class="btn text" on:click=move |_| dialog.set(None)>{move || x.t("cancel")}</button>
                    <button type="submit" class="btn filled" disabled=move || busy.get()>{move || x.t("save")}</button>
                </div>
            </form>
        </div>
    }
}
