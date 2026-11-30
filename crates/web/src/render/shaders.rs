//! GLSL ES 3.00 for every pass. Colours are written in sRGB and lit in
//! linear light; the composite pass tone-maps and encodes for the screen.

pub const HEADER: &str = "#version 300 es
precision highp float;
precision highp int;
precision highp sampler2DArray;
";

/// Shared by most fragment shaders.
pub const COMMON: &str = r#"
const vec2 CARD = vec2(1000.0, 631.0);
vec3 srgb(vec3 c) { return pow(max(c, vec3(0.0)), vec3(2.2)); }
vec3 hex(float r, float g, float b) { return srgb(vec3(r, g, b) / 255.0); }
float hash12(vec2 p) {
  vec3 p3 = fract(vec3(p.xyx) * 0.1031);
  p3 += dot(p3, p3.yzx + 33.33);
  return fract((p3.x + p3.y) * p3.z);
}
float sdRoundRect(vec2 p, vec2 half_, float r) {
  vec2 q = abs(p) - half_ + r;
  return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
}
"#;

// ------------------------------------------------------------------ cards

pub const CARD_VS: &str = r#"
layout(location = 0) in vec3 a_pos;
layout(location = 1) in vec3 a_nrm;
layout(location = 2) in vec2 a_uv;
layout(location = 3) in float a_face;
#ifdef HERO
uniform vec4 u_pos;
uniform vec4 u_rot;
uniform vec4 u_state;
uniform vec4 u_meta;
uniform vec4 u_color;
#else
layout(location = 4) in vec4 i_pos;
layout(location = 5) in vec4 i_rot;
layout(location = 6) in vec4 i_state;
layout(location = 7) in vec4 i_meta;
layout(location = 8) in vec4 i_color;
layout(location = 9) in vec2 i_lod;
flat out vec2 v_lod;
#endif
uniform mat4 u_viewProj;
uniform float u_thick;
out vec3 v_world;
out vec3 v_nrm;
out vec3 v_tan;
out vec2 v_uv;
flat out float v_face;
flat out vec4 v_state;
flat out vec4 v_meta;
flat out vec4 v_color;

vec3 qrot(vec4 q, vec3 v) { return v + 2.0 * cross(q.xyz, cross(q.xyz, v) + q.w * v); }

void main() {
#ifdef HERO
  vec4 P = u_pos; vec4 Q = u_rot; v_state = u_state; v_meta = u_meta; v_color = u_color;
#else
  vec4 P = i_pos; vec4 Q = i_rot; v_state = i_state; v_meta = i_meta; v_color = i_color; v_lod = i_lod;
#endif
  vec3 local = a_pos;
  local.z *= u_thick;
  vec3 world = qrot(Q, local * P.w) + P.xyz;
  v_world = world;
  v_nrm = qrot(Q, a_nrm);
  v_tan = qrot(Q, vec3(1.0, 0.0, 0.0));
  v_uv = a_uv;
  v_face = a_face;
  gl_Position = u_viewProj * vec4(world, 1.0);
}
"#;

pub const CARD_FS: &str = r#"
in vec3 v_world;
in vec3 v_nrm;
in vec3 v_tan;
in vec2 v_uv;
flat in float v_face;
flat in vec4 v_state;
flat in vec4 v_meta;
flat in vec4 v_color;
uniform vec3 u_eye;
uniform vec3 u_light;
uniform float u_time;
uniform vec3 u_fog;
uniform float u_fogDensity;
uniform sampler2D u_avatars;
uniform vec2 u_avatarGrid;
uniform sampler2D u_digits;
uniform sampler2D u_releases;
uniform float u_releaseCount;
uniform sampler2D u_height;
uniform vec4 u_heightGrid;
uniform vec2 u_heightSize;
#ifdef HERO
uniform sampler2D u_ink;
uniform sampler2D u_inkBack;
uniform sampler2D u_mask;
uniform sampler2D u_maskBack;
uniform float u_unfold;
uniform float u_inkReady;
// where the light catches the face showing (card units), how strongly, and
// which face shows (0 the front, 1 the back)
uniform vec4 u_glare;
// the part under the pointer (x, y, width, height), how lit, on which face
uniform vec4 u_spot;
uniform vec2 u_spotOn;
#else
uniform mediump sampler2DArray u_near;
uniform float u_coreLight;
// where the mouse meets the world, and how strongly it is felt
uniform vec4 u_cursor;
flat in vec2 v_lod;
#endif
out vec4 o_color;

vec3 BG() { return hex(10.0, 13.0, 17.0); }
vec3 SURFACE() { return hex(17.0, 22.0, 28.0); }
vec3 SURFACE2() { return hex(22.0, 28.0, 36.0); }

// the body: the dark ink ramp lit a little from above, the blueprint grid
// washed out from the top right, a fall-off towards the edges
// in sRGB, as the canvas the reference cards were drawn on blends
vec3 bodyS(vec2 p) {
  vec2 dir = vec2(600.0, 631.0);
  float t = clamp(dot(p, dir) / dot(dir, dir), 0.0, 1.0);
  vec3 c = mix(vec3(22.0, 28.0, 36.0) / 255.0, vec3(17.0, 22.0, 28.0) / 255.0, smoothstep(0.0, 0.55, t));
  c = mix(c, vec3(10.0, 13.0, 17.0) / 255.0, smoothstep(0.55, 1.0, t));
  vec2 g = abs(fract(p / 44.0 + 0.5) - 0.5) * 44.0;
  vec2 fw = max(fwidth(p), vec2(1e-3));
  float line = 1.0 - min(min(g.x / fw.x, g.y / fw.y), 1.0);
  line *= 1.0 - smoothstep(0.5, 2.0, max(fw.x, fw.y));
  float wash = 1.0 - smoothstep(0.0, 0.72, distance(p, vec2(700.0, 0.0)) / 950.0);
  c = mix(c, vec3(1.0), 0.05 * line * wash);
  float fall = smoothstep(189.0, 750.0, distance(p, vec2(500.0, 290.0)));
  return c * (1.0 - 0.32 * fall);
}

float heightAt(vec2 uv) {
#ifdef HERO
  return texture(u_height, uv).r;
#else
  float cols = u_heightGrid.x;
  vec2 tile = u_heightGrid.yz;
  float idx = v_meta.x;
  vec2 cell = vec2(mod(idx, cols), floor(idx / cols));
  vec2 origin = cell * (tile + 2.0) + 1.0;
  vec2 tex = origin + 0.5 + clamp(uv, 0.0, 1.0) * (tile - 1.0);
  return texture(u_height, tex / u_heightSize).r;
#endif
}

// contour lines of the owner's land: 32 levels, every fifth an index line
float contours(float h, bool front, vec2 p) {
  if (h < 0.0) return 0.0;
  float l = h * 32.0;
  float w = max(fwidth(l), 1e-4);
  float f = abs(fract(l + 0.5) - 0.5);
  float idx = floor(l + 0.5);
  bool major = mod(idx, 5.0) < 0.5;
  float line = 1.0 - smoothstep(0.0, (major ? 1.5 : 1.0) * w, f);
  float lift = idx / 32.0;
  float a = major ? (0.12 + 0.07 * lift) : (0.04 + 0.035 * lift);
  a *= 1.0 - smoothstep(0.3, 0.85, w);
  float x = p.x / 1000.0;
  float fade;
  if (front) {
    fade = x < 0.32 ? mix(0.0, 0.05, x / 0.32) : x < 0.62 ? mix(0.05, 1.0, (x - 0.32) / 0.3) : 1.0;
  } else {
    float t = 1.0 - x;
    fade = (t < 0.55 ? mix(0.9, 0.3, t / 0.55) : mix(0.3, 0.1, (t - 0.55) / 0.45)) * 0.45;
  }
  return line * a * fade;
}

