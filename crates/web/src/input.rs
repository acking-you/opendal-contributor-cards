//! Listeners: each turns a browser event into an [`Ev`] on the queue and
//! returns. They live as long as the page. A few only touch the page's own
//! look (the card held up in the share sheet, the tooltips, the mouse's
//! place as CSS variables) and so need no frame.

use cards_scene::{Layout, PointerKind};
use glam::Vec2;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use web_sys::{
    Element, Event, EventTarget, HtmlCanvasElement, HtmlElement, HtmlInputElement, KeyboardEvent,
    PointerEvent, WheelEvent,
};

use crate::app::{Ev, Queue};
use crate::dom;
use crate::error::WebError;

fn on<E: JsCast + 'static>(
    target: &EventTarget,
    name: &str,
    passive: bool,
    f: impl FnMut(E) + 'static,
) -> Result<(), WebError> {
    let mut f = f;
    let cb = Closure::<dyn FnMut(Event)>::new(move |e: Event| {
        if let Ok(e) = e.dyn_into::<E>() {
            f(e);
        }
    });
    let opts = web_sys::AddEventListenerOptions::new();
    opts.set_passive(passive);
    target.add_event_listener_with_callback_and_add_event_listener_options(
        name,
        cb.as_ref().unchecked_ref(),
        &opts,
    )?;
    // the listener lives as long as the page
    cb.forget();
    Ok(())
}

fn kind(e: &PointerEvent) -> PointerKind {
    match e.pointer_type().as_str() {
        "touch" => PointerKind::Touch,
        "pen" => PointerKind::Pen,
        _ => PointerKind::Mouse,
    }
}

fn push(q: &Queue, ev: Ev) {
    q.borrow_mut().push_back(ev);
}

