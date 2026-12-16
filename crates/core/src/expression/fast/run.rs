//! The register tape: the executable form of a lowered program.
//!
//! Every register holds an `f64`, and NaN encodes "undefined" (the tree evaluator's
//! `None`); no defined value is ever NaN, because the tree evaluator turns NaN into
//! `None` after every operation. Operations are pure, so computing a value that the
//! tree evaluator would have skipped is harmless, which is what lets the same tape run
//! one sample at a time (skipping untaken branches) or a block of samples at once
//! (computing all branches and selecting).
//!
//! Each operation is implemented once, in the scalar functions below, and shared by
//! constant folding, the scalar interpreter and the block interpreter, so all three
//! agree bit for bit with the tree evaluator in `eval.rs`.

use super::{Bin, Cmp, F1, F2, Node};
use crate::expression::builtins::round_decimal;
use std::sync::Arc;

pub(super) const NAN: f64 = f64::NAN;

/// Lanes per block in `eval_block`.
pub(super) const BLOCK: usize = 256;

/// How a negative base behaves under a constant exponent, read off `real_power`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum PowClass {
    /// Undefined for every negative base.
    Undefined,
    /// Defined for negative bases: `-(-x)^y`.
    Odd(Option<(i32, i32)>),
    /// Defined for negative bases: `(-x)^y`.
    Even(Option<(i32, i32)>),
}

#[derive(Clone, Copy, Debug)]
pub(super) enum SkipWhen {
    /// The condition is zero or undefined.
    Falsy,
    /// The condition is zero: `and` still reads its right side when the left is undefined.
    Zero,
    /// The condition is nonzero and defined.
    Decided,
}

#[derive(Clone, Debug)]
pub(super) enum Op {
    Neg {
        d: u32,
        a: u32,
    },
    Bin {
        d: u32,
        op: Bin,
        a: u32,
        b: u32,
    },
    PowConst {
        d: u32,
        a: u32,
        y: f64,
        class: PowClass,
    },
    Cmp {
        d: u32,
        c: Cmp,
        a: u32,
        b: u32,
    },
    Chain {
        d: u32,
        args: Box<[u32]>,
        cmps: Box<[Cmp]>,
    },
    And {
        d: u32,
        a: u32,
        b: u32,
    },
    Or {
        d: u32,
        a: u32,
        b: u32,
    },
    /// `c` nonzero: `t`; otherwise (zero, or undefined) `e`.
    Sel {
        d: u32,
        c: u32,
        t: u32,
        e: u32,
    },
    /// Scalar interpreter only: skip the next `n` operations when the condition holds.
    /// The block interpreter computes everything and ignores it.
    Skip {
        c: u32,
        when: SkipWhen,
        n: u32,
    },
    F1 {
        d: u32,
        f: F1,
        degrees: bool,
        a: u32,
    },
    IsDefined {
        d: u32,
        a: u32,
    },
    F2 {
        d: u32,
        f: F2,
        a: u32,
        b: u32,
    },
    MinMax {
        d: u32,
        max: bool,
        args: Box<[u32]>,
    },
    Lookup {
        d: u32,
        values: Arc<[f64]>,
        a: u32,
    },
    Dist {
        d: u32,
        call: Arc<super::DistCall>,
        a: u32,
    },
    Mov {
        d: u32,
        s: u32,
    },
    /// `v`, unless any check is undefined.
    Guard {
        d: u32,
        v: u32,
        checks: Box<[u32]>,
    },
    Series(Box<SeriesOp>),
    Integral(Box<IntegralOp>),
    Iterate(Box<IterateOp>),
}

#[derive(Clone, Debug)]
pub(super) struct SeriesOp {
    pub(super) d: u32,
    pub(super) code: Vec<Op>,
    pub(super) out: u32,
    pub(super) slot: u32,
    pub(super) lo: u32,
    pub(super) hi: u32,
    pub(super) step: Option<u32>,
    pub(super) product: bool,
    pub(super) list_divisor: Option<f64>,
}

