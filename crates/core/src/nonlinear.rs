use crate::expression::{CompiledExpression, Context, FastProgram, Value, compile};
use crate::statistics::{StatsError, StatsResult};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NonlinearParameter {
    pub name: String,
    pub value: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NonlinearParameterBounds {
    pub name: String,
    pub lower: Option<f64>,
    pub upper: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NonlinearFitOptions {
    #[serde(default)]
    pub bounds: Vec<NonlinearParameterBounds>,

    #[serde(default)]
    pub multistarts: Vec<Vec<NonlinearParameter>>,
    #[serde(default = "default_max_iterations")]
    pub max_iterations: usize,
}
fn default_max_iterations() -> usize {
    200
}
impl Default for NonlinearFitOptions {
    fn default() -> Self {
        Self {
            bounds: Vec::new(),
            multistarts: Vec::new(),
            max_iterations: 200,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NonlinearRegressionResult {
    pub expression: String,
    pub parameters: Vec<NonlinearParameter>,
    pub predictions: Vec<f64>,
    pub residuals: Vec<f64>,
    pub r_squared: f64,
    pub sum_squared_residuals: f64,
    pub rmse: f64,
    pub sample_count: usize,
    pub iterations: usize,
    pub converged: bool,
}

pub fn fit_nonlinear(
    expression: &str,
    x: &[f64],
    y: &[f64],
    initial: &[NonlinearParameter],
) -> StatsResult<NonlinearRegressionResult> {
    fit_nonlinear_with_options(expression, x, y, initial, &NonlinearFitOptions::default())
}

pub fn fit_nonlinear_with_options(
    expression: &str,
    x: &[f64],
    y: &[f64],
    initial: &[NonlinearParameter],
    options: &NonlinearFitOptions,
) -> StatsResult<NonlinearRegressionResult> {
    fit_nonlinear_with_context(expression, x, y, initial, options, &Context::default())
}

pub fn fit_nonlinear_with_context(
    expression: &str,
    x: &[f64],
    y: &[f64],
    initial: &[NonlinearParameter],
    options: &NonlinearFitOptions,
    context: &Context,
) -> StatsResult<NonlinearRegressionResult> {
    if options.max_iterations == 0
        || options.max_iterations > 200
        || options.multistarts.len() > 16
        || options.bounds.len() > 32
        || initial.len() > 32
        || options.multistarts.iter().any(|start| start.len() > 32)
    {
        return Err(invalid(
            "nonlinear options allow 1..=200 iterations, 32 parameters/bounds and at most 16 additional starts",
        ));
    }
    if initial.is_empty() {
        return Err(invalid("at least one initial parameter set is required"));
    }
    for start in &options.multistarts {
        if start.len() != initial.len()
            || start.iter().zip(initial).any(|(candidate, original)| {
                candidate.name != original.name || !candidate.value.is_finite()
            })
        {
            return Err(invalid(
                "multistart parameter sets must match the initial names and order",
            ));
        }
    }
    let mut best: Option<NonlinearRegressionResult> = None;
    let mut last_error = None;
    for start in std::iter::once(initial).chain(options.multistarts.iter().map(Vec::as_slice)) {
        match fit_nonlinear_once(expression, x, y, start, options, context) {
            Ok(candidate) => {
                if best.as_ref().is_none_or(|b| {
                    (candidate.converged && !b.converged)
                        || (candidate.converged == b.converged
                            && candidate.sum_squared_residuals < b.sum_squared_residuals)
                }) {
                    best = Some(candidate);
                }
            }
            Err(error) => last_error = Some(error),
        }
    }
    best.ok_or_else(|| {
        last_error.unwrap_or_else(|| invalid("no nonlinear initial parameter set was supplied"))
    })
}

fn fit_nonlinear_once(
    expression: &str,
    x: &[f64],
    y: &[f64],
    initial: &[NonlinearParameter],
    options: &NonlinearFitOptions,
    context: &Context,
) -> StatsResult<NonlinearRegressionResult> {
    if x.is_empty() || y.is_empty() {
        return Err(StatsError::EmptyData);
    }
    if x.len() != y.len() {
        return Err(StatsError::LengthMismatch);
    }
    if x.len() > 10_000
        || initial.is_empty()
        || initial.len() > 32
        || x.len().saturating_mul(initial.len()) > 2_000
    {
        return Err(invalid(
            "nonlinear fitting supports 1-32 parameters, 10,000 observations, and at most 2,000 observation-parameter pairs",
        ));
    }
    if x.len() < initial.len() {
        return Err(invalid("need at least as many observations as parameters"));
    }
    if x.len()
        .saturating_mul(initial.len())
        .saturating_mul(options.max_iterations)
        .saturating_mul(options.multistarts.len() + 1)
        > 2_000_000
    {
        return Err(invalid(
            "nonlinear total fitting work exceeds 2,000,000 observation-parameter-iterations",
        ));
    }
    if x.iter().chain(y).any(|v| !v.is_finite()) {
        return Err(StatsError::NonFiniteInput);
    }
    let mut names = HashMap::new();
    for (i, p) in initial.iter().enumerate() {
        if p.name.is_empty()
            || p.name == "x"
            || !p.name.chars().enumerate().all(|(j, c)| {
                if j == 0 {
                    c.is_ascii_alphabetic() || c == '_'
                } else {
                    c.is_ascii_alphanumeric() || c == '_'
                }
            })
        {
            return Err(invalid("parameter names must be identifiers other than x"));
        }
        if !p.value.is_finite() {
            return Err(StatsError::NonFiniteInput);
        }
        if names.insert(p.name.clone(), i).is_some() {
            return Err(invalid("parameter names must be unique"));
        }
    }
    for b in &options.bounds {
        if !names.contains_key(&b.name)
            || b.lower.is_some_and(|v| !v.is_finite())
            || b.upper.is_some_and(|v| !v.is_finite())
            || b.lower.zip(b.upper).is_some_and(|(l, u)| l > u)
        {
            return Err(invalid(
                "bounds must reference fitted parameters with finite ordered endpoints",
            ));
        }
    }
    let mut bounded_names = HashMap::new();
    for (index, bound) in options.bounds.iter().enumerate() {
        if bounded_names.insert(bound.name.as_str(), index).is_some() {
            return Err(invalid("each parameter may have at most one bounds entry"));
        }
    }
    for start in &options.multistarts {
        if start.len() != initial.len()
            || start
                .iter()
                .zip(initial)
                .any(|(a, b)| a.name != b.name || !a.value.is_finite())
        {
            return Err(invalid(
                "multistart parameter sets must match the initial names and order",
            ));
        }
    }

    let compiled = compile(expression).map_err(|_| invalid("invalid nonlinear expression"))?;
    let clamp = |name: &str, value: f64| -> f64 {
        let bound = options.bounds.iter().find(|b| b.name == name);
        let lower = bound.and_then(|b| b.lower).map_or(value, |v| value.max(v));
        bound.and_then(|b| b.upper).map_or(lower, |v| lower.min(v))
    };
    let mut values: Vec<f64> = initial.iter().map(|p| clamp(&p.name, p.value)).collect();
    let mut predictions = predict_values(&compiled, x, initial, &values, context)?;
    let mut current_sse = sse(y, &predictions)?;
    let sse_floor = 1e-24 * y.iter().map(|v| v * v).sum::<f64>();
    let mut damping = 1e-3;
    let mut converged = false;
    let mut iterations = 0;
    for iteration in 0..options.max_iterations {
        iterations = iteration + 1;
        if current_sse <= sse_floor {
            converged = true;
            break;
        }
        let jacobian = jacobian(
            &compiled,
            x,
            initial,
            &values,
            &predictions,
            &options.bounds,
            context,
        )?;
        let m = values.len();
        let residuals: Vec<f64> = y.iter().zip(&predictions).map(|(a, b)| a - b).collect();
        let mut a = vec![vec![0.0; m]; m];
        let mut g = vec![0.0; m];
        for r in 0..m {
            for row in 0..x.len() {
                g[r] += jacobian[row][r] * residuals[row];
            }
            for c in 0..m {
                for row in &jacobian {
                    a[r][c] += row[r] * row[c];
                }
            }
        }
        // A parameter pinned at a bound whose gradient pushes outward cannot move.
        let free: Vec<usize> = (0..m)
            .filter(|&r| {
                let v = values[r];
                clamp(&initial[r].name, v + g[r].signum() * (v.abs() + 1.0)) != v
            })
            .collect();
        let free_gradient = free.iter().map(|&r| g[r].abs()).fold(0.0, f64::max);
        // The gradient alone is small for small data wherever the fit stands, so
        // the residual must also be nearly orthogonal to every free column.
        let stationary = free
            .iter()
            .all(|&r| g[r].abs() <= 1e-6 * a[r][r].sqrt() * current_sse.sqrt());
        if stationary && free_gradient <= 1e-10 * (1.0 + current_sse.sqrt()) {
            converged = true;
            break;
        }
        let mut accepted = false;
        for _ in 0..8 {
            // Scaled to a unit diagonal, so that parameters and data of any
            // magnitude are damped and pivoted alike.
            let unit: Vec<f64> = (0..m)
                .map(|i| if a[i][i] > 0.0 { a[i][i].sqrt() } else { 1.0 })
                .collect();
            let mut system = a.clone();
            for i in 0..m {
                for j in 0..m {
                    system[i][j] /= unit[i] * unit[j];
                }
                system[i][i] += damping;
            }
            let right = g.iter().zip(&unit).map(|(g, d)| g / d).collect();
            let Some(mut delta) = solve(system, right) else {
                damping *= 10.0;
                continue;
            };
            for (step, d) in delta.iter_mut().zip(&unit) {
                *step /= d;
            }
            let candidate: Vec<f64> = initial
                .iter()
                .zip(values.iter().zip(&delta))
                .map(|(p, (v, d))| clamp(&p.name, v + d))
                .collect();
            if candidate.iter().any(|v| !v.is_finite()) {
                damping *= 10.0;
                continue;
            }
            let candidate_predictions =
                match predict_values(&compiled, x, initial, &candidate, context) {
                    Ok(v) => v,
                    Err(_) => {
                        damping *= 10.0;
                        continue;
                    }
                };
            let candidate_sse = sse(y, &candidate_predictions)?;
            if candidate_sse < current_sse {
                let settled = candidate
                    .iter()
                    .zip(&values)
                    .all(|(c, v)| (c - v).abs() <= 1e-9 * c.abs().max(v.abs()));
                values = candidate;
                predictions = candidate_predictions;
                current_sse = candidate_sse;
                damping = (damping / 3.0).max(1e-15);
                accepted = true;
                if settled || current_sse <= sse_floor {
                    converged = true;
                }
                break;
            }
            damping *= 10.0;
        }
        // No step improves on a stationary point.
        converged |= !accepted && stationary;
        if converged {
            break;
        }
        if !accepted && damping > 1e20 {
            break;
        }
    }
    let residuals: Vec<f64> = y.iter().zip(&predictions).map(|(a, b)| a - b).collect();
    let (r_squared, rmse, sum_squared_residuals) = crate::regression::fit_metrics(y, &residuals);
    let parameters = initial
        .iter()
        .zip(values)
        .map(|(p, value)| NonlinearParameter {
            name: p.name.clone(),
            value,
        })
        .collect();
    if !r_squared.is_finite() || !rmse.is_finite() {
        return Err(StatsError::NumericalFailure);
    }
    Ok(NonlinearRegressionResult {
        expression: expression.to_string(),
        parameters,
        predictions,
        residuals,
        r_squared,
        sum_squared_residuals,
        rmse,
        sample_count: x.len(),
        iterations,
        converged,
    })
}

/// Validates the parameters once and returns a context they are bound in, so a
/// batch of evaluations only has to update `x`.
fn prepare_context(
    parameters: &[NonlinearParameter],
    base_context: &Context,
) -> StatsResult<Context> {
    let mut context = base_context.clone();
    context.variables.insert("x".into(), Value::Number(0.0));
    for p in parameters {
        if !p.value.is_finite() || p.name == "x" || base_context.variables.contains_key(&p.name) {
            return Err(invalid("malformed nonlinear parameters"));
        }
        if context
            .variables
            .insert(p.name.clone(), Value::Number(p.value))
            .is_some()
        {
            return Err(invalid("malformed nonlinear parameters"));
        }
    }
    Ok(context)
}

fn eval_with(expression: &CompiledExpression, context: &mut Context, x: f64) -> StatsResult<f64> {
    match context.variables.get_mut("x") {
        Some(slot) => *slot = Value::Number(x),
        None => {
            context.variables.insert("x".into(), Value::Number(x));
        }
    }
    expression
        .evaluate(context)
        .map_err(|_| invalid("expression could not be evaluated with the supplied variables"))?
        .as_number()
        .map_err(|_| invalid("regression expression must return a number"))
}

fn predict_values(
    expression: &CompiledExpression,
    x: &[f64],
    initial: &[NonlinearParameter],
    values: &[f64],
    context: &Context,
) -> StatsResult<Vec<f64>> {
    let parameters: Vec<NonlinearParameter> = initial
        .iter()
        .zip(values)
        .map(|(p, v)| NonlinearParameter {
            name: p.name.clone(),
            value: *v,
        })
        .collect();
    let mut bound = prepare_context(&parameters, context)?;
    // Parameters remain fixed within a prediction batch. Lower once, then run
    // every observation without rebuilding interpreter state or binding maps.
    let fast = FastProgram::compile(expression, &["x"], &[], &bound).filter(|p| !p.is_bool());
    let mut scratch = fast
        .as_ref()
        .map(|p| vec![0.0; p.scratch_len()])
        .unwrap_or_default();
    let out: Vec<f64> = x
        .iter()
        .map(|v| match &fast {
            Some(program) => match program.eval_with_scratch(&[*v], &mut scratch) {
                Some(value) => Ok(value),
                // Preserve the interpreter's domain/type diagnostic on failed
                // samples; successful prediction batches stay on the fast path.
                None => eval_with(expression, &mut bound, *v),
            },
            None => eval_with(expression, &mut bound, *v),
        })
        .collect::<StatsResult<_>>()?;
    if out.iter().any(|v| !v.is_finite()) {
        return Err(StatsError::NumericalFailure);
    }
    Ok(out)
}

/// Evaluates `expression` at each `x` with the named parameters bound to
/// `values`. Fails if any prediction is undefined or non-finite.
pub(crate) fn predict_expression(
    expression: &str,
    x: &[f64],
    names: &[String],
    values: &[f64],
    context: &Context,
) -> StatsResult<Vec<f64>> {
    let compiled = compile(expression).map_err(|_| invalid("invalid nonlinear expression"))?;
    let initial: Vec<NonlinearParameter> = names
        .iter()
        .map(|name| NonlinearParameter {
            name: name.clone(),
            value: 0.0,
        })
        .collect();
    predict_values(&compiled, x, &initial, values, context)
}
fn sse(y: &[f64], predictions: &[f64]) -> StatsResult<f64> {
    let value = y
        .iter()
        .zip(predictions)
        .map(|(a, b)| (a - b).powi(2))
        .sum::<f64>();
    if value.is_finite() {
        Ok(value)
    } else {
        Err(StatsError::NumericalFailure)
    }
}
fn jacobian(
    expression: &CompiledExpression,
    x: &[f64],
    initial: &[NonlinearParameter],
    values: &[f64],
    base: &[f64],
    bounds: &[NonlinearParameterBounds],
    context: &Context,
) -> StatsResult<Vec<Vec<f64>>> {
    let mut columns = vec![vec![0.0; x.len()]; values.len()];
    for p in 0..values.len() {
        let h = f64::EPSILON.sqrt() * (values[p].abs() + 1.0);
        let mut plus = values.to_vec();
        let mut minus = values.to_vec();
        let bound = bounds.iter().find(|bound| bound.name == initial[p].name);
        plus[p] = bound
            .and_then(|bound| bound.upper)
            .map_or(values[p] + h, |upper| (values[p] + h).min(upper));
        minus[p] = bound
            .and_then(|bound| bound.lower)
            .map_or(values[p] - h, |lower| (values[p] - h).max(lower));
        let forward_step = plus[p] - values[p];
        let backward_step = values[p] - minus[p];
        let plus_result = predict_values(expression, x, initial, &plus, context);
        let minus_result = predict_values(expression, x, initial, &minus, context);
        match (plus_result, minus_result) {
            (Ok(a), Ok(b)) => {
                for i in 0..x.len() {
                    columns[p][i] = if forward_step > 0.0 && backward_step > 0.0 {
                        (a[i] - b[i]) / (forward_step + backward_step)
                    } else if forward_step > 0.0 {
                        (a[i] - base[i]) / forward_step
                    } else if backward_step > 0.0 {
                        (base[i] - b[i]) / backward_step
                    } else {
                        0.0
                    };
                }
            }
            (Ok(a), Err(_)) => {
                for (out, (a, base)) in columns[p].iter_mut().zip(a.iter().zip(base)) {
                    *out = if forward_step > 0.0 {
                        (a - base) / forward_step
                    } else {
                        0.0
                    }
                }
            }
            (Err(_), Ok(b)) => {
                for (out, (base, b)) in columns[p].iter_mut().zip(base.iter().zip(&b)) {
                    *out = if backward_step > 0.0 {
                        (base - b) / backward_step
                    } else {
                        0.0
                    }
                }
            }
            _ => return Err(invalid("could not estimate expression derivative")),
        }
    }
    Ok((0..x.len())
        .map(|i| columns.iter().map(|c| c[i]).collect())
        .collect())
}

#[allow(clippy::needless_range_loop)]
fn solve(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Option<Vec<f64>> {
    let n = b.len();
    for col in 0..n {
        let pivot = (col..n).max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))?;
        if !a[pivot][col].is_finite() || a[pivot][col].abs() < 1e-30 {
            return None;
        }
        a.swap(col, pivot);
        b.swap(col, pivot);
        let d = a[col][col];
        for j in col..n {
            a[col][j] /= d
        }
        b[col] /= d;
        for i in 0..n {
            if i != col {
                let f = a[i][col];
                for j in col..n {
                    a[i][j] -= f * a[col][j]
                }
                b[i] -= f * b[col]
            }
        }
    }
    if b.iter().all(|v| v.is_finite()) {
        Some(b)
    } else {
        None
    }
}
fn invalid(message: &str) -> StatsError {
    StatsError::InvalidParameter(message.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fits_exponential() {
        let x = [0., 1., 2., 3.];
        let y = [
            2.,
            2. * std::f64::consts::E,
            2. * std::f64::consts::E.powi(2),
            2. * std::f64::consts::E.powi(3),
        ];
        let initial = [
            NonlinearParameter {
                name: "a".into(),
                value: 1.,
            },
            NonlinearParameter {
                name: "b".into(),
                value: 0.5,
            },
        ];
        let r = fit_nonlinear("a*exp(b*x)", &x, &y, &initial).unwrap();
        assert!(r.converged);
        assert!((r.parameters[0].value - 2.).abs() < 1e-5);
        assert!((r.parameters[1].value - 1.).abs() < 1e-5);
    }
    #[test]
    fn fitting_uses_caller_variables_and_functions() {
        let mut context = Context::default();
        context
            .variables
            .insert("offset".into(), Value::Number(5.0));
        context.functions.insert(
            "shift".into(),
            crate::expression::FunctionDef {
                parameters: vec!["t".into()],
                body: "t+offset".into(),
            },
        );
        let fitted = fit_nonlinear_with_context(
            "a*x+shift(0)",
            &[0.0, 1.0, 2.0, 3.0],
            &[5.0, 7.0, 9.0, 11.0],
            &[NonlinearParameter {
                name: "a".into(),
                value: 1.0,
            }],
            &NonlinearFitOptions::default(),
            &context,
        )
        .unwrap();
        assert!((fitted.parameters[0].value - 2.0).abs() < 1e-7);
        assert!(fitted.sum_squared_residuals < 1e-12);
    }
    #[test]
    fn rejects_invalid_inputs() {
        let p = [NonlinearParameter {
            name: "a".into(),
            value: 1.,
        }];
        assert!(fit_nonlinear("a*x", &[1.], &[], &p).is_err());
        assert!(fit_nonlinear("a*x", &[1.], &[2.], &[p[0].clone(), p[0].clone()]).is_err());
        assert!(
            fit_nonlinear(
                "a*x",
                &[1.],
                &[2.],
                &[NonlinearParameter {
                    name: "a".into(),
                    value: f64::NAN
                }]
            )
            .is_err()
        );
    }
    #[test]
    fn bounds_and_multistart_are_honored() {
        let initial = [NonlinearParameter {
            name: "a".into(),
            value: 1.0,
        }];
        let options = NonlinearFitOptions {
            bounds: vec![NonlinearParameterBounds {
                name: "a".into(),
                lower: Some(0.0),
                upper: Some(2.0),
            }],
            multistarts: vec![vec![NonlinearParameter {
                name: "a".into(),
                value: 0.1,
            }]],
            max_iterations: 80,
        };
        let result = fit_nonlinear_with_options(
            "a*x",
            &[1.0, 2.0, 3.0],
            &[3.0, 6.0, 9.0],
            &initial,
            &options,
        )
        .unwrap();
        assert!((result.parameters[0].value - 2.0).abs() < 1e-5);
        let constrained = NonlinearFitOptions {
            bounds: vec![NonlinearParameterBounds {
                name: "a".into(),
                lower: Some(0.0),
                upper: Some(1.0),
            }],
            ..options
        };
        let result =
            fit_nonlinear_with_options("a*x", &[1.0, 2.0], &[3.0, 6.0], &initial, &constrained)
                .unwrap();
        assert!(result.parameters[0].value <= 1.0);
    }

    #[test]
    fn failed_multistart_does_not_discard_a_valid_fit() {
        let options = NonlinearFitOptions {
            multistarts: vec![vec![NonlinearParameter {
                name: "a".into(),
                value: 1.0,
            }]],
            ..NonlinearFitOptions::default()
        };
        let result = fit_nonlinear_with_options(
            "ln(a)+b*x",
            &[0.0, 1.0, 2.0],
            &[0.0, 1.0, 2.0],
            &[
                NonlinearParameter {
                    name: "a".into(),
                    value: -1.0,
                },
                NonlinearParameter {
                    name: "b".into(),
                    value: 0.0,
                },
            ],
            &NonlinearFitOptions {
                multistarts: vec![vec![
                    NonlinearParameter {
                        name: "a".into(),
                        value: 1.0,
                    },
                    NonlinearParameter {
                        name: "b".into(),
                        value: 0.0,
                    },
                ]],
                ..options
            },
        )
        .unwrap();
        assert!(result.sum_squared_residuals < 1e-12);
        assert!(result.converged);
    }
}