pub fn attach(q: &Queue, canvas: &HtmlCanvasElement) -> Result<(), WebError> {
    let w = dom::window()?;
    let doc = dom::document()?;
    let c: &EventTarget = canvas.as_ref();

    let (q1, cv) = (q.clone(), canvas.clone());
    on::<PointerEvent>(c, "pointerdown", false, move |e| {
        let _ = cv.set_pointer_capture(e.pointer_id());
        push(
            &q1,
            Ev::PointerDown {
                id: e.pointer_id(),
                kind: kind(&e),
                at: Vec2::new(e.offset_x() as f32, e.offset_y() as f32),
            },
        );
    })?;
    let q2 = q.clone();
    on::<PointerEvent>(c, "pointermove", true, move |e| {
        push(
            &q2,
            Ev::PointerMove {
                id: e.pointer_id(),
                kind: kind(&e),
                at: Vec2::new(e.offset_x() as f32, e.offset_y() as f32),
            },
        );
    })?;
    let q3 = q.clone();
    let asked = std::rc::Rc::new(std::cell::Cell::new(false));
    on::<PointerEvent>(c, "pointerup", true, move |e| {
        // iOS lets a page read the phone's tilt only once asked, in a gesture
        if e.pointer_type() == "touch" && !asked.replace(true) {
            ask_motion();
        }
        push(
            &q3,
            Ev::PointerUp {
                id: e.pointer_id(),
                at: Vec2::new(e.offset_x() as f32, e.offset_y() as f32),
            },
        );
    })?;
    let q4 = q.clone();
    on::<PointerEvent>(c, "pointercancel", true, move |e| {
        push(&q4, Ev::PointerCancel { id: e.pointer_id() })
    })?;
    let q5 = q.clone();
    on::<PointerEvent>(c, "pointerleave", true, move |_| {
        push(&q5, Ev::PointerLeave)
    })?;
    let q6 = q.clone();
    on::<WheelEvent>(c, "wheel", false, move |e| {
        e.prevent_default();
        let scale = match e.delta_mode() {
            1 => 32.0,
            2 => 400.0,
            _ => 1.0,
        };
        // a pinch on a trackpad arrives as a wheel with ctrl held
        let k = if e.ctrl_key() { 4.0 } else { 1.0 };
        push(
            &q6,
            Ev::Wheel {
                dy: e.delta_y() as f32 * scale * k,
            },
        );
    })?;

    let q7 = q.clone();
    on::<KeyboardEvent>(w.as_ref(), "keydown", false, move |e| {
        let typing = e
            .target()
            .and_then(|t| t.dyn_into::<Element>().ok())
            .is_some_and(|t| matches!(t.tag_name().as_str(), "INPUT" | "TEXTAREA"));
        if typing || e.meta_key() || e.ctrl_key() || e.alt_key() {
            if (e.meta_key() || e.ctrl_key()) && e.key().eq_ignore_ascii_case("k") {
                e.prevent_default();
                if let Ok(i) = dom::by_id::<HtmlInputElement>("q") {
                    let _ = i.focus();
                    i.select();
                }
            }
            return;
        }
        let key = e.key();
        // a control reached by the keyboard presses itself (one only
        // clicked keeps the focus but not the keys); a link standing in
        // for a button takes the space bar as well as Enter
        if key == " " || key == "Enter" {
            let control = e
                .target()
                .and_then(|t| t.dyn_into::<HtmlElement>().ok())
                .filter(|t| {
                    (matches!(t.tag_name().as_str(), "BUTTON" | "A")
                        || t.get_attribute("role").as_deref() == Some("button"))
                        && t.matches(":focus-visible").unwrap_or(false)
                });
            if let Some(t) = control {
                if key == " " && t.tag_name() != "BUTTON" {
                    e.prevent_default();
                    t.click();
                }
                return;
            }
        }
        if key == "/" {
            e.prevent_default();
            if let Ok(i) = dom::by_id::<HtmlInputElement>("q") {
                let _ = i.focus();
            }
            return;
        }
        if key == " " || key.starts_with("Arrow") {
            e.prevent_default();
        }
        push(
            &q7,
            Ev::Key {
                key: if key.len() == 1 {
                    key.to_lowercase()
                } else {
                    key
                },
            },
        );
    })?;
    let q8 = q.clone();
    on::<Event>(w.as_ref(), "resize", true, move |_| push(&q8, Ev::Resize))?;
    let q9 = q.clone();
    on::<Event>(w.as_ref(), "popstate", true, move |_| {
        push(&q9, Ev::PopState)
    })?;
    let q10 = q.clone();
    on::<web_sys::DeviceOrientationEvent>(w.as_ref(), "deviceorientation", true, move |e| {
        if let (Some(b), Some(g)) = (e.beta(), e.gamma()) {
            push(
                &q10,
                Ev::Orientation {
                    beta: b as f32,
                    gamma: g as f32,
                },
            );
        }
    })?;

    let search: HtmlInputElement = dom::by_id("q")?;
    let q11 = q.clone();
    let s2 = search.clone();
    on::<Event>(search.as_ref(), "input", true, move |_| {
        push(&q11, Ev::Search(s2.value()))
    })?;
    let q12 = q.clone();
    on::<KeyboardEvent>(search.as_ref(), "keydown", false, move |e| {
        let k = e.key();
        if matches!(k.as_str(), "ArrowDown" | "ArrowUp" | "Enter" | "Escape") {
            e.prevent_default();
            push(&q12, Ev::SearchKey(k));
        }
    })?;
    let results: Element = dom::by_id("results")?;
    let q13 = q.clone();
    on::<web_sys::MouseEvent>(results.as_ref(), "pointerdown", false, move |e| {
        let card = e
            .target()
            .and_then(|t| t.dyn_into::<Element>().ok())
            .and_then(|t| t.closest("[data-card]").ok().flatten());
        if let Some(i) = card
            .and_then(|c| c.get_attribute("data-card"))
            .and_then(|s| s.parse().ok())
        {
            e.prevent_default();
            push(&q13, Ev::Pick(i));
        }
    })?;

    // a card's link in the list opens it here, in the world
    if let Some(main) = doc.get_element_by_id("main") {
        let q15 = q.clone();
        on::<web_sys::MouseEvent>(main.as_ref(), "click", false, move |e| {
            if e.meta_key() || e.ctrl_key() || e.shift_key() || e.button() != 0 {
                return;
            }
            let Some(a) = e
                .target()
                .and_then(|t| t.dyn_into::<Element>().ok())
                .and_then(|t| t.closest("a[href]").ok().flatten())
            else {
                return;
            };
            let href = a.get_attribute("href").unwrap_or_default();
            let Some(rest) = href.split("/c/").nth(1) else {
                return;
            };
            let id = rest.trim_end_matches('/');
            if id.is_empty() || id.contains('/') {
                return;
            }
            e.prevent_default();
            let id = js_sys::decode_uri_component(id)
                .ok()
                .and_then(|v| v.as_string())
                .unwrap_or_else(|| id.to_owned());
            push(&q15, Ev::OpenId(id));
        })?;
    }
    let q16 = q.clone();
    on::<Event>(c, "webglcontextlost", false, move |e| {
        e.prevent_default();
        push(&q16, Ev::ContextLost);
    })?;

    let toast: Element = dom::by_id("toast")?;
    for host in [
        "panel", "top", "dock", "hint", "intro", "lit", "sheet", "labels",
    ] {
        let Some(el) = doc.get_element_by_id(host) else {
            continue;
        };
        let q14 = q.clone();
        let toast = toast.clone();
        on::<web_sys::MouseEvent>(el.as_ref(), "click", false, move |e| {
            let Some(t) = e.target().and_then(|t| t.dyn_into::<Element>().ok()) else {
                return;
            };
            // a word in the world
            if let Some(l) = t.closest(".label[data-label]").ok().flatten() {
                if let Some(v) = l.get_attribute("data-label") {
                    push(&q14, Ev::Act(format!("label|{v}")));
                }
                return;
            }
            if let Some(b) = t.closest("[data-layout]").ok().flatten() {
                e.prevent_default();
                if let Some(l) = b
                    .get_attribute("data-layout")
                    .as_deref()
                    .and_then(Layout::from_key)
                {
                    push(&q14, Ev::Layout(l));
                }
                return;
            }
            if let Some(b) = t.closest("[data-act]").ok().flatten() {
                let act = b.get_attribute("data-act").unwrap_or_default();
                // these need the click's own gesture: done here, not in a frame
                match act.as_str() {
                    "native-share" => {
                        crate::share::share_here(&toast);
                        return;
                    }
                    "copy-link" => {
                        crate::share::copy_link(&toast, "Link copied");
                        return;
                    }
                    "copy-card" => {
                        crate::share::copy_link(&toast, "Link to this card copied");
                        return;
                    }
                    _ => {}
                }
                e.prevent_default();
                push(&q14, Ev::Act(act));
                return;
            }
            // the card held up in the share sheet turns over when pressed
            if let Some(h) = t.closest("#holo").ok().flatten() {
                crate::share::turn(&h);
            }
        })?;
    }
    holo()?;
    tips()?;
    // the mouse's place over the page, for whatever leans after it
    if let Some(root) = doc.document_element() {
        on::<PointerEvent>(w.as_ref(), "pointermove", true, move |e| {
            if e.pointer_type() != "mouse" {
                return;
            }
            let Ok(win) = dom::window() else { return };
            let (vw, vh) = (
                win.inner_width()
                    .ok()
                    .and_then(|v| v.as_f64())
                    .unwrap_or(1.0),
                win.inner_height()
                    .ok()
                    .and_then(|v| v.as_f64())
                    .unwrap_or(1.0),
            );
            let x = f64::from(e.client_x()) / vw.max(1.0) * 2.0 - 1.0;
            let y = f64::from(e.client_y()) / vh.max(1.0) * 2.0 - 1.0;
            dom::style(&root, "--px", &format!("{x:.3}"));
            dom::style(&root, "--py", &format!("{y:.3}"));
        })?;
    }
    Ok(())
}

