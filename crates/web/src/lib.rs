//! The browser half of the contributor cards: a WebGL2 world drawn from
//! Rust compiled to WebAssembly.
//!
//! It boots from the page the site builder wrote: `data-root` on `<html>`
//! says where the site lives, `data-focus` on `<body>` which card to open.
//! It fetches the world (postcard), the avatar atlas, builds the renderer
//! and runs one frame loop. Without WebGL2 the page's HTML stands on its own.

mod app;
mod canvas2d;
mod dom;
mod error;
mod input;
mod net;
mod render;
mod share;
mod textures;
mod ui;

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use cards_model::World;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use web_sys::{Element, HtmlCanvasElement};

use crate::app::App;
use crate::error::WebError;

thread_local! {
    static APP: RefCell<std::rc::Weak<RefCell<App>>> = const { RefCell::new(std::rc::Weak::new()) };
}

/// The world's state in words, for checking it from the console or a test:
/// the mode, the camera, the card in focus and where it stands.
#[wasm_bindgen(js_name = cardsState)]
pub fn cards_state() -> String {
    APP.with(|a| match a.borrow().upgrade() {
        Some(app) => match app.try_borrow() {
            Ok(app) => app.describe(),
            Err(_) => "busy".to_owned(),
        },
        None => "not running".to_owned(),
    })
}

#[wasm_bindgen(start)]
pub fn start() {
    console_error_panic_hook::set_once();
    wasm_bindgen_futures::spawn_local(async {
        if let Err(e) = boot().await {
            e.log();
            fall_back(&e);
        }
    });
}

fn root_url() -> Result<String, WebError> {
    let doc = dom::document()?;
    let rel = doc
        .document_element()
        .and_then(|e| e.get_attribute("data-root"))
        .unwrap_or_default();
    let here = dom::window()?.location().href()?;
    let url = web_sys::Url::new_with_base(if rel.is_empty() { "./" } else { &rel }, &here)?;
    let mut s = url.href();
    if let Some(q) = s.find(['?', '#']) {
        s.truncate(q);
    }
    Ok(s)
}

fn progress(text: &str, share: f32) {
    if let Some(l) = dom::query("#loader p") {
        dom::text(&l, text);
    }
    if let Some(b) = dom::query("#loader i") {
        dom::style(&b, "transform", &format!("scaleX({share:.3})"));
    }
}

async fn boot() -> Result<(), WebError> {
    let doc = dom::document()?;
    let html = doc.document_element().ok_or(WebError::Missing("html"))?;
    let root = root_url()?;
    let version = html.get_attribute("data-v").unwrap_or_default();
    let canvas: HtmlCanvasElement = dom::by_id("gl")?;
    // the address changes as cards are opened; links written relative to
    // this page must keep pointing where they did
    absolutize()?;

    progress("Reading the ledger…", 0.15);
    let world_url = format!("{root}data/world.bin?v={version}");
    let atlas_url = format!("{root}avatars/atlas.jpg?v={version}");
    let (bytes, atlas) =
        futures_join(crate::net::bytes(&world_url), crate::net::image(&atlas_url)).await;
    let world = World::decode(&bytes?)?;
    let atlas = atlas?;
    progress(
        &format!("Gathering {} contributors…", world.cards.len()),
        0.7,
    );

    let queue: app::Queue = Rc::new(RefCell::new(VecDeque::new()));
    let app = Rc::new(RefCell::new(App::new(
        world,
        root,
        atlas,
        canvas.clone(),
        queue.clone(),
    )?));
    input::attach(&queue, &canvas)?;
    if let Some(id) = doc.body().and_then(|b| b.get_attribute("data-focus")) {
        app.borrow_mut().open(&id);
    }
    dom::class(&html, "live", true);
    progress("", 1.0);
    if let Some(l) = dom::query("#loader") {
        dom::class(&l, "done", true);
    }
    APP.with(|a| *a.borrow_mut() = Rc::downgrade(&app));
    run(app);
    Ok(())
}