float box(vec2 p, vec2 a, vec2 b, float r) {
  vec2 c = (a + b) * 0.5;
  vec2 h = (b - a) * 0.5;
  float d = sdRoundRect(p - c, h, r);
  float w = max(fwidth(d), 1e-3);
  return 1.0 - smoothstep(-w, w, d);
}

// premultiplied "over"
vec4 over(vec4 dst, vec3 c, float a) { return vec4(c * a, a) + dst * (1.0 - a); }

vec3 lin2s(vec3 c) { return pow(max(c, vec3(0.0)), vec3(1.0 / 2.2)); }

#ifndef HERO
// a card seen from afar: its picture, its number, its colour; the rest of
// its type greeked into bars
vec4 farFront(vec2 p, vec3 role, out float foil) {
  vec4 ink = vec4(0.0);
  vec3 strong = vec3(0.965, 0.973, 0.98);
  vec3 muted = vec3(0.604, 0.651, 0.702);
  vec3 border = vec3(0.141, 0.173, 0.208);
  vec3 roleS = lin2s(role);
  ink = over(ink, strong, 0.55 * box(p, vec2(64.0, 72.0), vec2(286.0, 92.0), 5.0));
  ink = over(ink, muted, 0.4 * box(p, vec2(846.0, 74.0), vec2(936.0, 84.0), 3.0));
  float bar = box(p, vec2(810.0, 75.0), vec2(834.0, 83.0), 0.5);
  ink = over(ink, roleS, bar);
  foil = bar;
  float tile = v_meta.y;
  vec2 q = (p - vec2(64.0, 168.0)) / 84.0;
  if (tile >= 0.0 && q.x >= 0.0 && q.y >= 0.0 && q.x <= 1.0 && q.y <= 1.0) {
    vec2 cell = vec2(mod(tile, u_avatarGrid.x), floor(tile / u_avatarGrid.x));
    vec2 uv = (cell + clamp(q, 0.02, 0.98)) / u_avatarGrid;
    vec3 a = lin2s(texture(u_avatars, uv).rgb);
    float m = box(p, vec2(64.0, 168.0), vec2(148.0, 252.0), 10.0);
    ink = over(ink, a, m);
  } else {
    ink = over(ink, vec3(0.086, 0.11, 0.141), box(p, vec2(64.0, 168.0), vec2(148.0, 252.0), 10.0));
  }
  ink = over(ink, muted * 0.8, 0.6 * box(p, vec2(64.0, 326.0), vec2(118.0, 352.0), 3.0));
  // the number, from the digit sheet
  float no = v_meta.z;
  for (int k = 0; k < 4; k++) {
    float x0 = 146.0 + float(k) * 34.0;
    vec2 r = (p - vec2(x0, 314.0)) / vec2(26.0, 42.0);
    if (r.x >= 0.0 && r.x <= 1.0 && r.y >= 0.0 && r.y <= 1.0) {
      float d = mod(floor(no / pow(10.0, float(3 - k)) + 0.001), 10.0);
      float g = texture(u_digits, vec2((d + r.x) / 10.0, r.y)).a;
      ink = over(ink, strong, g);
      foil = max(foil, g * 0.7);
    }
  }
  float nameW = clamp(v_color.a * 0.0 + v_meta.w, 80.0, 872.0);
  ink = over(ink, strong, 0.88 * box(p, vec2(64.0, 398.0), vec2(64.0 + nameW, 434.0), 6.0));
  ink = over(ink, roleS, 0.75 * box(p, vec2(64.0, 452.0), vec2(330.0, 471.0), 4.0));
  ink = over(ink, border, box(p, vec2(64.0, 507.5), vec2(936.0, 508.6), 0.0));
  ink = over(ink, strong * 0.85, 0.5 * box(p, vec2(64.0, 534.0), vec2(196.0, 552.0), 3.0));
  ink = over(ink, strong * 0.85, 0.5 * box(p, vec2(242.0, 534.0), vec2(290.0, 552.0), 3.0));
  ink = over(ink, strong * 0.85, 0.5 * box(p, vec2(370.0, 534.0), vec2(430.0, 552.0), 3.0));
  ink = over(ink, muted, 0.45 * box(p, vec2(800.0, 535.0), vec2(936.0, 551.0), 3.0));
  return ink;
}

// the back from afar: the release stripe, and its lines greeked
vec4 farBack(vec2 p, vec3 role, out float foil) {
  vec4 ink = vec4(0.0);
  foil = 0.0;
  vec3 inset = vec3(0.024, 0.031, 0.043);
  vec3 strong = vec3(0.965, 0.973, 0.98);
  vec3 subtle = vec3(0.463, 0.51, 0.561);
  vec3 bstrong = vec3(0.192, 0.231, 0.275);
  vec3 roleS = lin2s(role);
  ink = over(ink, inset, box(p, vec2(-10.0, 56.0), vec2(1010.0, 140.0), 0.0));
  float n = max(u_releaseCount, 1.0);
  float stepw = 872.0 / n;
  float i = floor((p.x - 64.0) / stepw);
  if (i >= 0.0 && i < n) {
    float local = p.x - 64.0 - i * stepw;
    float bw = max(stepw * 0.5, 1.4);
    float fw = max(fwidth(p.x), 1e-3);
    float cover = 1.0 - smoothstep(bw * 0.5 - fw, bw * 0.5 + fw, abs(local - stepw * 0.5));
    cover = mix(cover, bw / stepw, smoothstep(0.6, 2.0, fw / bw));
    float r = texelFetch(u_releases, ivec2(int(i), int(v_meta.x)), 0).r;
    if (r > 0.25) {
      float tall = step(74.0, p.y) * step(p.y, 122.0);
      bool first = r > 0.75;
      ink = over(ink, first ? roleS : strong, cover * tall);
      foil = cover * tall * (first ? 1.0 : 0.6);
    } else {
      float low = step(108.0, p.y) * step(p.y, 122.0);
      ink = over(ink, bstrong, cover * low);
    }
  }
  ink = over(ink, roleS, box(p, vec2(64.0, 227.0), vec2(88.0, 235.0), 0.5));
  ink = over(ink, subtle, 0.6 * box(p, vec2(100.0, 225.0), vec2(250.0, 237.0), 3.0));
  for (int k = 0; k < 4; k++) {
    float y = 270.0 + float(k) * 44.0;
    float w = 380.0 + 260.0 * fract(sin(v_meta.x * 12.9898 + float(k) * 78.233) * 43758.5453);
    ink = over(ink, subtle, 0.55 * box(p, vec2(64.0, y), vec2(110.0, y + 14.0), 3.0));
    ink = over(ink, strong * 0.8, 0.5 * box(p, vec2(184.0, y - 2.0), vec2(184.0 + w, y + 16.0), 4.0));
  }
  ink = over(ink, vec3(0.141, 0.173, 0.208), box(p, vec2(64.0, 547.5), vec2(936.0, 548.6), 0.0));
  ink = over(ink, subtle, 0.5 * box(p, vec2(64.0, 572.0), vec2(300.0, 586.0), 3.0));
  float hall = box(p, vec2(812.0, 575.0), vec2(842.0, 583.0), 0.5);
  ink = over(ink, strong, hall);
  foil = max(foil, hall);
  ink = over(ink, strong, 0.7 * box(p, vec2(856.0, 572.0), vec2(936.0, 586.0), 3.0));
  return ink;
}
#endif

