use super::{super::real_power, Bin, Cmp, F1, F2, FastProgram, Node};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

mod contract;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bound {
    pub lo: f64,
    pub hi: f64,
}

const EMPTY: Bound = Bound {
    lo: f64::INFINITY,
    hi: f64::NEG_INFINITY,
};
const ALL: Bound = Bound {
    lo: f64::NEG_INFINITY,
    hi: f64::INFINITY,
};

impl Bound {
    pub fn new(lo: f64, hi: f64) -> Self {
        if lo.is_nan() || hi.is_nan() {
            ALL
        } else {
            Self { lo, hi }
        }
    }
    pub fn is_empty(self) -> bool {
        self.lo > self.hi
    }
    pub fn may_be_zero(self) -> bool {
        self.lo <= 0.0 && 0.0 <= self.hi
    }
    fn point(x: f64) -> Self {
        Self::new(x, x)
    }
    fn union(self, other: Self) -> Self {
        if self.is_empty() {
            return other;
        }
        if other.is_empty() {
            return self;
        }
        Self::new(self.lo.min(other.lo), self.hi.max(other.hi))
    }
    fn clamp(self, lo: f64, hi: f64) -> Self {
        let clamped = Self {
            lo: self.lo.max(lo),
            hi: self.hi.min(hi),
        };
        if clamped.is_empty() { EMPTY } else { clamped }
    }
    fn rising(self, f: impl Fn(f64) -> f64) -> Self {
        if self.is_empty() {
            EMPTY
        } else {
            Self::new(f(self.lo), f(self.hi))
        }
    }
    fn falling(self, f: impl Fn(f64) -> f64) -> Self {
        if self.is_empty() {
            EMPTY
        } else {
            Self::new(f(self.hi), f(self.lo))
        }
    }
    fn widen(self) -> Self {
        if self.is_empty() {
            return self;
        }
        let pad = |x: f64| x.abs() * 4.0 * f64::EPSILON + f64::MIN_POSITIVE;
        Self::new(self.lo - pad(self.lo), self.hi + pad(self.hi))
    }
}

fn product(a: Bound, b: Bound) -> Bound {
    if a.is_empty() || b.is_empty() {
        return EMPTY;
    }
    let corners = [a.lo * b.lo, a.lo * b.hi, a.hi * b.lo, a.hi * b.hi];
    if corners.iter().any(|c| c.is_nan()) {
        return ALL;
    }
    Bound::new(
        corners.iter().copied().fold(f64::INFINITY, f64::min),
        corners.iter().copied().fold(f64::NEG_INFINITY, f64::max),
    )
}

fn quotient(a: Bound, b: Bound) -> Bound {
    if a.is_empty() || b.is_empty() || (b.lo == 0.0 && b.hi == 0.0) {
        return EMPTY;
    }
    if b.may_be_zero() {
        return if a.lo >= 0.0 && b.lo == 0.0 {
            Bound::new(0.0f64.min(a.lo / b.hi), f64::INFINITY)
        } else if a.hi <= 0.0 && b.lo == 0.0 {
            Bound::new(f64::NEG_INFINITY, 0.0f64.max(a.hi / b.hi))
        } else {
            ALL
        };
    }
    product(a, Bound::new(1.0 / b.hi, 1.0 / b.lo))
}

/// The most terms of a `sum`/`prod` whose range is enclosed term by term.
const SERIES_TERM_LIMIT: f64 = 128.0;

fn sine(x: Bound) -> Bound {
    if x.is_empty() {
        return EMPTY;
    }
    if x.hi - x.lo >= TAU || (x.hi - x.lo).is_nan() {
        return Bound::new(-1.0, 1.0);
    }
    let contains = |phase: f64| {
        let k = ((x.lo - phase) / TAU).ceil();
        phase + k * TAU <= x.hi
    };
    let (a, b) = (x.lo.sin(), x.hi.sin());
    Bound::new(
        if contains(-FRAC_PI_2) { -1.0 } else { a.min(b) },
        if contains(FRAC_PI_2) { 1.0 } else { a.max(b) },
    )
}

fn tangent(x: Bound) -> Bound {
    if x.is_empty() {
        return EMPTY;
    }
    if x.hi - x.lo >= PI || (x.hi - x.lo).is_nan() {
        return ALL;
    }
    let k = ((x.lo - FRAC_PI_2) / PI).ceil();
    if FRAC_PI_2 + k * PI <= x.hi {
        ALL
    } else {
        x.rising(f64::tan)
    }
}

fn power(base: Bound, exponent: Bound) -> Bound {
    if base.is_empty() || exponent.is_empty() {
        return EMPTY;
    }
    if exponent.lo == exponent.hi {
        let p = exponent.lo;
        if p == 0.0 {
            return Bound::point(1.0);
        }
        if p.fract() == 0.0 && p.abs() < 1e9 {
            let even = p % 2.0 == 0.0;
            if p > 0.0 {
                return if even {
                    let top = base.lo.abs().max(base.hi.abs()).powf(p);
                    let bottom = if base.may_be_zero() {
                        0.0
                    } else {
                        base.lo.abs().min(base.hi.abs()).powf(p)
                    };
                    Bound::new(bottom, top)
                } else {
                    base.rising(|x| x.powf(p))
                };
            }
            return quotient(Bound::point(1.0), power(base, Bound::point(-p)));
        }
        if !p.is_finite() {
            return ALL;
        }
        // A negative number has a real power only when the exponent is a fraction with an odd
        // denominator, whatever the number: x^0.5 has no values left of 0, x^(2/3) mirrors its
        // right side and x^(5/3) turns it over.
        let sign = real_power(-1.0, p).ok().and_then(|v| v.as_number().ok());
        let positive = |x: Bound| {
            let range = if p > 0.0 {
                x.rising(|x| x.powf(p))
            } else {
                x.falling(|x| x.powf(p))
            };
            // Those fractions are evaluated through a root, a few ulps away from `powf`.
            let pad = |v: f64| if sign.is_some() && v.is_finite() { v * 1e-14 } else { 0.0 };
            Bound { lo: range.lo - pad(range.lo), hi: range.hi + pad(range.hi) }
        };
        if base.lo >= 0.0 {
            return positive(base);
        }
        // 0 itself has no negative power.
        let right = if base.hi > 0.0 || (base.hi == 0.0 && p > 0.0) {
            positive(Bound::new(0.0, base.hi))
        } else {
            EMPTY
        };
        let Some(sign) = sign else {
            return right;
        };
        let mirrored = positive(Bound::new((-base.hi).max(0.0), -base.lo));
        let left = if sign < 0.0 {
            Bound::new(-mirrored.hi, -mirrored.lo)
        } else {
            mirrored
        };
        return left.union(right);
    }
    if base.lo > 0.0 {
        let logs = base.rising(f64::ln);
        return product(exponent, logs).rising(f64::exp);
    }
    ALL
}

fn modulo(a: Bound, b: Bound) -> Bound {
    let period = Bound::new(b.lo.min(0.0), b.hi.max(0.0));
    // Between multiples of a constant divisor, mod is the dividend shifted by k m.
    let (m, k) = (b.lo, (a.lo / b.lo).floor());
    if b.lo != b.hi || !m.is_finite() || !k.is_finite() || (a.hi / m).floor() != k {
        return period;
    }
    // The remainder is exact but a - k m rounds, by up to an ulp of the larger term.
    let pad = 4.0 * f64::EPSILON * (a.lo.abs().max(a.hi.abs()) + (k * m).abs());
    Bound::new(a.lo - k * m - pad, a.hi - k * m + pad).clamp(period.lo, period.hi)
}

/// `r + PI/2`, padded for the rounding of the sum and of PI/2: the absolute error is
/// that of a number the size of the operands, not of the (possibly tiny) result.
fn quarter_turn(r: Bound) -> Bound {
    if r.is_empty() {
        return EMPTY;
    }
    let pad = 4.0 * f64::EPSILON * (r.lo.abs().max(r.hi.abs()) + FRAC_PI_2);
    Bound::new(r.lo + FRAC_PI_2 - pad, r.hi + FRAC_PI_2 + pad)
}

