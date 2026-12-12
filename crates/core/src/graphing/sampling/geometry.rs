use super::{
    ConnectedPath, ConnectedPath3d, GraphExpression, GraphKind, GraphOutput, LineStyle, Point,
    Polygon, SamplingOptions, Vec2, Viewport, clipped_line, empty_output,
};

pub(super) fn sample(
    g: &GraphExpression,
    viewport: Viewport,
    o: SamplingOptions,
) -> Result<GraphOutput, String> {
    let mut out = empty_output(&g.id);
    match &g.kind {
        GraphKind::Points { points } => {
            if points.iter().any(|p| !p.x.is_finite() || !p.y.is_finite()) {
                return Err("point coordinates must be finite".into());
            }
            out.points = points
                .iter()
                .copied()
                .filter(|p| {
                    p.x >= viewport.x_min
                        && p.x <= viewport.x_max
                        && p.y >= viewport.y_min
                        && p.y <= viewport.y_max
                })
                .collect();
        }
        GraphKind::Points3d { points } => {
            if points.iter().any(|point| !point.is_finite()) {
                return Err("3D point coordinates must be finite".into());
            }
            out.points3d = points.clone();
        }
        GraphKind::ConnectedPoints3d {
            points,
            style,
            show_points,
            closed,
        } => {
            let mut segment = Vec::new();
            let mut has_gap = false;
            for point in points {
                match point {
                    Some(point) => {
                        if !point.is_finite() {
                            return Err("3D point coordinates must be finite".into());
                        }
                        if *show_points {
                            out.points3d.push(*point);
                        }
                        segment.push(*point);
                    }
                    None => {
                        has_gap = true;
                        if segment.len() > 1 {
                            out.connected_paths3d.push(ConnectedPath3d {
                                points: std::mem::take(&mut segment),
                                style: *style,
                                show_points: *show_points,
                                closed: false,
                            });
                        } else {
                            segment.clear();
                        }
                    }
                }
            }
            if segment.len() > 1 {
                out.connected_paths3d.push(ConnectedPath3d {
                    points: segment,
                    style: *style,
                    show_points: *show_points,
                    closed: *closed && !has_gap,
                });
            }
        }
        GraphKind::ConnectedPoints {
            points,
            style,
            show_points,
            closed,
        } => {
            if points.iter().any(|p| !p.x.is_finite() || !p.y.is_finite()) {
                return Err("point coordinates must be finite".into());
            }
            if *show_points {
                out.points.extend(points.iter().copied());
            }
            out.connected_paths.push(ConnectedPath {
                points: points.clone(),
                style: *style,
                show_points: *show_points,
                closed: *closed,
            });
        }
        GraphKind::ConnectedPointList {
            points,
            style,
            show_points,
            closed,
            join_on_request,
        } => {
            out.point_list_join = *join_on_request;
            let mut segment = Vec::new();
            let mut has_gap = false;
            for point in points {
                match point {
                    Some(point) => {
                        if !point.x.is_finite() || !point.y.is_finite() {
                            return Err("point coordinates must be finite".into());
                        }
                        if *show_points
                            && point.x >= viewport.x_min
                            && point.x <= viewport.x_max
                            && point.y >= viewport.y_min
                            && point.y <= viewport.y_max
                        {
                            out.points.push(*point);
                        }
                        segment.push(*point);
                    }
                    None => {
                        has_gap = true;
                        if segment.len() > 1 {
                            out.connected_paths.push(ConnectedPath {
                                points: std::mem::take(&mut segment),
                                style: *style,
                                show_points: *show_points,
                                closed: false,
                            });
                        } else {
                            segment.clear();
                        }
                    }
                }
            }
            if segment.len() > 1 {
                out.connected_paths.push(ConnectedPath {
                    points: segment,
                    style: *style,
                    show_points: *show_points,
                    closed: *closed && !has_gap,
                });
            }
        }
        GraphKind::Polygon { vertices } => {
            if vertices
                .iter()
                .any(|p| !p.x.is_finite() || !p.y.is_finite())
            {
                return Err("polygon coordinates must be finite".into());
            }
            let polygon = Polygon {
                vertices: vertices.iter().map(|p| Vec2 { x: p.x, y: p.y }).collect(),
            };
            if vertices.len() < 3 {
                out.points.extend(vertices.iter().copied());
                if !vertices.is_empty() {
                    out.connected_paths.push(ConnectedPath {
                        points: vertices.clone(),
                        style: LineStyle::Solid,
                        show_points: true,
                        closed: false,
                    })
                }
            } else {
                out.polygon_mesh.extend(
                    polygon
                        .triangulate()?
                        .into_iter()
                        .map(|t| t.map(|p| Point { x: p.x, y: p.y })),
                );
                out.polygons.push(polygon);
            }
        }
        GraphKind::Circle { circle } => {
            if !circle.center.is_finite() || !circle.radius.is_finite() || circle.radius < 0.0 {
                return Err("circle must have finite center and nonnegative radius".into());
            }
            let mut path = Vec::with_capacity(o.samples + 1);
            for i in 0..=o.samples {
                let angle = std::f64::consts::TAU * i as f64 / o.samples as f64;
                let point = Point {
                    x: circle.center.x + circle.radius * angle.cos(),
                    y: circle.center.y + circle.radius * angle.sin(),
                };
                if !point.x.is_finite() || !point.y.is_finite() {
                    return Err("circle sampling produced non-finite coordinates".into());
                }
                path.push(point);
            }
            out.segments.push(path);
        }
        GraphKind::Arc { arc } => {
            if !arc.center.is_finite()
                || !arc.radius.is_finite()
                || arc.radius < 0.0
                || !arc.start_angle.is_finite()
                || !arc.end_angle.is_finite()
                || (arc.end_angle - arc.start_angle).abs() > std::f64::consts::TAU
            {
                return Err("arc contains invalid geometry".into());
            }
            let mut path = Vec::with_capacity(o.samples + 1);
            for i in 0..=o.samples {
                let angle = arc.start_angle
                    + (arc.end_angle - arc.start_angle) * i as f64 / o.samples as f64;
                let point = Point {
                    x: arc.center.x + arc.radius * angle.cos(),
                    y: arc.center.y + arc.radius * angle.sin(),
                };
                if !point.x.is_finite() || !point.y.is_finite() {
                    return Err("arc sampling produced non-finite coordinates".into());
                }
                path.push(point);
            }
            out.segments.push(path);
        }
        GraphKind::Line2d { line } => {
            if let Some((start, end)) = clipped_line(*line, viewport, 2)? {
                out.segments.push(vec![
                    Point {
                        x: start.x,
                        y: start.y,
                    },
                    Point { x: end.x, y: end.y },
                ]);
            }
        }
        GraphKind::Line3d { line } => {
            if let Some((start, end)) = clipped_line(*line, viewport, 3)? {
                out.space_segments.push(vec![start, end]);
            }
        }
        GraphKind::Segment3d { start, end } => {
            if !start.is_finite() || !end.is_finite() {
                return Err("3D segment endpoints must be finite".into());
            }
            out.space_segments.push(vec![*start, *end]);
        }
        _ => return Err("graph routed to the wrong sampling family".into()),
    }
    Ok(out)
}
