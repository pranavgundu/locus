use super::{
    Context, EvaluationState, Expr, MAX_LIST_ITEMS, MAX_VALUE_ITEMS, TokenKind, complex_value,
    eval, finite,
};
use serde::Deserialize;
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum Value {
    /// ±∞ crosses JSON as the strings "Infinity" and "-Infinity".
    #[serde(
        serialize_with = "extended_real::serialize",
        deserialize_with = "extended_real::deserialize"
    )]
    Number(f64),
    Bool(bool),
    Undefined,
    Complex(f64, f64),
    List(Vec<Value>),
    Point(f64, f64),
    Point3(f64, f64, f64),
    Vector {
        start: Box<Value>,
        end: Box<Value>,
    },
    Line(Box<crate::geometry::Line>),
    Arc(Box<crate::geometry::Arc>),
    Angle(Box<crate::constructions::Angle>),
    Matrix(crate::matrix::Matrix),
    Circle(crate::geometry::Circle),
    Polygon(crate::geometry::Polygon),
    Sphere(Box<crate::geometry::Sphere>),
    Triangle(Box<crate::geometry::Triangle>),
    Color(Box<crate::interaction::Color>),
    Tone(crate::tone::Tone),
    Distribution(Box<crate::statistics::Distribution>),
    MultivariateNormal {
        mean: Box<[f64]>,
        covariance: Box<crate::matrix::Matrix>,
    },
    DiscreteDistribution(Box<crate::statistics::DiscreteDistribution>),
    Inference(Box<crate::inference::InferenceResult>),
    Stats(Box<crate::statistics::SummaryStats>),
    Plot(Box<crate::data_visualization::PlotValue>),
}

impl Value {
    pub fn line(v: crate::geometry::Line) -> Value {
        Value::Line(Box::new(v))
    }
    pub fn arc(v: crate::geometry::Arc) -> Value {
        Value::Arc(Box::new(v))
    }
    pub fn angle(v: crate::constructions::Angle) -> Value {
        Value::Angle(Box::new(v))
    }
    pub fn sphere(v: crate::geometry::Sphere) -> Value {
        Value::Sphere(Box::new(v))
    }
    pub fn triangle(v: crate::geometry::Triangle) -> Value {
        Value::Triangle(Box::new(v))
    }
    pub fn color(v: crate::interaction::Color) -> Value {
        Value::Color(Box::new(v))
    }
    pub fn distribution(v: crate::statistics::Distribution) -> Value {
        Value::Distribution(Box::new(v))
    }
    pub fn discrete_distribution(v: crate::statistics::DiscreteDistribution) -> Value {
        Value::DiscreteDistribution(Box::new(v))
    }
    pub fn inference(v: crate::inference::InferenceResult) -> Value {
        Value::Inference(Box::new(v))
    }
    pub fn stats(v: crate::statistics::SummaryStats) -> Value {
        Value::Stats(Box::new(v))
    }
    pub fn plot(v: crate::data_visualization::PlotValue) -> Value {
        Value::Plot(Box::new(v))
    }
    pub fn multivariate_normal(mean: Vec<f64>, covariance: crate::matrix::Matrix) -> Value {
        Value::MultivariateNormal {
            mean: mean.into_boxed_slice(),
            covariance: Box::new(covariance),
        }
    }
}

// Boxing the large payloads keeps every list element small.
const _: () = assert!(std::mem::size_of::<Value>() <= 32);

impl Value {
    pub fn as_number(&self) -> Result<f64, String> {
        match self {
            Value::Number(n) => Ok(*n),
            Value::Angle(angle) => Ok(angle.measure()),
            // A 1×1 matrix is a number wherever one is expected, as in Desmos.
            Value::Matrix(m) if m.rows() == 1 && m.cols() == 1 => Ok(m.data()[0][0]),
            _ => Err("expected a number".into()),
        }
    }
}