fn apply(f: F1, degrees: bool, x: Bound) -> Bound {
    if x.is_empty() {
        return EMPTY;
    }
    let radians = |x: Bound| {
        if degrees {
            Bound::new(x.lo.to_radians(), x.hi.to_radians())
        } else {
            x
        }
    };
    let degrees_out = |r: Bound| {
        if degrees {
            Bound::new(r.lo.to_degrees(), r.hi.to_degrees())
        } else {
            r
        }
    };
    match f {
        F1::Sin => sine(radians(x)),
        F1::Cos => {
            sine(quarter_turn(radians(x)))
        }
        F1::Tan => tangent(radians(x)),
        F1::Csc => quotient(Bound::point(1.0), sine(radians(x))),
        F1::Sec => {
            quotient(Bound::point(1.0), sine(quarter_turn(radians(x))))
        }
        F1::Cot => {
            let r = radians(x);
            quotient(Bound::point(1.0), tangent(r))
        }
        F1::Asin => degrees_out(x.clamp(-1.0, 1.0).rising(f64::asin)),
        F1::Acos => degrees_out(x.clamp(-1.0, 1.0).falling(f64::acos)),
        F1::Atan => degrees_out(x.rising(f64::atan)),
        F1::Acsc | F1::Asec | F1::Acot => degrees_out(Bound::new(-PI, PI)),
        F1::Sinh => x.rising(f64::sinh),
        F1::Cosh => {
            let top = x.lo.abs().max(x.hi.abs()).cosh();
            Bound::new(
                if x.may_be_zero() {
                    1.0
                } else {
                    x.lo.abs().min(x.hi.abs()).cosh()
                },
                top,
            )
        }
        F1::Tanh => x.rising(f64::tanh),
        F1::Asinh => x.rising(f64::asinh),
        F1::Acosh => x.clamp(1.0, f64::INFINITY).rising(f64::acosh),
        F1::Atanh => {
            let inside = x.clamp(-1.0, 1.0);
            if inside.lo == inside.hi && inside.lo.abs() == 1.0 {
                EMPTY
            } else {
                inside.rising(crate::special::atanh)
            }
        }
        F1::Csch | F1::Coth => {
            if x.lo == 0.0 && x.hi == 0.0 {
                EMPTY
            } else if x.may_be_zero() {
                ALL
            } else {
                x.falling(|t| super::eval::apply(f, false, t))
            }
        }
        F1::Sech => {
            let sech = |t| super::eval::apply(f, false, t);
            let lo = sech(x.lo.abs().max(x.hi.abs()));
            let hi = if x.may_be_zero() {
                1.0
            } else {
                sech(x.lo.abs().min(x.hi.abs()))
            };
            Bound::new(lo, hi)
        }
        F1::Sqrt => x.clamp(0.0, f64::INFINITY).rising(f64::sqrt),
        F1::Cbrt => x.rising(f64::cbrt),
        F1::IsDefined => Bound::new(0.0, 1.0),
        F1::Sign => x.rising(|v| if v == 0.0 { 0.0 } else { v.signum() }),
        F1::Abs => {
            let top = x.lo.abs().max(x.hi.abs());
            Bound::new(
                if x.may_be_zero() {
                    0.0
                } else {
                    x.lo.abs().min(x.hi.abs())
                },
                top,
            )
        }
        F1::Floor => x.rising(f64::floor),
        F1::Ceil => x.rising(f64::ceil),
        F1::Round => x.rising(f64::round),
        F1::Trunc => x.rising(f64::trunc),
        F1::Exp => x.rising(f64::exp),
        F1::Ln => positive_log(x, f64::ln),
        F1::Log10 => positive_log(x, f64::log10),
        F1::Log2 => positive_log(x, f64::log2),
        // Monotone, but a rational approximation may wobble by a few ulps:
        // pad by far more than that, and keep to the true range.
        F1::Erf => {
            let b = x.rising(crate::special::erf);
            Bound::new(b.lo - 1e-12, b.hi + 1e-12).clamp(-1.0, 1.0)
        }
        F1::Erfc => {
            let b = x.falling(crate::special::erfc);
            Bound::new(b.lo - 1e-12, b.hi + 1e-12).clamp(0.0, 2.0)
        }
    }
}

fn positive_log(x: Bound, log: impl Fn(f64) -> f64) -> Bound {
    let x = x.clamp(0.0, f64::INFINITY);
    if x.is_empty() {
        EMPTY
    } else if x.hi == 0.0 {
        // ln(0) is -inf, a value.
        Bound::new(f64::NEG_INFINITY, f64::NEG_INFINITY)
    } else {
        Bound::new(
            if x.lo == 0.0 {
                f64::NEG_INFINITY
            } else {
                log(x.lo)
            },
            log(x.hi),
        )
    }
}

fn comparison(op: Cmp, a: Bound, b: Bound) -> Bound {
    if a.is_empty() || b.is_empty() {
        return EMPTY;
    }
    let (yes, no) = match op {
        Cmp::Eq => (
            a.lo == a.hi && a.lo == b.lo && b.lo == b.hi,
            a.hi < b.lo || b.hi < a.lo,
        ),
        Cmp::Ne => (
            a.hi < b.lo || b.hi < a.lo,
            a.lo == a.hi && a.lo == b.lo && b.lo == b.hi,
        ),
        Cmp::Lt => (a.hi < b.lo, a.lo >= b.hi),
        Cmp::Le => (a.hi <= b.lo, a.lo > b.hi),
        Cmp::Gt => (a.lo > b.hi, a.hi <= b.lo),
        Cmp::Ge => (a.lo >= b.hi, a.hi < b.lo),
    };
    if yes {
        Bound::point(1.0)
    } else if no {
        Bound::point(0.0)
    } else {
        Bound::new(0.0, 1.0)
    }
}

/// Side results of an enclosure pass: the largest trigonometric argument
/// variation, and whether every visited node is provably defined.
struct Track {
    phase: f64,
    defined: bool,
    /// False once any node's bound may leave the range where float32 arithmetic
    /// tracks the f64 evaluator (see `F32_LIMIT`, `F32_REM_RATIO`).
    f32_safe: bool,
    /// Whether a loop is analysed (the float32 gate) or has no enclosure (every other use).
    loops: bool,
}

/// Finite magnitudes beyond this overflow (or lose all accuracy in) float32.
const F32_LIMIT: f64 = 1e38;
/// `floor(a / b) * b` is exact in float32 only while the quotient stays well
/// below 2^24; 2^22 leaves two bits of margin.
const F32_REM_RATIO: f64 = 4194304.0;

/// Whether `a % b` / `mod(a, b)` keeps a float32 quotient exact over the boxes.
fn rem_f32_safe(a: Bound, b: Bound) -> bool {
    let num = a.lo.abs().max(a.hi.abs());
    let den = if b.lo > 0.0 {
        b.lo
    } else if b.hi < 0.0 {
        -b.hi
    } else {
        0.0
    };
    den > 0.0 && num / den <= F32_REM_RATIO
}

impl Track {
    fn new() -> Self {
        Self {
            phase: 0.0,
            defined: true,
            f32_safe: true,
            loops: false,
        }
    }
}

/// Whether the integer range `[lo, hi]` of `x / PI - offset` holds no integer, i.e. a
/// pole of period PI at `offset * PI` is avoided. `x` is in radians.
fn avoids_poles(x: Bound, offset: f64) -> bool {
    if !x.lo.is_finite() || !x.hi.is_finite() {
        return false;
    }
    let (a, b) = ((x.lo / PI) - offset, (x.hi / PI) - offset);
    let margin = |t: f64| 1e-9 * (1.0 + t.abs());
    (a - margin(a)).ceil() > (b + margin(b)).floor()
}

/// Whether a one-argument function is defined at every point of `a` (a
/// conservative whitelist: anything not listed is "not provably defined").
fn total_on(f: F1, degrees: bool, a: Bound) -> bool {
    let radians = |x: Bound| {
        if degrees {
            Bound::new(x.lo.to_radians(), x.hi.to_radians())
        } else {
            x
        }
    };
    match f {
        F1::Sin
        | F1::Cos
        | F1::Atan
        | F1::Sinh
        | F1::Cosh
        | F1::Tanh
        | F1::Asinh
        | F1::Exp
        | F1::Abs
        | F1::Cbrt
        | F1::Floor
        | F1::Ceil
        | F1::Round
        | F1::Trunc
        | F1::Sign
        | F1::Erf
        | F1::Erfc
        | F1::Sech
        | F1::IsDefined => true,
        F1::Asin | F1::Acos => a.lo >= -1.0 && a.hi <= 1.0,
        F1::Acosh => a.lo >= 1.0,
        F1::Atanh => a.lo > -1.0 && a.hi < 1.0,
        F1::Sqrt => a.lo >= 0.0,
        F1::Ln | F1::Log10 | F1::Log2 => a.lo > 0.0,
        F1::Tan | F1::Sec => avoids_poles(radians(a), 0.5),
        F1::Csc | F1::Cot => avoids_poles(radians(a), 0.0),
        F1::Csch | F1::Coth => !a.may_be_zero(),
        F1::Acsc | F1::Asec | F1::Acot => false,
    }
}

/// Whether `base ^ exponent` is defined at every point of the box.
fn power_defined(base: Bound, exponent: Bound) -> bool {
    if exponent.lo == exponent.hi {
        let p = exponent.lo;
        if p.fract() == 0.0 && p.abs() < 1e9 {
            return if p >= 1.0 { true } else { !base.may_be_zero() };
        }
    }
    base.lo > 0.0
}

