use super::{
    MAX_LIST_ITEMS, Value, as_list, distribution_method, finite, multivariate_cholesky, num,
    positive_count,
};

pub(super) fn call(
    name: &str,
    a: Vec<Value>,
    rng: &mut crate::statistics::SeededRng,
) -> Result<Value, String> {
    let arity = |n: usize| {
        if a.len() == n {
            Ok(())
        } else {
            Err(format!("{name} expects {n} argument(s)"))
        }
    };
    match name {
        "normaldist" | "uniformdist" => {
            if name == "normaldist"
                && a.len() == 2
                && matches!((&a[0], &a[1]), (Value::List(_), Value::Matrix(_)))
            {
                let mean = as_list(a[0].clone())?
                    .into_iter()
                    .map(num)
                    .collect::<Result<Vec<_>, _>>()?;
                let Value::Matrix(covariance) = &a[1] else {
                    unreachable!()
                };
                if mean.is_empty()
                    || mean.len() != covariance.rows()
                    || mean.len() != covariance.cols()
                {
                    return Err(
                        "multivariate normal mean and covariance dimensions must match".into(),
                    );
                }
                multivariate_cholesky(covariance)?;
                return Ok(Value::multivariate_normal(mean, covariance.clone()));
            }
            if a.len() > 2 {
                return Err(format!("{name} expects at most two parameters"));
            }
            let (first, second) = (0.0, 1.0);
            let x = if a.is_empty() {
                first
            } else {
                num(a[0].clone())?
            };
            let y = if a.len() < 2 {
                second
            } else {
                num(a[1].clone())?
            };
            if name == "normaldist" {
                if y <= 0.0 {
                    return Err("normal standard deviation must be positive".into());
                }
                Ok(Value::distribution(
                    crate::statistics::Distribution::Normal {
                        mean: x,
                        std_dev: y,
                    },
                ))
            } else {
                if a.is_empty() {
                    Ok(Value::distribution(
                        crate::statistics::Distribution::Uniform { min: 0.0, max: 1.0 },
                    ))
                } else if a.len() == 1 {
                    Ok(Value::distribution(
                        crate::statistics::Distribution::Uniform { min: 0.0, max: x },
                    ))
                } else {
                    Ok(Value::distribution(
                        crate::statistics::Distribution::Uniform { min: x, max: y },
                    ))
                }
            }
        }
        "tdist" => {
            if !(1..=3).contains(&a.len()) {
                return Err("tdist expects degrees of freedom and optional shift/scale".into());
            }
            let degrees_freedom = num(a[0].clone())?;
            let shift = if a.len() > 1 { num(a[1].clone())? } else { 0.0 };
            let scale = if a.len() > 2 { num(a[2].clone())? } else { 1.0 };
            if degrees_freedom <= 0.0 || scale <= 0.0 {
                return Err("tdist requires positive degrees of freedom and scale".into());
            }
            Ok(Value::distribution(
                crate::statistics::Distribution::StudentT {
                    degrees_freedom,
                    shift,
                    scale,
                },
            ))
        }
        "chisqdist" => {
            arity(1)?;
            let degrees_freedom = num(a[0].clone())?;
            if degrees_freedom <= 0.0 {
                return Err("chisqdist requires positive degrees of freedom".into());
            }
            Ok(Value::distribution(
                crate::statistics::Distribution::ChiSquare { degrees_freedom },
            ))
        }
        "binomialdist" => {
            arity(2)?;
            let n = num(a[0].clone())?;
            let probability = num(a[1].clone())?;
            if n < 0.0 || n.fract() != 0.0 || n > 1_000_000.0 || !(0.0..=1.0).contains(&probability)
            {
                return Err("binomialdist expects integer trials and probability in [0,1]".into());
            }
            Ok(Value::distribution(
                crate::statistics::Distribution::Binomial {
                    trials: n as u64,
                    probability,
                },
            ))
        }
        "poissondist" | "geodist" => {
            arity(1)?;
            let x = num(a[0].clone())?;
            if name == "poissondist" {
                if x <= 0.0 {
                    return Err("Poisson rate must be positive".into());
                }
                Ok(Value::distribution(
                    crate::statistics::Distribution::Poisson { lambda: x },
                ))
            } else {
                if !(0.0..=1.0).contains(&x) {
                    return Err("geometric probability must be in [0,1]".into());
                }
                Ok(Value::distribution(
                    crate::statistics::Distribution::Geometric { probability: x },
                ))
            }
        }
        "discretedist" => {
            if !(1..=2).contains(&a.len()) {
                return Err("discretedist expects values and optional weights".into());
            }
            let values = as_list(a[0].clone())?
                .into_iter()
                .map(num)
                .collect::<Result<Vec<_>, _>>()?;
            let weights = if a.len() == 2 {
                Some(
                    as_list(a[1].clone())?
                        .into_iter()
                        .map(num)
                        .collect::<Result<Vec<_>, _>>()?,
                )
            } else {
                None
            };
            let d = crate::statistics::DiscreteDistribution { values, weights };
            d.normalized_weights().map_err(|e| e.to_string())?;
            Ok(Value::discrete_distribution(d))
        }
        "pdf" | "cdf" | "inversecdf" => {
            if !(2..=3).contains(&a.len())
                || !matches!(
                    a[0],
                    Value::Distribution(_)
                        | Value::MultivariateNormal { .. }
                        | Value::DiscreteDistribution(_)
                )
            {
                return Err(format!("{name} expects a distribution and value"));
            }
            let mut a = a.into_iter();
            let distribution = a.next().expect("checked length");
            distribution_method(distribution, name, a.collect(), rng)
        }
        "random" => match a.as_slice() {
            [] => finite(rng.uniform()),
            [Value::Number(n)] => {
                let n = positive_count(&Value::Number(*n), MAX_LIST_ITEMS)?;
                Ok(Value::List(
                    rng.random_values(n)
                        .map_err(|e| e.to_string())?
                        .into_iter()
                        .map(Value::Number)
                        .collect(),
                ))
            }
            [Value::Number(n), _seed] => {
                let n = positive_count(&Value::Number(*n), MAX_LIST_ITEMS)?;
                Ok(Value::List(
                    rng.random_values(n)
                        .map_err(|e| e.to_string())?
                        .into_iter()
                        .map(Value::Number)
                        .collect(),
                ))
            }
            [Value::List(values)] => {
                let values = values
                    .iter()
                    .cloned()
                    .map(num)
                    .collect::<Result<Vec<_>, _>>()?;
                finite(rng.sample_list(&values, 1).map_err(|e| e.to_string())?[0])
            }
            // The seed only feeds the call's derived seed, as in `random(n, seed)`.
            [Value::List(values), Value::Number(count)]
            | [Value::List(values), Value::Number(count), _] => {
                let values = values
                    .iter()
                    .cloned()
                    .map(num)
                    .collect::<Result<Vec<_>, _>>()?;
                let count = positive_count(&Value::Number(*count), MAX_LIST_ITEMS)?;
                Ok(Value::List(
                    rng.sample_list(&values, count)
                        .map_err(|e| e.to_string())?
                        .into_iter()
                        .map(Value::Number)
                        .collect(),
                ))
            }
            _ => Err(
                "random expects no arguments, a count, a list, or a list and a count, each with an optional seed"
                    .into(),
            ),
        },
        "shuffle" => {
            arity(1)?;
            let mut xs = as_list(a[0].clone())?
                .into_iter()
                .map(num)
                .collect::<Result<Vec<_>, _>>()?;
            rng.shuffle(&mut xs).map_err(|e| e.to_string())?;
            Ok(Value::List(xs.into_iter().map(Value::Number).collect()))
        }
        _ => Err(format!("unknown function '{name}'")),
    }
}
