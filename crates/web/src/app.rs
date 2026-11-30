//! The running world: data, the director, the renderer and the page, tied
//! together by one frame loop. Event listeners only queue what happened; the
//! frame drains the queue, so no handler ever re-enters the app.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;

use cards_model::{Detail, Role, Shipped, World};
use cards_paint::Part;
use cards_scene::{Action, CardInfo, Director, LabelKind, Layout, Mode, PointerKind, Stage};
use glam::{Vec2, Vec3};
use wasm_bindgen::JsCast;
use web_sys::{Element, HtmlCanvasElement, HtmlElement, HtmlImageElement, HtmlInputElement};

use crate::dom::{self, esc};
use crate::error::WebError;
use crate::render::{CardStatic, Renderer};
use crate::textures::{Atlases, HeroTextures, NearCache};
use crate::ui::{self, Labels, Narrow, Tab};

/// Something that happened on the page, waiting for the next frame.
pub enum Ev {
    PointerDown {
        id: i32,
        kind: PointerKind,
        at: Vec2,
    },
    PointerMove {
        id: i32,
        kind: PointerKind,
        at: Vec2,
    },
    PointerUp {
        id: i32,
        at: Vec2,
    },
    PointerCancel {
        id: i32,
    },
    PointerLeave,
    Wheel {
        dy: f32,
    },
    Key {
        key: String,
    },
    Resize,
    Orientation {
        beta: f32,
        gamma: f32,
    },
    Search(String),
    /// A card named by its id, from a link on the page.
    OpenId(String),
    ContextLost,
    SearchKey(String),
    Pick(usize),
    Layout(Layout),
    Act(String),
    PopState,
    Detail(usize, Box<Detail>),
    Face(usize, HtmlImageElement),
}

pub type Queue = Rc<RefCell<VecDeque<Ev>>>;

pub struct App {
    pub world: Rc<World>,
    /// The site's root, absolute.
    pub root: String,
    pub director: Director,
    renderer: Renderer,
    atlases: Atlases,
    near: NearCache,
    hero: Option<HeroTextures>,
    atlas_img: HtmlImageElement,
    faces: HashMap<usize, HtmlImageElement>,
    details: HashMap<usize, Box<Detail>>,
    asked: std::collections::HashSet<usize>,
    canvas: HtmlCanvasElement,
    css: (f32, f32),
    last: f64,
    slow: f32,
    fast: f32,
    pub queue: Queue,
    labels: Labels,
    panel: Element,
    tip: Element,
    hint: Element,
    results: Element,
    search: HtmlInputElement,
    haystacks: Vec<String>,
    hits: Vec<usize>,
    active: usize,
    tab: Tab,
    shown: usize,
    filter: Option<u8>,
    /// The list narrowed to a place, a month or a release.
    narrow: Option<Narrow>,
    /// Who is lit up in the world, when the reader asked: what asked, in
    /// words, and who.
    lit: Option<(String, String, Vec<bool>)>,
    lit_el: Element,
    sheet: Element,
    holo: Element,
    toast: Element,
    /// The front page's figures, counted up as the world opens.
    counts: Vec<(Element, u32)>,
    alive: f32,
    /// Whether the galaxy is drawn in close, by the hint's "zoom".
    zoomed: bool,
    strata: Vec<[f32; 4]>,
    orientation_base: Option<(f32, f32)>,
    pointer: Vec2,
    touch: bool,
    home_distance: f32,
    title: String,
    /// The GPU context is gone; nothing more is drawn.
    lost: bool,
    /// Frames skipped while nothing needs to move quickly.
    skip: u32,
}

fn seed(s: &str) -> f32 {
    let mut h: u32 = 0x811c_9dc5;
    for b in s.bytes() {
        h = (h ^ u32::from(b)).wrapping_mul(0x0100_0193);
    }
    (h >> 8) as f32 / (1u32 << 24) as f32
}

fn group_of(world: &World, role: Role) -> u8 {
    let areas = world.site.areas.len() as u8;
    match role {
        Role::Area(i) => i,
        Role::Polymath => areas,
        Role::Kind(k) => areas + 1 + k.index() as u8,
    }
}

