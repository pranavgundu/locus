//! Numerical forms the expression language offers beyond arithmetic. Like `integral`, each takes
//! an expression and the name of its variable, evaluates it at points of its own choosing, and
//! gives a number (or, for `odepath`, a list of points):
//!
//! * `nsolve(f, x, a, b)` the smallest root of `f` in `[a, b]`; `nsolve(f, x, guess)` Newton's
//!   method from a guess.
//! * `minimize(f, x, a, b)` and `maximize(f, x, a, b)` the place in `[a, b]` where `f` is least
//!   or greatest.
//! * `limit(f, x, a)` the two-sided limit as `x` approaches `a` (a number or `∞`); `limit(f, x, a, 1)`
//!   from the right and `limit(f, x, a, -1)` from the left.
//! * `iterate(F, x0, n)` apply the function `F` to `x0`, `n` times; works on points too.
//! * `odesolve(F, x0, y0, x1)` the value at `x1` of the solution of `y' = F(x, y)`, `y(x0) = y0`;
//!   `odepath(F, x0, y0, x1, n)` that solution as `n` points.
//!
//! A user function with the same name always wins (see `is_form`), so existing graphs that define
//! one of these names keep working. Everything here is deterministic and bounded: a fixed number of
//! evaluations, charged to the same budget as any other expression.
use super::{Context, EvaluationState, Expr, Value, differentiation, eval};
use crate::ode::{Equation, OdeRequest, solve};
use std::collections::HashMap;

/// Evaluations a single form may spend (the evaluation budget bounds the rest).
const MAX_EVALUATIONS: usize = 20_000;
/// Grid points `nsolve` and `minimize` scan before refining.
const SCAN_POINTS: usize = 512;
/// Passes `iterate` may take.
const MAX_ITERATIONS: f64 = 100_000.0;
/// Points `odepath` may return.
const MAX_PATH_POINTS: f64 = 2_000.0;

/// Whether `name(…)` with `argc` arguments is one of these forms.
pub(super) fn is_form(name: &str, argc: usize) -> bool {
    matches!(
        (name, argc),
        ("nsolve", 3 | 4)
            | ("minimize" | "maximize", 4)
            | ("limit", 3 | 4)
            | ("iterate", 3)
            | ("odesolve", 4)
            | ("odepath", 5)
    )
}

pub(super) fn eval_form(
    name: &str,
    args: &[Expr],
    context: &Context,
    depth: usize,
    state: &mut EvaluationState,
) -> Result<Value, String> {
    match name {
        "iterate" => iterate(args, context, depth, state),
        "odesolve" | "odepath" => ode(name, args, context, depth, state),
        _ => {
            let variable = match &args[1] {
                Expr::Var(v) => v.clone(),
                _ => return Err(format!("{name}'s second argument must be a variable name")),
            };
            let number = |e: &Expr, state: &mut EvaluationState| -> Result<f64, String> {
                match eval(e, context, depth + 1, state)? {
                    Value::Number(n) if !n.is_nan() => Ok(n),
                    _ => Err(format!("{name} needs numbers for its bounds")),
                }
            };
            let mut probe = Probe::new(&args[0], &variable, context, depth);
            match name {
                "nsolve" if args.len() == 3 => {
                    let guess = number(&args[2], state)?;
                    let derivative = differentiation::differentiate(&args[0], &variable, context, 1)?;
                    let mut slope = Probe::new(&derivative, &variable, context, depth);
                    Ok(newton(&mut probe, &mut slope, guess, state)?.map_or(Value::Undefined, Value::Number))
                }
                "nsolve" => {
                    let (a, b) = (number(&args[2], state)?, number(&args[3], state)?);
                    Ok(first_root(&mut probe, a, b, state)?.map_or(Value::Undefined, Value::Number))
                }
                "minimize" | "maximize" => {
                    let (a, b) = (number(&args[2], state)?, number(&args[3], state)?);
                    let sign = if name == "maximize" { -1.0 } else { 1.0 };
                    Ok(extremum(&mut probe, a, b, sign, state)?.map_or(Value::Undefined, Value::Number))
                }
                _ => {
                    let point = number(&args[2], state)?;
                    // 1 from the right, -1 from the left, absent (0) from both.
                    let side = match args.get(3) {
                        Some(e) => match number(e, state)? {
                            s if s > 0.0 => 1.0,
                            s if s < 0.0 => -1.0,
                            _ => 0.0,
                        },
                        None => 0.0,
                    };
                    Ok(limit(&mut probe, point, side, state)?.map_or(Value::Undefined, Value::Number))
                }
            }
        }
    }
}

