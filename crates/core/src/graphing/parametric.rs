use super::{
    Point, RestrictedExpression, SamplingOptions, Viewport, flush_segment,
    function_evaluation_limit, push_curve_point,
};
use crate::expression::{AngleMode, Context, FastProgram};

/// Curvature-driven sampling shared by Cartesian-parametric and polar curves.
/// Break undefined intervals and asymptotes instead of connecting across them.
pub(super) struct ParameterBounds {
    pub(super) x: FastProgram,
    pub(super) y: FastProgram,
    pub(super) restrictions: Vec<Vec<FastProgram>>,
}

pub(super) fn parameter_programs(
    x: &RestrictedExpression,
    y: &RestrictedExpression,
    parameter: &str,
    context: &Context,
) -> Option<ParameterBounds> {
    let x = x.fast_for(&[(parameter, 0.0)], false, context)?;
    let y = y.fast_for(&[(parameter, 0.0)], false, context)?;
    Some(ParameterBounds {
        x: x.expression.clone(),
        y: y.expression.clone(),
        restrictions: x
            .restrictions
            .iter()
            .chain(&y.restrictions)
            .cloned()
            .collect(),
    })
}

pub(super) fn polar_programs(
    radius: &RestrictedExpression,
    parameter: &str,
    context: &Context,
) -> Option<ParameterBounds> {
    let radius = radius.fast_for(&[(parameter, 0.0)], false, context)?;
    let (x, y) = radius
        .expression
        .polar_coordinates(0, context.angle_mode == AngleMode::Degrees)?;
    Some(ParameterBounds {
        x,
        y,
        restrictions: radius.restrictions.clone(),
    })
}

pub(super) fn parameter_may_enter(
    programs: Option<&ParameterBounds>,
    a: f64,
    b: f64,
    viewport: Viewport,
) -> bool {
    let Some(ParameterBounds { x, y, restrictions }) = programs else {
        return false;
    };
    let input = [(a.min(b), a.max(b))];
    if restrictions.iter().any(|group| {
        group.iter().all(|condition| {
            condition
                .bound(&input)
                .is_some_and(|b| b.is_empty() || b.hi < 0.5)
        })
    }) {
        return false;
    }
    let (Some(x), Some(y)) = (x.bound(&input), y.bound(&input)) else {
        return false;
    };
    !x.is_empty()
        && !y.is_empty()
        && x.hi >= viewport.x_min
        && x.lo <= viewport.x_max
        && y.hi >= viewport.y_min
        && y.lo <= viewport.y_max
}

pub(super) fn sample_parameter_curve_bounded(
    start: f64,
    end: f64,
    options: SamplingOptions,
    viewport: Viewport,
    has_jumps: bool,
    evaluate: impl FnMut(f64) -> Option<Point>,
    may_enter_view: impl Fn(f64, f64) -> bool,
) -> (Vec<Vec<Point>>, bool) {
    sample_parameter_curve_batched(
        start,
        end,
        options,
        viewport,
        has_jumps,
        evaluate,
        |_| None,
        may_enter_view,
    )
}

