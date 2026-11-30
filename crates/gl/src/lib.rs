//! WebGL2, made a little safer to hold: every GL object is owned by a Rust
//! value, programs report their compile logs as errors, uniform locations
//! are looked up once, and render targets know their size.

use std::cell::RefCell;
use std::collections::HashMap;

use wasm_bindgen::JsCast;
use web_sys::{
    HtmlCanvasElement, HtmlImageElement, WebGl2RenderingContext as GL, WebGlBuffer,
    WebGlFramebuffer, WebGlProgram, WebGlRenderbuffer, WebGlShader, WebGlTexture,
    WebGlUniformLocation, WebGlVertexArrayObject,
};

pub use web_sys::WebGl2RenderingContext as Context;

#[derive(Debug, thiserror::Error)]
pub enum GlError {
    #[error("this browser offers no WebGL2")]
    NoContext,
    #[error("the {stage} shader of {label} did not compile: {log}")]
    Compile {
        stage: &'static str,
        label: &'static str,
        log: String,
    },
    #[error("{label} did not link: {log}")]
    Link { label: &'static str, log: String },
    #[error("WebGL could not create a {0}")]
    Create(&'static str),
    #[error("a render target is incomplete (status {0:#x})")]
    Incomplete(u32),
    #[error("WebGL refused an upload")]
    Upload,
}

/// What this GPU and browser can do beyond the WebGL2 baseline.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Caps {
    /// Rendering into floating-point colour (EXT_color_buffer_float).
    pub float_color: bool,
    /// Rendering into half floats (EXT_color_buffer_half_float).
    pub half_color: bool,
    pub max_samples: i32,
    pub max_texture: i32,
    /// The anisotropic filtering enum and its maximum, if offered.
    pub anisotropy: Option<(u32, f32)>,
}

impl Caps {
    pub fn hdr(&self) -> bool {
        self.float_color || self.half_color
    }
}

pub struct Gl {
    pub gl: GL,
    pub caps: Caps,
}

impl Gl {
    pub fn new(canvas: &HtmlCanvasElement) -> Result<Self, GlError> {
        let attrs = js_sys::Object::new();
        for (k, v) in [
            ("alpha", false),
            ("antialias", false),
            ("depth", false),
            ("stencil", false),
            ("premultipliedAlpha", false),
            ("preserveDrawingBuffer", false),
        ] {
            let _ = js_sys::Reflect::set(&attrs, &k.into(), &v.into());
        }
        let _ = js_sys::Reflect::set(
            &attrs,
            &"powerPreference".into(),
            &"high-performance".into(),
        );
        let gl: GL = canvas
            .get_context_with_context_options("webgl2", &attrs)
            .ok()
            .flatten()
            .and_then(|c| c.dyn_into().ok())
            .ok_or(GlError::NoContext)?;
        let has = |name: &str| gl.get_extension(name).ok().flatten().is_some();
        let float_color = has("EXT_color_buffer_float");
        let half_color = has("EXT_color_buffer_half_float");
        let _ = has("OES_texture_float_linear");
        let anisotropy = if has("EXT_texture_filter_anisotropic") {
            const MAX: u32 = 0x84FF;
            const ENUM: u32 = 0x84FE;
            let max = gl
                .get_parameter(MAX)
                .ok()
                .and_then(|v| v.as_f64())
                .unwrap_or(1.0) as f32;
            Some((ENUM, max))
        } else {
            None
        };
        let int = |p: u32| {
            gl.get_parameter(p)
                .ok()
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0) as i32
        };
        let caps = Caps {
            float_color,
            half_color,
            max_samples: int(GL::MAX_SAMPLES),
            max_texture: int(GL::MAX_TEXTURE_SIZE),
            anisotropy,
        };
        Ok(Self { gl, caps })
    }

    pub fn lost(&self) -> bool {
        self.gl.is_context_lost()
    }
}

fn shader(gl: &GL, kind: u32, src: &str, label: &'static str) -> Result<WebGlShader, GlError> {
    let s = gl.create_shader(kind).ok_or(GlError::Create("shader"))?;
    gl.shader_source(&s, src);
    gl.compile_shader(&s);
    if gl
        .get_shader_parameter(&s, GL::COMPILE_STATUS)
        .as_bool()
        .unwrap_or(false)
    {
        return Ok(s);
    }
    let log = gl.get_shader_info_log(&s).unwrap_or_default();
    gl.delete_shader(Some(&s));
    Err(GlError::Compile {
        stage: if kind == GL::VERTEX_SHADER {
            "vertex"
        } else {
            "fragment"
        },
        label,
        log,
    })
}

