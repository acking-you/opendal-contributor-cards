use std::f32::consts::{FRAC_PI_2, PI};

use glam::{Mat4, Quat, Vec2, Vec3};

use crate::camera::Camera;
use crate::layout::{CardInfo, Label, LabelKind, Layout, Placement, facing};
use crate::pick::pick;
use crate::spring::{Spring, damp, damp_vec3};
use crate::{CARD_ASPECT, Instance};

/// What the world is showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Everyone, in the current layout.
    Galaxy,
    /// One card, drawn up close.
    Focus,
    /// One card, laid down, its land risen.
    Unfold,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerKind {
    Mouse,
    Touch,
    Pen,
}

/// Something the page around the world should follow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Focused(usize),
    Unfocused,
    Flipped { back: bool },
    Unfolded(bool),
    Hovered(Option<usize>),
}

/// Where on screen the card in focus should sit, as fractions of the
/// screen (so a panel can keep the rest).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stage {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Default for Stage {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            w: 1.0,
            h: 1.0,
        }
    }
}

/// The card in focus, as the renderer draws it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hero {
    pub index: usize,
    pub pos: Vec3,
    pub rot: Quat,
    pub scale: f32,
    /// How far it has come from its place in the crowd (0-1).
    pub presence: f32,
    /// How far its land has risen (0-1).
    pub unfold: f32,
    /// Whether its back faces the viewer.
    pub back: bool,
    /// How far the lean towards the pointer goes, x and y (radians).
    pub tilt: Vec2,
}

impl Hero {
    pub fn model(&self) -> Mat4 {
        Mat4::from_scale_rotation_translation(Vec3::splat(self.scale), self.rot, self.pos)
    }
}

/// Everything the renderer needs for one frame.
#[derive(Debug)]
pub struct Frame<'a> {
    pub camera: Camera,
    pub view_proj: Mat4,
    pub eye: Vec3,
    pub instances: &'a [Instance],
    pub hero: Option<Hero>,
    pub labels: &'a [Label],
    pub floor: f32,
    pub time: f32,
    /// How far the crowd has stepped back for the card in focus (0-1).
    pub recede: f32,
    /// How much the world is the galaxy (0-1), for its dust and its heart.
    pub galaxy: f32,
    /// How far the galaxy has spread out from its heart (0-1), at the start.
    pub spread: f32,
    /// How strongly the cards' halos glow in this layout.
    pub halo: f32,
}

#[derive(Debug, Clone, Copy)]
struct Body {
    pos: Vec3,
    vel: Vec3,
    rot: Quat,
    scale: f32,
    scale_v: f32,
    hover: f32,
    hover_v: f32,
    matched: f32,
    dim: f32,
    /// Seconds before it starts for a new layout, so the crowd moves as a wave.
    delay: f32,
}

#[derive(Debug, Clone, Copy)]
struct Goal {
    target: Vec3,
    yaw: f32,
    pitch: f32,
    distance: f32,
    shift: Vec2,
}

#[derive(Debug, Clone, Copy)]
struct Drag {
    id: i32,
    kind: PointerKind,
    start: Vec2,
    last: Vec2,
    moved: bool,
    /// Recent velocity, pixels per second.
    vel: Vec2,
    flip_start: f32,
}

/// The pixels a press may wander and still be a tap.
const TAP_SLOP: f32 = 7.0;
/// Galaxy zoom limits, as multiples of the layout's home distance.
const ZOOM: (f32, f32) = (0.12, 2.2);
/// Unfold zoom limits, in card widths.
const UNFOLD_ZOOM: (f32, f32) = (0.55, 4.5);
/// How far the crowd clears around the card in focus.
const CLEARING: f32 = 7.0;

pub struct Director {
    infos: Vec<CardInfo>,
    groups: Vec<String>,
    years: Vec<(f32, i64)>,
    layout: Layout,
    since_layout: f32,
    targets: Vec<Placement>,
    layout_labels: Vec<Label>,
    labels: Vec<Label>,
    bodies: Vec<Body>,
    instances: Vec<Instance>,
    cam: Camera,
    goal: Goal,
    orbit_vel: Vec2,
    mode: Mode,
    focus: Option<usize>,
    /// The last card in focus, while it flies back to its place.
    leaving: Option<usize>,
    stage_point: Vec3,
    focus_view: (f32, f32),
    flip: Spring,
    tilt_x: Spring,
    tilt_y: Spring,
    unfold: Spring,
    presence: Spring,
    hero_from: (Vec3, Quat, f32),
    hover: Option<usize>,
    matches: Option<Vec<bool>>,
    pointers: Vec<(i32, Vec2)>,
    drag: Option<Drag>,
    pinch: Option<f32>,
    wheel_acc: f32,
    idle: f32,
    time: f32,
    viewport: Vec2,
    stage: Stage,
    /// Where on screen the crowd's centre sits when nothing is in focus.
    home_shift: Vec2,
    galaxy: f32,
    halo: f32,
    /// Seconds since the world began spreading out.
    spread_t: f32,
    /// Summits and releases to label in the unfolded world, in the card's
    /// own units (x right, y up, z out of the card), with their words.
    hero_marks: Vec<(Vec3, String, String, LabelKind)>,
    actions: Vec<Action>,
    pub reduced_motion: bool,
}

