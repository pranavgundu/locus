use crate::{
    expression::{self, AngleMode, Context, Value},
    geometry::{Polygon, Sphere, Vec2, Vec3},
    graphing::{GraphExpression, GraphKind, Viewport},
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum GeneralizedOutput {
    Value(Value),
    Graphs(Vec<GraphExpression>),
}

#[derive(Debug, Clone)]
enum BindingSource {
    List(Vec<Value>),
    Interval {
        start: f64,
        end: f64,
        open_start: bool,
        open_end: bool,
    },
    Circle {
        center_x: f64,
        center_y: f64,
        radius: f64,
    },
    Path2d(Vec<Vec2>),
    Path3d(Vec<Vec3>),
    Sphere(Sphere),
}
#[derive(Debug, Clone)]
struct Binding {
    name: String,
    source: BindingSource,
}
impl Binding {
    fn is_continuous(&self) -> bool {
        matches!(
            &self.source,
            BindingSource::Interval { .. }
                | BindingSource::Circle { .. }
                | BindingSource::Path2d(_)
                | BindingSource::Path3d(_)
                | BindingSource::Sphere(_)
        )
    }

    fn range_and_parameter(
        &self,
        reserved: &[String],
        angle_mode: AngleMode,
    ) -> (String, f64, f64) {
        match &self.source {
            BindingSource::Interval { start, end, .. } => (self.name.clone(), *start, *end),
            BindingSource::Circle { .. } => {
                let mut parameter = format!("{}_theta", self.name);
                while reserved.contains(&parameter) {
                    parameter.push('_');
                }
                let period = match angle_mode {
                    AngleMode::Radians => std::f64::consts::TAU,
                    AngleMode::Degrees => 360.0,
                };
                (parameter, 0.0, period)
            }
            BindingSource::Path2d(points) => {
                let mut parameter = format!("{}_t", self.name);
                while reserved.contains(&parameter) {
                    parameter.push('_');
                }
                (parameter, 0.0, (points.len() - 1) as f64)
            }
            BindingSource::Path3d(points) => {
                let mut parameter = format!("{}_t", self.name);
                while reserved.contains(&parameter) {
                    parameter.push('_');
                }
                (parameter, 0.0, (points.len() - 1) as f64)
            }
            BindingSource::Sphere(_) => unreachable!("sphere contributes two parameters"),
            BindingSource::List(_) => unreachable!(),
        }
    }
}

pub fn evaluate(
    source: &str,
    context: &Context,
    viewport: Viewport,
) -> Result<GeneralizedOutput, String> {
    viewport.validate()?;
    let (body, binding_source) = split_for(source)?;
    let (groups, matrix_mode) = split_matrix_groups(binding_source)?;
    let mut bindings = Vec::new();
    let mut intervals_seen = 0;
    for group in groups {
        for raw in split_top_level(group, ',')? {
            if raw.trim().is_empty() {
                return Err("generalization contains an empty binding".into());
            }
            let raw = raw.trim();
            let is_interval = !raw
                .split_once('=')
                .is_some_and(|(name, _)| valid_identifier(name.trim()));
            let bind_viewport = if is_interval && intervals_seen > 0 {
                Viewport {
                    x_min: viewport.y_min,
                    x_max: viewport.y_max,
                    ..viewport
                }
            } else {
                viewport
            };
            let binding = parse_binding(raw, context, bind_viewport)?;
            if binding.is_continuous() {
                intervals_seen += 1;
            }
            bindings.push(binding);
        }
    }
    if bindings.is_empty() || bindings.len() > 16 {
        return Err("generalization needs between 1 and 16 bindings".into());
    }
    let mut names = HashSet::new();
    for binding in &bindings {
        if !valid_identifier(&binding.name) || !names.insert(binding.name.clone()) {
            return Err("binding names must be unique identifiers".into());
        }
    }
    if matrix_mode {
        // The parser reads `f(r,c) for r=R; c=C` as a matrix, so a matrix is evaluated like any expression:
        // the same random draws and the same scoping as in a definition or a function body.
        if bindings.len() != 2 || bindings.iter().any(Binding::is_continuous) {
            return Err("matrix generalization requires one row and one column list".into());
        }
        return Ok(GeneralizedOutput::Value(
            expression::compile(source)?.evaluate(context)?,
        ));
    }
    let intervals: Vec<&Binding> = bindings.iter().filter(|b| b.is_continuous()).collect();
    let lists: Vec<&Binding> = bindings
        .iter()
        .filter(|b| matches!(b.source, BindingSource::List(_)))
        .collect();
    if intervals.is_empty() {
        return list_output(body, &bindings, context);
    }
    graph_output(body, &intervals, &lists, context)
}

pub(crate) fn has_bindings(source: &str) -> bool {
    split_for(source).is_ok()
}

pub(crate) fn has_interval_binding(source: &str) -> bool {
    let Ok((_, mut tail)) = split_for(source) else { return false };
    loop {
        let (bindings, rest) = split_for(tail)
            .map_or((tail, None), |(bindings, rest)| (bindings, Some(rest)));
        if let Ok((groups, _)) = split_matrix_groups(bindings)
            && groups
                .into_iter()
                .filter_map(|group| split_top_level(group, ',').ok())
                .flatten()
                .any(|raw| {
                    !raw.trim().split_once('=').is_some_and(|(name, rhs)| {
                        valid_identifier(name.trim()) && !rhs.starts_with('=')
                    })
                })
        {
            return true;
        }
        let Some(rest) = rest else { return false };
        tail = rest;
    }
}

fn split_for(source: &str) -> Result<(&str, &str), String> {
    let bytes = source.as_bytes();
    let (mut depth, mut i) = (0_i32, 0_usize);
    while i + 3 <= bytes.len() {
        match bytes[i] {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            _ => {}
        }
        if depth < 0 {
            return Err("unbalanced delimiters in generalized expression".into());
        }
        if depth == 0 && source[i..].starts_with("for") {
            let left_ok = i == 0 || !is_ident_byte(bytes[i - 1]);
            let end = i + 3;
            let right_ok = end == bytes.len() || !is_ident_byte(bytes[end]);
            if left_ok && right_ok {
                let body = source[..i].trim();
                let bindings = source[end..].trim();
                if body.is_empty() || bindings.is_empty() {
                    return Err("generalization syntax is `expression for bindings`".into());
                }
                return Ok((body, bindings));
            }
        }
        i += source[i..].chars().next().unwrap().len_utf8();
    }
    Err("generalized expression is missing top-level `for`".into())
}

fn split_matrix_groups(source: &str) -> Result<(Vec<&str>, bool), String> {
    let parts = split_top_level(source, ';')?;
    if parts.len() > 2 {
        return Err("matrix generalization has at most one semicolon".into());
    }
    Ok((parts, source_has_top_level(source, ';')?))
}

fn source_has_top_level(source: &str, delimiter: char) -> Result<bool, String> {
    Ok(split_top_level(source, delimiter)?.len() > 1)
}

fn split_top_level(source: &str, delimiter: char) -> Result<Vec<&str>, String> {
    let mut result = Vec::new();
    let (mut depth, mut start) = (0_i32, 0_usize);
    for (i, c) in source.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => {
                depth -= 1;
                if depth < 0 {
                    return Err("unbalanced delimiters".into());
                }
            }
            _ if c == delimiter && depth == 0 => {
                result.push(&source[start..i]);
                start = i + c.len_utf8();
            }
            _ => {}
        }
    }
    if depth != 0 {
        return Err("unbalanced delimiters".into());
    }
    result.push(&source[start..]);
    Ok(result)
}