/// A linked program and its uniforms, looked up once each.
pub struct Program {
    program: WebGlProgram,
    uniforms: RefCell<HashMap<&'static str, Option<WebGlUniformLocation>>>,
}

impl Program {
    pub fn new(gl: &GL, vs: &str, fs: &str, label: &'static str) -> Result<Self, GlError> {
        let v = shader(gl, GL::VERTEX_SHADER, vs, label)?;
        let f = shader(gl, GL::FRAGMENT_SHADER, fs, label)?;
        let program = gl.create_program().ok_or(GlError::Create("program"))?;
        gl.attach_shader(&program, &v);
        gl.attach_shader(&program, &f);
        gl.link_program(&program);
        gl.delete_shader(Some(&v));
        gl.delete_shader(Some(&f));
        if !gl
            .get_program_parameter(&program, GL::LINK_STATUS)
            .as_bool()
            .unwrap_or(false)
        {
            let log = gl.get_program_info_log(&program).unwrap_or_default();
            gl.delete_program(Some(&program));
            return Err(GlError::Link { label, log });
        }
        Ok(Self {
            program,
            uniforms: RefCell::new(HashMap::new()),
        })
    }

    pub fn use_on(&self, gl: &GL) {
        gl.use_program(Some(&self.program));
    }

    fn loc(&self, gl: &GL, name: &'static str) -> Option<WebGlUniformLocation> {
        self.uniforms
            .borrow_mut()
            .entry(name)
            .or_insert_with(|| gl.get_uniform_location(&self.program, name))
            .clone()
    }

    pub fn f1(&self, gl: &GL, name: &'static str, v: f32) {
        gl.uniform1f(self.loc(gl, name).as_ref(), v);
    }

    pub fn f2(&self, gl: &GL, name: &'static str, v: [f32; 2]) {
        gl.uniform2f(self.loc(gl, name).as_ref(), v[0], v[1]);
    }

    pub fn f3(&self, gl: &GL, name: &'static str, v: [f32; 3]) {
        gl.uniform3f(self.loc(gl, name).as_ref(), v[0], v[1], v[2]);
    }

    pub fn f4(&self, gl: &GL, name: &'static str, v: [f32; 4]) {
        gl.uniform4f(self.loc(gl, name).as_ref(), v[0], v[1], v[2], v[3]);
    }

    pub fn i1(&self, gl: &GL, name: &'static str, v: i32) {
        gl.uniform1i(self.loc(gl, name).as_ref(), v);
    }

    pub fn mat4(&self, gl: &GL, name: &'static str, m: &[f32; 16]) {
        gl.uniform_matrix4fv_with_f32_array(self.loc(gl, name).as_ref(), false, m);
    }

    pub fn f4v(&self, gl: &GL, name: &'static str, v: &[f32]) {
        gl.uniform4fv_with_f32_array(self.loc(gl, name).as_ref(), v);
    }

    pub fn f1v(&self, gl: &GL, name: &'static str, v: &[f32]) {
        gl.uniform1fv_with_f32_array(self.loc(gl, name).as_ref(), v);
    }
}

/// A vertex buffer.
pub struct Buffer {
    pub buffer: WebGlBuffer,
    pub target: u32,
    pub len: usize,
}

impl Buffer {
    pub fn new(gl: &GL, target: u32, bytes: &[u8], usage: u32) -> Result<Self, GlError> {
        let buffer = gl.create_buffer().ok_or(GlError::Create("buffer"))?;
        gl.bind_buffer(target, Some(&buffer));
        gl.buffer_data_with_u8_array(target, bytes, usage);
        Ok(Self {
            buffer,
            target,
            len: bytes.len(),
        })
    }

    /// Replaces the contents, growing the buffer when they do not fit.
    pub fn write(&mut self, gl: &GL, bytes: &[u8]) {
        gl.bind_buffer(self.target, Some(&self.buffer));
        if bytes.len() > self.len {
            gl.buffer_data_with_u8_array(self.target, bytes, GL::DYNAMIC_DRAW);
            self.len = bytes.len();
        } else {
            gl.buffer_sub_data_with_i32_and_u8_array(self.target, 0, bytes);
        }
    }
}

