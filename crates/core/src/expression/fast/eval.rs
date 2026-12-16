use super::{Bin, Cmp, F1, F2, Node};
use crate::expression::builtins::{real_coth, real_csch, real_sech, round_decimal};

/// A value, as in the interpreter: ±∞ are values, NaN is undefined.
#[inline]
fn finite(x: f64) -> Option<f64> {
    (!x.is_nan()).then_some(x)
}

#[inline]
fn truth(x: f64) -> bool {
    x != 0.0
}

fn compare(c: Cmp, a: f64, b: f64) -> bool {
    match c {
        Cmp::Eq => a == b,
        Cmp::Ne => a != b,
        Cmp::Lt => a < b,
        Cmp::Le => a <= b,
        Cmp::Gt => a > b,
        Cmp::Ge => a >= b,
    }
}

/// One pass of an `Iterate` body: the result, or the next values of its parameters.
enum Step {
    Value(Option<f64>),
    Next(Vec<f64>),
}

fn iterate_step(body: &Node, slots: &mut [f64]) -> Step {
    match body {
        Node::Piece(branches) => {
            for (condition, value) in branches {
                let taken = match condition {
                    // An undefined condition is false, as everywhere else.
                    Some(c) => eval(c, slots).is_some_and(truth),
                    None => true,
                };
                if taken {
                    return iterate_step(value, slots);
                }
            }
            Step::Value(None)
        }
        Node::Next(args) => Step::Next(args.iter().map(|a| eval(a, slots).unwrap_or(f64::NAN) + 0.0).collect()),
        Node::Let(bindings, inner) => {
            for (slot, value) in bindings {
                match eval(value, slots) {
                    Some(v) => slots[*slot] = v,
                    None => return Step::Value(None),
                }
            }
            iterate_step(inner, slots)
        }
        other => Step::Value(eval(other, slots)),
    }
}

