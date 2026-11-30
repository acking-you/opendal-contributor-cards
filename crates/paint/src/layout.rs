use cards_geom::{H as GH, M as GM, Peak, R as GR, W as GW};
use cards_model::display::{month_year_short as date_mm_yy, thousands, year};
use cards_model::{Card, Role, Shipped, World};

use crate::surface::{Align, Font, Rgba, Surface, palette as C};

const W: f32 = GW as f32;
const H: f32 = GH as f32;
const R: f32 = GR as f32;
const M: f32 = GM as f32;
/// `--odl-tracking-label`, in ems.
const LABEL_TRACK: f32 = 0.12;

/// Their picture, as a rectangle of an image.
pub struct Face<'a, I> {
    pub image: &'a I,
    pub src: [f32; 4],
}

/// What a card is painted with besides the card itself.
pub struct Env<'a, I> {
    pub world: &'a World,
    /// Their summits, from their terrain.
    pub peaks: &'a [Peak],
    pub face: Option<Face<'a, I>>,
}

/// The ink and, optionally, the mask: whatever is painted goes to the ink;
/// what catches the light goes to the mask too.
struct Layers<'a, S> {
    ink: &'a mut S,
    mask: Option<&'a mut S>,
    /// Whether to start from a transparent surface, or paint over what is there.
    clear: bool,
}

impl<S: Surface> Layers<'_, S> {
    fn each(&mut self, mut f: impl FnMut(&mut S, bool)) {
        f(self.ink, false);
        if let Some(m) = self.mask.as_deref_mut() {
            f(m, true);
        }
    }

    fn begin(&mut self) {
        let clear = self.clear;
        self.each(|s, _| {
            if clear {
                s.clear();
            }
            s.save();
            s.clip_rrect(0.0, 0.0, W, H, R);
        });
    }

    fn end(&mut self) {
        self.each(|s, _| s.restore());
    }

    /// A rectangle of ink that is also foil.
    fn foil_rect(&mut self, x: f32, y: f32, w: f32, h: f32, c: Rgba, foil: f32) {
        self.each(|s, mask| s.fill_rect(x, y, w, h, if mask { Rgba::mask(foil, 0.6) } else { c }));
    }
}

/// Scripts set without tracking or capitals, a little larger, as they read
/// small: CJK, Hangul, full-width forms.
fn wide(s: &str) -> bool {
    s.chars().any(|c| matches!(c, '\u{3000}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}' | '\u{ff00}'..='\u{ffef}'))
}

fn upper(s: &str) -> String {
    if wide(s) {
        s.to_owned()
    } else {
        s.to_uppercase()
    }
}

fn bump(px: f32, s: &str) -> f32 {
    if wide(s) { (px * 1.2).round() } else { px }
}

fn gap_for(s: &str, gap: f32) -> f32 {
    if wide(s) { 0.0 } else { gap }
}

/// Sets `text` aligned at `x`, returning its width.
#[expect(
    clippy::too_many_arguments,
    reason = "text, where, how it is spaced and aligned, and its ink"
)]
fn track<S: Surface>(
    s: &mut S,
    text: &str,
    x: f32,
    y: f32,
    gap: f32,
    align: Align,
    c: Rgba,
    inset: bool,
) -> f32 {
    let gap = gap_for(text, gap);
    let w = s.measure(text, gap);
    let start = match align {
        Align::Left => x,
        Align::Center => x - w / 2.0,
        Align::Right => x - w,
    };
    s.fill_text(text, start, y, gap, c, inset);
    w
}

/// `text` cut to fit `max`, with an ellipsis, by halving.
fn clip<S: Surface>(s: &mut S, text: &str, max: f32, gap: f32) -> String {
    let gap = gap_for(text, gap);
    if s.measure(text, gap) <= max {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut lo, mut hi) = (0, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let candidate: String = chars.iter().take(mid).collect::<String>() + "…";
        if s.measure(&candidate, gap) <= max {
            lo = mid
        } else {
            hi = mid - 1
        }
    }
    chars
        .iter()
        .take(lo)
        .collect::<String>()
        .trim_end()
        .to_owned()
        + "…"
}

/// A monospace label in capitals at the label tracking.
fn label<S: Surface>(
    s: &mut S,
    text: &str,
    x: f32,
    y: f32,
    size: f32,
    c: Rgba,
    align: Align,
) -> f32 {
    s.set_font(Font::mono(500, bump(size, text)));
    track(s, &upper(text), x, y, size * LABEL_TRACK, align, c, false)
}

