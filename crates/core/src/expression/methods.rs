use super::{
    Context, MAX_LIST_ITEMS, MAX_VALUE_ITEMS, Value, as_list, builtin, finite, is_builtin_function,
    num, positive_count,
};

pub(super) fn multivariate_cholesky(
    covariance: &crate::matrix::Matrix,
) -> Result<(f64, Vec<Vec<f64>>), String> {
    if covariance.rows() != covariance.cols() {
        return Err("matrix must be square".into());
    }
    let n = covariance.rows();
    let scale = covariance
        .data()
        .iter()
        .flatten()
        .fold(0.0_f64, |m, x| m.max(x.abs()));
    if scale == 0.0 || !scale.is_finite() {
        return Err("multivariate normal covariance must be positive definite".into());
    }
    let tolerance = 1e-12 * scale;
    let mut lower = vec![vec![0.0; n]; n];
    for i in 0..n {
        for j in 0..=i {
            let aij = covariance.data()[i][j];
            if (aij - covariance.data()[j][i]).abs() > tolerance {
                return Err("multivariate normal covariance must be symmetric".into());
            }
            let residual = aij / scale - (0..j).map(|k| lower[i][k] * lower[j][k]).sum::<f64>();
            if !residual.is_finite() {
                return Err("multivariate normal covariance factorization overflow".into());
            }
            if i == j {
                if residual <= 0.0 {
                    return Err("multivariate normal covariance must be positive definite".into());
                }
                lower[i][j] = residual.sqrt();
            } else {
                lower[i][j] = residual / lower[j][j];
            }
        }
    }
    Ok((scale, lower))
}