void main() {
  vec2 p = v_uv * CARD;
  vec3 N = normalize(v_nrm);
  vec3 V = normalize(u_eye - v_world);
  vec3 L = normalize(u_light);
  vec3 role = srgb(v_color.rgb);
  float hover = v_state.x;
  float matched = v_state.y;
  float dim = v_state.z;
  float near = v_state.w;
  vec3 col;
  float ndv = clamp(dot(N, V), 0.0, 1.0);
  if (v_face > 1.5) {
    // the rim: dark metal that catches the light edge-on
    float fres = pow(1.0 - ndv, 3.0);
    vec3 R = reflect(-L, N);
    float spec = pow(max(dot(R, V), 0.0), 18.0);
    col = hex(36.0, 44.0, 53.0) * (0.25 + 0.75 * max(dot(N, L), 0.0)) + vec3(0.8, 0.85, 1.0) * spec * 0.7;
    col += role * (0.15 + fres * 0.5 + hover * 1.2 + matched * 0.8 + near * 1.1);
  } else {
    bool front = v_face < 0.5;
    vec2 huv = front ? v_uv : vec2(1.0 - v_uv.x, v_uv.y);
    vec3 s = bodyS(p);
    float h = heightAt(huv);
    float lines = contours(h, front, p);
    vec4 ink;
    float foil = 0.0;
    float glow = 0.0;
    // how much of the pointer's light falls on this face
    float glare = 0.0;
#ifdef HERO
    glare = u_glare.z * (front ? 1.0 - u_glare.w : u_glare.w);
    lines *= 1.0 - clamp(u_unfold * 1.6, 0.0, 1.0);
    if (u_inkReady > 0.5) {
      ink = front ? texture(u_ink, v_uv) : texture(u_inkBack, v_uv);
      vec4 m = front ? texture(u_mask, v_uv) : texture(u_maskBack, v_uv);
      foil = m.r;
      glow = m.g;
    } else {
      ink = vec4(0.0);
    }
    if (front) {
      float keep = 1.0 - smoothstep(0.0, 0.7, u_unfold);
      ink *= keep;
      foil *= keep;
    }
#else
    ink = front ? farFront(p, role, foil) : farBack(p, role, foil);
    if (front && v_lod.x >= 0.0) {
      vec4 near = texture(u_near, vec3(v_uv, v_lod.x));
      ink = mix(ink, near, v_lod.y);
      foil *= 1.0 - v_lod.y;
    }
#endif
    s = mix(s, vec3(0.906, 0.922, 0.941), lines);
    s = s * (1.0 - clamp(ink.a, 0.0, 1.0)) + ink.rgb;
    col = srgb(s);
    vec3 inkLin = ink.a > 0.001 ? srgb(ink.rgb / ink.a) : vec3(0.0);
    // a key light from above left, and a highlight drawn as a band: the
    // surface is brushed
    float ndl = max(dot(N, L), 0.0);
    col *= 0.72 + 0.4 * ndl;
    vec3 H = normalize(L + V);
    vec3 T = normalize(v_tan - N * dot(v_tan, N));
    float th = dot(H, T);
    float band = exp(-th * th / 0.014) * pow(max(dot(N, H), 0.0), 5.0);
    col += vec3(0.82, 0.88, 1.0) * band * 0.03;
    if (foil > 0.001) {
      // thin-film interference: the colour shifts with the angle of view
      float film = 1.8 * ndv + 0.9 * (v_uv.x * 0.8 + v_uv.y * 0.45) + 0.12 * sin(u_time * 0.6);
#ifdef HERO
      // and with where the pointer holds the light
      film += glare * ((u_glare.x / 1000.0 - 0.5) * 1.7 + (u_glare.y / 631.0 - 0.5) * 0.9);
#endif
      vec3 irid = 0.5 + 0.5 * cos(6.2831 * (film + vec3(0.0, 0.33, 0.67)));
      float spec = pow(max(dot(reflect(-L, N), V), 0.0), 10.0);
      float sheen = 0.45 + 3.2 * band + 1.4 * spec + 0.9 * glare;
      col = mix(col, srgb(irid) * sheen * 0.9 + inkLin * 0.3, clamp(foil, 0.0, 1.0) * 0.85);
      vec2 cell = floor(v_uv * vec2(420.0, 265.0));
      float s = hash12(cell);
      float twinkle = smoothstep(0.975, 1.0, s) * pow(0.5 + 0.5 * sin(u_time * 2.0 + s * 60.0 + dot(V, vec3(13.0, 7.0, 5.0))), 6.0);
      col += vec3(1.0, 0.97, 0.92) * twinkle * foil * (1.2 + 6.0 * band);
    }
    col += inkLin * glow * 0.25;
#ifdef HERO
    if (glare > 0.001) {
      // the light itself, soft and warm where the pointer is, and a faint
      // rainbow laminate around it that slides as the pointer does
      vec2 dg = (p - u_glare.xy) / 1000.0;
      float r2 = dot(dg, dg);
      col += vec3(1.0, 0.97, 0.92) * exp(-r2 / 0.016) * 0.17 * glare;
      float bands = (p.x * 0.8 + p.y * 0.55) / 1000.0 + u_glare.x / 1000.0 * 1.4 - u_glare.y / 631.0 * 0.6;
      vec3 holo = 0.5 + 0.5 * cos(6.2831 * (bands * 2.2 + vec3(0.0, 0.33, 0.67)));
      col += srgb(holo) * exp(-r2 / 0.09) * 0.05 * glare;
    }
    float lit = u_spotOn.x * (front ? 1.0 - u_spotOn.y : u_spotOn.y);
    if (lit > 0.001) {
      // the part under the pointer, ringed in the card's colour
      vec2 c = u_spot.xy + u_spot.zw * 0.5;
      float d = sdRoundRect(p - c, u_spot.zw * 0.5 + 4.0, 9.0);
      float w = max(fwidth(d), 0.6);
      float ring = 1.0 - smoothstep(0.0, 1.6 * w + 1.0, abs(d));
      float inside = 1.0 - smoothstep(-w, w, d);
      float pulse = 0.82 + 0.18 * sin(u_time * 5.0);
      col += (role * 1.6 + vec3(0.12)) * ring * pulse * lit;
      col += (role * 0.35 + vec3(0.03)) * inside * lit;
    }
#endif
#ifndef HERO
    // the galaxy's heart lights the cards nearest it
    float toCore = length(v_world - vec3(0.0, 0.4, 0.0));
    col += vec3(1.0, 0.78, 0.55) * exp(-toCore / 3.5) * u_coreLight * (0.35 + 0.65 * ndv);
    // and the mouse carries a cool light of its own
    if (u_cursor.w > 0.001) {
      vec3 dc = v_world - u_cursor.xyz;
      float cl = u_cursor.w * exp(-dot(dc, dc) / 40.0);
      col += vec3(0.5, 0.66, 1.0) * cl * (0.25 + 0.5 * ndv) * 0.6;
    }
#endif
    // the edge glows in the colour of their title, a little more the more
    // they did; much more under the pointer or when the search finds them
    float edge = sdRoundRect(p - CARD * 0.5, CARD * 0.5, 32.0);
    float rim = exp(edge / max(9.0, 1.6 * fwidth(edge)));
    float pulse = 0.75 + 0.25 * sin(u_time * 3.5);
    float weight = v_color.a;
#ifdef HERO
    col += role * rim * (0.02 + 0.1 * weight);
#else
    col += role * rim * (0.05 + 0.45 * weight * weight + hover * 2.6 + matched * 1.6 * pulse + near * 1.6);
#endif
  }
  col *= 1.0 + 0.22 * hover + 0.18 * near;
  float lum = dot(col, vec3(0.2126, 0.7152, 0.0722));
  col = mix(col, vec3(lum * 0.16), clamp(dim, 0.0, 1.0));
  float dist = distance(u_eye, v_world);
  float fog = 1.0 - exp(-u_fogDensity * dist * dist);
  col = mix(col, u_fog, clamp(fog, 0.0, 0.94));
  o_color = vec4(col, 1.0);
}
"#;