/// The website's eyebrow: a small bar in the card's colour, then a label.
fn eyebrow<S: Surface>(l: &mut Layers<'_, S>, text: &str, x: f32, y: f32, align: Align, bar: Rgba) {
    let (size, bw, bh, gap) = (12.0, 24.0, 8.0, 12.0);
    l.ink.set_font(Font::mono(500, bump(size, text)));
    let w = l
        .ink
        .measure(&upper(text), gap_for(text, size * LABEL_TRACK));
    let left = if align == Align::Right {
        x - w - gap - bw
    } else {
        x
    };
    l.foil_rect(left, y - bh - 1.0, bw, bh, bar, 1.0);
    label(l.ink, text, left + bw + gap, y, size, C::MUTED, Align::Left);
}

/// The colour of a card's title.
fn tint(world: &World, role: Role) -> Rgba {
    match role {
        Role::Polymath => C::ACCENT,
        _ => world.facet(role).map_or(C::ACCENT, |f| Rgba::rgb8(f.color)),
    }
}

fn title(world: &World, role: Role) -> &str {
    world.facet(role).map_or("Contributor", |f| f.role.as_str())
}

/// The front: who, their number, their title, the figures that say most
/// about them, and their summits.
pub fn front<S: Surface>(ink: &mut S, mask: Option<&mut S>, c: &Card, env: &Env<'_, S::Image>) {
    front_over(ink, mask, c, env, true);
}

/// The front's ink over what the surface already holds, or over nothing.
pub(crate) fn front_over<S: Surface>(
    ink: &mut S,
    mask: Option<&mut S>,
    c: &Card,
    env: &Env<'_, S::Image>,
    clear: bool,
) {
    let mut l = Layers { ink, mask, clear };
    let world = env.world;
    let bar = tint(world, c.role);
    l.begin();

    // the project, in plain type
    l.ink.set_font(Font::sans(600, 24.0));
    l.ink
        .fill_text(&world.site.name, M, 90.0, -0.4, C::STRONG, false);
    eyebrow(&mut l, "Contributor", W - M, 84.0, Align::Right, bar);

    // the picture sits where a chip would
    let (ax, ay, a) = (M, 168.0, 84.0);
    l.ink.save();
    l.ink.clip_rrect(ax, ay, a, a, 10.0);
    l.ink.fill_rect(ax, ay, a, a, C::SURFACE2);
    match &env.face {
        Some(face) => l.ink.draw_image(face.image, face.src, [ax, ay, a, a]),
        None => {
            let initial: String = c
                .name
                .chars()
                .next()
                .map(|ch| ch.to_uppercase().collect())
                .unwrap_or_default();
            l.ink.set_font(Font::mono(600, 36.0));
            track(
                l.ink,
                &initial,
                ax + a / 2.0,
                ay + a / 2.0 + 13.0,
                0.0,
                Align::Center,
                C::MUTED,
                false,
            );
        }
    }
    l.ink.restore();
    l.each(|s, mask| {
        let col = if mask {
            Rgba::mask(0.55, 0.0)
        } else {
            C::BORDER_STRONG
        };
        s.stroke_rrect(
            ax + 0.5,
            ay + 0.5,
            a - 1.0,
            a - 1.0,
            10.0,
            if mask { 2.0 } else { 1.0 },
            col,
        );
    });

    // the number, pressed into the card, in foil
    l.ink.set_font(Font::mono(400, 34.0));
    l.ink.fill_text("No.", M, 352.0, 0.0, C::SUBTLE, true);
    let no = format!("{:04}", c.no);
    l.each(|s, mask| {
        s.set_font(Font::mono(600, 40.0));
        s.fill_text(
            &no,
            M + 82.0,
            352.0,
            10.0,
            if mask {
                Rgba::mask(0.75, 0.3)
            } else {
                C::STRONG
            },
            !mask,
        );
    });

    // the name as a heading, the title beneath it
    let max = W - 2.0 * M;
    let mut size = 46.0;
    let tight = |size: f32| -0.022 * size;
    l.ink.set_font(Font::sans(700, size));
    while size > 26.0 && l.ink.measure(&c.name, gap_for(&c.name, tight(size))) > max {
        size -= 2.0;
        l.ink.set_font(Font::sans(700, size));
    }
    let name = clip(l.ink, &c.name, max, tight(size));
    l.each(|s, mask| {
        s.set_font(Font::sans(700, size));
        let col = if mask {
            Rgba::mask(0.0, 0.35)
        } else {
            C::STRONG
        };
        s.fill_text(&name, M, 432.0, gap_for(&name, tight(size)), col, !mask);
    });
    let role = title(world, c.role);
    l.ink.set_font(Font::sans(400, bump(22.0, role)));
    let role = clip(l.ink, role, max, 0.0);
    l.ink
        .fill_text(&role, M, 470.0, 0.0, bar.alpha(0.92), false);

    // the figures: a hairline, figures in mono, small labels under them
    l.ink.fill_rect(M, 508.0, W - 2.0 * M, 1.0, C::BORDER);
    let since_release = c
        .since_release
        .map(|s| world.shipped_label(s).to_owned())
        .filter(|s| !s.is_empty());
    let since = match since_release {
        Some(v) => format!("{v} · {}", date_mm_yy(c.since)),
        None => date_mm_yy(c.since),
    };
    let releases = u32::try_from(c.releases.len()).unwrap_or(u32::MAX);
    let figures: Vec<(String, &str, f32)> = [
        (releases, "Releases"),
        (c.commits, "Commits"),
        (c.reviews, "Reviews"),
        (c.issues, "Issues"),
        (c.discussions, "Discussions"),
    ]
    .into_iter()
    .filter(|&(n, _)| n > 0)
    .take(2)
    .enumerate()
    .map(|(i, (n, what))| (thousands(n), what, if i == 0 { 80.0 } else { 0.0 }))
    .collect();
    let mut at = M;
    for (value, what, min) in std::iter::once((since, "Since", 130.0)).chain(figures) {
        l.ink.set_font(Font::mono(600, 19.0));
        let w = l.ink.measure(&value, 0.0);
        l.ink.fill_text(&value, at, 550.0, 0.0, C::FG, false);
        l.ink.set_font(Font::sans(400, 13.0));
        l.ink.fill_text(what, at, 576.0, 0.0, C::SUBTLE, false);
        at += w.max(min) + 48.0;
    }
    let handle = if c.github {
        format!("@{}", c.login)
    } else {
        c.login.clone()
    };
    l.ink.set_font(Font::mono(500, 17.0));
    let handle = clip(l.ink, &handle, (W - M - at - 12.0).clamp(80.0, 300.0), 0.0);
    track(
        l.ink,
        &handle,
        W - M,
        550.0,
        0.0,
        Align::Right,
        C::MUTED,
        false,
    );
    l.ink.set_font(Font::sans(400, 13.0));
    track(
        l.ink,
        if c.github { "GitHub" } else { "Commit author" },
        W - M,
        576.0,
        0.0,
        Align::Right,
        C::SUBTLE,
        false,
    );

    summits(&mut l, env.peaks, bar);
    l.end();
}

