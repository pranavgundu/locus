use super::{Value, as_list, num};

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
                crate::data_visualization::histogram_plot(
                    &data,
                    width,
                    crate::data_visualization::BinAlignment::Centered,
                    crate::data_visualization::HistogramHeight::Count,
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
                crate::data_visualization::dotplot_value(
                    &data,
                    width,
                    crate::data_visualization::DotPosition::Exact,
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
                crate::data_visualization::boxplot_value(&data, 0.0, 1.0, true)
                    .map_err(|error| error.to_string())?,
            ))
        }
        _ => Err(format!("unknown function '{name}'")),
    }
}