/// [`sample_parameter_curve_bounded`] with an optional block evaluator for the
/// uniform first pass; it must return exactly what `evaluate` would per sample.
#[allow(clippy::too_many_arguments)]
pub(super) fn sample_parameter_curve_batched(
    start: f64,
    end: f64,
    options: SamplingOptions,
    viewport: Viewport,
    has_jumps: bool,
    mut evaluate: impl FnMut(f64) -> Option<Point>,
    first_pass: impl FnOnce(&[f64]) -> Option<Vec<Option<Point>>>,
    may_enter_view: impl Fn(f64, f64) -> bool,
) -> (Vec<Vec<Point>>, bool) {
    let mut output = Vec::new();
    let mut segment = Vec::new();
    let mut remaining = function_evaluation_limit(options.samples).saturating_sub(options.samples);
    let mut partial = false;
    let width = viewport.x_max - viewport.x_min;
    let height = viewport.y_max - viewport.y_min;
    let screen_distance = |a: Point, b: Point| ((a.x - b.x) / width).hypot((a.y - b.y) / height);
    // A step that stays this long over a parameter interval this narrow is a jump, not a steep stretch.
    let narrow = ((end - start) / (options.samples - 1) as f64).abs() * 1e-6;
    let mut previous: Option<(f64, Option<Point>)> = None;
    let ts: Vec<f64> = (0..options.samples)
        .map(|i| start + (end - start) * i as f64 / (options.samples - 1) as f64)
        .collect();
    // One block evaluation of the uniform pass, when the caller can batch it.
    let batched = first_pass(&ts);
    for (i, &t) in ts.iter().enumerate() {
        let point = match &batched {
            Some(points) => points[i],
            None => evaluate(t).filter(|p| p.x.is_finite() && p.y.is_finite()),
        };
        if let Some((t0, p0)) = previous {
            let mut stack = vec![(t0, p0, t, point, 32u32)];
            while let Some((a, pa, b, pb, depth)) = stack.pop() {
                // Undefined endpoints may enclose a narrow valid domain. Only
                // interval bounds can safely exclude it before probing.
                if pa.is_none() && pb.is_none() && !may_enter_view(a, b) {
                    flush_segment(&mut output, &mut segment);
                    continue;
                }
                let middle = a + (b - a) * 0.5;
                let resolved =
                    middle == a || middle == b || depth == 0 || (has_jumps && b - a <= narrow);
                if resolved || remaining == 0 {
                    if remaining == 0 {
                        partial = true;
                    }
                    match (pa, pb) {
                        (Some(pa), Some(pb)) => {
                            let distance = screen_distance(pa, pb);
                            if distance > 1.0 || (has_jumps && remaining > 0 && distance > 0.0001) {
                                flush_segment(&mut output, &mut segment);
                            }
                            push_curve_point(
                                &mut output,
                                &mut segment,
                                pb,
                                viewport,
                                options.discontinuity_threshold,
                            );
                        }
                        (_, Some(pb)) => {
                            flush_segment(&mut output, &mut segment);
                            push_curve_point(
                                &mut output,
                                &mut segment,
                                pb,
                                viewport,
                                options.discontinuity_threshold,
                            );
                        }
                        _ => flush_segment(&mut output, &mut segment),
                    }
                    continue;
                }
                remaining -= 1;
                let pm = evaluate(middle).filter(|p| p.x.is_finite() && p.y.is_finite());
                let (Some(pa), Some(pm), Some(pb)) = (pa, pm, pb) else {
                    stack.push((middle, pm, b, pb, depth - 1));
                    stack.push((a, pa, middle, pm, depth - 1));
                    continue;
                };
                let offscreen = [pa, pm, pb]
                    .iter()
                    .all(|p| p.x > viewport.x_max + width * 0.01)
                    || [pa, pm, pb]
                        .iter()
                        .all(|p| p.x < viewport.x_min - width * 0.01)
                    || [pa, pm, pb]
                        .iter()
                        .all(|p| p.y > viewport.y_max + height * 0.01)
                    || [pa, pm, pb]
                        .iter()
                        .all(|p| p.y < viewport.y_min - height * 0.01);
                let chord = Point {
                    x: pa.x + (pb.x - pa.x) * 0.5,
                    y: pa.y + (pb.y - pa.y) * 0.5,
                };
                let mut settled = !offscreen && screen_distance(pm, chord) <= 0.0001;
                // A jump can pass through the midpoint of its own chord (`sign(t)`): probe the quarters too.
                if settled && has_jumps && screen_distance(pa, pb) > 0.0001 {
                    settled = [0.25, 0.75].into_iter().all(|fraction| {
                        if remaining == 0 {
                            partial = true;
                            return false;
                        }
                        remaining -= 1;
                        let chord = Point {
                            x: pa.x + (pb.x - pa.x) * fraction,
                            y: pa.y + (pb.y - pa.y) * fraction,
                        };
                        evaluate(a + (b - a) * fraction)
                            .is_some_and(|p| screen_distance(p, chord) <= 0.0001)
                    });
                }
                if (offscreen && !may_enter_view(a, b)) || settled {
                    push_curve_point(
                        &mut output,
                        &mut segment,
                        pb,
                        viewport,
                        options.discontinuity_threshold,
                    );
                } else {
                    stack.push((middle, Some(pm), b, Some(pb), depth - 1));
                    stack.push((a, Some(pa), middle, Some(pm), depth - 1));
                }
            }
        } else if let Some(p) = point {
            push_curve_point(
                &mut output,
                &mut segment,
                p,
                viewport,
                options.discontinuity_threshold,
            );
        } else {
            flush_segment(&mut output, &mut segment);
        }
        previous = Some((t, point));
    }
    flush_segment(&mut output, &mut segment);
    (output, partial)
}

