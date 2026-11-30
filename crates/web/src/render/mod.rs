//! Draws a [`Frame`]: the sky and its floor, the crowd of cards in one
//! instanced call, the card in focus, its risen land and release ring, the
//! stars; into a multisampled HDR target, then bloom, tone mapping and a
//! little lens character on the way to the screen.

pub mod mesh;
pub mod shaders;

use cards_gl::{Attr, Buffer, Context as GL, Gl, Mesh, Msaa, Program, Target, f32_bytes};
use cards_model::World;
use cards_scene::{Frame, Hero, Instance};
use glam::{Mat4, Vec3};
use web_sys::WebGlVertexArrayObject;

use crate::error::WebError;
use crate::textures::{Atlases, HeroTextures, NearCache};

const BLOOM_LEVELS: usize = 6;
/// The most sparks the mouse can have shed at once.
const SPARKS: usize = 260;

struct Programs {
    cards: Program,
    hero: Program,
    terrain: Program,
    ring: Program,
    sky: Program,
    stars: Program,
    dust: Program,
    core: Program,
    halo: Program,
    beam: Program,
    sparks: Program,
    down: Program,
    up: Program,
    composite: Program,
}

fn build(
    gl: &GL,
    defines: &str,
    vs: &str,
    fs: &str,
    label: &'static str,
) -> Result<Program, WebError> {
    let h = shaders::HEADER;
    let c = shaders::COMMON;
    Ok(Program::new(
        gl,
        &format!("{h}{defines}{vs}"),
        &format!("{h}{defines}{c}{fs}"),
        label,
    )?)
}

/// The per-card attributes that do not change: card index, avatar tile,
/// number, the greeked name's width; title colour (sRGB) and weight.
pub struct CardStatic {
    pub meta: [f32; 4],
    pub color: [f32; 4],
}

/// One spark: where, which way, how much of its life is left (1 to 0), how
/// long it lives, and a number of its own.
struct Spark {
    pos: Vec3,
    vel: Vec3,
    life: f32,
    span: f32,
    seed: f32,
}

/// The sparks the mouse sheds as it moves over the galaxy.
struct Sparks {
    vao: WebGlVertexArrayObject,
    buffer: Buffer,
    live: Vec<Spark>,
    /// Where the mouse was last frame, while it was felt.
    last: Option<Vec3>,
    /// Time towards the next spark shed by a still mouse.
    idle: f32,
    rng: u32,
    scratch: Vec<f32>,
}

impl Sparks {
    fn random(&mut self) -> f32 {
        // xorshift: plenty for sparks
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        (x >> 8) as f32 / (1u32 << 24) as f32
    }

    fn shed(&mut self, at: Vec3, push: Vec3) {
        if self.live.len() >= SPARKS {
            self.live.remove(0);
        }
        let (a, b, c, d) = (self.random(), self.random(), self.random(), self.random());
        let seed = self.random();
        let angle = a * std::f32::consts::TAU;
        let out = Vec3::new(angle.cos(), 0.0, angle.sin()) * (0.4 + 1.4 * b);
        self.live.push(Spark {
            pos: at + Vec3::new(0.0, 0.2 + 0.4 * c, 0.0),
            vel: out + Vec3::Y * (0.5 + 1.6 * c) + push * 0.35,
            life: 1.0,
            span: 0.8 + 1.1 * d,
            seed,
        });
    }

    /// Ages the sparks by `dt` and sheds new ones along the mouse's path.
    fn update(&mut self, dt: f32, cursor: [f32; 4]) {
        for s in &mut self.live {
            s.life -= dt / s.span;
            s.pos += s.vel * dt;
            s.vel *= (-1.5 * dt).exp();
            s.vel.y -= 0.35 * dt;
        }
        self.live.retain(|s| s.life > 0.0);
        let at = Vec3::new(cursor[0], cursor[1], cursor[2]);
        if cursor[3] < 0.5 || dt <= 0.0 {
            self.last = None;
            return;
        }
        if let Some(last) = self.last {
            let moved = at - last;
            let n = ((moved.length() / 0.3) as usize).min(14);
            let push = moved / dt.max(1e-3);
            for k in 0..n {
                let t = (k as f32 + 0.5) / n as f32;
                self.shed(last.lerp(at, t), push.clamp_length_max(8.0));
            }
        }
        // a still mouse smoulders
        self.idle += dt;
        if self.idle > 0.09 {
            self.idle = 0.0;
            self.shed(at, Vec3::ZERO);
        }
        self.last = Some(at);
    }
}

