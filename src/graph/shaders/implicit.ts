import type { ShaderProgram } from "./types";

export type ImplicitOptions = {
  /** Non-centered restriction program, spliced under renamed identifiers. */
  mask?: ShaderProgram;
  /** The field is cut across the negative x axis (principal polar angle). */
  polar?: boolean;
};

function checkVersion(program: ShaderProgram) {
  if (program.version !== 1)
    throw new Error(`Unsupported expression shader version ${program.version}`);
}

/** A second program in the same fragment shader: every global it defines starts
 * with `Ls`, `ls_` or is `locus_eval`, so a prefix keeps it apart from the main one. */
export function renameProgram(program: ShaderProgram, prefix: string) {
  const rename = (text: string) =>
    text.replace(/\b(?:Ls[A-Za-z0-9_]*|ls_[A-Za-z0-9_]*|locus_eval)\b/g, (name) => prefix + name);
  return `${rename(program.prelude)}\n${rename(program.function)}`;
}

/** The expression provides analytic derivatives. All derivative operations here
 * are algebraic; no undefined screen derivatives inside divergent branches. */
export function implicitFragment(program: ShaderProgram, options: ImplicitOptions = {}) {
  checkVersion(program);
  const { mask, polar } = options;
  if (mask) checkVersion(mask);
  // Both are empty for an unrestricted, non-polar field: the text is unchanged.
  const seamDeclaration = polar
    ? `// The principal angle jumps across the negative x axis: a step that crosses it
// would find a sign flip of the cut, not a root.
bool crossesSeam(vec2 pixel, vec2 moved) {
 vec2 a=ls_center.xy+pixel/u_scale, b=ls_center.xy+(pixel+moved)/u_scale;
 return (a.x<0.0||b.x<0.0) && ((a.y<0.0)!=(b.y<0.0));
}
`
    : "";
  const seamCheck = polar ? " if(crossesSeam(pixel,candidate)) return 0.0;\n" : "";
  const maskDeclarations = (mask ? `${renameProgram(mask, "m_")}\n` : "") + seamDeclaration;
  const keep = mask
    ? ` {
   m_LsSample m=m_locus_eval(vec3(ls_center.xy+(pixel+displacement)/u_scale,0.0));
   if(!(m.ok && m.v!=0.0)) return 0.0;
 }`
    : "";
  return `#version 300 es
precision highp float;
uniform vec4 u_color;
uniform vec2 u_res,u_scale;
uniform float u_width;
out vec4 o;
${program.prelude}
${program.function}
${maskDeclarations}float stroke(vec2 pixel) {
 vec2 delta=pixel/u_scale;
 LsSample s=locus_eval_local(vec3(delta,0.0));
 if(!s.ok || !(abs(s.v)<3e38)) return 0.0;
 vec2 g=s.d.xy/u_scale;
 float magnitude=max(abs(g.x),abs(g.y));
 if(magnitude==0.0) return s.v==0.0?1.0:0.0;
 g/=magnitude;
 float g2=dot(g,g);
 float estimate=abs(s.v/magnitude)/sqrt(g2);
 float radius=u_width*0.5+0.75;
 if(estimate>radius*4.0) return 0.0;
 // Local projection validates that a low |f|/|gradient| estimate really
 // approaches a root. Poles move away and fail the residual/step checks.
 vec2 displacement=vec2(0.0);
 float initial=abs(s.v);
 float remaining=estimate;
 for(int i=0;i<5;i++) {
   vec2 step=((s.v/magnitude)/g2)*g;
   vec2 candidate=displacement-step;
   LsSample next=locus_eval_local(vec3((pixel+candidate)/u_scale,0.0));
   // Domain-aware backtracking keeps sqrt/log boundaries on their valid side.
   for(int retry=0;retry<4;retry++) {
     if(next.ok && abs(next.v)<3e38 && abs(next.v)<=abs(s.v)) break;
     step*=0.5; candidate=displacement-step;
     next=locus_eval_local(vec3((pixel+candidate)/u_scale,0.0));
   }
   if(!next.ok || !(abs(next.v)<3e38) || abs(next.v)>abs(s.v)) return 0.0;
${seamCheck}   displacement=candidate;
   if(length(displacement)>radius*2.0) return 0.0;
   s=next;
   if(s.v==0.0) { remaining=0.0; break; }
   g=s.d.xy/u_scale; magnitude=max(abs(g.x),abs(g.y));
   if(magnitude==0.0) return 0.0;
   g/=magnitude; g2=dot(g,g);
   remaining=abs(s.v/magnitude)/sqrt(g2);
   if(remaining<0.02) break;
 }
 if(remaining>0.125 || abs(s.v)>initial) return 0.0;${keep}
 return clamp(radius-length(displacement),0.0,1.0);
}
// First-order distance (px) to the zero set from one probe; negative when the
// probe cannot decide (outside the domain, or a flat zero).
float estimateAt(vec2 pixel) {
 LsSample s=locus_eval_local(vec3(pixel/u_scale,0.0));
 if(!s.ok || !(abs(s.v)<3e38)) return -1.0;
 vec2 g=s.d.xy/u_scale;
 float magnitude=max(abs(g.x),abs(g.y));
 if(magnitude==0.0) return -1.0;
 g/=magnitude;
 return abs(s.v/magnitude)/length(g);
}
void main() {
 vec2 p=gl_FragCoord.xy-u_res*0.5;
 // Most pixels are far from every curve. The coverage samples below sit within
 // 0.36px of the centre, so a centre estimate beyond the per-sample rejection
 // distance plus a pixel rejects all four with one evaluation instead of four.
 float centre=estimateAt(p);
 if(centre>(u_width*0.5+0.75)*4.0+1.0) discard;
 // Fixed 2x2 coverage sampling avoids a single center sample dropping thin
 // strokes. Subpixel topology of arbitrary functions is not certified.
 float a=(stroke(p+vec2(-0.25,-0.25))+stroke(p+vec2(0.25,-0.25))+
          stroke(p+vec2(-0.25,0.25))+stroke(p+vec2(0.25,0.25)))*0.25;
 if(a<=0.0) discard;
 o=vec4(u_color.rgb,u_color.a*a);
}`;
}

/** Shades where a non-centered boolean predicate holds (`ok && v != 0`; an invalid
 * sample is outside). Fixed 2x2 coverage antialiases the edge like the stroke pass. */
export function fillFragment(predicate: ShaderProgram) {
  checkVersion(predicate);
  return `#version 300 es
precision highp float;
uniform vec4 u_color;
uniform vec2 u_res,u_scale,u_center;
out vec4 o;
${predicate.prelude}
${predicate.function}
bool inside(vec2 pixel) {
 LsSample s=locus_eval(vec3(u_center+pixel/u_scale,0.0));
 return s.ok && s.v!=0.0;
}
void main() {
 vec2 p=gl_FragCoord.xy-u_res*0.5;
 float a=((inside(p+vec2(-0.25,-0.25))?1.0:0.0)+(inside(p+vec2(0.25,-0.25))?1.0:0.0)+
          (inside(p+vec2(-0.25,0.25))?1.0:0.0)+(inside(p+vec2(0.25,0.25))?1.0:0.0))*0.25;
 if(a<=0.0) discard;
 o=vec4(u_color.rgb,u_color.a*a);
}`;
}
