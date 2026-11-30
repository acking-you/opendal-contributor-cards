//! Taking a card away: a picture of both its faces, the link, the share
//! sheet with the card to hold up to the light.

use cards_model::{Card, World};
use cards_paint::{Env, Face, Land, Side};
use wasm_bindgen::prelude::*;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{Blob, HtmlAnchorElement, HtmlCanvasElement, HtmlImageElement};

use crate::canvas2d::{Canvas2d, Source};
use crate::dom;
use crate::error::WebError;
use crate::textures::terrain_of;

const W: f64 = 1000.0;
const H: f64 = 631.0;

/// Their picture to paint with, and the rectangle of it to use: the big
/// one when it has arrived, else their tile of the atlas.
fn picture(
    c: &Card,
    atlas: &HtmlImageElement,
    big: Option<&HtmlImageElement>,
) -> Option<(Source, [f32; 4])> {
    match (big, &c.avatar) {
        (Some(im), _) => Some((
            Source::Image(im.clone()),
            [
                0.0,
                0.0,
                im.natural_width() as f32,
                im.natural_height() as f32,
            ],
        )),
        (None, Some(a)) => {
            let t = cards_model::ATLAS_TILE as f32;
            Some((
                Source::Image(atlas.clone()),
                [
                    (a.tile % cards_model::ATLAS_COLUMNS) as f32 * t,
                    (a.tile / cards_model::ATLAS_COLUMNS) as f32 * t,
                    t,
                    t,
                ],
            ))
        }
        (None, None) => None,
    }
}

/// Both faces, whole, as canvases `width` pixels wide: the cards held up in
/// the share sheet.
pub fn faces(
    world: &World,
    c: &Card,
    atlas: &HtmlImageElement,
    big: Option<&HtmlImageElement>,
    width: u32,
) -> Result<[HtmlCanvasElement; 2], WebError> {
    let terrain = terrain_of(world, c);
    let land = Land::trace(&terrain.sample(144, 91));
    let pic = picture(c, atlas, big);
    let env = Env {
        world,
        peaks: &terrain.peaks,
        face: pic.as_ref().map(|(image, src)| Face { image, src: *src }),
    };
    let paint = |side: Side| -> Result<HtmlCanvasElement, WebError> {
        let mut out = Canvas2d::new(width, W, H)?;
        let k = f64::from(width) / W;
        let _ = out.ctx().set_transform(k, 0.0, 0.0, k, 0.0, 0.0);
        cards_paint::face(&mut out, c, &env, &land, side);
        Ok(out.canvas)
    };
    Ok([paint(Side::Front)?, paint(Side::Back)?])
}