/// What a pass of a loop does when its condition holds.
#[derive(Clone, Debug)]
pub(super) enum IterateAction {
    /// Finish with this register's value.
    Exit(u32),
    /// Go round again with these registers' values as the parameters.
    Step(Vec<u32>),
}

/// A tail-recursive function as a loop: each pass runs `code`, which computes every branch's
/// condition, result and next parameters; the first branch whose condition holds decides.
#[derive(Clone, Debug)]
pub(super) struct IterateOp {
    pub(super) d: u32,
    pub(super) code: Vec<Op>,
    /// The parameters' registers, and what they start as.
    pub(super) slots: Vec<u32>,
    pub(super) init: Vec<u32>,
    pub(super) arms: Vec<(Option<u32>, IterateAction)>,
    pub(super) limit: usize,
}

/// The most parameters a loop carries (`iterate` copies them through a fixed array).
pub(super) const MAX_ITERATE_PARAMETERS: usize = 16;

#[derive(Clone, Debug)]
pub(super) struct IntegralOp {
    pub(super) d: u32,
    pub(super) code: Vec<Op>,
    pub(super) out: u32,
    pub(super) slot: u32,
    pub(super) lo: u32,
    pub(super) hi: u32,
    pub(super) max_evaluations: usize,
    /// The body as a tree, for the interval bounds that place the integrator's cuts.
    pub(super) body: Node,
    pub(super) slots: usize,
}

// ---------------------------------------------------------------------------
// Scalar semantics. Inputs may be NaN (undefined); the result is NaN when undefined.
// ---------------------------------------------------------------------------

#[inline(always)]
pub(super) fn compare(c: Cmp, a: f64, b: f64) -> bool {
    match c {
        Cmp::Eq => a == b,
        Cmp::Ne => a != b,
        Cmp::Lt => a < b,
        Cmp::Le => a <= b,
        Cmp::Gt => a > b,
        Cmp::Ge => a >= b,
    }
}

#[inline(always)]
pub(super) fn cmp(c: Cmp, x: f64, y: f64) -> f64 {
    if x.is_nan() || y.is_nan() {
        NAN
    } else {
        f64::from(u8::from(compare(c, x, y)))
    }
}

/// `real_power` for a nonnegative base, without building a `Value`.
#[inline(always)]
pub(super) fn pow(x: f64, y: f64) -> f64 {
    if x.is_nan() || y.is_nan() {
        return NAN;
    }
    if x == 0.0 && y < 0.0 {
        return NAN;
    }
    if x >= 0.0 {
        return x.powf(y);
    }
    // A negative base: the rational-exponent classification stays in `real_power`.
    super::real_power(x, y)
        .ok()
        .and_then(|v| v.as_number().ok())
        .unwrap_or(NAN)
}

/// How `real_power` treats negative bases under the exponent `y`. The classification
/// depends on the exponent alone, and `(-1)^y` exposes it: the magnitude is exactly 1.
pub(super) fn pow_class(y: f64) -> PowClass {
    if !y.is_finite() {
        return PowClass::Undefined;
    }
    match super::real_power(-1.0, y).ok().and_then(|v| v.as_number().ok()) {
        Some(v) if v == -1.0 => {
            PowClass::Odd(crate::expression::arithmetic::negative_base_rational(y))
        }
        Some(v) if v == 1.0 => {
            PowClass::Even(crate::expression::arithmetic::negative_base_rational(y))
        }
        _ => PowClass::Undefined,
    }
}

#[inline(always)]
pub(super) fn pow_const(x: f64, y: f64, class: PowClass) -> f64 {
    if x.is_nan() {
        return NAN;
    }
    if x == 0.0 && y < 0.0 {
        return NAN;
    }
    if x >= 0.0 {
        return x.powf(y);
    }
    match class {
        PowClass::Undefined => NAN,
        PowClass::Odd(r) => -crate::expression::arithmetic::negative_base_magnitude_with(-x, y, r),
        PowClass::Even(r) => crate::expression::arithmetic::negative_base_magnitude_with(-x, y, r),
    }
}