/// Uniform-pass points of a Cartesian-parametric curve, evaluated as two
/// blocks. `None` when either coordinate needs the scalar evaluator.
pub(super) fn parameter_block(
    x: Option<&crate::graphing::restrictions::FastRestricted>,
    y: Option<&crate::graphing::restrictions::FastRestricted>,
    ts: &[f64],
) -> Option<Vec<Option<Point>>> {
    let (x, y) = (x?, y?);
    if ts.len() < super::curves::MIN_BLOCK || x.inputs.len() != 1 || y.inputs.len() != 1 {
        return None;
    }
    let xs = super::curves::eval_fast_block(x, ts);
    let ys = super::curves::eval_fast_block(y, ts);
    Some(
        xs.into_iter()
            .zip(ys)
            .map(|(x, y)| {
                let p = Point { x: x?, y: y? };
                (p.x.is_finite() && p.y.is_finite()).then_some(p)
            })
            .collect(),
    )
}

/// Uniform-pass points of a polar curve from one block of radii.
pub(super) fn polar_block(
    r: Option<&crate::graphing::restrictions::FastRestricted>,
    ts: &[f64],
    context: &Context,
) -> Option<Vec<Option<Point>>> {
    let r = r?;
    if ts.len() < super::curves::MIN_BLOCK || r.inputs.len() != 1 {
        return None;
    }
    Some(
        super::curves::eval_fast_block(r, ts)
            .into_iter()
            .zip(ts)
            .map(|(r, t)| {
                let p = polar_point(r?, *t, context);
                (p.x.is_finite() && p.y.is_finite()).then_some(p)
            })
            .collect(),
    )
}

pub(super) fn polar_point(radius: f64, angle: f64, context: &Context) -> Point {
    let radians = match context.angle_mode {
        AngleMode::Radians => angle,
        AngleMode::Degrees => angle.to_radians(),
    };
    Point {
        x: radius * radians.cos(),
        y: radius * radians.sin(),
    }
}

pub(super) fn angle_from_cartesian(x: f64, y: f64, context: &Context) -> f64 {
    let radians = y.atan2(x);
    match context.angle_mode {
        AngleMode::Radians => radians,
        AngleMode::Degrees => radians.to_degrees(),
    }
}

pub(super) fn valid_interval(a: f64, b: f64) -> Result<(f64, f64), String> {
    if !a.is_finite() || !b.is_finite() || a >= b {
        Err("parameter interval must be finite and increasing".into())
    } else {
        Ok((a, b))
    }
}

#[cfg(test)]
mod block_tests {
    use super::*;
    use crate::graphing::compile_restricted;

    /// Parametric and polar blocks must equal the per-point evaluation, with
    /// poles and overflow lanes dropped identically.
    #[test]
    fn parametric_and_polar_blocks_match_scalar() {
        let sources = [
            "1/t", "ln(t)", "t^-1", "tan(t)", "exp(t*100)", "sin(t)", "ln(t)/ln(t)",
        ];
        let mut context = Context::default();
        let mut ts: Vec<f64> = (0..200).map(|i| -3.0 + 6.0 * i as f64 / 199.0).collect();
        ts.extend([0.0, 1.0, std::f64::consts::FRAC_PI_2]);
        for (a, b) in sources.iter().zip(sources.iter().cycle().skip(1)) {
            let (ea, eb) = (compile_restricted(a).unwrap(), compile_restricted(b).unwrap());
            let fa = ea.fast_for(&[("x", 0.0)], true, &context);
            let fb = eb.fast_for(&[("x", 0.0)], true, &context);
            // These sources use `t`; the block path needs a one-input program.
            let (Some(fa), Some(fb)) = (fa, fb) else { continue };
            let blk = parameter_block(Some(fa), Some(fb), &ts);
            let pol = polar_block(Some(fa), &ts, &context);
            let (Some(blk), Some(pol)) = (blk, pol) else { continue };
            for (i, t) in ts.iter().enumerate() {
                let sx = fa.eval(&[(fa.inputs[0].as_str(), *t)]).ok();
                let sy = fb.eval(&[(fb.inputs[0].as_str(), *t)]).ok();
                let expect = sx.zip(sy).map(|(x, y)| Point { x, y }).filter(|p| p.x.is_finite() && p.y.is_finite());
                assert_eq!(
                    expect.map(|p| (p.x.to_bits(), p.y.to_bits())),
                    blk[i].map(|p| (p.x.to_bits(), p.y.to_bits())),
                    "parametric ({a}, {b}) at {t}"
                );
                let expect = sx
                    .map(|r| polar_point(r, *t, &context))
                    .filter(|p| p.x.is_finite() && p.y.is_finite());
                assert_eq!(
                    expect.map(|p| (p.x.to_bits(), p.y.to_bits())),
                    pol[i].map(|p| (p.x.to_bits(), p.y.to_bits())),
                    "polar {a} at {t}"
                );
            }
        }
        let _ = &mut context;
    }
}
