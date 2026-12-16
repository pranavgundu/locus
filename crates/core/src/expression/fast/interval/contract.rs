//! Float32 range of a loop (`Node::Iterate`) from the interval of its state.
//!
//! The state after pass `k` lies in the hull of the states before it pushed through one pass, and
//! a pass that goes round again has first failed every exit condition ahead of it. Those failed
//! conditions are what keep a loop like `z -> z^2 + c` bounded: it only goes round while
//! `a^2+b^2 <= 4`. They narrow the state box by a general forward/backward pass over the
//! comparison (HC4: the forward interval of each side, then each operand's interval is
//! intersected with what the other side allows, down through Add/Sub/Neg/Mul/Pow/Abs/Sqrt).
//! No expression shape is recognised; a condition that is not provably defined over the box, or
//! an operator with no inverse here, simply narrows nothing.
//!
//! The loop runs at most `limit` passes, so `limit` rounds of the hull enclose every state it can
//! reach (there is no widening: the rounds are bounded and each is an enclosure). A state that
//! grows past float32 in that many rounds makes the program unsafe, and it stays on the CPU.
use super::{ALL, Bin, Bound, Cmp, EMPTY, F1, F2, F32_LIMIT, Node, Track, bound, quotient};

struct Contractor<'a> {
    slots: &'a mut [Bound],
    infeasible: bool,
}

fn intersect(a: Bound, b: Bound) -> Bound {
    if a.is_empty() || b.is_empty() {
        return EMPTY;
    }
    a.clamp(b.lo, b.hi)
}

fn negate(op: Cmp) -> Cmp {
    match op {
        Cmp::Eq => Cmp::Ne,
        Cmp::Ne => Cmp::Eq,
        Cmp::Lt => Cmp::Ge,
        Cmp::Le => Cmp::Gt,
        Cmp::Gt => Cmp::Le,
        Cmp::Ge => Cmp::Lt,
    }
}

fn add(a: Bound, b: Bound) -> Bound {
    if a.is_empty() || b.is_empty() { EMPTY } else { Bound::new(a.lo + b.lo, a.hi + b.hi) }
}
fn sub(a: Bound, b: Bound) -> Bound {
    if a.is_empty() || b.is_empty() { EMPTY } else { Bound::new(a.lo - b.hi, a.hi - b.lo) }
}

/// The interval of `node` over the boxes in `slots`; unbounded where nothing is known.
fn forward(node: &Node, slots: &[Bound]) -> Bound {
    match node {
        // `x*x` is a square, not the product of two unrelated intervals.
        Node::Bin(Bin::Mul, a, b) if matches!((&**a, &**b), (Node::Slot(i), Node::Slot(j)) if i == j) => {
            let x = forward(a, slots);
            if x.is_empty() {
                EMPTY
            } else if x.lo >= 0.0 || x.hi <= 0.0 {
                let (p, q) = (x.lo * x.lo, x.hi * x.hi);
                Bound::new(p.min(q), p.max(q))
            } else {
                Bound::new(0.0, (x.lo * x.lo).max(x.hi * x.hi))
            }
        }
        Node::Bin(Bin::Add, a, b) => add(forward(a, slots), forward(b, slots)),
        Node::Bin(Bin::Sub, a, b) => sub(forward(a, slots), forward(b, slots)),
        _ => {
            let mut copy = slots.to_vec();
            bound(node, &mut copy, &mut Track::new()).unwrap_or(ALL)
        }
    }
}

