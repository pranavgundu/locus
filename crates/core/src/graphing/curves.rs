use super::{
    Point, RestrictedExpression, SamplingOptions, SamplingScale, Viewport, eval_function_point,
    eval_function_point_with, split_condition_or,
};
use crate::expression::{Context, compile, evaluate};

pub(super) fn accumulation_graph_spec(
    source: &str,
    context: &Context,
) -> Result<Option<(String, String, crate::integration::Bound)>, String> {
    let Some(arguments) = source
        .trim()
        .strip_prefix("integral(")
        .or_else(|| source.trim().strip_prefix("integrate("))
        .and_then(|body| body.strip_suffix(')'))
    else {
        return Ok(None);
    };
    let args = split_condition_or(arguments);
    if args.len() != 4 || args[3].trim() != "x" {
        return Ok(None);
    }
    let variable = args[1].trim();
    if variable.is_empty()
        || !variable
            .chars()
            .enumerate()
            .all(|(i, c)| c == '_' || c.is_ascii_alphanumeric() && (i != 0 || !c.is_ascii_digit()))
    {
        return Err("integral variable must be an identifier".into());
    }
    let start = match args[2].trim() {
        "-infinity" | "-∞" => crate::integration::Bound::NegativeInfinity,
        "infinity" | "+infinity" | "∞" | "+∞" => crate::integration::Bound::PositiveInfinity,
        value => {
            let value = evaluate(value, context)?.as_number()?;
            if !value.is_finite() {
                return Err("accumulation lower bound must be finite or infinity".into());
            }
            crate::integration::Bound::Finite(value)
        }
    };
    compile(args[0].trim())?;
    Ok(Some((args[0].trim().into(), variable.into(), start)))
}

pub(super) fn sample_x_values(
    viewport: Viewport,
    options: SamplingOptions,
) -> Result<Vec<f64>, String> {
    let transform = |x: f64| -> Result<f64, String> {
        let value = match options.x_scale {
            SamplingScale::Linear => x,
            SamplingScale::Log => {
                if x > 0.0 {
                    x.log10()
                } else {
                    return Err(
                        "logarithmic x-axis sampling requires positive viewport bounds".into(),
                    );
                }
            }
            SamplingScale::Symlog => {
                x.signum() * (1.0 + x.abs() / options.x_scale_constant).log10()
            }
            SamplingScale::Power => x.signum() * x.abs().powf(options.x_scale_exponent),
        };
        if value.is_finite() {
            Ok(value)
        } else {
            Err("x-axis transform overflow".into())
        }
    };
    let inverse = |x: f64| -> Result<f64, String> {
        let value = match options.x_scale {
            SamplingScale::Linear => x,
            SamplingScale::Log => 10.0_f64.powf(x),
            SamplingScale::Symlog => {
                x.signum() * options.x_scale_constant * (10.0_f64.powf(x.abs()) - 1.0)
            }
            SamplingScale::Power => x.signum() * x.abs().powf(1.0 / options.x_scale_exponent),
        };
        if value.is_finite() {
            Ok(value)
        } else {
            Err("inverse x-axis transform overflow".into())
        }
    };
    let low = transform(viewport.x_min)?;
    let high = transform(viewport.x_max)?;
    if high <= low {
        return Err("x-axis transformed viewport is invalid".into());
    }
    // A Result collect has no size hint, so reserve the whole run up front.
    let mut xs = Vec::with_capacity(options.samples);
    for i in 0..options.samples {
        xs.push(inverse(
            low + (high - low) * i as f64 / (options.samples - 1) as f64,
        )?);
    }
    Ok(xs)
}
/// Batches shorter than this run through the scalar evaluator: a block call
/// allocates its register file up front, which only pays off over many lanes.
pub(super) const MIN_BLOCK: usize = 64;