/// An expression evaluated at values of one variable, on a context cloned once.
struct Probe<'a> {
    expression: &'a Expr,
    variable: &'a str,
    local: Context,
    depth: usize,
    evaluations: usize,
}

impl<'a> Probe<'a> {
    fn new(expression: &'a Expr, variable: &'a str, context: &Context, depth: usize) -> Self {
        Self { expression, variable, local: context.clone(), depth, evaluations: 0 }
    }

    /// The value at `x`: `None` where it is undefined, an error only when the budget is spent.
    fn at(&mut self, x: f64, state: &mut EvaluationState) -> Result<Option<f64>, String> {
        self.evaluations += 1;
        if self.evaluations > MAX_EVALUATIONS {
            return Err("this needs too many evaluations".into());
        }
        let value = Value::Number(x);
        self.local.variables.insert(self.variable.to_string(), value.clone());
        state.explicit_local_scopes.push(HashMap::from([(self.variable.to_string(), value)]));
        let result = eval(self.expression, &self.local, self.depth + 1, state);
        state.explicit_local_scopes.pop();
        match result {
            Ok(Value::Number(v)) if !v.is_nan() => Ok(Some(v)),
            Err(error) if state.remaining == 0 => Err(error),
            // Undefined here, or a domain error: the function has no value at this point.
            _ => Ok(None),
        }
    }
}

/// The smallest root in `[a, b]`: the first sign change along a fine grid, refined by bisection.
/// A sign change across a pole is not a root and is skipped; a root the function touches without
/// crossing is not found.
fn first_root(f: &mut Probe, a: f64, b: f64, state: &mut EvaluationState) -> Result<Option<f64>, String> {
    let (a, b) = if a <= b { (a, b) } else { (b, a) };
    if !(a.is_finite() && b.is_finite()) {
        return Ok(None);
    }
    let mut previous: Option<(f64, f64)> = None;
    for i in 0..=SCAN_POINTS {
        let x = if i == SCAN_POINTS { b } else { a + (b - a) * i as f64 / SCAN_POINTS as f64 };
        let Some(v) = f.at(x, state)? else {
            previous = None;
            continue;
        };
        if v == 0.0 {
            return Ok(Some(x));
        }
        if let Some((px, pv)) = previous
            && pv.is_finite()
            && v.is_finite()
            && (pv < 0.0) != (v < 0.0)
            && let Some(root) = bisect(f, px, pv, x, v, state)?
        {
            return Ok(Some(root));
        }
        previous = Some((x, v));
    }
    Ok(None)
}

/// Halve `[lo, hi]`, where `f` changes sign, until it is as narrow as doubles allow; then check the
/// result is a root and not a pole (where the function is huge, not small).
fn bisect(f: &mut Probe, mut lo: f64, mut flo: f64, mut hi: f64, mut fhi: f64, state: &mut EvaluationState) -> Result<Option<f64>, String> {
    let scale = 1.0 + flo.abs() + fhi.abs();
    let low_negative = flo < 0.0;
    for _ in 0..200 {
        let mid = lo + (hi - lo) / 2.0;
        if mid <= lo || mid >= hi {
            break;
        }
        let Some(v) = f.at(mid, state)? else {
            return Ok(None);
        };
        if v == 0.0 {
            return Ok(Some(mid));
        }
        if (v < 0.0) == low_negative {
            (lo, flo) = (mid, v);
        } else {
            (hi, fhi) = (mid, v);
        }
    }
    // The end where the function is closer to zero.
    let (root, value) = if flo.abs() <= fhi.abs() { (lo, flo) } else { (hi, fhi) };
    Ok((value.abs() <= 1e-6 * scale).then_some(root))
}