pub(super) fn truth(v: &Value) -> Result<bool, String> {
    match v {
        Value::Bool(b) => Ok(*b),
        Value::Number(n) => Ok(*n != 0.0),
        _ => Err("expected a boolean or number".into()),
    }
}
pub(super) fn num(v: Value) -> Result<f64, String> {
    v.as_number()
}

pub(super) fn vector_norm(value: Value) -> Result<f64, String> {
    fn components(value: Value, out: &mut Vec<f64>) -> Result<(), String> {
        match value {
            Value::Number(x) if x.is_finite() => out.push(x),
            Value::List(xs) => {
                for x in xs {
                    components(x, out)?;
                }
            }
            Value::Point(x, y) => {
                out.push(x);
                out.push(y);
            }
            Value::Point3(x, y, z) => {
                out.push(x);
                out.push(y);
                out.push(z);
            }
            Value::Vector { start, end } => {
                let (sx, sy, sz, _) = vector_components(&Value::Vector { start, end })?;
                out.extend([sx, sy, sz]);
            }
            _ => return Err("speed requires a real vector-valued function".into()),
        }
        Ok(())
    }
    let mut values = Vec::new();
    components(value, &mut values)?;
    if values.is_empty() {
        return Err("speed requires at least one component".into());
    }
    let norm = values.into_iter().fold(0.0_f64, f64::hypot);
    if norm.is_finite() {
        Ok(norm)
    } else {
        Err("speed is non-finite".into())
    }
}
pub(super) fn as_list(v: Value) -> Result<Vec<Value>, String> {
    match v {
        Value::List(xs) => Ok(xs),
        _ => Err("expected a list".into()),
    }
}
pub(super) fn numeric_values(values: Vec<Value>) -> Result<Vec<f64>, String> {
    values
        .into_iter()
        .filter(|v| !matches!(v, Value::Undefined))
        .map(num)
        .collect()
}
pub(super) fn make_points(x: Value, y: Value) -> Result<Value, String> {
    let (xs, x_scalar) = match x {
        Value::List(v) => (v, None),
        v => (Vec::new(), Some(v)),
    };
    let (ys, y_scalar) = match y {
        Value::List(v) => (v, None),
        v => (Vec::new(), Some(v)),
    };
    if let (Some(x), Some(y)) = (&x_scalar, &y_scalar) {
        if matches!(x, Value::Undefined) || matches!(y, Value::Undefined) {
            return Ok(Value::Undefined);
        }
        return Ok(Value::Point(num(x.clone())?, num(y.clone())?));
    }
    let len = match (x_scalar.is_some(), y_scalar.is_some()) {
        (true, true) => return Err("point construction requires two coordinates".into()),
        (false, false) => xs.len().min(ys.len()),
        (false, true) => xs.len(),
        (true, false) => ys.len(),
    };
    if len > MAX_LIST_ITEMS {
        return Err("point coordinate list is too large".into());
    }
    let mut points = Vec::with_capacity(len);
    for i in 0..len {
        let x = x_scalar.as_ref().or_else(|| xs.get(i));
        let y = y_scalar.as_ref().or_else(|| ys.get(i));
        let (Some(x), Some(y)) = (x, y) else {
            points.push(Value::Undefined);
            continue;
        };
        if matches!(x, Value::Undefined) || matches!(y, Value::Undefined) {
            points.push(Value::Undefined);
        } else {
            points.push(Value::Point(num(x.clone())?, num(y.clone())?));
        }
    }
    Ok(Value::List(points))
}

pub(super) fn point_coordinates(value: &Value) -> Result<(f64, f64, f64, bool), String> {
    match value {
        Value::Point(x, y) => Ok((*x, *y, 0.0, false)),
        Value::Point3(x, y, z) => Ok((*x, *y, *z, true)),
        _ => Err("expected a point".into()),
    }
}

pub(super) fn point_from_coordinates(x: f64, y: f64, z: f64, is_3d: bool) -> Result<Value, String> {
    if is_3d {
        if x.is_finite() && y.is_finite() && z.is_finite() {
            Ok(Value::Point3(x, y, z))
        } else {
            Err("point operation produced non-finite coordinates".into())
        }
    } else if x.is_finite() && y.is_finite() {
        Ok(Value::Point(x, y))
    } else {
        Err("point operation produced non-finite coordinates".into())
    }
}

