//! Parser-independent scalar expression compiler. No browser, graph, or WASM dependency.
//! Generated GLSL ES 3.00 evaluates a value, three analytic partials, and validity.
//! All operations check their domains before executing undefined shader operations.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
use std::fmt::Write;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Op {
    Neg,
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Mod,
    Pow,
    Sin,
    Cos,
    Tan,
    Asin,
    Acos,
    Atan,
    Atan2,
    Sinh,
    Cosh,
    Tanh,
    Asinh,
    Acosh,
    Atanh,
    Sqrt,
    Cbrt,
    Abs,
    Sign,
    Floor,
    Ceil,
    Round,
    Trunc,
    Exp,
    Ln,
    Min,
    Max,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
    Select,
    Require,
}
impl Op {
    fn arity(self) -> usize {
        match self {
            Self::Select => 3,
            Self::Add
            | Self::Sub
            | Self::Mul
            | Self::Div
            | Self::Rem
            | Self::Mod
            | Self::Pow
            | Self::Atan2
            | Self::Min
            | Self::Max
            | Self::Eq
            | Self::Ne
            | Self::Lt
            | Self::Le
            | Self::Gt
            | Self::Ge
            | Self::And
            | Self::Or
            | Self::Require => 2,
            _ => 1,
        }
    }
    fn name(self) -> String {
        format!("ls_{self:?}").to_lowercase()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Id(usize);
#[derive(Clone, Debug)]
enum Node {
    Constant(f64),
    Input(usize),
    Apply(Op, Vec<Id>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    InputLimit,
    NodeLimit,
    InvalidConstant,
    InvalidArguments,
    UnsupportedPower,
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for Error {}

/// A checked, hash-consed DAG. IDs belong to this builder; arguments must already exist.
/// Constant values retain f64 precision until the GLSL boundary.
pub struct Builder {
    nodes: Vec<Node>,
    keys: HashMap<String, Id>,
    inputs: usize,
    limit: usize,
    uniform_constants: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Program {
    /// Shared types and only the reachable operation implementations.
    pub prelude: String,
    /// `LsSample locus_eval(vec3 p)`; p.x/y/z correspond to input 0/1/2.
    pub function: String,
    pub inputs: usize,
    pub nodes: usize,
    pub version: u32,
    /// Polynomial trig arguments evaluated around the camera in f64 by the host.
    pub phases: Vec<Phase>,
    /// Per-instance values, packed into vec4 uniforms by the host.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub constants: Vec<f64>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Phase {
    /// Postorder tape: [opcode, operand A, operand B, constant].
    /// 0=constant, 1=input, 2=negate, 3=add, 4=subtract, 5=multiply.
    pub tape: Vec<[f64; 4]>,
}
impl Builder {
    pub fn new(inputs: usize, node_limit: usize) -> Result<Self, Error> {
        if inputs > 3 {
            return Err(Error::InputLimit);
        }
        Ok(Self {
            nodes: vec![],
            keys: HashMap::new(),
            inputs,
            limit: node_limit.min(4096),
            uniform_constants: false,
        })
    }
    /// Keep numeric values out of shader source. Constant occurrences retain
    /// distinct identities even when their current values happen to coincide.
    pub fn parameterize_constants(&mut self) {
        self.uniform_constants = true;
    }
    fn intern(&mut self, key: String, node: Node) -> Result<Id, Error> {
        if let Some(id) = self.keys.get(&key) {
            return Ok(*id);
        }
        if self.nodes.len() >= self.limit {
            return Err(Error::NodeLimit);
        }
        let id = Id(self.nodes.len());
        self.nodes.push(node);
        self.keys.insert(key, id);
        Ok(id)
    }
    pub fn constant(&mut self, value: f64) -> Result<Id, Error> {
        if !value.is_finite()
            || !(value as f32).is_finite()
            || (value != 0.0 && (value as f32) == 0.0)
        {
            return Err(Error::InvalidConstant);
        }
        let key = if self.uniform_constants {
            format!("parameter{}", self.nodes.len())
        } else {
            format!("c{:x}", value.to_bits())
        };
        self.intern(key, Node::Constant(value))
    }
    pub fn input(&mut self, index: usize) -> Result<Id, Error> {
        if index >= self.inputs {
            return Err(Error::InvalidArguments);
        }
        self.intern(format!("i{index}"), Node::Input(index))
    }
    pub fn apply(&mut self, op: Op, args: &[Id]) -> Result<Id, Error> {
        if args.len() != op.arity() || args.iter().any(|i| i.0 >= self.nodes.len()) {
            return Err(Error::InvalidArguments);
        }
        // GLSL pow is undefined for negative bases. Constant rational exponents
        // are specialized below; arbitrary variable exponents on a variable base
        // require the host's richer real-power semantics, so decline explicitly.
        if op == Op::Pow
            && !matches!(self.nodes[args[1].0], Node::Constant(_))
            && !matches!(self.nodes[args[0].0], Node::Constant(x) if x > 0.0)
        {
            return Err(Error::UnsupportedPower);
        }
        self.intern(format!("{op:?}{args:?}"), Node::Apply(op, args.to_vec()))
    }
    pub fn finish(&self, root: Id) -> Result<Program, Error> {
        self.finish_impl(root, false)
    }
    /// Camera-local evaluator plus f64 phase anchors for polynomial trig arguments.
    /// Host uploads ls_center and three vec4s per phase; see the crate README.
    pub fn finish_centered(&self, root: Id) -> Result<Program, Error> {
        self.finish_impl(root, true)
    }
    fn finish_impl(&self, root: Id, centered: bool) -> Result<Program, Error> {
        if root.0 >= self.nodes.len() {
            return Err(Error::InvalidArguments);
        }
        let mut live = vec![false; self.nodes.len()];
        let mut pending = vec![root];
        while let Some(id) = pending.pop() {
            if live[id.0] {
                continue;
            }
            live[id.0] = true;
            if let Node::Apply(_, args) = &self.nodes[id.0] {
                pending.extend(args.iter().copied());
            }
        }
        let mut operations = BTreeSet::new();
        let mut phases = Vec::new();
        let mut constants = Vec::new();
        let mut function = if centered {
            String::from("LsSample locus_eval_local(vec3 delta) {\n  vec3 p=ls_center+delta;\n")
        } else {
            String::from("LsSample locus_eval(vec3 p) {\n")
        };
        for (i, node) in self.nodes.iter().enumerate().filter(|(i, _)| live[*i]) {
            let rhs = match node {
                Node::Constant(c) => {
                    let value = if self.uniform_constants {
                        uniform_constant(&mut constants, *c)
                    } else {
                        literal(*c)
                    };
                    format!("ls_make({value}, vec3(0.0), true)")
                }
                Node::Input(axis) => format!(
                    "ls_make(p[{axis}], vec3({}), true)",
                    (0..3)
                        .map(|a| if a == *axis { "1.0" } else { "0.0" })
                        .collect::<Vec<_>>()
                        .join(",")
                ),
                Node::Apply(op @ (Op::Sin | Op::Cos | Op::Tan), args)
                    if centered && self.phase(args[0]).is_some() =>
                {
                    let phase = self.phase(args[0]).unwrap();
                    if phases.len() >= 48 {
                        return Err(Error::NodeLimit);
                    }
                    let index = phases.len();
                    phases.push(phase);
                    operations.insert(op.name());
                    format!("{}(ls_phase_eval({},delta))", op.name(), index)
                }
                Node::Apply(Op::Pow, args)
                    if matches!(self.nodes[args[1].0], Node::Constant(_)) =>
                {
                    let Node::Constant(exponent) = self.nodes[args[1].0] else {
                        unreachable!()
                    };
                    // Match the host's bounded continued-fraction rational convention.
                    let rational = rational(exponent);
                    let (allowed, odd) = rational
                        .map(|(n, d)| (d % 2 == 1, n % 2 != 0))
                        .unwrap_or((false, false));
                    operations.insert(Op::Pow.name());
                    if self.uniform_constants {
                        let allowed =
                            uniform_constant(&mut constants, if allowed { 1.0 } else { 0.0 });
                        let odd = uniform_constant(&mut constants, if odd { 1.0 } else { 0.0 });
                        format!(
                            "ls_power(n{}, n{}.v, {allowed}>0.5, {odd}>0.5)",
                            args[0].0, args[1].0
                        )
                    } else {
                        format!(
                            "ls_power(n{}, {}, {}, {})",
                            args[0].0,
                            literal(exponent),
                            allowed,
                            odd
                        )
                    }
                }
                Node::Apply(op, args) => {
                    operations.insert(op.name());
                    format!(
                        "{}({})",
                        op.name(),
                        args.iter()
                            .map(|id| format!("n{}", id.0))
                            .collect::<Vec<_>>()
                            .join(",")
                    )
                }
            };
            writeln!(function, "  LsSample n{i} = {rhs};").unwrap();
        }
        writeln!(function, "  return n{};\n}}", root.0).unwrap();
        if centered {
            function.push_str(
                "LsSample locus_eval(vec3 p) { return locus_eval_local(p-ls_center); }\n",
            );
        }
        let mut prelude = PRELUDE.to_string();
        // Leave room for the renderer's camera/style uniforms alongside phases.
        if constants.len().div_ceil(4) + phases.len() * 3 > 192 {
            return Err(Error::NodeLimit);
        }
        if !constants.is_empty() {
            writeln!(
                prelude,
                "uniform vec4 ls_constants[{}];",
                constants.len().div_ceil(4)
            )
            .unwrap();
        }
        if centered {
            prelude.push_str("uniform vec3 ls_center;\n");
        }
        if !phases.is_empty() {
            writeln!(prelude, "uniform vec4 ls_phases[{}];", phases.len() * 3).unwrap();
            prelude.push_str(PHASE_HELPER);
        }
        if operations.contains("ls_sin") || operations.contains("ls_cos") {
            prelude.push_str(TRIG_HELPER);
        }
        for op in operations {
            prelude.push_str(&helper(&op));
        }
        Ok(Program {
            prelude,
            function,
            inputs: self.inputs,
            nodes: live.iter().filter(|x| **x).count(),
            version: 1,
            phases,
            constants,
        })
    }
    fn phase(&self, root: Id) -> Option<Phase> {
        fn visit(
            nodes: &[Node],
            id: Id,
            tape: &mut Vec<[f64; 4]>,
            memo: &mut HashMap<Id, (usize, u8)>,
            depth: usize,
        ) -> Option<(usize, u8)> {
            if let Some(result) = memo.get(&id) {
                return Some(*result);
            }
            if depth > 128 {
                return None;
            }
            let (instruction, degree) = match &nodes[id.0] {
                Node::Constant(v) => ([0.0, 0.0, 0.0, *v], 0),
                Node::Input(i) => ([1.0, *i as f64, 0.0, 0.0], 1),
                Node::Apply(Op::Neg, args) => {
                    let (a, d) = visit(nodes, args[0], tape, memo, depth + 1)?;
                    ([2.0, a as f64, 0.0, 0.0], d)
                }
                Node::Apply(op @ (Op::Add | Op::Sub | Op::Mul), args) => {
                    let (a, da) = visit(nodes, args[0], tape, memo, depth + 1)?;
                    let (b, db) = visit(nodes, args[1], tape, memo, depth + 1)?;
                    let degree = if *op == Op::Mul { da + db } else { da.max(db) };
                    if degree > 2 {
                        return None;
                    }
                    (
                        [
                            if *op == Op::Add {
                                3.0
                            } else if *op == Op::Sub {
                                4.0
                            } else {
                                5.0
                            },
                            a as f64,
                            b as f64,
                            0.0,
                        ],
                        degree,
                    )
                }
                Node::Apply(Op::Pow, args) if matches!(nodes[args[1].0], Node::Constant(2.0)) => {
                    let (a, d) = visit(nodes, args[0], tape, memo, depth + 1)?;
                    if d > 1 {
                        return None;
                    }
                    ([5.0, a as f64, a as f64, 0.0], 2 * d)
                }
                _ => return None,
            };
            let index = tape.len();
            tape.push(instruction);
            memo.insert(id, (index, degree));
            Some((index, degree))
        }
        let mut tape = Vec::new();
        visit(&self.nodes, root, &mut tape, &mut HashMap::new(), 0)?;
        Some(Phase { tape })
    }
}
fn uniform_constant(values: &mut Vec<f64>, value: f64) -> String {
    let index = values.len();
    values.push(value);
    format!("ls_constants[{}][{}]", index / 4, index % 4)
}
// Keep the native operations for large arguments, where a float-only range
// reduction would lose precision. For local arguments, evaluate the short
// Taylor series after reduction to [-pi/4, pi/4] to avoid driver-specific
// error in the built-ins near quadrants.
const TRIG_HELPER: &str = r#"
vec2 ls_sincos(float x) {
 if(abs(x)>32.0 || isnan(x)) return vec2(sin(x),cos(x));
 float quarter=round(x*0.6366197723675814);
 float r=(x-quarter*1.570796251296997)-quarter*0.0000000754978998;
 float r2=r*r;
 float s=r+r*r2*(-0.1666666666666667+r2*(0.0083333333333333+r2*(-0.0001984126984127+r2*0.0000027557319224)));
 float c=1.0+r2*(-0.5+r2*(0.0416666666666667+r2*(-0.0013888888888889+r2*0.0000248015873016)));
 int quadrant=int(quarter)&3;
 if(quadrant==0) return vec2(s,c);
 if(quadrant==1) return vec2(c,-s);
 if(quadrant==2) return vec2(-s,-c);
 return vec2(-c,s);
}
"#;

const PHASE_HELPER: &str = r#"
LsSample ls_phase_eval(int i,vec3 d) {
 vec4 a=ls_phases[3*i],b=ls_phases[3*i+1],c=ls_phases[3*i+2];
 float v=a.x+dot(a.yzw,d)+b.x*d.x*d.x+b.y*d.y*d.y+b.z*d.z*d.z+b.w*d.x*d.y+c.x*d.x*d.z+c.y*d.y*d.z;
 vec3 g=a.yzw+vec3(2.0*b.x*d.x+b.w*d.y+c.x*d.z,2.0*b.y*d.y+b.w*d.x+c.y*d.z,2.0*b.z*d.z+c.x*d.x+c.y*d.y);
 return ls_make(v,g,true);
}
"#;
fn literal(x: f64) -> String {
    format!("{:.17e}", x)
}
fn rational(value: f64) -> Option<(i64, i64)> {
    if value.abs() > 16_777_216.0 {
        return None;
    }
    let (mut p0, mut q0, mut p1, mut q1) = (0i64, 1i64, 1i64, 0i64);
    let mut x = value.abs();
    for _ in 0..64 {
        let a = x.floor();
        if a > 1e9 {
            break;
        }
        let p = (a as i64).checked_mul(p1)?.checked_add(p0)?;
        let q = (a as i64).checked_mul(q1)?.checked_add(q0)?;
        if q > 10_000 {
            break;
        }
        if (p as f64 / q as f64 - value.abs()).abs() <= 8.0 * f64::EPSILON * value.abs() {
            return Some((p, q));
        }
        (p0, q0, p1, q1) = (p1, q1, p, q);
        let remainder = x - a;
        if remainder == 0.0 {
            break;
        }
        x = 1.0 / remainder;
    }
    None
}
const PRELUDE: &str = r#"
struct LsSample { float v; vec3 d; bool ok; };
bool ls_finite(float x) { return !isnan(x) && !isinf(x); }
LsSample ls_bad() { return LsSample(0.0, vec3(0.0), false); }
LsSample ls_make(float v, vec3 d, bool ok) {
  // +-inf is a value (as on the CPU); only NaN is undefined. The derivative of
  // an infinite value is meaningless and reported as zero.
  if(!ok||isnan(v)) return ls_bad();
  if(isinf(v)) return LsSample(v,vec3(0.0),true);
  if(any(isnan(d))||any(isinf(d))) return ls_bad();
  return LsSample(v,d,true);
}
"#;
fn helper(name: &str) -> String {
    // Every eager DAG operation is safe even in an unselected piecewise branch.
    // Selection propagates only the chosen branch's validity.
    let (arity, body) = match name {
        "ls_neg" => (1, "return ls_make(-a.v,-a.d,a.ok);"),
        "ls_add" => (2, "return ls_make(a.v+b.v,a.d+b.d,a.ok&&b.ok);"),
        "ls_sub" => (2, "return ls_make(a.v-b.v,a.d-b.d,a.ok&&b.ok);"),
        "ls_mul" => (2, "return ls_make(a.v*b.v,a.d*b.v+b.d*a.v,a.ok&&b.ok);"),
        "ls_div" => (
            2,
            "if(!a.ok||!b.ok||b.v==0.0) return ls_bad(); float v=a.v/b.v; return ls_make(v,(a.d-v*b.d)/b.v,true);",
        ),
        "ls_rem" => (
            2,
            "if(!a.ok||!b.ok||b.v==0.0) return ls_bad(); if(isinf(b.v)) { if(isinf(a.v)) return ls_bad(); return ls_make(a.v,a.d,true); } float q=trunc(a.v/b.v); return ls_make(a.v-q*b.v,a.d-q*b.d,true);",
        ),
        "ls_mod" => (
            2,
            "if(!a.ok||!b.ok||b.v==0.0) return ls_bad(); if(isinf(b.v)) { if(isinf(a.v)) return ls_bad(); if(a.v==0.0||(a.v<0.0)==(b.v<0.0)) return ls_make(a.v,a.d,true); return ls_make(a.v+b.v,vec3(0.0),true); } float q=floor(a.v/b.v); return ls_make(a.v-q*b.v,a.d-q*b.d,true);",
        ),
        "ls_pow" => {
            return r#"
LsSample ls_power(LsSample a, float e, bool negativeAllowed, bool odd) {
 if(!a.ok) return ls_bad();
 if(e==0.0) return ls_make(1.0,vec3(0.0),true);
 if(a.v==0.0) { if(e<0.0) return ls_bad(); return ls_make(0.0,e==1.0?a.d:vec3(0.0),true); }
 if(a.v<0.0&&!negativeAllowed) return ls_bad();
 float v=pow(abs(a.v),e)*(a.v<0.0&&odd?-1.0:1.0);
 return ls_make(v,(e*v/a.v)*a.d,true);
}
LsSample ls_pow(LsSample a,LsSample b) {
 if(!a.ok||!b.ok||a.v<=0.0) return ls_bad();
 float v=pow(a.v,b.v);
 return ls_make(v,v*(b.d*log(a.v)+b.v*a.d/a.v),true);
}
"#
            .into();
        }
        "ls_sin" => (
            1,
            "vec2 t=ls_sincos(a.v); return ls_make(t.x,t.y*a.d,a.ok);",
        ),
        "ls_cos" => (
            1,
            "vec2 t=ls_sincos(a.v); return ls_make(t.y,-t.x*a.d,a.ok);",
        ),
        "ls_tan" => (
            1,
            "float c=cos(a.v); if(!a.ok||c==0.0) return ls_bad(); return ls_make(tan(a.v),a.d/(c*c),true);",
        ),
        "ls_asin" => (
            1,
            "if(!a.ok||abs(a.v)>1.0) return ls_bad(); return ls_make(asin(a.v),a.d/max(sqrt(max(0.0,1.0-a.v*a.v)),1e-30),true);",
        ),
        "ls_acos" => (
            1,
            "if(!a.ok||abs(a.v)>1.0) return ls_bad(); return ls_make(acos(a.v),-a.d/max(sqrt(max(0.0,1.0-a.v*a.v)),1e-30),true);",
        ),
        "ls_atan" => (1, "return ls_make(atan(a.v),a.d/(1.0+a.v*a.v),a.ok);"),
        "ls_atan2" => (
            2,
            "float s=a.v*a.v+b.v*b.v; if(!a.ok||!b.ok||s==0.0) return ls_bad(); return ls_make(atan(a.v,b.v),(b.v*a.d-a.v*b.d)/s,true);",
        ),
        "ls_sinh" => (1, "return ls_make(sinh(a.v),cosh(a.v)*a.d,a.ok);"),
        "ls_cosh" => (1, "return ls_make(cosh(a.v),sinh(a.v)*a.d,a.ok);"),
        "ls_tanh" => (
            1,
            "float t=tanh(a.v); return ls_make(t,(1.0-t*t)*a.d,a.ok);",
        ),
        "ls_asinh" => (1, "return ls_make(asinh(a.v),a.d/sqrt(1.0+a.v*a.v),a.ok);"),
        "ls_acosh" => (
            1,
            "if(!a.ok||a.v<1.0) return ls_bad(); return ls_make(acosh(a.v),a.d/max(sqrt(max(0.0,a.v*a.v-1.0)),1e-30),true);",
        ),
        "ls_atanh" => (
            1,
            "if(!a.ok||abs(a.v)>1.0) return ls_bad(); if(abs(a.v)==1.0) return LsSample(uintBitsToFloat(a.v>0.0?0x7F800000u:0xFF800000u),vec3(0.0),true); return ls_make(atanh(a.v),a.d/(1.0-a.v*a.v),true);",
        ),
        "ls_sqrt" => (
            1,
            "if(!a.ok||a.v<0.0) return ls_bad(); float v=sqrt(a.v); return ls_make(v,a.d/max(2.0*v,1e-30),true);",
        ),
        "ls_cbrt" => (
            1,
            "float v=sign(a.v)*pow(abs(a.v),1.0/3.0); return ls_make(v,a.d/max(3.0*v*v,1e-30),a.ok);",
        ),
        "ls_abs" => (1, "return ls_make(abs(a.v),sign(a.v)*a.d,a.ok);"),
        "ls_sign" => (1, "return ls_make(sign(a.v),vec3(0.0),a.ok);"),
        "ls_floor" => (1, "return ls_make(floor(a.v),vec3(0.0),a.ok);"),
        "ls_ceil" => (1, "return ls_make(ceil(a.v),vec3(0.0),a.ok);"),
        "ls_round" => (
            1,
            "return ls_make(sign(a.v)*floor(abs(a.v)+0.5),vec3(0.0),a.ok);",
        ),
        "ls_trunc" => (1, "return ls_make(trunc(a.v),vec3(0.0),a.ok);"),
        "ls_exp" => (1, "float v=exp(a.v); return ls_make(v,v*a.d,a.ok);"),
        "ls_ln" => (
            1,
            "if(!a.ok||a.v<0.0) return ls_bad(); if(a.v==0.0) return LsSample(uintBitsToFloat(0xFF800000u),vec3(0.0),true); return ls_make(log(a.v),a.d/a.v,true);",
        ),
        "ls_min" => (
            2,
            "if(!a.ok||!b.ok) return ls_bad(); if(a.v<=b.v) return a; return b;",
        ),
        "ls_max" => (
            2,
            "if(!a.ok||!b.ok) return ls_bad(); if(a.v>=b.v) return a; return b;",
        ),
        "ls_eq" => (2, "return ls_make(a.v==b.v?1.0:0.0,vec3(0.0),a.ok&&b.ok);"),
        "ls_ne" => (2, "return ls_make(a.v!=b.v?1.0:0.0,vec3(0.0),a.ok&&b.ok);"),
        "ls_lt" => (2, "return ls_make(a.v<b.v?1.0:0.0,vec3(0.0),a.ok&&b.ok);"),
        "ls_le" => (2, "return ls_make(a.v<=b.v?1.0:0.0,vec3(0.0),a.ok&&b.ok);"),
        "ls_gt" => (2, "return ls_make(a.v>b.v?1.0:0.0,vec3(0.0),a.ok&&b.ok);"),
        "ls_ge" => (2, "return ls_make(a.v>=b.v?1.0:0.0,vec3(0.0),a.ok&&b.ok);"),
        "ls_and" => (
            2,
            "return ls_make(a.v!=0.0&&b.v!=0.0?1.0:0.0,vec3(0.0),a.ok&&(a.v==0.0||b.ok));",
        ),
        "ls_or" => (
            2,
            "return ls_make(a.v!=0.0||b.v!=0.0?1.0:0.0,vec3(0.0),a.ok&&(a.v!=0.0||b.ok));",
        ),
        "ls_require" => (2, "return ls_make(a.v,a.d,a.ok&&b.ok);"),
        "ls_select" => (
            3,
            "if(!a.ok) return ls_bad(); if(a.v!=0.0) return b; return c;",
        ),
        _ => unreachable!("unknown compiler operation: {name}"),
    };
    let args = match arity {
        1 => "LsSample a",
        2 => "LsSample a,LsSample b",
        _ => "LsSample a,LsSample b,LsSample c",
    };
    format!("LsSample {name}({args}) {{ {body} }}\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shares_subexpressions_and_eliminates_dead_code() {
        let mut b = Builder::new(2, 32).unwrap();
        let x = b.input(0).unwrap();
        let a = b.apply(Op::Sin, &[x]).unwrap();
        let same = b.apply(Op::Sin, &[x]).unwrap();
        assert_eq!(a, same);
        b.apply(Op::Cos, &[x]).unwrap();
        let p = b.finish(a).unwrap();
        assert_eq!(p.nodes, 2);
        assert!(!p.prelude.contains("LsSample ls_cos"));
    }
    #[test]
    fn enforces_resource_and_domain_contracts() {
        assert!(Builder::new(4, 10).is_err());
        let mut b = Builder::new(2, 3).unwrap();
        assert!(b.constant(f64::INFINITY).is_err());
        let x = b.input(0).unwrap();
        let y = b.input(1).unwrap();
        assert_eq!(b.apply(Op::Pow, &[x, y]), Err(Error::UnsupportedPower));
        let c = b.constant(2.0).unwrap();
        assert_eq!(b.apply(Op::Add, &[x, c]), Err(Error::NodeLimit));
    }
    #[test]
    fn infinite_values_are_defined_but_nan_is_not() {
        assert!(PRELUDE.contains("if(!ok||isnan(v)) return ls_bad();"));
        assert!(helper("ls_ln").contains("0xFF800000u"));
        assert!(helper("ls_ln").contains("a.v<0.0"));
        assert!(helper("ls_atanh").contains("abs(a.v)>1.0"));
        // Helpers without a defined-infinite boundary are unchanged.
        assert_eq!(
            helper("ls_add"),
            "LsSample ls_add(LsSample a,LsSample b) { return ls_make(a.v+b.v,a.d+b.d,a.ok&&b.ok); }\n"
        );
        assert_eq!(
            helper("ls_div"),
            "LsSample ls_div(LsSample a,LsSample b) { if(!a.ok||!b.ok||b.v==0.0) return ls_bad(); float v=a.v/b.v; return ls_make(v,(a.d-v*b.d)/b.v,true); }\n"
        );
        let mut b = Builder::new(1, 10).unwrap();
        let x = b.input(0).unwrap();
        let n = b.apply(Op::Sin, &[x]).unwrap();
        let p = b.finish(n).unwrap();
        assert!(!p.prelude.contains("0xFF800000u") && !p.prelude.contains("ls_ln"));
    }
    #[test]
    fn specializes_real_powers() {
        assert_eq!(rational(1.0 / 3.0), Some((1, 3)));
        assert_eq!(rational(-2.0 / 3.0), Some((2, 3)));
        let mut b = Builder::new(1, 10).unwrap();
        let x = b.input(0).unwrap();
        let c = b.constant(1.0 / 3.0).unwrap();
        let n = b.apply(Op::Pow, &[x, c]).unwrap();
        assert!(b.finish(n).unwrap().function.contains("true, true"));
    }
    /// GLSL ES 3.00 forbids `?:` on structs ("ternary operator is not allowed for structures"),
    /// and Rust tests cannot compile GLSL, so guard every helper's text against the pattern.
    #[test]
    fn no_helper_selects_a_struct_with_the_ternary_operator() {
        let names = [
            "ls_neg", "ls_add", "ls_sub", "ls_mul", "ls_div", "ls_rem", "ls_mod", "ls_pow", "ls_sin", "ls_cos",
            "ls_tan", "ls_asin", "ls_acos", "ls_atan", "ls_atan2", "ls_sinh", "ls_cosh", "ls_tanh", "ls_asinh",
            "ls_acosh", "ls_atanh", "ls_sqrt", "ls_cbrt", "ls_abs", "ls_sign", "ls_floor", "ls_ceil", "ls_round",
            "ls_trunc", "ls_exp", "ls_ln", "ls_min", "ls_max", "ls_eq", "ls_ne", "ls_lt", "ls_le", "ls_gt",
            "ls_ge", "ls_and", "ls_or", "ls_require", "ls_select",
        ];
        for name in names {
            let text = helper(name);
            let squashed: String = text.chars().filter(|c| !c.is_whitespace()).collect();
            for (at, _) in squashed.match_indices(['?', ':']) {
                assert!(
                    !squashed[at + 1..].starts_with("ls_"),
                    "{name} selects a struct with a ternary: ...{}",
                    &squashed[at.saturating_sub(20)..(at + 30).min(squashed.len())]
                );
            }
        }
    }

    #[test]
    fn rem_and_mod_by_infinity_mirror_the_cpu() {
        // CPU: rem(x, +-inf) = x; mod(x, inf) = x for x >= 0 and x + inf = inf
        // for x < 0; an infinite dividend or a zero divisor is undefined.
        let rem = helper("ls_rem");
        let modulo = helper("ls_mod");
        assert!(rem.contains("if(isinf(b.v)) { if(isinf(a.v)) return ls_bad(); return ls_make(a.v,a.d,true); }"));
        assert!(modulo.contains("if(isinf(a.v)) return ls_bad();"));
        assert!(modulo.contains("return ls_make(a.v+b.v,vec3(0.0),true);"));
        assert!(rem.contains("b.v==0.0) return ls_bad()"));
        // The finite-divisor path is unchanged.
        assert!(rem.contains("float q=trunc(a.v/b.v); return ls_make(a.v-q*b.v,a.d-q*b.d,true);"));
    }
}