impl Contractor<'_> {
    /// Intersect `node`'s interval with `target` and push the narrowing down to the slots.
    fn narrow(&mut self, node: &Node, target: Bound) {
        if self.infeasible || target.is_empty() {
            self.infeasible |= target.is_empty();
            return;
        }
        // Outward, so the rounding of the inverse operations cannot cut a real solution.
        let target = target.widen();
        match node {
            Node::Slot(s) => {
                let narrowed = intersect(self.slots[*s], target);
                if narrowed.is_empty() {
                    self.infeasible = true;
                }
                self.slots[*s] = narrowed;
            }
            Node::Neg(x) => self.narrow(x, Bound::new(-target.hi, -target.lo)),
            Node::Bin(Bin::Add, a, b) => {
                self.narrow(a, sub(target, forward(b, self.slots)));
                self.narrow(b, sub(target, forward(a, self.slots)));
            }
            Node::Bin(Bin::Sub, a, b) => {
                self.narrow(a, add(target, forward(b, self.slots)));
                self.narrow(b, sub(forward(a, self.slots), target));
            }
            Node::Bin(Bin::Mul, a, b) => {
                if let (Node::Slot(i), Node::Slot(j)) = (&**a, &**b)
                    && i == j
                {
                    return self.narrow_power(a, 2, target);
                }
                for (x, y) in [(a, b), (b, a)] {
                    let other = forward(y, self.slots);
                    if !other.is_empty() && !other.may_be_zero() {
                        self.narrow(x, quotient(target, other));
                    }
                }
            }
            Node::Bin(Bin::Pow, a, e) | Node::F2(F2::Pow, a, e) => {
                if let Node::Const(n) = &**e
                    && n.fract() == 0.0
                    && (2.0..=64.0).contains(n)
                {
                    self.narrow_power(a, *n as i32, target);
                }
            }
            Node::F1(F1::Abs, _, x) => {
                let t = intersect(target, Bound::new(0.0, f64::INFINITY));
                if t.is_empty() {
                    self.infeasible = true;
                } else if t.hi.is_finite() {
                    self.narrow(x, Bound::new(-t.hi, t.hi));
                }
            }
            Node::F1(F1::Sqrt, _, x) => {
                let t = intersect(target, Bound::new(0.0, f64::INFINITY));
                if t.is_empty() {
                    self.infeasible = true;
                } else {
                    self.narrow(x, Bound::new(t.lo * t.lo, t.hi * t.hi));
                }
            }
            _ => {}
        }
    }

    fn narrow_power(&mut self, base: &Node, n: i32, target: Bound) {
        if n % 2 == 0 {
            let t = intersect(target, Bound::new(0.0, f64::INFINITY));
            if t.is_empty() {
                self.infeasible = true;
            } else if t.hi.is_finite() {
                let r = t.hi.powf(1.0 / f64::from(n));
                self.narrow(base, Bound::new(-r, r));
            }
        } else {
            let root = |x: f64| x.signum() * x.abs().powf(1.0 / f64::from(n));
            self.narrow(base, Bound::new(root(target.lo), root(target.hi)));
        }
    }

    /// Restrict the slots to where `cond` has the value `truth`. A condition that is not
    /// provably defined over the box says nothing: an undefined condition is read as false, but
    /// the points where it is undefined are not the points the narrowing could describe.
    fn restrict(&mut self, cond: &Node, truth: bool) {
        match cond {
            Node::Cmp(c, a, b) => self.pair(*c, a, b, truth),
            // `a <= b <= c` holds when every link does; it fails when some link does, which
            // narrows only a single link.
            Node::Chain(operands, ops) => {
                if truth {
                    for (i, c) in ops.iter().enumerate() {
                        self.pair(*c, &operands[i], &operands[i + 1], true);
                    }
                } else if let ([a, b], [c]) = (operands.as_slice(), ops.as_slice()) {
                    self.pair(*c, a, b, false);
                }
            }
            Node::And(a, b) if truth => {
                self.restrict(a, true);
                self.restrict(b, true);
            }
            Node::Or(a, b) if !truth => {
                self.restrict(a, false);
                self.restrict(b, false);
            }
            _ => {}
        }
    }

    fn pair(&mut self, c: Cmp, a: &Node, b: &Node, truth: bool) {
        {
            {
                let mut track = Track::new();
                let mut copy = self.slots.to_vec();
                let (Some(ea), Some(eb)) = (bound(a, &mut copy, &mut track), bound(b, &mut copy, &mut track)) else {
                    return;
                };
                if !track.defined {
                    return;
                }
                let inf = f64::INFINITY;
                match if truth { c } else { negate(c) } {
                    Cmp::Lt | Cmp::Le => {
                        self.narrow(a, Bound::new(-inf, eb.hi));
                        self.narrow(b, Bound::new(ea.lo, inf));
                    }
                    Cmp::Gt | Cmp::Ge => {
                        self.narrow(a, Bound::new(eb.lo, inf));
                        self.narrow(b, Bound::new(-inf, ea.hi));
                    }
                    Cmp::Eq => {
                        self.narrow(a, eb);
                        self.narrow(b, ea);
                    }
                    Cmp::Ne => {}
                }
            }
        }
    }
}