pub(super) fn vector_components(value: &Value) -> Result<(f64, f64, f64, bool), String> {
    let Value::Vector { start, end } = value else {
        return Err("expected a vector".into());
    };
    let (sx, sy, sz, start_3d) = point_coordinates(start)?;
    let (ex, ey, ez, end_3d) = point_coordinates(end)?;
    if start_3d != end_3d {
        return Err("vector endpoints must have the same dimension".into());
    }
    Ok((ex - sx, ey - sy, ez - sz, start_3d))
}

pub(super) fn magnitude(value: &Value) -> Result<f64, String> {
    match value {
        Value::Point(x, y) => Ok(x.hypot(*y)),
        Value::Point3(x, y, z) => Ok(x.hypot(*y).hypot(*z)),
        Value::Vector { .. } => {
            let (x, y, z, is_3d) = vector_components(value)?;
            Ok(if is_3d {
                x.hypot(y).hypot(z)
            } else {
                x.hypot(y)
            })
        }
        _ => Err("magnitude expects a point or vector".into()),
    }
}

pub(super) fn to_geometry_vec3(value: &Value) -> Result<crate::geometry::Vec3, String> {
    let (x, y, z, _) = point_coordinates(value)?;
    Ok(crate::geometry::Vec3 { x, y, z })
}

pub(super) fn to_geometry_vec2(value: &Value) -> Result<crate::geometry::Vec2, String> {
    let (x, y, z, _) = point_coordinates(value)?;
    if z != 0.0 {
        return Err("expected a point in the xy plane".into());
    }
    crate::geometry::Vec2::new(x, y)
}

pub(super) fn vector_from_components(x: f64, y: f64, z: f64, is_3d: bool) -> Result<Value, String> {
    let start = point_from_coordinates(0.0, 0.0, 0.0, is_3d)?;
    let end = point_from_coordinates(x, y, z, is_3d)?;
    Ok(Value::Vector {
        start: Box::new(start),
        end: Box::new(end),
    })
}

pub(super) fn unary_value(op: &TokenKind, value: Value) -> Result<Value, String> {
    if matches!(value, Value::Undefined) {
        return Ok(Value::Undefined);
    }
    if let Value::Angle(angle) = &value {
        return match op {
            TokenKind::Plus => finite(angle.measure()),
            TokenKind::Minus => finite(-angle.measure()),
            TokenKind::Bang => Err("logical negation expects a scalar boolean".into()),
            _ => Err("unsupported unary angle operation".into()),
        };
    }
    match (op, value) {
        (TokenKind::Plus, Value::Number(number)) => finite(number),
        (TokenKind::Minus, Value::Number(number)) => finite(-number),
        (TokenKind::Plus, Value::Complex(real, imaginary)) => complex_value(real, imaginary),
        (TokenKind::Minus, Value::Complex(real, imaginary)) => complex_value(-real, -imaginary),
        (
            TokenKind::Plus,
            value @ (Value::Point(..) | Value::Point3(..) | Value::Vector { .. }),
        ) => Ok(value),
        (TokenKind::Minus, Value::Point(x, y)) => point_from_coordinates(-x, -y, 0.0, false),
        (TokenKind::Minus, Value::Point3(x, y, z)) => point_from_coordinates(-x, -y, -z, true),
        (TokenKind::Plus, Value::List(values)) => Ok(Value::List(
            values
                .into_iter()
                .map(|value| unary_value(op, value))
                .collect::<Result<Vec<_>, _>>()?,
        )),
        (TokenKind::Minus, Value::List(values)) => Ok(Value::List(
            values
                .into_iter()
                .map(|value| unary_value(op, value))
                .collect::<Result<Vec<_>, _>>()?,
        )),
        (TokenKind::Minus, value @ Value::Vector { .. }) => {
            let (x, y, z, is_3d) = vector_components(&value)?;
            vector_from_components(-x, -y, -z, is_3d)
        }
        (TokenKind::Minus, Value::Matrix(matrix)) => Ok(Value::Matrix(matrix.scale(-1.0)?)),
        (TokenKind::Bang, Value::Number(number)) => Ok(Value::Bool(number == 0.0)),
        (TokenKind::Bang, Value::Bool(value)) => Ok(Value::Bool(!value)),
        (TokenKind::Bang, _) => Err("logical negation expects a scalar".into()),
        _ => Err("unary sign expects a number, point, vector, or list".into()),
    }
}