/// `fast.eval(&[(name, x)])` for every `x` at once: the same values, with
/// `None` where the scalar call returns an error (undefined or restricted).
/// Restriction conditions are evaluated per lane exactly as the scalar path does.
pub(super) fn eval_fast_block(
    fast: &crate::graphing::restrictions::FastRestricted,
    xs: &[f64],
) -> Vec<Option<f64>> {
    #[cfg(not(target_arch = "wasm32"))]
    if xs.len() >= PARALLEL_BLOCK_LANES && rayon::current_num_threads() > 1 {
        return eval_fast_block_parallel(fast, xs);
    }
    eval_fast_block_serial(fast, xs)
}

/// Lanes from which a block run is split across the rayon pool.
#[cfg(not(target_arch = "wasm32"))]
const PARALLEL_BLOCK_LANES: usize = 4096;

/// Every lane is evaluated independently, so cutting the input into index-ordered
/// chunks (multiples of the evaluator's 256-lane block) and concatenating the
/// results in order gives the serial output bit for bit.
#[cfg(not(target_arch = "wasm32"))]
fn eval_fast_block_parallel(
    fast: &crate::graphing::restrictions::FastRestricted,
    xs: &[f64],
) -> Vec<Option<f64>> {
    use rayon::prelude::*;
    let pieces = rayon::current_num_threads() * 2;
    let chunk = xs.len().div_ceil(pieces).next_multiple_of(256).max(1024);
    let parts: Vec<Vec<Option<f64>>> = xs
        .par_chunks(chunk)
        .map(|part| eval_fast_block_serial(fast, part))
        .collect();
    let mut out = Vec::with_capacity(xs.len());
    for part in parts {
        out.extend(part);
    }
    out
}

fn eval_fast_block_serial(
    fast: &crate::graphing::restrictions::FastRestricted,
    xs: &[f64],
) -> Vec<Option<f64>> {
    let n = xs.len();
    let mut values = vec![0.0; n];
    let mut valid = vec![false; n];
    if !fast.expression.eval_block(&[xs], &mut values, &mut valid) {
        // Cannot happen for a one-input program; keep scalar behaviour anyway.
        return xs
            .iter()
            .map(|x| fast.eval(&[(fast.inputs[0].as_str(), *x)]).ok())
            .collect();
    }
    let infers = fast.inferred_y && !fast.inputs.iter().any(|name| name == "y");
    (0..n)
        .map(|l| {
            // As `FastRestricted::eval`: a final +-infinity is undefined.
            if !valid[l] || !values[l].is_finite() {
                return None;
            }
            let inputs = [xs[l], values[l]];
            let inputs = &inputs[..if infers { 2 } else { 1 }];
            fast.restrictions
                .iter()
                .all(|group| {
                    group
                        .iter()
                        .any(|condition| condition.eval(inputs).is_some_and(|v| v != 0.0))
                })
                .then_some(values[l])
        })
        .collect()
}

pub(super) fn function_evaluation_limit(samples: usize) -> usize {
    // Resolve screen-space error instead of declaring tall subpixel turns
    // complete. A modest extra allowance keeps ordinary oscillations bounded
    // and complete without the old horizontal-width shortcut.
    12usize.saturating_mul(samples).saturating_add(2).max(1024)
}

/// An x-interval this narrow is below the sampler's resolution target (0.2px on
/// a 2000px viewport): refining it further cannot change the picture, so running
/// out of recursion depth there is resolution, not missing detail.
fn below_resolution(x0: f64, x1: f64, viewport: Viewport) -> bool {
    (x1 - x0).abs() <= (viewport.x_max - viewport.x_min) * 1e-4
}

#[allow(clippy::too_many_arguments)]
pub(super) fn adaptive_function_points(
    expr: &RestrictedExpression,
    x0: f64,
    p0: Point,
    x1: f64,
    p1: Point,
    viewport: Viewport,
    context: &mut Context,
    depth: usize,
    remaining: &mut usize,
    partial: &mut bool,
) -> Vec<Option<Point>> {
    let mut out = Vec::new();
    adaptive_function_points_into(
        &mut out, expr, x0, p0, x1, p1, viewport, context, depth, remaining, partial,
    );
    out
}

