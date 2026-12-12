use super::{
    AngleMode, MAX_LIST_ITEMS, TokenKind, Value, as_list, binary, finite, num, point_coordinates,
    point_from_coordinates, project, to_geometry_vec2, to_geometry_vec3, vector_components,
};

pub(super) fn call(name: &str, a: Vec<Value>, angle_mode: AngleMode) -> Result<Value, String> {
    let arity = |n: usize| {
        if a.len() == n {
            Ok(())
        } else {
            Err(format!("{name} expects {n} argument(s)"))
        }
    };
    match name {
        "point3" => {
            arity(3)?;
            let x = num(a[0].clone())?;
            let y = num(a[1].clone())?;
            let z = num(a[2].clone())?;
            if x.is_finite() && y.is_finite() && z.is_finite() {
                Ok(Value::Point3(x, y, z))
            } else {
                Err("point coordinates must be finite".into())
            }
        }
        "vector" => {
            // `vector(p)` runs from the origin to p; `vector(2,0,1)` is given by
            // its components; `vector(p, q)` runs from p to q.
            let numbers = a.iter().all(|v| matches!(v, Value::Number(_)));
            let (start, end) = match a.as_slice() {
                [end] => {
                    let (_, _, _, three) = point_coordinates(end)?;
                    let origin = if three {
                        Value::Point3(0.0, 0.0, 0.0)
                    } else {
                        Value::Point(0.0, 0.0)
                    };
                    (origin, end.clone())
                }
                [Value::Number(x), Value::Number(y)] => {
                    (Value::Point(0.0, 0.0), Value::Point(*x, *y))
                }
                [Value::Number(x), Value::Number(y), Value::Number(z)] => {
                    (Value::Point3(0.0, 0.0, 0.0), Value::Point3(*x, *y, *z))
                }
                [start, end] if !numbers => (start.clone(), end.clone()),
                _ => {
                    return Err(
                        "vector expects a point, two points, or two or three components".into(),
                    );
                }
            };
            let (_, _, _, start_3d) = point_coordinates(&start)?;
            let (_, _, _, end_3d) = point_coordinates(&end)?;
            if start_3d || end_3d {
                let (sx, sy, sz, _) = point_coordinates(&start)?;
                let (ex, ey, ez, _) = point_coordinates(&end)?;
                return Ok(Value::Vector {
                    start: Box::new(Value::Point3(sx, sy, sz)),
                    end: Box::new(Value::Point3(ex, ey, ez)),
                });
            }
            Ok(Value::Vector {
                start: Box::new(start),
                end: Box::new(end),
            })
        }
        "line" | "ray" | "segment" => {
            arity(2)?;
            let (px, py, pz, p3) = point_coordinates(&a[0])?;
            let (qx, qy, qz, q3) = point_coordinates(&a[1])?;
            let dimensions = if p3 || q3 { 3 } else { 2 };
            let start = crate::geometry::Vec3 {
                x: px,
                y: py,
                z: pz,
            };
            let end = crate::geometry::Vec3 {
                x: qx,
                y: qy,
                z: qz,
            };
            // Two equal points: a segment shrinks to that point, while a line or
            // ray through them has no direction and is undefined.
            if start == end && start.is_finite() {
                return Ok(match name {
                    "segment" if dimensions == 3 => Value::Point3(px, py, pz),
                    "segment" => Value::Point(px, py),
                    _ => Value::Undefined,
                });
            }
            let line = match name {
                "ray" => crate::constructions::ray(start, end, dimensions)?,
                "segment" => crate::constructions::segment(start, end, dimensions)?,
                _ => crate::constructions::line(start, end, dimensions)?,
            };
            Ok(Value::line(line))
        }
        "arc" => {
            arity(3)?;
            let points = [
                to_geometry_vec2(&a[0])?,
                to_geometry_vec2(&a[1])?,
                to_geometry_vec2(&a[2])?,
            ];
            let arc = crate::constructions::arc(points[0], points[1], points[2])?;
            Ok(Value::arc(arc))
        }
        "angle" | "directedangle" => {
            arity(3)?;
            let (ax, ay, az, a3) = point_coordinates(&a[0])?;
            let (vx, vy, vz, v3) = point_coordinates(&a[1])?;
            let (cx, cy, cz, c3) = point_coordinates(&a[2])?;
            let dimensions = if a3 || v3 || c3 { 3 } else { 2 };
            let mut angle = crate::constructions::angle(
                crate::geometry::Vec3 {
                    x: ax,
                    y: ay,
                    z: az,
                },
                crate::geometry::Vec3 {
                    x: vx,
                    y: vy,
                    z: vz,
                },
                crate::geometry::Vec3 {
                    x: cx,
                    y: cy,
                    z: cz,
                },
                dimensions,
                name == "directedangle",
            )?;
            angle.degrees = angle_mode == AngleMode::Degrees;
            Ok(Value::angle(angle))
        }
        "anglebisector" => {
            arity(1)?;
            let Value::Angle(angle) = &a[0] else {
                return Err("anglebisector expects an angle".into());
            };
            Ok(Value::line(crate::constructions::angle_bisector(angle)?))
        }
        "parallel" | "perpendicular" => {
            arity(2)?;
            let Value::Line(line) = &a[0] else {
                return Err(format!("{name} expects a line and a point"));
            };
            let through = to_geometry_vec3(&a[1])?;
            Ok(Value::line(if name == "parallel" {
                crate::constructions::parallel(line, through)?
            } else {
                crate::constructions::perpendicular(line, through)?
            }))
        }
        "intersections" => {
            arity(2)?;
            fn as_ref(value: &Value) -> Result<crate::constructions::GeometryRef<'_>, String> {
                match value {
                    Value::Line(line) => Ok(crate::constructions::GeometryRef::Line(line)),
                    Value::Circle(circle) => Ok(crate::constructions::GeometryRef::Circle(circle)),
                    Value::Arc(arc) => Ok(crate::constructions::GeometryRef::Arc(arc)),
                    _ => Err("intersections expects lines, circles, or arcs".into()),
                }
            }
            let points = crate::constructions::intersections(as_ref(&a[0])?, as_ref(&a[1])?)?;
            Ok(Value::List(
                points
                    .into_iter()
                    .map(|point| {
                        if point.z == 0.0 {
                            Value::Point(point.x, point.y)
                        } else {
                            Value::Point3(point.x, point.y, point.z)
                        }
                    })
                    .collect(),
            ))
        }
        "glider" => {
            arity(2)?;
            let t = num(a[1].clone())?;
            match &a[0] {
                Value::Line(line) => {
                    let point = crate::constructions::line_point(line, t)?;
                    Ok(if line.dimensions == 2 {
                        Value::Point(point.x, point.y)
                    } else {
                        Value::Point3(point.x, point.y, point.z)
                    })
                }
                Value::Circle(circle) => {
                    let point = crate::constructions::circle_point(circle, t)?;
                    Ok(Value::Point(point.x, point.y))
                }
                Value::Arc(arc) => {
                    let point = crate::constructions::arc_point(arc, t)?;
                    Ok(Value::Point(point.x, point.y))
                }
                _ => Err("glider expects a line, circle, or arc".into()),
            }
        }
        "circle" => {
            arity(2)?;
            let center = to_geometry_vec2(&a[0])?;
            // As in Desmos, the radius is a number, a point on the circle, or a
            // segment whose length it takes.
            let radius = match &a[1] {
                Value::Point(..) | Value::Point3(..) => {
                    let p = to_geometry_vec2(&a[1])?;
                    (p.x - center.x).hypot(p.y - center.y)
                }
                Value::Line(line) if matches!(line.extent, crate::geometry::LineExtent::Segment) => {
                    line.direction.x.hypot(line.direction.y).hypot(line.direction.z)
                }
                Value::Line(_) => return Err("circle takes its radius from a segment".into()),
                value => num(value.clone())?,
            };
            Ok(Value::Circle(crate::geometry::Circle::new(center, radius)?))
        }
        "sphere" => {
            arity(2)?;
            let center = to_geometry_vec3(&a[0])?;
            let radius = num(a[1].clone())?;
            Ok(Value::sphere(crate::geometry::Sphere::new(center, radius)?))
        }
        "triangle" => {
            arity(3)?;
            let vertices = [
                to_geometry_vec3(&a[0])?,
                to_geometry_vec3(&a[1])?,
                to_geometry_vec3(&a[2])?,
            ];
            Ok(Value::triangle(crate::geometry::Triangle::new(vertices)?))
        }
        "polygon" => {
            let points = match a.as_slice() {
                [single] => as_list(single.clone())?,
                // `polygon(xs, ys)`: vertex coordinates as two lists, as in Desmos.
                [Value::List(xs), Value::List(ys)] => {
                    if xs.len() != ys.len() {
                        return Err("polygon(xs, ys) needs lists of the same length".into());
                    }
                    xs.iter()
                        .zip(ys)
                        .map(|(x, y)| Ok(Value::Point(num(x.clone())?, num(y.clone())?)))
                        .collect::<Result<Vec<_>, String>>()?
                }
                _ => a,
            };
            if points.len() < 3 || points.len() > MAX_LIST_ITEMS {
                return Err("polygon expects 3 or more points".into());
            }
            // An undefined vertex separates outlines, so one call can draw several
            // polygons, as when a list of shapes is joined with (0/0, 0/0) between.
            let undefined = |p: &Value| match p {
                Value::Undefined => true,
                Value::Point(x, y) => !x.is_finite() || !y.is_finite(),
                _ => false,
            };
            if points.iter().any(undefined) {
                let mut polygons = Vec::new();
                for run in points.split(undefined) {
                    if run.len() < 3 {
                        continue;
                    }
                    let vertices = run.iter().map(to_geometry_vec2).collect::<Result<Vec<_>, _>>()?;
                    let polygon = crate::geometry::Polygon { vertices };
                    polygon.validate()?;
                    polygons.push(Value::Polygon(polygon));
                }
                return Ok(match polygons.len() {
                    0 => Value::Undefined,
                    1 => polygons.pop().expect("one polygon"),
                    _ => Value::List(polygons),
                });
            }
            let vertices = points
                .iter()
                .map(to_geometry_vec2)
                .collect::<Result<Vec<_>, _>>()?;
            let polygon = crate::geometry::Polygon { vertices };
            polygon.validate()?;
            Ok(Value::Polygon(polygon))
        }
        "cross" => {
            arity(2)?;
            binary(&TokenKind::Cross, a[0].clone(), a[1].clone())
        }
        "dot" => {
            arity(2)?;
            binary(&TokenKind::DotProduct, a[0].clone(), a[1].clone())
        }
        "midpoint" if a.len() == 1 && matches!(a[0], Value::Line(_)) => {
            let Value::Line(line) = &a[0] else {
                unreachable!()
            };
            let point = crate::constructions::midpoint(line)?;
            Ok(if line.dimensions == 2 {
                Value::Point(point.x, point.y)
            } else {
                Value::Point3(point.x, point.y, point.z)
            })
        }
        "midpoint" | "distance" => {
            arity(2)?;
            match (&a[0], &a[1]) {
                (Value::Point(..) | Value::Point3(..), Value::Point(..) | Value::Point3(..)) => {
                    let (x1, y1, z1, first_3d) = point_coordinates(&a[0])?;
                    let (x2, y2, z2, second_3d) = point_coordinates(&a[1])?;
                    match name {
                        "midpoint" => point_from_coordinates(
                            x1 * 0.5 + x2 * 0.5,
                            y1 * 0.5 + y2 * 0.5,
                            z1 * 0.5 + z2 * 0.5,
                            first_3d || second_3d,
                        ),
                        "distance" => finite((x1 - x2).hypot(y1 - y2).hypot(z1 - z2)),
                        _ => Err(format!("{name} is not defined for points")),
                    }
                }
                _ => Err(format!("{name} expects two points")),
            }
        }
        "center" if a.len() == 1 => match &a[0] {
            Value::Circle(circle) => Ok(Value::Point(circle.center.x, circle.center.y)),
            Value::Arc(arc) => Ok(Value::Point(arc.center.x, arc.center.y)),
            Value::Sphere(sphere) => Ok(Value::Point3(
                sphere.center.x,
                sphere.center.y,
                sphere.center.z,
            )),
            _ => Err("center expects a circle or sphere".into()),
        },
        "rotate" => {
            arity(3)?;
            // The turn is in the calculator's angle unit, as everywhere else; a
            // measured angle carries its own.
            let radians = match &a[2] {
                Value::Angle(angle) => angle.radians,
                turn if angle_mode == AngleMode::Degrees => num(turn.clone())?.to_radians(),
                turn => num(turn.clone())?,
            };
            let centre = to_geometry_vec3(&a[1])?;
            crate::transform::Similarity::rotation(centre, radians).apply(&a[0])
        }
        "translate" if a.len() == 2 || a.len() == 3 => {
            let offset = if a.len() == 3 {
                let (from, to) = (to_geometry_vec3(&a[1])?, to_geometry_vec3(&a[2])?);
                crate::geometry::Vec3 {
                    x: to.x - from.x,
                    y: to.y - from.y,
                    z: to.z - from.z,
                }
            } else {
                match &a[1] {
                    Value::Vector { .. } => {
                        let (x, y, z, _) = vector_components(&a[1])?;
                        crate::geometry::Vec3 { x, y, z }
                    }
                    point => to_geometry_vec3(point)?,
                }
            };
            crate::transform::Similarity::translation(offset).apply(&a[0])
        }
        "dilate" => {
            arity(3)?;
            let centre = to_geometry_vec3(&a[1])?;
            let k = num(a[2].clone())?;
            crate::transform::Similarity::dilation(centre, k).apply(&a[0])
        }
        "reflect" => {
            arity(2)?;
            let Value::Line(line) = &a[1] else {
                return Err("reflect expects an object and a line".into());
            };
            crate::transform::Similarity::reflection(line)?.apply(&a[0])
        }
        "segments" => {
            arity(1)?;
            let Value::Polygon(polygon) = &a[0] else {
                return Err("segments expects a polygon".into());
            };
            Ok(Value::List(
                crate::transform::segments(polygon)?
                    .into_iter()
                    .map(Value::line)
                    .collect(),
            ))
        }
        "angles" | "directedangles" => {
            arity(1)?;
            let Value::Polygon(polygon) = &a[0] else {
                return Err(format!("{name} expects a polygon"));
            };
            Ok(Value::List(
                crate::transform::angles(
                    polygon,
                    name == "directedangles",
                    angle_mode == AngleMode::Degrees,
                )?
                .into_iter()
                .map(Value::angle)
                .collect(),
            ))
        }
        "coterminal" | "supplement" => {
            arity(1)?;
            let degrees = match &a[0] {
                Value::Angle(angle) => angle.degrees,
                _ => angle_mode == AngleMode::Degrees,
            };
            let measure = num(a[0].clone())?;
            finite(if name == "coterminal" {
                crate::transform::coterminal(measure, degrees)
            } else {
                crate::transform::supplement(measure, degrees)
            })
        }
        "radius" if a.len() == 1 => match &a[0] {
            Value::Circle(circle) => finite(circle.radius),
            Value::Arc(arc) => finite(arc.radius),
            Value::Sphere(sphere) => finite(sphere.radius),
            _ => Err("radius expects a circle or sphere".into()),
        },
        "area" if a.len() == 1 => match &a[0] {
            Value::Polygon(polygon) => finite(polygon.area()),
            Value::Circle(circle) => finite(std::f64::consts::PI * circle.radius * circle.radius),
            Value::Sphere(sphere) => {
                finite(4.0 * std::f64::consts::PI * sphere.radius * sphere.radius)
            }
            Value::Triangle(triangle) => {
                let [a, b, c] = triangle.vertices;
                let (ux, uy, uz) = (b.x - a.x, b.y - a.y, b.z - a.z);
                let (vx, vy, vz) = (c.x - a.x, c.y - a.y, c.z - a.z);
                finite(
                    0.5 * (uy * vz - uz * vy)
                        .hypot(uz * vx - ux * vz)
                        .hypot(ux * vy - uy * vx),
                )
            }
            _ => Err("area expects a polygon, circle, sphere, or triangle".into()),
        },
        "perimeter" if a.len() == 1 => match &a[0] {
            Value::Polygon(polygon) => finite(polygon.perimeter()),
            Value::Circle(circle) => finite(2.0 * std::f64::consts::PI * circle.radius),
            Value::Arc(arc) => finite(arc.radius * (arc.end_angle - arc.start_angle).abs()),
            Value::Triangle(triangle) => {
                let [a, b, c] = triangle.vertices;
                finite(a.distance(b) + b.distance(c) + c.distance(a))
            }
            _ => Err("perimeter expects a polygon, circle, or triangle".into()),
        },
        "vertices" if a.len() == 1 => match &a[0] {
            Value::Polygon(polygon) => project(Value::Polygon(polygon.clone()), "vertices"),
            Value::Triangle(triangle) => project(Value::Triangle(triangle.clone()), "vertices"),
            _ => Err("vertices expects a polygon or triangle".into()),
        },
        _ => Err(format!("unknown function '{name}'")),
    }
}
