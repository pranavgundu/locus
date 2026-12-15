use crate::constructions::{Angle, angle};
use crate::expression::Value;
use crate::geometry::{Arc, Circle, Line, Polygon, Sphere, Triangle, Vec2, Vec3};

#[derive(Clone, Copy, Debug)]
pub struct Similarity {
    m: [[f64; 3]; 3],
    t: Vec3,
    /// How much lengths scale within the xy-plane, for circles and arcs; NaN
    /// when the map does not keep them round.
    scale: f64,
    /// How much lengths scale in space, for spheres; NaN when the map does not
    /// keep them round. Differs from `scale` only for a 2×2 matrix, which
    /// scales x and y but leaves z alone.
    spatial_scale: f64,
    flips: bool,
    planar: bool,
}

impl Similarity {
    pub fn translation(t: Vec3) -> Self {
        Self {
            m: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            t,
            scale: 1.0,
            spatial_scale: 1.0,
            flips: false,
            planar: t.z == 0.0,
        }
    }

    pub fn rotation(centre: Vec3, radians: f64) -> Self {
        let (s, c) = radians.sin_cos();
        let m = [[c, -s, 0.], [s, c, 0.], [0., 0., 1.]];
        Self::about(centre, m, 1.0, false)
    }

    pub fn dilation(centre: Vec3, k: f64) -> Self {
        let m = [[k, 0., 0.], [0., k, 0.], [0., 0., k]];
        let mut map = Self::about(centre, m, k.abs(), false);
        map.planar = centre.z == 0.0;
        map
    }

    pub fn reflection(line: &Line) -> Result<Self, String> {
        if line.dimensions != 2 {
            return Err("reflect expects a line in the plane".into());
        }
        let length = line.direction.x.hypot(line.direction.y);
        if length == 0.0 {
            return Err("cannot reflect across a degenerate line".into());
        }
        let (ux, uy) = (line.direction.x / length, line.direction.y / length);
        let m = [
            [2. * ux * ux - 1., 2. * ux * uy, 0.],
            [2. * ux * uy, 2. * uy * uy - 1., 0.],
            [0., 0., 1.],
        ];
        Ok(Self::about(line.point, m, 1.0, true))
    }

    /// The map `p -> M p` for a 2×2 or 3×3 matrix, as in Desmos where `M*P`
    /// transforms a point or a shape. A 2×2 matrix acts on x and y and keeps
    /// shapes in the plane. Circles, arcs and spheres stay round only when the
    /// matrix is a similarity (a rotation or reflection times a uniform scale);
    /// any other matrix would turn them into ellipses, which is an error.
    pub fn linear(matrix: &crate::matrix::Matrix) -> Result<Self, String> {
        let d = matrix.data();
        let n = matrix.rows();
        if matrix.cols() != n || !(n == 2 || n == 3) {
            return Err("only a 2×2 or 3×3 matrix can transform points and shapes".into());
        }
        let at = |i: usize, j: usize| if i < n && j < n { d[i][j] } else { (i == j) as u8 as f64 };
        let m = [0, 1, 2].map(|i| [0, 1, 2].map(|j| at(i, j)));
        let columns = [0, 1, 2].map(|j| [m[0][j], m[1][j], m[2][j]]);
        let planar = m[2][0] == 0.0 && m[2][1] == 0.0;
        let det = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
            - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
        Ok(Self {
            m,
            t: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            // A shape in the plane only feels the x and y columns; a sphere feels all
            // three, including the z column a 2×2 matrix leaves as it was.
            scale: uniform_scale(&columns[..2]),
            spatial_scale: uniform_scale(&columns),
            flips: if planar {
                m[0][0] * m[1][1] - m[0][1] * m[1][0] < 0.0
            } else {
                det < 0.0
            },
            planar,
        })
    }

    /// How much the map scales lengths, for circles and arcs, which must stay round.
    fn round_scale(&self) -> Result<f64, String> {
        if self.scale.is_finite() {
            Ok(self.scale)
        } else {
            Err("this matrix would stretch a circle into an ellipse".into())
        }
    }

    /// How much the map scales lengths, for spheres, which must stay round.
    fn spatial_round_scale(&self) -> Result<f64, String> {
        if self.spatial_scale.is_finite() {
            Ok(self.spatial_scale)
        } else {
            Err("this matrix would stretch a sphere into an ellipsoid".into())
        }
    }

