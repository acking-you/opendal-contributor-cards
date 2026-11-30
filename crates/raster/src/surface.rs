use std::collections::HashMap;

use cards_paint::{Family, Font as FontSpec, Rgba, Surface};
use tiny_skia::{
    Color, FillRule, GradientStop, LinearGradient, Mask, Paint, PathBuilder, Pixmap, PixmapPaint,
    Point, RadialGradient, Rect, Shader, SpreadMode, Stroke, Transform,
};

/// The fonts the pictures are set in.
pub struct Fonts {
    sans: fontdue::Font,
    sans_bold: fontdue::Font,
    mono: fontdue::Font,
    mono_bold: fontdue::Font,
}

impl Fonts {
    /// The fonts bundled with this crate.
    pub fn bundled() -> Self {
        let load = |bytes: &[u8]| {
            fontdue::Font::from_bytes(bytes, fontdue::FontSettings::default())
                .expect("the bundled fonts are valid TrueType")
        };
        Self {
            sans: load(include_bytes!("../fonts/Inter-Regular.ttf")),
            sans_bold: load(include_bytes!("../fonts/Inter-Bold.ttf")),
            mono: load(include_bytes!("../fonts/JetBrainsMono-Regular.ttf")),
            mono_bold: load(include_bytes!("../fonts/JetBrainsMono-SemiBold.ttf")),
        }
    }

    fn pick(&self, f: FontSpec) -> &fontdue::Font {
        match (f.family, f.weight >= 550) {
            (Family::Sans, false) => &self.sans,
            (Family::Sans, true) => &self.sans_bold,
            (Family::Mono, false) => &self.mono,
            (Family::Mono, true) => &self.mono_bold,
        }
    }

    /// Whether every character of `text` has a glyph in the sans fonts.
    pub fn covers(&self, text: &str) -> bool {
        text.chars()
            .all(|c| c.is_whitespace() || self.sans_bold.lookup_glyph_index(c) != 0)
    }
}

/// A picture to draw from: premultiplied pixels.
pub struct Picture(Pixmap);

impl Picture {
    pub fn from_rgba(width: u32, height: u32, rgba: &[u8]) -> Option<Self> {
        let mut p = Pixmap::new(width, height)?;
        let (quads, _) = rgba.as_chunks::<4>();
        for (dst, &[r, g, b, a]) in p.pixels_mut().iter_mut().zip(quads) {
            let c = tiny_skia::ColorU8::from_rgba(r, g, b, a);
            *dst = c.premultiply();
        }
        Some(Self(p))
    }

    pub fn width(&self) -> u32 {
        self.0.width()
    }

    pub fn height(&self) -> u32 {
        self.0.height()
    }
}

struct State {
    transform: Transform,
    clip: Option<Mask>,
}

/// A pixmap the painter draws onto, in card units mapped by a transform.
pub struct Raster<'a> {
    pixmap: &'a mut Pixmap,
    fonts: &'a Fonts,
    base: Transform,
    clip: Option<Mask>,
    stack: Vec<State>,
    font: FontSpec,
    glyphs: HashMap<(usize, char, u32), (fontdue::Metrics, Vec<u8>)>,
}

fn color(c: Rgba) -> Color {
    Color::from_rgba(
        c.r.clamp(0.0, 1.0),
        c.g.clamp(0.0, 1.0),
        c.b.clamp(0.0, 1.0),
        c.a.clamp(0.0, 1.0),
    )
    .unwrap_or(Color::TRANSPARENT)
}

fn solid(c: Rgba) -> Paint<'static> {
    Paint {
        shader: Shader::SolidColor(color(c)),
        anti_alias: true,
        ..Paint::default()
    }
}