/// The card in the share sheet turns to face the pointer and catches its
/// light: CSS variables for its angle and the light's place.
fn holo() -> Result<(), WebError> {
    let Some(holo) = dom::document()?.get_element_by_id("holo") else {
        return Ok(());
    };
    let el = holo.clone();
    on::<PointerEvent>(holo.as_ref(), "pointermove", true, move |e| {
        let r = el.get_bounding_client_rect();
        let x = ((f64::from(e.client_x()) - r.left()) / r.width().max(1.0)).clamp(0.0, 1.0);
        let y = ((f64::from(e.client_y()) - r.top()) / r.height().max(1.0)).clamp(0.0, 1.0);
        dom::class(&el, "active", true);
        dom::style(&el, "--ry", &format!("{:.2}deg", (x - 0.5) * 28.0));
        dom::style(&el, "--rx", &format!("{:.2}deg", (0.5 - y) * 22.0));
        dom::style(&el, "--mx", &format!("{:.1}%", x * 100.0));
        dom::style(&el, "--my", &format!("{:.1}%", y * 100.0));
        let off = ((x - 0.5).powi(2) + (y - 0.5).powi(2)).sqrt() * 2.0;
        dom::style(&el, "--hyp", &format!("{:.3}", off.min(1.0)));
    })?;
    let el = holo.clone();
    on::<PointerEvent>(holo.as_ref(), "pointerleave", true, move |_| {
        dom::class(&el, "active", false);
        for v in ["--ry", "--rx", "--mx", "--my", "--hyp"] {
            if let Some(h) = el.dyn_ref::<HtmlElement>() {
                let _ = h.style().remove_property(v);
            }
        }
    })?;
    let el = holo.clone();
    on::<KeyboardEvent>(holo.as_ref(), "keydown", false, move |e| {
        if e.key() == "Enter" || e.key() == " " {
            e.prevent_default();
            e.stop_propagation();
            crate::share::turn(&el);
        }
    })?;
    Ok(())
}