/// One attribute of a vertex layout: location, components, byte offset.
#[derive(Debug, Clone, Copy)]
pub struct Attr {
    pub location: u32,
    pub size: i32,
    pub offset: i32,
}

/// A vertex array: a mesh's vertices and indices, and optionally a buffer
/// of per-instance attributes.
pub struct Mesh {
    pub vao: WebGlVertexArrayObject,
    pub vertices: Buffer,
    pub indices: Buffer,
    pub count: i32,
}

impl Mesh {
    /// `vertices` are f32s, `stride` bytes apart; `indices` are u16s.
    pub fn new(
        gl: &GL,
        vertices: &[f32],
        stride: i32,
        attrs: &[Attr],
        indices: &[u16],
    ) -> Result<Self, GlError> {
        let vao = gl
            .create_vertex_array()
            .ok_or(GlError::Create("vertex array"))?;
        gl.bind_vertex_array(Some(&vao));
        let vertices = Buffer::new(gl, GL::ARRAY_BUFFER, f32_bytes(vertices), GL::STATIC_DRAW)?;
        for a in attrs {
            gl.enable_vertex_attrib_array(a.location);
            gl.vertex_attrib_pointer_with_i32(
                a.location,
                a.size,
                GL::FLOAT,
                false,
                stride,
                a.offset,
            );
        }
        let indices = Buffer::new(
            gl,
            GL::ELEMENT_ARRAY_BUFFER,
            u16_bytes(indices),
            GL::STATIC_DRAW,
        )?;
        gl.bind_vertex_array(None);
        let count = i32::try_from(indices.len / 2).unwrap_or(i32::MAX);
        Ok(Self {
            vao,
            vertices,
            indices,
            count,
        })
    }

    /// Adds per-instance attributes read from `buffer`, `stride` bytes apart.
    pub fn instance(&self, gl: &GL, buffer: &Buffer, stride: i32, attrs: &[Attr]) {
        gl.bind_vertex_array(Some(&self.vao));
        gl.bind_buffer(GL::ARRAY_BUFFER, Some(&buffer.buffer));
        for a in attrs {
            gl.enable_vertex_attrib_array(a.location);
            gl.vertex_attrib_pointer_with_i32(
                a.location,
                a.size,
                GL::FLOAT,
                false,
                stride,
                a.offset,
            );
            gl.vertex_attrib_divisor(a.location, 1);
        }
        gl.bind_vertex_array(None);
    }

    pub fn draw(&self, gl: &GL) {
        gl.bind_vertex_array(Some(&self.vao));
        gl.draw_elements_with_i32(GL::TRIANGLES, self.count, GL::UNSIGNED_SHORT, 0);
    }

    pub fn draw_instanced(&self, gl: &GL, instances: i32) {
        if instances <= 0 {
            return;
        }
        gl.bind_vertex_array(Some(&self.vao));
        gl.draw_elements_instanced_with_i32(
            GL::TRIANGLES,
            self.count,
            GL::UNSIGNED_SHORT,
            0,
            instances,
        );
    }
}

pub fn f32_bytes(v: &[f32]) -> &[u8] {
    bytemuck::cast_slice(v)
}

pub fn u16_bytes(v: &[u16]) -> &[u8] {
    bytemuck::cast_slice(v)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    Nearest,
    Linear,
    /// Linear with mipmaps (call [`Texture::mipmap`] after uploading).
    Mipmap,
}

/// A texture and how big it is.
pub struct Texture {
    pub texture: WebGlTexture,
    pub target: u32,
    pub width: i32,
    pub height: i32,
    pub layers: i32,
}