fn bound(node: &Node, slots: &mut [Bound], track: &mut Track) -> Option<Bound> {
    let result = bound_node(node, slots, track)?;
    // An empty or unbounded result may hide a pole, an overflow or a NaN.
    if result.is_empty() || !result.lo.is_finite() || !result.hi.is_finite() {
        track.defined = false;
    }
    // Infinite bounds (poles, f64 overflow) are infinite in float32 too; only a
    // finite magnitude float32 cannot hold is a divergence.
    let big = |x: f64| x.is_finite() && x.abs() > F32_LIMIT;
    if big(result.lo) || big(result.hi) {
        track.f32_safe = false;
    }
    Some(result)
}

fn bound_node(node: &Node, slots: &mut [Bound], phase: &mut Track) -> Option<Bound> {
    Some(match node {
        // No enclosure is claimed, as for an expression without a fast program.
        Node::Dist(..) => return None,
        Node::Const(c) => Bound::point(*c),
        Node::Slot(s) => slots[*s],
        Node::Lookup(values, all, index) => {
            let range = bound(index, slots, phase)?;
            // An index with no value (`sqrt` of a negative box) reaches no entry.
            if range.is_empty() {
                return Some(EMPTY);
            }
            {
                // Defined only if every reachable entry exists and is a number.
                let first = range.lo.floor();
                let last = range.hi.floor();
                let ok = first >= 1.0
                    && last <= values.len() as f64
                    && last - first <= 64.0
                    && values[first as usize - 1..last as usize]
                        .iter()
                        .all(|v| v.is_finite());
                if !ok {
                    phase.defined = false;
                }
            }
            // Indices round down, so [lo, hi] reaches entries floor(lo)..floor(hi).
            let start = range.lo.floor().max(1.0) as usize;
            let end = range.hi.floor().min(values.len() as f64).max(0.0) as usize;
            // Cached full-table bounds keep interval queries O(1), even when
            // a cell spans thousands of entries. A single index is exact.
            if start > end {
                EMPTY
            } else if start == end {
                let value = values[start - 1];
                if value.is_finite() {
                    Bound::point(value)
                } else {
                    EMPTY
                }
            } else {
                *all
            }
        }
        Node::Neg(a) => {
            let a = bound(a, slots, phase)?;
            if a.is_empty() {
                EMPTY
            } else {
                Bound::new(-a.hi, -a.lo)
            }
        }
        Node::Bin(op, a, b) => {
            let (a, b) = (bound(a, slots, phase)?, bound(b, slots, phase)?);
            if a.is_empty() || b.is_empty() {
                return Some(EMPTY);
            }
            match op {
                Bin::Add => Bound::new(a.lo + b.lo, a.hi + b.hi),
                Bin::Sub => Bound::new(a.lo - b.hi, a.hi - b.lo),
                Bin::Mul => product(a, b),
                Bin::Div => {
                    if b.may_be_zero() {
                        phase.defined = false;
                    }
                    quotient(a, b)
                }
                Bin::Pow => {
                    if !power_defined(a, b) {
                        phase.defined = false;
                    }
                    power(a, b)
                }
                Bin::Rem => {
                    if b.may_be_zero() {
                        phase.defined = false;
                    }
                    if !rem_f32_safe(a, b) {
                        phase.f32_safe = false;
                    }
                    let m = b.lo.abs().max(b.hi.abs());
                    Bound::new(-m, m)
                }
            }
        }
        Node::Cmp(op, a, b) => comparison(*op, bound(a, slots, phase)?, bound(b, slots, phase)?),
        Node::Chain(args, ops) => {
            let mut result = Bound::point(1.0);
            let mut previous = bound(&args[0], slots, phase)?;
            for (arg, op) in args[1..].iter().zip(ops) {
                let next = bound(arg, slots, phase)?;
                let test = comparison(*op, previous, next);
                if test.is_empty() {
                    return Some(EMPTY);
                }
                result = Bound::new(result.lo.min(test.lo), result.hi.min(test.hi));
                if result.hi == 0.0 {
                    break;
                }
                previous = next;
            }
            result
        }
        Node::And(a, b) => {
            let a = bound(a, slots, phase)?;
            if a.is_empty() {
                // Undefined on the left: only a false right side decides.
                let b = bound(b, slots, phase)?;
                if b.is_empty() || b.lo > 0.0 || b.hi < 0.0 { EMPTY } else { Bound::point(0.0) }
            } else if a.hi == 0.0 {
                a
            } else {
                let b = bound(b, slots, phase)?;
                if b.is_empty() {
                    if a.lo == 0.0 {
                        Bound::point(0.0)
                    } else {
                        EMPTY
                    }
                } else {
                    Bound::new(a.lo.min(b.lo), a.hi.min(b.hi))
                }
            }
        }
        Node::Or(a, b) => {
            let a = bound(a, slots, phase)?;
            if a.is_empty() {
                // Undefined on the left: only a true right side decides.
                let b = bound(b, slots, phase)?;
                if b.is_empty() || (b.lo == 0.0 && b.hi == 0.0) { EMPTY } else { Bound::point(1.0) }
            } else if a.lo == 1.0 {
                a
            } else {
                let b = bound(b, slots, phase)?;
                if b.is_empty() {
                    if a.hi == 1.0 {
                        Bound::point(1.0)
                    } else {
                        EMPTY
                    }
                } else {
                    Bound::new(a.lo.max(b.lo), a.hi.max(b.hi))
                }
            }
        }
        Node::F1(F1::IsDefined, _, _) => Bound::new(0.0, 1.0),
        Node::F1(f, degrees, a) => {
            let a = bound(a, slots, phase)?;
            if matches!(f, F1::Sin | F1::Cos | F1::Tan | F1::Csc | F1::Sec | F1::Cot)
                && !a.is_empty()
            {
                let width = (a.hi - a.lo) * if *degrees { PI / 180.0 } else { 1.0 };
                phase.phase = phase.phase.max(width);
            }
            if !total_on(*f, *degrees, a) {
                phase.defined = false;
            }
            apply(*f, *degrees, a)
        }
        Node::F2(f, a, b) => {
            let (a, b) = (bound(a, slots, phase)?, bound(b, slots, phase)?);
            if a.is_empty() || b.is_empty() {
                return Some(EMPTY);
            }
            match f {
                F2::Atan2 | F2::Atan2Degrees => {
                    if a.may_be_zero() && b.may_be_zero() {
                        phase.defined = false;
                    }
                    if matches!(f, F2::Atan2) {
                        Bound::new(-PI, PI)
                    } else {
                        Bound::new(-180.0, 180.0)
                    }
                }
                F2::Pow => {
                    if !power_defined(a, b) {
                        phase.defined = false;
                    }
                    power(a, b)
                }
                F2::NthRoot => {
                    phase.defined = false;
                    let degree = b.lo;
                    if degree == b.hi && degree > 0.0 && degree.fract() == 0.0 && degree % 2.0 == 1.0 {
                        // An odd root of any number is real.
                        a.rising(|x| x.signum() * x.abs().powf(1.0 / degree)).widen()
                    } else if degree == b.hi && degree != 0.0 {
                        power(a, Bound::point(1.0 / degree))
                    } else {
                        ALL
                    }
                }
                F2::Mod => {
                    if b.may_be_zero() {
                        phase.defined = false;
                    }
                    if !rem_f32_safe(a, b) {
                        phase.f32_safe = false;
                    }
                    modulo(a, b)
                }
                F2::LogBase | F2::Round => return None,
            }
        }
        Node::MinMax(max, args) => {
            let mut result: Option<Bound> = None;
            for arg in args {
                let b = bound(arg, slots, phase)?;
                if b.is_empty() {
                    return Some(EMPTY);
                }
                result = Some(match result {
                    None => b,
                    Some(r) if *max => Bound::new(r.lo.max(b.lo), r.hi.max(b.hi)),
                    Some(r) => Bound::new(r.lo.min(b.lo), r.hi.min(b.hi)),
                });
            }
            result.unwrap_or(EMPTY)
        }
        Node::Piece(branches) => {
            let mut result = EMPTY;
            let mut certain = false;
            for (condition, value) in branches {
                // Where a condition is undefined it is read as false and the next branch is taken, so
                // a branch is only certain when its condition is provably defined as well as true.
                let outer = phase.defined;
                phase.defined = true;
                let condition = match condition {
                    Some(condition) => bound(condition, slots, phase)?,
                    None => Bound::point(1.0),
                };
                let condition_defined = phase.defined;
                phase.defined = outer && condition_defined;
                if condition.is_empty() || condition.hi == 0.0 {
                    continue;
                }
                result = result.union(bound(value, slots, phase)?);
                if condition.lo == 1.0 && condition_defined {
                    certain = true;
                    break;
                }
            }
            // Without a branch that is surely taken, some point may match none.
            if !certain {
                phase.defined = false;
            }
            result
        }
        Node::Let(bindings, body) => {
            for (slot, value) in bindings {
                slots[*slot] = bound(value, slots, phase)?;
            }
            bound(body, slots, phase)?
        }
        Node::Series {
            body,
            slot,
            lo,
            hi,
            step,
            product: multiply,
            list_divisor,
        } => {
            let (lo, hi) = (bound(lo, slots, phase)?, bound(hi, slots, phase)?);
            let step = match step {
                Some(step) => bound(step, slots, phase)?,
                None => Bound::point(1.0),
            };
            // Only a fixed integer range has a known set of terms; one that
            // moves with the inputs, or is long, keeps the unbounded answer.
            if lo.is_empty()
                || hi.is_empty()
                || lo.lo != lo.hi
                || hi.lo != hi.hi
                || step.lo != step.hi
                || step.lo == 0.0
                || step.lo.fract() != 0.0
                || !lo.lo.is_finite()
                || !hi.lo.is_finite()
            {
                return None;
            }
            let (start, end, step) = (lo.lo.ceil(), hi.lo.floor(), step.lo);
            let count = ((end - start) / step).floor() + 1.0;
            if count > SERIES_TERM_LIMIT {
                return None;
            }
            if count < 1.0 {
                phase.defined = false;
            }
            let mut total = Bound::point(if *multiply { 1.0 } else { 0.0 });
            // Rounding error of a long fold grows with its length and with the
            // largest partial result, so pad by both once it is done.
            let mut magnitude: f64 = 0.0;
            let mut x = start;
            for _ in 0..count.max(0.0) as usize {
                slots[*slot] = Bound::point(x);
                let term = bound(body, slots, phase)?;
                if term.is_empty() {
                    return Some(EMPTY);
                }
                total = if *multiply {
                    product(total, term)
                } else {
                    Bound::new(total.lo + term.lo, total.hi + term.hi)
                };
                magnitude = if *multiply {
                    magnitude.max(total.lo.abs()).max(total.hi.abs())
                } else {
                    magnitude + term.lo.abs().max(term.hi.abs())
                };
                x += step;
            }
            let pad = magnitude * 4.0 * f64::EPSILON * (count.max(0.0) + 1.0);
            let total = Bound::new(total.lo - pad, total.hi + pad);
            match list_divisor {
                // Dividing by a positive count keeps the enclosure's order.
                Some(divisor) if !*multiply => Bound::new(total.lo / divisor, total.hi / divisor),
                _ => total,
            }
        }
        Node::Integral { .. } => return None,
        // No enclosure is claimed for a loop: the cells it is asked about are subdivided, not skipped.
        Node::Iterate { slots: params, init, body, limit } if phase.loops => {
            contract::bound_iterate(params, init, body, *limit, slots, phase)?
        }
        Node::Iterate { .. } | Node::Next(_) => return None,
    })
    .map(|b: Bound| {
        if b.lo.is_nan() || b.hi.is_nan() {
            ALL
        } else {
            b
        }
    })
}