/// Anything with a `data-tip` says it in the tooltip while pointed at.
fn tips() -> Result<(), WebError> {
    let doc = dom::document()?;
    let tip: Element = dom::by_id("tip")?;
    let mine = std::rc::Rc::new(std::cell::Cell::new(false));
    let (t, m) = (tip.clone(), mine.clone());
    on::<PointerEvent>(doc.as_ref(), "pointermove", true, move |e| {
        let over = e
            .target()
            .and_then(|t| t.dyn_into::<Element>().ok())
            .and_then(|t| t.closest("[data-tip]").ok().flatten());
        match over.and_then(|o| o.get_attribute("data-tip")) {
            Some(words) if e.pointer_type() == "mouse" => {
                let (head, rest) = words.split_once(" · ").unwrap_or((words.as_str(), ""));
                dom::html(
                    &t,
                    &format!(
                        "<b>{}</b>{}",
                        dom::esc(head),
                        if rest.is_empty() {
                            String::new()
                        } else {
                            format!("<span>{}</span>", dom::esc(rest))
                        }
                    ),
                );
                dom::style(
                    &t,
                    "transform",
                    &format!(
                        "translate3d({}px,{}px,0)",
                        e.client_x() + 14,
                        e.client_y() + 16
                    ),
                );
                dom::show(&t, true);
                m.set(true);
            }
            _ => {
                if m.replace(false) {
                    dom::show(&t, false);
                }
            }
        }
    })?;
    // a press does what the tip said, and the tip goes until the pointer
    // moves again (what was pressed may have faded out from under it)
    let (t, m) = (tip, mine);
    on::<PointerEvent>(doc.as_ref(), "pointerdown", true, move |_| {
        if m.replace(false) {
            dom::show(&t, false);
        }
    })?;
    Ok(())
}

fn ask_motion() {
    let Ok(w) = dom::window() else { return };
    let Ok(ctor) = js_sys::Reflect::get(&w, &"DeviceOrientationEvent".into()) else {
        return;
    };
    let Ok(ask) = js_sys::Reflect::get(&ctor, &"requestPermission".into()) else {
        return;
    };
    if let Some(f) = ask.dyn_ref::<js_sys::Function>() {
        let _ = f.call0(&ctor);
    }
}