#[derive(Clone, Copy)]
struct Box2 {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl Box2 {
    fn hits(&self, o: &Box2) -> bool {
        self.x < o.x + o.w && self.x + self.w > o.x && self.y < o.y + o.h && self.y + self.h > o.y
    }
}

/// Each summit as a map marks one: a triangle, the place, its height (the
/// changes landed there). A label that would collide moves round its mark.
fn summits<S: Surface>(l: &mut Layers<'_, S>, peaks: &[Peak], bar: Rgba) {
    let mut used: Vec<Box2> = Vec::new();
    for p in peaks {
        let Some(name) = &p.name else { continue };
        let (px, py) = (p.x as f32, p.y as f32);
        let shown = upper(name);
        let n = p.n.to_string();
        l.ink.set_font(Font::mono(500, bump(12.0, name)));
        let nw = l.ink.measure(&shown, gap_for(name, 12.0 * LABEL_TRACK));
        l.ink.set_font(Font::mono(400, 11.0));
        let w = nw + 8.0 + l.ink.measure(&n, 0.0);
        let tri = Box2 {
            x: px - 7.0,
            y: py - 7.0,
            w: 14.0,
            h: 13.0,
        };
        let free = |b: &Box2, used: &[Box2]| !used.iter().any(|u| u.hits(b));
        let spot = [
            (px + 13.0, py + 4.0),
            (px - 13.0 - w, py + 4.0),
            (px - w / 2.0, py - 14.0),
            (px - w / 2.0, py + 24.0),
        ]
        .into_iter()
        .map(|(sx, sy)| {
            (
                sx,
                sy,
                Box2 {
                    x: sx - 4.0,
                    y: sy - 13.0,
                    w: w + 8.0,
                    h: 17.0,
                },
            )
        })
        .find(|(sx, _, b)| *sx > M && sx + w < W - 36.0 && free(b, &used) && free(&tri, &used));
        let triangle = [[px, py - 5.5], [px + 5.2, py + 3.5], [px - 5.2, py + 3.5]];
        l.each(|s, mask| s.fill_poly(&triangle, if mask { Rgba::mask(1.0, 0.8) } else { bar }));
        used.push(tri);
        let Some((sx, sy, b)) = spot else { continue };
        used.push(b);
        l.ink.set_font(Font::mono(500, bump(12.0, name)));
        l.ink.fill_text(
            &shown,
            sx,
            sy,
            gap_for(name, 12.0 * LABEL_TRACK),
            C::FG.alpha(0.86),
            false,
        );
        l.ink.set_font(Font::mono(400, 11.0));
        l.ink
            .fill_text(&n, sx + nw + 8.0, sy, 0.0, C::MUTED.alpha(0.75), false);
    }
}

/// The back: a bar for every release (theirs solid, their first in their
/// colour), their latest changes, the places they shaped, the hallmark.
pub fn back<S: Surface>(ink: &mut S, mask: Option<&mut S>, c: &Card, env: &Env<'_, S::Image>) {
    back_over(ink, mask, c, env, true);
}

/// The back's ink over what the surface already holds, or over nothing.
pub(crate) fn back_over<S: Surface>(
    ink: &mut S,
    mask: Option<&mut S>,
    c: &Card,
    env: &Env<'_, S::Image>,
    clear: bool,
) {
    let mut l = Layers { ink, mask, clear };
    let world = env.world;
    let bar = tint(world, c.role);
    l.begin();

    let (sy, sh) = (56.0, 84.0);
    l.ink.fill_rect(0.0, sy, W, sh, C::INSET);
    l.ink.fill_rect(0.0, sy, W, 1.0, C::STRONG.alpha(0.05));
    l.ink
        .fill_rect(0.0, sy + sh - 1.0, W, 1.0, C::STRONG.alpha(0.05));
    let rels = &world.releases;
    if !rels.is_empty() {
        let first = c.releases.first().copied();
        let step = (W - 2.0 * M) / rels.len() as f32;
        let bw = (step * 0.5).max(1.4);
        let mut mine = c.releases.iter().peekable();
        for i in 0..rels.len() {
            let bx = M + i as f32 * step + (step - bw) / 2.0;
            let ix = u16::try_from(i).unwrap_or(u16::MAX);
            while mine.next_if(|&&r| r < ix).is_some() {}
            if mine.peek().is_some_and(|&&r| r == ix) {
                let col = if Some(ix) == first { bar } else { C::BAR };
                l.foil_rect(
                    bx,
                    sy + 18.0,
                    bw,
                    sh - 36.0,
                    col,
                    if Some(ix) == first { 1.0 } else { 0.6 },
                );
            } else {
                l.ink
                    .fill_rect(bx, sy + sh - 32.0, bw, 14.0, C::BORDER_STRONG);
            }
        }
        if let (Some(a), Some(z)) = (rels.first(), rels.last()) {
            l.ink.set_font(Font::mono(400, 12.0));
            l.ink.fill_text(
                &format!("{} · {}", a.tag, year(a.at)),
                M,
                sy + sh + 28.0,
                0.0,
                C::SUBTLE,
                false,
            );
            track(
                l.ink,
                &format!("{} · {}", z.tag, year(z.at)),
                W - M,
                sy + sh + 28.0,
                0.0,
                Align::Right,
                C::SUBTLE,
                false,
            );
            let of = format!("{} of {} releases", c.releases.len(), rels.len());
            label(
                l.ink,
                &of,
                W / 2.0,
                sy + sh + 28.0,
                11.0,
                C::MUTED,
                Align::Center,
            );
        }
    }

    // their latest changes; or, for someone whose contributions are not
    // code, their latest reviews, issues and discussions
    let code = !c.latest.is_empty();
    eyebrow(
        &mut l,
        if code {
            "Latest changes"
        } else {
            "Latest contributions"
        },
        M,
        236.0,
        Align::Left,
        bar,
    );
    let rows: Vec<(String, String, String)> = if code {
        c.latest
            .iter()
            .map(|ln| {
                let v = match ln.shipped {
                    Shipped::Next => "next".to_owned(),
                    s => world.shipped_label(s).to_owned(),
                };
                let scope = if ln.scope.is_empty() {
                    ln.kind.clone()
                } else {
                    ln.scope.clone()
                };
                (v, scope, ln.subject.clone())
            })
            .collect()
    } else {
        c.latest_acts
            .iter()
            .map(|a| {
                let tag = match a.kind {
                    cards_model::ActKind::Review => "review",
                    cards_model::ActKind::Issue => "issue",
                    cards_model::ActKind::Discussion => "started",
                    cards_model::ActKind::Answer => "answered",
                };
                (tag.to_owned(), format!("#{}", a.number), a.title.clone())
            })
            .collect()
    };
    let (y0, step, col) = (284.0, 44.0, 120.0);
    for (i, (v, scope, subject)) in rows.iter().enumerate() {
        let y = y0 + i as f32 * step;
        l.ink.set_font(Font::mono(400, 14.0));
        l.ink.fill_text(v, M, y, 0.0, C::SUBTLE, false);
        let (mut x, mut room) = (M + col, W - 2.0 * M - col);
        if !scope.is_empty() {
            l.ink.set_font(Font::mono(400, 15.0));
            let s = clip(l.ink, scope, (room * 0.4).min(230.0), 0.0);
            let sw = l.ink.measure(&s, 0.0) + 12.0;
            l.ink.fill_text(&s, x, y, 0.0, C::SUBTLE, false);
            x += sw;
            room -= sw;
        }
        l.ink.set_font(Font::sans(400, bump(19.0, subject)));
        let t = clip(l.ink, subject, room, 0.0);
        l.ink.fill_text(&t, x, y, 0.0, C::FG, false);
    }
    let total = if code {
        c.commits
    } else {
        c.reviews + c.issues + c.discussions
    };
    let more = total.saturating_sub(u32::try_from(rows.len()).unwrap_or(0));
    if more > 0 {
        l.ink.set_font(Font::mono(400, 14.0));
        l.ink.fill_text(
            &format!("+ {} more", thousands(more)),
            M + col,
            y0 + rows.len() as f32 * step - 6.0,
            0.0,
            C::SUBTLE,
            false,
        );
    }

    // the places they shaped, as chips
    if !c.places.is_empty() {
        label(l.ink, "Shaped", M, 512.0, 11.0, C::SUBTLE, Align::Left);
        l.ink.set_font(Font::mono(400, 14.0));
        let mut x = M + col;
        for (name, _) in &c.places {
            let w = l.ink.measure(name, 0.0) + 22.0;
            if x + w > W - M {
                break;
            }
            l.ink.fill_rrect(x + 0.5, 490.5, w - 1.0, 31.0, 5.0, C::BG);
            l.ink
                .stroke_rrect(x + 0.5, 490.5, w - 1.0, 31.0, 5.0, 1.0, C::BORDER);
            l.ink.fill_text(name, x + 11.0, 511.0, 0.0, C::FG, false);
            x += w + 8.0;
        }
    }

    // the foot: where it all lives, the number, the bar as a hallmark
    l.ink.fill_rect(M, 548.0, W - 2.0 * M, 1.0, C::BORDER);
    l.ink.set_font(Font::mono(400, 14.0));
    let home = world
        .site
        .github
        .trim_start_matches("https://")
        .trim_start_matches("http://");
    l.ink.fill_text(home, M, 584.0, 0.0, C::SUBTLE, false);
    let no = format!("No. {:04}", c.no);
    l.ink.set_font(Font::mono(600, 14.0));
    let nw = track(l.ink, &no, W - M, 584.0, 0.0, Align::Right, C::FG, false);
    l.foil_rect(W - M - nw - 44.0, 575.0, 30.0, 8.0, C::BAR, 1.0);
    l.end();
}

#[cfg(test)]
mod tests {
    use cards_model::{CardId, Facet, Line, Release, Site, Totals};

