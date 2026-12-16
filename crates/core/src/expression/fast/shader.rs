//! Lower the existing resolved/inlined expression tree into the reusable shader DAG.
use super::*;
use locus_shader::{Action, Arm, Builder, Id, Op, Program};

impl FastProgram {
    /// Compile a real scalar expression into GLSL ES 3.00. Inputs map to p.x/y/z.
    /// Unsupported constructs return a reason; callers retain the f64 evaluator.
    pub fn to_shader(&self, node_limit: usize) -> Result<Program, String> {
        self.shader_impl(node_limit, false)
    }
    pub fn to_centered_shader(&self, node_limit: usize) -> Result<Program, String> {
        self.shader_impl(node_limit, true)
    }
    /// Preserve the zero set while removing root multiplicity and root-boundary
    /// derivative singularities. This is for graphing only, never value evaluation.
    pub fn zero_set_shader(&self, node_limit: usize) -> Result<Program, String> {
        self.zero_set_root()
            .to_centered_shader(node_limit)
    }
    fn zero_set_root(&self) -> Self {
        let mut root = &self.root;
        loop {
            root = match root {
                Node::F1(F1::Abs | F1::Sqrt | F1::Cbrt, _, a) => a,
                Node::Bin(Bin::Pow, a, e) | Node::F2(F2::Pow, a, e)
                    if constant_value(e).is_some_and(|e| e > 0.0) =>
                {
                    a
                }
                Node::F2(F2::NthRoot, a, n) if constant_value(n).is_some_and(|n| n > 0.0) => a,
                _ => break,
            };
        }
        Self::from_root(root.clone(), self.slots, self.inputs, self.is_bool)
    }
    /// The zero set of a polar-implicit field in Cartesian x, y (shader inputs 0, 1).
    /// `self` has inputs `names`; `r` is bound to `sqrt(x^2+y^2)` and `theta` and
    /// `parameter` to the principal angle `atan2(y, x)` in `[-pi, pi]` (degrees when
    /// `degrees`, via the same `atan2 * 180/pi` as `F2::Atan2Degrees`), exactly the
    /// values the CPU polar contour substitutes. The principal angle jumps across
    /// the negative x axis; the field inherits that cut.
    pub fn polar_zero_set_shader(
        &self,
        names: &[&str],
        parameter: &str,
        degrees: bool,
        node_limit: usize,
    ) -> Result<Program, String> {
        if names.len() != self.inputs || matches!(parameter, "x" | "y" | "r") {
            return Err("polar inputs do not match the program".into());
        }
        let program = self.zero_set_root();
        let mut b = Builder::new(2, node_limit).map_err(|e| e.to_string())?;
        b.parameterize_constants();
        let x = b.input(0).map_err(|e| e.to_string())?;
        let y = b.input(1).map_err(|e| e.to_string())?;
        let xx = apply(&mut b, Op::Mul, &[x, x])?;
        let yy = apply(&mut b, Op::Mul, &[y, y])?;
        let sum = apply(&mut b, Op::Add, &[xx, yy])?;
        let r = apply(&mut b, Op::Sqrt, &[sum])?;
        let mut theta = apply(&mut b, Op::Atan2, &[y, x])?;
        if degrees {
            let k = constant(&mut b, 180.0 / std::f64::consts::PI)?;
            theta = apply(&mut b, Op::Mul, &[theta, k])?;
        }
        let mut slots = vec![None; program.slots];
        for (slot, name) in slots.iter_mut().zip(names) {
            *slot = Some(match *name {
                "x" => x,
                "y" => y,
                "r" => r,
                "theta" => theta,
                n if n == parameter => theta,
                _ => return Err("unbound polar input".into()),
            });
        }
        let root = lower(&program.root, &mut b, &mut slots)?;
        b.finish_centered(root).map_err(|e| e.to_string())
    }
    /// The restriction groups of a field as one 0/1 program (`locus_eval`, not
    /// centered): AND across groups, OR within a group, as `FastRestricted::eval`
    /// and `FastRegion::contains` apply them. A point is inside iff the sample is
    /// valid and its value is nonzero. The caller must prove every condition
    /// defined over the viewport: an undefined condition is `false` on the CPU
    /// but invalidates an `Or` here. Fails for no groups or an empty group.
    pub fn restriction_shader(
        groups: &[Vec<&FastProgram>],
        node_limit: usize,
    ) -> Result<Program, String> {
        let inputs = groups
            .iter()
            .flatten()
            .map(|p| p.inputs)
            .next()
            .ok_or("no restriction")?;
        let mut b = Builder::new(inputs, node_limit).map_err(|e| e.to_string())?;
        // Numbers (a slider bound in `{x<a}`) travel as uniforms, so moving the slider does not
        // change the program text and so does not recompile it.
        b.parameterize_constants();
        let mask = lower_groups(&mut b, groups, inputs)?;
        b.finish(mask).map_err(|e| e.to_string())
    }
    /// A fill predicate (`locus_eval`, not centered; inside iff valid and nonzero).
    /// With `relation`, `self` is a numeric field `f` and the predicate is
    /// `f <relation> 0` (and `f` finite, as the CPU treats an infinite final value
    /// as undefined); otherwise `self` must be a boolean program. Optional
    /// restriction groups are ANDed in (see `restriction_shader`). An undefined
    /// predicate is invalid, which the CPU also treats as outside.
    pub fn fill_shader(
        &self,
        relation: Option<FillRelation>,
        groups: &[Vec<&FastProgram>],
        node_limit: usize,
    ) -> Result<Program, String> {
        if relation.is_none() != self.is_bool {
            return Err("fill predicate needs a boolean program or a relation".into());
        }
        let mut b = Builder::new(self.inputs, node_limit).map_err(|e| e.to_string())?;
        // As for a mask: a slider inside the predicate (`y<=a sin(x)`) is a uniform, not a recompile.
        b.parameterize_constants();
        let mut slots = (0..self.inputs)
            .map(|i| b.input(i).map(Some))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        slots.resize(self.slots, None);
        let root = lower(&self.root, &mut b, &mut slots)?;
        let mut predicate = match relation {
            Some(relation) => {
                let zero = constant(&mut b, 0.0)?;
                let cmp = apply(
                    &mut b,
                    match relation {
                        FillRelation::Less => Op::Lt,
                        FillRelation::LessOrEqual => Op::Le,
                        FillRelation::Greater => Op::Gt,
                        FillRelation::GreaterOrEqual => Op::Ge,
                    },
                    &[root, zero],
                )?;
                // inf - inf is NaN, which is invalid: an infinite field is outside.
                let spread = apply(&mut b, Op::Sub, &[root, root])?;
                let finite = apply(&mut b, Op::Eq, &[spread, zero])?;
                apply(&mut b, Op::And, &[cmp, finite])?
            }
            None => root,
        };
        if !groups.is_empty() {
            let mask = lower_groups(&mut b, groups, self.inputs)?;
            predicate = apply(&mut b, Op::And, &[predicate, mask])?;
        }
        b.finish(predicate).map_err(|e| e.to_string())
    }
    fn shader_impl(&self, node_limit: usize, centered: bool) -> Result<Program, String> {
        let mut b = Builder::new(self.inputs, node_limit).map_err(|e| e.to_string())?;
        if centered {
            b.parameterize_constants();
        }
        let mut slots = (0..self.inputs)
            .map(|i| b.input(i).map(Some))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        slots.resize(self.slots, None);
        let root = lower(&self.root, &mut b, &mut slots)?;
        if centered {
            b.finish_centered(root)
        } else {
            b.finish(root)
        }
        .map_err(|e| e.to_string())
    }
}
/// How a numeric field compares to zero for a shader fill predicate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FillRelation {
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
}
fn lower_groups(b: &mut Builder, groups: &[Vec<&FastProgram>], inputs: usize) -> Result<Id, String> {
    let mut mask: Option<Id> = None;
    for group in groups {
        let mut any: Option<Id> = None;
        for program in group {
            if program.inputs != inputs || !program.is_bool {
                return Err("restriction must be a boolean program over the same inputs".into());
            }
            let mut slots = (0..inputs)
                .map(|i| b.input(i).map(Some))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?;
            slots.resize(program.slots, None);
            let id = lower(&program.root, b, &mut slots)?;
            any = Some(match any {
                Some(a) => apply(b, Op::Or, &[a, id])?,
                None => id,
            });
        }
        let any = any.ok_or("empty restriction group")?;
        mask = Some(match mask {
            Some(m) => apply(b, Op::And, &[m, any])?,
            None => any,
        });
    }
    mask.ok_or_else(|| "no restriction".into())
}
fn apply(b: &mut Builder, op: Op, args: &[Id]) -> Result<Id, String> {
    b.apply(op, args).map_err(|e| e.to_string())
}
fn constant(b: &mut Builder, n: f64) -> Result<Id, String> {
    b.constant(n).map_err(|e| e.to_string())
}
fn constant_value(n: &Node) -> Option<f64> {
    fn closed(n: &Node) -> bool {
        match n {
            Node::Const(_) => true,
            Node::Neg(a) | Node::F1(_, _, a) => closed(a),
            Node::Bin(_, a, b)
            | Node::F2(_, a, b)
            | Node::Cmp(_, a, b)
            | Node::And(a, b)
            | Node::Or(a, b) => closed(a) && closed(b),
            Node::MinMax(_, a) | Node::Chain(a, _) => a.iter().all(closed),
            _ => false,
        }
    }
    closed(n).then(|| eval(n, &mut [])).flatten()
}
fn lower(n: &Node, b: &mut Builder, slots: &mut [Option<Id>]) -> Result<Id, String> {
    if let Some(c) = constant_value(n) {
        return constant(b, c);
    }
    let one = |b: &mut Builder| constant(b, 1.0);
    match n {
        Node::Const(c) => constant(b, *c),
        Node::Slot(i) => slots
            .get(*i)
            .copied()
            .flatten()
            .ok_or_else(|| "unbound shader input".into()),
        Node::Neg(a) => {
            let a = lower(a, b, slots)?;
            apply(b, Op::Neg, &[a])
        }
        Node::Bin(op, a, c) => {
            let a = lower(a, b, slots)?;
            let c = lower(c, b, slots)?;
            apply(
                b,
                match op {
                    Bin::Add => Op::Add,
                    Bin::Sub => Op::Sub,
                    Bin::Mul => Op::Mul,
                    Bin::Div => Op::Div,
                    Bin::Rem => Op::Rem,
                    Bin::Pow => Op::Pow,
                },
                &[a, c],
            )
        }
        Node::Cmp(op, a, c) => {
            let a = lower(a, b, slots)?;
            let c = lower(c, b, slots)?;
            apply(b, comparison(*op), &[a, c])
        }
        Node::And(a, c) | Node::Or(a, c) => {
            let a = lower(a, b, slots)?;
            let c = lower(c, b, slots)?;
            apply(
                b,
                if matches!(n, Node::And(..)) {
                    Op::And
                } else {
                    Op::Or
                },
                &[a, c],
            )
        }
        Node::Chain(args, ops) => {
            let mut prev = lower(&args[0], b, slots)?;
            let mut result = one(b)?;
            for (op, arg) in ops.iter().zip(&args[1..]) {
                let next = lower(arg, b, slots)?;
                let cmp = apply(b, comparison(*op), &[prev, next])?;
                result = apply(b, Op::And, &[result, cmp])?;
                prev = next;
            }
            Ok(result)
        }
        Node::Piece(branches) => {
            // A missing default is invalid, rather than the numerical value zero.
            let zero = constant(b, 0.0)?;
            let mut result = apply(b, Op::Div, &[zero, zero])?;
            for (condition, value) in branches.iter().rev() {
                let value = lower(value, b, slots)?;
                result = if let Some(condition) = condition {
                    let c = lower(condition, b, slots)?;
                    apply(b, Op::Select, &[c, value, result])?
                } else {
                    value
                };
            }
            Ok(result)
        }
        Node::MinMax(max, args) => {
            let mut result = lower(&args[0], b, slots)?;
            for arg in &args[1..] {
                let a = lower(arg, b, slots)?;
                result = apply(b, if *max { Op::Max } else { Op::Min }, &[result, a])?;
            }
            Ok(result)
        }
        Node::Let(bindings, body) => {
            let saved = slots.to_vec();
            let mut required = Vec::with_capacity(bindings.len());
            for (slot, value) in bindings {
                let value = lower(value, b, slots)?;
                slots[*slot] = Some(value);
                required.push(value);
            }
            let result = lower(body, b, slots);
            slots.copy_from_slice(&saved);
            let mut result = result?;
            for value in required {
                result = apply(b, Op::Require, &[result, value])?;
            }
            Ok(result)
        }
        Node::F1(f, degrees, arg) => {
            let mut a = lower(arg, b, slots)?;
            let input_angle =
                matches!(f, F1::Sin | F1::Cos | F1::Tan | F1::Csc | F1::Sec | F1::Cot);
            if *degrees && input_angle {
                let k = constant(b, std::f64::consts::PI / 180.0)?;
                a = apply(b, Op::Mul, &[a, k])?;
            }
            let op = match f {
                F1::Sin | F1::Csc => Op::Sin,
                F1::Cos | F1::Sec => Op::Cos,
                F1::Tan | F1::Cot => Op::Tan,
                F1::Asin | F1::Acsc => Op::Asin,
                F1::Acos | F1::Asec => Op::Acos,
                F1::Atan => Op::Atan,
                F1::Acot => Op::Atan2,
                F1::Sinh | F1::Csch => Op::Sinh,
                F1::Cosh | F1::Sech => Op::Cosh,
                F1::Tanh | F1::Coth => Op::Tanh,
                F1::Asinh => Op::Asinh,
                F1::Acosh => Op::Acosh,
                F1::Atanh => Op::Atanh,
                F1::Sqrt => Op::Sqrt,
                F1::Cbrt => Op::Cbrt,
                F1::IsDefined => return Err("Definedness checks require CPU evaluation".into()),
                F1::Erf | F1::Erfc => {
                    return Err("error functions require CPU evaluation".into());
                }
                F1::Abs => Op::Abs,
                F1::Sign => Op::Sign,
                F1::Floor => Op::Floor,
                F1::Ceil => Op::Ceil,
                F1::Round => Op::Round,
                F1::Trunc => Op::Trunc,
                F1::Exp => Op::Exp,
                F1::Ln | F1::Log10 | F1::Log2 => Op::Ln,
            };
            if matches!(f, F1::Acsc | F1::Asec) {
                let o = one(b)?;
                a = apply(b, Op::Div, &[o, a])?;
            }
            let mut result = if matches!(f, F1::Acot) {
                let o = one(b)?;
                apply(b, op, &[o, a])?
            } else {
                apply(b, op, &[a])?
            };
            if matches!(
                f,
                F1::Csc | F1::Sec | F1::Cot | F1::Csch | F1::Sech | F1::Coth
            ) {
                let o = one(b)?;
                result = apply(b, Op::Div, &[o, result])?;
            }
            if matches!(f, F1::Log10 | F1::Log2) {
                let k = constant(
                    b,
                    if matches!(f, F1::Log10) {
                        10f64.ln()
                    } else {
                        2f64.ln()
                    },
                )?;
                result = apply(b, Op::Div, &[result, k])?;
            }
            if *degrees
                && !input_angle
                && matches!(
                    f,
                    F1::Asin | F1::Acos | F1::Atan | F1::Acsc | F1::Asec | F1::Acot
                )
            {
                let k = constant(b, 180.0 / std::f64::consts::PI)?;
                result = apply(b, Op::Mul, &[result, k])?;
            }
            Ok(result)
        }
        Node::F2(f, a, c) => {
            let a = lower(a, b, slots)?;
            // Fold constant root degrees and rounding scales on the f64 host.
            if matches!(f, F2::NthRoot) {
                let degree = constant_value(c)
                    .filter(|x| *x != 0.0)
                    .ok_or("shader nthroot requires a nonzero constant degree")?;
                let exponent = constant(b, 1.0 / degree)?;
                return apply(b, Op::Pow, &[a, exponent]);
            }
            if matches!(f, F2::Round) {
                let digits = constant_value(c)
                    .filter(|x| x.fract() == 0.0 && x.abs() <= 37.0)
                    .ok_or("shader round requires constant digits between -37 and 37")?;
                let scale = constant(b, 10f64.powf(digits))?;
                let scaled = apply(b, Op::Mul, &[a, scale])?;
                let rounded = apply(b, Op::Round, &[scaled])?;
                return apply(b, Op::Div, &[rounded, scale]);
            }
            let c = lower(c, b, slots)?;
            match f {
                F2::Pow => apply(b, Op::Pow, &[a, c]),
                F2::Mod => apply(b, Op::Mod, &[a, c]),
                F2::Atan2 => apply(b, Op::Atan2, &[a, c]),
                F2::Atan2Degrees => {
                    let r = apply(b, Op::Atan2, &[a, c])?;
                    let k = constant(b, 180.0 / std::f64::consts::PI)?;
                    apply(b, Op::Mul, &[r, k])
                }
                F2::LogBase => {
                    // ln(0) is -inf, but log is undefined (as on the CPU) unless
                    // a > 0, base > 0 and base != 1.
                    let zero = constant(b, 0.0)?;
                    let one = constant(b, 1.0)?;
                    let undefined = apply(b, Op::Div, &[zero, zero])?;
                    let a_positive = apply(b, Op::Gt, &[a, zero])?;
                    let base_positive = apply(b, Op::Gt, &[c, zero])?;
                    let base_not_one = apply(b, Op::Ne, &[c, one])?;
                    let base_ok = apply(b, Op::And, &[base_positive, base_not_one])?;
                    let positive = apply(b, Op::And, &[a_positive, base_ok])?;
                    let ln_a = apply(b, Op::Ln, &[a])?;
                    let x = apply(b, Op::Select, &[positive, ln_a, undefined])?;
                    let y = apply(b, Op::Ln, &[c])?;
                    apply(b, Op::Div, &[x, y])
                }
                _ => unreachable!(),
            }
        }
        Node::Lookup(..) => Err("dynamic data-table lookup requires the CPU evaluator".into()),
        Node::Dist(..) => Err("distribution functions require the CPU evaluator".into()),
        Node::Integral { .. } => Err("adaptive integrals require the CPU evaluator".into()),
        Node::Series { .. } => Err("sums and products require the CPU evaluator".into()),
        Node::Iterate { slots: params, init, body, limit } => {
            let Node::Piece(branches) = &**body else {
                return Err("an iterated function needs a piecewise body".into());
            };
            let init = init.iter().map(|n| lower(n, b, slots)).collect::<Result<Vec<_>, _>>()?;
            let state = b.begin_loop(&init, *limit).map_err(|e| e.to_string())?;
            let saved: Vec<_> = params.iter().map(|p| slots[*p]).collect();
            for (p, s) in params.iter().zip(&state) {
                slots[*p] = Some(*s);
            }
            let arms = (|| {
                let mut arms = Vec::with_capacity(branches.len());
                for (condition, value) in branches {
                    let condition = condition.as_ref().map(|c| lower(c, b, slots)).transpose()?;
                    let action = match value {
                        Node::Next(args) => Action::Next(
                            args.iter().map(|a| lower(a, b, slots)).collect::<Result<Vec<_>, _>>()?,
                        ),
                        // A call inlined at the tail binds its arguments strictly (one undefined
                        // makes the whole value undefined); a nested piecewise has branches of
                        // its own. Neither is reproduced here.
                        Node::Let(..) | Node::Piece(_) => {
                            return Err("a loop branch that is itself a call or a piecewise stays on the CPU".to_string());
                        }
                        other => Action::Result(lower(other, b, slots)?),
                    };
                    arms.push(Arm { condition, action });
                }
                Ok(arms)
            })();
            for (p, saved) in params.iter().zip(saved) {
                slots[*p] = saved;
            }
            b.end_loop(arms?).map_err(|e| e.to_string())
        }
        Node::Next(_) => Err("a loop step outside its loop".into()),
    }
}
fn comparison(c: Cmp) -> Op {
    match c {
        Cmp::Eq => Op::Eq,
        Cmp::Ne => Op::Ne,
        Cmp::Lt => Op::Lt,
        Cmp::Le => Op::Le,
        Cmp::Gt => Op::Gt,
        Cmp::Ge => Op::Ge,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::expression::{Context, FunctionDef, Value, compile};
    #[test]
    fn inlines_definitions_and_respects_local_scopes() {
        let mut context = Context::default();
        context.variables.insert("a".into(), Value::Number(3.0));
        context.functions.insert(
            "f".into(),
            FunctionDef {
                parameters: vec!["t".into()],
                body: "sin(t)+a*t^2".into(),
            },
        );
        let fast = FastProgram::compile(&compile("f(x)+f(y)").unwrap(), &["x", "y"], &[], &context)
            .unwrap();
        let shader = fast.to_shader(128).unwrap();
        assert_eq!(shader.inputs, 2);
        assert!(shader.function.contains("ls_sin"));
        assert!(!shader.function.contains("f("));
    }
    #[test]
    fn log_base_is_undefined_unless_argument_and_base_are_valid() {
        let fast = FastProgram::compile(
            &compile("log_{y}(x)").unwrap(),
            &["x", "y"],
            &[],
            &Context::default(),
        )
        .unwrap();
        let glsl = fast.to_shader(128).unwrap().function;
        // The guard must test the base (> 0 and != 1) as well as the argument.
        assert_eq!(glsl.matches("ls_gt(").count(), 2, "{glsl}");
        assert_eq!(glsl.matches("ls_ne(").count(), 1, "{glsl}");
        assert_eq!(glsl.matches("ls_and(").count(), 2, "{glsl}");
    }
    #[test]
    fn unsupported_programs_return_a_controlled_reason() {
        for source in ["integral(t^2,t,0,x)", "x^y"] {
            let fast = FastProgram::compile(
                &compile(source).unwrap(),
                &["x", "y"],
                &[],
                &Context::default(),
            )
            .unwrap();
            assert!(fast.to_shader(128).is_err(), "{source}");
        }
    }
    #[test]
    fn numeric_parameter_changes_reuse_shader_source_across_expression_families() {
        for source in [
            "x-a",
            "x*x+y*y-a",
            "sin(a*x)+cos(a*y)-a",
            "(x*y)^a-a",
            "a*x+a*y-2",
            "x/(y-a)-a",
        ] {
            let expression = compile(source).unwrap();
            let mut previous: Option<Program> = None;
            for value in [-2.5, -2.0, -1.0, 0.0, 0.5, 1.0, 2.0, 3.25] {
                let mut context = Context::default();
                context.variables.insert("a".into(), Value::Number(value));
                let fast = FastProgram::compile(&expression, &["x", "y"], &[], &context).unwrap();
                let program = fast.to_centered_shader(256).unwrap();
                assert!(!program.constants.is_empty(), "{source}");
                if let Some(old) = previous {
                    assert_eq!(old.function, program.function, "{source}: {value}");
                    assert_eq!(old.prelude, program.prelude, "{source}: {value}");
                }
                previous = Some(program);
            }
        }
    }
    #[test]
    fn phase_specialization_is_structural_and_not_expression_matching() {
        for source in [
            "sin(x*y+0.3*x)-cos(2*y)",
            "sin((x-100000)^2+y)",
            "sin(x+y+z)",
        ] {
            let fast = FastProgram::compile(
                &compile(source).unwrap(),
                &["x", "y", "z"],
                &[],
                &Context::default(),
            )
            .unwrap();
            let p = fast.to_centered_shader(128).unwrap();
            assert!(!p.phases.is_empty(), "{source}");
            assert!(p.function.contains("locus_eval_local"));
        }
    }
    /// Programs that do not touch the changed helpers must generate the same GLSL
    /// byte for byte (FNV-1a of prelude + function + constants).
    #[test]
    fn unaffected_programs_generate_byte_identical_glsl() {
        fn fnv(p: &Program) -> u64 {
            let mut h = 0xcbf29ce484222325u64;
            let mut eat = |bytes: &[u8]| {
                for b in bytes {
                    h = (h ^ *b as u64).wrapping_mul(0x100000001b3);
                }
            };
            eat(p.prelude.as_bytes());
            eat(p.function.as_bytes());
            for c in &p.constants {
                eat(&c.to_bits().to_le_bytes());
            }
            h
        }
        for (source, centered, expected) in GOLDEN {
            let fast = FastProgram::compile(
                &compile(source).unwrap(),
                &["x", "y"],
                &[],
                &Context::default(),
            )
            .unwrap();
            let p = if *centered {
                fast.to_centered_shader(256)
            } else {
                fast.to_shader(256)
            }
            .unwrap();
            assert_eq!(fnv(&p), *expected, "{source} {centered}: {:#x}", fnv(&p));
        }
    }
    const GOLDEN: &[(&str, bool, u64)] = &[
        ("sin(x)+cos(y)-x*y", false, 0xd5754892bca3dacd),
        ("x^2+y^2-3", true, 0xeb1836293a18751),
        ("ln(x)+atanh(y)+log_{y}(x)", false, 0xd736d4ca0153672a),
        ("{x>0:sqrt(x),y}+abs(x)+min(x,y)", false, 0xdc842049485bc84e),
        ("tan(x)/y+asin(y)+atan2(x,y)", true, 0xa1c99eb1ae677ec4),
    ];
    #[test]
    fn cpu_rem_and_mod_by_infinity_semantics() {
        // Inputs must be finite, so an infinite divisor is a folded constant.
        let eval = |source: &str, x: f64| {
            FastProgram::compile(&compile(source).unwrap(), &["x"], &[], &Context::default())
                .unwrap()
                .eval(&[x])
        };
        let inf = f64::INFINITY;
        assert_eq!(eval("mod(x,10^400)", 3.0), Some(3.0));
        assert_eq!(eval("mod(x,10^400)", -1.0), Some(inf));
        assert_eq!(eval("mod(x,-10^400)", -1.0), Some(-1.0));
        assert_eq!(eval("x % 10^400", -1.0), Some(-1.0));
        assert_eq!(eval("x % 10^400", 5.0), Some(5.0));
        assert_eq!(eval("mod(x,0)", 1.0), None);
        assert_eq!(eval("mod(x,10^400)", f64::NAN), None);
        assert_eq!(eval("10^400 % x", 2.0), None);
    }
}