pub struct Renderer {
    pub gl: Gl,
    programs: Programs,
    card_mesh: Mesh,
    hero_mesh: Mesh,
    terrain_mesh: Mesh,
    bar_mesh: Mesh,
    stars_vao: WebGlVertexArrayObject,
    stars_count: i32,
    dust_vao: WebGlVertexArrayObject,
    dust_count: i32,
    /// The galaxy's radius, for its dust.
    pub galaxy_radius: f32,
    empty_vao: WebGlVertexArrayObject,
    instances: Buffer,
    lods: Buffer,
    bars: Buffer,
    bar_count: i32,
    statics: Vec<CardStatic>,
    targets: Option<Targets>,
    sparks: Sparks,
    /// The drawing buffer in device pixels.
    pub size: (i32, i32),
    /// The share of the drawing buffer rendered (dynamic resolution).
    pub scale: f32,
    hdr: bool,
    scratch: Vec<f32>,
    lod_scratch: Vec<f32>,
    pub dpr: f32,
}

struct Targets {
    msaa: Option<Msaa>,
    scene: Target,
    bloom: Vec<Target>,
    size: (i32, i32),
}

impl Targets {
    fn delete(self, gl: &GL) {
        if let Some(m) = self.msaa {
            m.delete(gl);
        }
        self.scene.delete(gl);
        for b in self.bloom {
            b.delete(gl);
        }
    }
}