#[inline(always)]
pub(super) fn bin(op: Bin, x: f64, y: f64) -> f64 {
    match op {
        Bin::Add => x + y,
        Bin::Sub => x - y,
        Bin::Mul => x * y,
        Bin::Div => {
            if y == 0.0 {
                NAN
            } else {
                x / y
            }
        }
        Bin::Rem => {
            if y == 0.0 {
                NAN
            } else {
                x % y
            }
        }
        Bin::Pow => pow(x, y),
    }
}

#[inline(always)]
pub(super) fn f1(f: F1, degrees: bool, x: f64) -> f64 {
    if x.is_nan() {
        NAN
    } else {
        super::eval::apply(f, degrees, x)
    }
}

pub(super) fn f2(f: F2, x: f64, y: f64) -> f64 {
    if x.is_nan() || y.is_nan() {
        return NAN;
    }
    match f {
        F2::Atan2 => x.atan2(y),
        F2::Atan2Degrees => x.atan2(y).to_degrees(),
        F2::LogBase => {
            if x <= 0.0 || y <= 0.0 || y == 1.0 {
                NAN
            } else {
                x.log(y)
            }
        }
        F2::Mod => {
            if y == 0.0 {
                return NAN;
            }
            let r = x % y;
            if r != 0.0 && r.signum() != y.signum() {
                r + y
            } else {
                r
            }
        }
        F2::Pow => pow(x, y),
        F2::NthRoot => super::real_nth_root(x, y)
            .ok()
            .and_then(|v| v.as_number().ok())
            .unwrap_or(NAN),
        F2::Round => {
            if y.fract() != 0.0 || y.abs() > 308.0 {
                NAN
            } else {
                round_decimal(x, y)
            }
        }
    }
}

pub(super) fn minmax(max: bool, values: impl Iterator<Item = f64>) -> f64 {
    let mut best = if max {
        f64::NEG_INFINITY
    } else {
        f64::INFINITY
    };
    for v in values {
        if v.is_nan() {
            return NAN;
        }
        best = if max { best.max(v) } else { best.min(v) };
    }
    best
}

pub(super) fn chain(values: impl Iterator<Item = f64>, cmps: &[Cmp]) -> f64 {
    let mut values = values;
    let Some(mut previous) = values.next() else {
        return NAN;
    };
    if previous.is_nan() {
        return NAN;
    }
    for (c, next) in cmps.iter().zip(values) {
        if next.is_nan() {
            return NAN;
        }
        if !compare(*c, previous, next) {
            return 0.0;
        }
        previous = next;
    }
    1.0
}

#[inline(always)]
pub(super) fn lookup(values: &[f64], index: f64) -> f64 {
    let i = index.floor();
    if !(1.0..=values.len() as f64).contains(&i) {
        return NAN;
    }
    values[i as usize - 1]
}

pub(super) fn dist(call: &super::DistCall, x: f64) -> f64 {
    call.eval(x)
}

#[inline(always)]
fn and(a: f64, b: f64) -> f64 {
    if a.is_nan() {
        // An undefined left side is overruled by a false right side.
        if b == 0.0 { 0.0 } else { NAN }
    } else if a == 0.0 {
        0.0
    } else if b.is_nan() {
        NAN
    } else {
        f64::from(u8::from(b != 0.0))
    }
}

#[inline(always)]
fn or(a: f64, b: f64) -> f64 {
    if a.is_nan() {
        // An undefined left side is overruled by a true right side.
        if b != 0.0 && !b.is_nan() { 1.0 } else { NAN }
    } else if a != 0.0 {
        1.0
    } else if b.is_nan() {
        NAN
    } else {
        f64::from(u8::from(b != 0.0))
    }
}

#[inline(always)]
fn sel(c: f64, t: f64, e: f64) -> f64 {
    // An undefined condition is false, as the interpreter reads it.
    if c != 0.0 && !c.is_nan() { t } else { e }
}

#[inline(always)]
fn skip(when: SkipWhen, c: f64) -> bool {
    match when {
        SkipWhen::Falsy => c == 0.0 || c.is_nan(),
        SkipWhen::Zero => c == 0.0,
        SkipWhen::Decided => c != 0.0 && !c.is_nan(),
    }
}

