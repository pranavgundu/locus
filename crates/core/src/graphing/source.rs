use super::{
    BoundaryStyle, GraphExpression, GraphKind, InequalityRelation, LineStyle, MAX_BROADCAST_CURVES,
    Point, compile_restricted, detect_parameter, find_comparison, has_top_level_logic,
    reduce_polar_period, replace_identifier, source_has_identifier, split_call_arguments,
    split_point_pair, split_point_triple, split_restrictions, top_level_comparisons, wrapped_call,
};
use crate::expression::{AngleMode, Context, Value, evaluate};
use crate::geometry::Vec3;

/// Largest radius traced for a relation that gives the angle as a function of radius.
const POLAR_RADIUS_LIMIT: f64 = 1.0e4;

fn geometry_group(id: &str, values: &[Value]) -> Option<GraphExpression> {
    // An undefined item draws nothing but keeps its place, so item k of a
    // color list still paints item k.
    let items = values
        .iter()
        .map(|value| {
            Some(match value.clone() {
                Value::Undefined => GraphKind::Points { points: vec![] },
                Value::Circle(circle) => GraphKind::Circle { circle },
                Value::Line(line) if line.dimensions == 2 => GraphKind::Line2d { line: *line },
                Value::Line(line) => GraphKind::Line3d { line: *line },
                Value::Arc(arc) => GraphKind::Arc { arc: *arc },
                Value::Polygon(polygon) => GraphKind::Polygon {
                    vertices: polygon
                        .vertices
                        .into_iter()
                        .map(|p| Point { x: p.x, y: p.y })
                        .collect(),
                },
                Value::Sphere(sphere) => GraphKind::Sphere3d {
                    sphere: *sphere,
                    color_expression: None,
                },
                Value::Triangle(triangle) => GraphKind::Triangle3d {
                    triangle: *triangle,
                    color_expression: None,
                },
                Value::Point(x, y) => GraphKind::Points {
                    points: vec![Point { x, y }],
                },
                Value::Point3(x, y, z) => GraphKind::Points3d {
                    points: vec![Vec3 { x, y, z }],
                },
                Value::Vector { start, end } => vector_graph(*start, *end)?,
                // A list inside the list draws each of its items, at any depth.
                Value::List(inner) if inner.is_empty() => GraphKind::Points { points: vec![] },
                Value::List(inner) => geometry_group(id, &inner).map_or(GraphKind::Points { points: vec![] }, |g| g.kind),
                _ => return None,
            })
        })
        .collect::<Option<Vec<_>>>()?;
    fn drawn(value: &Value) -> bool {
        match value {
            Value::Undefined => false,
            Value::List(items) => items.iter().any(drawn),
            _ => true,
        }
    }
    let drawn = values.iter().any(drawn);
    (drawn && !items.is_empty()).then(|| GraphExpression {
        id: id.into(),
        kind: GraphKind::Group { items },
        visible: true,
    })
}

pub fn classify_source(
    id: &str,
    source: &str,
    context: &Context,
) -> Result<GraphExpression, String> {
    let source = crate::expression::normalize_symbols(source);
    // `(a,b) for a=[…], b=[…]` is a list of points; its bindings' `=` must not
    // be read as an equation. Continuous-domain `for` rows are handled by the
    // scene's generalized graph pass and do not evaluate to points here.
    if crate::generalize::has_bindings(&source)
        && let Some(kind) = evaluate(&source, context)
            .ok()
            .as_ref()
            .and_then(generalized_points)
    {
        return Ok(GraphExpression {
            id: id.into(),
            kind,
            visible: true,
        });
    }
    if let Some(kind) = complex_curve(&source, context) {
        let mut graph = GraphExpression {
            id: id.into(),
            kind,
            visible: true,
        };
        if let Some(items) = broadcast_lists(&graph.kind, context) {
            graph.kind = GraphKind::Group { items };
        }
        return Ok(graph);
    }
    if let Some(items) = point_list_curves(&source, context) {
        return Ok(GraphExpression {
            id: id.into(),
            kind: GraphKind::Group { items },
            visible: true,
        });
    }
    let mut graph = classify_single(id, &source, context)?;
    if let Some(items) = broadcast_lists(&graph.kind, context) {
        graph.kind = GraphKind::Group { items };
    }
    Ok(graph)
}