impl Renderer {
    pub fn new(gl: Gl, statics: Vec<CardStatic>) -> Result<Self, WebError> {
        let g = &gl.gl;
        let programs = Programs {
            cards: build(g, "", shaders::CARD_VS, shaders::CARD_FS, "cards")?,
            hero: build(
                g,
                "#define HERO 1\n",
                shaders::CARD_VS,
                shaders::CARD_FS,
                "hero",
            )?,
            terrain: build(g, "", shaders::TERRAIN_VS, shaders::TERRAIN_FS, "terrain")?,
            ring: build(g, "", shaders::RING_VS, shaders::RING_FS, "ring")?,
            sky: build(g, "", shaders::FULLSCREEN_VS, shaders::SKY_FS, "sky")?,
            stars: build(g, "", shaders::STARS_VS, shaders::STARS_FS, "stars")?,
            dust: build(g, "", shaders::DUST_VS, shaders::DUST_FS, "dust")?,
            core: build(g, "", shaders::CORE_VS, shaders::CORE_FS, "core")?,
            halo: build(g, "", shaders::HALO_VS, shaders::HALO_FS, "halo")?,
            beam: build(g, "", shaders::BEAM_VS, shaders::BEAM_FS, "beam")?,
            sparks: build(g, "", shaders::SPARK_VS, shaders::SPARK_FS, "sparks")?,
            down: build(
                g,
                "",
                shaders::FULLSCREEN_VS,
                shaders::DOWN_FS,
                "bloom down",
            )?,
            up: build(g, "", shaders::FULLSCREEN_VS, shaders::UP_FS, "bloom up")?,
            composite: build(
                g,
                "",
                shaders::FULLSCREEN_VS,
                shaders::COMPOSITE_FS,
                "composite",
            )?,
        };
        let s = (mesh::CARD_STRIDE * 4) as i32;
        let card_attrs = [
            Attr {
                location: 0,
                size: 3,
                offset: 0,
            },
            Attr {
                location: 1,
                size: 3,
                offset: 12,
            },
            Attr {
                location: 2,
                size: 2,
                offset: 24,
            },
            Attr {
                location: 3,
                size: 1,
                offset: 32,
            },
        ];
        let (cv, ci) = mesh::card(5);
        let card_mesh = Mesh::new(g, &cv, s, &card_attrs, &ci)?;
        let (hv, hi) = mesh::card(14);
        let hero_mesh = Mesh::new(g, &hv, s, &card_attrs, &hi)?;

        let n = statics.len();
        let instances = Buffer::new(
            g,
            GL::ARRAY_BUFFER,
            &vec![0u8; n.max(1) * std::mem::size_of::<Instance>()],
            GL::DYNAMIC_DRAW,
        )?;
        card_mesh.instance(
            g,
            &instances,
            48,
            &[
                Attr {
                    location: 4,
                    size: 4,
                    offset: 0,
                },
                Attr {
                    location: 5,
                    size: 4,
                    offset: 16,
                },
                Attr {
                    location: 6,
                    size: 4,
                    offset: 32,
                },
            ],
        );
        let mut flat = Vec::with_capacity(n * 8);
        for c in &statics {
            flat.extend_from_slice(&c.meta);
            flat.extend_from_slice(&c.color);
        }
        let static_buf = Buffer::new(g, GL::ARRAY_BUFFER, f32_bytes(&flat), GL::STATIC_DRAW)?;
        card_mesh.instance(
            g,
            &static_buf,
            32,
            &[
                Attr {
                    location: 7,
                    size: 4,
                    offset: 0,
                },
                Attr {
                    location: 8,
                    size: 4,
                    offset: 16,
                },
            ],
        );
        let lods = Buffer::new(
            g,
            GL::ARRAY_BUFFER,
            &vec![0u8; n.max(1) * 8],
            GL::DYNAMIC_DRAW,
        )?;
        card_mesh.instance(
            g,
            &lods,
            8,
            &[Attr {
                location: 9,
                size: 2,
                offset: 0,
            }],
        );

        let (tv, ti) = mesh::terrain(176, 112);
        let terrain_mesh = Mesh::new(
            g,
            &tv,
            20,
            &[
                Attr {
                    location: 0,
                    size: 3,
                    offset: 0,
                },
                Attr {
                    location: 1,
                    size: 2,
                    offset: 12,
                },
            ],
            &ti,
        )?;
        let (bv, bi) = mesh::bar();
        let bar_mesh = Mesh::new(
            g,
            &bv,
            24,
            &[
                Attr {
                    location: 0,
                    size: 3,
                    offset: 0,
                },
                Attr {
                    location: 1,
                    size: 3,
                    offset: 12,
                },
            ],
            &bi,
        )?;
        let bars = Buffer::new(g, GL::ARRAY_BUFFER, &[0u8; 16], GL::DYNAMIC_DRAW)?;
        bar_mesh.instance(
            g,
            &bars,
            16,
            &[Attr {
                location: 2,
                size: 4,
                offset: 0,
            }],
        );

        let stars = mesh::stars(2600);
        let stars_vao = g
            .create_vertex_array()
            .ok_or(WebError::Missing("a vertex array"))?;
        g.bind_vertex_array(Some(&stars_vao));
        let star_buf = Buffer::new(g, GL::ARRAY_BUFFER, f32_bytes(&stars), GL::STATIC_DRAW)?;
        g.bind_buffer(GL::ARRAY_BUFFER, Some(&star_buf.buffer));
        g.enable_vertex_attrib_array(0);
        g.vertex_attrib_pointer_with_i32(0, 4, GL::FLOAT, false, 24, 0);
        g.enable_vertex_attrib_array(1);
        g.vertex_attrib_pointer_with_i32(1, 2, GL::FLOAT, false, 24, 16);
        g.bind_vertex_array(None);
        let empty_vao = g
            .create_vertex_array()
            .ok_or(WebError::Missing("a vertex array"))?;

        let dust = mesh::dust(if gl.caps.max_texture >= 8192 {
            42_000
        } else {
            24_000
        });
        let dust_vao = g
            .create_vertex_array()
            .ok_or(WebError::Missing("a vertex array"))?;
        g.bind_vertex_array(Some(&dust_vao));
        let dust_buf = Buffer::new(g, GL::ARRAY_BUFFER, f32_bytes(&dust), GL::STATIC_DRAW)?;
        g.bind_buffer(GL::ARRAY_BUFFER, Some(&dust_buf.buffer));
        g.enable_vertex_attrib_array(0);
        g.vertex_attrib_pointer_with_i32(0, 3, GL::FLOAT, false, 20, 0);
        g.enable_vertex_attrib_array(1);
        g.vertex_attrib_pointer_with_i32(1, 2, GL::FLOAT, false, 20, 12);
        g.bind_vertex_array(None);

        let spark_vao = g
            .create_vertex_array()
            .ok_or(WebError::Missing("a vertex array"))?;
        g.bind_vertex_array(Some(&spark_vao));
        let spark_buf = Buffer::new(
            g,
            GL::ARRAY_BUFFER,
            &vec![0u8; SPARKS * 5 * 4],
            GL::DYNAMIC_DRAW,
        )?;
        g.bind_buffer(GL::ARRAY_BUFFER, Some(&spark_buf.buffer));
        g.enable_vertex_attrib_array(0);
        g.vertex_attrib_pointer_with_i32(0, 4, GL::FLOAT, false, 20, 0);
        g.enable_vertex_attrib_array(1);
        g.vertex_attrib_pointer_with_i32(1, 1, GL::FLOAT, false, 20, 16);
        g.bind_vertex_array(None);
        let sparks = Sparks {
            vao: spark_vao,
            buffer: spark_buf,
            live: Vec::with_capacity(SPARKS),
            last: None,
            idle: 0.0,
            rng: 0x9e37_79b9,
            scratch: Vec::with_capacity(SPARKS * 5),
        };

        let hdr = gl.caps.hdr();
        Ok(Self {
            gl,
            programs,
            card_mesh,
            hero_mesh,
            terrain_mesh,
            bar_mesh,
            stars_vao,
            stars_count: (stars.len() / 6) as i32,
            dust_vao,
            dust_count: (dust.len() / 5) as i32,
            galaxy_radius: cards_scene::galaxy_radius(n),
            empty_vao,
            instances,
            lods,
            bars,
            bar_count: 0,
            statics,
            targets: None,
            sparks,
            size: (1, 1),
            scale: 1.0,
            hdr,
            scratch: Vec::new(),
            lod_scratch: Vec::new(),
            dpr: 1.0,
        })
    }

