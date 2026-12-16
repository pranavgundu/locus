use super::{Value, as_list, num};

fn numbers(v: Value) -> Result<Vec<f64>, String> {
    as_list(v)?.into_iter().map(num).collect()
}
fn points(v: Vec<(f64, f64)>) -> Value {
    Value::List(v.into_iter().map(|(x, y)| Value::Point(x, y)).collect())
}

pub(super) fn call(name: &str, a: Vec<Value>) -> Result<Value, String> {
    match name {
        "histogram" if (1..=2).contains(&a.len()) => {
            let data = as_list(a[0].clone())?
                .into_iter()
                .map(num)
                .collect::<Result<Vec<_>, _>>()?;
            let width = if a.len() == 2 {
                num(a[1].clone())?
            } else {
                1.0
            };
            Ok(Value::plot(
                crate::plots::histogram_plot(
                    &data,
                    width,
                    crate::plots::BinAlignment::Centered,
                    crate::plots::HistogramHeight::Count,
                )
                .map_err(|error| error.to_string())?,
            ))
        }
        "dotplot" if (1..=2).contains(&a.len()) => {
            let data = as_list(a[0].clone())?
                .into_iter()
                .map(num)
                .collect::<Result<Vec<_>, _>>()?;
            let width = if a.len() == 2 {
                num(a[1].clone())?
            } else {
                1.0
            };
            Ok(Value::plot(
                crate::plots::dotplot_value(
                    &data,
                    width,
                    crate::plots::DotPosition::Exact,
                )
                .map_err(|error| error.to_string())?,
            ))
        }
        "boxplot" if a.len() == 1 => {
            let data = as_list(a[0].clone())?
                .into_iter()
                .map(num)
                .collect::<Result<Vec<_>, _>>()?;
            Ok(Value::plot(
                crate::plots::boxplot_value(&data, 0.0, 1.0, true)
                    .map_err(|error| error.to_string())?,
            ))
        }
        "barplot" if (1..=2).contains(&a.len()) => {
            let data = numbers(a[0].clone())?;
            let width = if a.len() == 2 { num(a[1].clone())? } else { 1.0 };
            Ok(Value::plot(
                crate::plots::histogram_plot(
                    &data,
                    width,
                    crate::plots::BinAlignment::Centered,
                    crate::plots::HistogramHeight::Relative,
                )
                .map_err(|error| error.to_string())?,
            ))
        }
        "qqplot" if a.len() == 1 => crate::plots::qq_points(&numbers(a[0].clone())?)
            .map(points)
            .map_err(|error| error.to_string()),
        "residplot" if (2..=3).contains(&a.len()) => {
            let degree = if a.len() == 3 { num(a[2].clone())? } else { 1.0 };
            if degree.fract() != 0.0 || degree < 1.0 {
                return Err("residplot degree must be a whole number from 1 to 12".into());
            }
            crate::plots::residual_points(
                &numbers(a[0].clone())?,
                &numbers(a[1].clone())?,
                degree as usize,
            )
            .map(points)
            .map_err(|error| error.to_string())
        }
        "confband" | "predband" if (2..=3).contains(&a.len()) => {
            let level = if a.len() == 3 { num(a[2].clone())? } else { 0.95 };
            crate::plots::regression_band(
                &numbers(a[0].clone())?,
                &numbers(a[1].clone())?,
                level,
                name == "predband",
                50,
            )
            .map(points)
            .map_err(|error| error.to_string())
        }
        _ => Err(format!("unknown function '{name}'")),
    }
}