pub(super) fn project(value: Value, property: &str) -> Result<Value, String> {
    match value {
        // Undefined propagates: the coordinate of no point is no number.
        Value::Undefined => Ok(Value::Undefined),
        Value::Point(x, _) if property == "x" => finite(x),
        Value::Point(_, y) if property == "y" => finite(y),
        Value::Point(_, _) if property == "z" => finite(0.0),
        Value::Point3(x, _, _) if property == "x" => finite(x),
        Value::Point3(_, y, _) if property == "y" => finite(y),
        Value::Point3(_, _, z) if property == "z" => finite(z),
        Value::Vector { start, .. } if property == "start" => Ok(*start),
        Value::Vector { end, .. } if property == "end" => Ok(*end),
        Value::Line(line) if property == "point" => {
            Ok(Value::Point3(line.point.x, line.point.y, line.point.z))
        }
        Value::Line(line) if property == "direction" => Ok(Value::Point3(
            line.direction.x,
            line.direction.y,
            line.direction.z,
        )),
        Value::Arc(arc) if property == "center" => Ok(Value::Point(arc.center.x, arc.center.y)),
        Value::Arc(arc) if property == "radius" => finite(arc.radius),
        Value::Arc(arc) if property == "length" => {
            finite(arc.radius * (arc.end_angle - arc.start_angle).abs())
        }
        Value::Angle(angle) if property == "measure" => finite(angle.measure()),
        Value::Angle(angle) if property == "radians" => finite(angle.radians),
        Value::Angle(angle) if property == "a" => {
            Ok(Value::Point3(angle.a.x, angle.a.y, angle.a.z))
        }
        Value::Angle(angle) if property == "vertex" => Ok(Value::Point3(
            angle.vertex.x,
            angle.vertex.y,
            angle.vertex.z,
        )),
        Value::Angle(angle) if property == "c" => {
            Ok(Value::Point3(angle.c.x, angle.c.y, angle.c.z))
        }
        Value::Circle(circle) if property == "center" => {
            Ok(Value::Point(circle.center.x, circle.center.y))
        }
        Value::Circle(circle) if property == "radius" => finite(circle.radius),
        Value::Sphere(sphere) if property == "center" => Ok(Value::Point3(
            sphere.center.x,
            sphere.center.y,
            sphere.center.z,
        )),
        Value::Sphere(sphere) if property == "radius" => finite(sphere.radius),
        Value::Polygon(polygon) if property == "vertices" => Ok(Value::List(
            polygon
                .vertices
                .into_iter()
                .map(|point| Value::Point(point.x, point.y))
                .collect(),
        )),
        Value::Triangle(triangle) if property == "vertices" => Ok(Value::List(
            triangle
                .vertices
                .into_iter()
                .map(|point| Value::Point3(point.x, point.y, point.z))
                .collect(),
        )),
        Value::List(values) if matches!(property, "x" | "y" | "z") => values
            .into_iter()
            .map(|v| match v {
                Value::Undefined => Ok(Value::Undefined),
                Value::Point(x, _) if property == "x" => finite(x),
                Value::Point(_, y) if property == "y" => finite(y),
                Value::Point(_, _) if property == "z" => finite(0.0),
                Value::Point3(x, _, _) if property == "x" => finite(x),
                Value::Point3(_, y, _) if property == "y" => finite(y),
                Value::Point3(_, _, z) if property == "z" => finite(z),
                _ => Err(format!("property '.{property}' expects points")),
            })
            .collect::<Result<Vec<_>, _>>()
            .map(Value::List),
        Value::List(values) if property == "lower" || property == "upper" => {
            let index = if property == "lower" { 0 } else { 1 };
            values
                .get(index)
                .cloned()
                .ok_or_else(|| format!("property '.{property}' requires an interval"))
        }
        Value::Inference(result) => match property {
            "p" | "pvalue" => finite(result.p_value),
            "pleft" => finite(result.p_left),
            "pright" => finite(result.p_right),
            "ptwo" => finite(result.p_two),
            "score" => finite(result.score),
            "stderr" => finite(result.standard_error),
            "estimate" => finite(result.estimate),
            "dof" => result.degrees_freedom.map_or(Ok(Value::Undefined), finite),
            "n" => Ok(Value::Number(result.observations as f64)),
            "lower" | "upper" => result
                .confidence_interval
                .map_or(Ok(Value::Undefined), |ci| {
                    finite(if property == "lower" {
                        ci.lower
                    } else {
                        ci.upper
                    })
                }),
            _ => Err(format!("unknown inference property '.{property}'")),
        },
        Value::Stats(stats) => match property {
            "count" | "n" => Ok(Value::Number(stats.count as f64)),
            "mean" => finite(stats.mean),
            "median" => finite(stats.median),
            "min" => finite(stats.min),
            "max" => finite(stats.max),
            "range" => finite(stats.range),
            "q1" => finite(stats.q1),
            "q3" => finite(stats.q3),
            "var" | "variance" => stats.variance_sample.map_or(Ok(Value::Undefined), finite),
            "varp" | "variancep" => finite(stats.variance_population),
            "stdev" | "stddev" => stats.std_dev_sample.map_or(Ok(Value::Undefined), finite),
            "stdevp" => finite(stats.std_dev_population),
            "var_sample" => stats.variance_sample.map_or(Ok(Value::Undefined), finite),
            "stdev_sample" => stats.std_dev_sample.map_or(Ok(Value::Undefined), finite),
            _ => Err(format!("unknown statistics property '.{property}'")),
        },
        Value::Distribution(d) => {
            if property == "mean" {
                return crate::statistics::distribution_mean(*d)
                    .map_err(|e| e.to_string())?
                    .map_or(Ok(Value::Undefined), finite);
            }
            if (property == "stdev" || property == "stddev")
                && let crate::statistics::Distribution::Normal { std_dev, .. } = *d
            {
                return finite(std_dev);
            }
            let summary = crate::statistics::distribution_summary(*d).map_err(|e| e.to_string())?;
            match property {
                "mean" => summary.mean.map_or(Ok(Value::Undefined), finite),
                "median" => summary.median.map_or(Ok(Value::Undefined), finite),
                "variance" | "var" => summary.variance.map_or(Ok(Value::Undefined), finite),
                "stdev" | "stddev" => summary.std_dev.map_or(Ok(Value::Undefined), finite),
                _ => Err(format!("unknown distribution property '.{property}'")),
            }
        }
        Value::MultivariateNormal { mean, covariance } => match property {
            "mean" => Ok(Value::List(
                mean.iter().copied().map(Value::Number).collect(),
            )),
            "covariance" => Ok(Value::Matrix(crate::matrix::Matrix::clone(&covariance))),
            _ => Err(format!("unknown distribution property '.{property}'")),
        },
        Value::DiscreteDistribution(d) => {
            let weights = d.normalized_weights().map_err(|e| e.to_string())?;
            let mean = d
                .values
                .iter()
                .zip(&weights)
                .map(|(x, w)| x * w)
                .sum::<f64>();
            let variance = d
                .values
                .iter()
                .zip(&weights)
                .map(|(x, w)| (x - mean).powi(2) * w)
                .sum::<f64>();
            match property {
                "mean" => finite(mean),
                "variance" | "var" => finite(variance),
                "stdev" | "stddev" => finite(variance.sqrt()),
                "median" => finite(d.inverse_cdf(0.5).map_err(|e| e.to_string())?),
                _ => Err(format!("unknown distribution property '.{property}'")),
            }
        }
        _ => Err(format!("value has no property '.{property}'")),
    }
}