/// Newton's method from `guess`, with the symbolic derivative: stops when the step is below
/// rounding, and gives up on a flat spot, a point where the function is undefined, or 100 steps.
fn newton(f: &mut Probe, slope: &mut Probe, guess: f64, state: &mut EvaluationState) -> Result<Option<f64>, String> {
    let mut x = guess;
    for _ in 0..100 {
        let (Some(v), Some(d)) = (f.at(x, state)?, slope.at(x, state)?) else {
            return Ok(None);
        };
        if v == 0.0 {
            return Ok(Some(x));
        }
        if d == 0.0 || !d.is_finite() {
            return Ok(None);
        }
        let next = x - v / d;
        if !next.is_finite() {
            return Ok(None);
        }
        if (next - x).abs() <= 4.0 * f64::EPSILON * next.abs().max(1.0) {
            let residual = f.at(next, state)?;
            return Ok(residual.filter(|r| r.abs() <= 1e-9 * (1.0 + next.abs())).map(|_| next));
        }
        x = next;
    }
    Ok(None)
}

/// Where `sign * f` is least over `[a, b]`: the best of a fine grid, then golden-section search
/// between its neighbours. A tie goes to the smaller `x`.
fn extremum(f: &mut Probe, a: f64, b: f64, sign: f64, state: &mut EvaluationState) -> Result<Option<f64>, String> {
    let (a, b) = if a <= b { (a, b) } else { (b, a) };
    if !(a.is_finite() && b.is_finite()) {
        return Ok(None);
    }
    let at = |i: usize| if i == SCAN_POINTS { b } else { a + (b - a) * i as f64 / SCAN_POINTS as f64 };
    let mut best: Option<(usize, f64)> = None;
    for i in 0..=SCAN_POINTS {
        if let Some(v) = f.at(at(i), state)?.map(|v| v * sign)
            && best.is_none_or(|(_, b)| v < b)
        {
            best = Some((i, v));
        }
    }
    let Some((index, mut value)) = best else {
        return Ok(None);
    };
    let (mut lo, mut hi) = (at(index.saturating_sub(1)), at((index + 1).min(SCAN_POINTS)));
    let mut at_best = at(index);
    let ratio = (5f64.sqrt() - 1.0) / 2.0;
    let (mut c, mut d) = (hi - ratio * (hi - lo), lo + ratio * (hi - lo));
    let (mut fc, mut fd) = (f.at(c, state)?.map(|v| v * sign), f.at(d, state)?.map(|v| v * sign));
    for _ in 0..120 {
        if hi - lo <= 1e-14 * lo.abs().max(hi.abs()).max(1.0) {
            break;
        }
        // An undefined probe counts as worse than any value.
        if fc.unwrap_or(f64::INFINITY) <= fd.unwrap_or(f64::INFINITY) {
            hi = d;
            (d, fd) = (c, fc);
            c = hi - ratio * (hi - lo);
            fc = f.at(c, state)?.map(|v| v * sign);
        } else {
            lo = c;
            (c, fc) = (d, fd);
            d = lo + ratio * (hi - lo);
            fd = f.at(d, state)?.map(|v| v * sign);
        }
    }
    for (x, v) in [(c, fc), (d, fd)] {
        if let Some(v) = v
            && v < value
        {
            (at_best, value) = (x, v);
        }
    }
    Ok(Some(at_best))
}

/// What the function approaches from one side.
enum Side {
    Finite(f64),
    Infinite(f64),
    Undefined,
}

