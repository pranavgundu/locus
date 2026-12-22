use crate::expression::{Context, FastProgram, Value, compile};
use serde::{Deserialize, Serialize};
use std::{cmp::Ordering, collections::BinaryHeap};

const MAX_DEPTH: usize = 56;
/// Panels this deep are about a millionth of their interval, or less.
const SINGULAR_DEPTH: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum Bound {
    Finite(f64),
    NegativeInfinity,
    PositiveInfinity,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct IntegrationOptions {
    pub absolute_tolerance: f64,
    pub relative_tolerance: f64,
    pub max_evaluations: usize,
}
impl Default for IntegrationOptions {
    fn default() -> Self {
        Self {
            absolute_tolerance: 1e-9,
            relative_tolerance: 1e-9,
            max_evaluations: 200_000,
        }
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IntegrationResult {
    pub value: f64,
    pub error_estimate: f64,
    pub evaluations: usize,
    pub converged: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AccumulationResult {
    pub values: Vec<f64>,
    pub error_estimate: f64,
    pub evaluations: usize,
}

pub fn accumulate(
    source: &str,
    variable: &str,
    start: Bound,
    points: &[f64],
    context: &Context,
    options: IntegrationOptions,
) -> Result<AccumulationResult, String> {
    let normalized = crate::expression::input_identifier(variable)?;
    let variable = normalized.as_str();
    let expression = compile(source)?;
    let fast =
        FastProgram::compile(&expression, &[variable], &[], context).filter(|p| !p.is_bool());
    let mut scratch = fast
        .as_ref()
        .map(|p| vec![0.0; p.scratch_len()])
        .unwrap_or_default();
    let mut local = fast.is_none().then(|| {
        let mut local = context.clone();
        local.variables.insert(variable.into(), Value::Number(0.0));
        local
    });
    accumulate_function(start, points, options, |x| {
        if let Some(program) = &fast {
            return program
                .eval_with_scratch(&[x], &mut scratch)
                .ok_or_else(|| "expected a number".into());
        }
        let local = local.as_mut().unwrap();
        *local.variables.get_mut(variable).unwrap() = Value::Number(x);
        expression.evaluate(local)?.as_number()
    })
}

pub fn accumulate_function<F>(
    start: Bound,
    points: &[f64],
    options: IntegrationOptions,
    mut f: F,
) -> Result<AccumulationResult, String>
where
    F: FnMut(f64) -> Result<f64, String>,
{
    validate_options(options)?;
    if points.len() > 100_000 || points.iter().any(|n| !n.is_finite()) {
        return Err("accumulation requires at most 100000 finite coordinates".into());
    }
    if matches!(start, Bound::Finite(value) if !value.is_finite()) {
        return Err("finite accumulation start must be finite".into());
    }
    let mut sorted: Vec<_> = points.iter().copied().enumerate().collect();
    sorted.sort_by(|a, b| a.1.total_cmp(&b.1));
    let (left, right) = match start {
        Bound::Finite(value) => {
            let split = sorted.partition_point(|(_, x)| *x < value);
            let mut left = sorted[..split].to_vec();
            left.reverse();
            (left, sorted[split..].to_vec())
        }
        Bound::NegativeInfinity => (vec![], sorted),
        Bound::PositiveInfinity => {
            sorted.reverse();
            (sorted, vec![])
        }
    };
    let mut values = vec![0.; points.len()];
    let mut evaluations = 0usize;
    let mut total_error = 0.;
    let tolerance = options.absolute_tolerance / points.len().max(1) as f64;
    for branch in [left, right] {
        let mut previous = start;
        let mut value = 0.;
        let mut correction = 0.;
        for (index, x) in branch {
            if previous == Bound::Finite(x) {
                values[index] = value;
                continue;
            }
            let remaining = options.max_evaluations.saturating_sub(evaluations);
            if remaining < 15 {
                return Err("accumulation evaluation budget exceeded".into());
            }
            let result = integrate_pieces(
                (previous, Bound::Finite(x)),
                &[],
                IntegrationOptions {
                    absolute_tolerance: tolerance,
                    max_evaluations: remaining,
                    ..options
                },
                false,
                &mut f,
            )?;
            evaluations += result.evaluations;
            total_error += result.error_estimate;
            let increment = result.value - correction;
            let next = value + increment;
            correction = (next - value) - increment;
            value = next;
            if !value.is_finite() || !total_error.is_finite() {
                return Err("accumulation result overflow".into());
            }
            values[index] = value;
            previous = Bound::Finite(x);
        }
    }
    Ok(AccumulationResult {
        values,
        error_estimate: total_error,
        evaluations,
    })
}

pub fn integrate(
    source: &str,
    variable: &str,
    bounds: (Bound, Bound),
    context: &Context,
    options: IntegrationOptions,
) -> Result<IntegrationResult, String> {
    integrate_with_breakpoints(source, variable, bounds, &[], context, options)
}
pub fn integrate_with_breakpoints(
    source: &str,
    variable: &str,
    bounds: (Bound, Bound),
    breakpoints: &[f64],
    context: &Context,
    options: IntegrationOptions,
) -> Result<IntegrationResult, String> {
    let normalized = crate::expression::input_identifier(variable)?;
    let variable = normalized.as_str();
    let expression = compile(source)?;
    let fast =
        FastProgram::compile(&expression, &[variable], &[], context).filter(|p| !p.is_bool());
    let mut discovered_breakpoints = breakpoints.to_vec();
    if discovered_breakpoints.len() < 256
        && let (Bound::Finite(a), Bound::Finite(b)) = bounds
    {
        let features = crate::expression::integral_feature_breakpoints_for_source(
            source,
            variable,
            a,
            b,
            context,
            options.absolute_tolerance,
        );
        discovered_breakpoints.extend(
            features
                .into_iter()
                .take(256 - discovered_breakpoints.len()),
        );
    }
    let mut scratch = fast
        .as_ref()
        .map(|p| vec![0.0; p.scratch_len()])
        .unwrap_or_default();
    let mut local = fast.is_none().then(|| {
        let mut local = context.clone();
        local.variables.insert(variable.into(), Value::Number(0.0));
        local
    });
    integrate_function_with_breakpoints(bounds, &discovered_breakpoints, options, |x| {
        if let Some(program) = &fast {
            return program
                .eval_with_scratch(&[x], &mut scratch)
                .ok_or_else(|| "integrand is undefined".into());
        }
        let local = local.as_mut().unwrap();
        *local.variables.get_mut(variable).unwrap() = Value::Number(x);
        match expression.evaluate(local)? {
            Value::Number(v) if v.is_finite() => Ok(v),
            Value::Undefined => Err("integrand is undefined".into()),
            _ => Err("integrand must return a finite real number".into()),
        }
    })
}
pub fn integrate_function<F>(
    bounds: (Bound, Bound),
    options: IntegrationOptions,
    f: F,
) -> Result<IntegrationResult, String>
where
    F: FnMut(f64) -> Result<f64, String>,
{
    integrate_function_with_breakpoints(bounds, &[], options, f)
}
pub fn integrate_function_with_breakpoints<F>(
    bounds: (Bound, Bound),
    breakpoints: &[f64],
    options: IntegrationOptions,
    mut f: F,
) -> Result<IntegrationResult, String>
where
    F: FnMut(f64) -> Result<f64, String>,
{
    integrate_pieces(bounds, breakpoints, options, true, &mut f)
}
/// `find_peak` looks for a peak the quadrature nodes stepped over when the integral comes out as zero.
fn integrate_pieces<F>(
    bounds: (Bound, Bound),
    breakpoints: &[f64],
    options: IntegrationOptions,
    find_peak: bool,
    f: &mut F,
) -> Result<IntegrationResult, String>
where
    F: FnMut(f64) -> Result<f64, String>,
{
    validate_options(options)?;
    if breakpoints.len() > 256 || breakpoints.iter().any(|n| !n.is_finite()) {
        return Err("integration allows at most 256 finite breakpoints".into());
    }
    let (lower, upper, sign) = ordered_bounds(bounds)?;
    if lower == upper {
        return Ok(IntegrationResult {
            value: 0.,
            error_estimate: 0.,
            evaluations: 0,
            converged: true,
        });
    }
    let mut evaluations = 0;
    let (mut values, mut errors) =
        integrate_cuts(f, lower, upper, breakpoints, options, &mut evaluations)?;
    if find_peak
        && values.iter().map(|v| v.abs()).sum::<f64>() <= options.absolute_tolerance
        && let Some(peak) = locate_peak(f, lower, upper, options, &mut evaluations)
    {
        let cuts: Vec<f64> = breakpoints.iter().copied().chain(peak).collect();
        (values, errors) = integrate_cuts(f, lower, upper, &cuts, options, &mut evaluations)?;
    }
    let value = sign * sum(values.into_iter());
    let error_estimate = sum(errors.into_iter());
    if !value.is_finite() || !error_estimate.is_finite() {
        return Err("integral result overflow".into());
    }
    Ok(IntegrationResult {
        value,
        error_estimate,
        evaluations,
        converged: true,
    })
}
/// Values and error estimates of the pieces of `[lower, upper]` between the cuts.
fn integrate_cuts<F>(
    f: &mut F,
    lower: f64,
    upper: f64,
    breakpoints: &[f64],
    options: IntegrationOptions,
    evaluations: &mut usize,
) -> Result<(Vec<f64>, Vec<f64>), String>
where
    F: FnMut(f64) -> Result<f64, String>,
{
    let mut cuts = breakpoints.to_vec();
    cuts.retain(|n| *n > lower && *n < upper);
    if !lower.is_finite() && !upper.is_finite() && !cuts.contains(&0.) {
        cuts.push(0.);
    }
    cuts.sort_by(f64::total_cmp);
    // Feature discovery can return both sides of one feature a few ulps apart.
    let separable = |a: f64, b: f64| {
        !a.is_finite() || !b.is_finite() || b - a > 64. * f64::EPSILON * a.abs().max(b.abs())
    };
    let mut bounds = vec![lower];
    for cut in cuts {
        if separable(*bounds.last().unwrap(), cut) {
            bounds.push(cut);
        }
    }
    if bounds.len() > 1 && !separable(*bounds.last().unwrap(), upper) {
        bounds.pop();
    }
    bounds.push(upper);
    let mut values = Vec::new();
    let mut errors = Vec::new();
    for pair in bounds.windows(2) {
        let mut part_options = options;
        part_options.absolute_tolerance /= (bounds.len() - 1) as f64;
        let part = if pair[0].is_finite() && pair[1].is_finite() {
            adaptive(f, pair[0], pair[1], part_options, evaluations)?
        } else if pair[0].is_finite() {
            let start = pair[0];
            semi_infinite(&mut |u| f(start + u), start, part_options, evaluations)?
        } else if pair[1].is_finite() {
            let end = pair[1];
            semi_infinite(&mut |u| f(end - u), end, part_options, evaluations)?
        } else {
            return Err("infinite tails must be integrated independently".into());
        };
        values.push(part.0);
        errors.push(part.1);
    }
    Ok((values, errors))
}
/// Cuts around the largest value of `f`: a peak that is narrow next to the interval, or far from the
/// origin of an infinite one, can fall between all the quadrature nodes. Samples a grid and
/// geometrically spaced points, climbs to the top, then measures how far the peak reaches.
fn locate_peak<F>(
    f: &mut F,
    lower: f64,
    upper: f64,
    options: IntegrationOptions,
    evaluations: &mut usize,
) -> Option<[f64; 3]>
where
    F: FnMut(f64) -> Result<f64, String>,
{
    const GRID: i32 = 256;
    // Sixteen points per octave on each side of zero, from 2^-8 to 2^32.
    const OCTAVES: std::ops::Range<i32> = -128..512;
    const SEARCH: usize = GRID as usize + 2 * 640 + 400;
    if options.max_evaluations.saturating_sub(*evaluations) < SEARCH {
        return None;
    }
    let mut height = |x: f64| -> f64 {
        if !(x > lower && x < upper) {
            return 0.;
        }
        *evaluations += 1;
        f(x).ok().filter(|v| v.is_finite()).map_or(0., f64::abs)
    };
    let width = upper - lower;
    let grid = (0..GRID)
        .filter(|_| width.is_finite())
        .map(|i| lower + width * (f64::from(i) + 0.5) / f64::from(GRID));
    let spread = OCTAVES.flat_map(|k| {
        let x = 2f64.powf(f64::from(k) / 16.);
        [x, -x]
    });
    let (mut at, mut top) = (0., 0.);
    for x in grid.chain(spread) {
        let value = height(x);
        if value > top {
            (at, top) = (x, value);
        }
    }
    if top == 0. {
        return None;
    }
    let mut step = at.abs() / 16.;
    if width.is_finite() {
        step = step.max(width / f64::from(GRID));
    }
    for _ in 0..80 {
        let (left, right) = (height(at - step), height(at + step));
        if left > top && left >= right {
            (at, top) = (at - step, left);
        } else if right > top {
            (at, top) = (at + step, right);
        } else {
            step /= 2.;
        }
    }
    let mut reach = |direction: f64| {
        let mut distance = 4. * f64::EPSILON * at.abs().max(1.);
        while distance.is_finite() && height(at + direction * distance) > top * 1e-12 {
            distance *= 2.;
        }
        at + direction * distance
    };
    let (left, right) = (reach(-1.), reach(1.));
    // A peak as broad as a good part of the interval was already seen by the quadrature nodes.
    let narrow = !width.is_finite() || right - left < width / 16.;
    (narrow && left.is_finite() && right.is_finite() && top * (right - left) > options.absolute_tolerance)
        .then_some([left, at, right])
}
/// ∫₀^∞ g(u) du, where `origin` is the finite end in the caller's variable and sets the length scale.
fn semi_infinite<G>(
    g: &mut G,
    origin: f64,
    options: IntegrationOptions,
    evaluations: &mut usize,
) -> Result<(f64, f64), String>
where
    G: FnMut(f64) -> Result<f64, String>,
{
    let scale = origin.abs().max(1.);
    if oscillating_tail(g, scale, options, evaluations)? {
        return oscillatory_tail(g, scale, options, evaluations);
    }
    let result = adaptive(
        &mut |t| {
            let denominator = 1. - t;
            let u = t / denominator;
            if !u.is_finite() {
                return Err("infinite integration transform overflow".into());
            }
            g(u).map(|v| v / denominator / denominator)
        },
        0.,
        1.,
        options,
        evaluations,
    )?;
    tail_converges(g, scale, result.0, options, evaluations)?;
    Ok(result)
}

/// Far out, consecutive doubling blocks of an integrable tail shrink geometrically: ∫ over [X, 2X] of x^-p is
/// 2^(1-p) times the block before.
fn tail_converges<G>(
    g: &mut G,
    scale: f64,
    value: f64,
    options: IntegrationOptions,
    evaluations: &mut usize,
) -> Result<(), String>
where
    G: FnMut(f64) -> Result<f64, String>,
{
    const FAR: i32 = 100;
    let mut block = |k: i32| -> Option<f64> {
        let a = scale * 2f64.powi(k);
        quadrature(g, a, 2. * a, 0, options.max_evaluations, evaluations)
            .ok()
            .map(|panel| panel.value)
    };
    let (Some(previous), Some(last)) = (block(FAR - 1), block(FAR)) else {
        // The far tail cannot be sampled; the transform already integrated it.
        return Ok(());
    };
    let negligible = options
        .absolute_tolerance
        .max(options.relative_tolerance * value.abs());
    if last.abs() <= negligible {
        return Ok(());
    }
    // Blocks of 1/(x ln x) shrink by k/(k+1) ≈ 0.99 here; any integrable power
    // law shrinks by at most 2^(-0.03) ≈ 0.98 once the remainder matters.
    if last.signum() == previous.signum() && last / previous > 0.98 {
        return Err("integral diverges".into());
    }
    Ok(())
}

/// Samples the tail at geometrically spaced points; an integrand that keeps
/// changing sign out there oscillates.
fn oscillating_tail<G>(
    g: &mut G,
    scale: f64,
    options: IntegrationOptions,
    evaluations: &mut usize,
) -> Result<bool, String>
where
    G: FnMut(f64) -> Result<f64, String>,
{
    let mut previous = 0f64;
    let mut changes = 0;
    for j in 0..96 {
        if *evaluations >= options.max_evaluations {
            return Err("integration evaluation budget exceeded".into());
        }
        *evaluations += 1;
        // Irrational spacing keeps the probes from locking onto a period.
        let u = scale * 2f64.powf(4. + j as f64 * 0.4142135623730951);
        let Ok(value) = g(u) else { continue };
        if value != 0. && previous != 0. && value.signum() != previous.signum() {
            changes += 1;
        }
        if value != 0. {
            previous = value;
        }
    }
    Ok(changes >= 8)
}

/// ∫₀^∞ g for an oscillating g: integrate between consecutive sign changes and
/// extrapolate the partial sums with Wynn's ε-algorithm.
fn oscillatory_tail<G>(
    g: &mut G,
    scale: f64,
    options: IntegrationOptions,
    evaluations: &mut usize,
) -> Result<(f64, f64), String>
where
    G: FnMut(f64) -> Result<f64, String>,
{
    const HALF_WAVES: usize = 64;
    // The first sign change, widening the search step until the oscillation's
    // scale shows.
    let mut step = scale / 64.;
    let first = loop {
        if step > scale * 1e12 {
            return Err("integral does not converge".into());
        }
        if let Some(zero) = next_sign_change(g, 0., step, 512, options, evaluations)? {
            break zero;
        }
        step *= 16.;
    };
    let mut zeros = vec![first];
    let mut total = adaptive(g, 0., first, options, evaluations)?.0;
    let mut partial = vec![total];
    let mut estimates: Vec<f64> = Vec::new();
    let mut areas: Vec<f64> = Vec::new();
    let mut width = None;
    while partial.len() < HALF_WAVES {
        let a = *zeros.last().unwrap();
        // Search in eighths of the last half-wave; until one is known, at the
        // resolution that found the first sign change.
        let (search_step, steps) = width.map_or((step, 512), |w: f64| (w / 8., 64));
        let Some(b) = next_sign_change(g, a, search_step, steps, options, evaluations)? else {
            // The oscillation stopped; the rest is a decaying tail.
            let rest = adaptive(
                &mut |t| {
                    let denominator = 1. - t;
                    let u = a + t / denominator;
                    if !u.is_finite() {
                        return Err("infinite integration transform overflow".into());
                    }
                    g(u).map(|v| v / denominator / denominator)
                },
                0.,
                1.,
                options,
                evaluations,
            )?;
            return Ok((total + rest.0, rest.1));
        };
        width = Some(b - a);
        zeros.push(b);
        let area = adaptive(g, a, b, options, evaluations)?.0;
        total += area;
        partial.push(total);
        areas.push(area.abs());
        // Extrapolating only makes sense once the half-wave areas shrink toward
        // zero; ∫ sin x has areas 2, 2, 2, … and no limit.
        let shrinking = areas.len() > 4 && areas[areas.len() - 1] < 0.8 * areas[areas.len() - 5];
        if partial.len() >= 6 && shrinking {
            let estimate = wynn_epsilon(&partial);
            let tolerance = options
                .absolute_tolerance
                .max(options.relative_tolerance * estimate.abs());
            let settled = estimates.len() >= 2
                && estimates[estimates.len() - 2..]
                    .iter()
                    .all(|e| (e - estimate).abs() <= tolerance);
            estimates.push(estimate);
            if settled {
                let error = (estimates[estimates.len() - 3] - estimate).abs();
                return Ok((estimate, error));
            }
        }
    }
    Err("integral does not converge".into())
}

/// The first sign change of g after `from`, scanning `steps` steps of `step`
/// and refining by bisection. Points where g is undefined are skipped.
fn next_sign_change<G>(
    g: &mut G,
    from: f64,
    step: f64,
    steps: usize,
    options: IntegrationOptions,
    evaluations: &mut usize,
) -> Result<Option<f64>, String>
where
    G: FnMut(f64) -> Result<f64, String>,
{
    let mut probe = |u: f64, evaluations: &mut usize| -> Result<Option<f64>, String> {
        if *evaluations >= options.max_evaluations {
            return Err("integration evaluation budget exceeded".into());
        }
        *evaluations += 1;
        Ok(g(u).ok().filter(|v| v.is_finite() && *v != 0.))
    };
    let mut last: Option<(f64, f64)> = None;
    for i in 1..=steps {
        let u = from + step * i as f64;
        let Some(value) = probe(u, evaluations)? else { continue };
        if let Some((mut a, at_a)) = last
            && at_a.signum() != value.signum()
        {
            let mut b = u;
            for _ in 0..60 {
                let mid = a / 2. + b / 2.;
                if mid <= a || mid >= b {
                    break;
                }
                match probe(mid, evaluations)? {
                    Some(v) if v.signum() == at_a.signum() => a = mid,
                    Some(_) => b = mid,
                    None => break,
                }
            }
            return Ok(Some(a / 2. + b / 2.));
        }
        last = Some((u, value));
    }
    Ok(None)
}

/// The last even-column entry of Wynn's ε table: the limit of a sequence of
/// partial sums, exact for sums of geometric-like and alternating terms.
fn wynn_epsilon(sums: &[f64]) -> f64 {
    let mut previous = vec![0.; sums.len() + 1];
    let mut current = sums.to_vec();
    let mut best = *sums.last().unwrap();
    let mut column = 0;
    while current.len() > 1 {
        let mut next = Vec::with_capacity(current.len() - 1);
        for n in 0..current.len() - 1 {
            let difference = current[n + 1] - current[n];
            if difference == 0. {
                return current[n + 1];
            }
            next.push(previous[n + 1] + 1. / difference);
        }
        previous = current;
        current = next;
        column += 1;
        if column % 2 == 0 && current.last().is_some_and(|v| v.is_finite()) {
            best = *current.last().unwrap();
        }
    }
    best
}

fn ordered_bounds(bounds: (Bound, Bound)) -> Result<(f64, f64, f64), String> {
    let number = |bound| match bound {
        Bound::Finite(v) if v.is_finite() => Ok(v),
        Bound::Finite(_) => Err("finite bounds must be finite".to_string()),
        Bound::NegativeInfinity => Ok(f64::NEG_INFINITY),
        Bound::PositiveInfinity => Ok(f64::INFINITY),
    };
    let (a, b) = (number(bounds.0)?, number(bounds.1)?);
    if a == b && !a.is_finite() {
        return Err("equal infinite bounds are invalid".into());
    }
    let (a, b, sign) = if a <= b { (a, b, 1.) } else { (b, a, -1.) };
    if a.is_finite() && b.is_finite() && !(b - a).is_finite() {
        return Err("finite interval width overflow".into());
    }
    Ok((a, b, sign))
}
#[derive(Debug)]
enum Fault {
    Sample(f64, String),
    Budget,
    Numerical(String),
}
#[derive(Clone, Copy)]
struct Panel {
    start: f64,
    end: f64,
    value: f64,
    error: f64,
    depth: usize,
}
impl PartialEq for Panel {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for Panel {}
impl PartialOrd for Panel {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Panel {
    fn cmp(&self, other: &Self) -> Ordering {
        self.error
            .total_cmp(&other.error)
            .then_with(|| self.start.total_cmp(&other.start))
    }
}
fn sum(values: impl Iterator<Item = f64>) -> f64 {
    let (mut total, mut correction) = (0., 0.);
    for value in values {
        let next = total + value;
        correction += if total.abs() >= value.abs() {
            (total - next) + value
        } else {
            (value - next) + total
        };
        total = next;
    }
    total + correction
}
fn adaptive<F>(
    f: &mut F,
    start: f64,
    end: f64,
    options: IntegrationOptions,
    evaluations: &mut usize,
) -> Result<(f64, f64), String>
where
    F: FnMut(f64) -> Result<f64, String>,
{
    let mut heap = BinaryHeap::new();
    let panels = 8.min((options.max_evaluations.saturating_sub(*evaluations) / 15).max(1));
    for i in 0..panels {
        let a = start + (end - start) * i as f64 / panels as f64;
        let b = if i + 1 == panels {
            end
        } else {
            start + (end - start) * (i + 1) as f64 / panels as f64
        };
        heap.extend(evaluate_panels(
            f,
            a,
            b,
            0,
            options.max_evaluations,
            evaluations,
        )?);
    }
    let mut total = sum(heap.iter().map(|p| p.value));
    let mut error = sum(heap.iter().map(|p| p.error));
    let mut refinements = 0usize;
    loop {
        if refinements.is_multiple_of(32)
            || error
                <= options
                    .absolute_tolerance
                    .max(options.relative_tolerance * total.abs())
        {
            total = sum(heap.iter().map(|p| p.value));
            error = sum(heap.iter().map(|p| p.error));
            if error
                <= options
                    .absolute_tolerance
                    .max(options.relative_tolerance * total.abs())
            {
                return Ok((total, error));
            }
        }
        let parent = heap.pop().ok_or("integration has no intervals")?;
        if parent.depth >= MAX_DEPTH {
            return Err("integral failed to converge; possible divergence or singularity".into());
        }
        let mid = parent.start / 2. + parent.end / 2.;
        if mid <= parent.start || mid >= parent.end {
            return Err("integral accuracy exceeds floating point resolution".into());
        }
        let mut children = evaluate_panels(
            f,
            parent.start,
            mid,
            parent.depth + 1,
            options.max_evaluations,
            evaluations,
        )?;
        children.extend(evaluate_panels(
            f,
            mid,
            parent.end,
            parent.depth + 1,
            options.max_evaluations,
            evaluations,
        )?);
        // A genuine integrable singularity loses area as its adjacent panels shrink.
        let child_value = sum(children.iter().map(|p| p.value));
        let same_sign = children
            .iter()
            .all(|p| p.value == 0.0 || p.value.is_sign_positive())
            || children
                .iter()
                .all(|p| p.value == 0.0 || p.value.is_sign_negative());
        // Only deep down: higher up, growth like this is a narrow peak coming into view.
        if parent.depth >= SINGULAR_DEPTH
            && same_sign
            && child_value.abs() > parent.value.abs().max(options.absolute_tolerance) * 4.0
        {
            return Err("integral failed to converge; possible divergence or singularity".into());
        }
        total += child_value - parent.value;
        error += sum(children.iter().map(|p| p.error)) - parent.error;
        heap.extend(children);
        refinements += 1;
    }
}
fn evaluate_panels<F>(
    f: &mut F,
    start: f64,
    end: f64,
    depth: usize,
    max: usize,
    evaluations: &mut usize,
) -> Result<Vec<Panel>, String>
where
    F: FnMut(f64) -> Result<f64, String>,
{
    let mut pending = vec![(start, end, depth)];
    let mut results = Vec::new();
    while let Some((a, b, depth)) = pending.pop() {
        match quadrature(f, a, b, depth, max, evaluations) {
            Ok(panel) => results.push(panel),
            Err(Fault::Budget) => return Err("integration evaluation budget exceeded".into()),
            Err(Fault::Numerical(reason)) => return Err(reason),
            Err(Fault::Sample(x, reason)) => {
                if depth >= MAX_DEPTH {
                    return Err(format!("integrand singularity did not converge: {reason}"));
                }
                let split = if x > a && x < b { x } else { a / 2. + b / 2. };
                if split <= a || split >= b {
                    return Err(format!(
                        "integrand is undefined at floating point resolution: {reason}"
                    ));
                }
                pending.push((split, b, depth + 1));
                pending.push((a, split, depth + 1));
            }
        }
    }
    Ok(results)
}
fn quadrature<F>(
    f: &mut F,
    start: f64,
    end: f64,
    depth: usize,
    max: usize,
    evaluations: &mut usize,
) -> Result<Panel, Fault>
where
    F: FnMut(f64) -> Result<f64, String>,
{
    const X: [f64; 8] = [
        0.9914553711208126,
        0.9491079123427585,
        0.8648644233597691,
        0.7415311855993945,
        0.5860872354676911,
        0.4058451513773972,
        0.20778495500789847,
        0.,
    ];
    const WK: [f64; 8] = [
        0.022935322010529225,
        0.06309209262997855,
        0.10479001032225018,
        0.14065325971552592,
        0.1690047266392679,
        0.19035057806478542,
        0.20443294007529889,
        0.20948214108472782,
    ];
    const WG: [f64; 4] = [
        0.1294849661688697,
        0.27970539148927667,
        0.3818300505051189,
        0.4179591836734694,
    ];
    let width = end - start;
    let mut sample = |t: f64| -> Result<f64, Fault> {
        if *evaluations >= max {
            return Err(Fault::Budget);
        }
        *evaluations += 1;
        let angle = std::f64::consts::FRAC_PI_2 * t;
        let mut x = if t == 0.5 {
            start / 2. + end / 2.
        } else if t < 0.5 {
            start + width * angle.sin().powi(2)
        } else {
            end - width * angle.cos().powi(2)
        };
        if x <= start {
            x = start.next_up();
        }
        if x >= end {
            x = end.next_down();
        }
        if x <= start || x >= end {
            return Err(Fault::Numerical(
                "integration interval is below floating point resolution".into(),
            ));
        }
        let jacobian = std::f64::consts::FRAC_PI_2 * width * (std::f64::consts::PI * t).sin();
        let value = f(x).map_err(|error| Fault::Sample(x, error))?;
        let mapped = value * jacobian;
        if mapped.is_finite() {
            Ok(mapped)
        } else {
            Err(Fault::Sample(x, "non-finite integrand".into()))
        }
    };
    let center = sample(0.5)?;
    let (mut kronrod, mut gauss, mut absolute) =
        (WK[7] * center, WG[3] * center, WK[7] * center.abs());
    for i in 0..7 {
        let left = sample((1. - X[i]) / 2.)?;
        let right = sample((1. + X[i]) / 2.)?;
        kronrod += WK[i] * left + WK[i] * right;
        absolute += WK[i] * left.abs() + WK[i] * right.abs();
        if i % 2 == 1 {
            gauss += WG[(i - 1) / 2] * left + WG[(i - 1) / 2] * right;
        }
    }
    let value = kronrod / 2.;
    let error = ((kronrod - gauss).abs() / 2.).max(25. * f64::EPSILON * absolute);
    if !value.is_finite() || !error.is_finite() {
        return Err(Fault::Numerical("quadrature estimate overflow".into()));
    }
    Ok(Panel {
        start,
        end,
        value,
        error,
        depth,
    })
}
fn validate_options(options: IntegrationOptions) -> Result<(), String> {
    if !options.absolute_tolerance.is_finite()
        || options.absolute_tolerance <= 0.
        || !options.relative_tolerance.is_finite()
        || options.relative_tolerance < 0.
        || !(15..=1_000_000).contains(&options.max_evaluations)
    {
        return Err(
            "integration requires positive finite tolerance and 15..=1,000,000 evaluations".into(),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_interior_singularities_discontinuities_and_explicit_breakpoints() {
        let ctx = Context::default();
        for (expression, a, b, expected) in [
            ("1/sqrt(abs(x))", -1., 1., 4.),
            ("ln(abs(x))", -1., 1., -2.),
            ("floor(x)", 0., 3., 3.),
            ("{x<0.2:0,1}", 0., 1., 0.8),
        ] {
            let result = integrate(
                expression,
                "x",
                (Bound::Finite(a), Bound::Finite(b)),
                &ctx,
                options(),
            )
            .unwrap();
            assert!(
                (result.value - expected).abs() < 2e-7,
                "{expression}: {}",
                result.value
            );
        }
        let result = integrate_with_breakpoints(
            "1/sqrt(abs(x-0.2))",
            "x",
            (Bound::Finite(-1.), Bound::Finite(1.)),
            &[0.2],
            &ctx,
            options(),
        )
        .unwrap();
        assert!((result.value - 2. * (1.2_f64.sqrt() + 0.8_f64.sqrt())).abs() < 2e-7);
        assert!(
            integrate(
                "1/x",
                "x",
                (Bound::Finite(-1.), Bound::Finite(1.)),
                &ctx,
                options()
            )
            .is_err()
        );
    }

    #[test]
    fn expression_integral_allows_undefined_scalar_midpoint() {
        let result = crate::expression::evaluate_number(
            "integral(1/sqrt(abs(x-0.5)),x,0,1)",
            &Default::default(),
        )
        .unwrap();
        assert!((result - 2.0 * 2.0_f64.sqrt()).abs() < 2e-6, "{result}");
    }

    #[test]
    fn expression_integral_rejects_interior_second_order_pole() {
        let result = crate::expression::evaluate_number(
            "integral(1/(x-0.123)^2,x,0,1)",
            &Default::default(),
        );
        assert!(result.is_err(), "divergent integral returned {result:?}");
    }

    #[test]
    fn expression_integral_finds_narrow_peak_from_interval_bounds() {
        let result = crate::expression::evaluate_number(
            "integral(exp(-1e14*(x-0.123)^2),x,0,1)",
            &Default::default(),
        )
        .unwrap();
        let expected = std::f64::consts::PI.sqrt() / 1e7;
        assert!(
            (result - expected).abs() < expected * 0.05,
            "{result} vs {expected}"
        );
        let api_result = integrate(
            "exp(-1e14*(x-0.123)^2)",
            "x",
            (Bound::Finite(0.0), Bound::Finite(1.0)),
            &Default::default(),
            IntegrationOptions::default(),
        )
        .unwrap()
        .value;
        assert!(
            (api_result - expected).abs() < expected * 0.05,
            "{api_result} vs {expected}"
        );
        for (source, want) in [
            ("integral(-exp(-1e14*(x-0.5)^2),x,0,1)", -expected),
            ("integral(exp(-1e14*x^2),x,1,0)", -expected / 2.0),
        ] {
            let value = crate::expression::evaluate_number(source, &Default::default()).unwrap();
            assert!(
                (value - want).abs() < want.abs() * 0.05,
                "{source}: {value} vs {want}"
            );
        }
    }

    #[test]
    fn closure_budget_counts_failed_samples_and_nested_quadrature() {
        let mut calls = 0;
        let result = integrate_function(
            (Bound::Finite(0.), Bound::Finite(1.)),
            IntegrationOptions {
                max_evaluations: 32,
                ..options()
            },
            |_| {
                calls += 1;
                Err("undefined".into())
            },
        );
        assert!(result.is_err());
        assert!(calls <= 32);
        let result = integrate_function((Bound::Finite(0.), Bound::Finite(1.)), options(), |y| {
            integrate_function((Bound::Finite(0.), Bound::Finite(2.)), options(), |x| {
                Ok(x * y * y)
            })
            .map(|v| v.value)
        })
        .unwrap();
        assert!((result.value - 2. / 3.).abs() < 1e-8);
    }

    #[test]
    fn accumulations_handle_both_directions_duplicates_and_infinite_start() {
        let result = accumulate(
            "x^2",
            "x",
            Bound::Finite(0.),
            &[2., -1., 0., 2., 1.],
            &Context::default(),
            options(),
        )
        .unwrap();
        for (actual, expected) in
            result
                .values
                .iter()
                .zip([8. / 3., -1. / 3., 0., 8. / 3., 1. / 3.])
        {
            assert!((actual - expected).abs() < 1e-8);
        }
        let tail = accumulate(
            "exp(-x)",
            "x",
            Bound::PositiveInfinity,
            &[0., 1., 2.],
            &Context::default(),
            options(),
        )
        .unwrap();
        for (actual, x) in tail.values.iter().zip([0_f64, 1., 2.]) {
            assert!((actual + (-x).exp()).abs() < 1e-8);
        }
    }

    fn options() -> IntegrationOptions {
        IntegrationOptions {
            absolute_tolerance: 1e-8,
            relative_tolerance: 1e-8,
            max_evaluations: 200_000,
        }
    }

    #[test]
    fn improper_and_reversed_integrals_match_analytic_values() {
        let context = Context::default();
        let exp = integrate(
            "exp(-x)",
            "x",
            (Bound::Finite(0.0), Bound::PositiveInfinity),
            &context,
            options(),
        )
        .unwrap();
        assert!((exp.value - 1.0).abs() < 1e-7);
        let whole = integrate(
            "exp(-x^2)",
            "x",
            (Bound::NegativeInfinity, Bound::PositiveInfinity),
            &context,
            options(),
        )
        .unwrap();
        assert!((whole.value - std::f64::consts::PI.sqrt()).abs() < 2e-7);
        let odd_absolute = integrate(
            "x*exp(-x^2)",
            "x",
            (Bound::NegativeInfinity, Bound::PositiveInfinity),
            &context,
            options(),
        )
        .unwrap();
        assert!(odd_absolute.value.abs() < 1e-8);
        assert!(
            integrate(
                "x",
                "x",
                (Bound::NegativeInfinity, Bound::PositiveInfinity),
                &context,
                options(),
            )
            .is_err()
        );
        assert!(
            integrate(
                "x/(1+x^2)",
                "x",
                (Bound::NegativeInfinity, Bound::PositiveInfinity),
                &context,
                options(),
            )
            .is_err()
        );
        let reversed = integrate(
            "x^2",
            "x",
            (Bound::Finite(2.0), Bound::Finite(0.0)),
            &context,
            options(),
        )
        .unwrap();
        assert!((reversed.value + 8.0 / 3.0).abs() < 1e-8);
        let empty = integrate(
            "sin(x)",
            "x",
            (Bound::Finite(2.0), Bound::Finite(2.0)),
            &context,
            options(),
        )
        .unwrap();
        assert_eq!(empty.value, 0.0);
        assert_eq!(empty.evaluations, 0);
        assert!(
            integrate(
                "x",
                "x",
                (Bound::Finite(-1e308), Bound::Finite(1e308)),
                &context,
                options(),
            )
            .is_err()
        );
    }

    #[test]
    fn peaks_narrow_or_far_from_the_origin_are_found_and_not_called_divergent() {
        let root_pi = std::f64::consts::PI.sqrt();
        let lorentz = std::f64::consts::FRAC_PI_2 + 30_f64.atan();
        for (source, expected) in [
            ("integral(1/((x-30)^2+1),x,0,infty)", lorentz),
            ("integral(1/((x-300)^2+1),x,-infty,infty)", std::f64::consts::PI),
            ("integral(exp(-(x-50)^2),x,0,infty)", root_pi),
            ("integral(exp(-(x-1000)^2),x,-infty,infty)", root_pi),
            ("integral(normaldist(50,5).pdf(x),x,-infty,infty)", 1.0),
            ("integral(normaldist(100,3).pdf(x),x,-infty,infty)", 1.0),
            ("integral(normaldist(30,3).pdf(x),x,0,infty)", 1.0),
            ("integral(normaldist(100,1).pdf(x),x,-10000000,10000000)", 1.0),
            ("integral(normaldist(300,1).pdf(x),x,0,1000)", 1.0),
            ("integral(normaldist(0,0.01).pdf(x),x,-7,10)", 1.0),
            ("integral(normaldist(100,15).pdf(x),x,0,100000)", 1.0),
        ] {
            let value = crate::expression::evaluate_number(source, &Default::default())
                .unwrap_or_else(|error| panic!("{source}: {error}"));
            assert!((value - expected).abs() < 1e-7, "{source}: {value}");
        }
        for source in [
            "integral(1/x,x,-1,1)",
            "integral(1/x^2,x,-1,1)",
            "integral(1/(x-0.3),x,0,1)",
            "integral(tan(x),x,0,3)",
            "integral(1/x,x,1,infty)",
            "integral(1/(x-30)^2,x,0,infty)",
        ] {
            let value = crate::expression::evaluate_number(source, &Default::default());
            assert!(value.is_err(), "{source} returned {value:?}");
        }
        let zero = crate::expression::evaluate_number(
            "integral(0x,x,-infty,infty)",
            &Default::default(),
        );
        assert_eq!(zero, Ok(0.0));
    }

    #[test]
    fn open_nodes_handle_integrable_endpoint_singularity_and_reject_divergence() {
        let context = Context::default();
        let singular = integrate(
            "1/sqrt(x)",
            "x",
            (Bound::Finite(0.0), Bound::Finite(1.0)),
            &context,
            options(),
        )
        .unwrap();
        assert!((singular.value - 2.0).abs() < 1e-6);
        assert!(
            integrate(
                "1",
                "x",
                (Bound::Finite(0.0), Bound::PositiveInfinity),
                &context,
                IntegrationOptions {
                    max_evaluations: 2000,
                    ..options()
                },
            )
            .is_err()
        );
        assert!(
            integrate(
                "1/x",
                "x",
                (Bound::Finite(1.0), Bound::PositiveInfinity),
                &context,
                IntegrationOptions {
                    max_evaluations: 2000,
                    ..options()
                },
            )
            .is_err()
        );
    }
}

#[cfg(test)]
mod performance_regressions {
    use super::*;
    #[test]
    fn compiled_integrands_preserve_bindings_fallback_and_sample_counts() {
        let mut context = Context::default();
        context.variables.insert("x".into(), Value::Number(99.0));
        context.variables.insert("a".into(), Value::Number(3.0));
        context.functions.insert(
            "f".into(),
            crate::expression::FunctionDef {
                parameters: vec!["t".into()],
                body: "a*t^2".into(),
            },
        );
        let bounds = (Bound::Finite(0.0), Bound::Finite(2.0));
        let options = IntegrationOptions::default();
        let actual = integrate("f(x)", "x", bounds, &context, options).unwrap();
        let reference = integrate_function(bounds, options, |x| Ok(3.0 * x * x)).unwrap();
        assert!((actual.value - reference.value).abs() < 1e-12);
        assert_eq!(actual.evaluations, reference.evaluations);
        assert!(actual.converged);
        assert_eq!(context.variables["x"], Value::Number(99.0));
        let points = [2.0, -1.0, 0.0, 2.0];
        let actual =
            accumulate("f(x)", "x", Bound::Finite(0.0), &points, &context, options).unwrap();
        for (actual, expected) in actual.values.iter().zip([8.0, -1.0, 0.0, 8.0]) {
            assert!((actual - expected).abs() < 1e-12);
        }
        // Gamma is deliberately outside the fast compiler's scalar subset.
        let fallback = integrate(
            "gamma(x)",
            "x",
            (Bound::Finite(1.0), Bound::Finite(2.0)),
            &context,
            options,
        )
        .unwrap();
        assert!(fallback.converged && fallback.value > 0.8 && fallback.value < 1.1);
        assert!(
            integrate(
                "sin(10000x)",
                "x",
                bounds,
                &context,
                IntegrationOptions {
                    max_evaluations: 15,
                    ..options
                }
            )
            .is_err()
        );
    }
}