impl Texture {
    fn create(gl: &GL, target: u32, filter: Filter) -> Result<WebGlTexture, GlError> {
        let t = gl.create_texture().ok_or(GlError::Create("texture"))?;
        gl.bind_texture(target, Some(&t));
        let (min, mag) = match filter {
            Filter::Nearest => (GL::NEAREST, GL::NEAREST),
            Filter::Linear => (GL::LINEAR, GL::LINEAR),
            Filter::Mipmap => (GL::LINEAR_MIPMAP_LINEAR, GL::LINEAR),
        };
        gl.tex_parameteri(target, GL::TEXTURE_MIN_FILTER, min as i32);
        gl.tex_parameteri(target, GL::TEXTURE_MAG_FILTER, mag as i32);
        gl.tex_parameteri(target, GL::TEXTURE_WRAP_S, GL::CLAMP_TO_EDGE as i32);
        gl.tex_parameteri(target, GL::TEXTURE_WRAP_T, GL::CLAMP_TO_EDGE as i32);
        Ok(t)
    }

    /// An empty 2D texture of `internal` format (`format`/`ty` describe
    /// uploads), with storage for mipmaps when the filter uses them.
    pub fn empty(gl: &GL, internal: u32, w: i32, h: i32, filter: Filter) -> Result<Self, GlError> {
        let texture = Self::create(gl, GL::TEXTURE_2D, filter)?;
        let levels = if filter == Filter::Mipmap {
            mip_levels(w, h)
        } else {
            1
        };
        gl.tex_storage_2d(GL::TEXTURE_2D, levels, internal, w.max(1), h.max(1));
        Ok(Self {
            texture,
            target: GL::TEXTURE_2D,
            width: w,
            height: h,
            layers: 1,
        })
    }

    /// An empty array of `layers` 2D textures.
    pub fn empty_array(
        gl: &GL,
        internal: u32,
        w: i32,
        h: i32,
        layers: i32,
        filter: Filter,
    ) -> Result<Self, GlError> {
        let texture = Self::create(gl, GL::TEXTURE_2D_ARRAY, filter)?;
        let levels = if filter == Filter::Mipmap {
            mip_levels(w, h)
        } else {
            1
        };
        gl.tex_storage_3d(
            GL::TEXTURE_2D_ARRAY,
            levels,
            internal,
            w.max(1),
            h.max(1),
            layers.max(1),
        );
        Ok(Self {
            texture,
            target: GL::TEXTURE_2D_ARRAY,
            width: w,
            height: h,
            layers,
        })
    }

    pub fn from_image(
        gl: &GL,
        image: &HtmlImageElement,
        srgb: bool,
        filter: Filter,
    ) -> Result<Self, GlError> {
        let (w, h) = (image.natural_width() as i32, image.natural_height() as i32);
        let t = Self::empty(
            gl,
            if srgb { GL::SRGB8_ALPHA8 } else { GL::RGBA8 },
            w,
            h,
            filter,
        )?;
        gl.pixel_storei(GL::UNPACK_PREMULTIPLY_ALPHA_WEBGL, 0);
        gl.tex_sub_image_2d_with_u32_and_u32_and_html_image_element(
            GL::TEXTURE_2D,
            0,
            0,
            0,
            GL::RGBA,
            GL::UNSIGNED_BYTE,
            image,
        )
        .map_err(|_| GlError::Upload)?;
        if filter == Filter::Mipmap {
            t.mipmap(gl);
        }
        Ok(t)
    }

    /// Uploads a canvas (premultiplied) into a 2D texture at (x, y).
    pub fn put_canvas(
        &self,
        gl: &GL,
        canvas: &HtmlCanvasElement,
        x: i32,
        y: i32,
    ) -> Result<(), GlError> {
        gl.bind_texture(GL::TEXTURE_2D, Some(&self.texture));
        gl.pixel_storei(GL::UNPACK_PREMULTIPLY_ALPHA_WEBGL, 1);
        let r = gl.tex_sub_image_2d_with_u32_and_u32_and_html_canvas_element(
            GL::TEXTURE_2D,
            0,
            x,
            y,
            GL::RGBA,
            GL::UNSIGNED_BYTE,
            canvas,
        );
        gl.pixel_storei(GL::UNPACK_PREMULTIPLY_ALPHA_WEBGL, 0);
        r.map_err(|_| GlError::Upload)
    }