/// Refines `[x0, x1]` depth-first, left half before right half, appending the
/// points of each settled interval to `out`. An explicit stack replaces the
/// recursion so no per-node vectors are built and merged.
#[allow(clippy::too_many_arguments)]
fn adaptive_function_points_into(
    out: &mut Vec<Option<Point>>,
    expr: &RestrictedExpression,
    x0: f64,
    p0: Point,
    x1: f64,
    p1: Point,
    viewport: Viewport,
    context: &mut Context,
    depth: usize,
    remaining: &mut usize,
    partial: &mut bool,
) {
    let width = viewport.x_max - viewport.x_min;
    let height = viewport.y_max - viewport.y_min;
    // Resolved once: every probe below asks for the same program.
    let fast = expr.fast_for(&[("x", x0)], true, context);
    let has_jumps = fast.is_some_and(|fast| fast.has_jumps);
    let mut stack = vec![(x0, p0, x1, p1, depth)];
    while let Some((x0, p0, x1, p1, depth)) = stack.pop() {
        // Out of budget or depth: stay connected unless the step jumps a whole
        // screen, which is a pole rather than a steep stretch of curve.
        // A jump is located to the sampler's resolution, which is all a drawn gap
        // can show; bisecting to float precision only spends evaluations.
        if has_jumps && (depth == 0 || below_resolution(x0, x1, viewport)) {
            if (p1.y - p0.y).abs() > height * 0.0001 {
                out.push(None);
            }
            out.push(Some(p1));
            continue;
        }
        if depth == 0 || *remaining == 0 {
            if *remaining == 0 || !below_resolution(x0, x1, viewport) {
                *partial = true;
            }
            if (p1.y - p0.y).abs() > height {
                out.push(None);
            }
            out.push(Some(p1));
            continue;
        }
        let xm = x0 + (x1 - x0) * 0.5;
        if xm == x0 || xm == x1 {
            if has_jumps && (p1.y - p0.y).abs() > height * 0.0001 {
                out.push(None);
            }
            out.push(Some(p1));
            continue;
        }
        *remaining -= 1;
        let Ok(pm) = eval_function_point_with(expr, fast, xm, context) else {
            let mut points =
                function_domain_edge(expr, x0, p0, xm, viewport, context, remaining, partial);
            points.push(None);
            let mut right =
                function_domain_edge(expr, x1, p1, xm, viewport, context, remaining, partial);
            right.reverse();
            points.extend(right);
            points.push(Some(p1));
            out.extend(points);
            continue;
        };
        // Do not spend the refinement budget on huge offscreen values. Keep a
        // margin for strokes at the edge, and probe the midpoint before culling
        // so an interval whose endpoints hide a visible turning point is refined.
        let points = [p0, pm, p1];
        let outside = points.iter().all(|p| p.y > viewport.y_max + height * 0.01)
            || points.iter().all(|p| p.y < viewport.y_min - height * 0.01)
            || points.iter().all(|p| p.x > viewport.x_max + width * 0.01)
            || points.iter().all(|p| p.x < viewport.x_min - width * 0.01);
        // Both checks below enclose the interval with the same bound; compute it once,
        // and only when one of them is actually consulted.
        let mut enclosure = None;
        let mut bound = || {
            *enclosure.get_or_insert_with(|| {
                fast.and_then(|fast| fast.expression.bound(&[(x0, x1)]))
            })
        };
        // Three offscreen probes do not exclude a narrow turning point between
        // them. Interval bounds can still find a shifted quadratic's minimum.
        let hidden_interior = outside
            && bound()
                .is_some_and(|b| !b.is_empty() && b.hi >= viewport.y_min && b.lo <= viewport.y_max);
        if outside && !hidden_interior {
            out.push(Some(p1));
            continue;
        }
        let chord_mid = Point {
            x: (p0.x + p1.x) * 0.5,
            y: (p0.y + p1.y) * 0.5,
        };
        let error = ((pm.x - chord_mid.x) / width).hypot((pm.y - chord_mid.y) / height);
        // Equal endpoint and midpoint values are not proof of a flat interval.
        // A range enclosure that extends materially beyond all three samples can
        // reveal a narrow peak hidden between them. Interval arithmetic also
        // over-estimates smooth expressions that read `x` more than once, by an
        // amount proportional to the interval width. Tell the two apart by
        // tightening: halving the interval halves an over-estimate, while a real
        // peak stays at full height in the half that contains it.
        let tolerance = height * 1e-4;
        let mut hidden_variation = || {
            let excess = |b: Option<crate::expression::Bound>, lo: f64, hi: f64| {
                b.filter(|b| !b.is_empty() && b.hi >= viewport.y_min && b.lo <= viewport.y_max)
                    .map_or(0.0, |b| (lo - b.lo).max(b.hi - hi).max(0.0))
            };
            let whole = excess(
                bound(),
                p0.y.min(pm.y).min(p1.y),
                p0.y.max(pm.y).max(p1.y),
            );
            if whole <= tolerance {
                return false;
            }
            let Some(fast) = fast else {
                return true;
            };
            let left = excess(
                fast.expression.bound(&[(x0, xm)]),
                p0.y.min(pm.y),
                p0.y.max(pm.y),
            );
            let right = excess(
                fast.expression.bound(&[(xm, x1)]),
                pm.y.min(p1.y),
                pm.y.max(p1.y),
            );
            left.max(right) > whole * 0.6
        };
        // Target 0.2px midpoint error on a 2000px viewport, independent of world scale.
        if !hidden_interior && error <= 0.0001 && !hidden_variation() {
            let mut jump = false;
            if has_jumps && (p1.y - p0.y).abs() > height * 0.0001 {
                for fraction in [0.25, 0.75] {
                    if *remaining == 0 {
                        *partial = true;
                        jump = true;
                        break;
                    }
                    *remaining -= 1;
                    let x = x0 + (x1 - x0) * fraction;
                    let chord_y = p0.y + (p1.y - p0.y) * fraction;
                    if eval_function_point_with(expr, fast, x, context)
                        .map_or(true, |p| (p.y - chord_y).abs() > height * 0.0001)
                    {
                        jump = true;
                        break;
                    }
                }
            }
            if !jump {
                out.push(Some(p1));
                continue;
            }
        }
        // Horizontal width alone is not a stopping criterion: a subpixel-wide
        // interval can contain a visible quadratic minimum several pixels below
        // all probes. Continue until the screen-error test passes. The shared
        // evaluation budget still bounds genuinely unresolved oscillations.
        stack.push((xm, pm, x1, p1, depth - 1));
        stack.push((x0, p0, xm, pm, depth - 1));
    }
}