    fn about(centre: Vec3, m: [[f64; 3]; 3], scale: f64, flips: bool) -> Self {
        let mc = apply_linear(&m, centre);
        Self {
            m,
            t: Vec3 {
                x: centre.x - mc.x,
                y: centre.y - mc.y,
                z: centre.z - mc.z,
            },
            scale,
            spatial_scale: scale,
            flips,
            planar: true,
        }
    }

    pub fn point(&self, p: Vec3) -> Vec3 {
        let q = apply_linear(&self.m, p);
        Vec3 {
            x: q.x + self.t.x,
            y: q.y + self.t.y,
            z: q.z + self.t.z,
        }
    }

    fn direction(&self, d: Vec3) -> Vec3 {
        apply_linear(&self.m, d)
    }

    fn point2(&self, p: Vec2) -> Result<Vec2, String> {
        let q = self.point(Vec3 {
            x: p.x,
            y: p.y,
            z: 0.0,
        });
        if !self.planar || q.z != 0.0 {
            return Err("this transformation would move a 2D object out of the plane".into());
        }
        Vec2::new(q.x, q.y)
    }

    pub fn apply(&self, value: &Value) -> Result<Value, String> {
        Ok(match value {
            Value::Point(x, y) => {
                let q = self.point(Vec3 {
                    x: *x,
                    y: *y,
                    z: 0.0,
                });
                if q.z == 0.0 {
                    Value::Point(q.x, q.y)
                } else {
                    Value::Point3(q.x, q.y, q.z)
                }
            }
            Value::Point3(x, y, z) => {
                let q = self.point(Vec3 {
                    x: *x,
                    y: *y,
                    z: *z,
                });
                Value::Point3(q.x, q.y, q.z)
            }
            Value::Vector { start, end } => Value::Vector {
                start: Box::new(self.apply(start)?),
                end: Box::new(self.apply(end)?),
            },
            Value::Line(line) => {
                let point = self.point(line.point);
                if line.dimensions == 2 && (!self.planar || point.z != 0.0) {
                    return Err("this transformation would move a 2D line out of the plane".into());
                }
                let mut mapped = Line::new(point, self.direction(line.direction), line.dimensions)?;
                mapped.extent = line.extent;
                Value::line(mapped)
            }
            Value::Circle(circle) => Value::Circle(Circle::new(
                self.point2(circle.center)?,
                circle.radius * self.round_scale()?,
            )?),
            Value::Arc(arc) => Value::arc(self.arc(arc)?),
            Value::Polygon(polygon) => {
                let vertices = polygon
                    .vertices
                    .iter()
                    .map(|v| self.point2(*v))
                    .collect::<Result<Vec<_>, _>>()?;
                Value::Polygon(Polygon { vertices })
            }
            Value::Angle(a) => Value::angle(self.angle(a)?),
            Value::Sphere(sphere) => Value::sphere(Sphere::new(
                self.point(sphere.center),
                sphere.radius * self.spatial_round_scale()?,
            )?),
            Value::Triangle(triangle) => {
                Value::triangle(Triangle::new(triangle.vertices.map(|v| self.point(v)))?)
            }
            Value::List(items) => Value::List(
                items
                    .iter()
                    .map(|item| self.apply(item))
                    .collect::<Result<_, _>>()?,
            ),
            Value::Undefined => Value::Undefined,
            _ => {
                return Err(
                    "transformations apply to points, vectors, and geometric objects".into(),
                );
            }
        })
    }

    fn arc(&self, arc: &Arc) -> Result<Arc, String> {
        let centre = self.point2(arc.center)?;
        let at = |theta: f64| -> Result<Vec2, String> {
            self.point2(Vec2 {
                x: arc.center.x + arc.radius * theta.cos(),
                y: arc.center.y + arc.radius * theta.sin(),
            })
        };
        let start = at(arc.start_angle)?;
        let end = at(arc.end_angle)?;
        let heading = |p: Vec2| (p.y - centre.y).atan2(p.x - centre.x);
        let span = arc.end_angle - arc.start_angle;
        let start_angle = if self.flips {
            heading(end)
        } else {
            heading(start)
        };
        let start_angle = if arc.radius == 0.0 {
            arc.start_angle
        } else {
            start_angle
        };
        Arc::new(
            centre,
            arc.radius * self.round_scale()?,
            start_angle,
            start_angle + span,
        )
    }