    /// Uploads a canvas (premultiplied) into one layer of an array texture.
    pub fn put_canvas_layer(
        &self,
        gl: &GL,
        canvas: &HtmlCanvasElement,
        layer: i32,
    ) -> Result<(), GlError> {
        gl.bind_texture(GL::TEXTURE_2D_ARRAY, Some(&self.texture));
        gl.pixel_storei(GL::UNPACK_PREMULTIPLY_ALPHA_WEBGL, 1);
        let r = gl.tex_sub_image_3d_with_html_canvas_element(
            GL::TEXTURE_2D_ARRAY,
            0,
            0,
            0,
            layer,
            self.width,
            self.height,
            1,
            GL::RGBA,
            GL::UNSIGNED_BYTE,
            canvas,
        );
        gl.pixel_storei(GL::UNPACK_PREMULTIPLY_ALPHA_WEBGL, 0);
        r.map_err(|_| GlError::Upload)
    }

    /// Uploads single-channel floats into a rectangle of an R16F/R32F texture.
    pub fn put_red_f32(
        &self,
        gl: &GL,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        values: &[f32],
    ) -> Result<(), GlError> {
        gl.bind_texture(GL::TEXTURE_2D, Some(&self.texture));
        gl.pixel_storei(GL::UNPACK_ALIGNMENT, 1);
        let view = js_sys::Float32Array::from(values);
        gl.tex_sub_image_2d_with_i32_and_i32_and_u32_and_type_and_opt_array_buffer_view(
            GL::TEXTURE_2D,
            0,
            x,
            y,
            w,
            h,
            GL::RED,
            GL::FLOAT,
            Some(&view),
        )
        .map_err(|_| GlError::Upload)
    }

    /// Uploads bytes into a rectangle of an R8 texture.
    pub fn put_red_u8(
        &self,
        gl: &GL,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        values: &[u8],
    ) -> Result<(), GlError> {
        gl.bind_texture(GL::TEXTURE_2D, Some(&self.texture));
        gl.pixel_storei(GL::UNPACK_ALIGNMENT, 1);
        gl.tex_sub_image_2d_with_i32_and_i32_and_u32_and_type_and_opt_u8_array(
            GL::TEXTURE_2D,
            0,
            x,
            y,
            w,
            h,
            GL::RED,
            GL::UNSIGNED_BYTE,
            Some(values),
        )
        .map_err(|_| GlError::Upload)
    }

    pub fn mipmap(&self, gl: &GL) {
        gl.bind_texture(self.target, Some(&self.texture));
        gl.generate_mipmap(self.target);
    }

    pub fn anisotropy(&self, gl: &GL, caps: &Caps, amount: f32) {
        if let Some((e, max)) = caps.anisotropy {
            gl.bind_texture(self.target, Some(&self.texture));
            gl.tex_parameterf(self.target, e, amount.min(max));
        }
    }

    pub fn bind(&self, gl: &GL, unit: u32) {
        gl.active_texture(GL::TEXTURE0 + unit);
        gl.bind_texture(self.target, Some(&self.texture));
    }

    pub fn delete(self, gl: &GL) {
        gl.delete_texture(Some(&self.texture));
    }
}

fn mip_levels(w: i32, h: i32) -> i32 {
    let mut n = 1;
    let mut s = w.max(h).max(1);
    while s > 1 {
        s /= 2;
        n += 1;
    }
    n
}

/// A framebuffer rendering into one colour texture, with an optional depth
/// buffer.
pub struct Target {
    pub fbo: WebGlFramebuffer,
    pub color: Texture,
    depth: Option<WebGlRenderbuffer>,
}

impl Target {
    pub fn new(gl: &GL, internal: u32, w: i32, h: i32, depth: bool) -> Result<Self, GlError> {
        let color = Texture::empty(gl, internal, w, h, Filter::Linear)?;
        let fbo = gl
            .create_framebuffer()
            .ok_or(GlError::Create("framebuffer"))?;
        gl.bind_framebuffer(GL::FRAMEBUFFER, Some(&fbo));
        gl.framebuffer_texture_2d(
            GL::FRAMEBUFFER,
            GL::COLOR_ATTACHMENT0,
            GL::TEXTURE_2D,
            Some(&color.texture),
            0,
        );
        let depth = if depth {
            let rb = gl
                .create_renderbuffer()
                .ok_or(GlError::Create("renderbuffer"))?;
            gl.bind_renderbuffer(GL::RENDERBUFFER, Some(&rb));
            gl.renderbuffer_storage(GL::RENDERBUFFER, GL::DEPTH_COMPONENT24, w, h);
            gl.framebuffer_renderbuffer(
                GL::FRAMEBUFFER,
                GL::DEPTH_ATTACHMENT,
                GL::RENDERBUFFER,
                Some(&rb),
            );
            Some(rb)
        } else {
            None
        };
        let status = gl.check_framebuffer_status(GL::FRAMEBUFFER);
        gl.bind_framebuffer(GL::FRAMEBUFFER, None);
        if status != GL::FRAMEBUFFER_COMPLETE {
            return Err(GlError::Incomplete(status));
        }
        Ok(Self { fbo, color, depth })
    }