// ---------------------------------------------------------------- terrain

pub const TERRAIN_VS: &str = r#"
layout(location = 0) in vec3 a_grid;
layout(location = 1) in vec2 a_side;
uniform mat4 u_model;
uniform mat4 u_viewProj;
uniform sampler2D u_height;
uniform float u_relief;
uniform float u_rise;
uniform vec2 u_origin;
uniform float u_base;
out vec3 v_world;
out vec3 v_nrm;
out vec2 v_uv;
out float v_h;
out float v_z;
out float v_front;
flat out float v_kind;

// heights sharpen towards the summits, as worn land does
float hAt(vec2 uv) { return pow(textureLod(u_height, clamp(uv, 0.0, 1.0), 0.0).r, 1.35); }
float reach(vec2 uv) { return distance(uv * vec2(1.0, 0.631), u_origin * vec2(1.0, 0.631)); }
float riseAt(float d) { return smoothstep(0.0, 1.0, clamp(u_rise * 2.2 - d * 1.15, 0.0, 1.0)); }

void main() {
  vec2 uv = a_grid.xy;
  float kind = a_grid.z;
  float d = reach(uv);
  float r = riseAt(d);
  float h = hAt(uv);
  float z = h * u_relief * r;
  float lz = kind > 1.5 ? 0.0 : z;
  vec3 local = vec3(uv.x - 0.5, (0.5 - uv.y) * 0.631, u_base + lz);
  vec3 n;
  if (kind < 0.5) {
    float e = 1.0 / 260.0;
    float dx = (hAt(uv + vec2(e, 0.0)) - hAt(uv - vec2(e, 0.0))) * u_relief * r / (2.0 * e);
    float dy = (hAt(uv + vec2(0.0, e)) - hAt(uv - vec2(0.0, e))) * u_relief * r / (2.0 * e * 0.631);
    n = normalize(vec3(-dx, dy, 1.0));
  } else {
    n = normalize(vec3(a_side, 0.0));
  }
  vec4 w = u_model * vec4(local, 1.0);
  v_world = w.xyz;
  v_nrm = normalize(mat3(u_model) * n);
  v_uv = uv;
  v_h = h;
  v_z = lz;
  // the wave of the rising: where it is passing now
  v_front = exp(-pow((u_rise * 2.2 - d * 1.15 - 0.25) * 5.0, 2.0)) * (1.0 - smoothstep(0.85, 1.0, u_rise));
  v_kind = kind;
  gl_Position = u_viewProj * w;
}
"#;

pub const TERRAIN_FS: &str = r#"
in vec3 v_world;
in vec3 v_nrm;
in vec2 v_uv;
in float v_h;
in float v_z;
in float v_front;
flat in float v_kind;
uniform vec3 u_eye;
uniform vec3 u_light;
uniform vec3 u_role;
uniform float u_relief;
uniform float u_rise;
uniform float u_time;
uniform vec4 u_strata[8];
uniform int u_strataCount;
uniform vec3 u_up;
out vec4 o_color;

// the ramp of the project's colours: ink at sea level, blue up the
// slopes, its light blue on the heights, white at the summits
vec3 ramp(float h) {
  vec3 c0 = hex(11.0, 16.0, 30.0);
  vec3 c1 = hex(18.0, 36.0, 86.0);
  vec3 c2 = hex(30.0, 84.0, 224.0);
  vec3 c3 = hex(133.0, 169.0, 255.0);
  vec3 c4 = hex(240.0, 245.0, 255.0);
  if (h < 0.25) return mix(c0, c1, h / 0.25);
  if (h < 0.55) return mix(c1, c2, (h - 0.25) / 0.3);
  if (h < 0.82) return mix(c2, c3, (h - 0.55) / 0.27);
  return mix(c3, c4, (h - 0.82) / 0.18);
}

void main() {
  vec3 N = normalize(v_nrm);
  vec3 V = normalize(u_eye - v_world);
  vec3 L = normalize(u_light);
  vec3 col;
  float awake = smoothstep(0.0, 0.6, u_rise);
  if (v_kind < 0.5) {
    vec2 p = v_uv * CARD;
    if (sdRoundRect(p - CARD * 0.5, CARD * 0.5 - 4.0, 28.0) > 0.0) discard;
    float h = v_h;
    vec3 base = ramp(h);
    // the slope darkens, the sun picks out the faces turned to it
    float ndl = max(dot(N, L), 0.0);
    float sky = 0.55 + 0.45 * clamp(dot(N, u_up), 0.0, 1.0);
    col = base * (0.22 + 1.05 * ndl * ndl + 0.18 * sky);
    // contour lines glow: every fifth brighter, all brighter higher up
    float l = h * 32.0;
    float w = max(fwidth(l), 1e-4);
    float f = abs(fract(l + 0.5) - 0.5);
    float idx = floor(l + 0.5);
    bool major = mod(idx, 5.0) < 0.5;
    float line = 1.0 - smoothstep(0.0, (major ? 1.7 : 1.0) * w, f);
    line *= 1.0 - smoothstep(0.35, 0.9, w);
    vec3 ink = mix(hex(110.0, 150.0, 255.0), vec3(1.0), smoothstep(0.55, 1.0, h));
    col += ink * line * (major ? 0.9 : 0.28) * (0.4 + 0.6 * awake);
    // the card's blueprint grid, still drawn across the land
    vec2 g = abs(fract(p / 44.0 + 0.5) - 0.5) * 44.0;
    vec2 gw = max(fwidth(p), vec2(1e-3));
    float grid = (1.0 - min(min(g.x / gw.x, g.y / gw.y), 1.0)) * (1.0 - smoothstep(0.6, 2.5, max(gw.x, gw.y)));
    col += hex(120.0, 150.0, 230.0) * grid * 0.05 * awake;
    float fres = pow(1.0 - max(dot(N, V), 0.0), 4.0);
    col += u_role * fres * 0.25 * awake;
    // the summits shine, and the wave of the rising runs over the land
    col += hex(210.0, 225.0, 255.0) * smoothstep(0.93, 1.0, h) * 0.9 * awake;
    col += u_role * v_front * (0.35 + 1.2 * line);
    col = mix(hex(17.0, 22.0, 28.0) * (0.4 + 0.6 * ndl), col, awake);
  } else {
    // the cut side: one stratum per area they worked in, the largest deepest
    float f = clamp(v_z / max(u_relief, 1e-4), 0.0, 1.0);
    vec3 c = hex(22.0, 28.0, 36.0);
    float edge = 0.0;
    for (int i = 0; i < 8; i++) {
      if (i >= u_strataCount) break;
      vec4 s = u_strata[i];
      float lo = i == 0 ? 0.0 : u_strata[i - 1].a;
      if (f >= lo && f <= s.a) {
        c = srgb(s.rgb) * 0.5;
        float d = min(f - lo, s.a - f) * u_relief;
        edge = 1.0 - smoothstep(0.0, 0.002, d);
      }
    }
    float ndl = max(dot(N, L), 0.0);
    col = c * (0.3 + 0.8 * ndl);
    col += vec3(0.9, 0.95, 1.0) * edge * 0.3;
    col *= 0.9 + 0.1 * sin(v_z * 1100.0);
  }
  o_color = vec4(col, 1.0);
}
"#;

// ----------------------------------------------------------- release ring