/// Whether `node` is provably at least zero (or never defined) whatever real values its
/// slots hold: an enclosure with every slot unbounded is a superset of every actual value.
pub(super) fn nonnegative_for_all_inputs(node: &Node, slots: usize) -> bool {
    let mut slots = vec![ALL; slots];
    bound(node, &mut slots, &mut Track::new()).is_some_and(|range| range.is_empty() || range.lo >= 0.0)
}

pub(super) fn bound_with_variable(
    node: &Node,
    values: &[f64],
    variable: usize,
    lo: f64,
    hi: f64,
) -> Option<Bound> {
    let mut buffer = [EMPTY; 16];
    let mut heap;
    let slots = if values.len() <= buffer.len() {
        &mut buffer[..values.len()]
    } else {
        heap = vec![EMPTY; values.len()];
        &mut heap[..]
    };
    for (slot, &value) in slots.iter_mut().zip(values) {
        *slot = Bound::point(value);
    }
    slots[variable] = Bound::new(lo, hi);
    bound(node, slots, &mut Track::new()).map(Bound::widen)
}

/// A range enclosure with the facts a region sampler needs to act on it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoundInfo {
    /// Encloses the value at every point of the box where the expression is defined.
    pub range: Bound,
    /// Largest trigonometric argument variation, in radians.
    pub phase: f64,
    /// True only if the expression is provably defined (no NaN, pole, domain violation or overflow) at EVERY
    /// point of the box.
    pub defined: bool,
}

// ---- First-order (mean value) enclosures by interval automatic differentiation ----

/// Most inputs a gradient is tracked for; programs with more fall back to natural bounds.
const MAX_GRAD: usize = 4;
const ZERO: Bound = Bound { lo: 0.0, hi: 0.0 };

/// A value enclosure and the enclosures of its partial derivatives over a box.
#[derive(Clone, Copy)]
struct Dual {
    v: Bound,
    g: [Bound; MAX_GRAD],
}

impl Dual {
    fn constant(v: Bound) -> Self {
        Self {
            v,
            g: [ZERO; MAX_GRAD],
        }
    }
    fn is_constant(&self, n: usize) -> bool {
        self.g[..n].iter().all(|g| g.lo == 0.0 && g.hi == 0.0)
    }
}

/// Bookkeeping for rounding: the magnitudes met and the number of operations.
struct Ad {
    n: usize,
    nodes: f64,
    vmag: f64,
    gmag: f64,
}

impl Ad {
    fn new(n: usize) -> Self {
        Self {
            n,
            nodes: 0.0,
            vmag: 0.0,
            gmag: 0.0,
        }
    }
}

fn add_b(a: Bound, b: Bound) -> Bound {
    Bound::new(a.lo + b.lo, a.hi + b.hi)
}

fn sub_b(a: Bound, b: Bound) -> Bound {
    Bound::new(a.lo - b.hi, a.hi - b.lo)
}

fn neg_b(a: Bound) -> Bound {
    Bound::new(-a.hi, -a.lo)
}

fn magnitude(b: Bound) -> f64 {
    b.lo.abs().max(b.hi.abs())
}

fn dual_add(a: Dual, b: Dual, n: usize, subtract: bool) -> Dual {
    let op = if subtract { sub_b } else { add_b };
    let mut out = Dual::constant(op(a.v, b.v));
    for i in 0..n {
        out.g[i] = op(a.g[i], b.g[i]);
    }
    out
}

/// `f(a)` with `f' = slope` over the box (chain rule).
fn chain(a: Dual, v: Bound, slope: Bound, n: usize) -> Dual {
    let mut out = Dual::constant(v);
    for i in 0..n {
        out.g[i] = product(a.g[i], slope);
    }
    out
}

fn ad(node: &Node, slots: &mut [Dual], cx: &mut Ad) -> Option<Dual> {
    let d = ad_node(node, slots, cx)?;
    let n = cx.n;
    if d.v.is_empty() || !d.v.lo.is_finite() || !d.v.hi.is_finite() {
        return None;
    }
    cx.nodes += 1.0;
    cx.vmag = cx.vmag.max(magnitude(d.v));
    for g in &d.g[..n] {
        if g.is_empty() || !g.lo.is_finite() || !g.hi.is_finite() {
            return None;
        }
        cx.gmag = cx.gmag.max(magnitude(*g));
    }
    Some(d)
}