pub(super) fn eval(node: &Node, slots: &mut [f64]) -> Option<f64> {
    match node {
        Node::Const(c) => Some(*c),
        Node::Slot(i) => Some(slots[*i]),
        Node::Lookup(values, _, index) => {
            // As in the general evaluator, an index rounds down.
            let i = eval(index, slots)?.floor();
            if !(1.0..=values.len() as f64).contains(&i) {
                return None;
            }
            finite(values[i as usize - 1])
        }
        Node::Dist(call, arg) => {
            let x = eval(arg, slots)?;
            finite(call.eval(x))
        }
        Node::Neg(x) => finite(-eval(x, slots)?),
        Node::Bin(op, a, b) => {
            let x = eval(a, slots)?;
            let y = eval(b, slots)?;
            match op {
                Bin::Add => finite(x + y),
                Bin::Sub => finite(x - y),
                Bin::Mul => finite(x * y),
                Bin::Div if y == 0.0 => None,
                Bin::Div => finite(x / y),
                Bin::Rem if y == 0.0 => None,
                Bin::Rem => finite(x % y),
                Bin::Pow => super::real_power(x, y).ok()?.as_number().ok(),
            }
        }
        Node::Cmp(c, a, b) => {
            let x = eval(a, slots)?;
            let y = eval(b, slots)?;
            Some(f64::from(u8::from(compare(*c, x, y))))
        }
        Node::Chain(operands, operators) => {
            let mut previous = eval(&operands[0], slots)?;
            for (c, operand) in operators.iter().zip(&operands[1..]) {
                let next = eval(operand, slots)?;
                if !compare(*c, previous, next) {
                    return Some(0.0);
                }
                previous = next;
            }
            Some(1.0)
        }
        Node::And(a, b) => {
            let Some(left) = eval(a, slots) else {
                // An undefined left side is overruled by a false right side.
                return match eval(b, slots) {
                    Some(right) if !truth(right) => Some(0.0),
                    _ => None,
                };
            };
            if !truth(left) {
                return Some(0.0);
            }
            Some(f64::from(u8::from(truth(eval(b, slots)?))))
        }
        Node::Or(a, b) => {
            let Some(left) = eval(a, slots) else {
                // An undefined left side is overruled by a true right side.
                return match eval(b, slots) {
                    Some(right) if truth(right) => Some(1.0),
                    _ => None,
                };
            };
            if truth(left) {
                return Some(1.0);
            }
            Some(f64::from(u8::from(truth(eval(b, slots)?))))
        }
        Node::Piece(branches) => {
            for (condition, value) in branches {
                let taken = match condition {
                    // An undefined condition is false, as the interpreter reads it.
                    Some(c) => eval(c, slots).is_some_and(truth),
                    None => true,
                };
                if taken {
                    return eval(value, slots);
                }
            }
            None
        }
        Node::MinMax(max, args) => {
            let mut best = if *max {
                f64::NEG_INFINITY
            } else {
                f64::INFINITY
            };
            for arg in args {
                let v = eval(arg, slots)?;
                best = if *max { best.max(v) } else { best.min(v) };
            }
            finite(best)
        }
        Node::Let(bindings, body) => {
            for (slot, value) in bindings {
                slots[*slot] = eval(value, slots)?;
            }
            eval(body, slots)
        }
        Node::Iterate {
            slots: params,
            init,
            body,
            limit,
        } => {
            // An undefined argument is carried, not fatal: the function may never use it (a base
            // case that returns before touching it), exactly as when the interpreter calls it.
            // `+ 0.0` turns -0.0 into 0.0 and changes nothing else: the interpreter binds the
            // arguments of a recursive call that way (`q(0,-0)` is atan2(0,+0), not atan2(0,-0)).
            let mut values: Vec<f64> = init
                .iter()
                .map(|n| eval(n, slots).unwrap_or(f64::NAN) + 0.0)
                .collect();
            for _ in 0..*limit {
                for (slot, value) in params.iter().zip(&values) {
                    slots[*slot] = *value;
                }
                match iterate_step(body, slots) {
                    Step::Value(value) => return value,
                    Step::Next(next) => values = next,
                }
            }
            None
        }
        // Only meaningful inside an `Iterate`, where `iterate_step` reads it.
        Node::Next(_) => None,
        Node::F2(f, a, b) => {
            let x = eval(a, slots)?;
            let y = eval(b, slots)?;
            match f {
                F2::Atan2 => finite(x.atan2(y)),
                F2::Atan2Degrees => finite(x.atan2(y).to_degrees()),
                F2::LogBase => {
                    if x <= 0.0 || y <= 0.0 || y == 1.0 {
                        None
                    } else {
                        finite(x.log(y))
                    }
                }
                F2::Mod => {
                    if y == 0.0 {
                        return None;
                    }
                    let r = x % y;
                    finite(if r != 0.0 && r.signum() != y.signum() {
                        r + y
                    } else {
                        r
                    })
                }
                F2::Pow => super::real_power(x, y).ok()?.as_number().ok(),
                F2::NthRoot => super::real_nth_root(x, y).ok()?.as_number().ok(),
                F2::Round => {
                    if y.fract() != 0.0 || y.abs() > 308.0 {
                        return None;
                    }
                    finite(round_decimal(x, y))
                }
            }
        }
        Node::F1(F1::IsDefined, _, a) => Some(if eval(a, slots).is_some() { 1.0 } else { 0.0 }),
        Node::F1(f, degrees, a) => finite(apply(*f, *degrees, eval(a, slots)?)),
        Node::Series {
            body,
            slot,
            lo,
            hi,
            step,
            product,
            list_divisor,
        } => {
            if let Some(divisor) = list_divisor {
                // `total`/`mean` of a list: every element, then the list function's sum.
                let start = eval(lo, slots)?.ceil();
                let end = eval(hi, slots)?.floor();
                let count = end - start + 1.0;
                if !(1.0..=crate::expression::limits::MAX_LIST_ITEMS as f64).contains(&count) {
                    return None;
                }
                let mut terms = Vec::with_capacity(count as usize);
                let mut x = start;
                for _ in 0..count as usize {
                    slots[*slot] = x;
                    terms.push(eval(body, slots)?);
                    x += 1.0;
                }
                if *product {
                    return finite(terms.iter().product());
                }
                return finite(crate::expression::builtins::sum_divided_by(
                    &terms, *divisor,
                ));
            }
            // Mirrors the interpreter's aggregate (expression/evaluation.rs) term for term.
            let start = eval(lo, slots)?.ceil();
            let end = eval(hi, slots)?.floor();
            let step = match step {
                Some(step) => eval(step, slots)?,
                None => 1.0,
            };
            if step == 0.0 || step.fract() != 0.0 {
                return None;
            }
            let (mut x, mut count) = (start, 0usize);
            let mut result = if *product { 1.0 } else { 0.0 };
            let mut correction = 0.0;
            while if step > 0.0 { x <= end } else { x >= end } {
                if count >= crate::expression::limits::MAX_LIST_ITEMS {
                    return None;
                }
                slots[*slot] = x;
                let value = eval(body, slots)?;
                if *product {
                    result *= value;
                } else {
                    let adjusted = value - correction;
                    let next = result + adjusted;
                    correction = (next - result) - adjusted;
                    result = next;
                }
                if !result.is_finite() {
                    return None;
                }
                x += step;
                count += 1;
            }
            finite(result)
        }
        Node::Integral {
            body,
            slot,
            lo,
            hi,
            max_evaluations,
        } => {
            use crate::integration::{
                Bound, IntegrationOptions, integrate_function_with_breakpoints,
            };
            let (lo, hi) = (eval(lo, slots)?, eval(hi, slots)?);
            let options = IntegrationOptions {
                max_evaluations: *max_evaluations,
                ..Default::default()
            };
            let cuts = super::super::integrals::feature_cuts(
                lo,
                hi,
                options.absolute_tolerance,
                |a, mid, b| {
                    let range = super::interval::bound_with_variable(body, slots, *slot, a, b)?;
                    let mut sample = |x| {
                        slots[*slot] = x;
                        eval(body, slots)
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
                },
            );
            let result = integrate_function_with_breakpoints(
                (Bound::Finite(lo), Bound::Finite(hi)),
                &cuts,
                options,
                |x| {
                    slots[*slot] = x;
                    eval(body, slots).ok_or_else(String::new)
                },
            )
            .ok()?;
            finite(result.value)
        }
    }
}

#[inline]
fn pole(denominator: f64, value: impl Fn(f64) -> f64) -> f64 {
    if denominator == 0.0 {
        f64::NAN
    } else {
        value(denominator)
    }
}

pub(super) fn apply(f: F1, degrees: bool, x: f64) -> f64 {
    let input = |x: f64| if degrees { x.to_radians() } else { x };
    let output = |r: f64| if degrees { r.to_degrees() } else { r };
    match f {
        F1::Sin => input(x).sin(),
        F1::Cos => input(x).cos(),
        F1::Tan => input(x).tan(),
        // At a pole the one-sided limits are +∞ and −∞: no value.
        F1::Csc => pole(input(x).sin(), |s| 1.0 / s),
        F1::Sec => pole(input(x).cos(), |c| 1.0 / c),
        F1::Cot => pole(input(x).sin(), |s| input(x).cos() / s),
        F1::Asin => output(x.asin()),
        F1::Acos => output(x.acos()),
        F1::Atan => output(x.atan()),
        F1::Acsc => output((1.0 / x).asin()),
        F1::Asec => output((1.0 / x).acos()),
        F1::Acot => output(1.0f64.atan2(x)),
        F1::Sinh => x.sinh(),
        F1::Cosh => x.cosh(),
        F1::Tanh => x.tanh(),
        F1::Asinh => x.asinh(),
        F1::Acosh => x.acosh(),
        F1::Atanh => crate::special::atanh(x),
        F1::Csch => pole(x, real_csch),
        F1::Sech => real_sech(x),
        F1::Coth => pole(x, real_coth),
        F1::Sqrt => x.sqrt(),
        F1::Cbrt => x.cbrt(),
        F1::IsDefined => f64::from(!x.is_nan()),
        F1::Sign => {
            if x == 0.0 {
                0.0
            } else {
                x.signum()
            }
        }
        F1::Abs => x.abs(),
        F1::Floor => x.floor(),
        F1::Ceil => x.ceil(),
        F1::Round => x.round(),
        F1::Trunc => x.trunc(),
        F1::Exp => x.exp(),
        F1::Ln => x.ln(),
        F1::Log10 => x.log10(),
        F1::Log2 => x.log2(),
        // The interpreter's own implementations, so both evaluators agree bit for bit.
        F1::Erf => crate::special::erf(x),
        F1::Erfc => crate::special::erfc(x),
    }
}