/// An expression in `t` whose value is a list of points, such as
/// `g(t) + [(0,0), (1,1)]` or a function returning several points, traces one
/// curve per item over 0 ≤ t ≤ 1, as a single point in `t` traces one.
fn point_list_curves(source: &str, context: &Context) -> Option<Vec<GraphKind>> {
    if context.variables.contains_key("t")
        || source.contains(['=', '<', '>', '~'])
        || evaluate(source, context).is_ok()
    {
        return None;
    }
    let (syntax, groups) = split_restrictions(source).unwrap_or((source, Vec::new()));
    let suffix: String = groups.iter().map(|g| format!(" {{{g}}}")).collect();
    let mut probe = context.clone();
    probe.variables.insert("t".into(), Value::Number(0.31));
    let Ok(Value::List(items)) = evaluate(syntax, &probe) else {
        return None;
    };
    let three_d = items.iter().any(|v| matches!(v, Value::Point3(..)));
    let points = items
        .iter()
        .all(|v| matches!(v, Value::Point(..) | Value::Point3(..) | Value::Undefined));
    if !points || items.is_empty() || items.len() > MAX_BROADCAST_CURVES {
        return None;
    }
    let literal = super::literal_list_items(syntax).filter(|parts| parts.len() == items.len());
    Some(
        (1..=items.len())
            .map(|k| {
                let item = literal.as_ref().map_or_else(|| format!("({syntax})[{k}]"), |parts| parts[k - 1].to_string());
                let coordinate = |axis: &str| format!("({item}).{axis}{suffix}");
                if three_d {
                    GraphKind::ParametricCurve3d {
                        x_expression: coordinate("x"),
                        y_expression: coordinate("y"),
                        z_expression: coordinate("z"),
                        parameter: "t".into(),
                        start: 0.0,
                        end: 1.0,
                    }
                } else {
                    GraphKind::Parametric {
                        x_expression: coordinate("x"),
                        y_expression: coordinate("y"),
                        parameter: "t".into(),
                        start: 0.0,
                        end: 1.0,
                    }
                }
            })
            .collect(),
    )
}

/// In complex mode an expression in `t` with complex values, such as `e^{i t}`,
/// is a curve in the plane: its real part across, its imaginary part up.
fn complex_curve(source: &str, context: &Context) -> Option<GraphKind> {
    if !context.complex_mode
        || context.variables.contains_key("t")
        || source.contains(['=', '<', '>', '~'])
        || evaluate(source, context).is_ok()
    {
        return None;
    }
    let mut probe = context.clone();
    probe.variables.insert("t".into(), Value::Number(0.31));
    let complex = |value: &Value| matches!(value, Value::Complex(_, im) if *im != 0.0);
    let traced = match evaluate(source, &probe).ok()? {
        Value::List(items) => items.iter().any(complex),
        value => complex(&value),
    };
    traced.then(|| GraphKind::Parametric {
        x_expression: format!("real({source})"),
        y_expression: format!("imag({source})"),
        parameter: "t".into(),
        start: 0.0,
        end: 1.0,
    })
}

/// A parametric curve or surface with a list in a coordinate, `(cos t + [1,2], sin t)`,
/// is one curve per item, as with explicit graphs. Lists in different coordinates
/// pair up item by item and the shortest decides the count.
fn broadcast_parametric(kind: &GraphKind, context: &Context) -> Option<Vec<GraphKind>> {
    let components: Vec<&String> = match kind {
        GraphKind::Parametric {
            x_expression,
            y_expression,
            ..
        }
        | GraphKind::ParametricDynamic {
            x_expression,
            y_expression,
            ..
        } => vec![x_expression, y_expression],
        GraphKind::ParametricCurve3d {
            x_expression,
            y_expression,
            z_expression,
            ..
        }
        | GraphKind::ParametricSurface3d {
            x_expression,
            y_expression,
            z_expression,
            ..
        } => vec![x_expression, y_expression, z_expression],
        _ => return None,
    };
    let mut probe = context.clone();
    for (name, value) in [("t", 0.31), ("u", 0.37), ("v", 0.41), ("theta", 0.29)] {
        probe
            .variables
            .entry(name.into()).or_insert(Value::Number(value));
    }
    let mut count = None::<usize>;
    let mut listed = Vec::with_capacity(components.len());
    for component in &components {
        let (syntax, _) = split_restrictions(component).unwrap_or((component.as_str(), Vec::new()));
        match evaluate(syntax, &probe) {
            Ok(Value::List(values)) => {
                if !values
                    .iter()
                    .all(|v| matches!(v, Value::Number(_) | Value::Undefined))
                {
                    return None;
                }
                count = Some(count.map_or(values.len(), |n| n.min(values.len())));
                listed.push(true);
            }
            _ => listed.push(false),
        }
    }
    let count = count.filter(|n| (1..=MAX_BROADCAST_CURVES).contains(n))?;
    let lane = |component: &str, listed: bool, k: usize| {
        if !listed {
            return component.to_string();
        }
        let (syntax, groups) = split_restrictions(component).unwrap_or((component, Vec::new()));
        let suffix: String = groups.iter().map(|g| format!(" {{{g}}}")).collect();
        format!("({syntax})[{k}]{suffix}")
    };
    Some(
        (1..=count)
            .map(|k| {
                let c: Vec<String> = components
                    .iter()
                    .zip(&listed)
                    .map(|(component, listed)| lane(component, *listed, k))
                    .collect();
                let mut item = kind.clone();
                match &mut item {
                    GraphKind::Parametric {
                        x_expression,
                        y_expression,
                        ..
                    }
                    | GraphKind::ParametricDynamic {
                        x_expression,
                        y_expression,
                        ..
                    } => {
                        *x_expression = c[0].clone();
                        *y_expression = c[1].clone();
                    }
                    GraphKind::ParametricCurve3d {
                        x_expression,
                        y_expression,
                        z_expression,
                        ..
                    }
                    | GraphKind::ParametricSurface3d {
                        x_expression,
                        y_expression,
                        z_expression,
                        ..
                    } => {
                        *x_expression = c[0].clone();
                        *y_expression = c[1].clone();
                        *z_expression = c[2].clone();
                    }
                    _ => unreachable!("filtered above"),
                }
                item
            })
            .collect(),
    )
}