/// Both faces, one above the other on the card's own dark ground, as a PNG
/// download: drawn by the same painter as the link previews, onto a canvas.
pub fn save_card(
    world: &World,
    c: &Card,
    atlas: &HtmlImageElement,
    big: Option<&HtmlImageElement>,
) -> Result<(), WebError> {
    let k = 2.0;
    let (pad, gap) = (80.0, 56.0);
    let (ow, oh) = (W + pad * 2.0, H * 2.0 + gap + pad * 2.0);
    let mut out = Canvas2d::new((ow * k) as u32, ow, oh)?;
    {
        let x = out.ctx();
        let _ = x.set_transform(k, 0.0, 0.0, k, 0.0, 0.0);
        x.set_fill_style_str("#06080b");
        x.fill_rect(0.0, 0.0, ow, oh);
    }
    let terrain = terrain_of(world, c);
    let land = Land::trace(&terrain.sample(144, 91));
    let pic = picture(c, atlas, big);
    let env = Env {
        world,
        peaks: &terrain.peaks,
        face: pic.as_ref().map(|(image, src)| Face { image, src: *src }),
    };
    for (i, side) in [Side::Front, Side::Back].into_iter().enumerate() {
        let top = pad + i as f64 * (H + gap);
        {
            let x = out.ctx();
            x.save();
            x.set_shadow_color("rgba(0,0,0,0.6)");
            x.set_shadow_blur(60.0 * k);
            x.set_shadow_offset_y(28.0 * k);
            rrect(x, pad, top, W, H, 32.0);
            x.set_fill_style_str("#0a0d11");
            x.fill();
            x.restore();
            x.save();
            let _ = x.translate(pad, top);
        }
        cards_paint::face(&mut out, c, &env, &land, side);
        out.ctx().restore();
    }
    let name = format!("{}-card-{}.png", world.site.short.to_lowercase(), c.id);
    let done = Closure::once_into_js(move |blob: JsValue| {
        let Some(blob) = blob.dyn_ref::<Blob>() else {
            return;
        };
        let Ok(url) = web_sys::Url::create_object_url_with_blob(blob) else {
            return;
        };
        let Ok(doc) = dom::document() else { return };
        let Some(a) = doc
            .create_element("a")
            .ok()
            .and_then(|e| e.dyn_into::<HtmlAnchorElement>().ok())
        else {
            return;
        };
        a.set_href(&url);
        a.set_download(&name);
        if let Some(body) = doc.body() {
            let _ = body.append_child(&a);
            a.click();
            a.remove();
        }
        let revoke = Closure::once_into_js(move || {
            let _ = web_sys::Url::revoke_object_url(&url);
        });
        if let Ok(w) = dom::window() {
            let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(
                revoke.unchecked_ref(),
                4000,
            );
        }
    });
    out.canvas.to_blob(done.unchecked_ref())?;
    Ok(())
}

fn rrect(x: &web_sys::CanvasRenderingContext2d, px: f64, py: f64, w: f64, h: f64, r: f64) {
    x.begin_path();
    x.move_to(px + r, py);
    x.line_to(px + w - r, py);
    x.quadratic_curve_to(px + w, py, px + w, py + r);
    x.line_to(px + w, py + h - r);
    x.quadratic_curve_to(px + w, py + h, px + w - r, py + h);
    x.line_to(px + r, py + h);
    x.quadratic_curve_to(px, py + h, px, py + h - r);
    x.line_to(px, py + r);
    x.quadratic_curve_to(px, py, px + r, py);
    x.close_path();
}

/// The system share sheet where there is one, else the link copied. Runs
/// inside the click, as both need the reader's gesture.
pub fn share_here(toast: &web_sys::Element) {
    let Ok(w) = dom::window() else { return };
    let url = w.location().href().unwrap_or_default();
    let title = dom::document().map(|d| d.title()).unwrap_or_default();
    let nav = w.navigator();
    let can_share = js_sys::Reflect::has(&nav, &"share".into()).unwrap_or(false);
    if can_share {
        let data = web_sys::ShareData::new();
        data.set_title(&title);
        data.set_url(&url);
        let _ = nav.share_with_data(&data);
        return;
    }
    copy_link(toast, "Link copied");
}

/// The page's address to the clipboard, and a word to say so. Runs inside
/// the reader's gesture (or just after it).
pub fn copy_link(toast: &web_sys::Element, said: &str) {
    let Ok(w) = dom::window() else { return };
    let url = w.location().href().unwrap_or_default();
    let _ = w.navigator().clipboard().write_text(&url);
    say(toast, said);
}

/// A word in the toast, for a moment.
pub fn say(toast: &web_sys::Element, said: &str) {
    let Ok(w) = dom::window() else { return };
    dom::text(toast, said);
    dom::class(toast, "on", true);
    let t = toast.clone();
    let hide = Closure::once_into_js(move || dom::class(&t, "on", false));
    let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(hide.unchecked_ref(), 1800);
}

/// The held-up card turns over, eased while it turns; the easing comes off
/// afterwards so the card follows the pointer without lag again.
pub fn turn(holo: &web_sys::Element) {
    let on = !holo.class_list().contains("flipped");
    dom::class(holo, "turning", true);
    dom::class(holo, "flipped", on);
    let Ok(w) = dom::window() else { return };
    let h = holo.clone();
    let done = Closure::once_into_js(move || dom::class(&h, "turning", false));
    let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(done.unchecked_ref(), 850);
}