/// Differentiates `node` where it is provably continuously differentiable on the
/// whole box; `None` where that cannot be shown (kinks, steps, domain edges, ...).
fn ad_node(node: &Node, slots: &mut [Dual], cx: &mut Ad) -> Option<Dual> {
    let n = cx.n;
    Some(match node {
        Node::Const(c) => Dual::constant(Bound::point(*c)),
        Node::Slot(s) => slots[*s],
        Node::Neg(a) => {
            let a = ad(a, slots, cx)?;
            let mut out = Dual::constant(neg_b(a.v));
            for i in 0..n {
                out.g[i] = neg_b(a.g[i]);
            }
            out
        }
        Node::Bin(op, a, b) => {
            let (a, b) = (ad(a, slots, cx)?, ad(b, slots, cx)?);
            match op {
                Bin::Add => dual_add(a, b, n, false),
                Bin::Sub => dual_add(a, b, n, true),
                Bin::Mul => {
                    let mut out = Dual::constant(product(a.v, b.v));
                    for i in 0..n {
                        out.g[i] = add_b(product(a.g[i], b.v), product(a.v, b.g[i]));
                    }
                    out
                }
                Bin::Div => {
                    if b.v.may_be_zero() {
                        return None;
                    }
                    let q = quotient(a.v, b.v);
                    let mut out = Dual::constant(q);
                    for i in 0..n {
                        // (u/v)' = u'/v - (u/v)(v'/v)
                        out.g[i] = sub_b(quotient(a.g[i], b.v), product(q, quotient(b.g[i], b.v)));
                    }
                    out
                }
                Bin::Pow => ad_power(a, b, n)?,
                Bin::Rem => return None,
            }
        }
        Node::F2(F2::Pow, a, b) => {
            let (a, b) = (ad(a, slots, cx)?, ad(b, slots, cx)?);
            ad_power(a, b, n)?
        }
        Node::F1(f, degrees, a) => {
            let a = ad(a, slots, cx)?;
            let v = apply(*f, *degrees, a.v);
            let to_radians = if *degrees { PI / 180.0 } else { 1.0 };
            let slope = match f {
                F1::Sin => product(apply(F1::Cos, *degrees, a.v), Bound::point(to_radians)),
                F1::Cos => neg_b(product(
                    apply(F1::Sin, *degrees, a.v),
                    Bound::point(to_radians),
                )),
                F1::Exp => v,
                F1::Sinh => apply(F1::Cosh, false, a.v),
                F1::Cosh => apply(F1::Sinh, false, a.v),
                F1::Tanh => {
                    let sq = power(v, Bound::point(2.0));
                    Bound::new(1.0 - sq.hi, 1.0 - sq.lo)
                }
                F1::Atan if !*degrees => {
                    let sq = power(a.v, Bound::point(2.0));
                    quotient(Bound::point(1.0), Bound::new(1.0 + sq.lo, 1.0 + sq.hi))
                }
                F1::Ln if a.v.lo > 0.0 => quotient(Bound::point(1.0), a.v),
                F1::Sqrt if a.v.lo > 0.0 => quotient(Bound::point(0.5), v),
                F1::Abs if a.v.lo > 0.0 => Bound::point(1.0),
                F1::Abs if a.v.hi < 0.0 => Bound::point(-1.0),
                _ => return None,
            };
            chain(a, v, slope, n)
        }
        Node::Let(bindings, body) => {
            for (slot, value) in bindings {
                slots[*slot] = ad(value, slots, cx)?;
            }
            ad(body, slots, cx)?
        }
        Node::Series {
            body,
            slot,
            lo,
            hi,
            step,
            product: false,
            list_divisor: None,
        } => {
            let lo = ad(lo, slots, cx)?;
            let hi = ad(hi, slots, cx)?;
            let step = match step {
                Some(step) => ad(step, slots, cx)?,
                None => Dual::constant(Bound::point(1.0)),
            };
            let fixed = |d: &Dual| d.v.lo == d.v.hi && d.v.lo.is_finite() && d.is_constant(n);
            if !fixed(&lo) || !fixed(&hi) || !fixed(&step) {
                return None;
            }
            let (start, end, step) = (lo.v.lo.ceil(), hi.v.lo.floor(), step.v.lo);
            if step == 0.0 || step.fract() != 0.0 {
                return None;
            }
            let count = ((end - start) / step).floor() + 1.0;
            if !(1.0..=SERIES_TERM_LIMIT).contains(&count) {
                return None;
            }
            let mut total = Dual::constant(ZERO);
            let mut x = start;
            for _ in 0..count as usize {
                slots[*slot] = Dual::constant(Bound::point(x));
                total = dual_add(total, ad(body, slots, cx)?, n, false);
                x += step;
            }
            total
        }
        _ => return None,
    })
}

fn ad_power(a: Dual, b: Dual, n: usize) -> Option<Dual> {
    if b.v.lo != b.v.hi || !b.is_constant(n) {
        return None;
    }
    let p = b.v.lo;
    let integer = p.fract() == 0.0 && p.abs() < 1e9;
    if p == 0.0 {
        return Some(Dual::constant(Bound::point(1.0)));
    }
    // Differentiable at 0 only for a positive integer exponent.
    let smooth = if integer {
        p >= 1.0 || !a.v.may_be_zero()
    } else {
        a.v.lo > 0.0
    };
    if !smooth {
        return None;
    }
    let slope = product(Bound::point(p), power(a.v, Bound::point(p - 1.0)));
    Some(chain(a, power(a.v, b.v), slope, n))
}

/// Two AD passes over one box: gradients over the whole box, and the value at its center.
struct MeanValue {
    n: usize,
    boxed: Vec<Dual>,
    center: Vec<Dual>,
    dx: [Bound; MAX_GRAD],
    cx_box: Ad,
    cx_center: Ad,
}

impl MeanValue {
    fn new(program: &FastProgram, inputs: &[(f64, f64)]) -> Option<Self> {
        let n = inputs.len();
        if n > MAX_GRAD || n != program.inputs {
            return None;
        }
        let mut this = Self {
            n,
            boxed: vec![Dual::constant(EMPTY); program.slots],
            center: vec![Dual::constant(EMPTY); program.slots],
            dx: [ZERO; MAX_GRAD],
            cx_box: Ad::new(n),
            cx_center: Ad::new(n),
        };
        for (i, &(lo, hi)) in inputs.iter().enumerate() {
            if !lo.is_finite() || !hi.is_finite() || lo > hi {
                return None;
            }
            let c = lo * 0.5 + hi * 0.5;
            this.dx[i] = Bound::new(lo - c, hi - c);
            this.boxed[i] = Dual::constant(Bound::new(lo, hi));
            this.boxed[i].g[i] = Bound::point(1.0);
            this.center[i] = Dual::constant(Bound::point(c));
            this.center[i].g[i] = Bound::point(1.0);
        }
        Some(this)
    }

    fn pair(&mut self, node: &Node) -> Option<(Dual, Dual)> {
        Some((
            ad(node, &mut self.boxed, &mut self.cx_box)?,
            ad(node, &mut self.center, &mut self.cx_center)?,
        ))
    }

    /// `f(c) + sum_i [df/dx_i] (X_i - c_i)`, padded for rounding.
    fn range(&self, (in_box, at_center): (Dual, Dual)) -> Bound {
        let mut total = at_center.v;
        let mut scale = self.cx_center.vmag + self.cx_box.vmag;
        for i in 0..self.n {
            total = add_b(total, product(in_box.g[i], self.dx[i]));
            scale += self.cx_box.gmag * magnitude(self.dx[i]);
        }
        let nodes = self.cx_center.nodes + self.cx_box.nodes;
        let pad = scale * 4.0 * f64::EPSILON * (nodes + 1.0);
        Bound::new(total.lo - pad, total.hi + pad)
    }

    /// First-order enclosure of a numeric or boolean node, `None` if none applies.
    fn tight(&mut self, node: &Node) -> Option<Bound> {
        match node {
            Node::Cmp(op, a, b) => {
                let (a, b) = (self.pair(a)?, self.pair(b)?);
                let diff = (
                    dual_add(a.0, b.0, self.n, true),
                    dual_add(a.1, b.1, self.n, true),
                );
                Some(comparison(*op, self.range(diff).widen(), ZERO))
            }
            Node::Chain(args, ops) => {
                let pairs: Vec<Option<(Dual, Dual)>> = args.iter().map(|a| self.pair(a)).collect();
                let mut result = Bound::point(1.0);
                for (i, op) in ops.iter().enumerate() {
                    let link = match (pairs[i], pairs[i + 1]) {
                        (Some(a), Some(b)) => {
                            let diff = (
                                dual_add(a.0, b.0, self.n, true),
                                dual_add(a.1, b.1, self.n, true),
                            );
                            comparison(*op, self.range(diff).widen(), ZERO)
                        }
                        _ => Bound::new(0.0, 1.0),
                    };
                    result = Bound::new(result.lo.min(link.lo), result.hi.min(link.hi));
                }
                Some(result)
            }
            Node::And(a, b) => {
                let (a, b) = (self.tight(a), self.tight(b));
                let unknown = Bound::new(0.0, 1.0);
                let (a, b) = (a.unwrap_or(unknown), b.unwrap_or(unknown));
                Some(Bound::new(a.lo.min(b.lo), a.hi.min(b.hi)))
            }
            Node::Or(a, b) => {
                let (a, b) = (self.tight(a), self.tight(b));
                let unknown = Bound::new(0.0, 1.0);
                let (a, b) = (a.unwrap_or(unknown), b.unwrap_or(unknown));
                Some(Bound::new(a.lo.max(b.lo), a.hi.max(b.hi)))
            }
            _ => {
                let pair = self.pair(node)?;
                Some(self.range(pair).widen())
            }
        }
    }
}

// ---- Cell-local simplification (Keeter-style) ----

/// A program specialised to one box, with how much of its branching the box decided.
#[derive(Clone, Debug)]
pub struct Simplified {
    /// Agrees with the original at every point of the box (value and definedness);
    /// it may differ anywhere outside it.
    pub program: FastProgram,
    /// Number of `min`/`max` arguments and piecewise branches the box ruled out.
    pub decided: usize,
    /// Number of `min`/`max`/piecewise choices still open in `program`. Zero means
    /// the program is branch-free over the box (apart from other non-smooth nodes).
    pub open_choices: usize,
}

struct Simplifier {
    decided: usize,
}

impl Simplifier {
    /// Range and definedness of a subtree over the box, as the rest of the pass sees it.
    fn range(&self, node: &Node, slots: &mut [Bound]) -> Option<(Bound, bool)> {
        let mut track = Track::new();
        let range = bound(node, slots, &mut track)?;
        Some((range, track.defined))
    }

    fn many(&mut self, nodes: &[Node], slots: &mut [Bound]) -> Vec<Node> {
        nodes.iter().map(|n| self.node(n, slots)).collect()
    }