pub(super) fn positive_count(value: &Value, limit: usize) -> Result<usize, String> {
    let n = num(value.clone())?;
    if n < 0.0 || n.fract() != 0.0 || n > limit as f64 {
        return Err("sample count must be a bounded nonnegative integer".into());
    }
    Ok(n as usize)
}

pub(super) fn validate_slice_bounds(
    first: f64,
    last: f64,
    len: usize,
) -> Result<(usize, usize), String> {
    if !first.is_finite()
        || !last.is_finite()
        || first < 1.0
        || first.fract() != 0.0
        || last < 0.0
        || last.fract() != 0.0
    {
        return Err("slice bounds must be positive integers".into());
    }
    let start = (first as usize - 1).min(len);
    let end = (last as usize).min(len);
    Ok((start, end.max(start)))
}

/// The one-based rows or columns a matrix selector picks (`None` for all of them),
/// each `None` when out of range, and whether the selector was a single number.
pub(super) type MatrixAxis = (Option<Vec<Option<usize>>>, bool);

pub(super) fn eval_matrix_axis(
    selector: Option<&Expr>,
    length: usize,
    context: &Context,
    depth: usize,
    budget: &mut EvaluationState,
) -> Result<MatrixAxis, String> {
    let Some(selector) = selector else {
        return Ok((None, false));
    };
    let mut scalar = false;
    let indices = if let Expr::Slice(start, end) = selector {
        let first = start
            .as_deref()
            .map(|expr| eval(expr, context, depth + 1, budget).and_then(num))
            .transpose()?
            .unwrap_or(1.0);
        let last = end
            .as_deref()
            .map(|expr| eval(expr, context, depth + 1, budget).and_then(num))
            .transpose()?
            .unwrap_or(length as f64);
        let (start, end) = validate_slice_bounds(first, last, length)?;
        (start..end).map(|i| (i + 1) as f64).collect()
    } else {
        match eval(selector, context, depth + 1, budget)? {
            Value::Number(index) => {
                scalar = true;
                vec![index]
            }
            Value::List(values) => values
                .iter()
                .cloned()
                .map(num)
                .collect::<Result<Vec<_>, _>>()?,
            _ => return Err("matrix indices must be numbers, lists, or ranges".into()),
        }
    };
    if indices.is_empty() || indices.len() > MAX_LIST_ITEMS {
        return Err("matrix selector is empty or too large".into());
    }
    let mut result = Vec::with_capacity(indices.len());
    for index in indices {
        // As in Desmos, an index rounds down, so `10(x+1)+1` still picks a row when
        // floating point leaves it at 1.9999999999999996. `None` is out of range.
        result.push(list_position(index, length).map(|i| i + 1));
    }
    Ok((Some(result), scalar))
}

