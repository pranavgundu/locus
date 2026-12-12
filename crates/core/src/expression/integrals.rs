use super::{Context, EvaluationState, Expr, TokenKind, Value, eval, finite, num};
use std::collections::HashMap;

fn eval_integration_bound(
    expression: &Expr,
    context: &Context,
    depth: usize,
    state: &mut EvaluationState,
) -> Result<crate::integration::Bound, String> {
    use crate::integration::Bound;
    match expression {
        Expr::Var(name) if matches!(name.as_str(), "infinity" | "infty" | "∞") => {
            Ok(Bound::PositiveInfinity)
        }
        Expr::Unary(TokenKind::Minus, inner) if matches!(inner.as_ref(), Expr::Var(name) if matches!(name.as_str(), "infinity" | "infty" | "∞")) => {
            Ok(Bound::NegativeInfinity)
        }
        _ => match eval(expression, context, depth, state)? {
            Value::Number(value) if value.is_finite() => Ok(Bound::Finite(value)),
            _ => Err("integral bounds must be finite numbers or infinity".into()),
        },
    }
}

fn eval_integrand_at(
    expression: &Expr,
    variable: &str,
    x: f64,
    context: &Context,
    depth: usize,
    state: &mut EvaluationState,
) -> Result<Value, String> {
    let value = Value::Number(x);
    let frame = HashMap::from([(variable.to_string(), value.clone())]);
    let mut local = context.clone();
    local.variables.insert(variable.to_string(), value);
    state.explicit_local_scopes.push(frame);
    let result = eval(expression, &local, depth + 1, state);
    state.explicit_local_scopes.pop();
    result
}

fn integral_components(value: &Value) -> Result<Option<Vec<f64>>, String> {
    let values = match value {
        Value::Point(x, y) => Some(vec![*x, *y]),
        Value::Point3(x, y, z) => Some(vec![*x, *y, *z]),
        Value::List(items) => Some(
            items
                .iter()
                .map(|value| num(value.clone()))
                .collect::<Result<Vec<_>, _>>()?,
        ),
        Value::Number(_) => None,
        _ => return Err("integrand must return a number, point, or numeric vector".into()),
    };
    if values
        .as_ref()
        .is_some_and(|values| values.is_empty() || values.iter().any(|value| !value.is_finite()))
    {
        return Err("vector integrand must have finite numeric components".into());
    }
    Ok(values)
}

fn discover_integral_features(
    expression: &Expr,
    variable: &str,
    start: f64,
    end: f64,
    context: &Context,
    absolute_tolerance: f64,
) -> Vec<f64> {
    let Some(program) = super::fast::compile_ast(expression, &[variable], &[], context) else {
        return Vec::new();
    };
    feature_cuts(start, end, absolute_tolerance, |a, mid, b| {
        let range = program.bound(&[(a, b)])?;
        let sample = |x| program.eval(&[x]);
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
    })
}

pub(super) fn feature_cuts(
    start: f64,
    end: f64,
    absolute_tolerance: f64,
    mut probe: impl FnMut(f64, f64, f64) -> Option<(super::Bound, [f64; 5])>,
) -> Vec<f64> {
    let (a, b) = (start.min(end), start.max(end));
    let mut candidate = |a: f64, b: f64| {
        let mid = a.midpoint(b);
        if mid <= a || mid >= b {
            return None;
        }
        let (range, [fa, fl, fm, fr, fb]) = probe(a, mid, b)?;
        if range.is_empty() || !range.lo.is_finite() || !range.hi.is_finite() {
            return None;
        }
        let unseen = (fa.min(fm).min(fb) - range.lo).max(range.hi - fa.max(fm).max(fb));
        // Open quadrature cannot see a peak just because it is present at
        // a panel boundary. Look for enclosures much wider than the variation
        // seen away from the endpoints and midpoint as well.
        let interior_span = (fl - fr).abs();
        let concentrated = (range.hi * 0.5 - range.lo * 0.5) - interior_span;
        let unseen = unseen.max(concentrated);
        let noise = range.lo.abs().max(range.hi.abs()) * 1e-12;
        let possible_area = unseen * (b - a);
        (unseen > noise && possible_area > absolute_tolerance).then_some((a, mid, b, possible_area))
    };
    let mut pending: Vec<_> = candidate(a, b).into_iter().collect();
    let mut points = Vec::new();
    // Spend the cut budget where the interval enclosure permits the largest
    // unseen contribution. Keep *all* splits on the way to a feature, even
    // if the midpoint is zero: otherwise the outer panels can still silently
    // miss the tails on either side of the first nonzero probe.
    // Allow further subdivision on both sides when a feature falls right
    // at a cut. The total work and number of generated quadrature panels
    // are still bounded independently of the expression or interval size.
    while points.len() < 64 && !pending.is_empty() {
        pending.sort_by(|left, right| left.3.total_cmp(&right.3));
        let (a, mid, b, _) = pending.pop().unwrap();
        points.push(mid);
        pending.extend(candidate(a, mid));
        pending.extend(candidate(mid, b));
    }
    points.sort_by(f64::total_cmp);
    points
}