fn broadcast_lists(kind: &GraphKind, context: &Context) -> Option<Vec<GraphKind>> {
    if let Some(items) = broadcast_parametric(kind, context) {
        return Some(items);
    }
    let expression = match kind {
        GraphKind::Function { expression }
        | GraphKind::Implicit { expression }
        | GraphKind::Inequality { expression, .. }
        | GraphKind::Polar { expression, .. } => expression,
        _ => return None,
    };
    let (syntax, groups) = split_restrictions(expression).unwrap_or((expression, Vec::new()));
    let suffix: String = groups.iter().map(|g| format!(" {{{g}}}")).collect();
    let mut probe = context.clone();
    for (name, value) in [("x", 0.37), ("y", 0.41), ("theta", 0.29), ("t", 0.31)] {
        probe
            .variables
            .entry(name.into()).or_insert(Value::Number(value));
    }
    let Ok(Value::List(values)) = evaluate(syntax, &probe) else {
        return None;
    };
    // One curve per number, at any depth: `[[1,2],[3]]x` is three lines, indexed `[1][1]`, `[1][2]`, `[2][1]`.
    let mut paths = Vec::new();
    if !number_paths(&values, &mut Vec::new(), &mut paths) || paths.is_empty() || paths.len() > MAX_BROADCAST_CURVES {
        return None;
    }
    let lane = |path: &Vec<usize>| {
        let index: String = path.iter().map(|k| format!("[{k}]")).collect();
        format!("({syntax}){index}{suffix}")
    };
    Some(
        paths
            .iter()
            .map(|k| match kind {
                GraphKind::Function { .. } => GraphKind::Function {
                    expression: lane(k),
                },
                GraphKind::Implicit { .. } => GraphKind::Implicit {
                    expression: lane(k),
                },
                GraphKind::Inequality { relation, .. } => GraphKind::Inequality {
                    expression: lane(k),
                    relation: *relation,
                },
                GraphKind::Polar {
                    parameter,
                    start,
                    end,
                    ..
                } => GraphKind::Polar {
                    expression: lane(k),
                    parameter: parameter.clone(),
                    start: *start,
                    end: *end,
                },
                _ => unreachable!("filtered above"),
            })
            .collect(),
    )
}

/// The 1-based index paths of the numbers in a list, at any depth; false if it holds anything else.
fn number_paths(values: &[Value], prefix: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) -> bool {
    for (i, value) in values.iter().enumerate() {
        prefix.push(i + 1);
        let ok = match value {
            Value::Number(_) | Value::Undefined => {
                out.push(prefix.clone());
                out.len() <= MAX_BROADCAST_CURVES
            }
            Value::List(inner) => number_paths(inner, prefix, out),
            _ => false,
        };
        prefix.pop();
        if !ok {
            return false;
        }
    }
    true
}