fn parse_binding(raw: &str, context: &Context, viewport: Viewport) -> Result<Binding, String> {
    if let Some((name, expression)) = raw.split_once('=') {
        let name = name.trim();
        if valid_identifier(name) {
            if expression.starts_with('=') {
                return Err("binding uses a single `=`".into());
            }
            if let Some(source) = parse_circle_source(expression.trim(), context)? {
                return Ok(Binding {
                    name: name.into(),
                    source,
                });
            }
            let value = expression::evaluate(expression.trim(), context)?;
            let geometry = match &value {
                Value::Polygon(polygon) => Some(polygon_path(polygon.clone())?),
                Value::Vector { start, end } => {
                    Some(vector_path((**start).clone(), (**end).clone())?)
                }
                Value::Triangle(triangle) => {
                    if triangle.vertices.iter().any(|point| !point.is_finite()) {
                        return Err("triangle binding vertices must be finite".into());
                    }
                    Some(BindingSource::Path3d(vec![
                        triangle.vertices[0],
                        triangle.vertices[1],
                        triangle.vertices[2],
                        triangle.vertices[0],
                    ]))
                }
                Value::Sphere(sphere) => {
                    if !sphere.center.is_finite()
                        || !sphere.radius.is_finite()
                        || sphere.radius < 0.0
                    {
                        return Err("sphere binding center and radius must be finite and radius nonnegative".into());
                    }
                    Some(BindingSource::Sphere(**sphere))
                }
                _ => None,
            };
            if let Some(source) = geometry {
                return Ok(Binding {
                    name: name.into(),
                    source,
                });
            }
            let values = match value {
                Value::List(v) => v,
                other => vec![other],
            };
            if values.is_empty() {
                return Err("list binding must not be empty".into());
            }
            if values.len() > 10_000 {
                return Err("list binding exceeds 10,000 values".into());
            }
            return Ok(Binding {
                name: name.into(),
                source: BindingSource::List(values),
            });
        }
    }
    parse_interval_binding(raw, context, viewport)
}

fn polygon_path(polygon: Polygon) -> Result<BindingSource, String> {
    polygon.validate()?;
    if polygon.vertices.len() < 2 || polygon.vertices.len() > 10_000 {
        return Err("polygon bindings need 2 to 10,000 vertices".into());
    }
    let mut points = polygon.vertices;
    if points.first() != points.last() {
        points.push(points[0]);
    }
    Ok(BindingSource::Path2d(points))
}