impl Director {
    /// `groups` names the title groups `infos` point into; `years` gives
    /// each year's start on the arrival scale.
    pub fn new(
        infos: Vec<CardInfo>,
        groups: Vec<String>,
        years: Vec<(f32, i64)>,
        layout: Layout,
    ) -> Self {
        let n = infos.len();
        let (target, distance, pitch) = layout.home(n);
        let mut d = Self {
            bodies: Vec::with_capacity(n),
            instances: vec![Instance::default(); n],
            targets: Vec::with_capacity(n),
            layout_labels: Vec::new(),
            labels: Vec::new(),
            infos,
            groups,
            years,
            layout,
            since_layout: 0.0,
            cam: Camera {
                target,
                distance: distance * 1.9,
                pitch: pitch - 0.35,
                yaw: -0.9,
                ..Camera::default()
            },
            goal: Goal {
                target,
                yaw: 0.35,
                pitch,
                distance,
                shift: Vec2::ZERO,
            },
            orbit_vel: Vec2::ZERO,
            mode: Mode::Galaxy,
            focus: None,
            leaving: None,
            stage_point: Vec3::ZERO,
            focus_view: (0.0, 0.0),
            flip: Spring::new(0.0, 9.0, 0.82),
            tilt_x: Spring::new(0.0, 14.0, 0.9),
            tilt_y: Spring::new(0.0, 14.0, 0.9),
            unfold: Spring::new(0.0, 4.2, 1.0),
            presence: Spring::new(0.0, 6.5, 0.92),
            hero_from: (Vec3::ZERO, Quat::IDENTITY, 1.0),
            hover: None,
            matches: None,
            pointers: Vec::new(),
            drag: None,
            pinch: None,
            wheel_acc: 0.0,
            idle: 0.0,
            time: 0.0,
            viewport: Vec2::new(1280.0, 800.0),
            stage: Stage::default(),
            home_shift: Vec2::ZERO,
            galaxy: 1.0,
            halo: 1.0,
            spread_t: 0.0,
            hero_marks: Vec::new(),
            actions: Vec::new(),
            reduced_motion: false,
        };
        d.layout.place(
            &d.infos,
            &d.groups,
            &d.years,
            0.0,
            &mut d.targets,
            &mut d.layout_labels,
        );
        // everyone starts gathered at the heart and bursts out
        for (i, p) in d.targets.iter().enumerate() {
            let seed = d.infos.get(i).map_or(0.0, |c| c.seed);
            d.bodies.push(Body {
                pos: p.pos * 0.04 + Vec3::new(seed - 0.5, seed * 0.3, 0.5 - seed) * 0.6,
                vel: Vec3::ZERO,
                rot: Quat::IDENTITY,
                scale: 0.05,
                scale_v: 0.0,
                hover: 0.0,
                hover_v: 0.0,
                matched: 0.0,
                dim: 0.0,
                delay: 0.15 + 1.1 * (i as f32 / n.max(1) as f32).sqrt(),
            });
        }
        d
    }

    pub fn len(&self) -> usize {
        self.infos.len()
    }