/// The limit of `f` as `x` approaches `point`: from the right (`side` > 0), the left (< 0), or both
/// (0), where the two must agree. Sampled at geometrically closing distances and extrapolated
/// (Richardson), so it works where the function itself is undefined at the point.
fn limit(f: &mut Probe, point: f64, side: f64, state: &mut EvaluationState) -> Result<Option<f64>, String> {
    if point.is_nan() {
        return Ok(None);
    }
    let sides: &[f64] = if point.is_infinite() {
        &[point.signum()]
    } else if side > 0.0 {
        &[1.0]
    } else if side < 0.0 {
        &[-1.0]
    } else {
        &[-1.0, 1.0]
    };
    let mut seen = Vec::new();
    for s in sides {
        seen.push(one_sided(f, point, *s, state)?);
    }
    Ok(match seen.as_slice() {
        [Side::Finite(v)] => Some(*v),
        [Side::Infinite(s)] => Some(s * f64::INFINITY),
        [Side::Finite(a), Side::Finite(b)] if (a - b).abs() <= 1e-7 * a.abs().max(b.abs()).max(1.0) => Some((a + b) / 2.0),
        [Side::Infinite(a), Side::Infinite(b)] if a == b => Some(a * f64::INFINITY),
        // The one-sided limits disagree: no value is right.
        _ => None,
    })
}

fn one_sided(f: &mut Probe, point: f64, side: f64, state: &mut EvaluationState) -> Result<Side, String> {
    // Samples at distances 2^-k from the point (or at ±2^k for a limit at infinity); each step
    // halves the distance (or the reciprocal), which is what Richardson extrapolation assumes.
    let samples: Vec<Option<f64>> = if point.is_infinite() {
        (4..=40).map(|k| point.signum() * 2f64.powi(k)).map(|x| f.at(x, state)).collect::<Result<_, _>>()?
    } else {
        let scale = point.abs().max(1.0);
        (2..=40).map(|k| point + side * scale * 2f64.powi(-k)).map(|x| f.at(x, state)).collect::<Result<_, _>>()?
    };
    const WINDOW: usize = 6;
    let mut best: Option<(f64, f64)> = None;
    for start in 0..samples.len().saturating_sub(WINDOW - 1) {
        let window: Option<Vec<f64>> = samples[start..start + WINDOW].iter().map(|v| v.filter(|v| v.is_finite())).collect();
        let Some(window) = window else { continue };
        let (value, error) = richardson(&window);
        if best.is_none_or(|(_, e)| error < e) {
            best = Some((value, error));
        }
    }
    if let Some((value, error)) = best
        && error <= 1e-9 * value.abs().max(1.0)
    {
        return Ok(Side::Finite(value));
    }
    // Growing without bound: infinite, with the sign it grows in.
    let tail: Vec<f64> = samples.iter().rev().take(WINDOW).filter_map(|v| *v).collect();
    if tail.len() == WINDOW
        && tail.windows(2).all(|w| w[0].abs() >= w[1].abs() && w[0].signum() == w[1].signum())
        && tail[0].abs() > 1e8
    {
        return Ok(Side::Infinite(tail[0].signum()));
    }
    Ok(Side::Undefined)
}

/// Richardson extrapolation of a sequence taken at halving steps `h, h/2, h/4, …`: the estimate of
/// the limit at `h = 0` and how far the last two levels of the table disagree.
fn richardson(values: &[f64]) -> (f64, f64) {
    let mut table = values.to_vec();
    let mut previous_top = table[0];
    let mut power = 1.0;
    for _ in 1..values.len() {
        power *= 2.0;
        previous_top = table[0];
        table = table.windows(2).map(|w| (power * w[1] - w[0]) / (power - 1.0)).collect();
    }
    (table[0], (table[0] - previous_top).abs())
}