pub const RING_VS: &str = r#"
layout(location = 0) in vec3 a_pos;
layout(location = 1) in vec3 a_nrm;
layout(location = 2) in vec4 i_bar;
uniform mat4 u_model;
uniform mat4 u_viewProj;
uniform float u_radius;
uniform float u_rise;
uniform float u_time;
uniform float u_count;
uniform float u_base;
out vec3 v_world;
out vec3 v_nrm;
out float v_kind;
out float v_up;

void main() {
  float a = i_bar.x;
  float stagger = clamp(u_rise * 2.2 - 0.4 - i_bar.w / max(u_count, 1.0) * 0.8, 0.0, 1.0);
  float height = i_bar.y * smoothstep(0.0, 1.0, stagger);
  vec2 dir = vec2(cos(a), sin(a));
  vec2 tan_ = vec2(-dir.y, dir.x);
  float width = 6.2831 * u_radius / max(u_count, 1.0) * 0.55;
  vec2 xy = dir * (u_radius + a_pos.x * 0.006) + tan_ * (a_pos.y * width);
  vec3 local = vec3(xy, u_base + a_pos.z * height);
  vec3 n = vec3(dir * a_nrm.x + tan_ * a_nrm.y, a_nrm.z);
  vec4 w = u_model * vec4(local, 1.0);
  v_world = w.xyz;
  v_nrm = normalize(mat3(u_model) * n);
  v_kind = i_bar.z;
  v_up = a_pos.z;
  gl_Position = u_viewProj * w;
}
"#;

pub const RING_FS: &str = r#"
in vec3 v_world;
in vec3 v_nrm;
in float v_kind;
in float v_up;
uniform vec3 u_eye;
uniform vec3 u_light;
uniform vec3 u_role;
uniform float u_rise;
out vec4 o_color;
void main() {
  vec3 N = normalize(v_nrm);
  vec3 V = normalize(u_eye - v_world);
  float fres = pow(1.0 - max(dot(N, V), 0.0), 2.0);
  float ndl = max(dot(N, normalize(u_light)), 0.0);
  vec3 c;
  if (v_kind > 1.5) c = u_role * (1.6 + 1.4 * v_up);
  else if (v_kind > 0.5) c = mix(vec3(0.75, 0.8, 0.9), u_role, 0.35) * (0.35 + 0.55 * v_up + 0.4 * ndl);
  else c = hex(49.0, 59.0, 70.0) * (0.5 + 0.5 * ndl);
  c *= 0.8 + 0.5 * fres;
  o_color = vec4(c * smoothstep(0.0, 0.3, u_rise), 1.0);
}
"#;

// ----------------------------------------------------------- summit beams

/// A thin beam of light standing on each named summit.
pub const BEAM_VS: &str = r#"
uniform mat4 u_model;
uniform mat4 u_viewProj;
uniform vec3 u_eye;
uniform vec4 u_beams[6];
uniform float u_rise;
uniform float u_width;
out vec2 v_q;
out float v_i;
void main() {
  vec2 corners[6] = vec2[6](vec2(-1.0, 0.0), vec2(1.0, 0.0), vec2(1.0, 1.0), vec2(-1.0, 0.0), vec2(1.0, 1.0), vec2(-1.0, 1.0));
  vec2 q = corners[gl_VertexID];
  vec4 b = u_beams[gl_InstanceID];
  vec3 base = (u_model * vec4(b.xy, b.z, 1.0)).xyz;
  vec3 up = normalize(mat3(u_model) * vec3(0.0, 0.0, 1.0));
  float len = length(mat3(u_model) * vec3(0.0, 0.0, 1.0));
  vec3 side = normalize(cross(up, u_eye - base));
  float height = b.w * len * smoothstep(0.35, 1.0, u_rise);
  vec3 p = base + side * q.x * u_width + up * q.y * height;
  v_q = q;
  v_i = float(gl_InstanceID);
  gl_Position = u_viewProj * vec4(p, 1.0);
}
"#;

pub const BEAM_FS: &str = r#"
in vec2 v_q;
in float v_i;
uniform vec3 u_role;
uniform float u_time;
out vec4 o_color;
void main() {
  float across = exp(-v_q.x * v_q.x * 6.0);
  float along = pow(1.0 - v_q.y, 1.6);
  float pulse = 0.8 + 0.2 * sin(u_time * 2.2 + v_i * 1.7 - v_q.y * 9.0);
  vec3 c = mix(u_role, vec3(1.0), 0.45) * across * along * pulse * 2.2;
  o_color = vec4(c, 1.0);
}
"#;

// ------------------------------------------------------- sky, floor, stars

pub const FULLSCREEN_VS: &str = r#"
out vec2 v_uv;
void main() {
  vec2 p = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));
  v_uv = p;
  gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
}
"#;

pub const SKY_FS: &str = r#"
in vec2 v_uv;
uniform mat4 u_invViewProj;
uniform float u_floor;
uniform float u_time;
uniform float u_recede;
// the mouse on the world, the shockwaves and their shape, the view's axes
uniform vec4 u_cursor;
uniform vec4 u_ripples[4];
uniform vec3 u_rippleShape;
uniform vec3 u_right;
uniform vec3 u_up;
uniform vec3 u_fwd;
// a shooting star the reader launched from the sky: where they pressed
// (xyz, from the eye) and how long ago (w, seconds; below zero for none)
uniform vec4 u_wish;
out vec4 o_color;

// a shockwave's height at a distance from where it started: a crest
// running outwards and dying away; `sharp` narrows the crest, not its fade
float crest(float d, float age, float sharp) {
  if (age < 0.0) return 0.0;
  float x = (d - u_rippleShape.x * age) / u_rippleShape.y;
  return exp(-x * x * sharp) * exp(-age * u_rippleShape.z);
}

float wave(float d, float age) {
  return crest(d, age, 1.0);
}

// one shooting star, `local` seconds into its `life`: its head runs from
// `a` along `dir`, a tail of light behind it
vec3 streak(vec3 rd, vec3 a, vec3 dir, float local, float life) {
  if (local < 0.0 || local > life) return vec3(0.0);
  vec3 nrm = cross(a, dir);
  float head = local / life * 0.5;
  float along = dot(rd - a, dir);
  float across = dot(rd, nrm);
  float seg = smoothstep(head - 0.18, head, along) * (1.0 - smoothstep(head, head + 0.003, along));
  float line = exp(-pow(across / 0.0014, 2.0));
  float shown = smoothstep(0.0, 0.12, local) * (1.0 - smoothstep(life * 0.55, life, local));
  return vec3(0.82, 0.9, 1.0) * line * seg * shown * 2.4 * step(0.0, dot(rd, a));
}

// now and then a shooting star crosses the upper part of the view, and one
// falls from wherever the sky is pressed
vec3 meteors(vec3 rd) {
  vec3 acc = vec3(0.0);
  for (int i = 0; i < 3; i++) {
    float fi = float(i);
    float period = 6.5 + 3.5 * fi;
    float t = u_time + fi * 4.3;
    float k = floor(t / period);
    float local = t - k * period;
    float life = 1.2;
    if (local > life) continue;
    float s1 = hash12(vec2(k, fi * 7.1 + 0.3));
    float s2 = hash12(vec2(fi * 3.3 + 0.7, k + 1.7));
    float s3 = hash12(vec2(k * 1.3 + 2.0, fi + 0.5));
    vec3 a = normalize(u_fwd + u_right * (s1 * 1.7 - 0.85) + u_up * (0.22 + 0.36 * s2));
    float ang = -0.35 - 0.5 * s3;
    vec3 dir = u_right * cos(ang) * (s1 > 0.5 ? -1.0 : 1.0) + u_up * sin(ang);
    dir = normalize(dir - a * dot(dir, a));
    acc += streak(rd, a, dir, local, life);
  }
  if (u_wish.w >= 0.0) {
    vec3 a = normalize(u_wish.xyz);
    // it falls away from the middle of the view, down and outwards
    float side = dot(a, u_right) >= 0.0 ? 1.0 : -1.0;
    vec3 dir = normalize(u_right * side * 0.8 - u_up * 0.6);
    dir = normalize(dir - a * dot(dir, a));
    // (1.6 s: the director's WISH_LIFE)
    acc += streak(rd, a, dir, u_wish.w, 1.6) * 1.5;
    // and the sky flashes where it was pressed
    float d = length(rd - a);
    acc += vec3(0.7, 0.82, 1.0) * exp(-d * d / 0.00012) * exp(-u_wish.w * 5.0) * 3.0;
  }
  return acc;
}