    fn angle(&self, a: &Angle) -> Result<Angle, String> {
        let (first, last) = if self.flips && a.directed {
            (a.c, a.a)
        } else {
            (a.a, a.c)
        };
        let mut mapped = angle(
            self.point(first),
            self.point(a.vertex),
            self.point(last),
            a.dimensions,
            a.directed,
        )?;
        mapped.degrees = a.degrees;
        Ok(mapped)
    }
}

/// The common length of the columns when they are mutually orthogonal and equally
/// long (the map they span is a rotation or reflection times a uniform scale),
/// otherwise NaN.
fn uniform_scale(columns: &[[f64; 3]]) -> f64 {
    let dot = |u: [f64; 3], v: [f64; 3]| u[0] * v[0] + u[1] * v[1] + u[2] * v[2];
    let s2 = dot(columns[0], columns[0]);
    let tolerance = 1e-12 * s2.max(f64::MIN_POSITIVE);
    let similar = columns.iter().enumerate().all(|(i, &u)| {
        columns.iter().enumerate().all(|(j, &v)| {
            let expected = if i == j { s2 } else { 0.0 };
            (dot(u, v) - expected).abs() <= tolerance
        })
    });
    if similar { s2.sqrt() } else { f64::NAN }
}

fn apply_linear(m: &[[f64; 3]; 3], p: Vec3) -> Vec3 {
    Vec3 {
        x: m[0][0] * p.x + m[0][1] * p.y + m[0][2] * p.z,
        y: m[1][0] * p.x + m[1][1] * p.y + m[1][2] * p.z,
        z: m[2][0] * p.x + m[2][1] * p.y + m[2][2] * p.z,
    }
}

pub fn segments(polygon: &Polygon) -> Result<Vec<Line>, String> {
    let n = polygon.vertices.len();
    (0..n)
        .filter(|&i| n > 2 || i + 1 < n)
        .map(|i| {
            let (a, b) = (polygon.vertices[i], polygon.vertices[(i + 1) % n]);
            crate::constructions::segment(
                Vec3 {
                    x: a.x,
                    y: a.y,
                    z: 0.0,
                },
                Vec3 {
                    x: b.x,
                    y: b.y,
                    z: 0.0,
                },
                2,
            )
        })
        .collect()
}

pub fn angles(polygon: &Polygon, directed: bool, degrees: bool) -> Result<Vec<Angle>, String> {
    let n = polygon.vertices.len();
    if n < 3 {
        return Err("a polygon needs at least three vertices to have angles".into());
    }
    let lift = |v: Vec2| Vec3 {
        x: v.x,
        y: v.y,
        z: 0.0,
    };
    (0..n)
        .map(|i| {
            let previous = lift(polygon.vertices[(i + n - 1) % n]);
            let vertex = lift(polygon.vertices[i]);
            let next = lift(polygon.vertices[(i + 1) % n]);
            let mut a = angle(next, vertex, previous, 2, directed)?;
            a.degrees = degrees;
            Ok(a)
        })
        .collect()
}

pub fn coterminal(measure: f64, degrees: bool) -> f64 {
    let turn = if degrees {
        360.0
    } else {
        std::f64::consts::TAU
    };
    measure.rem_euclid(turn)
}