// Uniform samples can both be undefined while a narrow valid domain lies
// between them. Use interval bounds to search only intervals that can contain
// visible geometry, including piecewise branches and x/y restrictions.
#[allow(clippy::too_many_arguments)]
pub(super) fn recover_function_interval(
    expr: &RestrictedExpression,
    x0: f64,
    x1: f64,
    viewport: Viewport,
    context: &mut Context,
    depth: usize,
    remaining: &mut usize,
    partial: &mut bool,
) -> Vec<Option<Point>> {
    let Some(fast) = expr.fast_for(&[("x", x0)], true, context) else {
        return vec![];
    };
    let Some(y) = fast.expression.bound(&[(x0, x1)]) else {
        return vec![];
    };
    if y.is_empty() || y.hi < viewport.y_min || y.lo > viewport.y_max {
        return vec![];
    }
    let inputs = [(x0, x1), (y.lo, y.hi)];
    if fast.restrictions.iter().any(|group| {
        group.iter().all(|condition| {
            condition
                .bound(&inputs)
                .is_some_and(|b| b.is_empty() || b.hi < 0.5)
        })
    }) {
        return vec![];
    }
    if depth == 0 || *remaining == 0 {
        if *remaining == 0 || !below_resolution(x0, x1, viewport) {
            *partial = true;
        }
        return vec![];
    }
    let mid = x0 + (x1 - x0) * 0.5;
    if mid == x0 || mid == x1 {
        return vec![];
    }
    *remaining -= 1;
    if let Ok(point) = eval_function_point(expr, mid, context) {
        let mut points =
            function_domain_edge(expr, mid, point, x0, viewport, context, remaining, partial);
        points.reverse();
        points.push(Some(point));
        points.extend(function_domain_edge(
            expr, mid, point, x1, viewport, context, remaining, partial,
        ));
        points
    } else {
        let mut points = recover_function_interval(
            expr,
            x0,
            mid,
            viewport,
            context,
            depth - 1,
            remaining,
            partial,
        );
        points.push(None);
        points.extend(recover_function_interval(
            expr,
            mid,
            x1,
            viewport,
            context,
            depth - 1,
            remaining,
            partial,
        ));
        points
    }
}

