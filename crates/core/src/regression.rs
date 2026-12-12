use crate::statistics::{StatsError, StatsResult};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RegressionModel {
    Linear,
    Polynomial { degree: usize },
    Exponential,
    Logarithmic,
    Power,
    Logistic,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RegressionResult {
    pub model: RegressionModel,

    pub coefficients: Vec<f64>,

    pub normalized_coefficients: Vec<f64>,
    pub predictions: Vec<f64>,
    pub residuals: Vec<f64>,
    pub r_squared: f64,
    pub correlation_r: Option<f64>,
    pub sum_squared_residuals: f64,
    pub rmse: f64,
    pub sample_count: usize,
    pub predictor_center: f64,
    pub predictor_scale: f64,

    #[serde(default = "positive_one")]
    pub amplitude_sign: f64,
}

pub fn fit(model: RegressionModel, x: &[f64], y: &[f64]) -> StatsResult<RegressionResult> {
    if x.is_empty() || y.is_empty() {
        return Err(StatsError::EmptyData);
    }
    if x.len() != y.len() {
        return Err(StatsError::LengthMismatch);
    }
    if x.iter().chain(y).any(|v| !v.is_finite()) {
        return Err(StatsError::NonFiniteInput);
    }
    if x.len() > 10_000 {
        return Err(invalid("regression supports at most 10,000 observations"));
    }
    let (tx, ty) = match model {
        RegressionModel::Exponential => {
            if y.iter().any(|v| *v <= 0.0) {
                return Err(invalid("exponential regression requires y > 0"));
            }
            (x.to_vec(), y.iter().map(|v| v.ln()).collect())
        }
        RegressionModel::Logarithmic => {
            if x.iter().any(|v| *v <= 0.0) {
                return Err(invalid("logarithmic regression requires x > 0"));
            }
            (x.iter().map(|v| v.ln()).collect(), y.to_vec())
        }
        RegressionModel::Power => {
            if x.iter().any(|v| *v <= 0.0) || y.iter().any(|v| *v <= 0.0) {
                return Err(invalid("power regression requires x > 0 and y > 0"));
            }
            (
                x.iter().map(|v| v.ln()).collect(),
                y.iter().map(|v| v.ln()).collect(),
            )
        }
        RegressionModel::Logistic => {
            if y.iter().any(|v| *v <= 0.0 || *v >= 1.0) {
                return Err(invalid("logistic regression requires 0 < y < 1"));
            }
            (x.to_vec(), y.iter().map(|v| (v / (1.0 - v)).ln()).collect())
        }
        _ => (x.to_vec(), y.to_vec()),
    };
    let degree = match model {
        RegressionModel::Polynomial { degree } => degree,
        _ => 1,
    };
    if degree > 12 {
        return Err(invalid("polynomial degree is limited to 12"));
    }
    if x.len() < degree + 1 {
        return Err(invalid("not enough observations for the requested model"));
    }
    let min = tx.iter().copied().fold(f64::INFINITY, f64::min);
    let max = tx.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let predictor_center = min / 2.0 + max / 2.0;
    let spread = tx
        .iter()
        .map(|v| (v - predictor_center).abs())
        .fold(0.0, f64::max);
    let predictor_scale = if spread == 0.0 { 1.0 } else { spread };
    if !predictor_center.is_finite() || !predictor_scale.is_finite() {
        return Err(StatsError::NumericalFailure);
    }
    let normalized_x: Vec<f64> = tx
        .iter()
        .map(|v| (v - predictor_center) / predictor_scale)
        .collect();
    let normalized_coefficients = least_squares(&normalized_x, &ty, degree)?;
    let coefficients =
        denormalize_coefficients(&normalized_coefficients, predictor_center, predictor_scale)?;
    let predictions: Vec<f64> = x
        .iter()
        .map(|&v| {
            predict_with(
                model,
                &normalized_coefficients,
                v,
                predictor_center,
                predictor_scale,
            )
        })
        .collect();
    if predictions.iter().any(|v| !v.is_finite()) {
        return Err(StatsError::NumericalFailure);
    }
    let residuals: Vec<f64> = y.iter().zip(&predictions).map(|(a, b)| a - b).collect();
    let (r_squared, rmse, ss_res) = fit_metrics(y, &residuals);
    if !ss_res.is_finite() {
        return Err(StatsError::NumericalFailure);
    }
    let correlation_r = if matches!(model, RegressionModel::Linear) {
        Some(if coefficients[1] < 0.0 {
            -r_squared.max(0.0).sqrt()
        } else if coefficients[1] > 0.0 {
            r_squared.max(0.0).sqrt()
        } else {
            0.0
        })
    } else {
        None
    };
    if !r_squared.is_finite() || !rmse.is_finite() || correlation_r.is_some_and(|v| !v.is_finite())
    {
        return Err(StatsError::NumericalFailure);
    }
    Ok(RegressionResult {
        model,
        coefficients,
        normalized_coefficients,
        predictions,
        residuals,
        r_squared,
        correlation_r,
        sum_squared_residuals: ss_res,
        rmse,
        sample_count: x.len(),
        predictor_center,
        predictor_scale,
        amplitude_sign: 1.0,
    })
}

pub fn fit_with_log_mode(
    model: RegressionModel,
    x: &[f64],
    y: &[f64],
    log_mode: bool,
) -> StatsResult<RegressionResult> {
    if !matches!(model, RegressionModel::Exponential | RegressionModel::Power) {
        return fit(model, x, y);
    }
    if log_mode {
        let mut result = fit(model, x, y)?;
        let transformed_y: Vec<f64> = y.iter().map(|v| v.ln()).collect();
        let mean = transformed_y.iter().sum::<f64>() / transformed_y.len() as f64;
        let total = transformed_y
            .iter()
            .map(|v| (v - mean).powi(2))
            .sum::<f64>();
        let transformed_predictions = x
            .iter()
            .map(|&value| {
                let z =
                    (predictor(model, value) - result.predictor_center) / result.predictor_scale;
                result.normalized_coefficients[0] + result.normalized_coefficients[1] * z
            })
            .collect::<Vec<_>>();
        let residual = transformed_y
            .iter()
            .zip(&transformed_predictions)
            .map(|(observed, prediction)| (observed - prediction).powi(2))
            .sum::<f64>();
        result.r_squared = if total == 0.0 {
            if residual == 0.0 { 1.0 } else { 0.0 }
        } else {
            1.0 - residual / total
        };
        if !result.r_squared.is_finite() {
            return Err(StatsError::NumericalFailure);
        }
        let slope = result.normalized_coefficients[1];
        result.correlation_r = Some(if slope < 0.0 {
            -result.r_squared.max(0.0).sqrt()
        } else if slope > 0.0 {
            result.r_squared.max(0.0).sqrt()
        } else {
            0.0
        });
        return Ok(result);
    }
    if x.is_empty() || x.len() != y.len() {
        return if x.is_empty() || y.is_empty() {
            Err(StatsError::EmptyData)
        } else {
            Err(StatsError::LengthMismatch)
        };
    }
    if x.iter().chain(y).any(|v| !v.is_finite()) {
        return Err(StatsError::NonFiniteInput);
    }
    if matches!(model, RegressionModel::Power) && x.iter().any(|v| *v <= 0.0) {
        return Err(invalid("power regression requires x > 0"));
    }
    if x.len() < 2 {
        return Err(invalid("not enough observations for the requested model"));
    }

    let same_sign_nonzero = y.iter().all(|v| *v > 0.0) || y.iter().all(|v| *v < 0.0);
    let (a, b) = if same_sign_nonzero {
        let sign = y[0].signum();
        let absolute_y: Vec<f64> = y.iter().map(|v| v.abs()).collect();
        let initial_fit = fit(model, x, &absolute_y)?;
        (
            sign * initial_fit.coefficients[0].exp(),
            initial_fit.coefficients[1],
        )
    } else {
        let mean_y = crate::statistics::mean(y)?;
        let max_abs = y.iter().map(|v| v.abs()).fold(0.0, f64::max);
        let a = if mean_y.abs() > f64::EPSILON * max_abs {
            mean_y
        } else {
            max_abs.copysign(y.iter().copied().find(|v| *v != 0.0).unwrap_or(1.0))
        };
        (a, 0.0)
    };
    if !a.is_finite() || a == 0.0 || !b.is_finite() {
        return Err(StatsError::NumericalFailure);
    }
    let expression = match model {
        RegressionModel::Exponential => "a*exp(b*x)",
        RegressionModel::Power => "a*x^b",
        _ => unreachable!(),
    };
    let fitted = crate::nonlinear::fit_nonlinear(
        expression,
        x,
        y,
        &[
            crate::nonlinear::NonlinearParameter {
                name: "a".into(),
                value: a,
            },
            crate::nonlinear::NonlinearParameter {
                name: "b".into(),
                value: b,
            },
        ],
    )?;
    let predictor_values: Vec<f64> = x.iter().map(|&v| predictor(model, v)).collect();
    let min_predictor = predictor_values
        .iter()
        .copied()
        .fold(f64::INFINITY, f64::min);
    let max_predictor = predictor_values
        .iter()
        .copied()
        .fold(f64::NEG_INFINITY, f64::max);
    let center = min_predictor / 2.0 + max_predictor / 2.0;
    let scale = predictor_values
        .iter()
        .map(|v| (v - center).abs())
        .fold(0.0, f64::max)
        .max(1.0);
    let fitted_a = fitted.parameters[0].value;
    let fitted_b = fitted.parameters[1].value;
    if fitted_a == 0.0 || !fitted_a.is_finite() {
        return Err(StatsError::NumericalFailure);
    }
    let amplitude_sign = fitted_a.signum();
    let normalized_coefficients = vec![fitted_a.abs().ln() + fitted_b * center, fitted_b * scale];
    let coefficients = denormalize_coefficients(&normalized_coefficients, center, scale)?;
    let residuals: Vec<f64> = y
        .iter()
        .zip(&fitted.predictions)
        .map(|(u, v)| u - v)
        .collect();
    let (r_squared, rmse, ss_res) = fit_metrics(y, &residuals);
    if !r_squared.is_finite() || !rmse.is_finite() || !ss_res.is_finite() {
        return Err(StatsError::NumericalFailure);
    }
    Ok(RegressionResult {
        model,
        coefficients,
        normalized_coefficients,
        predictions: fitted.predictions,
        residuals,
        r_squared,
        correlation_r: None,
        sum_squared_residuals: ss_res,
        rmse,
        sample_count: x.len(),
        predictor_center: center,
        predictor_scale: scale,
        amplitude_sign,
    })
}

/// R² and RMSE can remain representable even when their squared terms underflow.
pub(crate) fn fit_metrics(y: &[f64], residuals: &[f64]) -> (f64, f64, f64) {
    let min = y.iter().copied().fold(f64::INFINITY, f64::min);
    let max = y.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let center = min / 2.0 + max / 2.0;
    let scale = y
        .iter()
        .map(|v| (v - center).abs())
        .chain(residuals.iter().map(|v| v.abs()))
        .fold(0.0, f64::max);
    if scale == 0.0 {
        return (1.0, 0.0, 0.0);
    }
    let count = y.len() as f64;
    let mean = y.iter().map(|v| (v - center) / scale).sum::<f64>() / count;
    let total = y
        .iter()
        .map(|v| ((v - center) / scale - mean).powi(2))
        .sum::<f64>();
    let residual = residuals.iter().map(|v| (v / scale).powi(2)).sum::<f64>();
    let r_squared = if min == max {
        if residual == 0.0 { 1.0 } else { 0.0 }
    } else {
        1.0 - residual / total
    };
    let rmse = (residual / count).sqrt() * scale;
    (r_squared, rmse, (residual.sqrt() * scale).powi(2))
}

pub fn predict(result: &RegressionResult, x: f64) -> StatsResult<f64> {
    if !x.is_finite() {
        return Err(StatsError::NonFiniteInput);
    }
    let expected = match result.model {
        RegressionModel::Polynomial { degree } if degree <= 12 => degree + 1,
        RegressionModel::Polynomial { .. } => {
            return Err(invalid("polynomial degree is limited to 12"));
        }
        _ => 2,
    };
    if result.coefficients.len() != expected
        || result.coefficients.iter().any(|v| !v.is_finite())
        || result.normalized_coefficients.len() != expected
        || result
            .normalized_coefficients
            .iter()
            .any(|v| !v.is_finite())
        || !result.predictor_center.is_finite()
        || !result.predictor_scale.is_finite()
        || result.predictor_scale <= 0.0
        || (result.amplitude_sign != -1.0 && result.amplitude_sign != 1.0)
    {
        return Err(invalid("malformed regression result"));
    }
    if matches!(
        result.model,
        RegressionModel::Logarithmic | RegressionModel::Power
    ) && x <= 0.0
    {
        return Err(invalid("this regression model requires x > 0"));
    }
    let value = result.amplitude_sign
        * predict_with(
            result.model,
            &result.normalized_coefficients,
            x,
            result.predictor_center,
            result.predictor_scale,
        );
    if value.is_finite() {
        Ok(value)
    } else {
        Err(StatsError::NumericalFailure)
    }
}

fn denormalize_coefficients(c: &[f64], center: f64, scale: f64) -> StatsResult<Vec<f64>> {
    let mut out = vec![
        *c.last()
            .ok_or_else(|| invalid("empty coefficient vector"))?,
    ];
    for &coefficient in c[..c.len() - 1].iter().rev() {
        let mut next = vec![0.0; out.len() + 1];
        for (power, value) in out.iter().enumerate() {
            next[power] -= value * center / scale;
            next[power + 1] += value / scale;
        }
        next[0] += coefficient;
        out = next;
    }
    if out.iter().any(|v| !v.is_finite()) {
        return Err(StatsError::NumericalFailure);
    }
    Ok(out)
}

fn predictor(model: RegressionModel, x: f64) -> f64 {
    match model {
        RegressionModel::Logarithmic | RegressionModel::Power => x.ln(),
        _ => x,
    }
}
fn predict_with(model: RegressionModel, c: &[f64], x: f64, center: f64, scale: f64) -> f64 {
    let z = (predictor(model, x) - center) / scale;
    match model {
        RegressionModel::Linear => c[0] + c[1] * z,
        RegressionModel::Polynomial { .. } => c.iter().rev().fold(0.0, |acc, a| acc * z + a),
        RegressionModel::Exponential => (c[0] + c[1] * z).exp(),
        RegressionModel::Logarithmic => c[0] + c[1] * z,
        RegressionModel::Power => (c[0] + c[1] * z).exp(),
        RegressionModel::Logistic => 1.0 / (1.0 + (-(c[0] + c[1] * z)).exp()),
    }
}

fn least_squares(x: &[f64], y: &[f64], degree: usize) -> StatsResult<Vec<f64>> {
    let m = degree + 1;

    let mut q = vec![vec![0.0; x.len()]; m];
    let mut r = vec![vec![0.0; m]; m];
    for j in 0..m {
        for (i, value) in x.iter().enumerate() {
            q[j][i] = value.powi(j as i32);
        }
        for _ in 0..2 {
            for k in 0..j {
                let dot = q[k].iter().zip(&q[j]).map(|(a, b)| a * b).sum::<f64>();
                r[k][j] += dot;
                let (previous, current) = q.split_at_mut(j);
                for (qj, qk) in current[0].iter_mut().zip(&previous[k]) {
                    *qj -= dot * qk;
                }
            }
        }
        let norm = q[j].iter().map(|v| v * v).sum::<f64>().sqrt();
        if !norm.is_finite() || norm <= f64::EPSILON * (x.len() as f64).sqrt() * 32.0 {
            return Err(invalid("singular regression design matrix"));
        }
        r[j][j] = norm;
        for value in &mut q[j] {
            *value /= norm;
        }
    }
    let mut rhs: Vec<f64> = q
        .iter()
        .map(|column| column.iter().zip(y).map(|(a, b)| a * b).sum())
        .collect();
    for i in (0..m).rev() {
        for j in i + 1..m {
            rhs[i] -= r[i][j] * rhs[j];
        }
        rhs[i] /= r[i][i];
    }
    let c = rhs;
    if c.iter().any(|v| !v.is_finite()) {
        return Err(StatsError::NumericalFailure);
    }
    Ok(c)
}
fn invalid(message: &str) -> StatsError {
    StatsError::InvalidParameter(message.to_string())
}
fn positive_one() -> f64 {
    1.0
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fit_quality_is_invariant_under_tiny_response_scales() {
        let x = [1.0, 2.0, 3.0];
        let y = [1.0, 3.0, 2.0];
        let ordinary = fit(RegressionModel::Linear, &x, &y).unwrap();
        let tiny = fit(RegressionModel::Linear, &x, &y.map(|v| v * 1e-200)).unwrap();
        assert!((tiny.r_squared - 0.25).abs() < 1e-12);
        assert!((tiny.r_squared - ordinary.r_squared).abs() < 1e-12);
        assert!((tiny.rmse / 1e-200 - ordinary.rmse).abs() < 1e-12);
        assert!(tiny.residuals.iter().any(|residual| *residual != 0.0));
    }

    #[test]
    fn exact_linear_and_polynomial() {
        let r = fit(RegressionModel::Linear, &[0., 1., 2.], &[1., 3., 5.]).unwrap();
        assert!((r.coefficients[0] - 1.).abs() < 1e-10);
        assert!((r.coefficients[1] - 2.).abs() < 1e-10);
        assert!((r.r_squared - 1.).abs() < 1e-12);
        assert_eq!(predict(&r, 4.).unwrap(), 9.);
        let p = fit(
            RegressionModel::Polynomial { degree: 2 },
            &[0., 1., 2., 3.],
            &[1., 2., 5., 10.],
        )
        .unwrap();
        assert!((predict(&p, 4.).unwrap() - 17.).abs() < 1e-8);
    }
    #[test]
    fn transformed_models_and_validation() {
        let r = fit(
            RegressionModel::Exponential,
            &[0., 1., 2.],
            &[
                2.,
                2. * std::f64::consts::E,
                2. * std::f64::consts::E.powi(2),
            ],
        )
        .unwrap();
        assert!((predict(&r, 3.).unwrap() - 2. * std::f64::consts::E.powi(3)).abs() < 1e-8);
        assert!(fit(RegressionModel::Power, &[0., 1.], &[1., 2.]).is_err());
        assert!(fit(RegressionModel::Linear, &[1., 1.], &[1., 2.]).is_err());
    }
    #[test]
    fn log_mode_uses_original_y_objective_by_default_for_supported_families() {
        let x = [0., 1., 2., 3., 4., 5.];
        let y = [1.2, 1.9, 4.4, 7.2, 16.0, 30.0];
        let original = fit_with_log_mode(RegressionModel::Exponential, &x, &y, false).unwrap();
        let log_fit = fit_with_log_mode(RegressionModel::Exponential, &x, &y, true).unwrap();
        assert!(original.sum_squared_residuals <= log_fit.sum_squared_residuals);
        assert!((predict(&original, 1.0).unwrap() - original.predictions[1]).abs() < 1e-10);
        assert!((original.coefficients[0].exp() - original.predictions[0]).abs() < 1e-8);

        let px = [1., 2., 3., 4., 5., 6.];
        let py = [1.1, 2.2, 2.8, 4.5, 5.8, 7.9];
        let power = fit_with_log_mode(RegressionModel::Power, &px, &py, false).unwrap();
        let power_log = fit_with_log_mode(RegressionModel::Power, &px, &py, true).unwrap();
        assert!(power.sum_squared_residuals <= power_log.sum_squared_residuals);
        assert!(predict(&power, 2.5).unwrap().is_finite());

        let negative_y = [-1.2, -1.9, -4.4, -7.2, -16.0, -30.0];
        let negative =
            fit_with_log_mode(RegressionModel::Exponential, &x, &negative_y, false).unwrap();
        assert!(predict(&negative, 2.0).unwrap() < 0.0);
    }
    #[test]
    fn logistic() {
        let x = [-2., -1., 0., 1., 2.];
        let y = [0.1, 0.2, 0.5, 0.8, 0.9];
        let r = fit(RegressionModel::Logistic, &x, &y).unwrap();
        assert!((predict(&r, 0.).unwrap() - 0.5).abs() < 1e-10);
        assert!(r.r_squared > 0.9);
    }
    #[test]
    fn large_offset_predictor_is_stable_and_bad_serialized_data_is_rejected() {
        let base = 1.0e12;
        let r = fit(
            RegressionModel::Linear,
            &[base, base + 1., base + 2.],
            &[1., 3., 5.],
        )
        .unwrap();
        assert!((predict(&r, base + 3.).unwrap() - 7.).abs() < 1e-8);
        let mut malformed = r.clone();
        malformed.coefficients.clear();
        assert!(predict(&malformed, base).is_err());
        let mut malformed = r.clone();
        malformed.normalized_coefficients.clear();
        assert!(predict(&malformed, base).is_err());
        let mut malformed = r;
        malformed.model = RegressionModel::Polynomial { degree: usize::MAX };
        assert!(predict(&malformed, base).is_err());
    }
}