    fn boxed(&mut self, node: &Node, slots: &mut [Bound]) -> Box<Node> {
        Box::new(self.node(node, slots))
    }

    fn node(&mut self, node: &Node, slots: &mut [Bound]) -> Node {
        match node {
            Node::Lookup(values, all, index) => {
                Node::Lookup(values.clone(), *all, self.boxed(index, slots))
            }
            Node::Neg(a) => Node::Neg(self.boxed(a, slots)),
            Node::Bin(op, a, b) => Node::Bin(*op, self.boxed(a, slots), self.boxed(b, slots)),
            Node::Cmp(op, a, b) => Node::Cmp(*op, self.boxed(a, slots), self.boxed(b, slots)),
            Node::Chain(args, ops) => Node::Chain(self.many(args, slots), ops.clone()),
            Node::And(a, b) => Node::And(self.boxed(a, slots), self.boxed(b, slots)),
            Node::Or(a, b) => Node::Or(self.boxed(a, slots), self.boxed(b, slots)),
            Node::F1(f, degrees, a) => Node::F1(*f, *degrees, self.boxed(a, slots)),
            Node::F2(f, a, b) => Node::F2(*f, self.boxed(a, slots), self.boxed(b, slots)),
            Node::Let(bindings, body) => {
                let mut out = Vec::with_capacity(bindings.len());
                for (slot, value) in bindings {
                    out.push((*slot, self.node(value, slots)));
                    // Later bindings and the body see this binding's range.
                    slots[*slot] = match self.range(value, slots) {
                        Some((range, _)) => range,
                        None => ALL,
                    };
                }
                Node::Let(out, self.boxed(body, slots))
            }
            Node::MinMax(max, args) => {
                let args = self.many(args, slots);
                let ranges: Option<Vec<(Bound, bool)>> =
                    args.iter().map(|a| self.range(a, slots)).collect();
                let Some(ranges) = ranges.filter(|r| r.iter().all(|(b, ok)| *ok && !b.is_empty()))
                else {
                    return Node::MinMax(*max, args);
                };
                // A max argument is dominated when its top is below another's bottom
                // (a min argument when its bottom is above another's top).
                let keep: Vec<bool> = if *max {
                    let floor = ranges.iter().map(|(b, _)| b.lo).fold(f64::NEG_INFINITY, f64::max);
                    ranges.iter().map(|(b, _)| b.hi >= floor).collect()
                } else {
                    let ceiling = ranges.iter().map(|(b, _)| b.hi).fold(f64::INFINITY, f64::min);
                    ranges.iter().map(|(b, _)| b.lo <= ceiling).collect()
                };
                self.decided += keep.iter().filter(|k| !**k).count();
                let mut kept: Vec<Node> = args
                    .into_iter()
                    .zip(keep)
                    .filter_map(|(a, k)| k.then_some(a))
                    .collect();
                if kept.len() == 1 {
                    kept.pop().unwrap()
                } else {
                    Node::MinMax(*max, kept)
                }
            }
            Node::Piece(branches) => {
                let mut kept: Vec<(Option<Node>, Node)> = Vec::new();
                for (index, (condition, value)) in branches.iter().enumerate() {
                    let condition = condition.as_ref().map(|c| self.node(c, slots));
                    let verdict = match &condition {
                        None => Some((true, true)),
                        Some(c) => self
                            .range(c, slots)
                            .filter(|(b, ok)| *ok && !b.is_empty())
                            .map(|(b, _)| (b.lo == 1.0, b.hi == 0.0)),
                    };
                    match verdict {
                        // Never taken in the box: the branch cannot matter.
                        Some((_, true)) if condition.is_some() => {
                            self.decided += 1;
                        }
                        // Always taken: later branches are unreachable.
                        Some((true, _)) => {
                            let value = self.node(value, slots);
                            self.decided += branches.len() - index - 1;
                            kept.push((None, value));
                            break;
                        }
                        _ => {
                            let value = self.node(value, slots);
                            kept.push((condition, value));
                        }
                    }
                }
                if kept.len() == 1 && kept[0].0.is_none() {
                    kept.pop().unwrap().1
                } else {
                    Node::Piece(kept)
                }
            }
            other => other.clone(),
        }
    }
}

fn open_choices(node: &Node) -> usize {
    match node {
        Node::MinMax(_, args) => 1 + args.iter().map(open_choices).sum::<usize>(),
        Node::Piece(branches) => {
            1 + branches
                .iter()
                .map(|(c, v)| c.as_ref().map_or(0, open_choices) + open_choices(v))
                .sum::<usize>()
        }
        Node::Neg(a) | Node::F1(_, _, a) | Node::Lookup(_, _, a) => open_choices(a),
        Node::Bin(_, a, b) | Node::Cmp(_, a, b) | Node::And(a, b) | Node::Or(a, b) | Node::F2(_, a, b) => {
            open_choices(a) + open_choices(b)
        }
        Node::Chain(args, _) => args.iter().map(open_choices).sum(),
        Node::Let(bindings, body) => {
            bindings.iter().map(|(_, v)| open_choices(v)).sum::<usize>() + open_choices(body)
        }
        _ => 0,
    }
}

impl FastProgram {
    pub fn bound(&self, inputs: &[(f64, f64)]) -> Option<Bound> {
        self.contour_bound(inputs).map(|(range, _)| range)
    }

    /// Range enclosure and largest trigonometric argument variation, in radians.
    /// Corner signs alone cannot detect multiple oscillations inside a cell.
    pub fn contour_bound(&self, inputs: &[(f64, f64)]) -> Option<(Bound, f64)> {
        if inputs.len() != self.inputs {
            return None;
        }
        // Contours query bounds for every cell. Keep ordinary expressions on
        // the stack, just as scalar evaluation does, with an unbounded-slot fallback.
        let mut buffer = [EMPTY; 16];
        let mut heap;
        let slots = if self.slots <= buffer.len() {
            &mut buffer[..self.slots]
        } else {
            heap = vec![EMPTY; self.slots];
            &mut heap[..]
        };
        for (slot, &(lo, hi)) in slots.iter_mut().zip(inputs) {
            *slot = Bound::new(lo, hi);
        }
        let mut track = Track::new();
        bound(&self.root, slots, &mut track).map(|range| (range.widen(), track.phase))
    }

    /// Whether float32 evaluation (the GPU shader path) tracks this program over the box: no node's bound has
    /// a finite magnitude above 1e38.
    pub fn shader_safe(&self, inputs: &[(f64, f64)]) -> bool {
        if inputs.len() != self.inputs || !inputs.iter().all(|(l, h)| l.is_finite() && h.is_finite()) {
            return false;
        }
        let mut slots = vec![EMPTY; self.slots];
        for (slot, &(lo, hi)) in slots.iter_mut().zip(inputs) {
            *slot = Bound::new(lo, hi);
        }
        let mut track = Track::new();
        track.loops = true;
        bound(&self.root, &mut slots, &mut track).is_some() && track.f32_safe
    }

    /// The natural enclosure of `contour_bound` plus whether the expression is
    /// provably defined everywhere in the box (see `BoundInfo::defined`).
    pub fn contour_bound_info(&self, inputs: &[(f64, f64)]) -> Option<BoundInfo> {
        if inputs.len() != self.inputs {
            return None;
        }
        let mut slots = vec![EMPTY; self.slots];
        for (slot, &(lo, hi)) in slots.iter_mut().zip(inputs) {
            *slot = Bound::new(lo, hi);
        }
        let mut track = Track::new();
        let range = bound(&self.root, &mut slots, &mut track)?;
        Some(BoundInfo {
            range: range.widen(),
            phase: track.phase,
            // An input box that is not finite proves nothing.
            defined: track.defined && inputs.iter().all(|(l, h)| l.is_finite() && h.is_finite()),
        })
    }

    /// `contour_bound_info`, tightened by a first-order (mean value) form `f(c) + grad f(box) .
    pub fn contour_bound_tight(&self, inputs: &[(f64, f64)]) -> Option<BoundInfo> {
        let mut info = self.contour_bound_info(inputs)?;
        if info.range.is_empty() {
            return Some(info);
        }
        if let Some(tight) = MeanValue::new(self, inputs).and_then(|mut mv| mv.tight(&self.root)) {
            let range = Bound::new(info.range.lo.max(tight.lo), info.range.hi.min(tight.hi));
            // Both enclosures hold wherever the value exists, so an empty overlap
            // can only be rounding: trust the natural form then.
            if !range.is_empty() {
                info.range = range;
            }
        }
        Some(info)
    }

    /// Keeter-style cell-local simplification: drops `min`/`max` arguments that cannot win and piecewise
    /// branches that cannot be taken anywhere in the box.
    pub fn simplify_over(&self, inputs: &[(f64, f64)]) -> Option<Simplified> {
        if inputs.len() != self.inputs {
            return None;
        }
        let mut slots = vec![EMPTY; self.slots];
        for (slot, &(lo, hi)) in slots.iter_mut().zip(inputs) {
            *slot = Bound::new(lo, hi);
        }
        self.range_ok(&mut slots)?;
        let mut simplifier = Simplifier { decided: 0 };
        let root = simplifier.node(&self.root, &mut slots);
        let open = open_choices(&root);
        Some(Simplified {
            program: FastProgram::from_root(root, self.slots, self.inputs, self.is_bool),
            decided: simplifier.decided,
            open_choices: open,
        })
    }