// Follow the valid side of a domain boundary instead of stopping at the last
// uniform sample. This matters for steep branches and integrals near a pole.
#[allow(clippy::too_many_arguments)]
pub(super) fn function_domain_edge(
    expr: &RestrictedExpression,
    mut x: f64,
    mut point: Point,
    mut undefined_x: f64,
    viewport: Viewport,
    context: &mut Context,
    remaining: &mut usize,
    partial: &mut bool,
) -> Vec<Option<Point>> {
    let mut points = Vec::new();
    let mut steps: Vec<(f64, f64)> = Vec::new();
    let mut saw_visible = point.y >= viewport.y_min && point.y <= viewport.y_max;
    let integral = expr
        .expression
        .function_calls()
        .iter()
        .any(|name| matches!(name.as_str(), "integral" | "integrate"));
    for _ in 0..48 {
        if saw_visible && (point.y < viewport.y_min || point.y > viewport.y_max) {
            break;
        }
        if *remaining == 0 {
            *partial = true;
            break;
        }
        let mid = x + (undefined_x - x) * 0.5;
        if mid == x || mid == undefined_x {
            break;
        }
        *remaining -= 1;
        match eval_function_point(expr, mid, context) {
            Ok(next) => {
                adaptive_function_points_into(
                    &mut points, expr, x, point, mid, next, viewport, context, 32, remaining,
                    partial,
                );
                steps.push(((mid - x).abs(), next.y - point.y));
                x = mid;
                point = next;
                saw_visible |= point.y >= viewport.y_min && point.y <= viewport.y_max;
                // Once a divergent tail is far narrower than a pixel, draw its
                // remaining vertical extent at that x. Logarithmic poles can
                // reach floating point limits while still on screen. Require
                // sustained growth as x steps shrink; finite domain endpoints
                // (sqrt, restrictions, etc.) must keep their actual endpoint.
                if integral
                    && expr.restrictions.is_empty()
                    && (undefined_x - x).abs() < (viewport.x_max - viewport.x_min) * 1e-8
                    && steps.len() >= 4
                {
                    let tail = &steps[steps.len() - 4..];
                    // Compare alternate steps: bisection around a pole can
                    // alternate between short and long increments in y.
                    let divergent = tail.windows(2).all(|pair| pair[0].1 * pair[1].1 > 0.0)
                        && tail[..2]
                            .iter()
                            .zip(&tail[2..])
                            .all(|(a, b)| b.0 < a.0 * 0.5 && b.1.abs() >= a.1.abs() * 0.9999);
                    let bounded = expr
                        .fast_for(&[("x", x)], true, context)
                        .and_then(|fast| {
                            fast.expression
                                .bound(&[(x.min(undefined_x), x.max(undefined_x))])
                        })
                        .is_some_and(|bound| bound.lo.is_finite() && bound.hi.is_finite());
                    if divergent
                        && !bounded
                        && tail[3].1.abs() > (viewport.y_max - viewport.y_min) * 1e-4
                    {
                        let edge = if tail[3].1 > 0.0 {
                            viewport.y_max
                        } else {
                            viewport.y_min
                        };
                        points.push(Some(Point {
                            x: point.x,
                            y: edge,
                        }));
                        break;
                    }
                }
            }
            Err(_) => undefined_x = mid,
        }
    }
    points
}