fn vector_path(start: Value, end: Value) -> Result<BindingSource, String> {
    match (start, end) {
        (Value::Point(x1, y1), Value::Point(x2, y2)) => {
            let points = [Vec2 { x: x1, y: y1 }, Vec2 { x: x2, y: y2 }];
            if points.iter().any(|point| !point.is_finite()) {
                return Err("vector binding endpoints must be finite".into());
            }
            Ok(BindingSource::Path2d(points.to_vec()))
        }
        (Value::Point3(x1, y1, z1), Value::Point3(x2, y2, z2)) => {
            let points = [
                Vec3 {
                    x: x1,
                    y: y1,
                    z: z1,
                },
                Vec3 {
                    x: x2,
                    y: y2,
                    z: z2,
                },
            ];
            if points.iter().any(|point| !point.is_finite()) {
                return Err("vector binding endpoints must be finite".into());
            }
            Ok(BindingSource::Path3d(points.to_vec()))
        }
        _ => Err("vector bindings need point endpoints of matching dimension".into()),
    }
}

fn parse_circle_source(
    expression: &str,
    context: &Context,
) -> Result<Option<BindingSource>, String> {
    if let Ok(Value::Circle(circle)) = expression::evaluate(expression, context) {
        if !circle.center.is_finite() || !circle.radius.is_finite() || circle.radius < 0.0 {
            return Err("circle center and radius must be finite and radius non-negative".into());
        }
        return Ok(Some(BindingSource::Circle {
            center_x: circle.center.x,
            center_y: circle.center.y,
            radius: circle.radius,
        }));
    }
    let Some(arguments) = expression
        .strip_prefix("circle(")
        .and_then(|s| s.strip_suffix(')'))
    else {
        return Ok(None);
    };
    let args = split_top_level(arguments, ',')?;
    if args.len() != 2 {
        return Err("circle binding expects a center and radius".into());
    }
    let center_value = expression::evaluate(args[0].trim(), context)?;
    let (center_x, center_y) = match center_value {
        Value::Point(x, y) => (x, y),
        _ => return Err("circle binding center must be a 2D point".into()),
    };
    let radius = expression::evaluate(args[1].trim(), context)?.as_number()?;
    if !center_x.is_finite() || !center_y.is_finite() || !radius.is_finite() || radius < 0.0 {
        return Err("circle center and radius must be finite and radius non-negative".into());
    }
    Ok(Some(BindingSource::Circle {
        center_x,
        center_y,
        radius,
    }))
}

fn parse_interval_binding(
    raw: &str,
    context: &Context,
    viewport: Viewport,
) -> Result<Binding, String> {
    let normalized = raw.replace('≤', "<=").replace('≥', ">=");
    let mut comparisons = Vec::new();
    let mut depth = 0;
    for (i, c) in normalized.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            '<' | '>' if depth == 0 => {
                comparisons.push((i, c, normalized.as_bytes().get(i + 1) == Some(&b'=')))
            }
            _ => {}
        }
    }
    if comparisons.len() != 2 || comparisons[0].1 != comparisons[1].1 {
        return Err(format!("invalid interval binding `{raw}`"));
    }
    let (i, direction, closed_left) = comparisons[0];
    let (j, _, closed_right) = comparisons[1];
    let left = normalized[..i].trim();
    let name = normalized[i + 1 + usize::from(closed_left)..j].trim();
    let right = normalized[j + 1 + usize::from(closed_right)..].trim();
    let (lower, upper, open_start, open_end) = if direction == '<' {
        (left, right, !closed_left, !closed_right)
    } else {
        (right, left, !closed_right, !closed_left)
    };
    if !valid_identifier(name) {
        return Err("invalid interval parameter name".into());
    }
    let start = parse_bound(lower, context, viewport.x_min, viewport.x_max)?;
    let end = parse_bound(upper, context, viewport.x_min, viewport.x_max)?;
    if start >= end {
        return Err("interval bounds must be increasing".into());
    }
    Ok(Binding {
        name: name.into(),
        source: BindingSource::Interval {
            start,
            end,
            open_start,
            open_end,
        },
    })
}

fn parse_bound(
    raw: &str,
    context: &Context,
    neg_infinity: f64,
    pos_infinity: f64,
) -> Result<f64, String> {
    let raw = raw.trim().replace('−', "-");
    let raw = raw.as_str();
    match raw {
        "∞" | "+∞" | "infinity" | "+infinity" => return Ok(pos_infinity),
        "-∞" | "-infinity" => return Ok(neg_infinity),
        _ => {}
    }
    let value = expression::evaluate(raw, context)?.as_number()?;
    if value.is_finite() {
        Ok(value)
    } else if value.is_sign_negative() {
        Ok(neg_infinity)
    } else {
        Ok(pos_infinity)
    }
}