fn method_call(
    value: Value,
    method: &str,
    args: Vec<Value>,
    rng: &mut crate::statistics::SeededRng,
) -> Result<Value, String> {
    // Scalar distribution methods broadcast over data lists, as ordinary
    // calculator functions do. A multivariate point remains one vector input.
    if matches!(
        value,
        Value::Distribution(_) | Value::DiscreteDistribution(_)
    ) && matches!(method, "pdf" | "logpdf" | "cdf" | "inversecdf")
        && args.len() == 1
        && let Value::List(points) = &args[0]
    {
        return Ok(Value::List(
            points
                .iter()
                .map(|point| method_call(value.clone(), method, vec![point.clone()], rng))
                .collect::<Result<Vec<_>, _>>()?,
        ));
    }
    match value {
        Value::MultivariateNormal { mean, covariance } => match method {
            "pdf" | "logpdf" if args.len() == 1 => {
                let point = as_list(args.into_iter().next().unwrap())?
                    .into_iter()
                    .map(num)
                    .collect::<Result<Vec<_>, _>>()?;
                if point.len() != mean.len() {
                    return Err(
                        "multivariate normal PDF point dimension must match its mean".into(),
                    );
                }
                let (covariance_scale, lower) = multivariate_cholesky(&covariance)?;
                let delta: Vec<_> = point
                    .iter()
                    .zip(&mean)
                    .map(|(x, m)| (x - m) / covariance_scale.sqrt())
                    .collect();
                let mut whitened = vec![0.0; delta.len()];
                for i in 0..delta.len() {
                    whitened[i] = (delta[i]
                        - (0..i).map(|j| lower[i][j] * whitened[j]).sum::<f64>())
                        / lower[i][i];
                }
                let quadratic = whitened.iter().map(|x| x * x).sum::<f64>();
                let logdet_half = mean.len() as f64 * covariance_scale.ln() * 0.5
                    + (0..mean.len()).map(|i| lower[i][i].ln()).sum::<f64>();
                let log_density = -0.5 * quadratic
                    - 0.5 * mean.len() as f64 * (2.0 * std::f64::consts::PI).ln()
                    - logdet_half;
                finite(if method == "logpdf" {
                    log_density
                } else {
                    log_density.exp()
                })
            }
            "sample" | "random" if args.len() <= 1 => {
                let count = if args.is_empty() {
                    1
                } else {
                    positive_count(&args[0], MAX_LIST_ITEMS)?
                };
                let n = mean.len();
                let output_items = count
                    .checked_mul(n)
                    .ok_or("multivariate sample output is too large")?;
                let work = output_items
                    .checked_mul(n)
                    .ok_or("multivariate sample work exceeds limit")?;
                if output_items > MAX_VALUE_ITEMS {
                    return Err("multivariate sample output exceeds value-size limit".into());
                }
                if work > 1_000_000 {
                    return Err("multivariate sample exceeds work limit".into());
                }
                let (covariance_scale, lower) = multivariate_cholesky(&covariance)?;
                let standard = crate::statistics::Distribution::Normal {
                    mean: 0.0,
                    std_dev: 1.0,
                };
                let mut samples = Vec::with_capacity(count);
                for _ in 0..count {
                    let z = (0..n)
                        .map(|_| rng.sample(standard).map_err(|e| e.to_string()))
                        .collect::<Result<Vec<_>, _>>()?;
                    let point = (0..n)
                        .map(|i| {
                            mean[i]
                                + covariance_scale.sqrt()
                                    * (0..=i).map(|j| lower[i][j] * z[j]).sum::<f64>()
                        })
                        .collect::<Vec<_>>();
                    samples.push(Value::List(point.into_iter().map(Value::Number).collect()));
                }
                if args.is_empty() {
                    Ok(samples.pop().unwrap())
                } else {
                    Ok(Value::List(samples))
                }
            }
            "cdf" => Err("multivariate normal CDF is not supported".into()),
            _ => Err(format!("unsupported multivariate normal method '{method}'")),
        },
        Value::Distribution(d) => match method {
            "logpdf" if args.len() == 1 => finite(
                crate::statistics::log_pdf(*d, num(args[0].clone())?).map_err(|e| e.to_string())?,
            ),
            "pdf" | "cdf" if args.len() == 1 => {
                let x = num(args[0].clone())?;
                let result = if method == "pdf" {
                    crate::statistics::pdf(*d, x)
                } else {
                    crate::statistics::cdf(*d, x)
                };
                finite(result.map_err(|e| e.to_string())?)
            }
            "cdf" if args.len() == 2 => {
                let lo = num(args[0].clone())?;
                let hi = num(args[1].clone())?;
                if hi < lo {
                    return Err("cdf lower bound must not exceed upper bound".into());
                }
                let lower = if matches!(
                    *d,
                    crate::statistics::Distribution::Binomial { .. }
                        | crate::statistics::Distribution::Poisson { .. }
                        | crate::statistics::Distribution::Geometric { .. }
                        | crate::statistics::Distribution::NegativeBinomial { .. }
                ) {
                    lo.ceil() - 1.0
                } else {
                    lo
                };
                let probability = if !matches!(
                    *d,
                    crate::statistics::Distribution::Binomial { .. }
                        | crate::statistics::Distribution::Poisson { .. }
                        | crate::statistics::Distribution::Geometric { .. }
                        | crate::statistics::Distribution::NegativeBinomial { .. }
                ) && lo > 0.0
                {
                    crate::statistics::survival_function(*d, lo).map_err(|e| e.to_string())?
                        - crate::statistics::survival_function(*d, hi).map_err(|e| e.to_string())?
                } else {
                    crate::statistics::cdf(*d, hi).map_err(|e| e.to_string())?
                        - crate::statistics::cdf(*d, lower).map_err(|e| e.to_string())?
                };
                finite(probability.max(0.0))
            }
            "inversecdf" | "inv_cdf" if args.len() == 1 => finite(
                crate::statistics::inverse_cdf(*d, num(args[0].clone())?)
                    .map_err(|e| e.to_string())?,
            ),
            "random" | "sample" if args.is_empty() => {
                finite(rng.sample(*d).map_err(|e| e.to_string())?)
            }
            "random" | "sample" if args.len() == 1 => {
                let count = positive_count(&args[0], MAX_LIST_ITEMS)?;
                let values = rng.sample_many(*d, count).map_err(|e| e.to_string())?;
                Ok(Value::List(values.into_iter().map(Value::Number).collect()))
            }
            _ => Err(format!(
                "unsupported distribution method '{method}' or arity"
            )),
        },
        Value::DiscreteDistribution(d) => match method {
            "pdf" | "cdf" if args.len() == 1 => {
                let x = num(args[0].clone())?;
                finite(
                    if method == "pdf" { d.pdf(x) } else { d.cdf(x) }.map_err(|e| e.to_string())?,
                )
            }
            "cdf" if args.len() == 2 => {
                let lo = num(args[0].clone())?;
                let hi = num(args[1].clone())?;
                if hi < lo {
                    return Err("cdf lower bound must not exceed upper bound".into());
                }
                let weights = d.normalized_weights().map_err(|e| e.to_string())?;
                finite(
                    d.values
                        .iter()
                        .zip(weights)
                        .filter(|(x, _)| **x >= lo && **x <= hi)
                        .map(|(_, w)| w)
                        .sum(),
                )
            }
            "inversecdf" | "inv_cdf" if args.len() == 1 => finite(
                d.inverse_cdf(num(args[0].clone())?)
                    .map_err(|e| e.to_string())?,
            ),
            "random" if args.is_empty() => finite(d.sample(rng).map_err(|e| e.to_string())?),
            "random" if args.len() == 1 => {
                let count = positive_count(&args[0], MAX_LIST_ITEMS)?;
                let values = d.sample_many(rng, count).map_err(|e| e.to_string())?;
                Ok(Value::List(values.into_iter().map(Value::Number).collect()))
            }
            _ => Err(format!(
                "unsupported discrete distribution method '{method}' or arity"
            )),
        },
        Value::Inference(result) => match method {
            "null" if args.len() == 1 => {
                let null = num(args[0].clone())?;
                Ok(Value::inference(
                    result
                        .with_calculator_null(null)
                        .map_err(|error| error.to_string())?,
                ))
            }
            "conf" if args.len() == 1 => {
                let level = num(args[0].clone())?;
                let interval = result
                    .confidence_at(level)
                    .map_err(|error| error.to_string())?;
                Ok(Value::List(vec![
                    Value::Number(interval.lower),
                    Value::Number(interval.upper),
                ]))
            }
            _ => Err(format!("unsupported inference method '{method}'")),
        },
        _other => Err(format!("value has no method '.{method}(...)'")),
    }
}