// ---------------------------------------------------------------------------
// Scalar interpreter.
// ---------------------------------------------------------------------------

pub(super) fn run(code: &[Op], r: &mut [f64]) {
    let mut pc = 0;
    while pc < code.len() {
        match &code[pc] {
            Op::Neg { d, a } => r[*d as usize] = -r[*a as usize],
            Op::Bin { d, op, a, b } => {
                r[*d as usize] = bin(*op, r[*a as usize], r[*b as usize]);
            }
            Op::PowConst { d, a, y, class } => {
                r[*d as usize] = pow_const(r[*a as usize], *y, *class);
            }
            Op::Cmp { d, c, a, b } => {
                r[*d as usize] = cmp(*c, r[*a as usize], r[*b as usize]);
            }
            Op::Chain { d, args, cmps } => {
                r[*d as usize] = chain(args.iter().map(|a| r[*a as usize]), cmps);
            }
            Op::And { d, a, b } => r[*d as usize] = and(r[*a as usize], r[*b as usize]),
            Op::Or { d, a, b } => r[*d as usize] = or(r[*a as usize], r[*b as usize]),
            Op::Sel { d, c, t, e } => {
                r[*d as usize] = sel(r[*c as usize], r[*t as usize], r[*e as usize]);
            }
            Op::Skip { c, when, n } => {
                if skip(*when, r[*c as usize]) {
                    pc += *n as usize;
                }
            }
            Op::F1 { d, f, degrees, a } => r[*d as usize] = f1(*f, *degrees, r[*a as usize]),
            Op::IsDefined { d, a } => {
                r[*d as usize] = f64::from(u8::from(!r[*a as usize].is_nan()));
            }
            Op::F2 { d, f, a, b } => r[*d as usize] = f2(*f, r[*a as usize], r[*b as usize]),
            Op::MinMax { d, max, args } => {
                r[*d as usize] = minmax(*max, args.iter().map(|a| r[*a as usize]));
            }
            Op::Lookup { d, values, a } => r[*d as usize] = lookup(values, r[*a as usize]),
            Op::Dist { d, call, a } => r[*d as usize] = dist(call, r[*a as usize]),
            Op::Mov { d, s } => r[*d as usize] = r[*s as usize],
            Op::Guard { d, v, checks } => {
                let bad = checks.iter().any(|c| r[*c as usize].is_nan());
                r[*d as usize] = if bad { NAN } else { r[*v as usize] };
            }
            Op::Series(s) => {
                let v = series(s, r);
                r[s.d as usize] = v;
            }
            Op::Integral(i) => {
                let v = integral(i, r);
                r[i.d as usize] = v;
            }
            Op::Iterate(i) => {
                let v = iterate(i, r);
                r[i.d as usize] = v;
            }
        }
        pc += 1;
    }
}