impl App {
    pub fn new(
        world: World,
        root: String,
        atlas_img: HtmlImageElement,
        canvas: HtmlCanvasElement,
        queue: Queue,
    ) -> Result<Self, WebError> {
        let world = Rc::new(world);
        let gl = cards_gl::Gl::new(&canvas)?;
        let n = world.cards.len();
        let most = world
            .cards
            .iter()
            .map(|c| c.total())
            .max()
            .unwrap_or(1)
            .max(1) as f32;
        let (t0, t1) = (
            world.cards.iter().map(|c| c.since).min().unwrap_or(0),
            world.cards.iter().map(|c| c.since).max().unwrap_or(1),
        );
        let span = (t1 - t0).max(1) as f32;
        let infos: Vec<CardInfo> = world
            .cards
            .iter()
            .map(|c| CardInfo {
                weight: (c.total() as f32).ln_1p() / most.ln_1p(),
                group: group_of(&world, c.role),
                when: (c.since - t0) as f32 / span,
                seed: seed(c.id.as_str()),
            })
            .collect();
        let mut groups: Vec<String> = world.site.areas.iter().map(|f| f.role.clone()).collect();
        groups.push(world.site.polymath.role.clone());
        groups.extend(world.site.kinds.iter().map(|f| f.role.clone()));
        let years = (ui::year(t0) + 1..=ui::year(t1))
            .map(|y| {
                let start = cards_model::display::year_start(y);
                ((start - t0) as f32 / span, y)
            })
            .collect();
        let statics = world
            .cards
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let col = world.facet(c.role).map_or([133, 169, 255], |f| {
                    if c.role == Role::Polymath {
                        [133, 169, 255]
                    } else {
                        f.color
                    }
                });
                CardStatic {
                    meta: [
                        i as f32,
                        c.avatar.as_ref().map_or(-1.0, |a| a.tile as f32),
                        c.no as f32,
                        (c.name.chars().count() as f32 * 25.0).min(872.0),
                    ],
                    color: [
                        f32::from(col[0]) / 255.0,
                        f32::from(col[1]) / 255.0,
                        f32::from(col[2]) / 255.0,
                        infos.get(i).map_or(0.0, |x| x.weight),
                    ],
                }
            })
            .collect();
        let renderer = Renderer::new(gl, statics)?;
        let atlases = Atlases::new(&renderer.gl, &world, &atlas_img)?;
        let mobile = dom::media("(pointer: coarse)");
        let near = NearCache::new(&renderer.gl, n, if mobile { 12 } else { 24 })?;
        let reduced = dom::media("(prefers-reduced-motion: reduce)");
        let layout = Layout::Galaxy;
        let mut director = Director::new(infos, groups, years, layout);
        director.reduced_motion = reduced;
        let home_distance = layout.home(n).1;
        let haystacks = world
            .cards
            .iter()
            .map(|c| {
                let mut h = format!(
                    "{} {} {} no.{:04} {}",
                    c.name,
                    c.login,
                    ui::role_of(&world, c),
                    c.no,
                    c.no
                );
                for (p, _) in &c.places {
                    h.push(' ');
                    h.push_str(p);
                }
                h.to_lowercase()
            })
            .collect();
        let title = dom::document()?.title();
        let counts = dom::query_all("[data-count]")
            .into_iter()
            .filter_map(|el| {
                let n = el.get_attribute("data-count")?.parse().ok()?;
                Some((el, n))
            })
            .collect();
        let mut app = Self {
            world,
            root,
            director,
            renderer,
            atlases,
            near,
            hero: None,
            atlas_img,
            faces: HashMap::new(),
            details: HashMap::new(),
            asked: Default::default(),
            canvas,
            css: (1.0, 1.0),
            last: dom::now(),
            slow: 0.0,
            fast: 0.0,
            queue,
            labels: Labels::new(dom::by_id::<Element>("labels")?),
            panel: dom::by_id("panel")?,
            tip: dom::by_id("tip")?,
            hint: dom::by_id("hint")?,
            results: dom::by_id("results")?,
            search: dom::by_id("q")?,
            haystacks,
            hits: Vec::new(),
            active: 0,
            tab: Tab::Changes,
            shown: 60,
            filter: None,
            narrow: None,
            lit: None,
            lit_el: dom::by_id("lit")?,
            sheet: dom::by_id("sheet")?,
            holo: dom::by_id("holo")?,
            toast: dom::by_id("toast")?,
            counts,
            alive: 0.0,
            zoomed: false,
            strata: Vec::new(),
            orientation_base: None,
            pointer: Vec2::ZERO,
            touch: mobile,
            home_distance,
            title,
            lost: false,
            skip: 0,
        };
        app.resize();
        app.hint_for(Mode::Galaxy);
        Ok(app)
    }

    pub fn resize(&mut self) {
        let w = self.canvas.client_width().max(1) as f32;
        let h = self.canvas.client_height().max(1) as f32;
        let dpr = dom::window().map_or(1.0, |w| w.device_pixel_ratio()) as f32;
        let dpr = dpr.clamp(1.0, 2.0);
        self.css = (w, h);
        self.renderer.resize(w, h, dpr);
        self.canvas.set_width(self.renderer.size.0 as u32);
        self.canvas.set_height(self.renderer.size.1 as u32);
        self.director.set_viewport(w, h);
        // the galaxy sits clear of the words: to their right on a wide
        // screen, above them on a tall one
        let shift = if w > 900.0 && w / h > 1.15 {
            Vec2::new(0.2, 0.03)
        } else if w / h < 0.9 {
            Vec2::new(0.0, 0.16)
        } else {
            Vec2::new(0.08, 0.06)
        };
        self.director.set_home_shift(shift);
        self.update_stage();
    }

    pub fn describe(&self) -> String {
        let c = self.director.camera();
        let hero = self.director.hero_now();
        format!(
            "{{\"mode\":\"{:?}\",\"layout\":\"{}\",\"focus\":{},\"cam\":{{\"target\":[{:.3},{:.3},{:.3}],\"yaw\":{:.3},\"pitch\":{:.3},\"distance\":{:.3},\"shift\":[{:.3},{:.3}],\"aspect\":{:.3}}},\"hero\":{},\"scale\":{:.2},\"css\":[{},{}]}}",
            self.director.mode(),
            self.director.layout().key(),
            self.director.focused().map_or("null".to_owned(), |i| i.to_string()),
            c.target.x,
            c.target.y,
            c.target.z,
            c.yaw,
            c.pitch,
            c.distance,
            c.shift.x,
            c.shift.y,
            c.aspect,
            hero.map_or("null".to_owned(), |h| format!(
                "{{\"pos\":[{:.3},{:.3},{:.3}],\"scale\":{:.3},\"presence\":{:.3},\"unfold\":{:.3},\"dist\":{:.3}}}",
                h.pos.x,
                h.pos.y,
                h.pos.z,
                h.scale,
                h.presence,
                h.unfold,
                h.pos.distance(c.eye())
            )),
            self.renderer.scale,
            self.css.0,
            self.css.1
        )
    }

    /// Tells the director where the card in focus may sit: clear of the
    /// top bar and the panel.
    fn update_stage(&mut self) {
        let (w, h) = self.css;
        let top = dom::query(".top").map_or(0.0, |e| e.get_bounding_client_rect().bottom() as f32);
        let mut stage = Stage {
            x: 0.0,
            y: top / h,
            w: 1.0,
            h: 1.0 - top / h,
        };
        if self.director.focused().is_some() && !self.panel.has_attribute("hidden") {
            let r = self.panel.get_bounding_client_rect();
            let (pl, pt) = (r.left() as f32, r.top() as f32);
            if w > 760.0 {
                stage.w = (pl / w).clamp(0.3, 1.0);
            } else {
                stage.h = ((pt - top) / h).clamp(0.2, 1.0);
            }
        }
        self.director.set_stage(stage);
    }

    /// Opens a card straight away, as a page for it does.
    pub fn open(&mut self, id: &str) {
        if let Some(i) = self.world.cards.iter().position(|c| c.id.as_str() == id) {
            self.director.skip_intro();
            self.director.focus(i);
        }
    }

    pub fn frame(&mut self, now: f64) -> Result<(), WebError> {
        if self.lost {
            return Ok(());
        }
        // left alone, the world turns slowly enough to draw half as often
        let quiet = self.director.idle() > 20.0 && self.queue.borrow().is_empty();
        self.skip = if quiet { (self.skip + 1) % 2 } else { 0 };
        if self.skip == 1 {
            return Ok(());
        }
        let dt = (((now - self.last) / 1000.0) as f32).clamp(0.0, 0.1);
        self.last = now;
        self.drain(dt)?;
        self.count_up(dt);

        if !self.atlases.lands_done(&self.world) {
            self.atlases
                .grow_lands(&self.renderer.gl.gl, &self.world, 4.0)?;
        }
        self.adapt(dt);

        let frame = self.director.update(dt);
        self.renderer.update_sparks(dt, frame.cursor);
        // the cards nearest the eye get their full fronts
        let cam = frame.camera;
        let tan = (cam.fov / 2.0).tan();
        let h_px = self.css.1;
        let mut near: Vec<(f32, usize)> = frame
            .instances
            .iter()
            .enumerate()
            .filter(|(_, c)| c.scale > 0.0 && c.state[2] < 0.5)
            .filter_map(|(i, c)| {
                let p = Vec3::from_array(c.pos);
                let to = p - frame.eye;
                let d = to.dot(cam.forward());
                if d < 0.1 {
                    return None;
                }
                let px = c.scale / (2.0 * d * tan) * h_px * 1.585;
                let ndc = cam.project(p)?;
                (ndc.x.abs() < 1.2 && ndc.y.abs() < 1.2 && px > 150.0).then_some((px, i))
            })
            .collect();
        near.sort_by(|a, b| b.0.total_cmp(&a.0));
        let wanted: Vec<usize> = near.iter().map(|x| x.1).collect();
        self.near.update(
            &self.renderer.gl.gl,
            &self.world,
            &self.atlas_img,
            &wanted,
            2,
            dt,
        );

        let hero = frame.hero;
        self.renderer.draw(
            &frame,
            &self.world,
            &self.atlases,
            &self.near,
            self.hero.as_ref(),
            &self.strata,
            self.home_distance,
        )?;

        let (w, h) = self.css;
        let vp = frame.view_proj;
        let eye = frame.eye;
        self.labels.place(frame.labels, |p| {
            let c = vp * p.extend(1.0);
            if c.w <= 0.05 {
                return None;
            }
            let ndc = Vec2::new(c.x / c.w, c.y / c.w);
            if ndc.x.abs() > 1.1 || ndc.y.abs() > 1.1 {
                return None;
            }
            Some((
                Vec2::new((ndc.x + 1.0) / 2.0 * w, (1.0 - ndc.y) / 2.0 * h),
                p.distance(eye),
            ))
        });
        let _ = hero;
        let actions = self.director.take_actions();
        for a in actions {
            self.on_action(a)?;
        }
        Ok(())
    }

    /// Dynamic resolution: render fewer pixels when frames run long.
    fn adapt(&mut self, dt: f32) {
        if dt <= 0.0 {
            return;
        }
        if dt > 1.0 / 40.0 {
            self.slow += dt;
            self.fast = 0.0;
        } else if dt < 1.0 / 55.0 {
            self.fast += dt;
            self.slow = (self.slow - dt).max(0.0);
        }
        if self.slow > 0.8 && self.renderer.scale > 0.5 {
            self.renderer.scale = (self.renderer.scale * 0.85).max(0.5);
            self.slow = 0.0;
        } else if self.fast > 4.0 && self.renderer.scale < 1.0 {
            self.renderer.scale = (self.renderer.scale * 1.1).min(1.0);
            self.fast = 0.0;
        }
    }

    fn drain(&mut self, dt: f32) -> Result<(), WebError> {
        loop {
            let ev = self.queue.borrow_mut().pop_front();
            let Some(ev) = ev else { break };
            self.handle(ev, dt)?;
        }
        Ok(())
    }

    fn handle(&mut self, ev: Ev, dt: f32) -> Result<(), WebError> {
        match ev {
            Ev::PointerDown { id, kind, at } => {
                self.touch = kind != PointerKind::Mouse;
                self.director.pointer_down(id, kind, at);
                self.close_results();
            }
            Ev::PointerMove { id, kind, at } => {
                self.pointer = at;
                self.director
                    .pointer_move(id, kind, at, dt.max(1.0 / 120.0));
                if self.director.hovered().is_some() || self.director.hovered_spot().is_some() {
                    dom::style(
                        &self.tip,
                        "transform",
                        &format!("translate3d({}px,{}px,0)", at.x + 16.0, at.y + 18.0),
                    );
                }
                if kind == PointerKind::Mouse {
                    self.cursor_at(at);
                }
            }
            Ev::PointerUp { id, at } => self.director.pointer_up(id, at),
            Ev::PointerCancel { id } => self.director.pointer_cancel(id),
            Ev::PointerLeave => self.director.pointer_leave(),
            Ev::Wheel { dy } => self.director.wheel(dy),
            Ev::Resize => self.resize(),
            Ev::Orientation { beta, gamma } => {
                let base = *self.orientation_base.get_or_insert((beta, gamma));
                self.director.orientation(beta, gamma, base);
            }
            Ev::Key { key } => self.key(&key),
            Ev::Search(q) => self.run_search(&q),
            Ev::OpenId(id) => {
                if let Some(html) = dom::document()?.document_element() {
                    dom::class(&html, "listing", false);
                }
                for b in dom::query_all("[data-act=list]") {
                    dom::attr(&b, "aria-pressed", "false");
                }
                if let Some(i) = self.world.cards.iter().position(|c| c.id.as_str() == id) {
                    self.director.focus(i);
                }
            }
            Ev::ContextLost => {
                self.lost = true;
                if let Some(n) = dom::query("#notice") {
                    dom::text(
                        &n,
                        "The GPU went away; reload the page to bring the world back.",
                    );
                    dom::show(&n, true);
                }
                if let Some(html) = dom::document()?.document_element() {
                    dom::class(&html, "flat", true);
                    dom::class(&html, "live", false);
                }
            }
            Ev::SearchKey(k) => self.search_key(&k),
            Ev::Pick(i) => {
                self.close_results();
                self.director.focus(i);
            }
            Ev::Layout(l) => {
                if self.director.focused().is_some() {
                    self.director.unfocus();
                }
                self.director.set_layout(l);
                self.home_distance = l.home(self.world.cards.len()).1;
                if let Some(html) = dom::document()?.document_element() {
                    for other in Layout::ALL {
                        dom::class(&html, &format!("in-{}", other.key()), other == l);
                    }
                }
                for b in dom::query_all("[data-layout]") {
                    dom::attr(
                        &b,
                        "aria-pressed",
                        if b.get_attribute("data-layout").as_deref() == Some(l.key()) {
                            "true"
                        } else {
                            "false"
                        },
                    );
                }
            }
            Ev::Act(act) => self.act(&act)?,
            Ev::PopState => self.follow_location(),
            Ev::Detail(i, d) => {
                self.details.insert(i, d);
                if self.director.focused() == Some(i) {
                    self.ring_for(i);
                    self.render_panel();
                }
            }
            Ev::Face(i, im) => {
                self.faces.insert(i, im);
                if self.director.focused() == Some(i) {
                    self.paint_hero(i)?;
                }
            }
        }
        Ok(())
    }

    fn key(&mut self, key: &str) {
        // the share sheet takes the keys while it is open
        if !self.sheet.has_attribute("hidden") {
            match key {
                "Escape" => self.close_sheet(),
                // Enter and the space bar turn it where it has the focus
                "f" => {
                    crate::share::turn(&self.holo);
                }
                _ => {}
            }
            return;
        }
        let mode = self.director.mode();
        match key {
            "Escape" => match mode {
                Mode::Unfold => self.director.set_unfold(false),
                Mode::Focus => self.director.unfocus(),
                Mode::Galaxy => {
                    self.close_results();
                    self.clear_lit();
                }
            },
            "ArrowRight" | "j" if mode != Mode::Galaxy => self.director.step(1),
            "ArrowLeft" | "k" if mode != Mode::Galaxy => self.director.step(-1),
            "ArrowRight" => self.director.orbit(-0.25, 0.0),
            "ArrowLeft" => self.director.orbit(0.25, 0.0),
            "ArrowUp" if mode == Mode::Galaxy => self.director.orbit(0.0, 0.12),
            "ArrowDown" if mode == Mode::Galaxy => self.director.orbit(0.0, -0.12),
            "f" | " " => self.director.flip(),
            "u" => self.director.set_unfold(mode != Mode::Unfold),
            "1" | "2" | "3" | "4" | "5" => {
                let k = key.parse::<usize>().unwrap_or(1) - 1;
                if let Some(l) = Layout::ALL.get(k) {
                    self.queue.borrow_mut().push_back(Ev::Layout(*l));
                }
            }
            "+" | "=" => self.director.wheel(-240.0),
            "-" => self.director.wheel(240.0),
            _ => {}
        }
    }

    fn run_search(&mut self, q: &str) {
        let terms: Vec<String> = q.split_whitespace().map(str::to_lowercase).collect();
        // a search takes over from whatever was lit
        if self.lit.take().is_some() {
            self.show_lit();
        }
        if terms.is_empty() {
            self.director.set_matches(None);
            self.hits.clear();
            self.close_results();
            self.filter_roster(None);
            return;
        }
        let keep: Vec<bool> = self
            .haystacks
            .iter()
            .map(|h| terms.iter().all(|t| h.contains(t.as_str())))
            .collect();
        self.hits = keep
            .iter()
            .enumerate()
            .filter(|(_, k)| **k)
            .map(|(i, _)| i)
            .collect();
        self.filter_roster(Some(&keep));
        self.active = 0;
        self.director.set_matches(Some(keep));
        self.render_results();
    }

    /// The list follows the search too.
    fn filter_roster(&self, keep: Option<&[bool]>) {
        for (i, li) in dom::query_all(".roster > li").iter().enumerate() {
            dom::show(li, keep.is_none_or(|k| k.get(i).copied().unwrap_or(true)));
        }
    }

    fn render_results(&mut self) {
        let html: String = if self.hits.is_empty() {
            r#"<li class="none">No contributor matches that, yet.</li>"#.to_owned()
        } else {
            let mut s: String = self
                .hits
                .iter()
                .take(8)
                .enumerate()
                .map(|(k, &i)| ui::result(&self.world, &self.root, i, k == self.active))
                .collect();
            if self.hits.len() > 8 {
                s.push_str(&format!(
                    r#"<li class="none">and {} more, lit up in the world</li>"#,
                    self.hits.len() - 8
                ));
            }
            s
        };
        dom::html(&self.results, &html);
        dom::show(&self.results, true);
        dom::attr(&self.search, "aria-expanded", "true");
    }

    fn close_results(&mut self) {
        dom::show(&self.results, false);
        dom::attr(&self.search, "aria-expanded", "false");
    }

    fn search_key(&mut self, key: &str) {
        match key {
            "ArrowDown" => {
                self.active = (self.active + 1).min(self.hits.len().min(8).saturating_sub(1));
                self.render_results();
            }
            "ArrowUp" => {
                self.active = self.active.saturating_sub(1);
                self.render_results();
            }
            "Enter" => {
                if let Some(&i) = self.hits.get(self.active) {
                    self.close_results();
                    self.director.focus(i);
                    if let Some(h) = self.search.dyn_ref::<HtmlElement>() {
                        let _ = h.blur();
                    }
                }
            }
            "Escape" => {
                self.search.set_value("");
                self.run_search("");
                if let Some(h) = self.search.dyn_ref::<HtmlElement>() {
                    let _ = h.blur();
                }
            }
            _ => {}
        }
    }

    fn act(&mut self, act: &str) -> Result<(), WebError> {
        match act {
            "close" => self.director.unfocus(),
            "flip" => self.director.flip(),
            "unfold" => {
                let on = self.director.mode() != Mode::Unfold;
                self.director.set_unfold(on);
            }
            "prev" => self.director.step(-1),
            "next" => self.director.step(1),
            "more" => {
                self.shown += 120;
                self.render_panel();
            }
            "tab-changes" => {
                self.tab = Tab::Changes;
                self.shown = 60;
                self.filter = None;
                self.narrow = None;
                self.render_panel();
            }
            "tab-acts" => {
                self.tab = Tab::Acts;
                self.shown = 60;
                self.filter = None;
                self.narrow = None;
                self.render_panel();
            }
            chip if chip.starts_with("chip-") => {
                self.filter = chip.strip_prefix("chip-").and_then(|k| k.parse().ok());
                self.shown = 60;
                self.render_panel();
            }
            acts if acts.starts_with("acts-") => {
                let kind = acts
                    .strip_prefix("acts-")
                    .and_then(|k| k.parse::<u8>().ok());
                self.list(Tab::Acts, kind, None);
            }
            row if row.starts_with("row-") => {
                if let Some(k) = row.strip_prefix("row-").and_then(|k| k.parse::<u8>().ok()) {
                    let (tab, filter) = self.row_of(k);
                    self.list(tab, Some(filter), None);
                }
            }
            cell if cell.starts_with("cell-") => {
                let mut parts = cell.trim_start_matches("cell-").splitn(2, '-');
                let k = parts.next().and_then(|k| k.parse::<u8>().ok());
                let m = parts.next().and_then(|m| m.parse::<i64>().ok());
                if let (Some(k), Some(m)) = (k, m) {
                    let (tab, filter) = self.row_of(k);
                    let narrow = Narrow::Month(m);
                    if self.narrow.as_ref() == Some(&narrow) && self.filter == Some(filter) {
                        self.list(tab, None, None);
                    } else {
                        self.list(tab, Some(filter), Some(narrow));
                    }
                }
            }
            place if place.starts_with("place-") => {
                // the place's summit rises with its changes listed
                let p = place.trim_start_matches("place-").to_owned();
                self.narrow_to(Narrow::Place(p));
                if self.narrow.is_some() && self.director.mode() == Mode::Focus {
                    self.director.set_unfold(true);
                }
            }
            only if only.starts_with("only-") => {
                let p = only.trim_start_matches("only-").to_owned();
                self.narrow_to(Narrow::Place(p));
            }
            release if release.starts_with("release-") => {
                if let Some(r) = release
                    .strip_prefix("release-")
                    .and_then(|r| r.parse().ok())
                {
                    self.narrow_to(Narrow::Release(r));
                }
            }
            "narrow-clear" => self.list(self.tab, self.filter, None),
            "save" => self.save()?,
            "home" => {
                self.director.unfocus();
                self.clear_lit();
            }
            "list" => {
                let html = dom::document()?
                    .document_element()
                    .ok_or(WebError::Missing("html"))?;
                let on = !html.class_list().contains("listing");
                dom::class(&html, "listing", on);
                for b in dom::query_all("[data-act=list]") {
                    dom::attr(&b, "aria-pressed", if on { "true" } else { "false" });
                }
            }
            "replay" => {
                self.clear_lit();
                self.queue
                    .borrow_mut()
                    .push_back(Ev::Layout(Layout::Galaxy));
                self.director.replay_intro();
                self.alive = 0.0;
            }
            "spin" => self.director.orbit(0.9, 0.0),
            "zoom" => match self.director.mode() {
                Mode::Galaxy => {
                    let dy = if self.zoomed { 260.0 } else { -260.0 };
                    self.director.wheel(dy);
                    self.director.wheel(dy);
                    self.zoomed = !self.zoomed;
                }
                Mode::Unfold => self.director.wheel(-240.0),
                Mode::Focus => self.director.set_unfold(true),
            },
            "random" => {
                let n = self.world.cards.len();
                if n > 0 {
                    let i = (js_sys::Math::random() * n as f64) as usize % n;
                    self.director.focus(i);
                }
            }
            "ripple" => {
                let r = self.renderer.galaxy_radius * 0.6;
                let a = js_sys::Math::random() as f32 * std::f32::consts::TAU;
                self.director
                    .ripple(Vec3::new(r * a.cos(), 0.0, r * a.sin()) * 0.5);
            }
            "sun" => self.director.sweep_sun(),
            "search" => {
                let _ = self.search.focus();
            }
            "tour-land" => self.tour(true),
            "tour-releases" => self.tour(false),
            "lit-clear" => self.clear_lit(),
            lit if lit.starts_with("lit-") => self.light(lit),
            "share" => self.open_sheet()?,
            "sheet-close" => self.close_sheet(),
            "copy-card" => crate::share::copy_link(&self.toast, "Link to this card copied"),
            label if label.starts_with("label|") => self.label(label),
            _ => {}
        }
        Ok(())
    }

    /// The list's tab and chip for a row of the wall: an area's changes, or
    /// a kind of the rest.
    fn row_of(&self, k: u8) -> (Tab, u8) {
        let areas = u8::try_from(self.world.site.areas.len()).unwrap_or(u8::MAX);
        if k < areas {
            (Tab::Changes, k)
        } else {
            (Tab::Acts, k - areas)
        }
    }

    /// Shows the list on a tab, with a chip and a narrowing.
    fn list(&mut self, tab: Tab, filter: Option<u8>, narrow: Option<Narrow>) {
        let Some(c) = self
            .director
            .focused()
            .and_then(|i| self.world.cards.get(i))
        else {
            return;
        };
        let has = match tab {
            Tab::Changes => c.commits > 0,
            Tab::Acts => c.reviews + c.issues + c.discussions > 0,
        };
        if !has {
            return;
        }
        self.tab = tab;
        self.filter = filter;
        self.narrow = narrow;
        self.shown = 60;
        self.render_panel();
        self.scroll_to_list();
    }

    /// Narrows the list, or widens it again when it already was.
    fn narrow_to(&mut self, narrow: Narrow) {
        if self.narrow.as_ref() == Some(&narrow) {
            self.list(self.tab, self.filter, None);
            return;
        }
        let tab = match narrow {
            Narrow::Place(_) => Tab::Changes,
            Narrow::Month(_) | Narrow::Release(_) => self.tab,
        };
        self.list(tab, None, Some(narrow));
    }

    /// A summit was pressed: the changes made where it stands, whether it
    /// is named after a place in the code or (for someone with no places)
    /// after an area of work.
    fn summit(&mut self, name: &str) {
        let w = Rc::clone(&self.world);
        let Some(c) = self.director.focused().and_then(|i| w.cards.get(i)) else {
            return;
        };
        if c.places.iter().any(|(p, _)| p == name) {
            self.narrow_to(Narrow::Place(name.to_owned()));
        } else if let Some(a) = w.site.areas.iter().position(|f| f.key == name) {
            self.list(Tab::Changes, u8::try_from(a).ok(), None);
        }
    }

    fn scroll_to_list(&self) {
        if let Some(tabs) = self.panel.query_selector(".tabs").ok().flatten() {
            let top = tabs
                .dyn_ref::<HtmlElement>()
                .map_or(0, HtmlElement::offset_top);
            self.panel.set_scroll_top(top - 16);
        }
    }

    /// Lights up who `key` names (the rest dim), or puts the light out when
    /// it is already on.
    fn light(&mut self, key: &str) {
        if self.lit.as_ref().is_some_and(|l| l.0 == key) {
            self.clear_lit();
            return;
        }
        let w = Rc::clone(&self.world);
        let focused = self.director.focused().and_then(|i| w.cards.get(i));
        let by =
            |f: &dyn Fn(&cards_model::Card) -> bool| w.cards.iter().map(f).collect::<Vec<bool>>();
        let (words, keep) = match key {
            "lit-commits" => ("Landed a change".to_owned(), by(&|c| c.commits > 0)),
            "lit-reviews" => ("Reviewed a pull request".to_owned(), by(&|c| c.reviews > 0)),
            "lit-issues" => ("Filed an issue".to_owned(), by(&|c| c.issues > 0)),
            "lit-discussions" => (
                "Answered or asked in a discussion".to_owned(),
                by(&|c| c.discussions > 0),
            ),
            "lit-role" => {
                let Some(c) = focused else { return };
                let g = group_of(&w, c.role);
                (
                    ui::role_of(&w, c).to_owned(),
                    by(&|x| group_of(&w, x.role) == g),
                )
            }
            "lit-year" => {
                let Some(c) = focused else { return };
                let y = ui::year(c.since);
                (format!("Arrived in {y}"), by(&|x| ui::year(x.since) == y))
            }
            k if k.starts_with("lit-year-") => {
                let Some(y) = k
                    .strip_prefix("lit-year-")
                    .and_then(|y| y.parse::<i64>().ok())
                else {
                    return;
                };
                (format!("Arrived in {y}"), by(&|x| ui::year(x.since) == y))
            }
            k if k.starts_with("lit-group-") => {
                let Some(g) = k
                    .strip_prefix("lit-group-")
                    .and_then(|g| g.parse::<u8>().ok())
                else {
                    return;
                };
                let name = w
                    .cards
                    .iter()
                    .find(|c| group_of(&w, c.role) == g)
                    .map(|c| ui::role_of(&w, c).to_owned())
                    .unwrap_or_default();
                (name, by(&|x| group_of(&w, x.role) == g))
            }
            _ => return,
        };
        if self.director.focused().is_some() {
            self.director.unfocus();
        }
        self.search.set_value("");
        self.hits.clear();
        self.close_results();
        self.director.set_matches(Some(keep.clone()));
        self.filter_roster(Some(&keep));
        self.lit = Some((key.to_owned(), words, keep));
        self.show_lit();
    }

    fn clear_lit(&mut self) {
        if self.lit.take().is_none() {
            return;
        }
        self.director.set_matches(None);
        self.filter_roster(None);
        self.show_lit();
    }

    /// The pill that says who is lit, and the pressed state of whatever lit them.
    fn show_lit(&self) {
        let key = self.lit.as_ref().map(|l| l.0.as_str());
        for b in dom::query_all("[data-act^=lit-]") {
            let on = b.get_attribute("data-act").as_deref() == key && key.is_some();
            if b.get_attribute("data-act").as_deref() != Some("lit-clear") {
                dom::attr(&b, "aria-pressed", if on { "true" } else { "false" });
            }
        }
        match &self.lit {
            Some((_, words, keep)) => {
                let n = keep.iter().filter(|k| **k).count();
                dom::html(
                    &self.lit_el,
                    &format!(
                        r#"<span class="dot" aria-hidden="true"></span><span class="w">{}</span><b>{}</b><button type="button" data-act="lit-clear" aria-label="Show everyone">Show everyone</button>"#,
                        esc(words),
                        ui::plural(u32::try_from(n).unwrap_or(u32::MAX), "person")
                    ),
                );
                dom::show(&self.lit_el, true);
            }
            None => dom::show(&self.lit_el, false),
        }
    }

    /// A word in the world was pressed: a year, a title, a summit, a release.
    fn label(&mut self, label: &str) {
        let mut parts = label.splitn(3, '|');
        let (_, kind, text) = (parts.next(), parts.next(), parts.next().unwrap_or(""));
        match kind {
            Some("year") => self.light(&format!("lit-year-{text}")),
            Some("group") => {
                let g = self
                    .world
                    .cards
                    .iter()
                    .find(|c| ui::role_of(&self.world, c) == text)
                    .map(|c| group_of(&self.world, c.role));
                if let Some(g) = g {
                    self.light(&format!("lit-group-{g}"));
                }
            }
            Some("summit") => self.summit(text),
            Some("release") => {
                let tag = text.split(" → ").next().unwrap_or(text);
                if let Some(r) = self.world.releases.iter().position(|r| r.tag == tag) {
                    self.narrow_to(Narrow::Release(u16::try_from(r).unwrap_or(u16::MAX)));
                }
            }
            _ => {}
        }
    }

    /// Opens a card worth seeing: one with a full land, unfolded, or one in
    /// many releases, turned over.
    fn tour(&mut self, land: bool) {
        let mut pick: Vec<(u32, usize)> = self
            .world
            .cards
            .iter()
            .enumerate()
            .filter(|(_, c)| {
                if land {
                    c.places.len() >= 4
                } else {
                    c.releases.len() >= 20
                }
            })
            .map(|(i, c)| {
                (
                    if land {
                        c.commits
                    } else {
                        c.releases.len() as u32
                    },
                    i,
                )
            })
            .collect();
        pick.sort_by_key(|p| std::cmp::Reverse(p.0));
        pick.truncate(24);
        if pick.is_empty() {
            return;
        }
        let k = (js_sys::Math::random() * pick.len() as f64) as usize % pick.len();
        let i = pick[k].1;
        self.clear_lit();
        self.director.focus(i);
        if land {
            self.director.set_unfold(true);
        } else {
            self.director.flip();
        }
    }

    /// The cursor over the world says what a press would do.
    fn cursor_at(&self, at: Vec2) {
        let c = match self.director.mode() {
            Mode::Galaxy => {
                if self.director.hovered().is_some() {
                    "pointer"
                } else {
                    "crosshair"
                }
            }
            Mode::Focus => {
                if self.director.hovered_spot().is_some() {
                    "pointer"
                } else if self.director.on_hero(at) {
                    "grab"
                } else {
                    "zoom-out"
                }
            }
            Mode::Unfold => "grab",
        };
        dom::style(&self.canvas, "cursor", c);
    }

    /// A part of the card in focus was pressed.
    fn on_spot(&mut self, k: usize) -> Result<(), WebError> {
        let Some(i) = self.director.focused() else {
            return Ok(());
        };
        let Some(part) = self
            .hero
            .as_ref()
            .filter(|t| t.card == i)
            .and_then(|t| t.spots.get(k))
            .map(|s| s.1.what.clone())
        else {
            return Ok(());
        };
        let w = Rc::clone(&self.world);
        let Some(c) = w.cards.get(i) else {
            return Ok(());
        };
        let gh = &w.site.github;
        let profile = format!("https://github.com/{}", dom::enc(&c.login));
        match part {
            Part::Project | Part::Home => open(gh),
            Part::Eyebrow => self.act("list")?,
            Part::Picture | Part::Name | Part::Handle => {
                if c.github {
                    open(&profile);
                } else {
                    crate::share::say(&self.toast, "No GitHub account to open");
                }
            }
            Part::Number | Part::Hallmark => {
                crate::share::copy_link(&self.toast, "Link to this card copied");
            }
            Part::Title => self.light("lit-role"),
            Part::Figure("Since") => self.light("lit-year"),
            Part::Figure("Releases") => self.director.flip(),
            Part::Figure("Commits") => self.list(Tab::Changes, None, None),
            Part::Figure("Reviews") => self.list(Tab::Acts, Some(0), None),
            Part::Figure("Issues") => self.list(Tab::Acts, Some(1), None),
            Part::Figure(_) => self.list(Tab::Acts, Some(2), None),
            Part::Summit(p, _) | Part::Place(p) => {
                self.narrow = None;
                self.summit(&p);
                self.director.set_unfold(true);
            }
            Part::Shaped | Part::Releases => self.director.set_unfold(true),
            Part::Release(r) => {
                if c.releases.contains(&r) {
                    self.narrow = None;
                    self.narrow_to(Narrow::Release(r));
                } else if let Some(rel) = w.releases.get(usize::from(r)) {
                    open(&format!("{gh}/releases/tag/{}", dom::enc(&rel.tag)));
                }
            }
            Part::LatestHead => {
                let tab = if c.latest.is_empty() {
                    Tab::Acts
                } else {
                    Tab::Changes
                };
                self.list(tab, None, None);
            }
            Part::Latest(k) => match (c.latest.get(k), c.latest_acts.get(k)) {
                (Some(l), _) => match l.pr {
                    Some(pr) => open(&format!("{gh}/pull/{pr}")),
                    None => open(&format!("{gh}/commit/{}", l.hash)),
                },
                (None, Some(a)) => {
                    let path = match a.kind {
                        cards_model::ActKind::Review => "pull",
                        cards_model::ActKind::Issue => "issues",
                        cards_model::ActKind::Discussion | cards_model::ActKind::Answer => {
                            "discussions"
                        }
                    };
                    open(&format!("{gh}/{path}/{}", a.number));
                }
                _ => {}
            },
        }
        Ok(())
    }

    /// The share sheet: the card in focus held up to the light, the link,
    /// the ways to pass it on.
    fn open_sheet(&mut self) -> Result<(), WebError> {
        let Some(i) = self.director.focused() else {
            return Ok(());
        };
        let w = Rc::clone(&self.world);
        let Some(c) = w.cards.get(i) else {
            return Ok(());
        };
        let faces = crate::share::faces(&w, c, &self.atlas_img, self.faces.get(&i), 1400)?;
        for (sel, canvas) in [".face.front", ".face.back"].into_iter().zip(faces) {
            if let Some(host) = self.sheet.query_selector(sel).ok().flatten() {
                if let Some(old) = host.query_selector("canvas").ok().flatten() {
                    old.remove();
                }
                let _ = host.prepend_with_node_1(&canvas);
            }
        }
        let url = format!("{}c/{}/", self.root, dom::enc(c.id.as_str()));
        if let Ok(x) = dom::by_id::<Element>("sheet-x") {
            dom::attr(&x, "href", &ui::post_link(&w, c, &url));
        }
        if let Ok(u) = dom::by_id::<Element>("sheet-url") {
            dom::text(&u, &url);
        }
        if let Ok(t) = dom::by_id::<Element>("sheet-title") {
            dom::text(&t, &format!("Share No. {:04} · {}", c.no, c.name));
        }
        dom::style(&self.sheet, "--role", &ui::color_of(&w, c.role));
        dom::class(&self.holo, "flipped", self.director.showing_back());
        dom::show(&self.sheet, true);
        dom::show(&self.tip, false);
        if let Some(h) = self.holo.dyn_ref::<HtmlElement>() {
            let _ = h.focus();
        }
        Ok(())
    }

    fn close_sheet(&mut self) {
        dom::show(&self.sheet, false);
    }

    /// Counts the front page's figures up from nothing as the world opens.
    fn count_up(&mut self, dt: f32) {
        if self.alive > 3.0 {
            return;
        }
        self.alive += dt;
        let t = ((self.alive - 0.5) / 1.8).clamp(0.0, 1.0);
        let k = 1.0 - (1.0 - t).powi(3);
        for (el, n) in &self.counts {
            let v = (*n as f32 * k).round() as u32;
            dom::text(el, &ui::thousands(v));
        }
    }

    fn on_action(&mut self, a: Action) -> Result<(), WebError> {
        match a {
            Action::Focused(i) => {
                self.tab = if self.world.cards.get(i).is_some_and(|c| c.commits > 0) {
                    Tab::Changes
                } else {
                    Tab::Acts
                };
                self.shown = 60;
                self.filter = None;
                self.narrow = None;
                self.paint_hero(i)?;
                self.strata_for(i);
                self.ring_for(i);
                self.fetch_detail(i);
                self.fetch_face(i);
                dom::show(&self.panel, true);
                self.render_panel();
                dom::class(
                    &dom::document()?
                        .document_element()
                        .ok_or(WebError::Missing("html"))?,
                    "focused",
                    true,
                );
                self.update_stage();
                self.push_location(Some(i));
                self.hint_for(Mode::Focus);
                dom::show(&self.tip, false);
            }
            Action::Unfocused => {
                dom::show(&self.panel, false);
                self.close_sheet();
                dom::class(
                    &dom::document()?
                        .document_element()
                        .ok_or(WebError::Missing("html"))?,
                    "focused",
                    false,
                );
                self.update_stage();
                self.push_location(None);
                self.hint_for(Mode::Galaxy);
            }
            Action::Flipped { .. } | Action::Unfolded(_) => {
                self.render_panel();
                self.hint_for(self.director.mode());
            }
            Action::Hovered(h) => match h.and_then(|i| self.world.cards.get(i).map(|c| (i, c))) {
                Some((_, c)) => {
                    let html = format!(
                        r#"<b>{}</b><span>No. {:04} · {}</span>"#,
                        esc(&c.name),
                        c.no,
                        esc(ui::role_of(&self.world, c))
                    );
                    dom::html(&self.tip, &html);
                    dom::style(&self.tip, "--role", &ui::color_of(&self.world, c.role));
                    dom::style(
                        &self.tip,
                        "transform",
                        &format!(
                            "translate3d({}px,{}px,0)",
                            self.pointer.x + 16.0,
                            self.pointer.y + 18.0
                        ),
                    );
                    dom::show(&self.tip, true);
                    dom::style(&self.canvas, "cursor", "pointer");
                }
                None => {
                    dom::show(&self.tip, false);
                    dom::style(&self.canvas, "cursor", "");
                }
            },
            Action::SpotHovered(s) => {
                let tip = s.and_then(|k| {
                    let i = self.director.focused()?;
                    let part = &self
                        .hero
                        .as_ref()
                        .filter(|t| t.card == i)?
                        .spots
                        .get(k)?
                        .1
                        .what;
                    let c = self.world.cards.get(i)?;
                    let d = self.details.get(&i).map(|d| d.as_ref());
                    Some((ui::spot_tip(&self.world, c, d, part), c.role))
                });
                match tip {
                    Some(((title, what), role)) => {
                        dom::html(
                            &self.tip,
                            &format!("<b>{}</b><span>{}</span>", esc(&title), esc(&what)),
                        );
                        dom::style(&self.tip, "--role", &ui::color_of(&self.world, role));
                        dom::style(
                            &self.tip,
                            "transform",
                            &format!(
                                "translate3d({}px,{}px,0)",
                                self.pointer.x + 16.0,
                                self.pointer.y + 18.0
                            ),
                        );
                        dom::show(&self.tip, true);
                        dom::style(&self.canvas, "cursor", "pointer");
                    }
                    None => {
                        dom::show(&self.tip, false);
                        dom::style(&self.canvas, "cursor", "grab");
                    }
                }
            }
            Action::Spot(k) => {
                dom::show(&self.tip, false);
                self.on_spot(k)?;
            }
        }
        Ok(())
    }

    fn hint_for(&self, mode: Mode) {
        dom::html(&self.hint, &ui::hint(mode, self.touch));
    }

    fn hero_width(&self) -> u32 {
        let want = (self.css.0.min(self.css.1 * 1.6) * 0.75 * self.renderer.dpr) as u32;
        let cap = (self.renderer.gl.caps.max_texture as u32).min(2048);
        want.clamp(1024, cap.max(1024)) / 16 * 16
    }

    fn paint_hero(&mut self, i: usize) -> Result<(), WebError> {
        let width = self.hero_width();
        let big = self.faces.get(&i);
        let tex = HeroTextures::paint(
            &self.renderer.gl,
            &self.world,
            i,
            width,
            &self.atlas_img,
            big,
        )?;
        // every part of it answers to the pointer
        self.director
            .set_hero_spots(tex.spots.iter().map(|(back, s)| (*back, s.rect)).collect());
        if let Some(old) = self.hero.replace(tex) {
            old.delete(&self.renderer.gl.gl);
        }
        // summits and the release ring, labelled once the land is up
        let mut marks = Vec::new();
        if let Some(t) = &self.hero {
            for (k, p) in t
                .land
                .peaks
                .iter()
                .filter(|p| p.name.is_some())
                .take(6)
                .enumerate()
            {
                let Some(name) = &p.name else { continue };
                let (x, y, z) = crate::render::summit_local(t, p, 1.0);
                let note = format!(
                    "{} {}",
                    ui::thousands(p.n),
                    if p.n == 1 { "change" } else { "changes" }
                );
                marks.push((
                    Vec3::new(x, y, z + crate::render::beam_height(k)),
                    name.clone(),
                    note,
                    LabelKind::Summit,
                ));
            }
        }
        if let Some(c) = self.world.cards.get(i) {
            let n = self.world.releases.len().max(1) as f32;
            let rels = &self.world.releases;
            let at = |ix: u16| {
                let a = std::f32::consts::FRAC_PI_2 - f32::from(ix) / n * std::f32::consts::TAU;
                let r = crate::render::RING_RADIUS + 0.05;
                Vec3::new(
                    r * a.cos(),
                    r * a.sin(),
                    crate::render::land_base(1.0) + 0.02,
                )
            };
            match (c.releases.first(), c.releases.last()) {
                (Some(&first), Some(&last))
                    if first != last && f32::from(last - first) < n * 0.9 =>
                {
                    if let (Some(a), Some(b)) =
                        (rels.get(usize::from(first)), rels.get(usize::from(last)))
                    {
                        marks.push((
                            at(first),
                            a.tag.clone(),
                            "first release".to_owned(),
                            LabelKind::Release,
                        ));
                        marks.push((
                            at(last),
                            b.tag.clone(),
                            "latest".to_owned(),
                            LabelKind::Release,
                        ));
                    }
                }
                (Some(&first), Some(&last)) => {
                    if let (Some(a), Some(b)) =
                        (rels.get(usize::from(first)), rels.get(usize::from(last)))
                    {
                        let text = if first == last {
                            a.tag.clone()
                        } else {
                            format!("{} → {}", a.tag, b.tag)
                        };
                        marks.push((
                            at(first),
                            text,
                            format!("{} of {} releases", c.releases.len(), rels.len()),
                            LabelKind::Release,
                        ));
                    }
                }
                _ => {}
            }
        }
        self.director.set_hero_marks(marks);
        Ok(())
    }

    fn strata_for(&mut self, i: usize) {
        let Some(c) = self.world.cards.get(i) else {
            return;
        };
        let total: u32 = c.areas.iter().map(|a| a.1).sum::<u32>().max(1);
        let mut acc = 0.0;
        self.strata = c
            .areas
            .iter()
            .take(8)
            .filter_map(|&(a, n)| {
                let f = self.world.site.areas.get(usize::from(a))?;
                acc += n as f32 / total as f32;
                Some([
                    f32::from(f.color[0]) / 255.0,
                    f32::from(f.color[1]) / 255.0,
                    f32::from(f.color[2]) / 255.0,
                    acc.min(1.0),
                ])
            })
            .collect();
        if self.strata.is_empty() {
            self.strata.push([0.52, 0.66, 1.0, 1.0]);
        }
    }

    fn ring_for(&mut self, i: usize) {
        let n = self.world.releases.len();
        let mut per = vec![0u32; n];
        match self.details.get(&i) {
            Some(d) => {
                for l in &d.lines {
                    if let Shipped::In(r) = l.shipped
                        && let Some(k) = per.get_mut(usize::from(r))
                    {
                        *k += 1;
                    }
                }
            }
            None => {
                if let Some(c) = self.world.cards.get(i) {
                    for &r in &c.releases {
                        if let Some(k) = per.get_mut(usize::from(r)) {
                            *k = 1;
                        }
                    }
                }
            }
        }
        self.renderer.set_ring(&self.world, i, &per);
    }

    fn fetch_detail(&mut self, i: usize) {
        if self.details.contains_key(&i) || !self.asked.insert(i) {
            return;
        }
        let Some(c) = self.world.cards.get(i) else {
            return;
        };
        let url = format!(
            "{}data/c/{}.bin?v={}",
            self.root,
            dom::enc(c.id.as_str()),
            self.world.totals.built
        );
        let queue = self.queue.clone();
        wasm_bindgen_futures::spawn_local(async move {
            match crate::net::bytes(&url)
                .await
                .and_then(|b| Detail::decode(&b).map_err(Into::into))
            {
                Ok(d) => queue.borrow_mut().push_back(Ev::Detail(i, Box::new(d))),
                Err(e) => e.log(),
            }
        });
    }

    fn fetch_face(&mut self, i: usize) {
        if self.faces.contains_key(&i) {
            return;
        }
        let Some(a) = self.world.cards.get(i).and_then(|c| c.avatar.as_ref()) else {
            return;
        };
        let url = format!("{}avatars/{}", self.root, a.file);
        let queue = self.queue.clone();
        wasm_bindgen_futures::spawn_local(async move {
            match crate::net::image(&url).await {
                Ok(im) => queue.borrow_mut().push_back(Ev::Face(i, im)),
                Err(e) => e.log(),
            }
        });
    }

    pub fn render_panel(&mut self) {
        let Some(i) = self.director.focused() else {
            return;
        };
        let view = ui::PanelView {
            back: self.director.showing_back(),
            unfolded: self.director.mode() == Mode::Unfold,
            detail: self.details.get(&i).map(|d| d.as_ref()),
            shown: self.shown,
            tab: self.tab,
            filter: self.filter,
            narrow: self.narrow.as_ref(),
        };
        let scroll = self.panel.scroll_top();
        let html = ui::panel(&self.world, &self.root, i, &view);
        dom::html(&self.panel, &html);
        self.panel.set_scroll_top(scroll);
        if let Some(c) = self.world.cards.get(i) {
            dom::style(&self.panel, "--role", &ui::color_of(&self.world, c.role));
        }
    }

    fn push_location(&mut self, card: Option<usize>) {
        let Ok(w) = dom::window() else { return };
        let Ok(history) = w.history() else { return };
        let (url, title) = match card.and_then(|i| self.world.cards.get(i)) {
            Some(c) => (
                format!("{}c/{}/", self.root, dom::enc(c.id.as_str())),
                format!(
                    "{} · {} contributor No. {:04}",
                    c.name, self.world.site.name, c.no
                ),
            ),
            None => (self.root.clone(), self.title.clone()),
        };
        let here = w.location().href().unwrap_or_default();
        if here != url {
            let _ = history.push_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(&url));
        }
        if let Ok(d) = dom::document() {
            d.set_title(&title);
        }
    }

    /// After the browser's Back or Forward: show what the address names.
    fn follow_location(&mut self) {
        let Ok(href) = dom::window().and_then(|w| w.location().href().map_err(Into::into)) else {
            return;
        };
        let rest = href.strip_prefix(&self.root).unwrap_or("");
        let id = rest
            .strip_prefix("c/")
            .and_then(|r| r.split('/').next())
            .map(|s| {
                js_sys::decode_uri_component(s)
                    .ok()
                    .and_then(|v| v.as_string())
                    .unwrap_or_default()
            });
        match id.and_then(|id| self.world.cards.iter().position(|c| c.id.as_str() == id)) {
            Some(i) if self.director.focused() != Some(i) => self.director.focus(i),
            Some(_) => {}
            None => self.director.unfocus(),
        }
    }

    fn save(&mut self) -> Result<(), WebError> {
        let Some(i) = self.director.focused() else {
            return Ok(());
        };
        let Some(c) = self.world.cards.get(i) else {
            return Ok(());
        };
        crate::share::save_card(&self.world, c, &self.atlas_img, self.faces.get(&i))
    }
}

/// Opens a page of somewhere else in a new tab.
fn open(url: &str) {
    if let Ok(w) = dom::window() {
        let _ = w.open_with_url_and_target_and_features(url, "_blank", "noopener");
    }
}