pub(crate) fn integral_feature_breakpoints_for_source(
    source: &str,
    variable: &str,
    start: f64,
    end: f64,
    context: &Context,
    absolute_tolerance: f64,
) -> Vec<f64> {
    let Ok(expression) = super::compile(source) else {
        return Vec::new();
    };
    discover_integral_features(
        &expression.ast,
        variable,
        start,
        end,
        context,
        absolute_tolerance,
    )
}

pub(super) fn eval_integral(
    args: &[Expr],
    context: &Context,
    depth: usize,
    state: &mut EvaluationState,
) -> Result<Value, String> {
    let variable = match &args[1] {
        Expr::Var(name) => name.as_str(),
        _ => return Err("integral variable must be an identifier".into()),
    };
    let lo = eval_integration_bound(&args[2], context, depth + 1, state)?;
    let hi = eval_integration_bound(&args[3], context, depth + 1, state)?;
    let finite_bounds = match (lo, hi) {
        (crate::integration::Bound::Finite(a), crate::integration::Bound::Finite(b)) => {
            Some((a, b))
        }
        _ => None,
    };
    let feature_breakpoints = finite_bounds
        .map(|(a, b)| discover_integral_features(&args[0], variable, a, b, context, 1e-9))
        .unwrap_or_default();
    if let Some((a, b)) = finite_bounds {
        // The midpoint is only a type probe for vector integrals. Scalar
        // integrands may have an integrable singularity there, so let the
        // adaptive open-panel quadrature handle an undefined probe.
        let probe =
            eval_integrand_at(&args[0], variable, a + (b - a) * 0.5, context, depth, state).ok();
        let vector_components = match probe.as_ref() {
            Some(Value::Point(_, _) | Value::Point3(_, _, _) | Value::List(_)) => {
                integral_components(probe.as_ref().unwrap())?
            }
            _ => None,
        };
        if let Some(components) = vector_components {
            let mut results = Vec::with_capacity(components.len());
            for component in 0..components.len() {
                let result = crate::integration::integrate_function(
                    (
                        crate::integration::Bound::Finite(a),
                        crate::integration::Bound::Finite(b),
                    ),
                    crate::integration::IntegrationOptions {
                        max_evaluations: state.remaining.clamp(1, 200_000),
                        ..Default::default()
                    },
                    |x| {
                        let values = integral_components(&eval_integrand_at(
                            &args[0], variable, x, context, depth, state,
                        )?)?
                        .ok_or("vector integrand changed its return type")?;
                        if values.len() != components.len() {
                            return Err("vector integrand changed its dimension".into());
                        }
                        let value = values[component];
                        if value.is_finite() {
                            Ok(value)
                        } else {
                            Err("integrand produced a non-finite value".into())
                        }
                    },
                )?;
                results.push(result.value);
            }
            return match probe.unwrap() {
                Value::Point(_, _) => Ok(Value::Point(results[0], results[1])),
                Value::Point3(_, _, _) => Ok(Value::Point3(results[0], results[1], results[2])),
                Value::List(_) => Ok(Value::List(
                    results.into_iter().map(Value::Number).collect(),
                )),
                _ => unreachable!(),
            };
        }
        if probe.is_none() || matches!(probe, Some(Value::Undefined)) {
            return crate::integration::integrate_function_with_breakpoints(
                (
                    crate::integration::Bound::Finite(a),
                    crate::integration::Bound::Finite(b),
                ),
                &feature_breakpoints,
                crate::integration::IntegrationOptions {
                    max_evaluations: state.remaining.clamp(1, 200_000),
                    ..Default::default()
                },
                |x| match eval_integrand_at(&args[0], variable, x, context, depth, state)? {
                    Value::Number(value) if value.is_finite() => Ok(value),
                    Value::Number(_) => Err("integrand produced a non-finite value".into()),
                    _ => Err("integrand must return a number, point, or numeric vector".into()),
                },
            )
            .map(|result| Value::Number(result.value));
        }
    }
    let result = crate::integration::integrate_function_with_breakpoints(
        (lo, hi),
        &feature_breakpoints,
        crate::integration::IntegrationOptions {
            max_evaluations: state.remaining.clamp(1, 200_000),
            ..Default::default()
        },
        |x| match eval_integrand_at(&args[0], variable, x, context, depth, state)? {
            Value::Number(value) if value.is_finite() => Ok(value),
            Value::Number(_) => Err("integrand produced a non-finite value".into()),
            Value::Undefined => Err("integrand is undefined".into()),
            _ => Err("integrand must return a finite real number".into()),
        },
    )?;
    finite(result.value)
}