    pub fn is_empty(&self) -> bool {
        self.infos.is_empty()
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Seconds since the reader last did anything.
    pub fn idle(&self) -> f32 {
        if self.focus.is_some() { 0.0 } else { self.idle }
    }

    pub fn layout(&self) -> Layout {
        self.layout
    }

    pub fn focused(&self) -> Option<usize> {
        self.focus
    }

    pub fn hovered(&self) -> Option<usize> {
        self.hover
    }

    pub fn camera(&self) -> &Camera {
        &self.cam
    }

    /// What happened since the last call.
    pub fn take_actions(&mut self) -> Vec<Action> {
        std::mem::take(&mut self.actions)
    }

    pub fn set_viewport(&mut self, width: f32, height: f32) {
        self.viewport = Vec2::new(width.max(1.0), height.max(1.0));
        self.cam.aspect = self.viewport.x / self.viewport.y;
    }

    pub fn set_stage(&mut self, stage: Stage) {
        self.stage = stage;
    }

    /// Where the crowd's centre sits on screen (NDC) while nothing is in
    /// focus: off to one side, to leave room for words.
    pub fn set_home_shift(&mut self, shift: Vec2) {
        self.home_shift = shift;
    }

    /// Starts with everyone in place and the camera home, as a page for one
    /// card does.
    pub fn skip_intro(&mut self) {
        self.layout.place(
            &self.infos,
            &self.groups,
            &self.years,
            self.time,
            &mut self.targets,
            &mut self.layout_labels,
        );
        for (b, t) in self.bodies.iter_mut().zip(&self.targets) {
            b.pos = t.pos;
            b.scale = t.scale;
            b.delay = 0.0;
        }
        self.since_layout = 10.0;
        self.spread_t = 10.0;
        self.cam.target = self.goal.target;
        self.cam.yaw = self.goal.yaw;
        self.cam.pitch = self.goal.pitch;
        self.cam.distance = self.goal.distance;
        self.cam.shift = self.home_shift;
        self.goal.shift = self.home_shift;
        // the instances the focus will fly from
        for (inst, b) in self.instances.iter_mut().zip(&self.bodies) {
            inst.pos = b.pos.to_array();
            inst.scale = b.scale;
        }
    }

    pub fn set_layout(&mut self, layout: Layout) {
        if layout == self.layout {
            return;
        }
        self.layout = layout;
        self.since_layout = 0.0;
        let n = self.infos.len().max(1) as f32;
        for (i, b) in self.bodies.iter_mut().enumerate() {
            let seed = self.infos.get(i).map_or(0.0, |c| c.seed);
            b.delay = 0.5 * (i as f32 / n) + 0.25 * seed;
        }
        if self.mode == Mode::Galaxy {
            let (target, distance, pitch) = layout.home(self.infos.len());
            self.goal.target = target;
            self.goal.distance = distance;
            self.goal.pitch = pitch;
            if layout == Layout::Wall {
                self.goal.yaw = 0.0;
            }
        }
    }

    /// Which cards the search keeps; `None` keeps everyone.
    pub fn set_matches(&mut self, matches: Option<Vec<bool>>) {
        self.matches = matches;
    }

    /// Marks to label once the card in focus unfolds, in its own units.
    pub fn set_hero_marks(&mut self, marks: Vec<(Vec3, String, String, LabelKind)>) {
        self.hero_marks = marks;
    }

    pub fn focus(&mut self, index: usize) {
        if index >= self.infos.len() || self.focus == Some(index) {
            return;
        }
        if self.focus.is_some() {
            // straight from one card to the next: the old one goes home
            self.release_hero();
        }
        let from = self.instances.get(index).copied().unwrap_or_default();
        self.hero_from = (
            Vec3::from_array(from.pos),
            Quat::from_array(from.rot),
            from.scale.max(0.05),
        );
        self.focus = Some(index);
        self.hover = None;
        self.mode = Mode::Focus;
        self.focus_view = (self.cam.yaw, self.cam.pitch.clamp(-0.5, 0.25));
        let d = self.focus_distance();
        let eye = self.cam.eye();
        let fwd = Camera {
            yaw: self.focus_view.0,
            pitch: self.focus_view.1,
            ..self.cam
        }
        .forward();
        self.stage_point = eye + fwd * d;
        self.goal = Goal {
            target: self.stage_point,
            yaw: self.focus_view.0,
            pitch: self.focus_view.1,
            distance: d,
            shift: self.goal.shift,
        };
        self.orbit_vel = Vec2::ZERO;
        self.flip.target = 0.0;
        self.flip.x = 0.0;
        self.flip.v = 0.0;
        self.unfold.target = 0.0;
        self.presence.target = 1.0;
        self.presence.x = 0.0;
        self.presence.v = 0.0;
        if self.reduced_motion {
            self.presence.snap();
        }
        self.actions.push(Action::Focused(index));
    }

    /// Back to the crowd.
    pub fn unfocus(&mut self) {
        if self.focus.is_none() {
            return;
        }
        self.release_hero();
        self.mode = Mode::Galaxy;
        let (target, distance, pitch) = self.layout.home(self.infos.len());
        self.goal = Goal {
            target,
            yaw: self.cam.yaw,
            pitch,
            distance: distance * 0.9,
            shift: Vec2::ZERO,
        };
        self.actions.push(Action::Unfocused);
    }

    fn release_hero(&mut self) {
        if let (Some(i), Some(hero)) = (self.focus, self.hero()) {
            if let Some(b) = self.bodies.get_mut(i) {
                b.pos = hero.pos;
                b.rot = hero.rot;
                b.scale = hero.scale;
                b.vel = Vec3::ZERO;
                b.delay = 0.0;
            }
            self.leaving = Some(i);
        }
        self.focus = None;
        self.presence.target = 0.0;
        self.presence.snap();
        self.unfold.target = 0.0;
        self.unfold.snap();
    }

    /// Turns the card in focus over.
    pub fn flip(&mut self) {
        if self.focus.is_none() || self.mode == Mode::Unfold {
            return;
        }
        let back = (self.flip.target / PI).round() as i64 % 2 == 0;
        self.flip.target = if back {
            self.flip.target + PI
        } else {
            self.flip.target - PI
        };
        if self.reduced_motion {
            self.flip.snap();
        }
        self.actions.push(Action::Flipped { back });
    }

    pub fn showing_back(&self) -> bool {
        ((self.flip.target / PI).round() as i64).rem_euclid(2) == 1
    }

    /// Lays the card in focus down and raises its land, or folds it back.
    pub fn set_unfold(&mut self, on: bool) {
        let Some(_) = self.focus else { return };
        if on == (self.mode == Mode::Unfold) {
            return;
        }
        if on {
            self.mode = Mode::Unfold;
            // the front comes up
            if self.showing_back() {
                self.flip.target -= PI;
            }
            self.unfold.target = 1.0;
            self.goal.pitch = -0.72;
            self.goal.distance = self.unfold_distance();
            self.goal.yaw = self.focus_view.0 + 0.35;
        } else {
            self.mode = Mode::Focus;
            self.unfold.target = 0.0;
            self.goal.pitch = self.focus_view.1;
            self.goal.yaw = self.focus_view.0;
            self.goal.distance = self.focus_distance();
        }
        if self.reduced_motion {
            self.unfold.snap();
        }
        self.actions.push(Action::Unfolded(on));
    }

    /// The next (or previous) card by number, from the one in focus.
    pub fn step(&mut self, by: i32) {
        let n = self.infos.len();
        if n == 0 {
            return;
        }
        let from = self.focus.or(self.hover).unwrap_or(0);
        let next = (from as i64 + i64::from(by)).rem_euclid(n as i64) as usize;
        let unfold = self.mode == Mode::Unfold;
        self.focus(next);
        if unfold {
            self.set_unfold(true);
        }
    }

    fn focus_distance(&self) -> f32 {
        let s = self.stage;
        self.cam
            .fit_distance(1.0 / 0.84, CARD_ASPECT / 0.78, s.w, s.h)
    }

    fn unfold_distance(&self) -> f32 {
        let s = self.stage;
        self.cam
            .fit_distance(2.1, 1.25, s.w, s.h)
            .clamp(UNFOLD_ZOOM.0, UNFOLD_ZOOM.1)
    }

    /// The shift that centres the view on the stage.
    fn stage_shift(&self) -> Vec2 {
        let s = self.stage;
        Vec2::new((s.x + s.w / 2.0) * 2.0 - 1.0, 1.0 - (s.y + s.h / 2.0) * 2.0)
    }

    fn ndc(&self, px: Vec2) -> Vec2 {
        Vec2::new(
            px.x / self.viewport.x * 2.0 - 1.0,
            1.0 - px.y / self.viewport.y * 2.0,
        )
    }

    /// The card under a point of the screen (CSS pixels).
    pub fn card_at(&self, px: Vec2) -> Option<usize> {
        self.card_near(px, 0.0)
    }

    fn hidden(&self, i: usize) -> bool {
        Some(i) == self.focus
            || self
                .matches
                .as_ref()
                .is_some_and(|m| !m.get(i).copied().unwrap_or(true))
            || self.instances.get(i).is_none_or(|c| c.scale <= 0.0)
    }

    /// The card under a point of the screen, or failing that the one whose
    /// centre is nearest it within `tolerance` CSS pixels: a fingertip is
    /// wider than a card seen from afar.
    pub fn card_near(&self, px: Vec2, tolerance: f32) -> Option<usize> {
        let ray = self.cam.ray(self.ndc(px));
        if let Some(i) = pick(&ray, &self.instances, |i| self.hidden(i)) {
            return Some(i);
        }
        if tolerance <= 0.0 {
            return None;
        }
        let vp = self.cam.view_proj();
        let mut best: Option<(usize, f32)> = None;
        for (i, c) in self.instances.iter().enumerate() {
            if self.hidden(i) {
                continue;
            }
            let clip = vp * Vec3::from_array(c.pos).extend(1.0);
            if clip.w <= 0.05 {
                continue;
            }
            let at = Vec2::new(
                (clip.x / clip.w + 1.0) / 2.0 * self.viewport.x,
                (1.0 - clip.y / clip.w) / 2.0 * self.viewport.y,
            );
            // nearer cards win ties: weigh the distance by depth a little
            let d = at.distance(px) * (1.0 + clip.w * 0.002);
            if d <= tolerance && best.is_none_or(|b| d < b.1) {
                best = Some((i, d));
            }
        }
        best.map(|b| b.0)
    }

    /// Whether a point of the screen is on the card in focus.
    pub fn on_hero(&self, px: Vec2) -> bool {
        let Some(h) = self.hero() else { return false };
        self.cam
            .ray(self.ndc(px))
            .hit_card(h.pos, h.rot, h.scale)
            .is_some()
    }

    pub fn pointer_down(&mut self, id: i32, kind: PointerKind, px: Vec2) {
        self.idle = 0.0;
        self.pointers.retain(|p| p.0 != id);
        self.pointers.push((id, px));
        if self.pointers.len() == 2 {
            self.drag = None;
            self.pinch = self.pinch_span();
            return;
        }
        self.orbit_vel = Vec2::ZERO;
        self.drag = Some(Drag {
            id,
            kind,
            start: px,
            last: px,
            moved: false,
            vel: Vec2::ZERO,
            flip_start: self.flip.x,
        });
    }

    fn pinch_span(&self) -> Option<f32> {
        match self.pointers.as_slice() {
            [a, b] => Some(a.1.distance(b.1).max(1.0)),
            _ => None,
        }
    }

    pub fn pointer_move(&mut self, id: i32, kind: PointerKind, px: Vec2, dt: f32) {
        if let Some(p) = self.pointers.iter_mut().find(|p| p.0 == id) {
            p.1 = px;
        }
        if let (Some(start), Some(now)) = (self.pinch, self.pinch_span()) {
            self.idle = 0.0;
            let ratio = now / start;
            self.pinch = Some(now);
            self.zoom_by(1.0 / ratio, true);
            return;
        }
        let Some(mut drag) = self.drag.filter(|d| d.id == id) else {
            if kind == PointerKind::Mouse {
                self.idle = 0.0;
                self.hover_at(px);
            }
            return;
        };
        self.idle = 0.0;
        let delta = px - drag.last;
        if !drag.moved && px.distance(drag.start) > TAP_SLOP {
            drag.moved = true;
        }
        if drag.moved {
            let v = delta / dt.max(1.0 / 240.0);
            drag.vel = drag.vel.lerp(v, 0.35);
            match self.mode {
                Mode::Galaxy | Mode::Unfold => {
                    let k = 1.0 / self.viewport.y.max(1.0) * 2.4;
                    self.goal.yaw -= delta.x * k;
                    let (lo, hi) = if self.mode == Mode::Unfold {
                        (-1.45, -0.12)
                    } else {
                        (-1.35, 1.1)
                    };
                    self.goal.pitch = (self.goal.pitch - delta.y * k).clamp(lo, hi);
                }
                Mode::Focus => {
                    // the card spins under the finger
                    let travel = px.x - drag.start.x;
                    self.flip.target =
                        drag.flip_start + travel / self.viewport.x.min(900.0) * PI * 1.6;
                    self.flip.x = self.flip.target;
                    self.flip.v = 0.0;
                }
            }
        }
        drag.last = px;
        self.drag = Some(drag);
        if kind == PointerKind::Mouse && self.mode == Mode::Focus {
            self.lean_towards(px);
        }
    }

    pub fn pointer_up(&mut self, id: i32, px: Vec2) {
        self.pointers.retain(|p| p.0 != id);
        if self.pinch.is_some() {
            if self.pointers.len() < 2 {
                self.pinch = None;
                self.settle_zoom();
            }
            return;
        }
        let Some(drag) = self.drag.take().filter(|d| d.id == id) else {
            return;
        };
        if drag.moved {
            match self.mode {
                Mode::Galaxy | Mode::Unfold => {
                    let k = 1.0 / self.viewport.y.max(1.0) * 2.4;
                    self.orbit_vel =
                        Vec2::new(-drag.vel.x * k, -drag.vel.y * k).clamp_length_max(4.0);
                }
                Mode::Focus => {
                    // let go: it carries on by its momentum to a face
                    let w = PI * 1.6 / self.viewport.x.min(900.0);
                    let spin = drag.vel.x * w;
                    let resting = ((self.flip.x + spin * 0.22) / PI).round() * PI;
                    let was_back = self.showing_back();
                    self.flip.target = resting;
                    self.flip.v = spin;
                    if self.showing_back() != was_back || (resting - drag.flip_start).abs() > 0.1 {
                        self.actions.push(Action::Flipped {
                            back: self.showing_back(),
                        });
                    }
                }
            }
            return;
        }
        self.tap(px, drag.kind);
    }

    pub fn pointer_cancel(&mut self, id: i32) {
        self.pointers.retain(|p| p.0 != id);
        if self.drag.is_some_and(|d| d.id == id) {
            self.drag = None;
        }
        if self.pointers.len() < 2 {
            self.pinch = None;
        }
    }

    pub fn pointer_leave(&mut self) {
        if self.hover.take().is_some() {
            self.actions.push(Action::Hovered(None));
        }
        self.tilt_x.target = 0.0;
        self.tilt_y.target = 0.0;
    }

    fn tap(&mut self, px: Vec2, kind: PointerKind) {
        let tolerance = match kind {
            PointerKind::Touch => 26.0,
            PointerKind::Pen => 14.0,
            PointerKind::Mouse => 8.0,
        };
        match self.mode {
            Mode::Galaxy => {
                if let Some(i) = self.card_near(px, tolerance) {
                    self.focus(i);
                }
            }
            Mode::Focus => {
                if self.on_hero(px) {
                    self.flip();
                } else if let Some(i) = self.card_at(px).filter(|_| self.presence.x > 0.9) {
                    self.focus(i);
                } else {
                    self.unfocus();
                }
            }
            Mode::Unfold => {}
        }
    }

    fn hover_at(&mut self, px: Vec2) {
        let hit = match self.mode {
            Mode::Galaxy => self.card_near(px, 8.0),
            Mode::Focus | Mode::Unfold => None,
        };
        if hit != self.hover {
            self.hover = hit;
            self.actions.push(Action::Hovered(hit));
        }
    }

    /// The card in focus leans towards the pointer.
    fn lean_towards(&mut self, px: Vec2) {
        let Some(h) = self.hero() else { return };
        let Some(c) = self.cam.project(h.pos) else {
            return;
        };
        let p = self.ndc(px);
        let half = Vec2::new(0.42 * self.stage.w, 0.42 * self.stage.h) * 2.0;
        let rel =
            ((p - c) / half.max(Vec2::splat(0.05))).clamp(Vec2::splat(-1.0), Vec2::splat(1.0));
        self.tilt_x.target = -rel.y * 0.14;
        self.tilt_y.target = rel.x * 0.19;
    }

    /// A phone's tilt, from its orientation (degrees), leans the card.
    pub fn orientation(&mut self, beta: f32, gamma: f32, base: (f32, f32)) {
        if self.mode != Mode::Focus {
            return;
        }
        let bx = ((beta - base.0) / 25.0).clamp(-1.0, 1.0);
        let gy = ((gamma - base.1) / 25.0).clamp(-1.0, 1.0);
        self.tilt_x.target = bx * 0.16;
        self.tilt_y.target = gy * 0.22;
    }

    /// A scroll of `dy` pixels (positive is away from the reader).
    pub fn wheel(&mut self, dy: f32) {
        self.idle = 0.0;
        let factor = (dy * 0.0016).clamp(-0.4, 0.4).exp();
        match self.mode {
            Mode::Galaxy | Mode::Unfold => self.zoom_by(factor, false),
            Mode::Focus => {
                // scrolling into the card unfolds it; out of it, lets it go
                self.wheel_acc += dy;
                if self.wheel_acc < -160.0 {
                    self.wheel_acc = 0.0;
                    self.set_unfold(true);
                } else if self.wheel_acc > 220.0 {
                    self.wheel_acc = 0.0;
                    self.unfocus();
                }
            }
        }
    }

    fn zoom_by(&mut self, factor: f32, pinching: bool) {
        match self.mode {
            Mode::Galaxy => {
                let home = self.layout.home(self.infos.len()).1;
                self.goal.distance =
                    (self.goal.distance * factor).clamp(home * ZOOM.0, home * ZOOM.1);
            }
            Mode::Unfold => {
                let d = self.goal.distance * factor;
                if d > UNFOLD_ZOOM.1 * 1.02 && !pinching {
                    self.set_unfold(false);
                } else {
                    self.goal.distance = d.clamp(UNFOLD_ZOOM.0, UNFOLD_ZOOM.1 * 1.05);
                }
            }
            Mode::Focus => {
                // a pinch: spreading unfolds, gathering lets go
                self.wheel_acc += (factor - 1.0) * 400.0;
                if self.wheel_acc < -120.0 {
                    self.wheel_acc = 0.0;
                    self.set_unfold(true);
                } else if self.wheel_acc > 160.0 {
                    self.wheel_acc = 0.0;
                    self.unfocus();
                }
            }
        }
    }

    fn settle_zoom(&mut self) {
        self.wheel_acc = 0.0;
        if self.mode == Mode::Unfold && self.goal.distance > UNFOLD_ZOOM.1 {
            self.set_unfold(false);
        }
    }

    /// The camera's yaw and pitch spun by keys or buttons (radians).
    pub fn orbit(&mut self, yaw: f32, pitch: f32) {
        self.idle = 0.0;
        self.goal.yaw += yaw;
        self.goal.pitch = (self.goal.pitch + pitch).clamp(-1.35, 1.1);
    }

    fn hero(&self) -> Option<Hero> {
        let index = self.focus?;
        Some(self.hero_pose(index))
    }

    /// The card in focus as it stands now.
    pub fn hero_now(&self) -> Option<Hero> {
        self.hero()
    }

    fn hero_pose(&self, index: usize) -> Hero {
        let (yaw, pitch) = self.focus_view;
        let tilt = Vec2::new(self.tilt_x.x, self.tilt_y.x);
        let upright = Quat::from_rotation_y(yaw)
            * Quat::from_rotation_x(pitch)
            * Quat::from_rotation_x(tilt.x)
            * Quat::from_rotation_y(tilt.y)
            * Quat::from_rotation_y(self.flip.x);
        let flat = Quat::from_rotation_y(yaw) * Quat::from_rotation_x(-FRAC_PI_2);
        let u = smooth(self.unfold.x.clamp(0.0, 1.0));
        let rot = upright.slerp(flat, u);
        let p = smooth(self.presence.x.clamp(0.0, 1.0));
        let (from_pos, from_rot, from_scale) = self.hero_from;
        // an arc, not a line: it rises as it comes
        let arc = Vec3::Y * (p * (1.0 - p) * 2.0);
        let pos = from_pos.lerp(self.stage_point, p) + arc - Vec3::Y * (u * 0.12);
        let back = {
            let normal = rot * Vec3::Z;
            normal.dot(self.cam.eye() - pos) < 0.0
        };
        Hero {
            index,
            pos,
            rot: from_rot.slerp(rot, p),
            scale: from_scale + (1.0 - from_scale) * p,
            presence: p,
            unfold: self.unfold.x.clamp(0.0, 1.2),
            back,
            tilt,
        }
    }

    /// Advances the world by `dt` seconds.
    pub fn update(&mut self, dt: f32) -> Frame<'_> {
        let dt = dt.clamp(0.0, 0.1);
        self.time += dt;
        self.spread_t += dt;
        self.since_layout += dt;
        self.idle += dt;
        let still = self.reduced_motion;

        // the camera
        let n = self.infos.len();
        if self.mode == Mode::Galaxy && self.idle > 4.0 && !still && self.drag.is_none() {
            self.goal.yaw += 0.028 * dt;
        }
        if self.mode != Mode::Focus {
            self.goal.yaw += self.orbit_vel.x * dt;
            let (lo, hi) = if self.mode == Mode::Unfold {
                (-1.45, -0.12)
            } else {
                (-1.35, 1.1)
            };
            self.goal.pitch = (self.goal.pitch + self.orbit_vel.y * dt).clamp(lo, hi);
            self.orbit_vel *= (-2.6 * dt).exp();
        }
        if self.mode == Mode::Focus {
            self.goal.distance = self.focus_distance();
            self.goal.target = self.stage_point;
            // a slow drift, so the card never sits dead still
            if !still {
                self.goal.yaw = self.focus_view.0 + (self.time * 0.21).sin() * 0.025;
                self.goal.pitch = self.focus_view.1 + (self.time * 0.17).cos() * 0.018;
            }
        }
        self.goal.shift = match (self.mode, self.layout) {
            (Mode::Galaxy, Layout::Galaxy) => self.home_shift,
            (Mode::Galaxy, _) => Vec2::ZERO,
            (Mode::Focus | Mode::Unfold, _) => self.stage_shift(),
        };
        let omega = if self.drag.is_some() { 14.0 } else { 5.5 };
        let k = 1.0 - (-omega * dt).exp();
        let k_slow = 1.0 - (-3.6 * dt).exp();
        if still {
            self.cam.target = self.goal.target;
            self.cam.yaw = self.goal.yaw;
            self.cam.pitch = self.goal.pitch;
            self.cam.distance = self.goal.distance;
            self.cam.shift = self.goal.shift;
        } else {
            self.cam.target = self.cam.target.lerp(self.goal.target, k_slow);
            self.cam.yaw += (self.goal.yaw - self.cam.yaw) * k;
            self.cam.pitch += (self.goal.pitch - self.cam.pitch) * k;
            let ln = self.cam.distance.ln()
                + (self.goal.distance.ln() - self.cam.distance.ln()) * k_slow;
            self.cam.distance = ln.exp();
            self.cam.shift = self.cam.shift.lerp(self.goal.shift, k_slow);
        }

        // the hero's springs
        for s in [
            &mut self.flip,
            &mut self.tilt_x,
            &mut self.tilt_y,
            &mut self.unfold,
            &mut self.presence,
        ] {
            if still {
                s.snap();
            } else {
                s.step(dt);
            }
        }
        if self.presence.x < 0.02 && self.presence.target == 0.0 {
            self.leaving = None;
        }

        // the crowd
        self.layout.place(
            &self.infos,
            &self.groups,
            &self.years,
            self.time,
            &mut self.targets,
            &mut self.layout_labels,
        );
        let eye = self.cam.eye();
        let recede = self.presence.x.clamp(0.0, 1.0);
        let clearing = if self.focus.is_some() {
            CLEARING * recede
        } else {
            0.0
        };
        let since = self.since_layout;
        for (i, (b, t)) in self.bodies.iter_mut().zip(&self.targets).enumerate() {
            let mut target = t.pos;
            if clearing > 0.0 {
                let away = target - self.stage_point;
                let d = away.length();
                if d < clearing {
                    target += away.normalize_or(Vec3::Y) * (clearing - d) * 1.4;
                }
            }
            let hovered = self.hover == Some(i);
            let matched = self
                .matches
                .as_ref()
                .map(|m| m.get(i).copied().unwrap_or(true));
            let goal_scale = t.scale
                * match matched {
                    Some(false) => 0.72,
                    _ => 1.0,
                };
            if hovered {
                target += (eye - target).normalize_or(Vec3::Z) * 0.35;
            }
            if still || since > b.delay {
                if still {
                    b.pos = target;
                    b.scale = goal_scale;
                } else {
                    damp_vec3(&mut b.pos, &mut b.vel, target, 3.4, dt);
                    damp(&mut b.scale, &mut b.scale_v, goal_scale, 5.0, dt);
                }
            }
            let face = if t.billboard {
                let to_eye = (eye - b.pos).normalize_or(Vec3::Z);
                let sway = Quat::from_rotation_z((self.time * 0.3 + i as f32).sin() * 0.04);
                facing(to_eye, Vec3::Y) * sway
            } else {
                t.rot
            };
            let turn = if still { 1.0 } else { 1.0 - (-6.0 * dt).exp() };
            b.rot = b.rot.slerp(face, turn).normalize();
            damp(
                &mut b.hover,
                &mut b.hover_v,
                if hovered { 1.0 } else { 0.0 },
                16.0,
                dt,
            );
            let m_goal = match matched {
                Some(true) => 1.0,
                _ => 0.0,
            };
            b.matched += (m_goal - b.matched) * (1.0 - (-8.0 * dt).exp());
            let d_goal = match (matched, self.focus) {
                (Some(false), _) => 0.85,
                (_, Some(f)) if f != i => 0.7 * recede,
                _ => 0.0,
            };
            b.dim += (d_goal - b.dim) * (1.0 - (-6.0 * dt).exp());
        }
        let hero = self.focus.map(|i| self.hero_pose(i));
        for (i, (inst, b)) in self.instances.iter_mut().zip(&self.bodies).enumerate() {
            let hidden = Some(i) == self.focus;
            *inst = Instance {
                pos: b.pos.to_array(),
                scale: if hidden {
                    0.0
                } else {
                    b.scale * (1.0 + 0.12 * b.hover)
                },
                rot: b.rot.to_array(),
                state: [b.hover, b.matched, b.dim, 0.0],
            };
        }

        // the words in the world
        self.labels.clear();
        if self.mode == Mode::Galaxy || recede < 0.5 {
            self.labels.extend(self.layout_labels.iter().cloned());
        }
        if let Some(h) = hero.filter(|h| h.unfold > 0.35) {
            let model = h.model();
            for (local, text, note, kind) in &self.hero_marks {
                let lifted = Vec3::new(local.x, local.y, local.z * h.unfold.min(1.0));
                self.labels.push(Label {
                    pos: model.transform_point3(lifted),
                    text: text.clone(),
                    note: note.clone(),
                    kind: *kind,
                });
            }
        }
        let _ = n;

        let floor = self.layout.floor(self.infos.len());
        let camera = self.cam;
        let g_goal = if self.layout == Layout::Galaxy {
            1.0
        } else {
            0.0
        };
        self.galaxy += (g_goal - self.galaxy) * (1.0 - (-2.5 * dt).exp());
        self.halo += (self.layout.halo() - self.halo) * (1.0 - (-2.5 * dt).exp());
        let spread = smooth(((self.spread_t - 0.1) / 2.2).clamp(0.0, 1.0));
        Frame {
            camera,
            view_proj: camera.view_proj(),
            eye: camera.eye(),
            instances: &self.instances,
            hero,
            labels: &self.labels,
            floor,
            time: self.time,
            recede,
            galaxy: self.galaxy,
            spread,
            halo: self.halo,
        }
    }