fn list_output(
    body: &str,
    bindings: &[Binding],
    context: &Context,
) -> Result<GeneralizedOutput, String> {
    let mut count = 1_usize;
    for binding in bindings {
        let BindingSource::List(values) = &binding.source else {
            unreachable!()
        };
        count = count
            .checked_mul(values.len())
            .filter(|n| *n <= 10_000)
            .ok_or_else(|| "Cartesian product exceeds 10,000 values".to_string())?;
    }
    let mut outputs = Vec::with_capacity(count);
    enumerate_lists(bindings, 0, &mut context.clone(), body, &mut outputs)?;
    let mut flattened = Vec::new();
    for value in outputs {
        match value {
            Value::List(values) => {
                if flattened.len().saturating_add(values.len()) > 10_000 {
                    return Err("generalized output exceeds 10,000 values".into());
                }
                flattened.extend(values)
            }
            other => flattened.push(other),
        }
        if flattened.len() > 10_000 {
            return Err("generalized output exceeds 10,000 values".into());
        }
    }
    Ok(GeneralizedOutput::Value(Value::List(flattened)))
}

fn enumerate_lists(
    bindings: &[Binding],
    i: usize,
    context: &mut Context,
    body: &str,
    out: &mut Vec<Value>,
) -> Result<(), String> {
    if i == bindings.len() {
        out.push(expression::evaluate(body, context)?);
        return Ok(());
    }
    let BindingSource::List(values) = &bindings[i].source else {
        unreachable!()
    };
    let name = bindings[i].name.clone();
    for value in values {
        let old = context.variables.insert(name.clone(), value.clone());
        enumerate_lists(bindings, i + 1, context, body, out)?;
        if let Some(old) = old {
            context.variables.insert(name.clone(), old);
        } else {
            context.variables.remove(&name);
        }
    }
    Ok(())
}

fn graph_output(
    body: &str,
    intervals: &[&Binding],
    lists: &[&Binding],
    context: &Context,
) -> Result<GeneralizedOutput, String> {
    if intervals.len() > 2 {
        return Err("continuous generalization supports at most two intervals".into());
    }
    let is_sphere = |b: &&Binding| matches!(b.source, BindingSource::Sphere(_));
    if intervals.len() > 1 && intervals.iter().any(is_sphere) {
        return Err("a sphere binding cannot be combined with another continuous binding".into());
    }
    let polar_body;
    let body = if let Some((lhs, rhs)) = crate::document::assignment(body)
        && lhs == "r"
        && intervals.len() == 1
    {
        polar_body = format!("polar(({rhs}),{})", intervals[0].name);
        polar_body.as_str()
    } else {
        body
    };
    // Preserve literal coordinate spelling for geometry bindings such as p.x;
    // those are rewritten below before the scalar expressions are compiled.
    let mut list_combinations = Vec::new();
    enumerate_list_bindings(lists, 0, &mut HashMap::new(), &mut list_combinations)?;
    if list_combinations.len() > 128 {
        return Err("mixed list/interval families are limited to 128 graphs".into());
    }
    // A point-valued definition may mention parameters that only exist in this `for`.
    let (body, _) = crate::graphing::expand_definitions_except(body, context, |name| {
        intervals.iter().chain(lists).any(|binding| binding.name == name)
    });
    // A body with one point is one curve; a body whose value is a list of
    // points, `g(t) + [(0,0), (1,1)]`, is one curve per point.
    let body = body.as_str();
    let lanes = match tuple_coordinates(body) {
        Ok(coordinates) if (2..=3).contains(&coordinates.len()) => vec![coordinates],
        _ => point_lanes(body, intervals, list_combinations.first(), context)
            .or_else(|| {
                expression::coordinate_sources(body, context)
                    .or_else(|| complex_coordinates(body, context))
                    .map(|coordinates| vec![coordinates])
            })
            .ok_or("continuous body must be a 2D or 3D point-valued expression")?,
    };
    if lanes.len() * list_combinations.len() > crate::graphing::MAX_BROADCAST_CURVES {
        return Err("generalized graph family has too many curves".into());
    }
    let dimensions = lanes[0].len();
    if !(2..=3).contains(&dimensions) {
        return Err("continuous body must be a 2D or 3D coordinate tuple".into());
    }
    if intervals.len() == 2 && dimensions != 3 {
        return Err("a surface needs three coordinates and two intervals".into());
    }
    let mut reserved: Vec<String> = intervals
        .iter()
        .chain(lists)
        .map(|binding| binding.name.clone())
        .collect();
    reserved.extend(context.variables.keys().cloned());
    let mut rewritten: Vec<String> = lanes.into_iter().flatten().collect();
    for binding in intervals {
        if let BindingSource::Interval {
            start,
            end,
            open_start,
            open_end,
        } = &binding.source
            && (*open_start || *open_end)
        {
            let lower_op = if *open_start { "<" } else { "<=" };
            let upper_op = if *open_end { "<" } else { "<=" };
            for coordinate in &mut rewritten {
                *coordinate = format!(
                    "restrict(({coordinate}),{start}{lower_op}{}{upper_op}{end})",
                    binding.name
                );
            }
        }
        if matches!(
            &binding.source,
            BindingSource::Circle { .. } | BindingSource::Path2d(_) | BindingSource::Path3d(_)
        ) {
            for coordinate in &mut rewritten {
                *coordinate =
                    substitute_path_or_circle(coordinate, binding, &reserved, context.angle_mode)?;
            }
        }
    }
    for coordinate in &rewritten {
        expression::compile(coordinate)?;
    }
    let mut graphs = Vec::with_capacity(list_combinations.len());
    let families = list_combinations
        .iter()
        .flat_map(|values| rewritten.chunks(dimensions).map(move |lane| (values, lane)));
    for (index, (values, lane)) in families.enumerate() {
        let substituted: Vec<String> = lane.iter().map(|s| substitute(s, values)).collect();
        let kind =
            if intervals.len() == 1 && matches!(&intervals[0].source, BindingSource::Sphere(_)) {
                if substituted.len() != 3 {
                    return Err("a sphere binding needs a three-coordinate body".into());
                }
                let (u_parameter, v_parameter) = sphere_parameters(intervals[0], &reserved);
                let sphere = match &intervals[0].source {
                    BindingSource::Sphere(sphere) => *sphere,
                    _ => unreachable!(),
                };
                let spherical = substitute_sphere_coordinates(
                    &substituted,
                    &intervals[0].name,
                    sphere,
                    &u_parameter,
                    &v_parameter,
                );
                let (u_start, u_end, v_start, v_end) = match context.angle_mode {
                    AngleMode::Radians => (0.0, std::f64::consts::TAU, 0.0, std::f64::consts::PI),
                    AngleMode::Degrees => (0.0, 360.0, 0.0, 180.0),
                };
                GraphKind::ParametricSurface3d {
                    x_expression: spherical[0].clone(),
                    y_expression: spherical[1].clone(),
                    z_expression: spherical[2].clone(),
                    u_parameter,
                    v_parameter,
                    u_start,
                    u_end,
                    v_start,
                    v_end,
                    color_expression: None,
                }
            } else if intervals.len() == 1 && substituted.len() == 2 {
                let (parameter, start, end) =
                    intervals[0].range_and_parameter(&reserved, context.angle_mode);
                GraphKind::Parametric {
                    x_expression: substituted[0].clone(),
                    y_expression: substituted[1].clone(),
                    parameter,
                    start,
                    end,
                }
            } else if intervals.len() == 1 {
                let (parameter, start, end) =
                    intervals[0].range_and_parameter(&reserved, context.angle_mode);
                GraphKind::ParametricCurve3d {
                    x_expression: substituted[0].clone(),
                    y_expression: substituted[1].clone(),
                    z_expression: substituted[2].clone(),
                    parameter,
                    start,
                    end,
                }
            } else {
                let (u_parameter, u_start, u_end) =
                    intervals[0].range_and_parameter(&reserved, context.angle_mode);
                let (v_parameter, v_start, v_end) =
                    intervals[1].range_and_parameter(&reserved, context.angle_mode);
                GraphKind::ParametricSurface3d {
                    x_expression: substituted[0].clone(),
                    y_expression: substituted[1].clone(),
                    z_expression: substituted[2].clone(),
                    u_parameter,
                    v_parameter,
                    u_start,
                    u_end,
                    v_start,
                    v_end,
                    color_expression: None,
                }
            };
        graphs.push(GraphExpression {
            id: format!("generalized-{index}"),
            kind,
            visible: true,
        });
    }
    if graphs.is_empty() {
        return Err("generalized graph family is empty".into());
    }
    Ok(GeneralizedOutput::Graphs(graphs))
}