    /// The release ring for the card in focus: one bar per release, tall
    /// where they are credited (by how much they shipped in it), their
    /// first in their colour.
    pub fn set_ring(&mut self, world: &World, card: usize, per_release: &[u32]) {
        let Some(c) = world.cards.get(card) else {
            return;
        };
        let n = world.releases.len();
        let most = per_release.iter().copied().max().unwrap_or(1).max(1) as f32;
        let first = c.releases.first().copied();
        let mut data = Vec::with_capacity(n * 4);
        let mut mine = c.releases.iter().peekable();
        for i in 0..n {
            let ix = u16::try_from(i).unwrap_or(u16::MAX);
            while mine.next_if(|&&r| r < ix).is_some() {}
            let credited = mine.peek().is_some_and(|&&r| r == ix);
            let angle =
                std::f32::consts::FRAC_PI_2 - i as f32 / n.max(1) as f32 * std::f32::consts::TAU;
            let count = per_release.get(i).copied().unwrap_or(0) as f32;
            let (height, kind) = if credited {
                (
                    0.018 + 0.07 * (count.ln_1p() / most.ln_1p()),
                    if Some(ix) == first { 2.0 } else { 1.0 },
                )
            } else {
                (0.005, 0.0)
            };
            data.extend_from_slice(&[angle, height, kind, i as f32]);
        }
        self.bars.write(&self.gl.gl, f32_bytes(&data));
        self.bar_count = n as i32;
    }

    /// Matches the drawing buffer to the canvas's size on screen.
    pub fn resize(&mut self, css_w: f32, css_h: f32, dpr: f32) {
        self.dpr = dpr;
        let w = (css_w * dpr).round().max(1.0) as i32;
        let h = (css_h * dpr).round().max(1.0) as i32;
        self.size = (w, h);
    }

    /// Ages the mouse's sparks and sheds new ones where it went.
    pub fn update_sparks(&mut self, dt: f32, cursor: [f32; 4]) {
        self.sparks.update(dt, cursor);
    }