fn rrect_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.quad_to(x + w, y, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.quad_to(x + w, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.quad_to(x, y + h, x, y + h - r);
    pb.line_to(x, y + r);
    pb.quad_to(x, y, x + r, y);
    pb.close();
    pb.finish()
}

fn stops(list: &[(f32, Rgba)]) -> Vec<GradientStop> {
    list.iter()
        .map(|(at, c)| GradientStop::new(*at, color(*c)))
        .collect()
}

impl<'a> Raster<'a> {
    pub fn new(pixmap: &'a mut Pixmap, fonts: &'a Fonts, transform: Transform) -> Self {
        Self {
            pixmap,
            fonts,
            base: transform,
            clip: None,
            stack: Vec::new(),
            font: FontSpec::sans(400, 16.0),
            glyphs: HashMap::new(),
        }
    }

    /// Pixels per card unit.
    fn scale(&self) -> f32 {
        self.base.sx
    }

    fn fill(&mut self, path: Option<tiny_skia::Path>, paint: &Paint<'_>) {
        if let Some(path) = path {
            self.pixmap.fill_path(
                &path,
                paint,
                FillRule::Winding,
                self.base,
                self.clip.as_ref(),
            );
        }
    }

    fn glyph(&mut self, font: FontSpec, ch: char) -> (fontdue::Metrics, Vec<u8>) {
        let px = font.size * self.scale();
        let key = (
            font.family as usize * 2 + usize::from(font.weight >= 550),
            ch,
            (px * 8.0) as u32,
        );
        if let Some(g) = self.glyphs.get(&key) {
            return g.clone();
        }
        let g = self.fonts.pick(font).rasterize(ch, px);
        self.glyphs.insert(key, g.clone());
        g
    }

    /// Advance of `ch` then `next`, in card units, kerning included.
    fn advance(&self, font: FontSpec, ch: char, next: Option<char>) -> f32 {
        let f = self.fonts.pick(font);
        let a = f.metrics(ch, font.size).advance_width;
        let kern = next
            .and_then(|n| f.horizontal_kern(ch, n, font.size))
            .unwrap_or(0.0);
        a + kern
    }

    /// Blends a glyph's coverage at device pixel (x, y), inside the clip.
    fn blit(&mut self, x: i32, y: i32, m: &fontdue::Metrics, cov: &[u8], c: Rgba) {
        let (pw, ph) = (self.pixmap.width() as i32, self.pixmap.height() as i32);
        let clip = self
            .clip
            .as_ref()
            .map(|m| (m.data().to_vec(), m.width() as i32));
        let src = color(c).premultiply();
        let pixels = self.pixmap.pixels_mut();
        for gy in 0..m.height as i32 {
            let py = y + gy;
            if py < 0 || py >= ph {
                continue;
            }
            for gx in 0..m.width as i32 {
                let px = x + gx;
                if px < 0 || px >= pw {
                    continue;
                }
                let Some(&a) = cov.get((gy * m.width as i32 + gx) as usize) else {
                    continue;
                };
                let mut a = f32::from(a) / 255.0;
                if let Some((data, w)) = &clip {
                    a *= data
                        .get((py * w + px) as usize)
                        .map_or(0.0, |v| f32::from(*v) / 255.0);
                }
                if a <= 0.0 {
                    continue;
                }
                let Some(dst) = pixels.get_mut((py * pw + px) as usize) else {
                    continue;
                };
                let (sr, sg, sb, sa) = (
                    src.red() * a,
                    src.green() * a,
                    src.blue() * a,
                    src.alpha() * a,
                );
                let inv = 1.0 - sa;
                let mix = |s: f32, d: u8| {
                    ((s * 255.0 + f32::from(d) * inv).round().clamp(0.0, 255.0)) as u8
                };
                let out = tiny_skia::PremultipliedColorU8::from_rgba(
                    mix(sr, dst.red()),
                    mix(sg, dst.green()),
                    mix(sb, dst.blue()),
                    mix(sa, dst.alpha()),
                );
                if let Some(o) = out {
                    *dst = o;
                }
            }
        }
    }

    fn text_at(&mut self, text: &str, x: f32, y: f32, tracking: f32, c: Rgba) {
        let font = self.font;
        let chars: Vec<char> = text.chars().collect();
        let mut at = x;
        for (i, &ch) in chars.iter().enumerate() {
            let (m, cov) = self.glyph(font, ch);
            let dev = self.base.map_xy(at, y);
            let gx = (dev.0 + m.xmin as f32).round() as i32;
            let gy = (dev.1 - m.height as f32 - m.ymin as f32).round() as i32;
            self.blit(gx, gy, &m, &cov, c);
            at += self.advance(font, ch, chars.get(i + 1).copied()) + tracking;
        }
    }
}

trait MapXy {
    fn map_xy(&self, x: f32, y: f32) -> (f32, f32);
}

impl MapXy for Transform {
    fn map_xy(&self, x: f32, y: f32) -> (f32, f32) {
        (
            self.sx * x + self.kx * y + self.tx,
            self.ky * x + self.sy * y + self.ty,
        )
    }
}

impl Surface for Raster<'_> {
    type Image = Picture;

    fn clear(&mut self) {
        self.pixmap.fill(Color::TRANSPARENT);
    }

    fn save(&mut self) {
        self.stack.push(State {
            transform: self.base,
            clip: self.clip.clone(),
        });
    }

    fn restore(&mut self) {
        if let Some(s) = self.stack.pop() {
            self.base = s.transform;
            self.clip = s.clip;
        }
    }

    fn clip_rrect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        let Some(path) = rrect_path(x, y, w, h, r) else {
            return;
        };
        let mask = match self.clip.take() {
            Some(mut m) => {
                m.intersect_path(&path, FillRule::Winding, true, self.base);
                Some(m)
            }
            None => Mask::new(self.pixmap.width(), self.pixmap.height()).map(|mut m| {
                m.fill_path(&path, FillRule::Winding, true, self.base);
                m
            }),
        };
        self.clip = mask;
    }

    fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, c: Rgba) {
        if let Some(r) = Rect::from_xywh(x, y, w, h) {
            self.pixmap
                .fill_rect(r, &solid(c), self.base, self.clip.as_ref());
        }
    }

    fn fill_rrect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, c: Rgba) {
        self.fill(rrect_path(x, y, w, h, r), &solid(c));
    }

    fn stroke_rrect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, width: f32, c: Rgba) {
        if let Some(path) = rrect_path(x, y, w, h, r) {
            let stroke = Stroke {
                width,
                ..Stroke::default()
            };
            self.pixmap
                .stroke_path(&path, &solid(c), &stroke, self.base, self.clip.as_ref());
        }
    }

    fn fill_poly(&mut self, pts: &[[f32; 2]], c: Rgba) {
        let Some((first, rest)) = pts.split_first() else {
            return;
        };
        let mut pb = PathBuilder::new();
        pb.move_to(first[0], first[1]);
        for p in rest {
            pb.line_to(p[0], p[1]);
        }
        pb.close();
        self.fill(pb.finish(), &solid(c));
    }

    fn set_font(&mut self, font: FontSpec) {
        self.font = font;
    }

    fn measure(&mut self, text: &str, tracking: f32) -> f32 {
        let chars: Vec<char> = text.chars().collect();
        let w: f32 = chars
            .iter()
            .enumerate()
            .map(|(i, &ch)| self.advance(self.font, ch, chars.get(i + 1).copied()))
            .sum();
        w + tracking * chars.len().saturating_sub(1) as f32
    }

    fn fill_text(&mut self, text: &str, x: f32, y: f32, tracking: f32, c: Rgba, inset: bool) {
        if inset {
            self.text_at(
                text,
                x,
                y + 1.5,
                tracking,
                Rgba {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.6,
                },
            );
        }
        self.text_at(text, x, y, tracking, c);
    }

    fn draw_image(&mut self, image: &Picture, src: [f32; 4], dst: [f32; 4]) {
        let [sx, sy, sw, sh] = src;
        let [dx, dy, dw, dh] = dst;
        if sw <= 0.0 || sh <= 0.0 {
            return;
        }
        let t = self
            .base
            .pre_translate(dx, dy)
            .pre_scale(dw / sw, dh / sh)
            .pre_translate(-sx, -sy);
        let paint = PixmapPaint {
            quality: tiny_skia::FilterQuality::Bicubic,
            ..PixmapPaint::default()
        };
        self.pixmap
            .draw_pixmap(0, 0, image.0.as_ref(), &paint, t, self.clip.as_ref());
    }

    fn fill_linear(&mut self, rect: [f32; 4], from: [f32; 2], to: [f32; 2], list: &[(f32, Rgba)]) {
        let shader = LinearGradient::new(
            Point::from_xy(from[0], from[1]),
            Point::from_xy(to[0], to[1]),
            stops(list),
            SpreadMode::Pad,
            Transform::identity(),
        );
        if let (Some(shader), Some(r)) =
            (shader, Rect::from_xywh(rect[0], rect[1], rect[2], rect[3]))
        {
            let paint = Paint {
                shader,
                anti_alias: true,
                ..Paint::default()
            };
            self.pixmap
                .fill_rect(r, &paint, self.base, self.clip.as_ref());
        }
    }

    fn fill_radial(
        &mut self,
        rect: [f32; 4],
        centre: [f32; 2],
        r0: f32,
        r1: f32,
        list: &[(f32, Rgba)],
    ) {
        let c = Point::from_xy(centre[0], centre[1]);
        let shader = RadialGradient::new(
            c,
            r0,
            c,
            r1,
            stops(list),
            SpreadMode::Pad,
            Transform::identity(),
        );
        if let (Some(shader), Some(r)) =
            (shader, Rect::from_xywh(rect[0], rect[1], rect[2], rect[3]))
        {
            let paint = Paint {
                shader,
                anti_alias: true,
                ..Paint::default()
            };
            self.pixmap
                .fill_rect(r, &paint, self.base, self.clip.as_ref());
        }
    }

    fn stroke_segments(&mut self, segments: &[[f32; 4]], width: f32, c: Rgba) {
        let mut pb = PathBuilder::new();
        for s in segments {
            pb.move_to(s[0], s[1]);
            pb.line_to(s[2], s[3]);
        }
        if let Some(path) = pb.finish() {
            let stroke = Stroke {
                width,
                ..Stroke::default()
            };
            self.pixmap
                .stroke_path(&path, &solid(c), &stroke, self.base, self.clip.as_ref());
        }
    }
}