pub(super) fn flush_segment(output: &mut Vec<Vec<Point>>, segment: &mut Vec<Point>) {
    if segment.len() > 1 {
        output.push(std::mem::take(segment));
    } else {
        segment.clear();
    }
}

pub(super) fn push_curve_point(
    output: &mut Vec<Vec<Point>>,
    segment: &mut Vec<Point>,
    point: Point,
    viewport: Viewport,
    threshold: f64,
) {
    if !point.x.is_finite() || !point.y.is_finite() {
        flush_segment(output, segment);
        return;
    }
    if let Some(previous) = segment.last() {
        let width = viewport.x_max - viewport.x_min;
        let height = viewport.y_max - viewport.y_min;
        let jump = ((point.x - previous.x) / width).hypot((point.y - previous.y) / height);
        if jump > threshold {
            flush_segment(output, segment);
        }
    }
    segment.push(point);
}

#[cfg(test)]
mod block_tests {
    use super::*;
    use crate::graphing::compile_restricted;

    /// The block evaluator must agree bit for bit with the scalar point
    /// evaluator, including undefined lanes and restricted lanes.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn parallel_block_run_is_bit_identical_to_serial() {
        let sources = [
            "sin(x)/x",
            "{x<0:1/x, ln(x)}",
            "1/x {x>-4}",
            "floor(x)+sqrt(x)",
            "sum(n,1,3,x^n)",
        ];
        let context = Context::default();
        let xs: Vec<f64> = (0..20_011).map(|i| -9.0 + 18.0 * i as f64 / 20_010.0).collect();
        let pool = rayon::ThreadPoolBuilder::new().num_threads(4).build().unwrap();
        for source in sources {
            let expr = compile_restricted(source).unwrap();
            let Some(fast) = expr.fast_for(&[("x", 0.0)], true, &context) else {
                continue;
            };
            let serial = eval_fast_block_serial(fast, &xs);
            let parallel = pool.install(|| eval_fast_block(fast, &xs));
            assert_eq!(serial.len(), parallel.len());
            for (a, b) in serial.iter().zip(&parallel) {
                assert_eq!(a.map(f64::to_bits), b.map(f64::to_bits), "{source}");
            }
        }
    }

    #[test]
    fn block_matches_scalar_point_evaluation() {
        let sources = [
            "sin(x)*x/3+cos(2x)",
            "1/x",
            "sqrt(x)+ln(x-1)",
            "{x<0:x^2, sin(x)}",
            "x^2 {x>-2}",
            "tan(x) {x<3} {x>-5}",
            "floor(x)+abs(x)^0.5 {sin(x)>0.2, x>4}",
            "sum(sin(n*x)/n,n,1,5)",
            "ln(x)",
            "x^-1",
            "1/x^2",
            "ln(x^2)",
            "tan(x*pi/6)",
            "exp(x*100)",
            "exp(x*100)-exp(x*100)",
            "10^(x*40)",
            "x^(x*80)",
            "1/(x-3)+1/(x+3)",
            "{x<0:1/x, ln(x)}",
            "1/x {x>-4}",
        ];
        let mut context = Context::default();
        let mut xs: Vec<f64> = (0..777).map(|i| -9.0 + 18.0 * i as f64 / 776.0).collect();
        // Poles and overflow points land exactly on lanes.
        xs.extend([0.0, -0.0, 3.0, -3.0, 1.0, std::f64::consts::PI * 3.0]);
        for source in sources {
            let expr = compile_restricted(source).unwrap();
            let Some(fast) = expr.fast_for(&[("x", 0.0)], true, &context) else {
                continue;
            };
            let block = eval_fast_block(fast, &xs);
            for (x, y) in xs.iter().zip(block) {
                let scalar = eval_function_point_with(&expr, Some(fast), *x, &mut context).ok();
                assert_eq!(
                    scalar.map(|p| (p.x.to_bits(), p.y.to_bits())),
                    y.map(|y| (x.to_bits(), y.to_bits())),
                    "{source} at {x}"
                );
            }
        }
    }
}