    fn ensure_targets(&mut self) -> Result<(), WebError> {
        let (w, h) = self.size;
        let s = self.scale;
        let want = (
            ((w as f32) * s).round().max(1.0) as i32,
            ((h as f32) * s).round().max(1.0) as i32,
        );
        if self.targets.as_ref().is_some_and(|t| t.size == want) {
            return Ok(());
        }
        let g = &self.gl.gl;
        if let Some(t) = self.targets.take() {
            t.delete(g);
        }
        let fmt = if self.hdr { GL::RGBA16F } else { GL::RGBA8 };
        let samples = self.gl.caps.max_samples.min(4);
        let msaa = if samples > 1 {
            Msaa::new(g, fmt, want.0, want.1, samples).ok()
        } else {
            None
        };
        let scene = Target::new(g, fmt, want.0, want.1, msaa.is_none())?;
        let mut bloom = Vec::new();
        let (mut bw, mut bh) = (want.0 / 2, want.1 / 2);
        for _ in 0..BLOOM_LEVELS {
            if bw < 4 || bh < 4 {
                break;
            }
            bloom.push(Target::new(g, fmt, bw, bh, false)?);
            bw /= 2;
            bh /= 2;
        }
        self.targets = Some(Targets {
            msaa,
            scene,
            bloom,
            size: want,
        });
        Ok(())
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "one frame's worth of inputs, each used once"
    )]
    pub fn draw(
        &mut self,
        frame: &Frame<'_>,
        world: &World,
        atlases: &Atlases,
        near: &NearCache,
        hero_tex: Option<&HeroTextures>,
        strata: &[[f32; 4]],
        home_distance: f32,
    ) -> Result<(), WebError> {
        self.ensure_targets()?;
        let Some(targets) = self.targets.as_ref() else {
            return Ok(());
        };
        let g = &self.gl.gl;
        let p = &self.programs;
        let cam = &frame.camera;
        let vp = frame.view_proj.to_cols_array();
        let eye = frame.eye.to_array();
        // the key light; over unfolded land the mouse steers it like a sun
        let sun = frame.sun;
        let light = (cam.right() * (-0.38 + 1.1 * sun.x) + cam.up() * (0.56 + 0.55 * sun.y)
            - cam.forward() * 0.74)
            .normalize()
            .to_array();
        let fog = [0.0035, 0.0049, 0.0078];
        let fog_density = 0.85 / (home_distance * 1.7).powi(2);
        let ripples: Vec<f32> = frame.ripples.iter().flatten().copied().collect();
        let ripple_shape = [
            cards_scene::RIPPLE_SPEED,
            cards_scene::RIPPLE_WIDTH,
            cards_scene::RIPPLE_FADE,
        ];

        // the crowd's per-frame attributes
        self.scratch.clear();
        for inst in frame.instances {
            self.scratch.extend_from_slice(&inst.pos);
            self.scratch.push(inst.scale);
            self.scratch.extend_from_slice(&inst.rot);
            self.scratch.extend_from_slice(&inst.state);
        }
        self.instances.write(g, f32_bytes(&self.scratch));
        self.lod_scratch.clear();
        for (slot, alpha) in &near.of_card {
            self.lod_scratch.push(*slot as f32);
            self.lod_scratch.push(*alpha);
        }
        self.lods.write(g, f32_bytes(&self.lod_scratch));

        match &targets.msaa {
            Some(m) => m.bind(g),
            None => targets.scene.bind(g),
        }
        g.clear_color(0.0, 0.0, 0.0, 1.0);
        g.clear_depth(1.0);
        g.clear(GL::COLOR_BUFFER_BIT | GL::DEPTH_BUFFER_BIT);

        // the sky and the floor
        g.disable(GL::DEPTH_TEST);
        g.disable(GL::BLEND);
        p.sky.use_on(g);
        p.sky.mat4(
            g,
            "u_invViewProj",
            &frame.view_proj.inverse().to_cols_array(),
        );
        p.sky.f1(g, "u_floor", frame.floor);
        p.sky.f1(g, "u_time", frame.time);
        p.sky.f1(g, "u_recede", frame.recede);
        p.sky.f4(g, "u_cursor", frame.cursor);
        p.sky.f4v(g, "u_ripples", &ripples);
        p.sky.f3(g, "u_rippleShape", ripple_shape);
        p.sky.f4(g, "u_wish", frame.wish);
        p.sky.f3(g, "u_right", cam.right().to_array());
        p.sky.f3(g, "u_up", cam.up().to_array());
        p.sky.f3(g, "u_fwd", cam.forward().to_array());
        g.bind_vertex_array(Some(&self.empty_vao));
        g.draw_arrays(GL::TRIANGLES, 0, 3);

        // the crowd
        g.enable(GL::DEPTH_TEST);
        g.depth_func(GL::LEQUAL);
        g.depth_mask(true);
        g.enable(GL::CULL_FACE);
        g.cull_face(GL::BACK);
        let common = |prog: &Program| {
            prog.use_on(g);
            prog.mat4(g, "u_viewProj", &vp);
            prog.f3(g, "u_eye", eye);
            prog.f3(g, "u_light", light);
            prog.f1(g, "u_time", frame.time);
            prog.f3(g, "u_fog", fog);
            prog.f1(g, "u_fogDensity", fog_density);
            prog.f1(g, "u_thick", 1.0);
            atlases.avatars.bind(g, 0);
            prog.i1(g, "u_avatars", 0);
            prog.f2(g, "u_avatarGrid", atlases.avatar_grid);
            atlases.digits.bind(g, 1);
            prog.i1(g, "u_digits", 1);
            atlases.releases.bind(g, 2);
            prog.i1(g, "u_releases", 2);
            prog.f1(g, "u_releaseCount", world.releases.len() as f32);
        };
        common(&p.cards);
        atlases.heights.bind(g, 3);
        p.cards.i1(g, "u_height", 3);
        p.cards.f4(g, "u_heightGrid", atlases.height_grid);
        p.cards.f2(g, "u_heightSize", atlases.height_size);
        near.texture.bind(g, 4);
        p.cards.i1(g, "u_near", 4);
        p.cards.f1(g, "u_thick", CROWD_THICK);
        p.cards.f1(
            g,
            "u_coreLight",
            frame.galaxy * if self.hdr { 1.0 } else { 0.6 },
        );
        p.cards.f4(g, "u_cursor", frame.cursor);
        self.card_mesh
            .draw_instanced(g, frame.instances.len() as i32);

        // the card in focus
        if let Some(h) = frame.hero {
            self.draw_hero(
                &h, world, atlases, hero_tex, strata, &common, &vp, eye, light, frame.time,
            );
        }

        // the galaxy's dust and heart, glowing through the gaps
        g.depth_mask(false);
        g.enable(GL::BLEND);
        g.blend_func(GL::ONE, GL::ONE);
        g.disable(GL::CULL_FACE);
        p.halo.use_on(g);
        p.halo.mat4(g, "u_viewProj", &vp);
        p.halo.f3(g, "u_eye", eye);
        p.halo.f3(g, "u_right", cam.right().to_array());
        p.halo.f3(g, "u_up", cam.up().to_array());
        p.halo.f1(
            g,
            "u_strength",
            frame.halo * if self.hdr { 0.55 } else { 0.35 },
        );
        g.bind_vertex_array(Some(&self.card_mesh.vao));
        g.draw_arrays_instanced(GL::TRIANGLES, 0, 6, frame.instances.len() as i32);
        if frame.galaxy > 0.01 {
            let fade = frame.galaxy * (1.0 - 0.55 * frame.recede);
            let px_scale = self.size.1 as f32 * self.scale / (2.0 * (cam.fov / 2.0).tan());
            p.dust.use_on(g);
            p.dust.mat4(g, "u_viewProj", &vp);
            p.dust.f1(g, "u_time", frame.time);
            p.dust.f1(g, "u_radius", self.galaxy_radius);
            p.dust.f1(g, "u_spread", frame.spread);
            p.dust
                .f1(g, "u_alpha", fade * if self.hdr { 1.0 } else { 0.6 });
            p.dust.f1(g, "u_pxScale", px_scale);
            p.dust.f1(g, "u_arms", cards_scene::ARMS);
            p.dust.f1(g, "u_speed", cards_scene::PATTERN_SPEED);
            p.dust.f1(g, "u_flow", cards_scene::DUST_FLOW);
            p.dust.f4(g, "u_cursor", frame.cursor);
            p.dust.f4v(g, "u_ripples", &ripples);
            p.dust.f3(g, "u_rippleShape", ripple_shape);
            g.bind_vertex_array(Some(&self.dust_vao));
            g.draw_arrays(GL::POINTS, 0, self.dust_count);
            p.core.use_on(g);
            p.core.mat4(g, "u_viewProj", &vp);
            p.core.f3(g, "u_right", cam.right().to_array());
            p.core.f3(g, "u_up", cam.up().to_array());
            p.core.f1(
                g,
                "u_size",
                self.galaxy_radius * 0.42 * (0.3 + 0.7 * frame.spread),
            );
            p.core
                .f1(g, "u_alpha", fade * if self.hdr { 1.0 } else { 0.55 });
            p.core.f1(g, "u_time", frame.time);
            g.bind_vertex_array(Some(&self.empty_vao));
            g.draw_arrays(GL::TRIANGLES, 0, 6);
        }

        // the sparks the mouse sheds
        if !self.sparks.live.is_empty() {
            self.sparks.scratch.clear();
            for s in &self.sparks.live {
                self.sparks
                    .scratch
                    .extend_from_slice(&[s.pos.x, s.pos.y, s.pos.z, s.life, s.seed]);
            }
            self.sparks.buffer.write(g, f32_bytes(&self.sparks.scratch));
            let px_scale = self.size.1 as f32 * self.scale / (2.0 * (cam.fov / 2.0).tan());
            p.sparks.use_on(g);
            p.sparks.mat4(g, "u_viewProj", &vp);
            p.sparks.f1(g, "u_pxScale", px_scale);
            g.bind_vertex_array(Some(&self.sparks.vao));
            g.draw_arrays(GL::POINTS, 0, self.sparks.live.len() as i32);
        }

        // the stars, behind everything
        p.stars.use_on(g);
        p.stars.mat4(g, "u_viewProj", &vp);
        p.stars.f3(g, "u_eye", eye);
        p.stars.f1(g, "u_time", frame.time);
        p.stars.f1(g, "u_px", self.dpr * self.scale);
        p.stars.f4(g, "u_cursorDir", frame.cursor_dir);
        g.bind_vertex_array(Some(&self.stars_vao));
        g.draw_arrays(GL::POINTS, 0, self.stars_count);
        g.disable(GL::BLEND);
        g.depth_mask(true);
        g.disable(GL::DEPTH_TEST);
        g.disable(GL::CULL_FACE);

        if let Some(m) = &targets.msaa {
            m.resolve(g, &targets.scene);
        }
        self.post(targets, frame.time);
        g.bind_vertex_array(None);
        Ok(())
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "the hero pass shares the crowd's state"
    )]
    fn draw_hero(
        &self,
        h: &Hero,
        world: &World,
        atlases: &Atlases,
        tex: Option<&HeroTextures>,
        strata: &[[f32; 4]],
        common: &dyn Fn(&Program),
        vp: &[f32; 16],
        eye: [f32; 3],
        light: [f32; 3],
        time: f32,
    ) {
        let g = &self.gl.gl;
        let p = &self.programs;
        let Some(stat) = self.statics.get(h.index) else {
            return;
        };
        common(&p.hero);
        let ready = tex.is_some_and(|t| t.card == h.index);
        match tex.filter(|t| t.card == h.index) {
            Some(t) => {
                t.height.bind(g, 3);
                t.ink.bind(g, 4);
                t.ink_back.bind(g, 5);
                t.mask.bind(g, 6);
                t.mask_back.bind(g, 7);
            }
            None => atlases.heights.bind(g, 3),
        }
        p.hero.i1(g, "u_height", 3);
        p.hero.i1(g, "u_ink", 4);
        p.hero.i1(g, "u_inkBack", 5);
        p.hero.i1(g, "u_mask", 6);
        p.hero.i1(g, "u_maskBack", 7);
        p.hero.f1(g, "u_inkReady", if ready { 1.0 } else { 0.0 });
        p.hero.f1(g, "u_unfold", h.unfold.min(1.0));
        p.hero.f3(g, "u_fog", [0.0, 0.0, 0.0]);
        p.hero.f1(g, "u_fogDensity", 0.0);
        let thick = hero_thick(h.unfold);
        p.hero.f1(g, "u_thick", thick);
        p.hero.f4(g, "u_pos", [h.pos.x, h.pos.y, h.pos.z, h.scale]);
        p.hero.f4(g, "u_rot", h.rot.to_array());
        p.hero.f4(g, "u_state", [0.0, 0.0, 0.0, 0.0]);
        p.hero.f4(g, "u_meta", stat.meta);
        p.hero.f4(g, "u_color", stat.color);
        p.hero.f4(
            g,
            "u_glare",
            [
                h.glare[0],
                h.glare[1],
                h.glare[2],
                if h.back { 1.0 } else { 0.0 },
            ],
        );
        p.hero.f4(g, "u_spot", h.spot);
        p.hero.f2(g, "u_spotOn", h.spot_on);
        self.hero_mesh.draw(g);

        let Some(t) = tex.filter(|t| t.card == h.index && h.unfold > 0.001) else {
            return;
        };
        let model = Mat4::from_scale_rotation_translation(Vec3::splat(h.scale), h.rot, h.pos)
            .to_cols_array();
        let role = [
            srgb(stat.color[0]),
            srgb(stat.color[1]),
            srgb(stat.color[2]),
        ];
        let relief = RELIEF;
        let rise = h.unfold.min(1.0);
        let base = land_base(h.unfold);
        g.disable(GL::CULL_FACE);
        p.terrain.use_on(g);
        p.terrain.mat4(g, "u_model", &model);
        p.terrain.mat4(g, "u_viewProj", vp);
        p.terrain.f3(g, "u_eye", eye);
        p.terrain.f3(g, "u_light", light);
        p.terrain.f3(g, "u_role", role);
        p.terrain.f1(g, "u_relief", relief);
        p.terrain.f1(g, "u_rise", rise);
        p.terrain.f1(g, "u_base", base);
        p.terrain.f3(g, "u_up", (h.rot * Vec3::Z).to_array());
        p.terrain.f1(g, "u_time", time);
        let top = t
            .land
            .peaks
            .first()
            .map_or((0.7, 0.4), |pk| (pk.x / 1000.0, pk.y / 631.0));
        p.terrain.f2(g, "u_origin", [top.0 as f32, top.1 as f32]);
        let mut flat = [0f32; 32];
        for (i, s) in strata.iter().take(8).enumerate() {
            flat[i * 4..i * 4 + 4].copy_from_slice(s);
        }
        p.terrain.f4v(g, "u_strata", &flat);
        p.terrain.i1(g, "u_strataCount", strata.len().min(8) as i32);
        t.height.bind(g, 0);
        p.terrain.i1(g, "u_height", 0);
        self.terrain_mesh.draw(g);

        if self.bar_count > 0 {
            p.ring.use_on(g);
            p.ring.mat4(g, "u_model", &model);
            p.ring.mat4(g, "u_viewProj", vp);
            p.ring.f3(g, "u_eye", eye);
            p.ring.f3(g, "u_role", role);
            p.ring.f1(g, "u_radius", RING_RADIUS);
            p.ring.f3(g, "u_light", light);
            p.ring.f1(g, "u_rise", rise);
            p.ring.f1(g, "u_time", time);
            p.ring.f1(g, "u_count", world.releases.len() as f32);
            p.ring.f1(g, "u_base", base);
            self.bar_mesh.draw_instanced(g, self.bar_count);
        }

        // a beam on every named summit
        let beams: Vec<f32> = t
            .land
            .peaks
            .iter()
            .filter(|pk| pk.name.is_some())
            .take(6)
            .enumerate()
            .flat_map(|(k, pk)| {
                let (x, y, z) = summit_local(t, pk, h.unfold);
                [x, y, z, beam_height(k)]
            })
            .collect();
        if !beams.is_empty() {
            g.depth_mask(false);
            g.enable(GL::BLEND);
            g.blend_func(GL::ONE, GL::ONE);
            p.beam.use_on(g);
            p.beam.mat4(g, "u_model", &model);
            p.beam.mat4(g, "u_viewProj", vp);
            p.beam.f3(g, "u_eye", eye);
            p.beam.f3(g, "u_role", role);
            p.beam.f1(g, "u_rise", rise);
            p.beam.f1(g, "u_time", time);
            p.beam.f1(g, "u_width", 0.0035 * h.scale);
            let mut padded = [0f32; 24];
            for (d, v) in padded.iter_mut().zip(&beams) {
                *d = *v;
            }
            p.beam.f4v(g, "u_beams", &padded);
            g.bind_vertex_array(Some(&self.empty_vao));
            g.draw_arrays_instanced(GL::TRIANGLES, 0, 6, (beams.len() / 4) as i32);
            g.disable(GL::BLEND);
            g.depth_mask(true);
        }
        g.enable(GL::CULL_FACE);
    }

    fn post(&self, targets: &Targets, time: f32) {
        let g = &self.gl.gl;
        let p = &self.programs;
        g.bind_vertex_array(Some(&self.empty_vao));
        // down, keeping only the bright
        let mut src = &targets.scene.color;
        p.down.use_on(g);
        p.down
            .f1(g, "u_threshold", if self.hdr { 1.0 } else { 0.72 });
        for (i, t) in targets.bloom.iter().enumerate() {
            t.bind(g);
            src.bind(g, 0);
            p.down.i1(g, "u_src", 0);
            p.down.f2(
                g,
                "u_texel",
                [1.0 / src.width as f32, 1.0 / src.height as f32],
            );
            p.down.f1(g, "u_first", if i == 0 { 1.0 } else { 0.0 });
            g.draw_arrays(GL::TRIANGLES, 0, 3);
            src = &t.color;
        }
        // and back up, adding each level onto the one above
        p.up.use_on(g);
        g.enable(GL::BLEND);
        g.blend_func(GL::ONE, GL::ONE);
        for w in targets.bloom.windows(2).rev() {
            let (dst, from) = (&w[0], &w[1]);
            dst.bind(g);
            from.color.bind(g, 0);
            p.up.i1(g, "u_src", 0);
            p.up.f2(
                g,
                "u_texel",
                [
                    1.0 / from.color.width as f32,
                    1.0 / from.color.height as f32,
                ],
            );
            p.up.f1(g, "u_radius", 1.0);
            g.draw_arrays(GL::TRIANGLES, 0, 3);
        }
        g.disable(GL::BLEND);
        // onto the screen
        g.bind_framebuffer(GL::FRAMEBUFFER, None);
        g.viewport(0, 0, self.size.0, self.size.1);
        p.composite.use_on(g);
        targets.scene.color.bind(g, 0);
        p.composite.i1(g, "u_scene", 0);
        match targets.bloom.first() {
            Some(b) => b.color.bind(g, 1),
            None => targets.scene.color.bind(g, 1),
        }
        p.composite.i1(g, "u_bloom", 1);
        p.composite
            .f1(g, "u_bloomStrength", if self.hdr { 0.55 } else { 0.32 });
        p.composite.f1(g, "u_exposure", 1.0);
        p.composite.f1(g, "u_time", time);
        p.composite
            .f2(g, "u_resolution", [self.size.0 as f32, self.size.1 as f32]);
        g.draw_arrays(GL::TRIANGLES, 0, 3);
    }
}

