export const SURF_VS = `#version 300 es
layout(location=0) in vec3 p;
layout(location=1) in vec3 n;
layout(location=2) in vec4 col;
uniform mat4 u_mvp;
uniform float u_half;
out vec3 v_n, v_p;
out vec4 v_col;
void main() { v_n = n; v_p = p; v_col = col; gl_Position = u_mvp * vec4(p / u_half, 1.0); }`;

export const SURF_FS = `#version 300 es
precision highp float;
uniform vec4 u_color;
uniform vec3 u_light, u_paper, u_view;
uniform float u_half, u_lit, u_rich;
in vec3 v_n, v_p;
in vec4 v_col;
out vec4 o;
void main() {
  if (any(greaterThan(abs(v_p), vec3(u_half * 1.0001)))) discard;
  vec3 n = normalize(v_n);
  float l = abs(dot(n, u_light));
  // Ink on paper: on light paper shadowed faces are denser ink and lit faces let the paper through; on dark
  // paper light reveals the ink and shadow falls to paper.
  vec3 base = v_col.r >= 0.0 ? v_col.rgb : u_color.rgb;
  float alpha = (v_col.r >= 0.0 ? v_col.a : 1.0) * u_color.a;
  if (alpha <= 0.0) discard;
  float paperLuma = dot(u_paper, vec3(0.299, 0.587, 0.114));
  float dark = 1.0 - smoothstep(0.35, 0.65, paperLuma);
  float shade = mix(1.0 - l, l, dark);
  // Without lighting every face gets the same flat mix of ink and paper. A negative
  // u_lit is a flat fill, drawn in its plain color at its own opacity as in 2D.
  float ink = u_lit > 0.5 ? 0.38 + 0.5 * shade : u_lit < -0.5 ? 1.0 : 0.7;
  if (u_rich > 0.5 && u_lit > 0.5) {
    // Enhanced lighting: the surface thickens where it turns away from the viewer (on dark paper
    // it falls away instead), and its far side lightens toward the paper.
    float rim = pow(1.0 - abs(dot(n, u_view)), 1.8);
    float far = clamp(0.5 - 0.5 * dot(v_p / u_half, u_view), 0.0, 1.0);
    ink = clamp(ink + mix(0.55, -0.45, dark) * rim, 0.0, 1.0) * (1.0 - 0.4 * far);
  }
  vec3 c = mix(u_paper, base, ink);
  o = vec4(c, alpha);
}`;

export const LINE_VS = `#version 300 es
layout(location=0) in vec3 a;
layout(location=1) in vec3 b;
layout(location=2) in vec4 ca;
layout(location=3) in vec4 cb;
uniform mat4 u_mvp;
uniform vec2 u_res;
uniform float u_half, u_width, u_clip, u_bias;
out vec2 v_q;
out vec4 v_c;
void main() {
  // Clip to the cube BEFORE perspective division: old geometry stays on screen while zooming, and off-box
  // tails could otherwise cross the camera and explode.
  vec3 aa = a / u_half, bb = b / u_half, delta = bb - aa;
  float lo = 0.0, hi = 1.0;
  bool valid = true;
  const float EDGE = 1.0 + 1e-4;
  if (u_clip > 0.5) for (int i = 0; i < 3; i++) {
    if (abs(delta[i]) < 1e-6) {
      if (abs(aa[i]) > EDGE) valid = false;
    } else {
      float t0 = (-EDGE - aa[i]) / delta[i], t1 = (EDGE - aa[i]) / delta[i];
      lo = max(lo, min(t0, t1)); hi = min(hi, max(t0, t1));
    }
  }
  if (!valid || lo > hi) { v_q = vec2(0.0); v_c = ca; gl_Position = vec4(2.0, 2.0, 2.0, 1.0); return; }
  vec4 pa = u_mvp * vec4(aa + lo * delta, 1.0), pb = u_mvp * vec4(aa + hi * delta, 1.0);
  vec2 sa = pa.xy / pa.w * u_res * 0.5, sb = pb.xy / pb.w * u_res * 0.5;
  vec2 d = sb - sa;
  float len = length(d);
  vec2 t = len > 1e-6 ? d / len : vec2(1.0, 0.0), nrm = vec2(-t.y, t.x);
  bool end = gl_VertexID == 1 || gl_VertexID == 3;
  float side = gl_VertexID < 2 ? -1.0 : 1.0;
  float hw = u_width * 0.5 + 1.0;
  vec4 p = end ? pb : pa;
  v_c = mix(ca, cb, end ? hi : lo);
  vec2 s = (end ? sb + t * hw : sa - t * hw) + nrm * side * hw;
  v_q = vec2(0.0, side * hw);
  gl_Position = vec4(s / (u_res * 0.5) * p.w, p.z - u_bias * p.w, p.w);
}`;

export const LINE_FS = `#version 300 es
precision highp float;
uniform vec4 u_color;
uniform float u_width, u_vary;
in vec2 v_q;
in vec4 v_c;
out vec4 o;
void main() {
  vec4 c = u_vary > 0.5 ? v_c : vec4(u_color.rgb, 1.0);
  float a = clamp(u_width * 0.5 + 0.5 - abs(v_q.y), 0.0, 1.0) * c.a * u_color.a;
  if (a <= 0.0) discard;
  o = vec4(c.rgb, a);
}`;

export const PT_VS = `#version 300 es
layout(location=0) in vec3 c;
layout(location=1) in vec4 pc;
uniform mat4 u_mvp;
uniform vec2 u_res;
uniform float u_half, u_extent;
out vec2 v_q;
flat out vec4 v_c;
void main() {
  vec2 q = vec2(gl_VertexID == 0 || gl_VertexID == 2 ? -1.0 : 1.0, gl_VertexID < 2 ? -1.0 : 1.0);
  vec4 p = u_mvp * vec4(c / u_half, 1.0);
  v_q = q * u_extent;
  v_c = pc;
  if (any(greaterThan(abs(c), vec3(u_half * 1.0001)))) { gl_Position = vec4(2.0, 2.0, 2.0, 1.0); return; }
  gl_Position = vec4(p.xy + v_q / (u_res * 0.5) * p.w, p.z - 0.001 * p.w, p.w);
}`;

/** A few pixels around one point, drawn without color to ask whether anything solid is in front of it. */
export const PROBE_VS = `#version 300 es
uniform mat4 u_mvp;
uniform vec3 u_p;
uniform vec2 u_res;
void main() {
  vec2 q = vec2(gl_VertexID == 0 || gl_VertexID == 2 ? -2.5 : 2.5, gl_VertexID < 2 ? -2.5 : 2.5);
  vec4 p = u_mvp * vec4(u_p, 1.0);
  gl_Position = vec4(p.xy + q / (u_res * 0.5) * p.w, p.z - 0.002 * p.w, p.w);
}`;
export const PROBE_FS = `#version 300 es
precision highp float;
out vec4 o;
void main() { o = vec4(0.0); }`;

/** Point marks are the 2D ones, so every style looks the same in both views. */
export { POINT_FS as PT_FS } from "./2d";