/// `slots` narrowed to the points where `cond` is `truth`, or `None` if there are none.
pub(super) fn restricted(cond: &Node, truth: bool, slots: &[Bound]) -> Option<Vec<Bound>> {
    let mut narrowed = slots.to_vec();
    let mut contractor = Contractor { slots: &mut narrowed, infeasible: false };
    contractor.restrict(cond, truth);
    (!contractor.infeasible).then_some(narrowed)
}

/// What a pass of the loop body gives: result values and the next state, hulled.
struct Pass {
    result: Bound,
    next: Vec<Bound>,
    /// A state or Let the analysis cannot bound: the loop stays on the CPU.
    unknown: bool,
}

/// Walk the body in the order the evaluator takes it. `raw` holds the state box every branch's nodes
/// are checked against for float32 (the shader evaluates every branch, taken or not); `cur` holds
/// the same box narrowed by the conditions that failed on the way here, used for what flows on, and
/// is `None` where no state can arrive.
fn walk(node: &Node, raw: &mut [Bound], cur: Option<&[Bound]>, track: &mut Track, pass: &mut Pass) {
    match node {
        Node::Piece(branches) => {
            let mut fall: Option<Vec<Bound>> = cur.map(<[Bound]>::to_vec);
            for (condition, value) in branches {
                let taken = match condition {
                    Some(c) => {
                        if bound(c, raw, track).is_none() {
                            pass.unknown = true;
                            return;
                        }
                        fall.as_ref().and_then(|f| restricted(c, true, f))
                    }
                    None => fall.clone(),
                };
                walk(value, raw, taken.as_deref(), track, pass);
                match condition {
                    None => return,
                    Some(c) => fall = fall.and_then(|f| restricted(c, false, &f)),
                }
            }
        }
        Node::Next(args) => {
            for (i, arg) in args.iter().enumerate() {
                if bound(arg, raw, track).is_none() {
                    pass.unknown = true;
                    return;
                }
                let Some(cur) = cur else { continue };
                let mut inner = cur.to_vec();
                let mut scratch = Track::new();
                let narrow = bound(arg, &mut inner, &mut scratch).unwrap_or(ALL);
                // A state the analysis cannot enclose finitely, or cannot prove defined, is not
                // carried: the shader's per-parameter validity and the CPU's NaN-for-undefined
                // would be the only things left to agree, and a condition on one differs (`!=`).
                if !scratch.defined || narrow.is_empty() || !narrow.lo.is_finite() || !narrow.hi.is_finite() {
                    pass.unknown = true;
                    return;
                }
                pass.next[i] = pass.next[i].union(narrow);
            }
        }
        Node::Let(..) => pass.unknown = true,
        other => {
            if bound(other, raw, track).is_none() {
                pass.unknown = true;
                return;
            }
            if let Some(cur) = cur {
                let mut inner = cur.to_vec();
                if let Some(v) = bound(other, &mut inner, &mut Track::new()) {
                    pass.result = pass.result.union(v);
                }
            }
        }
    }
}