/// The zero-based position a one-based Desmos index names in a list of `length`
/// items: the index rounds down, and nothing below 1 or past the end is a position.
pub(super) fn list_position(index: f64, length: usize) -> Option<usize> {
    let index = index.floor();
    (index.is_finite() && index >= 1.0 && index <= length as f64).then(|| index as usize - 1)
}
/// `infinity` is a real value inside a calculation (`x<infinity`, `arctan(infinity)`),
/// but a result that is still infinite is undefined, as `1/0` already is.
/// Infinite numbers stay (∞ is a value); NaN and points or vectors with an
/// infinite coordinate, which name no place, become undefined.
pub(super) fn settle_infinite(value: Value) -> Value {
    match value {
        Value::Number(n) if n.is_nan() => Value::Undefined,
        Value::Point(x, y) if !(x.is_finite() && y.is_finite()) => Value::Undefined,
        Value::Point3(x, y, z) if !(x.is_finite() && y.is_finite() && z.is_finite()) => {
            Value::Undefined
        }
        Value::List(items) => Value::List(items.into_iter().map(settle_infinite).collect()),
        other => other,
    }
}
pub(super) fn value_size(value: &Value) -> usize {
    let mut total = 0usize;
    let mut pending = vec![value];
    while let Some(current) = pending.pop() {
        total = total.saturating_add(1);
        if total > MAX_VALUE_ITEMS {
            return total;
        }
        match current {
            Value::List(items) => pending.extend(items),
            Value::MultivariateNormal { mean, covariance } => {
                total = total
                    .saturating_add(mean.len())
                    .saturating_add(covariance.rows().saturating_mul(covariance.cols()));
            }
            Value::Vector { start, end } => {
                pending.push(start);
                pending.push(end);
            }
            Value::Polygon(polygon) => total = total.saturating_add(polygon.vertices.len()),
            Value::Triangle(_) => total = total.saturating_add(3),
            Value::Line(_) => total = total.saturating_add(2),
            Value::Arc(_) => total = total.saturating_add(1),
            Value::Angle(_) => total = total.saturating_add(3),
            Value::Plot(plot) => {
                total = total.saturating_add(match &**plot {
                    crate::data_visualization::PlotValue::Histogram(series) => series.bins.len(),
                    crate::data_visualization::PlotValue::DotPlot(plot) => plot.stacks.len(),
                    crate::data_visualization::PlotValue::BoxPlot(plot) => {
                        5usize.saturating_add(plot.displayed_outliers.len())
                    }
                });
            }
            _ => {}
        }
    }
    total
}
pub(super) fn value_depth(value: &Value) -> usize {
    let mut max_depth = 0usize;
    let mut pending = vec![(value, 0usize)];
    while let Some((current, depth)) = pending.pop() {
        max_depth = max_depth.max(depth);
        match current {
            Value::List(items) => pending.extend(items.iter().map(|item| (item, depth + 1))),
            Value::Vector { start, end } => {
                pending.push((start, depth + 1));
                pending.push((end, depth + 1));
            }
            _ => {}
        }
    }
    max_depth
}

