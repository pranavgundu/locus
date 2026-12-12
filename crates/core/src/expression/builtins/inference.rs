use super::{MAX_LIST_ITEMS, Value, as_list, num, positive_count};

pub(super) fn call(name: &str, a: Vec<Value>) -> Result<Value, String> {
    match name {
        "ztest" | "ttest" | "zproptest" => {
            let level = 0.95;
            let tail = crate::inference::Tail::Both;
            let result = match (name, a.as_slice()) {
                ("ztest", [Value::List(data), Value::Number(sd)]) => {
                    let data = data
                        .iter()
                        .cloned()
                        .map(num)
                        .collect::<Result<Vec<_>, _>>()?;
                    crate::inference::z_test(&data, 0.0, *sd, level, tail)
                }
                ("ttest", [Value::List(data)]) => {
                    let data = data
                        .iter()
                        .cloned()
                        .map(num)
                        .collect::<Result<Vec<_>, _>>()?;
                    crate::inference::t_test(&data, 0.0, level, tail)
                }
                ("ttest", [Value::List(left), Value::List(right)]) => {
                    let left = left
                        .iter()
                        .cloned()
                        .map(num)
                        .collect::<Result<Vec<_>, _>>()?;
                    let right = right
                        .iter()
                        .cloned()
                        .map(num)
                        .collect::<Result<Vec<_>, _>>()?;
                    crate::inference::welch_t_test(&left, &right, level, tail)
                }
                ("zproptest", [Value::Number(successes), Value::Number(n)])
                    if *successes >= 0.0
                        && *n > 0.0
                        && successes.fract() == 0.0
                        && n.fract() == 0.0 =>
                {
                    crate::inference::proportion_z_test(
                        *successes as u64,
                        *n as u64,
                        0.5,
                        level,
                        tail,
                    )
                }
                ("ttest", [n, Value::Number(mean), Value::Number(sd)]) => {
                    crate::inference::t_test_summary(
                        positive_count(n, MAX_LIST_ITEMS)?,
                        *mean,
                        *sd,
                        0.0,
                        level,
                        tail,
                    )
                }
                ("ztest", [n, Value::Number(mean), Value::Number(sd)]) => {
                    crate::inference::z_test_summary(
                        positive_count(n, MAX_LIST_ITEMS)?,
                        *mean,
                        0.0,
                        *sd,
                        level,
                        tail,
                    )
                }
                (
                    "ttest",
                    [
                        na,
                        Value::Number(ma),
                        Value::Number(sa),
                        nb,
                        Value::Number(mb),
                        Value::Number(sb),
                    ],
                ) => crate::inference::welch_t_test_summary(
                    crate::inference::SampleSummary {
                        count: positive_count(na, MAX_LIST_ITEMS)?,
                        mean: *ma,
                        sample_sd: *sa,
                    },
                    crate::inference::SampleSummary {
                        count: positive_count(nb, MAX_LIST_ITEMS)?,
                        mean: *mb,
                        sample_sd: *sb,
                    },
                    level,
                    tail,
                ),
                (
                    "ztest",
                    [
                        Value::List(a),
                        Value::Number(sa),
                        Value::List(b),
                        Value::Number(sb),
                    ],
                ) => {
                    let a = a.iter().cloned().map(num).collect::<Result<Vec<_>, _>>()?;
                    let b = b.iter().cloned().map(num).collect::<Result<Vec<_>, _>>()?;
                    crate::inference::two_sample_z_test(&a, &b, *sa, *sb, level, tail)
                }
                (
                    "ztest",
                    [
                        na,
                        Value::Number(ma),
                        Value::Number(sa),
                        nb,
                        Value::Number(mb),
                        Value::Number(sb),
                    ],
                ) => crate::inference::two_sample_z_test_summary(
                    crate::inference::KnownSdSummary {
                        count: positive_count(na, MAX_LIST_ITEMS)?,
                        mean: *ma,
                        population_sd: *sa,
                    },
                    crate::inference::KnownSdSummary {
                        count: positive_count(nb, MAX_LIST_ITEMS)?,
                        mean: *mb,
                        population_sd: *sb,
                    },
                    level,
                    tail,
                ),
                ("zproptest", [Value::Number(xa), na, Value::Number(xb), nb])
                    if xa.is_finite()
                        && xb.is_finite()
                        && *xa >= 0.0
                        && *xb >= 0.0
                        && xa.fract() == 0.0
                        && xb.fract() == 0.0
                        && *xa <= MAX_LIST_ITEMS as f64
                        && *xb <= MAX_LIST_ITEMS as f64 =>
                {
                    crate::inference::two_proportion_z_test(
                        *xa as u64,
                        positive_count(na, MAX_LIST_ITEMS)? as u64,
                        *xb as u64,
                        positive_count(nb, MAX_LIST_ITEMS)? as u64,
                        level,
                        tail,
                    )
                }
                _ => return Err(format!("unsupported arguments to {name}")),
            }
            .map_err(|e| e.to_string())?;
            Ok(Value::inference(result))
        }
        "chisqgof" => {
            if !(1..=2).contains(&a.len()) {
                return Err("chisqgof expects observed and optional expected counts".into());
            }
            let observed = as_list(a[0].clone())?
                .into_iter()
                .map(num)
                .collect::<Result<Vec<_>, _>>()?;
            let expected = if a.len() == 2 {
                Some(
                    as_list(a[1].clone())?
                        .into_iter()
                        .map(num)
                        .collect::<Result<Vec<_>, _>>()?,
                )
            } else {
                None
            };
            Ok(Value::inference(
                crate::inference::chi_square_gof(&observed, expected.as_deref(), 0)
                    .map_err(|e| e.to_string())?,
            ))
        }
        "chisqtest" => {
            if a.len() < 2 {
                return Err("chisqtest expects at least two categorical columns".into());
            }
            let columns = a
                .into_iter()
                .map(|v| {
                    as_list(v)?
                        .into_iter()
                        .map(num)
                        .collect::<Result<Vec<_>, _>>()
                })
                .collect::<Result<Vec<_>, String>>()?;
            let rows = columns[0].len();
            if rows < 2 || columns.iter().any(|c| c.len() != rows) {
                return Err("chisqtest columns must have equal lengths of at least two".into());
            }
            let mut data = Vec::with_capacity(rows * columns.len());
            for r in 0..rows {
                for col in &columns {
                    data.push(col[r]);
                }
            }
            Ok(Value::inference(
                crate::inference::chi_square_independence(&data, rows, columns.len())
                    .map_err(|e| e.to_string())?,
            ))
        }
        _ => Err(format!("unknown function '{name}'")),
    }
}