    use super::*;

    /// Records what is drawn; every glyph is 0.6 em wide.
    #[derive(Default)]
    struct Tape {
        size: f32,
        texts: Vec<(String, f32, f32, f32)>,
        rects: usize,
    }

    impl Surface for Tape {
        type Image = ();
        fn clear(&mut self) {}
        fn save(&mut self) {}
        fn restore(&mut self) {}
        fn clip_rrect(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32) {}
        fn fill_rect(&mut self, _: f32, _: f32, _: f32, _: f32, _: Rgba) {
            self.rects += 1;
        }
        fn fill_rrect(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: Rgba) {}
        fn stroke_rrect(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32, _: Rgba) {}
        fn fill_poly(&mut self, _: &[[f32; 2]], _: Rgba) {}
        fn set_font(&mut self, font: Font) {
            self.size = font.size;
        }
        fn measure(&mut self, text: &str, tracking: f32) -> f32 {
            let n = text.chars().count() as f32;
            n * self.size * 0.6 + tracking * (n - 1.0).max(0.0)
        }
        fn fill_text(&mut self, text: &str, x: f32, y: f32, tracking: f32, _: Rgba, _: bool) {
            let w = self.measure(text, tracking);
            self.texts.push((text.to_owned(), x, y, w));
        }
        fn draw_image(&mut self, _: &(), _: [f32; 4], _: [f32; 4]) {}
        fn fill_linear(&mut self, _: [f32; 4], _: [f32; 2], _: [f32; 2], _: &[(f32, Rgba)]) {}
        fn fill_radial(&mut self, _: [f32; 4], _: [f32; 2], _: f32, _: f32, _: &[(f32, Rgba)]) {}
        fn stroke_segments(&mut self, _: &[[f32; 4]], _: f32, _: Rgba) {
            self.rects += 1;
        }
    }

