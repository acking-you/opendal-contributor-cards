/// A colour, straight (not premultiplied) alpha, components in `[0, 1]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Rgba {
    pub const fn hex(rgb: u32) -> Self {
        Self {
            r: ((rgb >> 16) & 0xff) as f32 / 255.0,
            g: ((rgb >> 8) & 0xff) as f32 / 255.0,
            b: (rgb & 0xff) as f32 / 255.0,
            a: 1.0,
        }
    }

    pub const fn rgb8(c: [u8; 3]) -> Self {
        Self {
            r: c[0] as f32 / 255.0,
            g: c[1] as f32 / 255.0,
            b: c[2] as f32 / 255.0,
            a: 1.0,
        }
    }

    pub const fn alpha(self, a: f32) -> Self {
        Self { a, ..self }
    }

    /// A mask value: `foil` in red, `glow` in green.
    pub const fn mask(foil: f32, glow: f32) -> Self {
        Self {
            r: foil,
            g: glow,
            b: 0.0,
            a: 1.0,
        }
    }
}

/// The website's dark roles (`--odl-*`): the card is a dark object.
pub mod palette {
    use super::Rgba;

    pub const BG: Rgba = Rgba::hex(0x0a0d11);
    pub const SURFACE: Rgba = Rgba::hex(0x11161c);
    pub const SURFACE2: Rgba = Rgba::hex(0x161c24);
    pub const INSET: Rgba = Rgba::hex(0x06080b);
    pub const FG: Rgba = Rgba::hex(0xe7ebf0);
    pub const STRONG: Rgba = Rgba::hex(0xf6f8fa);
    pub const MUTED: Rgba = Rgba::hex(0x9aa6b3);
    pub const SUBTLE: Rgba = Rgba::hex(0x76828f);
    pub const BORDER: Rgba = Rgba::hex(0x242c35);
    pub const BORDER_STRONG: Rgba = Rgba::hex(0x313b46);
    pub const BAR: Rgba = Rgba::hex(0xf6f8fa);
    pub const ACCENT: Rgba = Rgba::hex(0x85a9ff);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    Sans,
    Mono,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Font {
    pub family: Family,
    pub weight: u16,
    /// In card units.
    pub size: f32,
}

impl Font {
    pub const fn sans(weight: u16, size: f32) -> Self {
        Self {
            family: Family::Sans,
            weight,
            size,
        }
    }

    pub const fn mono(weight: u16, size: f32) -> Self {
        Self {
            family: Family::Mono,
            weight,
            size,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// What the painter needs of a 2D surface, in card units (1000 × 631).
pub trait Surface {
    type Image;

    /// Makes the whole surface transparent.
    fn clear(&mut self);
    fn save(&mut self);
    fn restore(&mut self);
    fn clip_rrect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32);
    fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, c: Rgba);
    fn fill_rrect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, c: Rgba);
    #[expect(
        clippy::too_many_arguments,
        reason = "a rounded rectangle, the line's width and colour"
    )]
    fn stroke_rrect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, width: f32, c: Rgba);
    fn fill_poly(&mut self, pts: &[[f32; 2]], c: Rgba);
    fn set_font(&mut self, font: Font);
    /// The width of `text` in the current font, `tracking` units apart.
    fn measure(&mut self, text: &str, tracking: f32) -> f32;
    /// Sets `text` with the left end of its baseline at (`x`, `y`). An
    /// `inset` text is pressed into the surface: a dark shadow below it.
    fn fill_text(&mut self, text: &str, x: f32, y: f32, tracking: f32, c: Rgba, inset: bool);
    /// Draws the `src` rectangle (pixels of the image) into `dst`.
    fn draw_image(&mut self, image: &Self::Image, src: [f32; 4], dst: [f32; 4]);
    /// Fills a rectangle with a linear gradient from `from` to `to`.
    fn fill_linear(&mut self, rect: [f32; 4], from: [f32; 2], to: [f32; 2], stops: &[(f32, Rgba)]);
    /// Fills a rectangle with a radial gradient around `centre`, from
    /// radius `r0` to `r1`.
    fn fill_radial(
        &mut self,
        rect: [f32; 4],
        centre: [f32; 2],
        r0: f32,
        r1: f32,
        stops: &[(f32, Rgba)],
    );
    /// Strokes line segments `[x0, y0, x1, y1]`, all in one colour.
    fn stroke_segments(&mut self, segments: &[[f32; 4]], width: f32, c: Rgba);
}
