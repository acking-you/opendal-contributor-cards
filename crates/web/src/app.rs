//! The running world: data, the director, the renderer and the page, tied
//! together by one frame loop. Event listeners only queue what happened; the
//! frame drains the queue, so no handler ever re-enters the app.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;

use cards_model::{Detail, Role, Shipped, World};
use cards_scene::{Action, CardInfo, Director, LabelKind, Layout, Mode, PointerKind, Stage};
use glam::{Vec2, Vec3};
use wasm_bindgen::JsCast;
use web_sys::{Element, HtmlCanvasElement, HtmlElement, HtmlImageElement, HtmlInputElement};

use crate::dom::{self, esc};
use crate::error::WebError;
use crate::render::{CardStatic, Renderer};
use crate::textures::{Atlases, HeroTextures, NearCache};
use crate::ui::{self, Labels, Tab};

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

        if !self.atlases.lands_done(&self.world) {
            self.atlases
                .grow_lands(&self.renderer.gl.gl, &self.world, 4.0)?;
        }
        self.adapt(dt);

        let frame = self.director.update(dt);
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
                if self.director.hovered().is_some() {
                    dom::style(
                        &self.tip,
                        "transform",
                        &format!("translate3d({}px,{}px,0)", at.x + 16.0, at.y + 18.0),
                    );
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
        let mode = self.director.mode();
        match key {
            "Escape" => match mode {
                Mode::Unfold => self.director.set_unfold(false),
                Mode::Focus => self.director.unfocus(),
                Mode::Galaxy => self.close_results(),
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
                self.render_panel();
            }
            "tab-acts" => {
                self.tab = Tab::Acts;
                self.shown = 60;
                self.filter = None;
                self.render_panel();
            }
            chip if chip.starts_with("chip-") => {
                self.filter = chip.strip_prefix("chip-").and_then(|k| k.parse().ok());
                self.shown = 60;
                self.render_panel();
            }
            "save" => self.save()?,
            "home" => {
                self.director.unfocus();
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
            _ => {}
        }
        Ok(())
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
        }
        Ok(())
    }

    fn hint_for(&self, mode: Mode) {
        let s = match (mode, self.touch) {
            (Mode::Galaxy, false) => "Drag to orbit · Scroll to zoom · Click a card · / to search",
            (Mode::Galaxy, true) => "Drag to orbit · Pinch to zoom · Tap a card",
            (Mode::Focus, false) => {
                "Click or drag to turn it · Scroll in to unfold its land · Esc to go back"
            }
            (Mode::Focus, true) => {
                "Tap or swipe to turn it · Spread two fingers to unfold its land"
            }
            (Mode::Unfold, false) => {
                "Drag to walk around · Scroll to come closer · Esc to fold it up"
            }
            (Mode::Unfold, true) => "Drag to walk around · Pinch to come closer",
        };
        dom::text(&self.hint, s);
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
        };
        let html = ui::panel(&self.world, &self.root, i, &view);
        dom::html(&self.panel, &html);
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