pub(super) fn validate_typed_value(value: &Value) -> Result<(), String> {
    match value {
        Value::Vector { start, end } => {
            let (_, _, _, start_3d) = point_coordinates(start)?;
            let (_, _, _, end_3d) = point_coordinates(end)?;
            if start_3d != end_3d {
                return Err("vector endpoints must have the same dimension".into());
            }
        }
        Value::Line(line) => {
            crate::geometry::Line::new(line.point, line.direction, line.dimensions)?;
        }
        Value::Arc(arc) => {
            crate::geometry::Arc::new(arc.center, arc.radius, arc.start_angle, arc.end_angle)?;
        }
        Value::Angle(angle) => {
            if !angle.radians.is_finite() {
                return Err("angle measure must be finite".into());
            }
            crate::constructions::angle(
                angle.a,
                angle.vertex,
                angle.c,
                angle.dimensions,
                angle.directed,
            )?;
        }
        Value::Circle(circle) => {
            if !circle.center.is_finite() || !circle.radius.is_finite() || circle.radius < 0.0 {
                return Err("circle center must be finite and radius nonnegative".into());
            }
        }
        Value::Sphere(sphere) => {
            if !sphere.center.is_finite() || !sphere.radius.is_finite() || sphere.radius < 0.0 {
                return Err("sphere center must be finite and radius nonnegative".into());
            }
        }
        Value::Triangle(triangle) => {
            if triangle.vertices.iter().any(|vertex| !vertex.is_finite()) {
                return Err("triangle vertices must be finite".into());
            }
        }
        Value::Polygon(polygon) => {
            if polygon.vertices.len() > MAX_LIST_ITEMS {
                return Err("polygon has too many vertices".into());
            }
            polygon.validate()?;
        }
        Value::MultivariateNormal { mean, covariance } => {
            if mean.is_empty()
                || mean.len() != covariance.rows()
                || mean.len() != covariance.cols()
                || mean.iter().any(|x| !x.is_finite())
            {
                return Err("invalid multivariate normal dimensions or mean".into());
            }
            let n = mean.len();
            let scale = covariance
                .data()
                .iter()
                .flatten()
                .fold(1.0_f64, |m, x| m.max(x.abs()));
            let tolerance = 1e-12 * scale;
            let mut lower = vec![vec![0.0; n]; n];
            for i in 0..n {
                for j in 0..=i {
                    let value = covariance.data()[i][j];
                    if (value - covariance.data()[j][i]).abs() > tolerance {
                        return Err("multivariate normal covariance must be symmetric".into());
                    }
                    let residual = value - (0..j).map(|k| lower[i][k] * lower[j][k]).sum::<f64>();
                    if i == j {
                        if residual <= 0.0 {
                            return Err(
                                "multivariate normal covariance must be positive definite".into()
                            );
                        }
                        lower[i][j] = residual.sqrt();
                    } else {
                        lower[i][j] = residual / lower[j][j];
                    }
                }
            }
        }
        Value::List(values) => {
            for value in values {
                validate_typed_value(value)?;
            }
        }
        Value::Number(_)
        | Value::Bool(_)
        | Value::Undefined
        | Value::Complex(..)
        | Value::Point(..)
        | Value::Point3(..)
        | Value::Matrix(_)
        | Value::Color(_)
        | Value::Tone(_)
        | Value::Distribution(_)
        | Value::DiscreteDistribution(_)
        | Value::Inference(_)
        | Value::Stats(_)
        | Value::Plot(_) => {}
    }
    Ok(())
}