/// A scalar `D.pdf(x)` / `D.cdf(x)` resolved once for a distribution that is the
/// same at every sample. It evaluates exactly what `distribution_method` does for
/// a single number (an undefined or failed result is NaN), without cloning the
/// value, building an argument list or seeding a generator per call.
pub(super) type DistributionScalar = std::sync::Arc<dyn Fn(f64) -> f64 + Send + Sync>;

pub(super) fn distribution_scalar(value: &Value, method: &str) -> Option<DistributionScalar> {
    let pdf = match method {
        "pdf" => true,
        "cdf" => false,
        _ => return None,
    };
    match value {
        Value::Distribution(d) => {
            let d = **d;
            Some(std::sync::Arc::new(move |x: f64| {
                let result = if pdf {
                    crate::statistics::pdf(d, x)
                } else {
                    crate::statistics::cdf(d, x)
                };
                result.unwrap_or(f64::NAN)
            }))
        }
        Value::DiscreteDistribution(d) => {
            // An invalid distribution errors on every call, which is NaN.
            let table = d.table().ok()?;
            Some(std::sync::Arc::new(move |x: f64| {
                let result = if pdf { table.pdf(x) } else { table.cdf(x) };
                result.unwrap_or(f64::NAN)
            }))
        }
        _ => None,
    }
}

pub(super) fn distribution_method(
    value: Value,
    method: &str,
    args: Vec<Value>,
    rng: &mut crate::statistics::SeededRng,
) -> Result<Value, String> {
    let is_distribution = matches!(
        value,
        Value::Distribution(_) | Value::DiscreteDistribution(_)
    );
    let len = args
        .iter()
        .filter_map(|arg| match arg {
            Value::List(xs) => Some(xs.len()),
            _ => None,
        })
        .min();
    match len {
        Some(len) if is_distribution && method != "random" => {
            if len > MAX_LIST_ITEMS {
                return Err("list is too large".into());
            }
            (0..len)
                .map(|i| {
                    let args = args
                        .iter()
                        .map(|arg| match arg {
                            Value::List(xs) => xs[i].clone(),
                            scalar => scalar.clone(),
                        })
                        .collect();
                    distribution_method(value.clone(), method, args, rng)
                })
                .collect::<Result<Vec<_>, _>>()
                .map(Value::List)
        }
        _ if args.iter().any(|arg| matches!(arg, Value::Undefined)) => Ok(Value::Undefined),
        _ => method_call(value, method, args, rng),
    }
}

pub(super) fn method_call_or_builtin(
    value: Value,
    method: &str,
    args: Vec<Value>,
    c: &Context,
    rng: &mut crate::statistics::SeededRng,
) -> Result<Value, String> {
    let fallback = is_builtin_function(method)
        && !matches!(
            value,
            Value::Distribution(_)
                | Value::MultivariateNormal { .. }
                | Value::DiscreteDistribution(_)
                | Value::Inference(_)
        );
    if !fallback {
        return distribution_method(value, method, args, rng);
    }
    let mut all = Vec::with_capacity(args.len() + 1);
    all.push(value);
    all.extend(args);
    builtin(method, all, c.angle_mode, c.complex_mode, rng)
}