float noise3(vec3 p) {
  vec3 i = floor(p);
  vec3 f = fract(p);
  f = f * f * (3.0 - 2.0 * f);
  float n = 0.0;
  vec2 o = vec2(0.0, 1.0);
  float a = hash12(i.xy + i.z * 17.0);
  float b = hash12(i.xy + o.yx + i.z * 17.0);
  float c = hash12(i.xy + o.xy + i.z * 17.0);
  float d = hash12(i.xy + o.yy + i.z * 17.0);
  float e = hash12(i.xy + (i.z + 1.0) * 17.0);
  float g = hash12(i.xy + o.yx + (i.z + 1.0) * 17.0);
  float h = hash12(i.xy + o.xy + (i.z + 1.0) * 17.0);
  float k = hash12(i.xy + o.yy + (i.z + 1.0) * 17.0);
  return mix(mix(mix(a, b, f.x), mix(c, d, f.x), f.y), mix(mix(e, g, f.x), mix(h, k, f.x), f.y), f.z);
}
float fbm3(vec3 p) {
  float s = 0.0;
  float a = 0.5;
  for (int i = 0; i < 4; i++) {
    s += a * noise3(p);
    p = p * 2.03 + 11.7;
    a *= 0.5;
  }
  return s;
}

void main() {
  vec2 ndc = v_uv * 2.0 - 1.0;
  vec4 a = u_invViewProj * vec4(ndc, -1.0, 1.0);
  vec4 b = u_invViewProj * vec4(ndc, 1.0, 1.0);
  vec3 ro = a.xyz / a.w;
  vec3 rd = normalize(b.xyz / b.w - ro);
  float up = rd.y;
  vec3 zenith = hex(5.0, 7.0, 11.0);
  vec3 horizon = hex(14.0, 21.0, 36.0);
  vec3 col = mix(horizon, zenith, smoothstep(-0.05, 0.6, up));
  float n1 = fbm3(rd * 2.2 + vec3(0.0, 0.0, u_time * 0.003));
  float n2 = fbm3(rd * 4.1 + vec3(5.2, 1.3, -u_time * 0.002));
  float band = exp(-pow((rd.y - 0.15 + 0.25 * rd.x) * 2.4, 2.0));
  col += hex(44.0, 99.0, 245.0) * pow(n1, 3.0) * 0.09 * (0.4 + band);
  col += hex(120.0, 80.0, 220.0) * pow(n2, 4.0) * 0.06 * band;
  col += hex(30.0, 50.0, 110.0) * band * 0.025;
  float t = (u_floor - ro.y) / rd.y;
  if (rd.y < -0.0005 && t > 0.0) {
    vec3 hit = ro + rd * t;
    vec2 g = hit.xz;
    vec2 fw = max(fwidth(g), vec2(1e-4));
    vec2 m1 = abs(fract(g + 0.5) - 0.5) / fw;
    vec2 m5 = abs(fract(g / 5.0 + 0.5) - 0.5) / (fw / 5.0);
    float minor = (1.0 - min(min(m1.x, m1.y), 1.0)) * (1.0 - smoothstep(0.15, 0.6, max(fw.x, fw.y)));
    float major = (1.0 - min(min(m5.x, m5.y) / 1.5, 1.0)) * (1.0 - smoothstep(0.6, 3.0, max(fw.x, fw.y)));
    float fade = exp(-t * 0.018) * smoothstep(0.0, 0.08, -rd.y);
    float pool = exp(-dot(hit.xz, hit.xz) * 0.0025);
    vec3 ground = mix(horizon, hex(8.0, 11.0, 16.0), fade);
    col = mix(col, ground, smoothstep(0.0, 0.04, -rd.y));
    vec3 accent = hex(83.0, 132.0, 255.0);
    col += accent * (minor * 0.05 + major * 0.16) * fade * (0.55 + 0.9 * pool) * (1.0 - 0.6 * u_recede);
    col += accent * pool * fade * 0.025;
    // the mouse's light falls on the floor straight below it
    if (u_cursor.w > 0.001) {
      vec2 dc = hit.xz - u_cursor.xz;
      float cg = u_cursor.w * exp(-dot(dc, dc) / 90.0);
      col += accent * cg * fade * (0.05 + minor * 0.35 + major * 0.7);
    }
    // and the shockwaves run across it: a swell that lights the grid, led
    // by a thin hot edge that blooms
    for (int k = 0; k < 4; k++) {
      vec4 rp = u_ripples[k];
      float d = length(hit.xz - rp.xz);
      float wv = wave(d, rp.w);
      float edge = crest(d - 0.35 * u_rippleShape.y, rp.w, 6.0);
      float reach = smoothstep(0.0, 0.08, -rd.y) * exp(-t * 0.008);
      col += accent * wv * reach * (0.3 + minor * 0.9 + major * 1.6);
      col += vec3(0.75, 0.85, 1.0) * edge * reach * 1.1;
    }
  }
  col += meteors(rd) * (1.0 - 0.7 * u_recede);
  o_color = vec4(col, 1.0);
}
"#;

pub const STARS_VS: &str = r#"
layout(location = 0) in vec4 a_star;
layout(location = 1) in vec2 a_seed;
uniform mat4 u_viewProj;
uniform vec3 u_eye;
uniform float u_time;
uniform float u_px;
// the direction of the mouse from the eye, and how strongly it is there
uniform vec4 u_cursorDir;
out float v_bright;
out vec3 v_tint;
void main() {
  vec3 p = u_eye + a_star.xyz * 300.0;
  vec4 c = u_viewProj * vec4(p, 1.0);
  gl_Position = vec4(c.xy, c.w * 0.99999, c.w);
  float tw = 0.6 + 0.4 * sin(u_time * (0.7 + a_seed.x * 2.5) + a_seed.y * 50.0);
  // the stars by the mouse flare up
  float by = u_cursorDir.w * smoothstep(0.99, 1.0, dot(normalize(a_star.xyz), u_cursorDir.xyz));
  gl_PointSize = max(1.0, a_star.w * u_px * (0.8 + 0.2 * tw) * (1.0 + 1.6 * by));
  v_bright = tw * (0.35 + 0.65 * a_seed.y) * (1.0 + 3.0 * by);
  v_tint = mix(vec3(0.75, 0.85, 1.0), vec3(1.0, 0.92, 0.85), a_seed.x);
}
"#;

pub const STARS_FS: &str = r#"
in float v_bright;
in vec3 v_tint;
out vec4 o_color;
void main() {
  vec2 d = gl_PointCoord - 0.5;
  float r2 = dot(d, d) * 4.0;
  float a = exp(-r2 * 5.0) + 0.25 * exp(-r2 * 1.2);
  o_color = vec4(v_tint * a * v_bright * 0.9, 1.0);
}
"#;

// ------------------------------------------------------------ card halos