    pub fn bind(&self, gl: &GL) {
        gl.bind_framebuffer(GL::FRAMEBUFFER, Some(&self.fbo));
        gl.viewport(0, 0, self.color.width, self.color.height);
    }

    pub fn delete(self, gl: &GL) {
        gl.delete_framebuffer(Some(&self.fbo));
        if let Some(d) = &self.depth {
            gl.delete_renderbuffer(Some(d));
        }
        self.color.delete(gl);
    }
}

/// A multisampled framebuffer (colour and depth renderbuffers), resolved
/// into a [`Target`] after drawing.
pub struct Msaa {
    pub fbo: WebGlFramebuffer,
    color: WebGlRenderbuffer,
    depth: WebGlRenderbuffer,
    pub width: i32,
    pub height: i32,
}

impl Msaa {
    pub fn new(gl: &GL, internal: u32, w: i32, h: i32, samples: i32) -> Result<Self, GlError> {
        let fbo = gl
            .create_framebuffer()
            .ok_or(GlError::Create("framebuffer"))?;
        gl.bind_framebuffer(GL::FRAMEBUFFER, Some(&fbo));
        let color = gl
            .create_renderbuffer()
            .ok_or(GlError::Create("renderbuffer"))?;
        gl.bind_renderbuffer(GL::RENDERBUFFER, Some(&color));
        gl.renderbuffer_storage_multisample(GL::RENDERBUFFER, samples, internal, w, h);
        gl.framebuffer_renderbuffer(
            GL::FRAMEBUFFER,
            GL::COLOR_ATTACHMENT0,
            GL::RENDERBUFFER,
            Some(&color),
        );
        let depth = gl
            .create_renderbuffer()
            .ok_or(GlError::Create("renderbuffer"))?;
        gl.bind_renderbuffer(GL::RENDERBUFFER, Some(&depth));
        gl.renderbuffer_storage_multisample(GL::RENDERBUFFER, samples, GL::DEPTH_COMPONENT24, w, h);
        gl.framebuffer_renderbuffer(
            GL::FRAMEBUFFER,
            GL::DEPTH_ATTACHMENT,
            GL::RENDERBUFFER,
            Some(&depth),
        );
        let status = gl.check_framebuffer_status(GL::FRAMEBUFFER);
        gl.bind_framebuffer(GL::FRAMEBUFFER, None);
        if status != GL::FRAMEBUFFER_COMPLETE {
            return Err(GlError::Incomplete(status));
        }
        Ok(Self {
            fbo,
            color,
            depth,
            width: w,
            height: h,
        })
    }

    pub fn bind(&self, gl: &GL) {
        gl.bind_framebuffer(GL::FRAMEBUFFER, Some(&self.fbo));
        gl.viewport(0, 0, self.width, self.height);
    }

    /// Resolves the samples into `into`'s colour texture.
    pub fn resolve(&self, gl: &GL, into: &Target) {
        gl.bind_framebuffer(GL::READ_FRAMEBUFFER, Some(&self.fbo));
        gl.bind_framebuffer(GL::DRAW_FRAMEBUFFER, Some(&into.fbo));
        gl.blit_framebuffer(
            0,
            0,
            self.width,
            self.height,
            0,
            0,
            into.color.width,
            into.color.height,
            GL::COLOR_BUFFER_BIT,
            GL::NEAREST,
        );
        gl.bind_framebuffer(GL::READ_FRAMEBUFFER, None);
        gl.bind_framebuffer(GL::DRAW_FRAMEBUFFER, None);
    }

    pub fn delete(self, gl: &GL) {
        gl.delete_framebuffer(Some(&self.fbo));
        gl.delete_renderbuffer(Some(&self.color));
        gl.delete_renderbuffer(Some(&self.depth));
    }
}