/// How tall the land stands at its highest, in card widths.
pub const RELIEF: f32 = 0.26;
/// The release ring's radius, in card widths: just clear of the corners.
pub const RING_RADIUS: f32 = 0.66;

/// Where the land starts: on the face of the card, thickened.
pub fn land_base(unfold: f32) -> f32 {
    mesh::THICKNESS / 2.0 * hero_thick(unfold) + 0.0004
}

/// How tall the beam on the `k`-th summit stands: each a little taller
/// than the last, so their names stack rather than collide.
pub fn beam_height(k: usize) -> f32 {
    0.11 + 0.055 * k as f32
}

/// A summit's foot in the card's own units, risen as far as the land has.
pub fn summit_local(t: &HeroTextures, pk: &cards_geom::Peak, unfold: f32) -> (f32, f32, f32) {
    let (lo, hi) = t.lo_hi;
    let h = ((t.land.at(pk.x, pk.y) - lo) / (hi - lo).max(1e-9)).clamp(0.0, 1.0) as f32;
    // as the terrain shader rises it: a wave from the highest summit
    let (ox, oy) = t
        .land
        .peaks
        .first()
        .map_or((0.7, 0.4), |o| (o.x / 1000.0, o.y / 631.0));
    let (u, v) = (pk.x / 1000.0, pk.y / 631.0);
    let d = ((u - ox).powi(2) + ((v - oy) * 0.631).powi(2)).sqrt() as f32;
    let k = (unfold.clamp(0.0, 1.0) * 2.2 - d * 1.15).clamp(0.0, 1.0);
    let rise = k * k * (3.0 - 2.0 * k);
    (
        pk.x as f32 / 1000.0 - 0.5,
        0.3155 - pk.y as f32 / 1000.0,
        land_base(unfold) + h.powf(1.35) * RELIEF * rise,
    )
}

/// The crowd's cards are a little thicker than life, to read from afar.
const CROWD_THICK: f32 = 1.4;

/// The card in focus thickens as its land rises out of it.
fn hero_thick(unfold: f32) -> f32 {
    1.0 + 2.2 * unfold.clamp(0.0, 1.0)
}

fn srgb(c: f32) -> f32 {
    c.max(0.0).powf(2.2)
}