    fn range_ok(&self, slots: &mut [Bound]) -> Option<()> {
        let mut copy = slots.to_vec();
        bound(&self.root, &mut copy, &mut Track::new()).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::expression::{Context, compile};

    const EXPRESSIONS: &[&str] = &[
        "x",
        "x^2+y^2-1",
        "x y",
        "x/y",
        "1/(x-0.3)",
        "sin(x)",
        "cos(3x)-y",
        "tan(x)",
        "sqrt(x)",
        "ln(x)",
        "exp(x)-y",
        "x^3-y",
        "x^(1/3)",
        "(-x)^(2/3)",
        "2^x",
        "x^y",
        "abs(x)-y",
        "floor(x)",
        "round(x)",
        "max(x,y)",
        "min(x,y,0)",
        "{x>0:x,-x}",
        "{x>0:y}",
        "sinh(x)",
        "cosh(x)",
        "tanh(x)",
        "asin(x)",
        "acos(x)",
        "atan(x)",
        "acosh(x)",
        "atanh(x)",
        "cbrt(x)",
        "nthroot(x,3)",
        "nthroot(x,-3)",
        "sign(x)",
        "trunc(x)",
        "x^-2",
        "csc(x)",
        "sec(x)",
        "cot(x)",
        "mod(x,2)",
        "mod(2x,2)",
        "mod(x,-3)",
        "mod(-x,0.7)",
        "floor(mod(2x,2))",
        "mod(x,y)",
        "mod(x+y,0.7)-mod(y,3)",
        "x%3",
        "sum(sin(n*x)/n,n,1,20)",
        "prod(1+x/n,n,1,6)",
        "sum(n*x*y,n,2,9,3)",
        "total([1...10]*x)-y",
        "mean(sin(x*[1...30]))+y",
        "f(x)+y",
        "sech(x)",
        "coth(x)",
        "sin(x)^2+cos(y)^2-1",
        "x<y",
        "x<=y",
        "x>y",
        "x>=y",
        "x=y",
        "x!=y",
        "0<x<1",
        "x>0 and y>0",
        "x>0 or y>0",
        "{0.1<x<0.2:x}",
        "if(x>0,sqrt(x),sqrt(-x))",
        "if(x<0,1,sqrt(x))",
        "erf(3x)-y",
        "erfc(x y)",
    ];

    #[test]
    fn a_child_without_a_value_never_panics_an_enclosure() {
        let mut context = Context::default();
        let values = [1.0, 2.0, 3.0].map(crate::expression::Value::Number).to_vec();
        context.variables.insert("L".into(), crate::expression::Value::List(values));
        for source in [
            "L[sqrt(x)]",
            "-L[sqrt(x)]+1",
            "sin(L[ln(x)])",
            "L[sqrt(x)]^L[sqrt(x)]",
            "mod(L[sqrt(x)],2)",
            "max(L[sqrt(x)],1)",
            "L[sqrt(x)]<1",
            "0<L[sqrt(x)]<1",
            "L[sqrt(x)]>0 and x<0",
            "{L[sqrt(x)]>0:1,L[sqrt(x)]}",
            "sum(L[sqrt(x)]*n,n,1,3)",
            "sum(n,n,1,L[sqrt(x)])",
            "L[L[sqrt(x)]]",
        ] {
            let program = FastProgram::compile(&compile(source).unwrap(), &["x"], &[], &context)
                .unwrap_or_else(|| panic!("{source} should lower"));
            for boxed in [[(-4.0, -1.0)], [(-1.0, 4.0)]] {
                program.contour_bound_tight(&boxed);
                program.simplify_over(&boxed);
                program.shader_safe(&boxed);
            }
        }
    }

    #[test]
    fn bounds_keep_the_heap_fallback_for_large_slot_counts() {
        let mut context = Context::default();
        let parameters: Vec<_> = (0..20).map(|i| format!("p_{i}")).collect();
        context.functions.insert(
            "wide".into(),
            crate::expression::FunctionDef {
                body: parameters.join("+"),
                parameters,
            },
        );
        let args = std::iter::once("x".to_string())
            .chain((2..=20).map(|n| n.to_string()))
            .collect::<Vec<_>>()
            .join(",");
        let expression = compile(&format!("wide({args})")).unwrap();
        let program = FastProgram::compile(&expression, &["x"], &[], &context).unwrap();
        assert!(program.slots > 16);
        let result = program.bound(&[(0.0, 1.0)]).unwrap();
        assert!(result.lo <= 209.0 && result.hi >= 210.0);
        assert_eq!(program.eval(&[0.5]), Some(209.5));
    }

    #[test]
    fn bounds_enclose_samples() {
        let mut context = Context::default();
        context.functions.insert(
            "f".into(),
            crate::expression::FunctionDef {
                parameters: vec!["t".into()],
                body: "t^2-2t".into(),
            },
        );
        let boxes = [
            ((-2.0, 2.0), (-2.0, 2.0)),
            ((0.1, 0.4), (-0.3, 0.2)),
            ((-7.0, -6.0), (3.0, 3.5)),
            ((1.4, 1.7), (0.0, 0.0)),
            ((-0.01, 0.01), (0.99, 1.01)),
            ((2.0, 9.0), (-9.0, -2.0)),
        ];
        for source in EXPRESSIONS {
            let ast = compile(source).unwrap();
            let program = FastProgram::compile(&ast, &["x", "y"], &[], &context)
                .unwrap_or_else(|| panic!("{source} should lower"));
            for &(xs, ys) in &boxes {
                let Some(b) = program.bound(&[xs, ys]) else {
                    continue;
                };
                for i in 0..=40 {
                    for j in 0..=40 {
                        let x = xs.0 + (xs.1 - xs.0) * i as f64 / 40.0;
                        let y = ys.0 + (ys.1 - ys.0) * j as f64 / 40.0;
                        if let Some(v) = program.eval(&[x, y]) {
                            assert!(
                                b.lo <= v && v <= b.hi,
                                "{source} at ({x},{y}) = {v} outside {b:?} on {xs:?}×{ys:?}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn bounds_are_tight_enough_to_cull() {
        let program = FastProgram::compile(
            &compile("x^2+y^2-1").unwrap(),
            &["x", "y"],
            &[],
            &Context::default(),
        )
        .unwrap();
        assert!(
            !program
                .bound(&[(2.0, 3.0), (2.0, 3.0)])
                .unwrap()
                .may_be_zero()
        );
        assert!(
            program
                .bound(&[(0.5, 1.5), (-0.1, 0.1)])
                .unwrap()
                .may_be_zero()
        );
        let sqrt = FastProgram::compile(
            &compile("sqrt(x)").unwrap(),
            &["x"],
            &[],
            &Context::default(),
        )
        .unwrap();
        assert!(sqrt.bound(&[(-3.0, -1.0)]).unwrap().is_empty());
        // Between wraps, mod is its dividend shifted, so a step built from it is flat.
        let program = |source: &str| {
            FastProgram::compile(&compile(source).unwrap(), &["x"], &[], &Context::default())
                .unwrap()
        };
        let b = program("mod(x,2)").bound(&[(5.1, 5.3)]).unwrap();
        assert!(
            b.lo <= 1.1 && b.hi >= 1.3 && b.lo > 1.09 && b.hi < 1.31,
            "{b:?}"
        );
        let b = program("mod(x,-3)").bound(&[(1.0, 2.0)]).unwrap();
        assert!(
            b.lo <= -2.0 && b.hi >= -1.0 && b.lo > -2.01 && b.hi < -0.99,
            "{b:?}"
        );
        let b = program("floor(mod(2x,2))").bound(&[(0.6, 0.9)]).unwrap();
        assert!(
            (b.lo - 1.0).abs() < 1e-12 && (b.hi - 1.0).abs() < 1e-12,
            "{b:?}"
        );
    }

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            self.0 >> 33
        }
        fn below(&mut self, n: u64) -> u64 {
            self.next() % n
        }
        fn unit(&mut self) -> f64 {
            self.next() as f64 / (1u64 << 31) as f64
        }
    }

    fn random_number(rng: &mut Rng, depth: u32) -> String {
        if depth == 0 || rng.below(5) == 0 {
            return match rng.below(6) {
                0 | 1 => "x".into(),
                2 | 3 => "y".into(),
                4 => format!("{}", rng.below(7) as f64 - 3.0),
                _ => format!("{:.2}", rng.unit() * 4.0 - 2.0),
            };
        }
        let a = random_number(rng, depth - 1);
        let b = random_number(rng, depth - 1);
        match rng.below(22) {
            0 => format!("({a})+({b})"),
            1 => format!("({a})-({b})"),
            2 | 3 => format!("({a})*({b})"),
            4 => format!("({a})/({b})"),
            5 => format!("({a})^{}", rng.below(5) as i64 - 1),
            6 => format!("({a})^0.5"),
            7 => format!("sin({a})"),
            8 => format!("cos({a})"),
            9 => format!("exp({a})"),
            10 => format!("ln({a})"),
            11 => format!("sqrt({a})"),
            12 => format!("abs({a})"),
            13 => format!("atan({a})"),
            14 => format!("tanh({a})"),
            15 => format!("max({a},{b})"),
            16 => format!("min({a},{b})"),
            17 => format!("{{({a})>({b}):{a},{b}}}"),
            18 => format!("{{({a})>0:{b}}}"),
            19 => format!("floor({a})"),
            20 => format!("tan({a})"),
            _ => format!("asin({a})"),
        }
    }

    fn random_source(rng: &mut Rng) -> String {
        let depth = 1 + rng.below(4) as u32;
        let a = random_number(rng, depth);
        let b = random_number(rng, depth);
        match rng.below(6) {
            0 => format!("({a})<({b})"),
            1 => format!("({a})>=({b})"),
            2 => format!("({a})<({b}) and ({b})<1"),
            3 => format!("({a})<({b}) or x>y"),
            _ => a,
        }
    }

    /// Random trees on random boxes: every defined sample lies in the tightened bound, the tightened bound is
    /// inside the natural one.
    #[test]
    fn tightened_bounds_are_sound_and_never_wider() {
        let context = Context::default();
        let mut rng = Rng(0x5eed);
        let (mut compiled, mut tightened, mut proven, mut decided) = (0, 0, 0, 0);
        for _ in 0..1500 {
            let source = random_source(&mut rng);
            let Ok(ast) = compile(&source) else { continue };
            let Some(program) = FastProgram::compile(&ast, &["x", "y"], &[], &context) else {
                continue;
            };
            compiled += 1;
            for _ in 0..6 {
                let width = [0.01, 0.1, 0.5, 2.0][rng.below(4) as usize];
                let (x0, y0) = (rng.unit() * 6.0 - 3.0, rng.unit() * 6.0 - 3.0);
                let boxed = [(x0, x0 + width * rng.unit()), (y0, y0 + width * rng.unit())];
                let (Some(old), Some(new)) = (
                    program.contour_bound_info(&boxed),
                    program.contour_bound_tight(&boxed),
                ) else {
                    continue;
                };
                assert_eq!(old.defined, new.defined, "{source}");
                if new.range.is_empty() {
                    assert!(old.range.is_empty(), "{source}");
                } else {
                    assert!(
                        new.range.lo >= old.range.lo && new.range.hi <= old.range.hi,
                        "{source}: {:?} not inside {:?}",
                        new.range,
                        old.range
                    );
                }
                if new.range.lo > old.range.lo || new.range.hi < old.range.hi {
                    tightened += 1;
                }
                let simple = program.simplify_over(&boxed);
                proven += usize::from(new.defined);
                decided += usize::from(simple.as_ref().is_some_and(|s| s.decided > 0));
                for i in 0..=6 {
                    for j in 0..=6 {
                        let x = boxed[0].0 + (boxed[0].1 - boxed[0].0) * i as f64 / 6.0;
                        let y = boxed[1].0 + (boxed[1].1 - boxed[1].0) * j as f64 / 6.0;
                        let value = program.eval(&[x, y]);
                        if new.defined {
                            assert!(value.is_some(), "{source} undefined at ({x},{y}) in {boxed:?}");
                        }
                        if let Some(v) = value {
                            assert!(
                                new.range.lo <= v && v <= new.range.hi,
                                "{source} at ({x},{y}) = {v} outside {:?} on {boxed:?}",
                                new.range
                            );
                        }
                        if let Some(simple) = &simple {
                            assert_eq!(
                                simple.program.eval(&[x, y]),
                                value,
                                "{source} simplified differs at ({x},{y}) in {boxed:?}"
                            );
                        }
                    }
                }
            }
        }
        // The property must actually have been exercised.
        assert!(compiled > 300 && tightened > 100 && proven > 100 && decided > 20,
            "{compiled} {tightened} {proven} {decided}");
    }

    #[test]
    fn the_mean_value_form_removes_dependency_overestimation() {
        let program = |source: &str| {
            FastProgram::compile(&compile(source).unwrap(), &["x"], &[], &Context::default())
                .unwrap()
        };
        let boxed = [(0.4, 0.5)];
        for source in ["x*(1-x)", "x^2-x", "x*(1-x)*(x+1)", "sin(x)*cos(x)"] {
            let p = program(source);
            let old = p.contour_bound_info(&boxed).unwrap().range;
            let new = p.contour_bound_tight(&boxed).unwrap().range;
            assert!(
                new.hi - new.lo < 0.75 * (old.hi - old.lo),
                "{source}: {new:?} vs {old:?}"
            );
        }
        // An inequality's cell is decided through the difference of its sides.
        let p = program("x*(1-x)<0.2475");
        let natural = p.contour_bound_info(&[(0.4, 0.5)]).unwrap().range;
        let tight = p.contour_bound_tight(&[(0.4, 0.5)]).unwrap().range;
        assert!(natural.lo <= 0.0 && natural.hi >= 1.0 && tight.lo <= 0.0 && tight.hi >= 1.0);
        let p = program("x*(1-x)<0.3");
        let tight = p.contour_bound_tight(&[(0.4, 0.5)]).unwrap();
        assert!(tight.defined && tight.range.lo == 1.0 && tight.range.hi == 1.0, "{tight:?}");
    }

    #[test]
    fn defined_is_false_where_a_pole_or_domain_edge_is_possible() {
        let program = |source: &str| {
            FastProgram::compile(&compile(source).unwrap(), &["x"], &[], &Context::default())
                .unwrap()
        };
        let defined = |source: &str, lo, hi| {
            program(source).contour_bound_info(&[(lo, hi)]).unwrap().defined
        };
        assert!(defined("x^2+1", -3.0, 3.0));
        assert!(defined("1/x", 1.0, 2.0));
        assert!(!defined("1/x", -1.0, 2.0));
        assert!(!defined("sqrt(x)", -1.0, 2.0));
        assert!(defined("sqrt(x)", 0.5, 2.0));
        assert!(!defined("ln(x)", 0.0, 2.0));
        assert!(!defined("tan(x)", 1.0, 2.0));
        assert!(defined("tan(x)", -1.0, 1.0));
        assert!(!defined("{x>0:x}", -1.0, 1.0));
        assert!(defined("{x>0:x}", 0.5, 1.0));
        assert!(!defined("x", f64::NEG_INFINITY, 1.0));
    }

    #[test]
    fn simplification_decides_min_max_and_piecewise_choices() {
        let program = |source: &str| {
            FastProgram::compile(&compile(source).unwrap(), &["x", "y"], &[], &Context::default())
                .unwrap()
        };
        let boxed = [(1.0, 2.0), (-1.0, 0.0)];
        let s = program("max(x,y)+min(x^2,y-5)").simplify_over(&boxed).unwrap();
        assert_eq!((s.decided, s.open_choices), (2, 0), "{s:?}");
        let s = program("{y>0:x,x>1.5:y,x}").simplify_over(&boxed).unwrap();
        assert_eq!(s.decided, 1);
        assert_eq!(s.open_choices, 1);
        // Straddling the choice decides nothing.
        let s = program("max(x,y)").simplify_over(&[(-1.0, 1.0), (-1.0, 1.0)]).unwrap();
        assert_eq!((s.decided, s.open_choices), (0, 1));
    }

    #[test]
    fn shader_safe_tracks_float32_range_and_remainder_exactness() {
        let program = |source: &str| {
            FastProgram::compile(&compile(source).unwrap(), &["x"], &[], &Context::default())
                .unwrap()
        };
        let safe = |source: &str, lo, hi| program(source).shader_safe(&[(lo, hi)]);
        assert!(safe("x^2+1", -100.0, 100.0));
        assert!(!safe("x^2", -1e20, 1e20));
        assert!(!safe("exp(x)", 0.0, 100.0));
        assert!(safe("exp(x)", 0.0, 50.0));
        // Poles are infinite in float32 too, so they do not make a program unsafe.
        assert!(safe("tan(x)", -10.0, 10.0));
        assert!(safe("x % 3", -1000.0, 1000.0));
        assert!(!safe("x % 3", -1e8, 1e8));
        assert!(!safe("mod(x, 3)", 0.0, 1e8));
        assert!(safe("mod(x, 1e-3)", 0.0, 1.0));
        assert!(!safe("mod(x, 1e-3)", 0.0, 1e4));
        // A divisor that may reach zero is not provably exact.
        assert!(!safe("mod(1, x)", -1.0, 1.0));
        assert!(!program("x").shader_safe(&[(0.0, f64::INFINITY)]));
    }
}
