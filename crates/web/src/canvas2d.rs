//! The painter's surface in the browser: a 2D canvas, which sets type with
//! the system's own fonts (every script included) on the GPU, ready to be
//! uploaded as a texture.

use cards_paint::{Family, Font, Rgba, Surface};
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{CanvasRenderingContext2d, HtmlCanvasElement, HtmlImageElement};

use crate::error::WebError;

pub const SANS: &str = r#"system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, "Helvetica Neue", Arial, "Noto Sans", "PingFang SC", "Hiragino Sans", "Microsoft YaHei", sans-serif"#;
pub const MONO: &str = r#"ui-monospace, "SF Mono", SFMono-Regular, "Cascadia Code", "JetBrains Mono", "Roboto Mono", Menlo, Consolas, "Liberation Mono", monospace"#;

/// Something a canvas can draw from.
pub enum Source {
    Image(HtmlImageElement),
}

pub struct Canvas2d {
    pub canvas: HtmlCanvasElement,
    ctx: CanvasRenderingContext2d,
    /// Canvas pixels per card unit.
    scale: f64,
    font: Option<Font>,
    /// Whether the context sets letter-spacing itself.
    spacing: bool,
    /// The letter-spacing the context has, when known.
    spacing_now: Option<f32>,
}

fn css(c: Rgba) -> String {
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!(
        "rgba({},{},{},{:.3})",
        b(c.r),
        b(c.g),
        b(c.b),
        c.a.clamp(0.0, 1.0)
    )
}

impl Canvas2d {
    /// A canvas `width` pixels wide for a face of `units_w` × `units_h`.
    pub fn new(width: u32, units_w: f64, units_h: f64) -> Result<Self, WebError> {
        let doc = crate::dom::document()?;
        let canvas: HtmlCanvasElement = doc
            .create_element("canvas")?
            .dyn_into()
            .map_err(|_| WebError::Missing("canvas"))?;
        let scale = f64::from(width) / units_w;
        canvas.set_width(width);
        canvas.set_height((units_h * scale).round() as u32);
        let ctx: CanvasRenderingContext2d = canvas
            .get_context("2d")?
            .and_then(|c| c.dyn_into().ok())
            .ok_or(WebError::Missing("a 2D canvas context"))?;
        let spacing =
            js_sys::Reflect::has(&ctx, &JsValue::from_str("letterSpacing")).unwrap_or(false);
        ctx.set_text_baseline("alphabetic");
        Ok(Self {
            canvas,
            ctx,
            scale,
            font: None,
            spacing,
            spacing_now: None,
        })
    }

    pub fn ctx(&self) -> &CanvasRenderingContext2d {
        &self.ctx
    }

    fn set_spacing(&mut self, px: f32) {
        if self.spacing && self.spacing_now.is_none_or(|now| (px - now).abs() > 1e-3) {
            let _ = js_sys::Reflect::set(
                &self.ctx,
                &JsValue::from_str("letterSpacing"),
                &JsValue::from_str(&format!("{px}px")),
            );
            self.spacing_now = Some(px);
        }
    }

    fn width_of(&self, s: &str) -> f32 {
        self.ctx
            .measure_text(s)
            .map(|m| m.width() as f32)
            .unwrap_or(0.0)
    }

    fn rrect_path(&self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        let (x, y, w, h) = (f64::from(x), f64::from(y), f64::from(w), f64::from(h));
        let r = f64::from(r).min(w / 2.0).min(h / 2.0).max(0.0);
        let c = &self.ctx;
        c.begin_path();
        c.move_to(x + r, y);
        c.line_to(x + w - r, y);
        c.quadratic_curve_to(x + w, y, x + w, y + r);
        c.line_to(x + w, y + h - r);
        c.quadratic_curve_to(x + w, y + h, x + w - r, y + h);
        c.line_to(x + r, y + h);
        c.quadratic_curve_to(x, y + h, x, y + h - r);
        c.line_to(x, y + r);
        c.quadratic_curve_to(x, y, x + r, y);
        c.close_path();
    }
}

impl Surface for Canvas2d {
    type Image = Source;

    fn clear(&mut self) {
        let c = &self.ctx;
        let _ = c.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
        c.clear_rect(
            0.0,
            0.0,
            f64::from(self.canvas.width()),
            f64::from(self.canvas.height()),
        );
        let _ = c.set_transform(self.scale, 0.0, 0.0, self.scale, 0.0, 0.0);
    }

    fn save(&mut self) {
        self.ctx.save();
    }

    fn restore(&mut self) {
        self.ctx.restore();
        // restore() brings back the font and spacing of the save
        self.font = None;
        self.spacing_now = None;
    }