/// A soft glow behind every card in the colour of its title: from afar the
/// crowd reads as stars of their kinds.
pub const HALO_VS: &str = r#"
layout(location = 4) in vec4 i_pos;
layout(location = 6) in vec4 i_state;
layout(location = 8) in vec4 i_color;
uniform mat4 u_viewProj;
uniform vec3 u_eye;
uniform vec3 u_right;
uniform vec3 u_up;
uniform float u_strength;
out vec2 v_q;
out vec3 v_color;
out float v_a;
void main() {
  vec2 corners[6] = vec2[6](vec2(-1.0, -1.0), vec2(1.0, -1.0), vec2(1.0, 1.0), vec2(-1.0, -1.0), vec2(1.0, 1.0), vec2(-1.0, 1.0));
  vec2 q = corners[gl_VertexID];
  v_q = q;
  vec3 c = i_pos.xyz;
  vec3 back = normalize(c - u_eye);
  float near = i_state.w;
  float size = i_pos.w * (1.05 + 0.5 * i_color.a) * (1.0 + 0.3 * near);
  vec3 p = c + back * 0.08 + (u_right * q.x * 1.25 + u_up * q.y) * size;
  gl_Position = u_viewProj * vec4(p, 1.0);
  if (i_pos.w <= 0.0) gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
  v_color = pow(i_color.rgb, vec3(2.2));
  float hover = i_state.x;
  float matched = i_state.y;
  float dim = i_state.z;
  v_a = u_strength * (0.25 + 0.95 * i_color.a * i_color.a + 1.2 * hover + 1.4 * matched + 1.5 * near) * (1.0 - 0.9 * dim);
}
"#;

pub const HALO_FS: &str = r#"
in vec2 v_q;
in vec3 v_color;
in float v_a;
out vec4 o_color;
void main() {
  vec2 q = v_q * vec2(1.0, 1.25);
  float d2 = dot(q, q);
  float a = exp(-d2 * 3.2) * 0.8 + exp(-d2 * 12.0) * 0.5;
  o_color = vec4(v_color * a * v_a, 1.0);
}
"#;

// ---------------------------------------------------------- galaxy dust

pub const DUST_VS: &str = r#"
layout(location = 0) in vec3 a_dust;
layout(location = 1) in vec2 a_seed;
uniform mat4 u_viewProj;
uniform float u_time;
uniform float u_radius;
uniform float u_spread;
uniform float u_alpha;
uniform float u_pxScale;
uniform float u_arms;
uniform float u_speed;
// how much faster than the arms the dust turns, towards the heart
uniform float u_flow;
uniform vec4 u_cursor;
uniform vec4 u_ripples[4];
uniform vec3 u_rippleShape;
out vec3 v_color;
out float v_alpha;

float armPhase(float r) { return 2.4 * log(1.0 + r / 4.0); }

float wave(float d, float age) {
  if (age < 0.0) return 0.0;
  float x = (d - u_rippleShape.x * age) / u_rippleShape.y;
  return exp(-x * x) * exp(-age * u_rippleShape.z);
}

void main() {
  float r = u_radius * 1.16 * sqrt(a_dust.x) * mix(0.03, 1.0, u_spread);
  float th0 = a_dust.y * 6.2831853;
  // each mote orbits faster than the arms, the more so nearer the heart:
  // it streams through them while they keep their shape
  float thp = th0 + u_flow / (r + 2.0) * u_time;
  float phase = u_arms * (thp - armPhase(r));
  // the dust gathers harder than the cards: crisp arms, dark lanes between
  float th = thp - 0.9 * sin(phase) / u_arms + u_speed * u_time + (a_seed.x - 0.5) * 0.05;
  float arm = pow(0.5 + 0.5 * cos(phase), 3.0);
  float thick = 0.3 + 2.4 * exp(-r / 4.0);
  float y = (a_dust.z - 0.5) * thick * 1.5 + 0.6 * pow(r / u_radius, 2.0) * sin(th * 2.0 + 0.4);
  vec3 p = vec3(r * cos(th), y, r * sin(th));
  // the mouse stirs a whirlpool into the disk
  float stir = 0.0;
  if (u_cursor.w > 0.001) {
    vec2 rel = p.xz - u_cursor.xz;
    float reach = 5.0 + 0.1 * u_radius;
    stir = u_cursor.w * exp(-dot(rel, rel) / (reach * reach));
    float a = 1.7 * stir * (0.85 + 0.3 * a_seed.x);
    float ca = cos(a);
    float sa = sin(a);
    rel = vec2(ca * rel.x - sa * rel.y, sa * rel.x + ca * rel.y) * (1.0 - 0.35 * stir);
    p.xz = u_cursor.xz + rel;
    p.y += stir * (0.5 + 1.4 * a_seed.y);
  }
  // the shockwaves lift what they pass
  float crest = 0.0;
  for (int k = 0; k < 4; k++) {
    vec4 rp = u_ripples[k];
    float wv = wave(length(p.xz - rp.xz), rp.w);
    crest += wv;
    p.y += 1.3 * wv * (0.6 + 0.8 * a_seed.x);
  }
  vec4 clip = u_viewProj * vec4(p, 1.0);
  gl_Position = clip;
  float core = exp(-r / 3.2);
  float knot = step(0.985, a_seed.y) * arm;
  float size = 0.09 + 0.22 * pow(a_seed.x, 6.0) + knot * 0.25 + core * 0.12;
  size *= 1.0 + 0.7 * stir + 0.6 * crest;
  gl_PointSize = clamp(size * u_pxScale / max(clip.w, 0.1), 1.0, 16.0);
  vec3 blue = vec3(0.32, 0.5, 1.0);
  vec3 violet = vec3(0.55, 0.38, 1.0);
  vec3 cyan = vec3(0.35, 0.85, 1.0);
  vec3 c = mix(blue, mix(violet, cyan, step(0.6, a_seed.y)), fract(a_seed.y * 7.13));
  c = mix(c, vec3(1.0, 0.82, 0.6), core);
  c = mix(c, vec3(1.0, 0.42, 0.75), knot);
  c = mix(c, vec3(0.75, 0.9, 1.0), clamp(stir * 0.8 + crest * 0.6, 0.0, 0.8));
  float edge = 1.0 - smoothstep(0.75, 1.0, r / (u_radius * 1.16));
  v_color = c;
  v_alpha = u_alpha * edge * (0.06 + 0.5 * arm + 1.2 * core + 2.5 * knot) * (0.6 + 0.8 * a_seed.x)
    * (1.0 + 2.2 * stir + 2.5 * crest);
}
"#;

pub const DUST_FS: &str = r#"
in vec3 v_color;
in float v_alpha;
out vec4 o_color;
void main() {
  vec2 d = gl_PointCoord - 0.5;
  float a = exp(-dot(d, d) * 16.0);
  o_color = vec4(v_color * a * v_alpha, 1.0);
}
"#;

/// The galaxy's heart: a glow facing the camera, at the centre.
pub const CORE_VS: &str = r#"
uniform mat4 u_viewProj;
uniform vec3 u_right;
uniform vec3 u_up;
uniform float u_size;
out vec2 v_q;
void main() {
  vec2 corners[6] = vec2[6](vec2(-1.0, -1.0), vec2(1.0, -1.0), vec2(1.0, 1.0), vec2(-1.0, -1.0), vec2(1.0, 1.0), vec2(-1.0, 1.0));
  vec2 q = corners[gl_VertexID];
  v_q = q;
  vec3 p = vec3(0.0, 0.4, 0.0) + (u_right * q.x + u_up * q.y) * u_size;
  gl_Position = u_viewProj * vec4(p, 1.0);
}
"#;

