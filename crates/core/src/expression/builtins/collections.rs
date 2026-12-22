use super::{
    MAX_LIST_ITEMS, Value, as_list, finite, magnitude, num, numeric_values, point_coordinates,
    point_from_coordinates,
};

pub(super) fn call(name: &str, mut a: Vec<Value>) -> Result<Value, String> {
    let argument_count = a.len();
    let arity = move |n: usize| {
        if argument_count == n {
            Ok(())
        } else {
            Err(crate::expression::wrong_count(name, n))
        }
    };
    match name {
        "sort" if a.len() == 2 => {
            let values = as_list(std::mem::replace(&mut a[0], Value::Undefined))?;
            let keys = as_list(std::mem::replace(&mut a[1], Value::Undefined))?
                .into_iter()
                .map(num)
                .collect::<Result<Vec<_>, _>>()?;
            let mut paired = values.into_iter().zip(keys).collect::<Vec<_>>();
            if paired.len() > MAX_LIST_ITEMS {
                return Err("sort result is too large".into());
            }
            paired.sort_by(|a, b| a.1.total_cmp(&b.1));
            Ok(Value::List(
                paired.into_iter().map(|(value, _)| value).collect(),
            ))
        }
        "length"
            if a.len() == 1
                && matches!(
                    &a[0],
                    Value::Point(..)
                        | Value::Point3(..)
                        | Value::Vector { .. }
                        | Value::Line(_)
                ) && !matches!(
                    &a[0],
                    Value::Line(line) if line.extent != crate::geometry::LineExtent::Segment
                ) =>
        {
            if let Value::Line(line) = &a[0] {
                finite(crate::constructions::length(line)?)
            } else {
                finite(magnitude(&a[0])?)
            }
        }
        "mean" | "total" | "sum"
            if matches!(a.as_slice(), [Value::List(points)]
                if !points.is_empty() && points.iter().all(|p| matches!(p, Value::Point(..) | Value::Point3(..)))) =>
        {
            let Value::List(points) = &a[0] else {
                unreachable!()
            };
            let mut sum = (0.0, 0.0, 0.0);
            let mut three = false;
            for point in points {
                let (x, y, z, is_3d) = point_coordinates(point)?;
                sum = (sum.0 + x, sum.1 + y, sum.2 + z);
                three |= is_3d;
            }
            let scale = if name == "mean" {
                points.len() as f64
            } else {
                1.0
            };
            point_from_coordinates(sum.0 / scale, sum.1 / scale, sum.2 / scale, three)
        }
        // A list's length does not depend on what it holds: points, shapes or the
        // rows of a matrix (`count(rows(M))`) count like numbers.
        "length" | "count" if matches!(a.as_slice(), [Value::List(_)]) => {
            let Some(Value::List(items)) = a.first() else {
                unreachable!()
            };
            Ok(Value::Number(items.len() as f64))
        }
        "sum" | "total" | "prod" | "product" | "mean" | "median" | "variance" | "stddev"
        | "length" | "sort" | "unique" | "first" | "last" | "count" | "stdev" | "var"
        | "stdevp" | "varp" => {
            arity(1)?;
            let vals = match a.into_iter().next().unwrap() {
                Value::List(v) => numeric_values(v)?,
                Value::Number(n) => vec![n],
                _ => return Err(format!("{name} expects a numeric list")),
            };
            stats(name, vals)
        }
        "stats" => {
            arity(1)?;
            let vals = match std::mem::replace(&mut a[0], Value::Undefined) {
                Value::List(v) => numeric_values(v)?,
                Value::Number(n) => vec![n],
                _ => return Err("stats expects a numeric list".into()),
            };
            Ok(Value::stats(
                crate::statistics::summarize(&vals).map_err(|e| e.to_string())?,
            ))
        }
        "quartile" | "quantile" => {
            arity(2)?;
            let mut vals = match std::mem::replace(&mut a[0], Value::Undefined) {
                Value::List(v) => numeric_values(v)?,
                Value::Number(n) => vec![n],
                _ => return Err("quantile expects a numeric list".into()),
            };
            let q = num(a[1].clone())?;
            if name == "quartile" {
                if q.fract() != 0.0 || !(0.0..=4.0).contains(&q) || vals.is_empty() {
                    return Err(
                        "quartile expects q to be an integer from 0 to 4 and a nonempty list"
                            .into(),
                    );
                }
                let boxplot = crate::statistics::box_plot(&vals).map_err(|e| e.to_string())?;
                return match q as usize {
                    // The least and greatest values, outliers included; the whiskers stop short of those.
                    0 => finite(vals.iter().copied().fold(f64::INFINITY, f64::min)),
                    1 => finite(boxplot.q1),
                    2 => finite(boxplot.median),
                    3 => finite(boxplot.q3),
                    _ => finite(vals.iter().copied().fold(f64::NEG_INFINITY, f64::max)),
                };
            }
            if vals.is_empty() || !(0.0..=1.0).contains(&q) {
                return Err("quantile requires a nonempty list and probability from 0 to 1".into());
            }
            vals.sort_by(f64::total_cmp);
            let ix = q * (vals.len() - 1) as f64;
            let lo = ix.floor() as usize;
            let hi = ix.ceil() as usize;
            finite(vals[lo] + (vals[hi] - vals[lo]) * (ix - lo as f64))
        }
        "cov" | "covp" | "corr" | "spearman" => {
            arity(2)?;
            let left = as_list(std::mem::replace(&mut a[0], Value::Undefined))?
                .into_iter()
                .map(num)
                .collect::<Result<Vec<_>, _>>()?;
            let right = as_list(std::mem::replace(&mut a[1], Value::Undefined))?
                .into_iter()
                .map(num)
                .collect::<Result<Vec<_>, _>>()?;
            let result = match name {
                "cov" => crate::statistics::covariance(&left, &right, true),
                "covp" => crate::statistics::covariance(&left, &right, false),
                "corr" => crate::statistics::correlation(&left, &right),
                _ => crate::statistics::spearman_correlation(&left, &right),
            }
            .map_err(|e| e.to_string())?;
            finite(result)
        }
        "mad" => {
            arity(1)?;
            let vals = as_list(std::mem::replace(&mut a[0], Value::Undefined))?
                .into_iter()
                .map(num)
                .collect::<Result<Vec<_>, _>>()?;
            finite(crate::statistics::mean_absolute_deviation(&vals).map_err(|e| e.to_string())?)
        }
        // Every item of every inner list, at any depth, in order: `flatten([[1,2],[3,[4]]])` is [1,2,3,4].
        "flatten" => {
            arity(1)?;
            fn add(value: Value, out: &mut Vec<Value>) -> Result<(), String> {
                match value {
                    Value::List(items) => items.into_iter().try_for_each(|item| add(item, out)),
                    item if out.len() >= MAX_LIST_ITEMS => { let _ = item; Err("list is too large".into()) }
                    item => { out.push(item); Ok(()) }
                }
            }
            let mut out = Vec::new();
            add(std::mem::replace(&mut a[0], Value::Undefined), &mut out)?;
            Ok(Value::List(out))
        }
        "join" => {
            if a.is_empty() {
                return Err("join expects at least one list".into());
            }
            let mut x = Vec::new();
            for value in a {
                let Value::List(v) = value else {
                    return Err("join expects lists".into());
                };
                x.extend(v);
                if x.len() > MAX_LIST_ITEMS {
                    return Err("list is too large".into());
                }
            }
            Ok(Value::List(x))
        }
        "repeat" => {
            arity(2)?;
            // Desmos form: one count repeats the whole value, `repeat(1,3)` = [1,1,1].
            if let Value::Number(n) = a[1] {
                if n < 0.0 || n.fract() != 0.0 {
                    return Err("repeat counts must be nonnegative integers".into());
                }
                let items = match &a[0] {
                    Value::List(xs) => xs.clone(),
                    other => vec![other.clone()],
                };
                if items.len().saturating_mul(n as usize) > MAX_LIST_ITEMS {
                    return Err("repeat result is too large".into());
                }
                return Ok(Value::List(
                    items
                        .iter()
                        .cloned()
                        .cycle()
                        .take(items.len() * n as usize)
                        .collect(),
                ));
            }
            let values = as_list(a[0].clone())?;
            let counts = as_list(a[1].clone())?;
            if values.len() != counts.len() {
                return Err("repeat values and counts must have equal lengths".into());
            }
            let mut result = Vec::new();
            for (value, count) in values.into_iter().zip(counts) {
                let n = num(count)?;
                if n < 0.0 || n.fract() != 0.0 {
                    return Err("repeat counts must be nonnegative integers".into());
                }
                if result.len().saturating_add(n as usize) > MAX_LIST_ITEMS {
                    return Err("repeat result is too large".into());
                }
                result.extend(std::iter::repeat_n(value, n as usize));
            }
            Ok(Value::List(result))
        }
        "reverse" => {
            arity(1)?;
            let mut xs = as_list(a[0].clone())?;
            xs.reverse();
            Ok(Value::List(xs))
        }
        "cumsum" | "diff" => {
            arity(1)?;
            let xs = as_list(a[0].clone())?
                .into_iter()
                .map(num)
                .collect::<Result<Vec<_>, _>>()?;
            let mut out = Vec::with_capacity(xs.len());
            if name == "cumsum" {
                let mut s = 0.0;
                for x in xs {
                    s += x;
                    out.push(Value::Number(s));
                }
            } else {
                for p in xs.windows(2) {
                    out.push(Value::Number(p[1] - p[0]));
                }
            }
            Ok(Value::List(out))
        }
        "zip" => {
            if a.is_empty() {
                return Err("zip expects at least one list".into());
            }
            let lists = a.into_iter().map(as_list).collect::<Result<Vec<_>, _>>()?;
            let n = lists.iter().map(Vec::len).min().unwrap_or(0);
            if n > MAX_LIST_ITEMS {
                return Err("zip result is too large".into());
            }
            Ok(Value::List(
                (0..n)
                    .map(|i| Value::List(lists.iter().map(|v| v[i].clone()).collect()))
                    .collect(),
            ))
        }
        "range" => {
            if !(2..=3).contains(&a.len()) {
                return Err("range expects start, end, and optional step".into());
            }
            let start = num(a[0].clone())?;
            let end = num(a[1].clone())?;
            let step = if a.len() == 3 {
                num(a[2].clone())?
            } else {
                1.0
            };
            if step == 0.0 {
                return Err("range step cannot be zero".into());
            }
            let mut vals = Vec::new();
            let mut x = start;
            // The end is included when rounding alone keeps a step from landing on it, as in `[a,b...c]`.
            let tolerance = (step.abs().max(start.abs()).max(end.abs()) * 1e-12)
                .min(step.abs() * 0.25);
            while if step > 0.0 { x <= end + tolerance } else { x >= end - tolerance } {
                if vals.len() >= MAX_LIST_ITEMS {
                    return Err("range is too large".into());
                }
                let snapped = if (x - end).abs() <= tolerance { end } else { x };
                vals.push(Value::Number(snapped));
                if snapped == end {
                    break;
                }
                x = start + vals.len() as f64 * step;
                if !x.is_finite() {
                    return Err("range overflow".into());
                }
            }
            Ok(Value::List(vals))
        }
        _ => Err(format!("unknown function '{name}'")),
    }
}
/// The read-only list reducers (`total`, `mean`, `length`, ...) applied to one list that is only borrowed, so
/// a list stored in a variable is not copied to be read.
pub(in crate::expression) fn reduce_borrowed_list(
    name: &str,
    items: &[Value],
) -> Option<Result<Value, String>> {
    let lowered;
    let name = if name.bytes().any(|b| b.is_ascii_uppercase()) {
        lowered = name.to_ascii_lowercase();
        lowered.as_str()
    } else {
        name
    };
    match name {
        "length" | "count" => Some(Ok(Value::Number(items.len() as f64))),
        "sum" | "total" | "prod" | "product" | "mean" | "median" | "variance" | "stddev"
        | "stdev" | "var" | "stdevp" | "varp" => {
            if !items
                .iter()
                .all(|item| matches!(item, Value::Number(_) | Value::Undefined))
            {
                return None;
            }
            let values = items
                .iter()
                .filter(|item| !matches!(item, Value::Undefined))
                .map(|item| num(item.clone()))
                .collect::<Result<Vec<_>, _>>();
            Some(values.and_then(|values| stats(name, values)))
        }
        _ => None,
    }
}

