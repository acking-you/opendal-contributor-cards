//! Small helpers over the DOM.

use wasm_bindgen::JsCast;
use web_sys::{Document, Element, HtmlElement, Window};

use crate::error::WebError;

pub fn window() -> Result<Window, WebError> {
    web_sys::window().ok_or(WebError::Missing("window"))
}

pub fn document() -> Result<Document, WebError> {
    window()?.document().ok_or(WebError::Missing("document"))
}

pub fn by_id<T: JsCast>(id: &'static str) -> Result<T, WebError> {
    document()?
        .get_element_by_id(id)
        .and_then(|e| e.dyn_into().ok())
        .ok_or(WebError::Missing(id))
}

pub fn query(sel: &str) -> Option<Element> {
    document().ok()?.query_selector(sel).ok().flatten()
}

pub fn query_all(sel: &str) -> Vec<Element> {
    let Some(list) = document().ok().and_then(|d| d.query_selector_all(sel).ok()) else {
        return Vec::new();
    };
    (0..list.length())
        .filter_map(|i| list.item(i))
        .filter_map(|n| n.dyn_into().ok())
        .collect()
}

pub fn html(el: &Element, s: &str) {
    el.set_inner_html(s);
}

pub fn text(el: &Element, s: &str) {
    el.set_text_content(Some(s));
}

pub fn show(el: &Element, on: bool) {
    if let Some(h) = el.dyn_ref::<HtmlElement>() {
        h.set_hidden(!on);
    }
}

pub fn class(el: &Element, name: &str, on: bool) {
    let _ = el.class_list().toggle_with_force(name, on);
}

pub fn attr(el: &Element, name: &str, value: &str) {
    let _ = el.set_attribute(name, value);
}

pub fn style(el: &Element, prop: &str, value: &str) {
    if let Some(h) = el.dyn_ref::<HtmlElement>() {
        let _ = h.style().set_property(prop, value);
    }
}

pub fn now() -> f64 {
    window()
        .ok()
        .and_then(|w| w.performance())
        .map_or(0.0, |p| p.now())
}

/// Text made safe to put in HTML, attributes included.
pub fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// A path segment made safe to put in a URL.
pub fn enc(s: &str) -> String {
    js_sys::encode_uri_component(s)
        .as_string()
        .unwrap_or_default()
}

pub fn media(query: &str) -> bool {
    window()
        .ok()
        .and_then(|w| w.match_media(query).ok().flatten())
        .is_some_and(|m| m.matches())
}