/// `iterate(F, x0, n)`.
fn iterate(args: &[Expr], context: &Context, depth: usize, state: &mut EvaluationState) -> Result<Value, String> {
    let Expr::Var(function) = &args[0] else {
        return Err("iterate's first argument must be the name of a function".into());
    };
    let Some(def) = context.functions.get(function) else {
        return Err(format!("'{function}' is not a function"));
    };
    if def.parameters.len() != 1 {
        return Err("iterate needs a function of one argument".into());
    }
    let mut value = eval(&args[1], context, depth + 1, state)?;
    let n = match eval(&args[2], context, depth + 1, state)? {
        Value::Number(n) if n >= 0.0 && n.fract() == 0.0 && n <= MAX_ITERATIONS => n as usize,
        _ => return Err(format!("iterate needs a whole number of steps from 0 to {MAX_ITERATIONS}")),
    };
    const ARGUMENT: &str = "__iterate_argument";
    let call = Expr::Call(function.clone(), vec![Expr::Var(ARGUMENT.into())]);
    let mut local = context.clone();
    for _ in 0..n {
        if matches!(value, Value::Undefined) {
            break;
        }
        local.variables.insert(ARGUMENT.into(), value);
        value = eval(&call, &local, depth + 1, state)?;
    }
    Ok(value)
}

/// `odesolve` and `odepath`.
fn ode(name: &str, args: &[Expr], context: &Context, depth: usize, state: &mut EvaluationState) -> Result<Value, String> {
    let Expr::Var(function) = &args[0] else {
        return Err(format!("{name}'s first argument must be the name of a function"));
    };
    if context.functions.get(function).is_none_or(|f| f.parameters.len() != 2) {
        return Err(format!("{name} needs a function of two arguments, F(x, y) = dy/dx"));
    }
    let mut numbers = Vec::new();
    for e in &args[1..] {
        match eval(e, context, depth + 1, state)? {
            Value::Number(n) if n.is_finite() => numbers.push(n),
            _ => return Err(format!("{name} needs finite numbers")),
        }
    }
    let (x0, y0, x1) = (numbers[0], numbers[1], numbers[2]);
    let step = |from: f64, y: f64, to: f64| -> Result<Option<f64>, String> {
        let solution = solve(&OdeRequest {
            equations: vec![Equation { variable: "ode_y".into(), derivative: format!("{function}(ode_t,ode_y)"), initial: y }],
            independent: "ode_t".into(),
            start: from,
            end: to,
            context: context.clone(),
            tolerance: 1e-10,
            max_step: None,
        })?;
        // A solution that stops early ran into a point where the equation is undefined.
        Ok(match (solution.stopped_at, solution.states.get("ode_y").and_then(|v| v.last())) {
            (None, Some(y)) => Some(*y),
            _ => None,
        })
    };
    if name == "odesolve" {
        return Ok(step(x0, y0, x1)?.map_or(Value::Undefined, Value::Number));
    }
    let n = match numbers.get(3) {
        Some(n) if *n >= 2.0 && n.fract() == 0.0 && *n <= MAX_PATH_POINTS => *n as usize,
        _ => return Err(format!("odepath needs a whole number of points from 2 to {MAX_PATH_POINTS}")),
    };
    let mut points = vec![Value::Point(x0, y0)];
    let (mut x, mut y) = (x0, y0);
    for i in 1..n {
        let next = x0 + (x1 - x0) * i as f64 / (n - 1) as f64;
        match step(x, y, next)? {
            Some(v) => (x, y) = (next, v),
            None => break,
        }
        points.push(Value::Point(x, y));
    }
    Ok(Value::List(points))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every form has to be in the reserved-name catalog, or `nsolve(…)` would read as a product of letters.
    #[test]
    fn every_form_is_a_reserved_name() {
        for (name, argc) in [("nsolve", 3), ("minimize", 4), ("maximize", 4), ("limit", 3), ("iterate", 3), ("odesolve", 4), ("odepath", 5)] {
            assert!(is_form(name, argc), "{name}");
            assert!(super::super::catalog::is_reserved_call(name), "{name} is not reserved");
        }
    }
}