    /// Whether anything is still moving (so drawing can rest when not).
    pub fn busy(&self) -> bool {
        true
    }
}

fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn director(n: usize) -> Director {
        let infos = (0..n)
            .map(|i| CardInfo {
                weight: (i % 5) as f32 / 4.0,
                group: (i % 3) as u8,
                when: i as f32 / n as f32,
                seed: (i as f32 * 0.61).fract(),
            })
            .collect();
        let mut d = Director::new(
            infos,
            vec!["a".into(), "b".into(), "c".into()],
            vec![(0.0, 2022)],
            Layout::Galaxy,
        );
        d.set_viewport(1200.0, 800.0);
        d
    }

    fn run(d: &mut Director, secs: f32) {
        let mut t = 0.0;
        while t < secs {
            let _ = d.update(1.0 / 60.0);
            t += 1.0 / 60.0;
        }
    }

    /// Where card `i` is drawn on screen, in pixels.
    fn on_screen(d: &Director, i: usize) -> Vec2 {
        let inst = d.instances[i];
        let ndc = d.cam.project(Vec3::from_array(inst.pos)).expect("in front");
        Vec2::new(
            (ndc.x + 1.0) / 2.0 * d.viewport.x,
            (1.0 - ndc.y) / 2.0 * d.viewport.y,
        )
    }

    #[test]
    fn a_tap_on_a_card_brings_it_up_and_another_flips_it() {
        let mut d = director(300);
        run(&mut d, 4.0);
        let px = on_screen(&d, 0);
        assert_eq!(d.card_at(px), Some(0));
        d.pointer_down(1, PointerKind::Touch, px);
        d.pointer_up(1, px);
        assert_eq!(d.mode(), Mode::Focus);
        assert_eq!(d.take_actions(), vec![Action::Focused(0)]);
        run(&mut d, 2.0);
        let hero = d.hero().expect("a hero");
        assert!(hero.presence > 0.99);
        // the hero sits in the middle of the screen, facing the camera
        let c = d.cam.project(hero.pos).expect("in front");
        assert!(c.distance(d.cam.shift) < 0.05, "{c:?}");
        assert!((hero.rot * Vec3::Z).dot(d.cam.eye() - hero.pos) > 0.0);
        let mid = Vec2::new(d.viewport.x / 2.0, d.viewport.y / 2.0);
        d.pointer_down(2, PointerKind::Mouse, mid);
        d.pointer_up(2, mid);
        assert_eq!(d.take_actions(), vec![Action::Flipped { back: true }]);
        run(&mut d, 2.0);
        assert!(d.hero().expect("a hero").back);
    }

    #[test]
    fn unfolding_lays_the_card_down_and_folding_stands_it_up() {
        let mut d = director(50);
        run(&mut d, 2.0);
        d.focus(3);
        run(&mut d, 1.5);
        d.set_unfold(true);
        run(&mut d, 3.0);
        let h = d.hero().expect("a hero");
        assert!(h.unfold > 0.98);
        assert!((h.rot * Vec3::Z).y > 0.99, "the front faces up");
        assert!(d.cam.pitch < -0.5, "the camera looks down");
        // zooming out far enough folds it back up
        for _ in 0..20 {
            if d.mode() != Mode::Unfold {
                break;
            }
            d.wheel(400.0);
        }
        assert_eq!(d.mode(), Mode::Focus);
        d.unfocus();
        run(&mut d, 3.0);
        assert_eq!(d.mode(), Mode::Galaxy);
        assert!(d.instances[3].scale > 0.3, "it is back in the crowd");
    }

    #[test]
    fn dragging_orbits_and_lets_go_with_momentum() {
        let mut d = director(100);
        run(&mut d, 1.0);
        let yaw = d.goal.yaw;
        d.pointer_down(1, PointerKind::Mouse, Vec2::new(500.0, 400.0));
        for k in 1..10 {
            d.pointer_move(
                1,
                PointerKind::Mouse,
                Vec2::new(500.0 + k as f32 * 20.0, 400.0),
                1.0 / 60.0,
            );
        }
        d.pointer_up(1, Vec2::new(680.0, 400.0));
        assert!(d.goal.yaw < yaw);
        let after = d.goal.yaw;
        run(&mut d, 0.5);
        assert!(d.goal.yaw < after, "momentum carries it on");
        assert_eq!(d.mode(), Mode::Galaxy);
    }

    #[test]
    fn search_dims_the_rest_and_hides_them_from_the_pointer() {
        let mut d = director(40);
        run(&mut d, 3.0);
        let mut keep = vec![false; 40];
        keep[0] = true;
        d.set_matches(Some(keep));
        run(&mut d, 1.0);
        assert!(d.instances[1].state[2] > 0.5);
        assert!(d.instances[0].state[1] > 0.5);
        let px = on_screen(&d, 1);
        assert_ne!(d.card_at(px), Some(1));
    }

    #[test]
    fn every_layout_settles() {
        let mut d = director(120);
        for layout in Layout::ALL {
            d.set_layout(layout);
            run(&mut d, 4.0);
            // some layouts turn slowly; nothing races
            let fastest = d.bodies.iter().map(|b| b.vel.length()).fold(0.0, f32::max);
            assert!(fastest < 0.6, "{layout:?}: {fastest}");
        }
    }
}