pub fn supplement(measure: f64, degrees: bool) -> f64 {
    (if degrees { 180.0 } else { std::f64::consts::PI }) - measure
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::expression::{AngleMode, Context, evaluate};

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    fn point(source: &str) -> (f64, f64) {
        match evaluate(source, &Context::default()).unwrap() {
            Value::Point(x, y) => (x, y),
            other => panic!("{source}: {other:?}"),
        }
    }

    #[test]
    fn transforms_points() {
        assert_eq!(point("translate((1,2),vector((0,0),(3,4)))"), (4.0, 6.0));
        assert_eq!(point("translate((1,2),(0,0),(3,4))"), (4.0, 6.0));
        assert_eq!(point("dilate((3,1),(1,1),2)"), (5.0, 1.0));
        let (x, y) = point("reflect((2,0),line((0,0),(1,1)))");
        assert!(close(x, 0.0) && close(y, 2.0));
        // The turn follows the angle setting: radians by default, degrees when set.
        let (x, y) = point("rotate((1,0),(0,0),pi/2)");
        assert!(close(x, 0.0) && close(y, 1.0));
        let degrees = Context {
            angle_mode: AngleMode::Degrees,
            ..Context::default()
        };
        let Value::Point(x, y) = evaluate("rotate((1,0),(0,0),90)", &degrees).unwrap() else {
            panic!()
        };
        assert!(close(x, 0.0) && close(y, 1.0));
        // A measured angle turns by its own size in either mode.
        let (x, y) = point("rotate((1,0),(0,0),angle((1,0),(0,0),(0,1)))");
        assert!(close(x, 0.0) && close(y, 1.0));
    }

    #[test]
    fn circle_radius_from_a_point_or_segment() {
        let context = Context::default();
        for source in [
            "circle((1,1),5)",
            "circle((1,1),(4,5))",
            "circle((1,1),segment((0,0),(3,4)))",
        ] {
            let Value::Circle(c) = evaluate(source, &context).unwrap() else {
                panic!("{source}")
            };
            assert!(close(c.radius, 5.0) && close(c.center.x, 1.0), "{source}");
        }
        assert!(evaluate("circle((0,0),line((0,0),(1,0)))", &context).is_err());
    }

    #[test]
    fn shapes_move_with_point_and_matrix_arithmetic() {
        let context = Context::default();
        let polygon = |source: &str| match evaluate(source, &context).unwrap() {
            Value::Polygon(p) => p.vertices.iter().map(|v| (v.x, v.y)).collect::<Vec<_>>(),
            other => panic!("{source}: {other:?}"),
        };
        assert_eq!(
            polygon("polygon((0,0),(1,0),(0,1))+(2,3)"),
            vec![(2.0, 3.0), (3.0, 3.0), (2.0, 4.0)]
        );
        assert_eq!(
            polygon("(2,3)+polygon((0,0),(1,0),(0,1))"),
            vec![(2.0, 3.0), (3.0, 3.0), (2.0, 4.0)]
        );
        assert_eq!(
            polygon("polygon((1,1),(2,1),(1,2))-vector((0,0),(1,1))"),
            vec![(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)]
        );
        assert_eq!(
            polygon("2*polygon((0,0),(1,0),(0,1))"),
            vec![(0.0, 0.0), (2.0, 0.0), (0.0, 2.0)]
        );
        assert_eq!(
            polygon("polygon((0,0),(2,0),(0,2))/2"),
            vec![(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)]
        );
        let turned = polygon("matrix([[0,-1],[1,0]])*polygon((0,0),(1,0),(0,1))");
        assert!(close(turned[1].0, 0.0) && close(turned[1].1, 1.0));
        assert!(close(turned[2].0, -1.0) && close(turned[2].1, 0.0));
        // A shear keeps a polygon a polygon but cannot keep a circle round.
        assert_eq!(
            polygon("matrix([[1,1],[0,1]])*polygon((0,0),(1,0),(0,1))"),
            vec![(0.0, 0.0), (1.0, 0.0), (1.0, 1.0)]
        );
        assert!(evaluate("matrix([[1,1],[0,1]])*circle((0,0),1)", &context).is_err());
        let Value::Circle(c) =
            evaluate("matrix([[0,-2],[2,0]])*circle((1,0),1)", &context).unwrap()
        else {
            panic!()
        };
        assert!(close(c.center.x, 0.0) && close(c.center.y, 2.0) && close(c.radius, 2.0));
        // A 2×2 matrix leaves z alone, so scaling x and y would flatten a sphere into
        // an ellipsoid; a rotation in the plane keeps it round.
        assert!(evaluate("matrix([[2,0],[0,2]])*sphere((0,0,1),1)", &context).is_err());
        let Value::Sphere(s) =
            evaluate("matrix([[0,-1],[1,0]])*sphere((1,0,1),1)", &context).unwrap()
        else {
            panic!()
        };
        assert!(close(s.center.y, 1.0) && close(s.center.z, 1.0) && close(s.radius, 1.0));
        let Value::Sphere(s) =
            evaluate("matrix([[2,0,0],[0,2,0],[0,0,2]])*sphere((0,0,1),1)", &context).unwrap()
        else {
            panic!()
        };
        assert!(close(s.center.z, 2.0) && close(s.radius, 2.0));
        // A circle in the plane only feels the x and y columns of a 3×3 matrix.
        let Value::Circle(c) =
            evaluate("matrix([[2,0,0],[0,2,0],[0,0,5]])*circle((1,0),1)", &context).unwrap()
        else {
            panic!()
        };
        assert!(close(c.center.x, 2.0) && close(c.radius, 2.0));
        assert_eq!(
            evaluate("matrix([[0,-1],[1,0]])*(1,2)", &context).unwrap(),
            Value::Point(-2.0, 1.0)
        );
        let Value::Point3(x, y, z) =
            evaluate("matrix([[1,0,0],[0,0,-1],[0,1,0]])*(1,2,3)", &context).unwrap()
        else {
            panic!()
        };
        assert_eq!((x, y, z), (1.0, -3.0, 2.0));
        let Value::Sphere(s) = evaluate("2*sphere((1,0,0),1)+(0,0,1)", &context).unwrap() else {
            panic!()
        };
        assert_eq!((s.center.x, s.center.z, s.radius), (2.0, 1.0, 2.0));
        let Value::Triangle(t) =
            evaluate("triangle((0,0,0),(1,0,0),(0,1,0))+(1,1,1)", &context).unwrap()
        else {
            panic!()
        };
        assert_eq!((t.vertices[1].x, t.vertices[1].z), (2.0, 1.0));
        let Value::Line(segment) = evaluate("segment((0,0),(1,0))+(1,1)", &context).unwrap() else {
            panic!()
        };
        assert_eq!((segment.point.x, segment.point.y), (1.0, 1.0));
        // A point minus a shape has no meaning.
        assert!(evaluate("(1,1)-polygon((0,0),(1,0),(0,1))", &context).is_err());
    }

    #[test]
    fn transforms_whole_objects() {
        let context = Context::default();
        let Value::Circle(c) = evaluate("dilate(circle((1,0),2),(0,0),-3)", &context).unwrap()
        else {
            panic!()
        };
        assert!(close(c.center.x, -3.0) && close(c.radius, 6.0));
        let Value::Polygon(p) =
            evaluate("rotate(polygon((0,0),(1,0),(0,1)),(0,0),pi)", &context).unwrap()
        else {
            panic!()
        };
        assert!(close(p.vertices[1].x, -1.0) && close(p.vertices[2].y, -1.0));
        let Value::Number(area) = evaluate(
            "area(reflect(polygon((0,0),(2,0),(0,1)),line((0,0),(0,1))))",
            &context,
        )
        .unwrap() else {
            panic!()
        };
        assert!(close(area, 1.0));
        let Value::List(images) =
            evaluate("translate([(0,0),(1,1)],vector((0,0),(1,0)))", &context).unwrap()
        else {
            panic!()
        };
        assert_eq!(images, vec![Value::Point(1.0, 0.0), Value::Point(2.0, 1.0)]);
        let Value::Arc(arc) = evaluate(
            "reflect(arc((1,0),(0,1),(-1,0)),line((0,0),(1,0)))",
            &context,
        )
        .unwrap() else {
            panic!()
        };
        assert!(close(arc.radius, 1.0));
        let mid = (arc.start_angle + arc.end_angle) / 2.0;
        assert!(close(mid.sin(), -1.0));
    }

    #[test]
    fn polygon_measurements() {
        let context = Context::default();
        let Value::List(edges) =
            evaluate("segments(polygon((0,0),(4,0),(4,3)))", &context).unwrap()
        else {
            panic!()
        };
        let lengths: Vec<f64> = edges
            .iter()
            .map(|e| match e {
                Value::Line(line) => crate::constructions::length(line).unwrap(),
                _ => panic!(),
            })
            .collect();
        assert_eq!(lengths, vec![4.0, 3.0, 5.0]);
        let degrees = Context {
            angle_mode: AngleMode::Degrees,
            ..Context::default()
        };
        let Value::Number(total) =
            evaluate("total(angles(polygon((0,0),(4,0),(4,3))))", &degrees).unwrap()
        else {
            panic!()
        };
        assert!(close(total, 180.0));
        let right = evaluate("angles(polygon((0,0),(4,0),(4,3)))[2]", &degrees).unwrap();
        assert!(close(right.as_number().unwrap(), 90.0));
        let Value::Number(sum) = evaluate(
            "total(directedangles(polygon((0,0),(1,0),(1,1),(0,1))))",
            &degrees,
        )
        .unwrap() else {
            panic!()
        };
        assert!(close(sum, 360.0));
        assert!(close(
            evaluate("coterminal(-90)", &degrees)
                .unwrap()
                .as_number()
                .unwrap(),
            270.0
        ));
        assert!(close(
            evaluate("supplement(30)", &degrees)
                .unwrap()
                .as_number()
                .unwrap(),
            150.0
        ));
        let a = evaluate("supplement(angle((1,0),(0,0),(0,1)))", &degrees).unwrap();
        assert!(close(a.as_number().unwrap(), 90.0));
    }
}
