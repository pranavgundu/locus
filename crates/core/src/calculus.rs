use crate::expression::{Context, Value, compile, evaluate_number};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

const MAX_ITER: usize = 100;
const MAX_SCAN: usize = 100_000;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Interval {
    pub start: f64,
    pub end: f64,
}
impl Interval {
    fn validate(self) -> Result<Self, String> {
        if !self.start.is_finite() || !self.end.is_finite() || self.start >= self.end {
            Err("interval must be finite and increasing".into())
        } else {
            Ok(self)
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RootOptions {
    pub samples: usize,
    pub tolerance: f64,
}
impl Default for RootOptions {
    fn default() -> Self {
        Self {
            samples: 1000,
            tolerance: 1e-9,
        }
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Extremum {
    pub x: f64,
    pub y: f64,
    pub kind: ExtremumKind,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtremumKind {
    Minimum,
    Maximum,
    Stationary,
}

fn f(expression: &str, x: f64) -> Result<f64, String> {
    let mut vars = HashMap::new();
    vars.insert("x".to_string(), x);
    let y = evaluate_number(expression, &vars)?;
    if y.is_finite() {
        Ok(y)
    } else {
        Err("expression produced a non-finite value".into())
    }
}
fn validate(o: RootOptions) -> Result<(), String> {
    if !(2..=MAX_SCAN).contains(&o.samples) {
        return Err(format!("samples must be between 2 and {MAX_SCAN}"));
    }
    if !o.tolerance.is_finite() || o.tolerance <= 0.0 {
        return Err("tolerance must be finite and positive".into());
    }
    Ok(())
}

pub fn derivative(expression: &str, x: f64) -> Result<f64, String> {
    if !x.is_finite() {
        return Err("x must be finite".into());
    }
    // Use the same symbolic rules as expression rows. Finite differences
    // lose small derivatives beside large constants and invent values at cusps.
    let context = Context::default();
    let symbolic = crate::expression::differentiate(expression, "x", 1, &context)?;
    evaluate_number(&symbolic, &HashMap::from([("x".into(), x)]))
}

pub fn wirtinger_derivative(
    expression: &str,
    variable: &str,
    z: (f64, f64),
    context: &Context,
) -> Result<(f64, f64), String> {
    let normalized = crate::expression::input_identifier(variable)?;
    let variable = normalized.as_str();
    if !z.0.is_finite() || !z.1.is_finite() {
        return Err("complex evaluation point must be finite".into());
    }
    let compiled = compile(expression)?;
    let h = 1e-5 * (1.0 + z.0.abs().max(z.1.abs()));
    let samples = [
        z,
        (z.0 + h, z.1),
        (z.0 - h, z.1),
        (z.0, z.1 + h),
        (z.0, z.1 - h),
    ];
    if samples
        .iter()
        .any(|(x, y)| !x.is_finite() || !y.is_finite())
    {
        return Err("complex difference step overflowed".into());
    }
    let values = samples
        .iter()
        .map(|point| evaluate_complex(&compiled, variable, *point, context))
        .collect::<Result<Vec<_>, _>>()?;
    let (center, x_plus, x_minus, y_plus, y_minus) =
        (values[0], values[1], values[2], values[3], values[4]);
    let dx_plus = complex_scale(complex_sub(x_plus, center), 1.0 / h);
    let dx_minus = complex_scale(complex_sub(center, x_minus), 1.0 / h);
    let dy_plus = complex_scale(complex_sub(y_plus, center), 1.0 / h);
    let dy_minus = complex_scale(complex_sub(center, y_minus), 1.0 / h);
    for (positive, negative) in [(dx_plus, dx_minus), (dy_plus, dy_minus)] {
        if complex_norm(complex_sub(positive, negative))
            > 2e-3 * (1.0 + complex_norm(positive).max(complex_norm(negative)))
        {
            return Err("function is not differentiable at the requested complex point".into());
        }
    }
    let dx = complex_scale(complex_sub(x_plus, x_minus), 0.5 / h);
    let dy = complex_scale(complex_sub(y_plus, y_minus), 0.5 / h);

    let derivative = (0.5 * (dx.0 + dy.1), 0.5 * (dx.1 - dy.0));
    if !derivative.0.is_finite() || !derivative.1.is_finite() {
        return Err("complex derivative is non-finite".into());
    }
    if z.1.abs() <= 1e-12 * (1.0 + z.0.abs())
        && complex_norm(complex_sub(derivative, dx))
            > 2e-3 * (1.0 + complex_norm(derivative).max(complex_norm(dx)))
    {
        return Err("complex derivative does not match the real-axis derivative".into());
    }
    Ok(derivative)
}

fn evaluate_complex(
    expression: &crate::expression::CompiledExpression,
    variable: &str,
    z: (f64, f64),
    context: &Context,
) -> Result<(f64, f64), String> {
    let mut sample_context = context.clone();
    sample_context.complex_mode = true;
    sample_context
        .variables
        .insert(variable.to_string(), Value::Complex(z.0, z.1));
    match expression.evaluate(&sample_context)? {
        Value::Number(value) if value.is_finite() => Ok((value, 0.0)),
        Value::Complex(re, im) if re.is_finite() && im.is_finite() => Ok((re, im)),
        Value::Undefined => Err("expression is undefined at a complex sample".into()),
        Value::Number(_) | Value::Complex(_, _) => {
            Err("expression produced a non-finite complex sample".into())
        }
        _ => Err("complex derivative requires a numeric expression".into()),
    }
}

fn complex_sub(a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    (a.0 - b.0, a.1 - b.1)
}
fn complex_scale(a: (f64, f64), scale: f64) -> (f64, f64) {
    (a.0 * scale, a.1 * scale)
}
fn complex_norm(a: (f64, f64)) -> f64 {
    a.0.hypot(a.1)
}

pub fn integrate(expression: &str, interval: Interval, tolerance: f64) -> Result<f64, String> {
    crate::integration::integrate(
        expression,
        "x",
        (
            crate::integration::Bound::Finite(interval.start),
            crate::integration::Bound::Finite(interval.end),
        ),
        &Context::default(),
        crate::integration::IntegrationOptions {
            absolute_tolerance: tolerance,
            relative_tolerance: tolerance,
            ..Default::default()
        },
    )
    .map(|result| result.value)
}

pub fn roots(
    expression: &str,
    interval: Interval,
    options: RootOptions,
) -> Result<Vec<f64>, String> {
    let i = interval.validate()?;
    validate(options)?;
    let dx = (i.end - i.start) / (options.samples - 1) as f64;
    let mut found = vec![];
    let mut prev: Option<(f64, f64)> = None;
    let mut triples: std::collections::VecDeque<(f64, f64)> =
        std::collections::VecDeque::with_capacity(3);
    for k in 0..options.samples {
        let x = i.start + k as f64 * dx;
        let y = match f(expression, x) {
            Ok(y) => y,
            Err(_) => {
                prev = None;
                triples.clear();
                continue;
            }
        };
        if y == 0.0 {
            push_unique(&mut found, x, options.tolerance * 8.0);
        }
        triples.push_back((x, y));
        if triples.len() == 3 {
            let (left, middle, right) = (triples[0], triples[1], triples[2]);
            if middle.1.abs() < left.1.abs()
                && middle.1.abs() < right.1.abs()
                && left.1.signum() == middle.1.signum()
                && right.1.signum() == middle.1.signum()
            {
                'golden: {
                let (mut lo, mut hi) = (left.0, right.0);
                // Golden-section minimization recovers even-multiplicity roots
                // whose values touch zero without changing sign.
                let ratio = 0.6180339887498949;
                let (mut a, mut b) = (hi - ratio * (hi - lo), lo + ratio * (hi - lo));
                let (Ok(fa0), Ok(fb0)) = (f(expression, a), f(expression, b)) else {
                    break 'golden;
                };
                let (mut fa, mut fb) = (fa0.abs(), fb0.abs());
                for _ in 0..48 {
                    if fa < fb {
                        hi = b;
                        b = a;
                        fb = fa;
                        a = hi - ratio * (hi - lo);
                        let Ok(v) = f(expression, a) else { break 'golden };
                        fa = v.abs();
                    } else {
                        lo = a;
                        a = b;
                        fa = fb;
                        b = lo + ratio * (hi - lo);
                        let Ok(v) = f(expression, b) else { break 'golden };
                        fb = v.abs();
                    }
                }
                let candidate = (lo + hi) * 0.5;
                let scale = left.1.abs().max(right.1.abs());
                if f(expression, candidate).is_ok_and(|v| v.abs() <= scale * 1e-10) {
                    push_unique(&mut found, candidate, options.tolerance * 8.0);
                }
                }
            }
            triples.pop_front();
        }
        match prev {
            Some((px, py)) if py.signum() != y.signum() => {
                let bracket_scale = py.abs().max(y.abs());
                let (mut lo, mut hi, mut flo) = (px, x, py);
                let mut undefined = false;
                for _ in 0..MAX_ITER {
                    let mid = (lo + hi) / 2.0;
                    let Ok(fm) = f(expression, mid) else {
                        undefined = true;
                        break;
                    };
                    if (hi - lo).abs() <= options.tolerance * 1e-3 {
                        lo = mid;
                        hi = mid;
                        break;
                    }
                    if fm.signum() == flo.signum() {
                        lo = mid;
                        flo = fm
                    } else {
                        hi = mid
                    }
                }
                let candidate = (lo + hi) / 2.0;
                if !undefined
                    && f(expression, candidate).is_ok_and(|v| {
                        v.abs()
                            <= (options.tolerance * 32.0 * bracket_scale).max(1e-7 * bracket_scale)
                    })
                {
                    push_unique(&mut found, candidate, options.tolerance * 8.0);
                }
            }
            _ => {}
        }
        prev = Some((x, y));
    }
    found.sort_by(f64::total_cmp);
    Ok(found)
}
fn push_unique(xs: &mut Vec<f64>, x: f64, tol: f64) {
    if !xs.iter().any(|v| (*v - x).abs() <= tol) {
        xs.push(x)
    }
}

pub fn intersections(
    left: &str,
    right: &str,
    interval: Interval,
    options: RootOptions,
) -> Result<Vec<f64>, String> {
    let i = interval.validate()?;
    validate(options)?;
    let dx = (i.end - i.start) / (options.samples - 1) as f64;
    let mut found = vec![];
    let diff = |x: f64| -> Result<f64, String> { Ok(f(left, x)? - f(right, x)?) };
    let mut prev: Option<(f64, f64)> = None;
    for k in 0..options.samples {
        let x = i.start + k as f64 * dx;
        let y = match diff(x) {
            Ok(y) => y,
            Err(_) => {
                prev = None;
                continue;
            }
        };
        if y == 0.0 {
            push_unique(&mut found, x, options.tolerance * 8.0)
        }
        match prev {
            Some((px, py)) if py.signum() != y.signum() => {
                let bracket_scale = py.abs().max(y.abs());
                let function_scale = bracket_scale;
                let (mut lo, mut hi, mut fl) = (px, x, py);
                let mut undefined = false;
                for _ in 0..MAX_ITER {
                    let mid = (lo + hi) / 2.0;
                    let Ok(fm) = diff(mid) else {
                        undefined = true;
                        break;
                    };
                    if fm.abs() <= options.tolerance * function_scale
                        || (hi - lo).abs() <= options.tolerance * 1e-3
                    {
                        lo = mid;
                        hi = mid;
                        break;
                    }
                    if fm.signum() == fl.signum() {
                        lo = mid;
                        fl = fm
                    } else {
                        hi = mid
                    }
                }
                let candidate = (lo + hi) / 2.0;
                if !undefined
                    && diff(candidate).is_ok_and(|v| {
                        v.abs()
                            <= (options.tolerance * 32.0 * bracket_scale).max(1e-7 * bracket_scale)
                    })
                {
                    push_unique(&mut found, candidate, options.tolerance * 8.0)
                }
            }
            _ => {}
        }
        prev = Some((x, y));
    }
    found.sort_by(f64::total_cmp);
    Ok(found)
}

pub fn extrema(
    expression: &str,
    interval: Interval,
    options: RootOptions,
) -> Result<Vec<Extremum>, String> {
    let i = interval.validate()?;
    validate(options)?;
    let n = options.samples;
    let dx = (i.end - i.start) / (n - 1) as f64;
    let ys: Vec<Option<f64>> = (0..n)
        .map(|k| f(expression, i.start + k as f64 * dx).ok())
        .collect();
    let mut candidates = vec![];
    // One linear pass over runs of equal samples; each run is one candidate.
    let mut s = 1;
    while s < n - 1 {
        let Some(b) = ys[s] else {
            s += 1;
            continue;
        };
        let mut e = s;
        while e + 1 < n && ys[e + 1] == Some(b) {
            e += 1;
        }
        let (left, right) = (ys[s - 1], if e + 1 < n { ys[e + 1] } else { None });
        if e < n - 1
            && let (Some(l), Some(r)) = (left, right)
        {
            let is_min = l > b && r > b;
            let is_max = l < b && r < b;
            if is_min || is_max {
                let (refined_x, refined_y) = if s == e {
                    let denominator = l - 2.0 * b + r;
                    let offset = if denominator.abs() > f64::EPSILON {
                        (((l - r) / (2.0 * denominator)) * dx).clamp(-dx, dx)
                    } else {
                        0.0
                    };
                    let x = i.start + s as f64 * dx + offset;
                    (x, f(expression, x).unwrap_or(b))
                } else {
                    (i.start + (s + e) as f64 * 0.5 * dx, b)
                };
                candidates.push((
                    refined_x,
                    refined_y,
                    if is_min {
                        ExtremumKind::Minimum
                    } else {
                        ExtremumKind::Maximum
                    },
                ));
            }
        }
        s = e + 1;
    }
    let mut out = vec![];
    for (x, y, k) in candidates {
        if !out.iter().any(|e: &Extremum| (e.x - x).abs() <= dx) {
            out.push(Extremum { x, y, kind: k })
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn flat_extrema_collapse() {
        let o = RootOptions::default();
        let iv = Interval { start: -3.0, end: 3.0 };
        let r = extrema("max(0,x^2-1)", iv, o).unwrap();
        assert_eq!(r.len(), 1, "{r:?}");
        assert!(r[0].x.abs() < 0.05);
        assert!(extrema("5", iv, o).unwrap().is_empty());
    }
    #[test]
    fn roots_skip_bracket_whose_midpoint_is_a_pole() {
        let o = RootOptions { samples: 1000, ..RootOptions::default() };
        let r = roots("1/(x-500.5)", Interval { start: 0.0, end: 999.0 }, o);
        assert!(r.is_ok(), "{r:?}");
    }
    #[test]
    fn derivative_and_integral() {
        assert!((derivative("x^3", 2.0).unwrap() - 12.0).abs() < 1e-5);
        assert!(
            (integrate(
                "x^2",
                Interval {
                    start: 0.0,
                    end: 3.0
                },
                1e-10
            )
            .unwrap()
                - 9.0)
                .abs()
                < 1e-8
        )
    }
    #[test]
    fn finds_roots_and_intersections() {
        let o = RootOptions::default();
        assert_eq!(
            roots(
                "x^2-1",
                Interval {
                    start: -2.0,
                    end: 2.0
                },
                o
            )
            .unwrap()
            .len(),
            2
        );
        assert!(
            (integrate(
                "x",
                Interval {
                    start: 2.0,
                    end: 0.0
                },
                1e-10
            )
            .unwrap()
                + 2.0)
                .abs()
                < 1e-8
        );
        assert_eq!(
            intersections(
                "x^2",
                "1",
                Interval {
                    start: -2.0,
                    end: 2.0
                },
                o
            )
            .unwrap()
            .len(),
            2
        )
    }
    #[test]
    fn finds_extremum() {
        let xs = extrema(
            "(x-2)^2+1",
            Interval {
                start: 0.0,
                end: 4.0,
            },
            RootOptions::default(),
        )
        .unwrap();
        assert!(
            xs.iter()
                .any(|e| e.kind == ExtremumKind::Minimum && (e.x - 2.0).abs() < 0.01)
        );
    }

    #[test]
    fn roots_do_not_report_tangent_poles() {
        let xs = roots(
            "tan(x)",
            Interval {
                start: 1.0,
                end: 2.0,
            },
            RootOptions::default(),
        )
        .unwrap();
        assert!(xs.is_empty());
    }

    #[test]
    fn roots_are_scale_invariant_and_extrema_ignore_step_plateaus() {
        let interval = Interval {
            start: -1.0,
            end: 1.0,
        };
        assert!(
            roots("1e-14", interval, RootOptions::default())
                .unwrap()
                .is_empty()
        );
        let step = extrema("floor(x)", interval, RootOptions::default()).unwrap();
        assert!(step.is_empty(), "{step:?}");
        let tangent = roots("(x-0.123)^2*(x+0.3)", interval, RootOptions::default()).unwrap();
        assert!(
            tangent.iter().any(|x| (*x - 0.123).abs() < 1e-5),
            "{tangent:?}"
        );
        assert!(
            tangent.iter().any(|x| (*x + 0.3).abs() < 1e-5),
            "{tangent:?}"
        );
    }

    #[test]
    fn integration_has_a_hard_evaluation_budget() {
        let result = integrate(
            "sin(1000000*x)",
            Interval {
                start: 0.0,
                end: 1.0,
            },
            1e-15,
        );
        assert!(result.is_err());
    }

    #[test]
    fn wirtinger_derivative_covers_holomorphic_and_real_functions() {
        let context = Context::default();
        let square = wirtinger_derivative("z^2", "z", (1.0, 2.0), &context).unwrap();
        assert!((square.0 - 2.0).abs() < 1e-8);
        assert!((square.1 - 4.0).abs() < 1e-8);

        let real = wirtinger_derivative("real(z)", "z", (1.0, 2.0), &context).unwrap();
        assert!((real.0 - 0.5).abs() < 1e-8 && real.1.abs() < 1e-8);
        let conjugate = wirtinger_derivative("conj(z)", "z", (1.0, 2.0), &context).unwrap();
        assert!(conjugate.0.abs() < 1e-8 && conjugate.1.abs() < 1e-8);
        let imaginary = wirtinger_derivative("imag(z)", "z", (1.0, 2.0), &context).unwrap();
        assert!(imaginary.0.abs() < 1e-8);
        assert!((imaginary.1 + 0.5).abs() < 1e-8);
    }

    #[test]
    fn wirtinger_derivative_rejects_nondifferentiability_and_real_axis_mismatch() {
        let context = Context::default();
        assert!(
            wirtinger_derivative("abs(z)", "z", (0.0, 0.0), &context)
                .unwrap_err()
                .contains("not differentiable")
        );
        assert!(
            wirtinger_derivative("conj(z)", "z", (1.0, 0.0), &context)
                .unwrap_err()
                .contains("real-axis")
        );
        assert!(wirtinger_derivative("z^2", "z", (f64::NAN, 0.0), &context).is_err());
    }
}