thread_local! {
    static TERMS: std::cell::RefCell<Vec<Vec<f64>>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[inline(never)]
fn iterate(s: &IterateOp, r: &mut [f64]) -> f64 {
    let n = s.slots.len();
    let mut state = [0.0f64; MAX_ITERATE_PARAMETERS];
    for (value, reg) in state.iter_mut().zip(&s.init) {
        // An undefined argument is carried: the function may never use it. `+ 0.0` turns -0.0
        // into 0.0, as the interpreter does when it binds a recursive call's arguments.
        *value = r[*reg as usize] + 0.0;
    }
    for _ in 0..s.limit {
        for (slot, value) in s.slots.iter().zip(&state[..n]) {
            r[*slot as usize] = *value;
        }
        run(&s.code, r);
        let mut step: Option<&Vec<u32>> = None;
        for (condition, action) in &s.arms {
            // An undefined condition is false.
            let taken = condition.is_none_or(|c| {
                let v = r[c as usize];
                v != 0.0 && !v.is_nan()
            });
            if !taken {
                continue;
            }
            match action {
                IterateAction::Exit(value) => return r[*value as usize],
                IterateAction::Step(regs) => step = Some(regs),
            }
            break;
        }
        let Some(regs) = step else {
            return NAN;
        };
        // Every next value is read before any parameter is written: a swap is a legal step.
        for (value, reg) in state.iter_mut().zip(regs) {
            *value = r[*reg as usize] + 0.0;
        }
    }
    // Still going after `limit` passes: a recursion that does not end.
    NAN
}

#[inline(never)]
fn series(s: &SeriesOp, r: &mut [f64]) -> f64 {
    let (lo, hi) = (r[s.lo as usize], r[s.hi as usize]);
    let slot = s.slot as usize;
    if let Some(divisor) = s.list_divisor {
        // `total`/`mean` of a list: every element, then the list function's sum.
        let start = lo.ceil();
        let end = hi.floor();
        let count = end - start + 1.0;
        if !(1.0..=crate::expression::limits::MAX_LIST_ITEMS as f64).contains(&count) {
            return NAN;
        }
        let mut terms = TERMS.with(|t| t.borrow_mut().pop()).unwrap_or_default();
        terms.clear();
        let mut x = start;
        let mut result = None;
        for _ in 0..count as usize {
            r[slot] = x;
            run(&s.code, r);
            let v = r[s.out as usize];
            if v.is_nan() {
                result = Some(NAN);
                break;
            }
            terms.push(v);
            x += 1.0;
        }
        let value = result.unwrap_or_else(|| {
            if s.product {
                terms.iter().product()
            } else {
                crate::expression::builtins::sum_divided_by(&terms, divisor)
            }
        });
        TERMS.with(|t| t.borrow_mut().push(terms));
        return value;
    }
    // Mirrors the interpreter's aggregate (expression/evaluation.rs) term for term.
    let step = match s.step {
        Some(step) => r[step as usize],
        None => 1.0,
    };
    if lo.is_nan() || hi.is_nan() || step.is_nan() {
        return NAN;
    }
    let start = lo.ceil();
    let end = hi.floor();
    if step == 0.0 || step.fract() != 0.0 {
        return NAN;
    }
    let (mut x, mut count) = (start, 0usize);
    let mut result = if s.product { 1.0 } else { 0.0 };
    let mut correction = 0.0;
    while if step > 0.0 { x <= end } else { x >= end } {
        if count >= crate::expression::limits::MAX_LIST_ITEMS {
            return NAN;
        }
        r[slot] = x;
        run(&s.code, r);
        let value = r[s.out as usize];
        if value.is_nan() {
            return NAN;
        }
        if s.product {
            result *= value;
        } else {
            let adjusted = value - correction;
            let next = result + adjusted;
            correction = (next - result) - adjusted;
            result = next;
        }
        if !result.is_finite() {
            return NAN;
        }
        x += step;
        count += 1;
    }
    result
}

#[inline(never)]
fn integral(i: &IntegralOp, r: &mut [f64]) -> f64 {
    use crate::integration::{Bound, IntegrationOptions, integrate_function_with_breakpoints};
    let (lo, hi) = (r[i.lo as usize], r[i.hi as usize]);
    if lo.is_nan() || hi.is_nan() {
        return NAN;
    }
    let slot = i.slot as usize;
    let options = IntegrationOptions {
        max_evaluations: i.max_evaluations,
        ..Default::default()
    };
    let cuts =
        super::super::integrals::feature_cuts(lo, hi, options.absolute_tolerance, |a, mid, b| {
            let range =
                super::interval::bound_with_variable(&i.body, &r[..i.slots], slot, a, b)?;
            let mut sample = |x: f64| {
                r[slot] = x;
                run(&i.code, r);
                let v = r[i.out as usize];
                (!v.is_nan()).then_some(v)
            };
            Some((
                range,
                [
                    sample(a)?,
                    sample(a.midpoint(mid))?,
                    sample(mid)?,
                    sample(mid.midpoint(b))?,
                    sample(b)?,
                ],
            ))
        });
    let result = integrate_function_with_breakpoints(
        (Bound::Finite(lo), Bound::Finite(hi)),
        &cuts,
        options,
        |x| {
            r[slot] = x;
            run(&i.code, r);
            let v = r[i.out as usize];
            if v.is_nan() { Err(String::new()) } else { Ok(v) }
        },
    );
    match result {
        Ok(result) => result.value,
        Err(_) => NAN,
    }
}

// ---------------------------------------------------------------------------
// Block interpreter: `n <= BLOCK` samples per operation, registers laid out as
// `r[reg * BLOCK + lane]`. Programs with loops never reach it.
// ---------------------------------------------------------------------------

#[inline(always)]
fn lane(reg: u32) -> usize {
    reg as usize * BLOCK
}

/// `d[l] = f(a[l], b[l])`. Registers are single-assignment, so `d` never overlaps `a`
/// or `b`; a register file that did overlap falls back to an indexed loop.
#[inline(always)]
fn map2(r: &mut [f64], n: usize, d: u32, a: u32, b: u32, f: impl Fn(f64, f64) -> f64) {
    let (di, ai, bi) = (lane(d), lane(a), lane(b));
    assert!(n <= BLOCK && di + BLOCK <= r.len() && ai + BLOCK <= r.len() && bi + BLOCK <= r.len());
    if di == ai || di == bi {
        for l in 0..n {
            let v = f(r[ai + l], r[bi + l]);
            r[di + l] = v;
        }
        return;
    }
    let p = r.as_mut_ptr();
    // SAFETY: the three ranges are in bounds (asserted) and `d` differs from `a` and `b`,
    // so the mutable slice overlaps neither shared slice (register ranges are disjoint).
    let (xs, ys, out) = unsafe {
        (
            std::slice::from_raw_parts(p.add(ai), n),
            std::slice::from_raw_parts(p.add(bi), n),
            std::slice::from_raw_parts_mut(p.add(di), n),
        )
    };
    for ((o, &x), &y) in out.iter_mut().zip(xs).zip(ys) {
        *o = f(x, y);
    }
}

#[inline(always)]
fn map1(r: &mut [f64], n: usize, d: u32, a: u32, f: impl Fn(f64) -> f64) {
    let (di, ai) = (lane(d), lane(a));
    assert!(n <= BLOCK && di + BLOCK <= r.len() && ai + BLOCK <= r.len());
    if di == ai {
        for l in 0..n {
            let v = f(r[ai + l]);
            r[di + l] = v;
        }
        return;
    }
    let p = r.as_mut_ptr();
    // SAFETY: as in `map2`.
    let (xs, out) = unsafe {
        (
            std::slice::from_raw_parts(p.add(ai), n),
            std::slice::from_raw_parts_mut(p.add(di), n),
        )
    };
    for (o, &x) in out.iter_mut().zip(xs) {
        *o = f(x);
    }
}

/// The block interpreter. With `simd128` the operations that have an exact two-lane
/// form run through `simd::run_block`; everything else, and every other target, runs
/// the scalar interpreter below. Both agree bit for bit.
#[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
pub(super) fn run_block(code: &[Op], r: &mut [f64], n: usize) {
    super::simd::run_block::<super::simd::Wasm>(code, r, n, run_block_scalar);
}

#[cfg(not(all(target_arch = "wasm32", target_feature = "simd128")))]
#[inline(always)]
pub(super) fn run_block(code: &[Op], r: &mut [f64], n: usize) {
    run_block_scalar(code, r, n);
}

/// The scalar block interpreter, also the vector one's fallback per operation.
pub(super) fn run_block_scalar(code: &[Op], r: &mut [f64], n: usize) {
    for op in code {
        match op {
            Op::Neg { d, a } => map1(r, n, *d, *a, |x| -x),
            Op::Bin { d, op, a, b } => match op {
                Bin::Add => map2(r, n, *d, *a, *b, |x, y| x + y),
                Bin::Sub => map2(r, n, *d, *a, *b, |x, y| x - y),
                Bin::Mul => map2(r, n, *d, *a, *b, |x, y| x * y),
                Bin::Div => map2(r, n, *d, *a, *b, |x, y| bin(Bin::Div, x, y)),
                Bin::Rem => map2(r, n, *d, *a, *b, |x, y| bin(Bin::Rem, x, y)),
                Bin::Pow => map2(r, n, *d, *a, *b, pow),
            },
            Op::PowConst { d, a, y, class } => {
                let (y, class) = (*y, *class);
                map1(r, n, *d, *a, |x| pow_const(x, y, class));
            }
            Op::Cmp { d, c, a, b } => match c {
                Cmp::Eq => map2(r, n, *d, *a, *b, |x, y| cmp(Cmp::Eq, x, y)),
                Cmp::Ne => map2(r, n, *d, *a, *b, |x, y| cmp(Cmp::Ne, x, y)),
                Cmp::Lt => map2(r, n, *d, *a, *b, |x, y| cmp(Cmp::Lt, x, y)),
                Cmp::Le => map2(r, n, *d, *a, *b, |x, y| cmp(Cmp::Le, x, y)),
                Cmp::Gt => map2(r, n, *d, *a, *b, |x, y| cmp(Cmp::Gt, x, y)),
                Cmp::Ge => map2(r, n, *d, *a, *b, |x, y| cmp(Cmp::Ge, x, y)),
            },
            Op::Chain { d, args, cmps } => {
                for l in 0..n {
                    let v = chain(args.iter().map(|a| r[lane(*a) + l]), cmps);
                    r[lane(*d) + l] = v;
                }
            }
            Op::And { d, a, b } => map2(r, n, *d, *a, *b, and),
            Op::Or { d, a, b } => map2(r, n, *d, *a, *b, or),
            Op::Sel { d, c, t, e } => {
                let (di, ci, ti, ei) = (lane(*d), lane(*c), lane(*t), lane(*e));
                for l in 0..n {
                    let v = sel(r[ci + l], r[ti + l], r[ei + l]);
                    r[di + l] = v;
                }
            }
            Op::Skip { .. } => {}
            Op::F1 { d, f, degrees, a } => {
                let degrees = *degrees;
                macro_rules! unary {
                    ($($v:ident => $e:expr),* $(,)?) => {
                        match f {
                            $(F1::$v if !degrees => map1(r, n, *d, *a, |x| {
                                if x.is_nan() { NAN } else { $e(x) }
                            }),)*
                            _ => {
                                let f = *f;
                                map1(r, n, *d, *a, |x| f1(f, degrees, x))
                            }
                        }
                    };
                }
                unary! {
                    Sin => f64::sin, Cos => f64::cos, Tan => f64::tan, Exp => f64::exp,
                    Ln => f64::ln, Sqrt => f64::sqrt, Abs => f64::abs, Floor => f64::floor,
                    Ceil => f64::ceil, Atan => f64::atan, Trunc => f64::trunc,
                }
            }
            Op::IsDefined { d, a } => map1(r, n, *d, *a, |x| f64::from(u8::from(!x.is_nan()))),
            Op::F2 { d, f, a, b } => {
                let f = *f;
                map2(r, n, *d, *a, *b, |x, y| f2(f, x, y));
            }
            Op::MinMax { d, max, args } => {
                for l in 0..n {
                    let v = minmax(*max, args.iter().map(|a| r[lane(*a) + l]));
                    r[lane(*d) + l] = v;
                }
            }
            Op::Lookup { d, values, a } => map1(r, n, *d, *a, |x| lookup(values, x)),
            Op::Dist { d, call, a } => map1(r, n, *d, *a, |x| dist(call, x)),
            Op::Mov { d, s } => {
                let (di, si) = (lane(*d), lane(*s));
                r.copy_within(si..si + n, di);
            }
            Op::Guard { d, v, checks } => {
                for l in 0..n {
                    let bad = checks.iter().any(|c| r[lane(*c) + l].is_nan());
                    let value = if bad { NAN } else { r[lane(*v) + l] };
                    r[lane(*d) + l] = value;
                }
            }
            Op::Series(_) | Op::Integral(_) | Op::Iterate(_) => unreachable!("loops are not block-evaluated"),
        }
    }
}