pub const CORE_FS: &str = r#"
in vec2 v_q;
uniform float u_alpha;
uniform float u_time;
out vec4 o_color;
void main() {
  float d2 = dot(v_q, v_q);
  float hot = exp(-d2 * 60.0) * 2.2;
  float warm = exp(-d2 * 9.0) * 0.55;
  float haze = exp(-d2 * 2.6) * 0.12;
  vec3 c = vec3(1.0, 0.9, 0.78) * hot + vec3(1.0, 0.74, 0.5) * warm + vec3(0.45, 0.5, 1.0) * haze;
  // a two-armed swirl turning in the glow, and a slow breath
  float ang = atan(v_q.y, v_q.x);
  float rr = length(v_q);
  float swirl = 0.5 + 0.5 * cos(2.0 * ang + 9.0 * log(rr + 0.04) - u_time * 1.6);
  c *= 1.0 + 0.5 * swirl * exp(-d2 * 7.0) * (1.0 - exp(-d2 * 150.0));
  c *= 0.9 + 0.1 * sin(u_time * 0.9);
  o_color = vec4(c * u_alpha, 1.0);
}
"#;

/// Sparks shed by the mouse over the galaxy.
pub const SPARK_VS: &str = r#"
layout(location = 0) in vec4 a_spark;
layout(location = 1) in float a_seed;
uniform mat4 u_viewProj;
uniform float u_pxScale;
out float v_life;
out vec3 v_color;
void main() {
  vec4 clip = u_viewProj * vec4(a_spark.xyz, 1.0);
  gl_Position = clip;
  float life = a_spark.w;
  gl_PointSize = clamp((0.1 + 0.26 * a_seed) * (0.4 + 0.6 * life) * u_pxScale / max(clip.w, 0.1), 1.0, 18.0);
  v_life = life;
  v_color = mix(vec3(0.45, 0.66, 1.0), vec3(1.0, 0.62, 0.92), a_seed);
}
"#;

pub const SPARK_FS: &str = r#"
in float v_life;
in vec3 v_color;
out vec4 o_color;
void main() {
  vec2 d = gl_PointCoord - 0.5;
  float a = exp(-dot(d, d) * 14.0);
  o_color = vec4(v_color * a * v_life * v_life * 2.6, 1.0);
}
"#;

// ------------------------------------------------------------------- post

/// Downsampling with the 13-tap filter of Jimenez (2014); the first pass
/// also keeps only what is bright, weighted against fireflies.
pub const DOWN_FS: &str = r#"
in vec2 v_uv;
uniform sampler2D u_src;
uniform vec2 u_texel;
uniform float u_threshold;
uniform float u_first;
out vec4 o_color;
vec3 tap(vec2 o) { return texture(u_src, v_uv + o * u_texel).rgb; }
float luma(vec3 c) { return dot(c, vec3(0.2126, 0.7152, 0.0722)); }
vec3 karis(vec3 c) { return c / (1.0 + luma(c)); }
void main() {
  vec3 a = tap(vec2(-2.0, 2.0)), b = tap(vec2(0.0, 2.0)), c = tap(vec2(2.0, 2.0));
  vec3 d = tap(vec2(-2.0, 0.0)), e = tap(vec2(0.0, 0.0)), f = tap(vec2(2.0, 0.0));
  vec3 g = tap(vec2(-2.0, -2.0)), h = tap(vec2(0.0, -2.0)), i = tap(vec2(2.0, -2.0));
  vec3 j = tap(vec2(-1.0, 1.0)), k = tap(vec2(1.0, 1.0)), l = tap(vec2(-1.0, -1.0)), m = tap(vec2(1.0, -1.0));
  vec3 col;
  if (u_first > 0.5) {
    vec3 g0 = karis((a + b + d + e) * 0.25);
    vec3 g1 = karis((b + c + e + f) * 0.25);
    vec3 g2 = karis((d + e + g + h) * 0.25);
    vec3 g3 = karis((e + f + h + i) * 0.25);
    vec3 g4 = karis((j + k + l + m) * 0.25);
    col = (g0 + g1 + g2 + g3) * 0.125 + g4 * 0.5;
    col /= max(1.0 - luma(col), 0.05);
    float br = max(col.r, max(col.g, col.b));
    float knee = u_threshold * 0.6;
    float soft = clamp(br - u_threshold + knee, 0.0, 2.0 * knee);
    soft = soft * soft / (4.0 * knee + 1e-4);
    col *= max(soft, br - u_threshold) / max(br, 1e-4);
  } else {
    col = e * 0.125 + (a + c + g + i) * 0.03125 + (b + d + f + h) * 0.0625 + (j + k + l + m) * 0.125;
  }
  o_color = vec4(max(col, vec3(0.0)), 1.0);
}
"#;

/// Upsampling with a 3×3 tent, added onto the level above.
pub const UP_FS: &str = r#"
in vec2 v_uv;
uniform sampler2D u_src;
uniform vec2 u_texel;
uniform float u_radius;
out vec4 o_color;
void main() {
  vec2 r = u_texel * u_radius;
  vec3 c = texture(u_src, v_uv).rgb * 4.0;
  c += (texture(u_src, v_uv + vec2(-r.x, 0.0)).rgb + texture(u_src, v_uv + vec2(r.x, 0.0)).rgb
      + texture(u_src, v_uv + vec2(0.0, -r.y)).rgb + texture(u_src, v_uv + vec2(0.0, r.y)).rgb) * 2.0;
  c += texture(u_src, v_uv + vec2(-r.x, -r.y)).rgb + texture(u_src, v_uv + vec2(r.x, -r.y)).rgb
     + texture(u_src, v_uv + vec2(-r.x, r.y)).rgb + texture(u_src, v_uv + vec2(r.x, r.y)).rgb;
  o_color = vec4(c / 16.0, 1.0);
}
"#;

pub const COMPOSITE_FS: &str = r#"
in vec2 v_uv;
uniform sampler2D u_scene;
uniform sampler2D u_bloom;
uniform float u_bloomStrength;
uniform float u_exposure;
uniform float u_time;
uniform vec2 u_resolution;
out vec4 o_color;

// ACES, fitted by Stephen Hill
vec3 aces(vec3 c) {
  const mat3 i = mat3(0.59719, 0.07600, 0.02840, 0.35458, 0.90834, 0.13383, 0.04823, 0.01566, 0.83777);
  const mat3 o = mat3(1.60475, -0.10208, -0.00327, -0.53108, 1.10813, -0.07276, -0.07367, -0.00605, 1.07602);
  vec3 v = i * c;
  vec3 a = v * (v + 0.0245786) - 0.000090537;
  vec3 b = v * (0.983729 * v + 0.4329510) + 0.238081;
  return clamp(o * (a / b), 0.0, 1.0);
}

void main() {
  vec2 uv = v_uv;
  vec2 c = uv - 0.5;
  float edge = dot(c, c);
  // a little chromatic fringe towards the corners, as a lens would
  vec2 shift = c * edge * 0.0022;
  vec3 scene;
  scene.r = texture(u_scene, uv + shift).r;
  scene.g = texture(u_scene, uv).g;
  scene.b = texture(u_scene, uv - shift).b;
  vec3 col = scene + texture(u_bloom, uv).rgb * u_bloomStrength;
  col = aces(col * u_exposure);
  col *= 1.0 - 0.55 * smoothstep(0.18, 0.85, edge * 1.4);
  col = pow(col, vec3(1.0 / 2.2));
  float grain = hash12(uv * u_resolution + fract(u_time) * 731.0) - 0.5;
  col += grain * (1.5 / 255.0);
  o_color = vec4(col, 1.0);
}
"#;
