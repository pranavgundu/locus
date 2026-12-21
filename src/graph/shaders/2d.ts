export const PERIODIC_VS = `#version 300 es
void main() {
  gl_Position = vec4(gl_VertexID == 0 || gl_VertexID == 2 ? -1.0 : 1.0, gl_VertexID < 2 ? -1.0 : 1.0, 0.0, 1.0);
}`;

export const PERIODIC_FS = `#version 300 es
precision highp float;
uniform vec4 u_color;
uniform vec2 u_res, u_dash;
uniform float u_period, u_phase, u_width, u_axis;
out vec4 o;
void main() {
  vec2 q = gl_FragCoord.xy - u_res * 0.5;
  float coord = u_axis < 0.5 ? q.x : q.y;
  float along = u_axis < 0.5 ? gl_FragCoord.y : gl_FragCoord.x;
  float d = abs(mod(coord + u_phase + u_period * 0.5, u_period) - u_period * 0.5);
  float gap = 0.0;
  if (u_dash.y > 0.0) {
    float phase = mod(along, u_dash.x + u_dash.y);
    gap = phase < u_dash.x ? 0.0 : min(phase - u_dash.x, u_dash.x + u_dash.y - phase);
  }
  float coverage = clamp(u_width * 0.5 + 0.5 - length(vec2(d, gap)), 0.0, 1.0);
  // Average subpixel stripes instead of aliasing them or dropping the family.
  float meanCoverage = min(1.0, u_width / u_period) * clamp(u_width * 0.5 + 0.5 - gap, 0.0, 1.0);
  coverage = mix(coverage, meanCoverage, clamp(2.0 - u_period, 0.0, 1.0));
  o = vec4(u_color.rgb, u_color.a * coverage);
}`;

export const LINE_VS = `#version 300 es
layout(location=0) in vec4 seg;
layout(location=1) in float arc0;
layout(location=2) in vec4 ca;
layout(location=3) in vec4 cb;
uniform vec2 u_scale, u_offset, u_res;
uniform float u_half, u_arcScale;
out vec2 v_local;
out float v_len, v_arc0;
flat out vec4 v_ca, v_cb;
void main() {
  vec2 a = (seg.xy + u_offset) * u_scale, b = (seg.zw + u_offset) * u_scale;
  vec2 d = b - a;
  float len = length(d);
  vec2 t = len > 1e-6 ? d / len : vec2(1.0, 0.0), n = vec2(-t.y, t.x);
  float sx = (gl_VertexID == 0 || gl_VertexID == 2) ? -1.0 : 1.0;
  float sy = gl_VertexID < 2 ? -1.0 : 1.0;
  float along = sx < 0.0 ? -u_half : len + u_half;
  v_local = vec2(along, sy * u_half);
  v_len = len;
  v_arc0 = arc0 * u_arcScale;
  v_ca = ca; v_cb = cb;
  gl_Position = vec4((a + t * along + n * sy * u_half) / (u_res * 0.5), 0.0, 1.0);
}`;

export const LINE_FS = `#version 300 es
precision highp float;
uniform vec4 u_color;
uniform float u_width, u_vary;
uniform vec2 u_dash;
in vec2 v_local;
in float v_len, v_arc0;
flat in vec4 v_ca, v_cb;
out vec4 o;
void main() {
  float x = clamp(v_local.x, 0.0, v_len);
  float dx = abs(v_local.x - x);
  if (u_dash.y > 0.0) {
    float period = u_dash.x + u_dash.y;
    float phase = mod(v_arc0 + x, period);
    float gap = phase < u_dash.x ? 0.0 : min(phase - u_dash.x, period - phase);
    dx = max(dx, gap);
  }
  float d = length(vec2(dx, v_local.y));
  float a = clamp(u_width * 0.5 + 0.5 - d, 0.0, 1.0);
  if (a <= 0.0) discard;
  // A colored stroke blends its two end colors along the segment.
  vec4 color = u_vary > 0.5 ? mix(v_ca, v_cb, v_len > 1e-6 ? clamp(v_local.x / v_len, 0.0, 1.0) : 0.0) : vec4(u_color.rgb, 1.0);
  o = vec4(color.rgb, color.a * u_color.a * a);
}`;

export const FILL_VS = `#version 300 es
layout(location=0) in vec2 p;
uniform vec2 u_scale, u_offset, u_res;
void main() { gl_Position = vec4((p + u_offset) * u_scale / (u_res * 0.5), 0.0, 1.0); }`;

export const FILL_FS = `#version 300 es
precision highp float;
uniform vec4 u_color;
out vec4 o;
void main() { o = u_color; }`;