    fn clip_rrect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        self.rrect_path(x, y, w, h, r);
        self.ctx.clip();
    }

    fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, c: Rgba) {
        self.ctx.set_fill_style_str(&css(c));
        self.ctx
            .fill_rect(f64::from(x), f64::from(y), f64::from(w), f64::from(h));
    }

    fn fill_rrect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, c: Rgba) {
        self.rrect_path(x, y, w, h, r);
        self.ctx.set_fill_style_str(&css(c));
        self.ctx.fill();
    }

    fn stroke_rrect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, width: f32, c: Rgba) {
        self.rrect_path(x, y, w, h, r);
        self.ctx.set_stroke_style_str(&css(c));
        self.ctx.set_line_width(f64::from(width));
        self.ctx.stroke();
    }

    fn fill_poly(&mut self, pts: &[[f32; 2]], c: Rgba) {
        let Some((first, rest)) = pts.split_first() else {
            return;
        };
        let ctx = &self.ctx;
        ctx.begin_path();
        ctx.move_to(f64::from(first[0]), f64::from(first[1]));
        for p in rest {
            ctx.line_to(f64::from(p[0]), f64::from(p[1]));
        }
        ctx.close_path();
        ctx.set_fill_style_str(&css(c));
        ctx.fill();
    }

    fn set_font(&mut self, font: Font) {
        if self.font == Some(font) {
            return;
        }
        let family = match font.family {
            Family::Sans => SANS,
            Family::Mono => MONO,
        };
        self.ctx
            .set_font(&format!("{} {}px {}", font.weight, font.size, family));
        self.font = Some(font);
    }

    fn measure(&mut self, text: &str, tracking: f32) -> f32 {
        let n = text.chars().count();
        if tracking == 0.0 || n < 2 {
            self.set_spacing(0.0);
            return self.width_of(text);
        }
        if self.spacing {
            self.set_spacing(tracking);
            // the context adds the spacing after the last glyph too
            return self.width_of(text) - tracking;
        }
        self.set_spacing(0.0);
        let mut buf = [0u8; 4];
        text.chars()
            .map(|c| self.width_of(c.encode_utf8(&mut buf)))
            .sum::<f32>()
            + tracking * (n - 1) as f32
    }

    fn fill_text(&mut self, text: &str, x: f32, y: f32, tracking: f32, c: Rgba, inset: bool) {
        let ctx = &self.ctx;
        if inset {
            ctx.set_shadow_color("rgba(0,0,0,0.85)");
            ctx.set_shadow_offset_y(1.5 * self.scale);
            ctx.set_shadow_blur(1.5 * self.scale);
        }
        ctx.set_fill_style_str(&css(c));
        if tracking == 0.0 || self.spacing {
            self.set_spacing(tracking);
            let _ = self.ctx.fill_text(text, f64::from(x), f64::from(y));
        } else {
            self.set_spacing(0.0);
            let mut at = x;
            let mut buf = [0u8; 4];
            for ch in text.chars() {
                let s = ch.encode_utf8(&mut buf);
                let _ = self.ctx.fill_text(s, f64::from(at), f64::from(y));
                at += self.width_of(s) + tracking;
            }
        }
        if inset {
            let ctx = &self.ctx;
            ctx.set_shadow_color("rgba(0,0,0,0)");
            ctx.set_shadow_offset_y(0.0);
            ctx.set_shadow_blur(0.0);
        }
    }

    fn fill_linear(&mut self, rect: [f32; 4], from: [f32; 2], to: [f32; 2], stops: &[(f32, Rgba)]) {
        let [x0, y0] = from.map(f64::from);
        let [x1, y1] = to.map(f64::from);
        let g = self.ctx.create_linear_gradient(x0, y0, x1, y1);
        for (at, c) in stops {
            let _ = g.add_color_stop(*at, &css(*c));
        }
        self.ctx.set_fill_style_canvas_gradient(&g);
        let [x, y, w, h] = rect.map(f64::from);
        self.ctx.fill_rect(x, y, w, h);
    }

    fn fill_radial(
        &mut self,
        rect: [f32; 4],
        centre: [f32; 2],
        r0: f32,
        r1: f32,
        stops: &[(f32, Rgba)],
    ) {
        let [cx, cy] = centre.map(f64::from);
        let Ok(g) = self
            .ctx
            .create_radial_gradient(cx, cy, f64::from(r0), cx, cy, f64::from(r1))
        else {
            return;
        };
        for (at, c) in stops {
            let _ = g.add_color_stop(*at, &css(*c));
        }
        self.ctx.set_fill_style_canvas_gradient(&g);
        let [x, y, w, h] = rect.map(f64::from);
        self.ctx.fill_rect(x, y, w, h);
    }

    fn stroke_segments(&mut self, segments: &[[f32; 4]], width: f32, c: Rgba) {
        let ctx = &self.ctx;
        ctx.begin_path();
        for seg in segments {
            ctx.move_to(f64::from(seg[0]), f64::from(seg[1]));
            ctx.line_to(f64::from(seg[2]), f64::from(seg[3]));
        }
        ctx.set_stroke_style_str(&css(c));
        ctx.set_line_width(f64::from(width));
        ctx.stroke();
    }

    fn draw_image(&mut self, image: &Source, src: [f32; 4], dst: [f32; 4]) {
        let [sx, sy, sw, sh] = src.map(f64::from);
        let [dx, dy, dw, dh] = dst.map(f64::from);
        let _ = match image {
            Source::Image(im) => self
                .ctx
                .draw_image_with_html_image_element_and_sw_and_sh_and_dx_and_dy_and_dw_and_dh(
                    im, sx, sy, sw, sh, dx, dy, dw, dh,
                ),
        };
    }
}