/// The coordinates of each point when `body` is a list of points in its
/// interval parameters: `((body)[k]).x`, `.y` and, in space, `.z`.
fn point_lanes(
    body: &str,
    intervals: &[&Binding],
    values: Option<&HashMap<String, Value>>,
    context: &Context,
) -> Option<Vec<Vec<String>>> {
    let mut probe = context.clone();
    for binding in intervals {
        let BindingSource::Interval { start, end, .. } = &binding.source else {
            return None;
        };
        let at = start + 0.31 * (end - start);
        probe.variables.insert(binding.name.clone(), Value::Number(at));
    }
    let source = values.map_or_else(|| body.to_string(), |values| substitute(body, values));
    let Ok(Value::List(items)) = expression::evaluate(&source, &probe) else {
        return None;
    };
    let three_d = items.iter().any(|v| matches!(v, Value::Point3(..)));
    let points = items
        .iter()
        .all(|v| matches!(v, Value::Point(..) | Value::Point3(..) | Value::Undefined));
    if items.is_empty() || !points {
        return None;
    }
    let axes: &[&str] = if three_d { &["x", "y", "z"] } else { &["x", "y"] };
    // Each item of a literal list is its own curve; anything else is indexed.
    let literal = crate::graphing::literal_list_items(body).filter(|parts| parts.len() == items.len());
    Some(
        (1..=items.len())
            .map(|k| {
                let item = literal.as_ref().map_or_else(|| format!("({body})[{k}]"), |parts| parts[k - 1].to_string());
                axes.iter().map(|axis| format!("({item}).{axis}")).collect()
            })
            .collect(),
    )
}

fn enumerate_list_bindings(
    bindings: &[&Binding],
    i: usize,
    values: &mut HashMap<String, Value>,
    out: &mut Vec<HashMap<String, Value>>,
) -> Result<(), String> {
    if i == bindings.len() {
        out.push(values.clone());
        return Ok(());
    }
    let BindingSource::List(items) = &bindings[i].source else {
        unreachable!()
    };
    for value in items {
        values.insert(bindings[i].name.clone(), value.clone());
        enumerate_list_bindings(bindings, i + 1, values, out)?;
        values.remove(&bindings[i].name);
        if out.len() > 128 {
            return Err("mixed list/interval families are limited to 128 graphs".into());
        }
    }
    Ok(())
}

