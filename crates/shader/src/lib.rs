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
    /// Parameter `index` of loop `loop_id`, as it stands at the start of a pass.
    State { loop_id: usize, index: usize },
    Loop(LoopNode),
}

/// What a branch of a loop body does when its condition holds.
#[derive(Clone, Debug)]
pub enum Action {
    /// Leave the loop with this value.
    Result(Id),
    /// Go round again with these values as the new parameters, all computed from the old ones.
    Next(Vec<Id>),
}
/// One branch of a loop body. A missing condition always holds. Conditions are read as the
/// piecewise `ls_select` reads them: undefined is false.
#[derive(Clone, Debug)]
pub struct Arm {
    pub condition: Option<Id>,
    pub action: Action,
}
#[derive(Clone, Debug)]
struct LoopNode {
    id: usize,
    init: Vec<Id>,
    limit: usize,
    arms: Vec<Arm>,
}
struct OpenLoop {
    id: usize,
    init: Vec<Id>,
    limit: usize,
}
struct Emit<'a> {
    operations: &'a mut BTreeSet<String>,
    phases: &'a mut Vec<Phase>,
    constants: &'a mut Vec<f64>,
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
    /// The loop each node belongs to, if it was built inside one (its body, not the outer program).
    scopes: Vec<Option<usize>>,
    open: Option<OpenLoop>,
    loops: usize,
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
            scopes: vec![],
            open: None,
            loops: 0,
        })
    }
    /// Keep numeric values out of shader source. Constant occurrences retain
    /// distinct identities even when their current values happen to coincide.
    pub fn parameterize_constants(&mut self) {
        self.uniform_constants = true;
    }
    fn intern(&mut self, key: String, node: Node) -> Result<Id, Error> {
        // Inside a loop body a node is emitted inside the loop, so it must not be shared with
        // (or by) the outer program.
        let scope = self.open.as_ref().map(|o| o.id);
        let key = match scope {
            Some(id) => format!("L{id}:{key}"),
            None => key,
        };
        if let Some(id) = self.keys.get(&key) {
            return Ok(*id);
        }
        if self.nodes.len() >= self.limit {
            return Err(Error::NodeLimit);
        }
        let id = Id(self.nodes.len());
        self.nodes.push(node);
        self.scopes.push(scope);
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
    /// Open a loop whose parameters start at `init`. Returns one id per parameter for the body to
    /// read; every node built until `end_loop` is part of the body. One loop at a time, and a
    /// loop of at most `limit` passes (the pass count the CPU evaluator allows).
    pub fn begin_loop(&mut self, init: &[Id], limit: usize) -> Result<Vec<Id>, Error> {
        if self.open.is_some()
            || limit == 0
            || limit > 4096
            || init.is_empty()
            || init.len() > 8
            || init.iter().any(|i| i.0 >= self.nodes.len())
        {
            return Err(Error::InvalidArguments);
        }
        let id = self.loops;
        self.loops += 1;
        self.open = Some(OpenLoop { id, init: init.to_vec(), limit });
        (0..init.len())
            .map(|index| self.intern(format!("state{index}"), Node::State { loop_id: id, index }))
            .collect()
    }
    /// Close the loop: the branches are tried in order, the first whose condition holds acts, and
    /// none holding leaves the value undefined, as does running out of passes. Returns the value.
    pub fn end_loop(&mut self, arms: Vec<Arm>) -> Result<Id, Error> {
        let open = self.open.take().ok_or(Error::InvalidArguments)?;
        let known = |i: &Id| i.0 < self.nodes.len();
        let ok = !arms.is_empty()
            && arms.iter().all(|a| {
                a.condition.iter().all(known)
                    && match &a.action {
                        Action::Result(v) => known(v),
                        Action::Next(args) => args.len() == open.init.len() && args.iter().all(known),
                    }
            });
        if !ok {
            return Err(Error::InvalidArguments);
        }
        self.intern(
            format!("loop{}", open.id),
            Node::Loop(LoopNode { id: open.id, init: open.init, limit: open.limit, arms }),
        )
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
            match &self.nodes[id.0] {
                Node::Apply(_, args) => pending.extend(args.iter().copied()),
                Node::Loop(l) => {
                    pending.extend(l.init.iter().copied());
                    for arm in &l.arms {
                        pending.extend(arm.condition);
                        match &arm.action {
                            Action::Result(v) => pending.push(*v),
                            Action::Next(args) => pending.extend(args.iter().copied()),
                        }
                    }
                }
                _ => {}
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
        let mut emit = Emit { operations: &mut operations, phases: &mut phases, constants: &mut constants };
        for (i, node) in self.nodes.iter().enumerate().filter(|(i, _)| live[*i] && self.scopes[*i].is_none()) {
            self.emit(i, node, centered, &mut emit, &live, &mut function)?;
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

    /// The GLSL for node `i`. A loop is emitted whole, with its body inside the `for`.
    fn emit(
        &self,
        i: usize,
        node: &Node,
        centered: bool,
        e: &mut Emit,
        live: &[bool],
        function: &mut String,
    ) -> Result<(), Error> {
        if let Node::Loop(l) = node {
            return self.emit_loop(i, l, centered, e, live, function);
        }
        let rhs = if let Node::State { loop_id, index } = node {
            format!("l{loop_id}s{index}")
        } else {
            self.rhs(node, centered, e)?
        };
        writeln!(function, "  LsSample n{i} = {rhs};").unwrap();
        Ok(())
    }
    fn emit_loop(
        &self,
        i: usize,
        l: &LoopNode,
        centered: bool,
        e: &mut Emit,
        live: &[bool],
        function: &mut String,
    ) -> Result<(), Error> {
        let id = l.id;
        for (k, init) in l.init.iter().enumerate() {
            writeln!(function, "  LsSample l{id}s{k} = n{};", init.0).unwrap();
        }
        writeln!(function, "  LsSample n{i} = ls_bad();").unwrap();
        writeln!(function, "  for(int it{id}=0;it{id}<{};it{id}++) {{", l.limit).unwrap();
        let mut inner = String::new();
        for (j, node) in self.nodes.iter().enumerate() {
            if live[j] && self.scopes[j] == Some(id) {
                self.emit(j, node, centered, e, live, &mut inner)?;
            }
        }
        function.push_str(&inner.replace("\n  ", "\n    ").replacen("  ", "    ", 1));
        let mut open = false;
        let mut closed = false;
        for arm in &l.arms {
            let head = match (arm.condition, open) {
                (Some(c), false) => format!("    if(n{0}.ok&&n{0}.v!=0.0) {{", c.0),
                (Some(c), true) => format!(" else if(n{0}.ok&&n{0}.v!=0.0) {{", c.0),
                (None, false) => "    {".to_string(),
                (None, true) => " else {".to_string(),
            };
            function.push_str(&head);
            match &arm.action {
                Action::Result(v) => write!(function, " n{i}=n{}; break; }}", v.0).unwrap(),
                Action::Next(args) => {
                    e.operations.insert("ls_nz".to_string());
                    for (k, a) in args.iter().enumerate() {
                        write!(function, " LsSample t{k}=ls_nz(n{});", a.0).unwrap();
                    }
                    for k in 0..args.len() {
                        write!(function, " l{id}s{k}=t{k};").unwrap();
                    }
                    function.push_str(" }");
                }
            }
            open = true;
            if arm.condition.is_none() {
                closed = true;
                break;
            }
        }
        // No branch taken: the value is undefined, as at the end of a piecewise on the CPU.
        if !closed {
            function.push_str(if open { " else { break; }" } else { "    { break; }" });
        }
        function.push_str("\n  }\n");
        Ok(())
    }
    fn rhs(&self, node: &Node, centered: bool, e: &mut Emit) -> Result<String, Error> {
        Ok(match node {
                Node::Constant(c) => {
                    let value = if self.uniform_constants {
                        uniform_constant(e.constants, *c)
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
                    if e.phases.len() >= 48 {
                        return Err(Error::NodeLimit);
                    }
                    let index = e.phases.len();
                    e.phases.push(phase);
                    e.operations.insert(op.name());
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
                    e.operations.insert(Op::Pow.name());
                    if self.uniform_constants {
                        let allowed =
                            uniform_constant(e.constants, if allowed { 1.0 } else { 0.0 });
                        let odd = uniform_constant(e.constants, if odd { 1.0 } else { 0.0 });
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
                    e.operations.insert(op.name());
                    format!(
                        "{}({})",
                        op.name(),
                        args.iter()
                            .map(|id| format!("n{}", id.0))
                            .collect::<Vec<_>>()
                            .join(",")
                    )
                }
                            Node::State { .. } | Node::Loop(_) => unreachable!("handled by emit"),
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
        "ls_nz" => (1, "if(a.v==0.0) a.v=0.0; return a;"),
        "ls_require" => (2, "return ls_make(a.v,a.d,a.ok&&b.ok);"),
        "ls_select" => (
            3,
            "if(a.ok&&a.v!=0.0) return b; return c;",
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
    fn counting_loop(b: &mut Builder, limit: usize) -> Result<Id, Error> {
        let zero = b.constant(0.0)?;
        let state = b.begin_loop(&[zero], limit)?;
        let three = b.constant(3.0)?;
        let one = b.constant(1.0)?;
        let done = b.apply(Op::Ge, &[state[0], three])?;
        let next = b.apply(Op::Add, &[state[0], one])?;
        b.end_loop(vec![
            Arm { condition: Some(done), action: Action::Result(state[0]) },
            Arm { condition: None, action: Action::Next(vec![next]) },
        ])
    }
    #[test]
    fn a_loop_is_one_body_in_a_for_with_the_state_carried() {
        let mut b = Builder::new(1, 32).unwrap();
        let root = counting_loop(&mut b, 100).unwrap();
        let p = b.finish(root).unwrap();
        let f = &p.function;
        assert!(f.contains("for(int it0=0;it0<100;it0++)"), "{f}");
        assert!(f.contains("LsSample l0s0 = n0;"), "{f}");
        assert!(f.contains("break;") && f.contains("l0s0=t0;"), "{f}");
        // The body is emitted inside the for, after its opening and before the branches.
        let open = f.find("for(int").unwrap();
        let first_branch = f.find("if(n").unwrap();
        let state_read = f.find("= l0s0;").unwrap();
        assert!(open < state_read && state_read < first_branch, "{f}");
        assert!(p.prelude.contains("LsSample ls_nz"));
    }
    #[test]
    fn a_body_costs_its_nodes_once_whatever_the_pass_count() {
        let count = |limit| {
            let mut b = Builder::new(1, 32).unwrap();
            let root = counting_loop(&mut b, limit).unwrap();
            b.finish(root).unwrap().nodes
        };
        assert_eq!(count(10), count(1000));
    }
    #[test]
    fn body_nodes_are_never_shared_with_the_outer_program() {
        let mut b = Builder::new(1, 64).unwrap();
        let x = b.input(0).unwrap();
        let one_outside = b.apply(Op::Sin, &[x]).unwrap();
        let state = b.begin_loop(&[x], 5).unwrap();
        // The same expression inside the body is a different node.
        let inside_x = b.input(0).unwrap();
        assert_ne!(inside_x, x);
        let sin_inside = b.apply(Op::Sin, &[inside_x]).unwrap();
        assert_ne!(sin_inside, one_outside);
        let result = b.apply(Op::Add, &[sin_inside, state[0]]).unwrap();
        let root = b.end_loop(vec![Arm { condition: None, action: Action::Result(result) }]).unwrap();
        // After the loop the outer node is again the one to find.
        assert_eq!(b.apply(Op::Sin, &[x]).unwrap(), one_outside);
        let both = b.apply(Op::Add, &[root, one_outside]).unwrap();
        let f = b.finish(both).unwrap().function;
        // Every node is declared before use, and the loop's local nodes only inside its braces.
        let close = f.rfind("\n  }\n").unwrap();
        let local = f.find(&format!("LsSample n{} ", sin_inside.0)).unwrap();
        assert!(local < close);
        assert!(f.find(&format!("LsSample n{} ", one_outside.0)).unwrap() < f.find("for(int").unwrap());
    }
    #[test]
    fn loops_are_checked() {
        let mut b = Builder::new(1, 32).unwrap();
        let x = b.input(0).unwrap();
        assert_eq!(b.end_loop(vec![]), Err(Error::InvalidArguments));
        assert!(b.begin_loop(&[], 5).is_err());
        assert!(b.begin_loop(&[x], 0).is_err());
        assert!(b.begin_loop(&[x], 5000).is_err());
        let state = b.begin_loop(&[x], 5).unwrap();
        assert!(b.begin_loop(&[x], 5).is_err(), "no nested loops");
        // A branch that carries the wrong number of parameters is refused.
        assert_eq!(
            b.end_loop(vec![Arm { condition: None, action: Action::Next(vec![state[0], state[0]]) }]),
            Err(Error::InvalidArguments)
        );
    }
    /// A loop that runs out of passes, or whose branches all fail, is undefined.
    #[test]
    fn a_loop_without_a_final_branch_ends_undefined() {
        let mut b = Builder::new(1, 32).unwrap();
        let x = b.input(0).unwrap();
        let state = b.begin_loop(&[x], 5).unwrap();
        let c = b.apply(Op::Gt, &[state[0], x]).unwrap();
        let root = b.end_loop(vec![Arm { condition: Some(c), action: Action::Result(state[0]) }]).unwrap();
        let f = b.finish(root).unwrap().function;
        assert!(f.contains(&format!("LsSample n{} = ls_bad();", root.0)));
        assert!(f.contains("else { break; }"));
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
            "ls_ge", "ls_and", "ls_or", "ls_nz", "ls_require", "ls_select",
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
