//! Parameter statistics for a least-squares fit: standard errors from `s² (JᵀJ)⁻¹`, t statistics,
//! two-sided p-values, confidence intervals and adjusted R². The Jacobian is the model's derivative
//! with respect to its parameters at the solution; for a model linear in its parameters it is the
//! design matrix, so the numbers match textbook linear regression.
use crate::statistics::{Distribution, inverse_cdf, survival_function};
use serde::{Deserialize, Serialize};

pub const LEVEL: f64 = 0.95;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParameterStatistics {
    pub name: String,
    pub value: f64,
    pub std_error: f64,
    pub t: f64,
    pub p_value: f64,
    pub ci_lower: f64,
    pub ci_upper: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RegressionDiagnostics {
    /// Residual degrees of freedom, `n - p`.
    pub dof: usize,
    /// Residual standard error, `sqrt(SSE / (n - p))`.
    pub residual_se: f64,
    pub adjusted_r_squared: f64,
    pub level: f64,
    pub parameters: Vec<ParameterStatistics>,
}

/// Invert a small symmetric positive matrix by Gauss-Jordan; `None` if it is singular.
fn invert(mut a: Vec<Vec<f64>>) -> Option<Vec<Vec<f64>>> {
    let n = a.len();
    let mut inv: Vec<Vec<f64>> = (0..n)
        .map(|i| (0..n).map(|j| if i == j { 1.0 } else { 0.0 }).collect())
        .collect();
    for col in 0..n {
        let pivot = (col..n).max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))?;
        let scale = (0..n).map(|i| a[i][i].abs()).fold(0.0, f64::max);
        if !a[pivot][col].is_finite() || a[pivot][col].abs() <= 1e-13 * scale {
            return None;
        }
        a.swap(col, pivot);
        inv.swap(col, pivot);
        let d = a[col][col];
        for j in 0..n {
            a[col][j] /= d;
            inv[col][j] /= d;
        }
        for i in 0..n {
            if i != col {
                let f = a[i][col];
                for j in 0..n {
                    a[i][j] -= f * a[col][j];
                    inv[i][j] -= f * inv[col][j];
                }
            }
        }
    }
    Some(inv)
}

/// `jacobian[k]` is the derivative of the predictions with respect to parameter `k`, one entry per
/// observation. `None` when there are no spare degrees of freedom, the fit is exact (zero residual),
/// or the parameters are not identifiable (singular `JᵀJ`).
pub fn parameter_statistics(
    names: &[String],
    values: &[f64],
    jacobian: &[Vec<f64>],
    sse: f64,
    r_squared: f64,
) -> Option<RegressionDiagnostics> {
    let p = values.len();
    let n = jacobian.first()?.len();
    if p == 0 || jacobian.len() != p || names.len() != p || n <= p || !sse.is_finite() {
        return None;
    }
    let dof = n - p;
    let s2 = sse / dof as f64;
    let jtj: Vec<Vec<f64>> = (0..p)
        .map(|i| {
            (0..p)
                .map(|j| jacobian[i].iter().zip(&jacobian[j]).map(|(a, b)| a * b).sum())
                .collect()
        })
        .collect();
    let cov = invert(jtj)?;
    let t_dist = Distribution::StudentT {
        degrees_freedom: dof as f64,
        shift: 0.0,
        scale: 1.0,
    };
    let crit = inverse_cdf(t_dist, 1.0 - (1.0 - LEVEL) / 2.0).ok()?;
    let mut parameters = Vec::with_capacity(p);
    for k in 0..p {
        let variance = s2 * cov[k][k];
        if variance.is_nan() || variance < 0.0 || !variance.is_finite() {
            return None;
        }
        let se = variance.sqrt();
        let t = if se > 0.0 { values[k] / se } else { f64::INFINITY };
        let p_value = if t.is_finite() {
            (2.0 * survival_function(t_dist, t.abs()).ok()?).min(1.0)
        } else {
            0.0
        };
        parameters.push(ParameterStatistics {
            name: names[k].clone(),
            value: values[k],
            std_error: se,
            t,
            p_value,
            ci_lower: values[k] - crit * se,
            ci_upper: values[k] + crit * se,
        });
    }
    let adjusted = 1.0 - (1.0 - r_squared) * (n as f64 - 1.0) / dof as f64;
    // A perfect fit gives an infinite t; JSON cannot carry that, so report no diagnostics.
    if parameters.iter().any(|q| !q.t.is_finite()) || !adjusted.is_finite() {
        return None;
    }
    Some(RegressionDiagnostics {
        dof,
        residual_se: s2.sqrt(),
        adjusted_r_squared: adjusted,
        level: LEVEL,
        parameters,
    })
}