fn classify_single(id: &str, source: &str, context: &Context) -> Result<GraphExpression, String> {
    let source = source.trim();
    if source.is_empty() {
        return Err("graph expression is empty".into());
    }
    for (name, build) in [("slopefield", 0u8), ("gradient", 1u8)] {
        if let Some(expression) = wrapped_call(source, name) {
            compile_restricted(expression)?;
            return Ok(GraphExpression {
                id: id.into(),
                kind: if build == 0 {
                    GraphKind::SlopeField {
                        expression: expression.into(),
                    }
                } else {
                    GraphKind::Gradient {
                        expression: expression.into(),
                    }
                },
                visible: true,
            });
        }
    }
    for name in ["antiderivative", "indefinite_integral"] {
        if let Some(arguments) = wrapped_call(source, name) {
            let arguments = split_call_arguments(arguments);
            if arguments.len() != 2 {
                return Err(format!("{name} expects an integrand and variable"));
            }
            let variable = arguments[1].trim();
            if variable.is_empty()
                || !variable.chars().enumerate().all(|(i, c)| {
                    c == '_' || c.is_ascii_alphanumeric() && (i != 0 || !c.is_ascii_digit())
                })
            {
                return Err("indefinite integral variable must be an identifier".into());
            }
            compile_restricted(arguments[0])?;
            return Ok(GraphExpression {
                id: id.into(),
                kind: GraphKind::IntegralFamily {
                    expression: arguments[0].into(),
                    variable: variable.into(),
                },
                visible: true,
            });
        }
    }
    if let Some(arguments) = wrapped_call(source, "vectorfield") {
        let arguments = split_call_arguments(arguments);
        if arguments.len() == 3 {
            for argument in &arguments {
                compile_restricted(argument)?;
            }
            return Ok(GraphExpression {
                id: id.into(),
                kind: GraphKind::VectorField3d {
                    dx_expression: arguments[0].into(),
                    dy_expression: arguments[1].into(),
                    dz_expression: arguments[2].into(),
                },
                visible: true,
            });
        }
        if arguments.len() != 2 {
            return Err("vectorfield expects x and y (or x, y and z) component expressions".into());
        }
        compile_restricted(arguments[0])?;
        compile_restricted(arguments[1])?;
        return Ok(GraphExpression {
            id: id.into(),
            kind: GraphKind::VectorField {
                dx_expression: arguments[0].into(),
                dy_expression: arguments[1].into(),
            },
            visible: true,
        });
    }
    // `<f(x,y),g(x,y)>` is a vector field; with constant components it is a single vector below.
    if let Some(inner) = source
        .strip_prefix('<')
        .and_then(|rest| rest.strip_suffix('>'))
    {
        let components = split_call_arguments(inner);
        if components.len() == 3 && evaluate(source, context).is_err() {
            for component in &components {
                compile_restricted(component)?;
            }
            return Ok(GraphExpression {
                id: id.into(),
                kind: GraphKind::VectorField3d {
                    dx_expression: components[0].into(),
                    dy_expression: components[1].into(),
                    dz_expression: components[2].into(),
                },
                visible: true,
            });
        }
        if components.len() == 2 && evaluate(source, context).is_err() {
            compile_restricted(components[0])?;
            compile_restricted(components[1])?;
            return Ok(GraphExpression {
                id: id.into(),
                kind: GraphKind::VectorField {
                    dx_expression: components[0].into(),
                    dy_expression: components[1].into(),
                },
                visible: true,
            });
        }
    }
    if let Ok(value) = evaluate(source, context) {
        let kind = match value {
            Value::Point(x, y) => Some(GraphKind::Points {
                points: vec![Point { x, y }],
            }),
            Value::Point3(x, y, z) => Some(GraphKind::Points3d {
                points: vec![Vec3 { x, y, z }],
            }),
            Value::Complex(x, y) if context.complex_mode => Some(GraphKind::Points {
                points: vec![Point { x, y }],
            }),
            Value::Circle(circle) => Some(GraphKind::Circle { circle }),
            Value::Line(line) => Some(if line.dimensions == 2 {
                GraphKind::Line2d { line: *line }
            } else {
                GraphKind::Line3d { line: *line }
            }),
            Value::Arc(arc) => Some(GraphKind::Arc { arc: *arc }),
            Value::Polygon(polygon) => Some(GraphKind::Polygon {
                vertices: polygon
                    .vertices
                    .into_iter()
                    .map(|p| Point { x: p.x, y: p.y })
                    .collect(),
            }),
            Value::Sphere(sphere) => Some(GraphKind::Sphere3d {
                sphere: *sphere,
                color_expression: None,
            }),
            Value::Triangle(triangle) => Some(GraphKind::Triangle3d {
                triangle: *triangle,
                color_expression: None,
            }),
            Value::Plot(plot) => Some(GraphKind::DataPlot { plot: *plot }),
            Value::Distribution(_) | Value::DiscreteDistribution(_) => {
                Some(GraphKind::Distribution {
                    expression: source.into(),
                })
            }
            Value::Vector { start, end } => vector_graph(*start, *end),
            _ => None,
        };
        if let Some(kind) = kind {
            return Ok(GraphExpression {
                id: id.into(),
                kind,
                visible: true,
            });
        }
    }
    let (syntax, extracted) = split_restrictions(source).unwrap_or((source, Vec::new()));
    let suffix = if extracted.is_empty() {
        String::new()
    } else {
        format!(" {{{}}}", extracted.join("}{"))
    };
    let comparisons = top_level_comparisons(syntax);
    if comparisons.len() > 1 || has_top_level_logic(syntax) {
        let predicate = format!("{syntax}{suffix}");
        compile_restricted(&predicate)?;
        let strict = comparisons.iter().any(|(_, width)| *width == 1);
        let inclusive = comparisons.iter().any(|(_, width)| *width == 2);
        let boundary_style = match (strict, inclusive) {
            (true, true) => BoundaryStyle::Mixed,
            (true, false) => BoundaryStyle::Dashed,
            (false, _) => BoundaryStyle::Solid,
        };
        return Ok(GraphExpression {
            id: id.into(),
            kind: GraphKind::Region {
                predicate,
                boundary_style,
            },
            visible: true,
        });
    }
    if let Some((op, index, width)) = find_comparison(syntax) {
        let lhs = syntax[..index].trim();
        let rhs = syntax[index + width..].trim();
        if lhs.is_empty() || rhs.is_empty() {
            return Err("comparison is missing a side".into());
        }
        if op != '=' && (lhs == "r" || rhs == "r") {
            let polar_expression = format!("({lhs})-({rhs}){suffix}");
            compile_restricted(&polar_expression)?;
            let parameter = if source_has_identifier(rhs, "theta")
                || source_has_identifier(lhs, "theta")
                || lhs.contains('θ')
                || rhs.contains('θ')
            {
                if lhs.contains('θ') || rhs.contains('θ') {
                    "θ"
                } else {
                    "theta"
                }
            } else {
                "theta"
            };
            return Ok(GraphExpression {
                id: id.into(),
                kind: GraphKind::PolarInequality {
                    expression: polar_expression,
                    parameter: parameter.into(),
                    relation: match (op, width) {
                        ('<', 1) => InequalityRelation::Less,
                        ('<', _) => InequalityRelation::LessOrEqual,
                        ('>', 1) => InequalityRelation::Greater,
                        ('>', _) => InequalityRelation::GreaterOrEqual,
                        _ => return Err("unsupported polar comparison".into()),
                    },
                },
                visible: true,
            });
        }
        if op == '=' {
            let l = lhs.trim_matches('(').trim();
            if context.three_d
                && let Some(graph) = classify_3d_coordinates(id, l, rhs, &suffix, context)?
            {
                return Ok(graph);
            }
            // A relation that mentions `z` is a surface, a `z` in a restriction
            // included. As in Desmos 3D, one in x and y alone stays a curve in
            // the xy-plane until it is extended (`+0z`, or the Extend to 3D box).
            let spatial = !context.variables.contains_key("z")
                && (source_has_identifier(lhs, "z")
                    || source_has_identifier(rhs, "z")
                    || source_has_identifier(&suffix, "z"));
            // `y=f(x,z)` is a surface, like `x=f(y,z)`, not a curve.
            if l == "y" && !spatial {
                compile_restricted(rhs)?;
                return Ok(GraphExpression {
                    id: id.into(),
                    kind: GraphKind::Function {
                        expression: format!("{rhs}{suffix}"),
                    },
                    visible: true,
                });
            }
            if l == "r" {
                compile_restricted(rhs)?;
                let default_polar_end = match context.angle_mode {
                    AngleMode::Radians => 12.0 * std::f64::consts::PI,
                    AngleMode::Degrees => 2160.0,
                };
                let (parameter, period) =
                    if source_has_identifier(rhs, "theta") || rhs.contains('θ') {
                        ("theta", default_polar_end)
                    } else if source_has_identifier(rhs, "t") {
                        ("t", 1.0)
                    } else {
                        ("theta", default_polar_end)
                    };
                let period = if parameter == "theta" {
                    reduce_polar_period(rhs, parameter, period, context)
                } else {
                    period
                };
                return Ok(GraphExpression {
                    id: id.into(),
                    kind: GraphKind::Polar {
                        expression: format!("{rhs}{suffix}"),
                        parameter: parameter.into(),
                        start: 0.0,
                        end: period,
                    },
                    visible: true,
                });
            }
            // `θ = f(r)` gives the angle as a function of the radius. The polar
            // implicit sampler only sees the principal angle, so it would draw
            // one turn; trace the curve by radius instead, as the parametric
            // curve (r cos f(r), r sin f(r)) over r >= 0.
            let is_angle = |side: &str| matches!(side.trim(), "theta" | "θ");
            let angle_of_radius = if is_angle(l) {
                Some(rhs)
            } else if is_angle(rhs) {
                Some(l)
            } else {
                None
            };
            if let Some(angle) = angle_of_radius
                && source_has_identifier(angle, "r")
                && !["x", "y", "theta"]
                    .iter()
                    .any(|name| source_has_identifier(angle, name))
                && !angle.contains('θ')
                && !context.variables.contains_key("r")
                && !context.variables.contains_key("theta")
            {
                let x_expression = format!("(r)*cos({angle}){suffix}");
                let y_expression = format!("(r)*sin({angle}){suffix}");
                compile_restricted(&x_expression)?;
                compile_restricted(&y_expression)?;
                return Ok(GraphExpression {
                    id: id.into(),
                    kind: GraphKind::Parametric {
                        x_expression,
                        y_expression,
                        parameter: "r".into(),
                        start: 0.0,
                        end: POLAR_RADIUS_LIMIT,
                    },
                    visible: true,
                });
            }
            let expression = format!("({lhs})-({rhs}){suffix}");
            compile_restricted(&expression)?;
            let polar =
                |name: &str| source_has_identifier(lhs, name) || source_has_identifier(rhs, name);
            if (polar("theta") || polar("r") || lhs.contains('θ') || rhs.contains('θ'))
                && !context.variables.contains_key("r")
                && !context.variables.contains_key("theta")
            {
                return Ok(GraphExpression {
                    id: id.into(),
                    kind: GraphKind::PolarImplicit {
                        expression,
                        parameter: if lhs.contains('θ') || rhs.contains('θ') {
                            "θ"
                        } else {
                            "theta"
                        }
                        .into(),
                    },
                    visible: true,
                });
            }
            let height = if lhs.trim() == "z" && !source_has_identifier(rhs, "z") {
                Some(rhs)
            } else if rhs.trim() == "z" && !source_has_identifier(lhs, "z") {
                Some(lhs)
            } else {
                None
            };
            if let Some(height) = height {
                // On `z=f(x,y)`, a `z` in a restriction is the height itself.
                let suffix = replace_identifier(&suffix, "z", &format!("({height})"));
                let expression = format!("({height}){suffix}");
                compile_restricted(&expression)?;
                return Ok(GraphExpression {
                    id: id.into(),
                    kind: GraphKind::HeightSurface3d { expression },
                    visible: true,
                });
            }
            if spatial {
                return Ok(GraphExpression {
                    id: id.into(),
                    kind: GraphKind::ImplicitSurface3d {
                        expression,
                        color_expression: None,
                    },
                    visible: true,
                });
            }
            return Ok(GraphExpression {
                id: id.into(),
                kind: GraphKind::Implicit { expression },
                visible: true,
            });
        }
        let difference = format!("({lhs})-({rhs}){suffix}");
        compile_restricted(&difference)?;
        let relation = match op {
            '<' => {
                if width == 2 {
                    InequalityRelation::LessOrEqual
                } else {
                    InequalityRelation::Less
                }
            }
            '>' => {
                if width == 2 {
                    InequalityRelation::GreaterOrEqual
                } else {
                    InequalityRelation::Greater
                }
            }
            _ => return Err("unsupported comparison".into()),
        };
        let solid = !context.variables.contains_key("z")
            && (source_has_identifier(lhs, "z")
                || source_has_identifier(rhs, "z")
                || source_has_identifier(&suffix, "z"));
        return Ok(GraphExpression {
            id: id.into(),
            kind: if solid {
                GraphKind::Inequality3d {
                    expression: difference,
                    relation,
                }
            } else {
                GraphKind::Inequality {
                    expression: difference,
                    relation,
                }
            },
            visible: true,
        });
    }
    let evaluates_to_list = || matches!(evaluate(syntax, context), Ok(Value::List(_)));
    // Point-valued calls (including polar coordinates and named paths) share
    // the tuple sampler. Structural extraction also works outside their domain.
    if split_point_pair(syntax).is_none()
        && split_point_triple(syntax).is_none()
        && let Some(coordinates) = crate::expression::coordinate_sources(syntax, context)
    {
        return classify_single(id, &format!("({}){suffix}", coordinates.join(",")), context);
    }
    // A bare coordinate triple in a free parameter is a space curve, with the
    // same default 0 <= t <= 1 domain as the 2D pair below.
    if let Some([xexpr, yexpr, zexpr]) = split_point_triple(syntax) {
        let parameter = detect_parameter(&format!("{xexpr},{yexpr}"), zexpr, context);
        // Anything that is not already a fixed point depends on the parameter.
        // (Identifier matching alone misses implicit products such as `6t`.)
        let fixed = matches!(
            evaluate(syntax, context),
            Ok(Value::Point3(..)) | Ok(Value::List(_))
        );
        // A triple in both `u` and `v` is a parametric surface over the unit square, as in
        // the Desmos 3D calculator; `for` bindings give it other domains.
        let surface_parameter = |name: &str| {
            !context.variables.contains_key(name)
                && [xexpr, yexpr, zexpr]
                    .iter()
                    .any(|e| source_has_identifier(e, name))
        };
        if !fixed && surface_parameter("u") && surface_parameter("v") {
            let [x_expression, y_expression, z_expression] =
                [xexpr, yexpr, zexpr].map(|e| format!("{e}{suffix}"));
            for e in [&x_expression, &y_expression, &z_expression] {
                compile_restricted(e)?;
            }
            return Ok(GraphExpression {
                id: id.into(),
                kind: GraphKind::ParametricSurface3d {
                    x_expression,
                    y_expression,
                    z_expression,
                    u_parameter: "u".into(),
                    v_parameter: "v".into(),
                    u_start: 0.0,
                    u_end: 1.0,
                    v_start: 0.0,
                    v_end: 1.0,
                    color_expression: None,
                },
                visible: true,
            });
        }
        if !fixed && !context.variables.contains_key(&parameter) {
            let [x_expression, y_expression, z_expression] =
                [xexpr, yexpr, zexpr].map(|e| format!("{e}{suffix}"));
            for e in [&x_expression, &y_expression, &z_expression] {
                compile_restricted(e)?;
            }
            return Ok(GraphExpression {
                id: id.into(),
                kind: GraphKind::ParametricCurve3d {
                    x_expression,
                    y_expression,
                    z_expression,
                    parameter,
                    start: 0.0,
                    end: 1.0,
                },
                visible: true,
            });
        }
    }
    if let Some((xexpr, yexpr)) = split_point_pair(syntax).filter(|_| !evaluates_to_list()) {
        let parameter = detect_parameter(xexpr, yexpr, context);
        let x_expression = format!("{xexpr}{suffix}");
        let y_expression = format!("{yexpr}{suffix}");
        compile_restricted(&x_expression)?;
        compile_restricted(&y_expression)?;
        return Ok(GraphExpression {
            id: id.into(),
            kind: GraphKind::Parametric {
                x_expression,
                y_expression,
                parameter,
                start: 0.0,
                end: 1.0,
            },
            visible: true,
        });
    }
    match evaluate(syntax, context) {
        Ok(Value::Point(x, y)) => {
            return Ok(GraphExpression {
                id: id.into(),
                kind: GraphKind::Points {
                    points: vec![Point { x, y }],
                },
                visible: true,
            });
        }
        Ok(Value::Point3(x, y, z)) => {
            return Ok(GraphExpression {
                id: id.into(),
                kind: GraphKind::Points3d {
                    points: vec![Vec3 { x, y, z }],
                },
                visible: true,
            });
        }
        Ok(Value::Complex(x, y)) if context.complex_mode => {
            return Ok(GraphExpression {
                id: id.into(),
                kind: GraphKind::Points {
                    points: vec![Point { x, y }],
                },
                visible: true,
            });
        }
        Ok(Value::List(values)) => {
            let values_for_group = values.clone();
            let mut points2d: Vec<Option<Point>> = Vec::new();
            let mut points3d: Vec<Option<Vec3>> = Vec::new();
            let mut dimension = None;
            let mut has_holes = false;
            for value in values {
                match value {
                    Value::Point(x, y) => {
                        if dimension.is_some_and(|d| d != 2) {
                            return Err(
                                "a plotted list must contain points of one dimension".into()
                            );
                        }
                        dimension = Some(2);
                        points2d.push(Some(Point { x, y }));
                        points3d.push(None);
                    }
                    Value::Complex(x, y) if context.complex_mode => {
                        if dimension.is_some_and(|d| d != 2) {
                            return Err(
                                "a plotted list must contain points of one dimension".into()
                            );
                        }
                        dimension = Some(2);
                        points2d.push(Some(Point { x, y }));
                        points3d.push(None);
                    }
                    Value::Point3(x, y, z) => {
                        if dimension.is_some_and(|d| d != 3) {
                            return Err(
                                "a plotted list must contain points of one dimension".into()
                            );
                        }
                        dimension = Some(3);
                        points2d.push(None);
                        points3d.push(Some(Vec3 { x, y, z }));
                    }
                    Value::Undefined => {
                        has_holes = true;
                        points2d.push(None);
                        points3d.push(None);
                    }
                    _ => {
                        return geometry_group(id, &values_for_group)
                            .ok_or_else(|| "a plotted list must contain only points".to_string());
                    }
                }
            }
            if dimension == Some(3) {
                if has_holes {
                    return Ok(GraphExpression {
                        id: id.into(),
                        kind: GraphKind::ConnectedPoints3d {
                            points: points3d,
                            style: LineStyle::Solid,
                            show_points: true,
                            closed: false,
                        },
                        visible: true,
                    });
                }
                return Ok(GraphExpression {
                    id: id.into(),
                    kind: GraphKind::Points3d {
                        points: points3d.into_iter().flatten().collect(),
                    },
                    visible: true,
                });
            }
            if has_holes {
                return Ok(GraphExpression {
                    id: id.into(),
                    kind: GraphKind::ConnectedPointList {
                        points: points2d,
                        style: LineStyle::Solid,
                        show_points: true,
                        closed: false,
                        join_on_request: true,
                    },
                    visible: true,
                });
            }
            return Ok(GraphExpression {
                id: id.into(),
                kind: GraphKind::Points {
                    points: points2d.into_iter().flatten().collect(),
                },
                visible: true,
            });
        }
        _ => {}
    }
    compile_restricted(syntax)?;
    // What does not depend on x is not a function of x. If it already failed,
    // that failure is the row's result: sampling it at every x would repeat it.
    if let Err(error) = evaluate(syntax, context)
        && !error.starts_with("unknown variable")
        && let Ok(compiled) = crate::expression::compile(syntax)
        && !crate::document::transitive_dependencies(&compiled, context).contains("x")
    {
        return Err(error);
    }
    Ok(GraphExpression {
        id: id.into(),
        kind: GraphKind::Function {
            expression: format!("{syntax}{suffix}"),
        },
        visible: true,
    })
}

