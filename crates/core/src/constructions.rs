use crate::geometry::{Arc, Circle, Line, LineExtent, Vec2, Vec3};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Angle {
    pub a: Vec3,
    pub vertex: Vec3,
    pub c: Vec3,
    pub dimensions: u8,
    pub directed: bool,
    pub radians: f64,
    #[serde(default)]
    pub degrees: bool,
}
impl Angle {
    pub fn measure(self) -> f64 {
        if self.degrees {
            self.radians.to_degrees()
        } else {
            self.radians
        }
    }
}
#[derive(Clone, Copy)]
pub enum GeometryRef<'a> {
    Line(&'a Line),
    Circle(&'a Circle),
    Arc(&'a Arc),
}

pub fn line(start: Vec3, end: Vec3, dimensions: u8) -> Result<Line, String> {
    Line::new(start, end - start, dimensions)
}
pub fn segment(start: Vec3, end: Vec3, dimensions: u8) -> Result<Line, String> {
    let mut result = line(start, end, dimensions)?;
    result.extent = LineExtent::Segment;
    Ok(result)
}
pub fn ray(start: Vec3, end: Vec3, dimensions: u8) -> Result<Line, String> {
    let mut result = line(start, end, dimensions)?;
    result.extent = LineExtent::Ray;
    Ok(result)
}
pub fn parallel(line: &Line, through: Vec3) -> Result<Line, String> {
    validate_line(line)?;
    Line::new(through, line.direction, line.dimensions)
}
pub fn perpendicular(line: &Line, through: Vec3) -> Result<Line, String> {
    validate_line(line)?;
    if line.dimensions != 2 || through.z != 0. {
        return Err("a 3D perpendicular requires a plane".into());
    }
    Line::new(
        through,
        Vec3 {
            x: -line.direction.y,
            y: line.direction.x,
            z: 0.,
        },
        2,
    )
}
pub fn line_point(line: &Line, fraction: f64) -> Result<Vec3, String> {
    validate_line(line)?;
    if !fraction.is_finite() {
        return Err("glider parameter must be finite".into());
    }
    let fraction = match line.extent {
        LineExtent::Infinite => fraction,
        LineExtent::Ray => fraction.max(0.),
        LineExtent::Segment => fraction.clamp(0., 1.),
    };
    finite_point(line.point + line.direction * fraction)
}
pub fn circle_point(circle: &Circle, fraction: f64) -> Result<Vec2, String> {
    Circle::new(circle.center, circle.radius)?;
    if !fraction.is_finite() {
        return Err("glider parameter must be finite".into());
    }
    let angle = std::f64::consts::TAU * fraction.rem_euclid(1.);
    Vec2::new(
        circle.center.x + circle.radius * angle.cos(),
        circle.center.y + circle.radius * angle.sin(),
    )
}
pub fn arc_point(arc: &Arc, fraction: f64) -> Result<Vec2, String> {
    validate_arc(arc)?;
    if !fraction.is_finite() {
        return Err("glider parameter must be finite".into());
    }
    let angle = arc.start_angle + fraction.clamp(0., 1.) * (arc.end_angle - arc.start_angle);
    Vec2::new(
        arc.center.x + arc.radius * angle.cos(),
        arc.center.y + arc.radius * angle.sin(),
    )
}
pub fn midpoint(line: &Line) -> Result<Vec3, String> {
    validate_line(line)?;
    if line.extent != LineExtent::Segment {
        return Err("midpoint requires a finite segment".into());
    }
    finite_point(line.point + line.direction * 0.5)
}
pub fn length(line: &Line) -> Result<f64, String> {
    validate_line(line)?;
    if line.extent != LineExtent::Segment {
        return Err("length requires a finite segment".into());
    }
    let length = line.direction.norm();
    if length.is_finite() {
        Ok(length)
    } else {
        Err("segment length overflow".into())
    }
}
pub fn arc(a: Vec2, b: Vec2, c: Vec2) -> Result<Arc, String> {
    if !a.is_finite() || !b.is_finite() || !c.is_finite() {
        return Err("arc points must be finite".into());
    }
    let ab = b - a;
    let ac = c - a;
    let scale = ab.x.abs().max(ab.y.abs()).max(ac.x.abs()).max(ac.y.abs());
    if !scale.is_finite() || scale == 0. {
        return Err("arc requires three distinct noncollinear points".into());
    }
    let u = ab * (1. / scale);
    let v = ac * (1. / scale);
    let cross = u.cross(v);
    if cross.abs() <= 16. * f64::EPSILON * u.norm() * v.norm() {
        return Err("arc points must not be collinear".into());
    }
    let un = u.dot(u);
    let vn = v.dot(v);
    let offset = Vec2 {
        x: (un * v.y - vn * u.y) / (2. * cross) * scale,
        y: (u.x * vn - v.x * un) / (2. * cross) * scale,
    };
    let center = Vec2::new(a.x + offset.x, a.y + offset.y)?;
    let radius = a.distance(center);
    let start = (a.y - center.y).atan2(a.x - center.x);
    let end = (c.y - center.y).atan2(c.x - center.x);
    let middle = (b.y - center.y).atan2(b.x - center.x);
    let ccw = (end - start).rem_euclid(std::f64::consts::TAU);
    let sweep = if (middle - start).rem_euclid(std::f64::consts::TAU) <= ccw {
        ccw
    } else {
        ccw - std::f64::consts::TAU
    };
    Arc::new(center, radius, start, start + sweep)
}
pub fn angle(
    a: Vec3,
    vertex: Vec3,
    c: Vec3,
    dimensions: u8,
    directed: bool,
) -> Result<Angle, String> {
    if !a.is_finite()
        || !vertex.is_finite()
        || !c.is_finite()
        || !matches!(dimensions, 2 | 3)
        || dimensions == 2 && [a.z, vertex.z, c.z].iter().any(|z| *z != 0.)
    {
        return Err("angle requires finite points of one dimension".into());
    }
    let u = unit(a - vertex)?;
    let v = unit(c - vertex)?;
    let radians = if directed {
        if dimensions != 2 {
            return Err("a directed 3D angle requires an oriented plane".into());
        }
        (u.x * v.y - u.y * v.x)
            .atan2(u.dot(v))
            .rem_euclid(std::f64::consts::TAU)
    } else {
        u.cross(v).norm().atan2(u.dot(v))
    };
    Ok(Angle {
        a,
        vertex,
        c,
        dimensions,
        directed,
        radians,
        degrees: false,
    })
}
pub fn angle_bisector(angle: &Angle) -> Result<Line, String> {
    let checked = self::angle(
        angle.a,
        angle.vertex,
        angle.c,
        angle.dimensions,
        angle.directed,
    )?;
    let u = unit(checked.a - checked.vertex)?;
    let v = unit(checked.c - checked.vertex)?;
    let mut direction = u + v;
    if direction.norm() < 32. * f64::EPSILON {
        if checked.dimensions != 2 {
            return Err("opposite 3D rays do not define a unique bisector".into());
        }
        direction = Vec3 {
            x: -u.y,
            y: u.x,
            z: 0.,
        };
    } else if checked.directed && checked.radians > std::f64::consts::PI {
        direction = direction * (-1.);
    }
    let mut line = Line::new(checked.vertex, unit(direction)?, checked.dimensions)?;
    line.extent = LineExtent::Ray;
    Ok(line)
}
pub fn arc_contains(arc: &Arc, point: Vec2) -> bool {
    if !point.is_finite() {
        return false;
    }
    let angle = (point.y - arc.center.y).atan2(point.x - arc.center.x);
    let sweep = arc.end_angle - arc.start_angle;
    let distance = if sweep >= 0. {
        (angle - arc.start_angle).rem_euclid(std::f64::consts::TAU)
    } else {
        (arc.start_angle - angle).rem_euclid(std::f64::consts::TAU)
    };
    distance <= sweep.abs() + 1e-10 || (std::f64::consts::TAU - distance).abs() < 1e-10
}
pub fn intersections(a: GeometryRef<'_>, b: GeometryRef<'_>) -> Result<Vec<Vec3>, String> {
    match (a, b) {
        (GeometryRef::Line(a), GeometryRef::Line(b)) => line_line(a, b),
        (GeometryRef::Line(line), GeometryRef::Circle(circle))
        | (GeometryRef::Circle(circle), GeometryRef::Line(line)) => line_circle(line, circle),
        (GeometryRef::Circle(a), GeometryRef::Circle(b)) => circle_circle(a, b),
        (GeometryRef::Arc(arc), GeometryRef::Line(line))
        | (GeometryRef::Line(line), GeometryRef::Arc(arc)) => {
            validate_arc(arc)?;
            Ok(line_circle(line, &Circle::new(arc.center, arc.radius)?)?
                .into_iter()
                .filter(|p| arc_contains(arc, Vec2 { x: p.x, y: p.y }))
                .collect())
        }
        (GeometryRef::Arc(arc), GeometryRef::Circle(circle))
        | (GeometryRef::Circle(circle), GeometryRef::Arc(arc)) => {
            validate_arc(arc)?;
            Ok(
                circle_circle(&Circle::new(arc.center, arc.radius)?, circle)?
                    .into_iter()
                    .filter(|p| arc_contains(arc, Vec2 { x: p.x, y: p.y }))
                    .collect(),
            )
        }
        (GeometryRef::Arc(a), GeometryRef::Arc(b)) => {
            validate_arc(a)?;
            validate_arc(b)?;
            Ok(circle_circle(
                &Circle::new(a.center, a.radius)?,
                &Circle::new(b.center, b.radius)?,
            )?
            .into_iter()
            .filter(|p| {
                arc_contains(a, Vec2 { x: p.x, y: p.y }) && arc_contains(b, Vec2 { x: p.x, y: p.y })
            })
            .collect())
        }
    }
}
pub fn line_line(a: &Line, b: &Line) -> Result<Vec<Vec3>, String> {
    validate_line(a)?;
    validate_line(b)?;
    let u = unit(a.direction)?;
    let v = unit(b.direction)?;
    let q = b.point - a.point;
    let cross = u.cross(v);
    let denominator = cross.dot(cross);
    if denominator < (32. * f64::EPSILON).powi(2) {
        if q.cross(u).norm() <= 32. * f64::EPSILON * (1. + q.norm()) {
            return collinear_intersections(a, b, u);
        }
        return Ok(vec![]);
    }
    let t = q.cross(v).dot(cross) / denominator;
    let s = q.cross(u).dot(cross) / denominator;
    if !parameter_allowed(a, t / a.direction.norm())
        || !parameter_allowed(b, s / b.direction.norm())
    {
        return Ok(vec![]);
    }
    let p = finite_point(a.point + u * t)?;
    let r = finite_point(b.point + v * s)?;
    if p.distance(r) > 1e-10 * (1. + p.norm().max(r.norm())) {
        return Ok(vec![]);
    }
    Ok(vec![finite_point(p * 0.5 + r * 0.5)?])
}
fn collinear_intersections(a: &Line, b: &Line, u: Vec3) -> Result<Vec<Vec3>, String> {
    let interval = |line: &Line| {
        let offset = (line.point - a.point).dot(u);
        let extent = line.direction.dot(u);
        match line.extent {
            LineExtent::Infinite => (f64::NEG_INFINITY, f64::INFINITY),
            LineExtent::Ray if extent > 0. => (offset, f64::INFINITY),
            LineExtent::Ray => (f64::NEG_INFINITY, offset),
            LineExtent::Segment => (offset.min(offset + extent), offset.max(offset + extent)),
        }
    };
    let (al, au) = interval(a);
    let (bl, bu) = interval(b);
    let (lo, hi) = (al.max(bl), au.min(bu));
    if lo > hi + 1e-10 {
        return Ok(vec![]);
    }
    if lo.is_finite() && hi.is_finite() && (hi - lo).abs() <= 1e-10 {
        return Ok(vec![finite_point(a.point + u * (lo / 2. + hi / 2.))?]);
    }
    Err("objects have infinitely many intersections".into())
}
pub fn line_circle(line: &Line, circle: &Circle) -> Result<Vec<Vec3>, String> {
    validate_line(line)?;
    Circle::new(circle.center, circle.radius)?;
    let center = Vec3 {
        x: circle.center.x,
        y: circle.center.y,
        z: 0.,
    };
    if line.point.z != 0. || line.direction.z != 0. {
        if line.direction.z == 0. {
            return Ok(vec![]);
        }
        let t = -line.point.z / line.direction.z;
        if !parameter_allowed(line, t) {
            return Ok(vec![]);
        }
        let p = finite_point(line.point + line.direction * t)?;
        return Ok(
            if (p.distance(center) - circle.radius).abs() <= 1e-10 * (1. + circle.radius) {
                vec![p]
            } else {
                vec![]
            },
        );
    }
    let u = unit(line.direction)?;
    let q = line.point - center;
    let projection = -q.dot(u);
    let closest = finite_point(line.point + u * projection)?;
    let distance = closest.distance(center);
    let tolerance = 32. * f64::EPSILON * (1. + circle.radius);
    if distance > circle.radius + tolerance {
        return Ok(vec![]);
    }
    let h = if circle.radius == 0. {
        0.
    } else {
        circle.radius
            * (1. - (distance / circle.radius).min(1.).powi(2))
                .max(0.)
                .sqrt()
    };
    let mut result = Vec::new();
    for offset in if h <= tolerance {
        vec![0.]
    } else {
        vec![-h, h]
    } {
        if parameter_allowed(line, (projection + offset) / line.direction.norm()) {
            result.push(finite_point(closest + u * offset)?);
        }
    }
    Ok(result)
}
pub fn circle_circle(a: &Circle, b: &Circle) -> Result<Vec<Vec3>, String> {
    Circle::new(a.center, a.radius)?;
    Circle::new(b.center, b.radius)?;
    let delta = b.center - a.center;
    let distance = delta.norm();
    if distance == 0. {
        if a.radius != b.radius {
            return Ok(vec![]);
        }
        if a.radius == 0. {
            return Ok(vec![Vec3 {
                x: a.center.x,
                y: a.center.y,
                z: 0.,
            }]);
        }
        return Err("objects have infinitely many intersections".into());
    }
    let scale = distance.max(a.radius).max(b.radius);
    if !scale.is_finite() {
        return Err("circle intersection coordinates overflow".into());
    }
    let (d, ar, br) = (distance / scale, a.radius / scale, b.radius / scale);
    if d > ar + br + 32. * f64::EPSILON || d < (ar - br).abs() - 32. * f64::EPSILON {
        return Ok(vec![]);
    }
    let along = (ar * ar - br * br + d * d) / (2. * d);
    let height = (ar * ar - along * along).max(0.).sqrt();
    let direction = delta * (1. / distance);
    let base = a.center + direction * (along * scale);
    let mut result = Vec::new();
    for offset in if height <= 32. * f64::EPSILON {
        vec![0.]
    } else {
        vec![-height * scale, height * scale]
    } {
        let point = Vec3 {
            x: base.x - direction.y * offset,
            y: base.y + direction.x * offset,
            z: 0.,
        };
        result.push(finite_point(point)?);
    }
    Ok(result)
}
fn validate_line(line: &Line) -> Result<(), String> {
    Line::new(line.point, line.direction, line.dimensions).map(|_| ())
}
fn validate_arc(arc: &Arc) -> Result<(), String> {
    Arc::new(arc.center, arc.radius, arc.start_angle, arc.end_angle).map(|_| ())
}
fn parameter_allowed(line: &Line, t: f64) -> bool {
    if !t.is_finite() {
        return false;
    }
    match line.extent {
        LineExtent::Infinite => true,
        LineExtent::Ray => t >= -1e-10,
        LineExtent::Segment => (-1e-10..=1. + 1e-10).contains(&t),
    }
}
fn finite_point(point: Vec3) -> Result<Vec3, String> {
    if point.is_finite() {
        Ok(point)
    } else {
        Err("geometry result overflow".into())
    }
}
fn unit(v: Vec3) -> Result<Vec3, String> {
    if !v.is_finite() {
        return Err("geometry direction must be finite".into());
    }
    let scale = v.x.abs().max(v.y.abs()).max(v.z.abs());
    if scale == 0. {
        return Err("geometry direction must be nonzero".into());
    }
    let scaled = Vec3 {
        x: v.x / scale,
        y: v.y / scale,
        z: v.z / scale,
    };
    let n = scaled.norm();
    Ok(scaled * (1. / n))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn p(x: f64, y: f64) -> Vec3 {
        Vec3 { x, y, z: 0. }
    }
    #[test]
    fn intersections_respect_extent_tangency_and_skew_geometry() {
        let a = segment(p(0., 0.), p(2., 0.), 2).unwrap();
        let b = line(p(1., -1.), p(1., 1.), 2).unwrap();
        assert_eq!(line_line(&a, &b).unwrap(), vec![p(1., 0.)]);
        let outside = line(p(3., -1.), p(3., 1.), 2).unwrap();
        assert!(line_line(&a, &outside).unwrap().is_empty());
        let touching = segment(p(2., 0.), p(4., 0.), 2).unwrap();
        assert_eq!(line_line(&a, &touching).unwrap(), vec![p(2., 0.)]);
        let circle = Circle::new(Vec2 { x: 0., y: 0. }, 1.).unwrap();
        let tangent = line(p(-2., 1.), p(2., 1.), 2).unwrap();
        assert_eq!(line_circle(&tangent, &circle).unwrap(), vec![p(0., 1.)]);
        let skew = Line::new(
            Vec3 {
                x: 0.,
                y: 0.,
                z: 1.,
            },
            Vec3 {
                x: 0.,
                y: 1.,
                z: 0.,
            },
            3,
        )
        .unwrap();
        assert!(line_line(&b, &skew).unwrap().is_empty());
    }
    #[test]
    fn arcs_angles_and_constructions_preserve_geometry() {
        let arc = arc(
            Vec2 { x: 1., y: 0. },
            Vec2 { x: 0., y: 1. },
            Vec2 { x: -1., y: 0. },
        )
        .unwrap();
        assert!((arc.radius - 1.).abs() < 1e-12);
        let mid = arc_point(&arc, 0.5).unwrap();
        assert!(mid.x.abs() < 1e-12 && (mid.y - 1.).abs() < 1e-12);
        let angle = angle(p(1., 0.), p(0., 0.), p(0., 1.), 2, false).unwrap();
        assert!((angle.radians - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
        let bisector = angle_bisector(&angle).unwrap();
        assert!((bisector.direction.x - bisector.direction.y).abs() < 1e-12);
        assert_eq!(bisector.extent, LineExtent::Ray);
        let line = line(p(0., 0.), p(1., 1.), 2).unwrap();
        let perpendicular = perpendicular(&line, p(0., 0.)).unwrap();
        assert!(line.direction.dot(perpendicular.direction).abs() < 1e-12);
    }
    #[test]
    fn circle_intersections_and_arc_filters() {
        let a = Circle::new(Vec2 { x: 0., y: 0. }, 1.).unwrap();
        let b = Circle::new(Vec2 { x: 1., y: 0. }, 1.).unwrap();
        let pts = circle_circle(&a, &b).unwrap();
        assert_eq!(pts.len(), 2);
        for p in pts {
            assert!((p.x - 0.5).abs() < 1e-12);
            assert!((p.y.abs() - 3_f64.sqrt() / 2.).abs() < 1e-12);
        }
        let arc = arc(
            Vec2 { x: 1., y: 0. },
            Vec2 { x: 0., y: 1. },
            Vec2 { x: -1., y: 0. },
        )
        .unwrap();
        let line = line(p(0., -2.), p(0., 2.), 2).unwrap();
        let pts = intersections(GeometryRef::Arc(&arc), GeometryRef::Line(&line)).unwrap();
        assert_eq!(pts.len(), 1);
        assert!((pts[0].y - 1.).abs() < 1e-12);
    }
}