export const POINT_VS = `#version 300 es
layout(location=0) in vec2 c;
layout(location=1) in vec4 pc;
uniform vec2 u_scale, u_offset, u_res;
uniform float u_size, u_extent;
out vec2 v_q;
flat out vec4 v_c;
void main() {
  vec2 q = vec2(gl_VertexID == 0 || gl_VertexID == 2 ? -1.0 : 1.0, gl_VertexID < 2 ? -1.0 : 1.0);
  v_q = q * u_extent;
  v_c = pc;
  gl_Position = vec4(((c + u_offset) * u_scale + v_q) / (u_res * 0.5), 0.0, 1.0);
}`;

/** Shader codes for point marks (`u_shape` in POINT_FS), shared by the 2D and 3D renderers. */
export const POINT_SHAPE_CODES: Record<import("../../state/model").PointShape, number> = {
  point: 0, open: 1, cross: 2, square: 3, plus: 4, triangle: 5, diamond: 6, star: 7,
};

/** Point marks as signed distances in device pixels (negative inside), so every shape is
 *  antialiased the same way. Shapes follow Desmos: 0 point, 1 open, 2 cross, 3 square,
 *  4 plus, 5 triangle, 6 diamond, 7 star. */
export const POINT_FS = `#version 300 es
precision highp float;
uniform vec4 u_color, u_fill;
uniform float u_size, u_ring, u_vary, u_outline;
uniform int u_shape;
in vec2 v_q;
flat in vec4 v_c;
out vec4 o;
float box(vec2 p, vec2 b) { vec2 d = abs(p) - b; return length(max(d, 0.0)) + min(max(d.x, d.y), 0.0); }
float bars(vec2 p, float s) { float w = max(1.0, 0.24 * s); return min(box(p, vec2(s, w)), box(p, vec2(w, s))); }
float triangle(vec2 p, float r) {
  const float k = 1.7320508;
  p.y += 0.25 * r;
  p.x = abs(p.x) - r;
  p.y = p.y + r / k;
  if (p.x + k * p.y > 0.0) p = vec2(p.x - k * p.y, -k * p.x - p.y) / 2.0;
  p.x -= clamp(p.x, -2.0 * r, 0.0);
  return -length(p) * sign(p.y);
}
float star(vec2 p, float r, float rf) {
  const vec2 k1 = vec2(0.809016994375, -0.587785252292);
  const vec2 k2 = vec2(-0.809016994375, -0.587785252292);
  p.x = abs(p.x);
  p -= 2.0 * max(dot(k1, p), 0.0) * k1;
  p -= 2.0 * max(dot(k2, p), 0.0) * k2;
  p.x = abs(p.x);
  p.y -= r;
  vec2 ba = rf * vec2(-k1.y, k1.x) - vec2(0.0, 1.0);
  float h = clamp(dot(p, ba) / dot(ba, ba), 0.0, r);
  return length(p - ba * h) * sign(p.y * ba.x - p.x * ba.y);
}
float shape(vec2 p, float s) {
  if (u_shape == 2) { const float c = 0.70710678; return bars(vec2(c * (p.x + p.y), c * (p.y - p.x)), s); }
  if (u_shape == 3) return box(p, vec2(0.86 * s));
  if (u_shape == 4) return bars(p, s);
  if (u_shape == 5) return triangle(p, 1.15 * s);
  if (u_shape == 6) return (abs(p.x) + abs(p.y) - 1.25 * s) * 0.70710678;
  if (u_shape == 7) return star(p, 1.35 * s, 0.45);
  return length(p) - s;
}
void main() {
  float d = shape(v_q, u_size);
  float outer = clamp(0.5 - d, 0.0, 1.0);
  float halo = u_outline > 0.0 ? clamp(0.5 - (d - u_outline), 0.0, 1.0) : 0.0;
  if (outer <= 0.0 && halo <= 0.0) discard;
  float inner = u_ring > 0.0 ? clamp(d + u_ring + 0.5, 0.0, 1.0) : 1.0;
  vec4 own = u_vary > 0.5 ? v_c : vec4(u_color.rgb, 1.0);
  float alpha = own.a * u_color.a;
  if (alpha <= 0.0) discard;
  vec4 c = mix(vec4(u_fill.rgb, u_fill.a * alpha), vec4(own.rgb, alpha), inner);
  o = u_outline > 0.0
    ? vec4(mix(u_fill.rgb, c.rgb, outer), max(halo * alpha, c.a * outer))
    : vec4(c.rgb, c.a * outer);
}`;