mod extended_real {
    use serde::{Deserialize, Deserializer, Serializer, de, ser};

    pub fn serialize<S: Serializer>(n: &f64, serializer: S) -> Result<S::Ok, S::Error> {
        if n.is_finite() {
            serializer.serialize_f64(*n)
        } else if n.is_nan() {
            Err(ser::Error::custom("NaN is not a number value"))
        } else {
            serializer.serialize_str(if *n > 0.0 { "Infinity" } else { "-Infinity" })
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<f64, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Number {
            Finite(f64),
            Named(String),
        }
        match Number::deserialize(deserializer)? {
            Number::Finite(n) => Ok(n),
            Number::Named(name) => match name.as_str() {
                "Infinity" => Ok(f64::INFINITY),
                "-Infinity" => Ok(f64::NEG_INFINITY),
                _ => Err(de::Error::custom("expected a number, \"Infinity\" or \"-Infinity\"")),
            },
        }
    }
}

#[cfg(test)]
mod size_report {
    use std::mem::size_of;
    #[test]
    fn print_payload_sizes() {
        println!("Value {}", size_of::<super::Value>());
        println!("Line {}", size_of::<crate::geometry::Line>());
        println!("Arc {}", size_of::<crate::geometry::Arc>());
        println!("Angle {}", size_of::<crate::constructions::Angle>());
        println!("Matrix {}", size_of::<crate::matrix::Matrix>());
        println!("Circle {}", size_of::<crate::geometry::Circle>());
        println!("Polygon {}", size_of::<crate::geometry::Polygon>());
        println!("Sphere {}", size_of::<crate::geometry::Sphere>());
        println!("Triangle {}", size_of::<crate::geometry::Triangle>());
        println!("Color {}", size_of::<crate::interaction::Color>());
        println!("Tone {}", size_of::<crate::tone::Tone>());
        println!("Distribution {}", size_of::<crate::statistics::Distribution>());
        println!("MVN {}", size_of::<(Vec<f64>, crate::matrix::Matrix)>());
        println!("Discrete {}", size_of::<crate::statistics::DiscreteDistribution>());
        println!("Inference {}", size_of::<crate::inference::InferenceResult>());
        println!("Stats {}", size_of::<crate::statistics::SummaryStats>());
        println!("Plot {}", size_of::<crate::data_visualization::PlotValue>());
    }
}