fn substitute_path_or_circle(
    source: &str,
    binding: &Binding,
    reserved: &[String],
    angle_mode: AngleMode,
) -> Result<String, String> {
    let (parameter, _, _) = binding.range_and_parameter(reserved, angle_mode);
    let chars: Vec<char> = source.chars().collect();
    let mut result = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii_alphabetic() || chars[i] == '_' {
            let start = i;
            i += 1;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let identifier: String = chars[start..i].iter().collect();
            if identifier == binding.name && i + 1 < chars.len() && chars[i] == '.' {
                let component = chars[i + 1];
                if matches!(component, 'x' | 'y' | 'z')
                    && (i + 2 == chars.len()
                        || !(chars[i + 2].is_ascii_alphanumeric() || chars[i + 2] == '_'))
                {
                    let expression = match &binding.source {
                        BindingSource::Circle {
                            center_x,
                            center_y,
                            radius,
                        } if component == 'x' || component == 'y' => {
                            let center = if component == 'x' { center_x } else { center_y };
                            format!(
                                "({center}+{radius}*{}({parameter}))",
                                if component == 'x' { "cos" } else { "sin" }
                            )
                        }
                        BindingSource::Path2d(points) if component != 'z' => {
                            let values: Vec<f64> = points
                                .iter()
                                .map(|p| if component == 'x' { p.x } else { p.y })
                                .collect();
                            piecewise_path_expression(&values, &parameter)
                        }
                        BindingSource::Path3d(points) => {
                            let values: Vec<f64> = points
                                .iter()
                                .map(|p| match component {
                                    'x' => p.x,
                                    'y' => p.y,
                                    _ => p.z,
                                })
                                .collect();
                            piecewise_path_expression(&values, &parameter)
                        }
                        _ => {
                            return Err(format!(
                                "geometry binding '{}' has no {component} coordinate",
                                binding.name
                            ));
                        }
                    };
                    result.push_str(&expression);
                    i += 2;
                    continue;
                }
            }
            result.push_str(&identifier);
        } else {
            result.push(chars[i]);
            i += 1;
        }
    }
    Ok(result)
}

fn piecewise_path_expression(values: &[f64], parameter: &str) -> String {
    let mut expression = format!(
        "{}+({}-{})*({parameter}-{})",
        values[values.len() - 2],
        values[values.len() - 1],
        values[values.len() - 2],
        values.len() - 2
    );
    for index in (0..values.len() - 2).rev() {
        let line = format!(
            "{}+({}-{})*({parameter}-{index})",
            values[index],
            values[index + 1],
            values[index]
        );
        expression = format!("if({parameter}<{}, {line}, {expression})", index + 1);
    }
    format!("({expression})")
}

fn sphere_parameters(binding: &Binding, reserved: &[String]) -> (String, String) {
    let mut u = format!("{}_u", binding.name);
    while reserved.contains(&u) {
        u.push('_');
    }
    let mut v = format!("{}_v", binding.name);
    while reserved.contains(&v) || v == u {
        v.push('_');
    }
    (u, v)
}

fn substitute_sphere_coordinates(
    coordinates: &[String],
    binding_name: &str,
    sphere: Sphere,
    u_parameter: &str,
    v_parameter: &str,
) -> Vec<String> {
    let (x, y, z) = (sphere.center.x, sphere.center.y, sphere.center.z);
    let r = sphere.radius;
    let replacements = [
        (
            "x",
            format!("({x}+{r}*cos({v_parameter})*cos({u_parameter}))"),
        ),
        (
            "y",
            format!("({y}+{r}*cos({v_parameter})*sin({u_parameter}))"),
        ),
        ("z", format!("({z}+{r}*sin({v_parameter}))")),
    ];
    coordinates
        .iter()
        .map(|coordinate| replace_binding_components(coordinate, binding_name, &replacements))
        .collect()
}