/// The interval of the value of an `Iterate`, with every node it visits checked for float32 in
/// `track.f32_safe`. `None` where the loop is not analysed.
pub(super) fn bound_iterate(
    params: &[usize],
    init: &[Node],
    body: &Node,
    limit: usize,
    slots: &mut [Bound],
    track: &mut Track,
) -> Option<Bound> {
    let mut state = Vec::with_capacity(init.len());
    for n in init {
        let mut scratch = Track::new();
        let b = bound(n, slots, &mut scratch)?;
        track.f32_safe &= scratch.f32_safe;
        if !scratch.defined {
            track.f32_safe = false;
            return None;
        }
        state.push(b);
    }
    let mut result = EMPTY;
    for _ in 0..limit.max(1) {
        for (slot, b) in params.iter().zip(&state) {
            slots[*slot] = *b;
        }
        let mut pass = Pass { result: EMPTY, next: vec![EMPTY; state.len()], unknown: false };
        let cur = slots.to_vec();
        walk(body, slots, Some(cur.as_slice()), track, &mut pass);
        if pass.unknown {
            track.f32_safe = false;
            return None;
        }
        result = result.union(pass.result);
        let mut grew = false;
        for (s, n) in state.iter_mut().zip(&pass.next) {
            let hull = s.union(*n);
            grew |= hull != *s;
            *s = hull;
        }
        if state.iter().any(|s| s.lo.abs() > F32_LIMIT || s.hi.abs() > F32_LIMIT) {
            track.f32_safe = false;
            return None;
        }
        if !grew {
            break;
        }
    }
    // It may run out of passes, or meet an undefined value on the way.
    track.defined = false;
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::expression::{Context, FastProgram, FunctionDef, compile};

    /// A deterministic stream for the sampling (the tests need no extra crate).
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> f64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((self.0 >> 11) as f64) / ((1u64 << 53) as f64)
        }
        fn between(&mut self, lo: f64, hi: f64) -> f64 {
            lo + (hi - lo) * self.next()
        }
    }

    const CONDITIONS: &[&str] = &[
        "x^2+y^2<=4",
        "x^2+y^2>4",
        "x*x+y*y<=4",
        "abs(x-y)<1",
        "abs(x)+abs(y)>=3",
        "sqrt(x)+y>=2",
        "x*y<3",
        "-x+2y^2>5",
        "x^3-y<=1",
        "x^3+y^3>=2",
        "x^4<y",
        "(x-1)^2+(y+1)^2<2",
        "x+y=1",
        "x-y!=0",
        "x^2+y^2<=4 and x>0",
        "x^2<1 or y^2<1",
        "x/y>1",
        "2x-3y<=x+4",
        "x^2<=y^2",
        "sqrt(x^2+y^2)<=1.5",
    ];

    fn program(source: &str) -> FastProgram {
        FastProgram::compile(&compile(source).unwrap(), &["x", "y"], &[], &Context::default())
            .unwrap_or_else(|| panic!("{source} should lower"))
    }

    /// Every point of a box that satisfies a condition (or fails it) stays inside the narrowed box.
    #[test]
    fn narrowing_by_a_comparison_never_loses_a_point() {
        let mut rng = Rng(7);
        let (mut narrowed, mut total) = (0, 0);
        for source in CONDITIONS {
            let p = program(source);
            for _ in 0..40 {
                let (x0, y0) = (rng.between(-4.0, 3.0), rng.between(-4.0, 3.0));
                let (x1, y1) = (x0 + rng.between(0.0, 6.0), y0 + rng.between(0.0, 6.0));
                let slots = vec![Bound::new(x0, x1), Bound::new(y0, y1)];
                for truth in [true, false] {
                    let result = restricted(&p.root, truth, &slots);
                    total += 1;
                    if result.as_ref().is_none_or(|r| r[0].hi - r[0].lo < x1 - x0 || r[1].hi - r[1].lo < y1 - y0) {
                        narrowed += 1;
                    }
                    for _ in 0..200 {
                        let (x, y) = (rng.between(x0, x1), rng.between(y0, y1));
                        // Where the condition is undefined it reads false but says nothing, so only
                        // points where it has a value count.
                        let Some(v) = p.eval(&[x, y]) else { continue };
                        if (v != 0.0) != truth {
                            continue;
                        }
                        let inside = result
                            .as_ref()
                            .is_some_and(|r| r[0].lo <= x && x <= r[0].hi && r[1].lo <= y && y <= r[1].hi);
                        assert!(inside, "{source} ({truth}): ({x},{y}) lost from {slots:?} -> {result:?}");
                    }
                }
            }
        }
        // The point is to narrow: most of these conditions bound the box.
        assert!(narrowed * 3 > total, "only {narrowed} of {total} narrowed anything");
    }

    #[test]
    fn a_disc_condition_bounds_both_coordinates_without_knowing_sums_of_squares() {
        let p = program("x^2+y^2<=4");
        let slots = vec![Bound::new(-100.0, 100.0), Bound::new(-100.0, 100.0)];
        let r = restricted(&p.root, true, &slots).unwrap();
        for b in &r {
            assert!(b.hi <= 2.0 + 1e-9 && b.lo >= -2.0 - 1e-9, "{r:?}");
        }
        // The same disc written as a sum of products and as a norm.
        for source in ["x*x+y*y<=4", "sqrt(x^2+y^2)<=2", "abs(x)+abs(y)<=2"] {
            let r = restricted(&program(source).root, true, &slots).unwrap();
            assert!(r[0].hi <= 2.0 + 1e-9 && r[1].hi <= 2.0 + 1e-9, "{source}: {r:?}");
        }
        // Where the condition cannot hold there is nothing left.
        assert!(restricted(&program("x^2+y^2<=-1").root, true, &slots).is_none());
    }

    #[test]
    fn a_condition_that_may_be_undefined_narrows_nothing() {
        // x/y is undefined at y = 0, where the condition reads false but is not a comparison.
        let p = program("x/y<1");
        let slots = vec![Bound::new(-5.0, 5.0), Bound::new(-1.0, 1.0)];
        assert_eq!(restricted(&p.root, false, &slots).unwrap(), slots);
    }

    fn with(functions: &[(&str, &[&str], &str)]) -> Context {
        let mut context = Context::default();
        for (name, params, body) in functions {
            context.functions.insert(
                (*name).into(),
                FunctionDef { parameters: params.iter().map(|p| p.to_string()).collect(), body: (*body).into() },
            );
        }
        context
    }
    fn safe(functions: &[(&str, &[&str], &str)], source: &str, view: &[(f64, f64)]) -> bool {
        let context = with(functions);
        let p = FastProgram::compile(&compile(source).unwrap(), &["x", "y"], &[], &context)
            .unwrap_or_else(|| panic!("{source} should lower"));
        p.shader_safe(view)
    }

    const MANDELBROT: (&str, &[&str], &str) =
        ("g", &["n", "a", "b", "c", "d"], "{n=0:0,a^2+b^2>4:n,g(n-1,a^2-b^2+c,2*a*b+d,c,d)}");

    #[test]
    fn escape_time_is_float32_safe_because_the_exit_condition_bounds_the_state() {
        let view = [(-2.4, 1.0), (-1.2, 1.2)];
        assert!(safe(&[MANDELBROT], "g(24,0,0,x,y)", &view));
        // Zoomed out far enough that c itself is large, it is still bounded by the same argument.
        assert!(safe(&[MANDELBROT], "g(24,0,0,x,y)", &[(-1e6, 1e6), (-1e6, 1e6)]));
        // More passes only widen the counter, which is linear.
        assert!(safe(&[MANDELBROT], "g(500,0,0,x,y)", &view));
    }

    #[test]
    fn a_loop_with_no_exit_bound_stays_on_the_cpu() {
        // Squaring with an exit that does not bound the state (it tests a counter alone).
        let square = ("s", &["n", "a"][..], "{n=0:a,s(n-1,a^2)}");
        assert!(!safe(&[square], "s(40,x)", &[(1.5, 2.0), (0.0, 1.0)]));
        // The same loop where the state is bounded by the exit is fine.
        let bounded = ("s", &["n", "a"][..], "{n=0:a,abs(a)>2:n,s(n-1,a^2-1)}");
        assert!(safe(&[bounded], "s(40,x)", &[(-1.0, 1.0), (0.0, 1.0)]));
        // A state that is not provably defined (a division by it) is not carried.
        let reciprocal = ("r", &["n", "a"][..], "{n=0:a,r(n-1,1/a)}");
        assert!(!safe(&[reciprocal], "r(5,x)", &[(-1.0, 1.0), (0.0, 1.0)]));
    }

    #[test]
    fn without_the_loop_flag_a_loop_still_has_no_enclosure() {
        let context = with(&[MANDELBROT]);
        let p = FastProgram::compile(&compile("g(24,0,0,x,y)").unwrap(), &["x", "y"], &[], &context).unwrap();
        assert!(p.bound(&[(-2.0, 1.0), (-1.0, 1.0)]).is_none());
    }

    /// The loop's own interval encloses what the evaluator returns.
    #[test]
    fn the_loop_enclosure_contains_every_sampled_value() {
        let context = with(&[MANDELBROT]);
        let p = FastProgram::compile(&compile("g(24,0,0,x,y)").unwrap(), &["x", "y"], &[], &context).unwrap();
        let mut slots = vec![EMPTY; p.slots];
        slots[0] = Bound::new(-2.4, 1.0);
        slots[1] = Bound::new(-1.2, 1.2);
        let mut track = Track::new();
        track.loops = true;
        let range = bound(&p.root, &mut slots, &mut track).unwrap();
        assert!(track.f32_safe);
        let mut rng = Rng(11);
        for _ in 0..3000 {
            let (x, y) = (rng.between(-2.4, 1.0), rng.between(-1.2, 1.2));
            let v = p.eval(&[x, y]).unwrap();
            assert!(range.lo <= v && v <= range.hi, "({x},{y}) = {v} outside {range:?}");
        }
    }
}