/// Rewrites every relative link, source and stylesheet `url()` in the page
/// as an absolute one.
fn absolutize() -> Result<(), WebError> {
    let here = dom::window()?.location().href()?;
    let resolve = |rel: &str| {
        web_sys::Url::new_with_base(rel, &here)
            .map(|u| u.href())
            .ok()
    };
    for attr in ["href", "src"] {
        for el in dom::query_all(&format!("[{attr}]")) {
            let Some(v) = el.get_attribute(attr) else {
                continue;
            };
            if v.starts_with('#')
                || v.contains("://")
                || v.starts_with("mailto:")
                || v.starts_with("data:")
            {
                continue;
            }
            if let Some(abs) = resolve(&v) {
                let _ = el.set_attribute(attr, &abs);
            }
        }
    }
    for el in dom::query_all("[style*='url(']") {
        let Some(style) = el.get_attribute("style") else {
            continue;
        };
        let mut out = String::with_capacity(style.len() + 64);
        let mut rest = style.as_str();
        while let Some(at) = rest.find("url(") {
            let (head, tail) = rest.split_at(at + 4);
            out.push_str(head);
            let end = tail.find(')').unwrap_or(tail.len());
            let (path, after) = tail.split_at(end);
            let path = path.trim_matches(|c| c == '"' || c == '\'');
            match resolve(path).filter(|_| !path.contains("://")) {
                Some(abs) => out.push_str(&abs),
                None => out.push_str(path),
            }
            rest = after;
        }
        out.push_str(rest);
        let _ = el.set_attribute("style", &out);
    }
    Ok(())
}

/// Both futures at once.
async fn futures_join<A: std::future::Future, B: std::future::Future>(
    a: A,
    b: B,
) -> (A::Output, B::Output) {
    let (a, b) = (Box::pin(a), Box::pin(b));
    let mut a = Some(a);
    let mut b = Some(b);
    let mut ra = None;
    let mut rb = None;
    std::future::poll_fn(move |cx| {
        if let Some(f) = a.as_mut()
            && let std::task::Poll::Ready(v) = f.as_mut().poll(cx)
        {
            ra = Some(v);
            a = None;
        }
        if let Some(f) = b.as_mut()
            && let std::task::Poll::Ready(v) = f.as_mut().poll(cx)
        {
            rb = Some(v);
            b = None;
        }
        if a.is_none() && b.is_none() {
            match (ra.take(), rb.take()) {
                (Some(x), Some(y)) => std::task::Poll::Ready((x, y)),
                _ => std::task::Poll::Pending,
            }
        } else {
            std::task::Poll::Pending
        }
    })
    .await
}

/// The frame loop: one `requestAnimationFrame` after another, for as long as
/// the page lives.
fn run(app: Rc<RefCell<App>>) {
    type Tick = Rc<RefCell<Option<Closure<dyn FnMut(f64)>>>>;
    let tick: Tick = Rc::new(RefCell::new(None));
    let again = tick.clone();
    *tick.borrow_mut() = Some(Closure::new(move |now: f64| {
        let failed = match app.try_borrow_mut() {
            Ok(mut a) => a.frame(now).err(),
            Err(_) => None,
        };
        if let Some(e) = failed {
            e.log();
        }
        if let (Ok(w), Some(cb)) = (dom::window(), again.borrow().as_ref()) {
            let _ = w.request_animation_frame(cb.as_ref().unchecked_ref());
        }
    }));
    if let (Ok(w), Some(cb)) = (dom::window(), tick.borrow().as_ref()) {
        let _ = w.request_animation_frame(cb.as_ref().unchecked_ref());
    }
}

/// Without the world, the page's own HTML (the roster, the card's record)
/// is the page.
fn fall_back(e: &WebError) {
    let Ok(doc) = dom::document() else { return };
    if let Some(html) = doc.document_element() {
        dom::class(&html, "live", false);
        dom::class(&html, "flat", true);
    }
    if let Some(l) = doc.get_element_by_id("loader") {
        let el: &Element = l.unchecked_ref();
        dom::class(el, "done", true);
    }
    let why = match e {
        WebError::Gl(cards_gl::GlError::NoContext) => {
            "This browser cannot draw the 3D world (no WebGL2), so here is everyone as a list."
        }
        _ => "The 3D world could not start, so here is everyone as a list.",
    };
    if let Some(n) = doc.get_element_by_id("notice") {
        dom::text(&n, why);
        dom::show(&n, true);
    }
}