    fn world() -> World {
        let facet = |k: &str, role: &str| Facet {
            key: k.into(),
            label: k.into(),
            role: role.into(),
            color: [133, 169, 255],
        };
        World {
            format: cards_model::FORMAT,
            site: Site {
                name: "Apache OpenDAL".into(),
                short: "OpenDAL".into(),
                github: "https://github.com/apache/opendal".into(),
                website: "https://opendal.apache.org".into(),
                removal: String::new(),
                official: false,
                areas: vec![facet("service", "Storage Cartographer")],
                kinds: vec![
                    facet("review", "Reviewer"),
                    facet("issue", "Pathfinder"),
                    facet("discussion", "Guide"),
                ],
                polymath: facet("polymath", "All-Layer Polymath"),
            },
            releases: (0..160)
                .map(|i| Release {
                    tag: format!("v0.{i}.0"),
                    at: 1_650_000_000 + i * 86_400 * 7,
                })
                .collect(),
            totals: Totals::default(),
            cards: vec![],
        }
    }

    fn card(name: &str) -> Card {
        let line = Line {
            shipped: Shipped::Next,
            scope: "bindings/go".into(),
            kind: "docs".into(),
            subject: "a subject long enough to need cutting short because it runs on and on and on past the edge".into(),
            pr: Some(1),
            area: 0,
            breaking: false,
            hash: "0123456789".into(),
            at: 1_700_000_000,
        };
        Card {
            id: CardId::new("someone").expect("valid"),
            login: "someone".into(),
            github: true,
            name: name.into(),
            no: 7,
            role: Role::Area(0),
            commits: 2542,
            reviews: 10,
            issues: 0,
            discussions: 0,
            since: 1_643_718_896,
            since_release: Some(Shipped::In(0)),
            last: 1_700_000_000,
            releases: (0..160).collect(),
            areas: vec![(0, 2542)],
            places: vec![
                ("core".into(), 235),
                ("s3".into(), 72),
                ("python".into(), 57),
            ],
            avatar: None,
            latest: vec![line; 4],
            latest_acts: vec![],
        }
    }

    #[test]
    fn everything_stays_on_the_card() {
        let world = world();
        let terrain =
            cards_geom::Terrain::new("someone", &[("core", 235), ("s3", 72), ("python", 57)]);
        for name in [
            "Xuanwo",
            "An Extraordinarily Long Contributor Name That Will Not Fit Anywhere",
            "张三丰",
        ] {
            let c = card(name);
            let env = Env {
                world: &world,
                peaks: &terrain.peaks,
                face: None,
            };
            for side in [front::<Tape>, back::<Tape>] {
                let (mut ink, mut mask) = (Tape::default(), Tape::default());
                side(&mut ink, Some(&mut mask), &c, &env);
                assert!(!ink.texts.is_empty() && ink.rects > 0 && mask.rects > 0);
                for (t, x, _, w) in &ink.texts {
                    assert!(*x >= 0.0 && x + w <= W + 0.5, "{t:?} at {x} is {w} wide");
                }
            }
        }
    }

    #[test]
    fn figures_and_dates_read_as_on_the_website() {
        assert!(wide("张三") && !wide("Xuanwo"));
    }
}