fn replace_binding_components(
    source: &str,
    binding_name: &str,
    replacements: &[(&str, String)],
) -> String {
    let chars: Vec<char> = source.chars().collect();
    let name: Vec<char> = binding_name.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii_alphabetic() || chars[i] == '_' {
            let start = i;
            i += 1;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            if chars[start..i] == name && i + 1 < chars.len() && chars[i] == '.' {
                let component: String = chars[i + 1..i + 2].iter().collect();
                if let Some((_, replacement)) =
                    replacements.iter().find(|(key, _)| *key == component)
                {
                    out.push_str(replacement);
                    i += 2;
                    continue;
                }
            }
            out.extend(chars[start..i].iter());
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

fn tuple_coordinates(body: &str) -> Result<Vec<String>, String> {
    let trimmed = body.trim();
    if !trimmed.starts_with('(') || !trimmed.ends_with(')') {
        return Err("continuous body must be a coordinate tuple".into());
    }
    let inner = &trimmed[1..trimmed.len() - 1];
    let coords: Vec<String> = split_top_level(inner, ',')?
        .into_iter()
        .map(|s| s.trim().to_string())
        .collect();
    if coords.iter().any(String::is_empty) {
        return Err("coordinate tuple contains an empty expression".into());
    }
    Ok(coords)
}

fn substitute(source: &str, values: &HashMap<String, Value>) -> String {
    let mut out = String::new();
    let mut chars = source.chars().peekable();
    while let Some(c) = chars.next() {
        if c.is_ascii_alphabetic() || c == '_' {
            let mut id = String::from(c);
            while chars
                .peek()
                .is_some_and(|c| c.is_ascii_alphanumeric() || *c == '_')
            {
                id.push(chars.next().unwrap());
            }
            let exponent = out
                .chars()
                .last()
                .is_some_and(|p| p.is_ascii_digit() || p == '.')
                && id.len() > 1
                && matches!(id.as_bytes()[0], b'e' | b'E')
                && id[1..].bytes().all(|b| b.is_ascii_digit());
            if exponent {
                out.push_str(&id);
            } else if let Some(value) = values.get(&id) {
                match value {
                    Value::Number(n) if *n < 0.0 || (*n == 0.0 && n.is_sign_negative()) => {
                        out.push_str(&format!("({n})"))
                    }
                    Value::Number(n) => out.push_str(&n.to_string()),
                    Value::Point(x, y) => out.push_str(&format!("({x},{y})")),
                    Value::Complex(x, y) => out.push_str(&format!("({x}+{y}i)")),
                    _ => out.push_str(&id),
                }
            } else {
                out.push_str(&id);
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn valid_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}
fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// In complex mode a complex number is a point of the plane, so a complex-valued
/// body such as `e^{i t}` traces the curve (real, imaginary).
pub(crate) fn complex_coordinates(body: &str, context: &Context) -> Option<Vec<String>> {
    if !context.complex_mode {
        return None;
    }
    expression::compile(body).ok()?;
    Some(vec![format!("real({body})"), format!("imag({body})")])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Triangle;
    fn viewport() -> Viewport {
        Viewport {
            x_min: -10.0,
            x_max: 10.0,
            y_min: -5.0,
            y_max: 5.0,
        }
    }

    #[test]
    fn list_cartesian_product_and_matrix() {
        let c = Context::default();
        let points = evaluate("(a,b) for a=[1,2,3], b=[4,5]", &c, viewport()).unwrap();
        let GeneralizedOutput::Value(Value::List(values)) = points else {
            panic!("expected list")
        };
        assert_eq!(values.len(), 6);
        let GeneralizedOutput::Value(Value::Matrix(matrix)) =
            evaluate("i+j for i=[1,2,3];j=[1,2,3,4,5]", &c, viewport()).unwrap()
        else {
            panic!("expected matrix")
        };
        assert_eq!(matrix.rows(), 3);
        assert_eq!(matrix.cols(), 5);
        assert_eq!(matrix.data()[2][4], 8.0);
    }

    #[test]
    fn a_sphere_with_another_continuous_binding_is_an_error() {
        for source in [
            "(p.x,p.y,t) for p=sphere((0,0,0),1), 0<=t<=1",
            "(p.x,p.y,p.z) for p=sphere((0,0,0),1), q=circle((0,0),1)",
            "(p.x,p.y,q.z) for p=sphere((0,0,0),1), q=sphere((0,0,0),2)",
        ] {
            let error = evaluate(source, &Context::default(), viewport()).unwrap_err();
            assert!(error.contains("sphere"), "{source}: {error}");
        }
    }

    #[test]
    fn intervals_create_parametric_curve_and_surface() {
        let c = Context::default();
        let GeneralizedOutput::Graphs(curves) =
            evaluate("(cos c,sin c) for 0<=c<=2*pi", &c, viewport()).unwrap()
        else {
            panic!("expected curve")
        };
        assert!(
            matches!(&curves[0].kind, GraphKind::Parametric { parameter, .. } if parameter == "c")
        );
        let GeneralizedOutput::Graphs(surface) =
            evaluate("(cos c,sin c,h) for 0<=c<=2*pi, 0<=h<=3", &c, viewport()).unwrap()
        else {
            panic!("expected surface")
        };
        assert!(matches!(
            &surface[0].kind,
            GraphKind::ParametricSurface3d { .. }
        ));
    }

    #[test]
    fn mixed_family_substitutes_values_and_bounds_infinity() {
        let c = Context::default();
        let GeneralizedOutput::Graphs(graphs) = evaluate(
            "(a*cos t,a*sin t) for a=[1,2,3], -infinity<=t<=infinity",
            &c,
            viewport(),
        )
        .unwrap() else {
            panic!("expected curves")
        };
        assert_eq!(graphs.len(), 3);
        assert!(
            matches!(&graphs[0].kind, GraphKind::Parametric { x_expression, start, end, .. } if x_expression.contains('1') && *start == -10.0 && *end == 10.0)
        );
    }

    #[test]
    fn circle_binding_becomes_parametric_graph_and_supports_mixed_families() {
        let c = Context::default();
        let GeneralizedOutput::Graphs(circle) =
            evaluate("(p.x,2p.y) for p=circle((1,-2),3)", &c, viewport()).unwrap()
        else {
            panic!("expected a circle curve")
        };
        assert!(matches!(
            &circle[0].kind,
            GraphKind::Parametric { parameter, x_expression, y_expression, start, end }
                if parameter == "p_theta"
                    && x_expression.contains("1")
                    && x_expression.contains("cos(p_theta)")
                    && y_expression.contains("sin(p_theta)")
                    && *start == 0.0
                    && (*end - std::f64::consts::TAU).abs() < 1e-12
        ));

        let GeneralizedOutput::Graphs(family) =
            evaluate("(a*p.x,p.y) for a=[2,3], p=circle((0,0),1)", &c, viewport()).unwrap()
        else {
            panic!("expected a family of curves")
        };
        assert_eq!(family.len(), 2);
        assert!(
            matches!(&family[0].kind, GraphKind::Parametric { x_expression, .. } if x_expression.contains("2*"))
        );

        let mut c = Context::default();
        c.variables.insert(
            "existing_circle".into(),
            Value::Circle(
                crate::geometry::Circle::new(crate::geometry::Vec2 { x: 2.0, y: 3.0 }, 4.0)
                    .unwrap(),
            ),
        );
        let GeneralizedOutput::Graphs(existing) =
            evaluate("(p.x,p.y) for p=existing_circle", &c, viewport()).unwrap()
        else {
            panic!("expected a curve over the bound circle object")
        };
        assert!(matches!(&existing[0].kind, GraphKind::Parametric { .. }));
    }

    #[test]
    fn polygon_vector_triangle_and_sphere_bindings_create_continuous_geometry() {
        let mut c = Context::default();
        c.variables.insert(
            "poly".into(),
            Value::Polygon(Polygon {
                vertices: vec![
                    Vec2 { x: 0.0, y: 0.0 },
                    Vec2 { x: 2.0, y: 0.0 },
                    Vec2 { x: 1.0, y: 2.0 },
                ],
            }),
        );
        c.variables.insert(
            "seg".into(),
            Value::Vector {
                start: Box::new(Value::Point3(0.0, 0.0, 0.0)),
                end: Box::new(Value::Point3(1.0, 2.0, 3.0)),
            },
        );
        c.variables.insert(
            "tri".into(),
            Value::triangle(
                Triangle::new([
                    Vec3 {
                        x: 0.0,
                        y: 0.0,
                        z: 0.0,
                    },
                    Vec3 {
                        x: 1.0,
                        y: 0.0,
                        z: 0.0,
                    },
                    Vec3 {
                        x: 0.0,
                        y: 1.0,
                        z: 0.0,
                    },
                ])
                .unwrap(),
            ),
        );
        c.variables.insert(
            "ball".into(),
            Value::sphere(
                Sphere::new(
                    Vec3 {
                        x: 1.0,
                        y: 2.0,
                        z: 3.0,
                    },
                    2.0,
                )
                .unwrap(),
            ),
        );

        let GeneralizedOutput::Graphs(polygon) =
            evaluate("(p.x,p.y) for p=poly", &c, viewport()).unwrap()
        else {
            panic!("expected polygon path graph")
        };
        assert!(
            matches!(&polygon[0].kind, GraphKind::Parametric { start, end, .. } if *start == 0.0 && *end == 3.0)
        );
        let polygon_sample = crate::graphing::sample_graphs_with_context(
            &polygon,
            viewport(),
            crate::graphing::SamplingOptions {
                samples: 16,
                ..crate::graphing::SamplingOptions::default()
            },
            &c,
        )
        .unwrap();
        assert!(!polygon_sample[0].segments.is_empty());
        let GeneralizedOutput::Graphs(vector) =
            evaluate("(v.x,v.y,v.z) for v=seg", &c, viewport()).unwrap()
        else {
            panic!("expected vector curve")
        };
        assert!(matches!(
            &vector[0].kind,
            GraphKind::ParametricCurve3d { .. }
        ));
        let GeneralizedOutput::Graphs(triangle) =
            evaluate("(t.x,t.y,t.z) for t=tri", &c, viewport()).unwrap()
        else {
            panic!("expected triangle boundary")
        };
        assert!(matches!(
            &triangle[0].kind,
            GraphKind::ParametricCurve3d { .. }
        ));
        let GeneralizedOutput::Graphs(sphere) =
            evaluate("(b.x,b.y,b.z) for b=ball", &c, viewport()).unwrap()
        else {
            panic!("expected sphere surface")
        };
        assert!(matches!(
            &sphere[0].kind,
            GraphKind::ParametricSurface3d { .. }
        ));
        let sphere_sample = crate::graphing::sample_graphs_with_context(
            &sphere,
            viewport(),
            crate::graphing::SamplingOptions {
                contour_resolution: 8,
                ..crate::graphing::SamplingOptions::default()
            },
            &c,
        )
        .unwrap();
        assert!(!sphere_sample[0].surface_triangles.is_empty());
    }
}