/// Central-difference derivative of `predict(values)` with respect to each parameter.
pub fn numeric_jacobian(
    values: &[f64],
    mut predict: impl FnMut(&[f64]) -> Option<Vec<f64>>,
) -> Option<Vec<Vec<f64>>> {
    let mut columns = Vec::with_capacity(values.len());
    for k in 0..values.len() {
        let h = 1e-6 * (values[k].abs() + 1.0);
        let mut up = values.to_vec();
        let mut down = values.to_vec();
        up[k] += h;
        down[k] -= h;
        let (a, b) = (predict(&up)?, predict(&down)?);
        columns.push(a.iter().zip(&b).map(|(a, b)| (a - b) / (2.0 * h)).collect());
    }
    Some(columns)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inference::{Tail, regression_slope_t_test};

    const X: [f64; 5] = [1., 2., 3., 4., 5.];
    const Y: [f64; 5] = [2., 4., 5., 4., 5.];

    fn line() -> RegressionDiagnostics {
        // y = a x + b, a = 0.6, b = 2.2, SSE = 2.4
        let names = vec!["a".to_string(), "b".to_string()];
        let jac = vec![X.to_vec(), vec![1.0; 5]];
        parameter_statistics(&names, &[0.6, 2.2], &jac, 2.4, 0.6).unwrap()
    }

    #[test]
    fn linear_fit_matches_hand_computed_statistics() {
        let d = line();
        assert_eq!(d.dof, 3);
        assert!((d.residual_se - 0.8_f64.sqrt()).abs() < 1e-9);
        assert!((d.parameters[0].std_error - 0.08_f64.sqrt()).abs() < 1e-9);
        assert!((d.parameters[1].std_error - 0.88_f64.sqrt()).abs() < 1e-9);
        assert!((d.parameters[0].t - 0.6 / 0.08_f64.sqrt()).abs() < 1e-9);
        // two-sided p for t = 2.12132 on 3 d.f. is 0.1240
        assert!((d.parameters[0].p_value - 0.1240).abs() < 5e-4, "{}", d.parameters[0].p_value);
        // 0.6 +- 3.182446 * 0.282843
        assert!((d.parameters[0].ci_lower + 0.30011).abs() < 1e-4);
        assert!((d.parameters[0].ci_upper - 1.50011).abs() < 1e-4);
        assert!((d.parameters[1].ci_lower + 0.78549).abs() < 1e-3);
        assert!((d.adjusted_r_squared - (1.0 - 0.4 * 4.0 / 3.0)).abs() < 1e-12);
    }

    #[test]
    fn slope_agrees_with_the_slope_t_test() {
        let d = line();
        let t = regression_slope_t_test(&X, &Y, 0.0, 0.95, Tail::Both).unwrap();
        assert!((d.parameters[0].std_error - t.standard_error).abs() < 1e-12);
        assert!((d.parameters[0].p_value - t.p_value).abs() < 1e-9);
        let ci = t.confidence_interval.unwrap();
        assert!((d.parameters[0].ci_lower - ci.lower).abs() < 1e-9);
    }

    #[test]
    fn numeric_jacobian_recovers_the_design_matrix() {
        let jac = numeric_jacobian(&[0.6, 2.2], |v| {
            Some(X.iter().map(|x| v[0] * x + v[1]).collect())
        })
        .unwrap();
        for (a, b) in jac[0].iter().zip(X) {
            assert!((a - b).abs() < 1e-6);
        }
        assert!(jac[1].iter().all(|v| (v - 1.0).abs() < 1e-6));
    }

    #[test]
    fn degenerate_cases_report_nothing() {
        let names = vec!["a".to_string(), "b".to_string()];
        // two observations, two parameters: no degrees of freedom
        assert!(parameter_statistics(&names, &[1., 0.], &[vec![1., 2.], vec![1., 1.]], 0.0, 1.0).is_none());
        // collinear columns: not identifiable
        assert!(parameter_statistics(&names, &[1., 0.], &[X.to_vec(), X.to_vec()], 1.0, 0.5).is_none());
        // exact fit: infinite t
        assert!(parameter_statistics(&names, &[1., 1.], &[X.to_vec(), vec![1.0; 5]], 0.0, 1.0).is_none());
    }
}