fn vector_graph(start: Value, end: Value) -> Option<GraphKind> {
    match (start, end) {
        (Value::Point(ax, ay), Value::Point(bx, by)) => {
            // Shaft, then the tip with a barb on each side, drawn as one polyline.
            let (dx, dy) = (bx - ax, by - ay);
            let mut points = vec![Point { x: ax, y: ay }, Point { x: bx, y: by }];
            if dx.hypot(dy) > 0.0 {
                let barb = |sign: f64| Point {
                    x: bx - 0.15 * (dx - sign * 0.5 * dy),
                    y: by - 0.15 * (dy + sign * 0.5 * dx),
                };
                points.extend([barb(1.0), Point { x: bx, y: by }, barb(-1.0)]);
            }
            Some(GraphKind::ConnectedPoints {
                points,
                style: LineStyle::Solid,
                show_points: false,
                closed: false,
            })
        }
        (Value::Point3(ax, ay, az), Value::Point3(bx, by, bz)) => Some(GraphKind::Segment3d {
            start: Vec3 {
                x: ax,
                y: ay,
                z: az,
            },
            end: Vec3 {
                x: bx,
                y: by,
                z: bz,
            },
        }),
        _ => None,
    }
}

/// Points of a generalized value (`(a,b) for a=…, b=…`), when every item is a point of one dimension.
pub(super) fn generalized_points(value: &Value) -> Option<GraphKind> {
    let items = match value {
        Value::List(items) if !items.is_empty() => items.as_slice(),
        Value::Point(..) | Value::Point3(..) => std::slice::from_ref(value),
        _ => return None,
    };
    if let Some(points) = items
        .iter()
        .map(|v| match v {
            Value::Point(x, y) => Some(Point { x: *x, y: *y }),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()
    {
        return Some(GraphKind::Points { points });
    }
    items
        .iter()
        .map(|v| match v {
            Value::Point3(x, y, z) => Some(Vec3 {
                x: *x,
                y: *y,
                z: *z,
            }),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()
        .map(|points| GraphKind::Points3d { points })
}

/// Spherical and cylindrical coordinates in 3D, as in the Desmos 3D calculator: `rho=f(theta,phi)`
/// with `theta` the azimuth and `phi` the angle from the +z axis, `r=f(theta,z)` and
/// `z=f(r,theta)`. A coordinate the document defines as a variable keeps its value.
fn classify_3d_coordinates(
    id: &str,
    lhs: &str,
    rhs: &str,
    suffix: &str,
    context: &Context,
) -> Result<Option<GraphExpression>, String> {
    let free = |name: &str| !context.variables.contains_key(name);
    let (full_turn, half_turn) = match context.angle_mode {
        AngleMode::Radians => (std::f64::consts::TAU, std::f64::consts::PI),
        AngleMode::Degrees => (360.0, 180.0),
    };
    // The azimuth of (x, y) in [0, full turn), matching the parametric range below.
    let azimuth = format!("mod(atan2(y,x),{full_turn})");
    let cylindrical = |source: &str| {
        let mut source = source.to_string();
        if free("theta") {
            source = replace_identifier(&source, "theta", &format!("({azimuth})"));
        }
        if free("r") {
            source = replace_identifier(&source, "r", "sqrt(x^2+y^2)");
        }
        source
    };
    let mentions = |name: &str| source_has_identifier(rhs, name);
    if lhs == "rho" && free("rho") && !mentions("rho") {
        let radius = format!("({rhs})");
        let [x_expression, y_expression, z_expression] = [
            format!("{radius}*sin(phi)*cos(theta){suffix}"),
            format!("{radius}*sin(phi)*sin(theta){suffix}"),
            format!("{radius}*cos(phi){suffix}"),
        ];
        for e in [&x_expression, &y_expression, &z_expression] {
            compile_restricted(e)?;
        }
        return Ok(Some(GraphExpression {
            id: id.into(),
            kind: GraphKind::ParametricSurface3d {
                x_expression,
                y_expression,
                z_expression,
                u_parameter: "theta".into(),
                v_parameter: "phi".into(),
                u_start: 0.0,
                u_end: full_turn,
                v_start: 0.0,
                v_end: half_turn,
                color_expression: None,
            },
            visible: true,
        }));
    }
    if lhs == "r" && free("r") && !mentions("r") {
        let expression = format!("sqrt(x^2+y^2)-({}){suffix}", cylindrical(rhs));
        compile_restricted(&expression)?;
        return Ok(Some(GraphExpression {
            id: id.into(),
            kind: GraphKind::ImplicitSurface3d {
                expression,
                color_expression: None,
            },
            visible: true,
        }));
    }
    if lhs == "z"
        && !mentions("z")
        && ((mentions("r") && free("r")) || (mentions("theta") && free("theta")))
    {
        let expression = format!("({}){suffix}", cylindrical(rhs));
        compile_restricted(&expression)?;
        return Ok(Some(GraphExpression {
            id: id.into(),
            kind: GraphKind::HeightSurface3d { expression },
            visible: true,
        }));
    }
    Ok(None)
}