pub(in crate::expression) fn stats(name: &str, mut v: Vec<f64>) -> Result<Value, String> {
    if name == "length" || name == "count" {
        return Ok(Value::Number(v.len() as f64));
    }
    if name == "sort" {
        v.sort_by(f64::total_cmp);
        return Ok(Value::List(v.into_iter().map(Value::Number).collect()));
    }
    if name == "unique" {
        // `==` semantics: +0 equals -0 (the first one stays), NaN equals nothing.
        let mut seen = std::collections::HashSet::with_capacity(v.len());
        let mut output = Vec::with_capacity(v.len());
        for x in v {
            let key = if x == 0.0 { 0.0f64.to_bits() } else { x.to_bits() };
            if x.is_nan() || seen.insert(key) {
                output.push(x);
            }
        }
        v = output;
        return Ok(Value::List(v.into_iter().map(Value::Number).collect()));
    }
    if v.is_empty() {
        return Ok(match name {
            "sum" | "total" => Value::Number(0.0),
            "prod" | "product" => Value::Number(1.0),
            _ => Value::Undefined,
        });
    }
    match name {
        "first" => finite(v[0]),
        "last" => finite(*v.last().unwrap()),
        "sum" | "total" => finite(compensated_sum(&v)),
        "prod" | "product" => finite(v.iter().product()),
        "mean" => finite(scaled_mean(&v)),
        "median" => {
            v.sort_by(f64::total_cmp);
            let m = v.len() / 2;
            finite(if v.len().is_multiple_of(2) {
                (v[m - 1] + v[m]) / 2.0
            } else {
                v[m]
            })
        }
        "variance" | "stddev" | "stdev" | "var" | "stdevp" | "varp" => {
            let mean = scaled_mean(&v);
            let sample = matches!(name, "variance" | "stddev" | "var" | "stdev");
            let denom = if sample {
                v.len().saturating_sub(1) as f64
            } else {
                v.len() as f64
            };
            if denom == 0.0 {
                return Ok(Value::Undefined);
            }
            let scale = v.iter().map(|x| x.abs()).fold(0.0, f64::max);
            let normalized_mean = if scale == 0.0 { 0.0 } else { mean / scale };
            let normalized_variance = if scale == 0.0 {
                0.0
            } else {
                v.iter()
                    .map(|x| (x / scale - normalized_mean).powi(2))
                    .sum::<f64>()
                    / denom
            };
            // Retain the direct arithmetic path when every squared deviation is
            // safely representable; otherwise normalize before squaring.
            let variance = if scale <= (f64::MAX / v.len() as f64).sqrt() {
                v.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / denom
            } else {
                normalized_variance * scale * scale
            };
            finite(if matches!(name, "stddev" | "stdev" | "stdevp") {
                if scale <= (f64::MAX / v.len() as f64).sqrt() {
                    variance.sqrt()
                } else {
                    normalized_variance.sqrt() * scale
                }
            } else {
                variance
            })
        }
        _ => Err(format!("unknown statistic '{name}'")),
    }
}

fn neumaier_sum(values: impl Iterator<Item = f64>) -> f64 {
    let mut sum: f64 = 0.0;
    let mut correction = 0.0;
    for value in values {
        let next = sum + value;
        if sum.abs() >= value.abs() {
            correction += (sum - next) + value;
        } else {
            correction += (value - next) + sum;
        }
        sum = next;
    }
    sum + correction
}

pub(in crate::expression) fn sum_divided_by(values: &[f64], divisor: f64) -> f64 {
    // Stay in the input units if possible: scaling can lose tiny terms and
    // adds rounding even when the compensated sum itself is exactly representable.
    let sum = neumaier_sum(values.iter().copied());
    if sum.is_finite() {
        return sum / divisor;
    }
    let scale = values.iter().map(|x| x.abs()).fold(0.0, f64::max);
    (neumaier_sum(values.iter().map(|x| x / scale)) / divisor) * scale
}

fn compensated_sum(values: &[f64]) -> f64 {
    sum_divided_by(values, 1.0)
}

fn scaled_mean(values: &[f64]) -> f64 {
    sum_divided_by(values, values.len() as f64)
}
