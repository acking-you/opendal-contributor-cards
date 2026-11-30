//! Taking a card away: a picture of both its faces, the link, the share
//! sheet.

use cards_model::{Card, World};
use cards_paint::{Env, Face, Land, Side};
use wasm_bindgen::prelude::*;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{Blob, HtmlAnchorElement, HtmlImageElement};

use crate::canvas2d::{Canvas2d, Source};
use crate::dom;
use crate::error::WebError;
use crate::textures::terrain_of;

const W: f64 = 1000.0;
const H: f64 = 631.0;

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
    let source;
    let face = match (big, &c.avatar) {
        (Some(im), _) => {
            source = Source::Image(im.clone());
            Some(Face {
                image: &source,
                src: [
                    0.0,
                    0.0,
                    im.natural_width() as f32,
                    im.natural_height() as f32,
                ],
            })
        }
        (None, Some(a)) => {
            source = Source::Image(atlas.clone());
            let t = cards_model::ATLAS_TILE as f32;
            let (sx, sy) = (
                (a.tile % cards_model::ATLAS_COLUMNS) as f32 * t,
                (a.tile / cards_model::ATLAS_COLUMNS) as f32 * t,
            );
            Some(Face {
                image: &source,
                src: [sx, sy, t, t],
            })
        }
        (None, None) => None,
    };
    let env = Env {
        world,
        peaks: &terrain.peaks,
        face,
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
    let can_share = js_sys::Reflect::has(&nav, &"share".into()).unwrap_or(false)
        && dom::media("(pointer: coarse)");
    if can_share {
        let data = web_sys::ShareData::new();
        data.set_title(&title);
        data.set_url(&url);
        let _ = nav.share_with_data(&data);
        return;
    }
    let _ = nav.clipboard().write_text(&url);
    dom::text(toast, "Link copied");
    dom::class(toast, "on", true);
    let t = toast.clone();
    let hide = Closure::once_into_js(move || dom::class(&t, "on", false));
    let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(hide.unchecked_ref(), 1800);
}
