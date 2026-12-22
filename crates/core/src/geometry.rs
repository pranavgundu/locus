use serde::{Deserialize, Serialize};

const MAX_TRIANGULATION_WORK: usize = 10_000_000;
const MAX_WINDING_WORK: usize = 10_000_000;

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Vec2 {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Vec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}
impl Vec3 {
    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.z.is_finite()
    }
    pub fn distance(self, r: Self) -> f64 {
        (self.x - r.x).hypot(self.y - r.y).hypot(self.z - r.z)
    }
    pub fn dot(self, rhs: Self) -> f64 {
        self.x * rhs.x + self.y * rhs.y + self.z * rhs.z
    }
    pub fn norm(self) -> f64 {
        self.x.hypot(self.y).hypot(self.z)
    }
    pub fn cross(self, rhs: Self) -> Self {
        Self {
            x: self.y * rhs.z - self.z * rhs.y,
            y: self.z * rhs.x - self.x * rhs.z,
            z: self.x * rhs.y - self.y * rhs.x,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub point: Vec3,
    pub direction: Vec3,
    pub dimensions: u8,
    #[serde(default)]
    pub extent: LineExtent,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineExtent {
    #[default]
    Infinite,
    Ray,
    Segment,
}

impl Line {
    pub fn new(point: Vec3, direction: Vec3, dimensions: u8) -> Result<Self, String> {
        if !matches!(dimensions, 2 | 3)
            || !point.is_finite()
            || !direction.is_finite()
            || direction.norm() == 0.0
            || (dimensions == 2 && (point.z != 0.0 || direction.z != 0.0))
        {
            return Err("line requires finite 2D or 3D point and nonzero direction".into());
        }
        Ok(Self {
            point,
            direction,
            dimensions,
            extent: LineExtent::Infinite,
        })
    }
}
impl std::ops::Add for Vec3 {
    type Output = Self;
    fn add(self, r: Self) -> Self {
        Self {
            x: self.x + r.x,
            y: self.y + r.y,
            z: self.z + r.z,
        }
    }
}
impl std::ops::Sub for Vec3 {
    type Output = Self;
    fn sub(self, r: Self) -> Self {
        Self {
            x: self.x - r.x,
            y: self.y - r.y,
            z: self.z - r.z,
        }
    }
}
impl std::ops::Mul<f64> for Vec3 {
    type Output = Self;
    fn mul(self, scale: f64) -> Self {
        Self {
            x: self.x * scale,
            y: self.y * scale,
            z: self.z * scale,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Circle {
    pub center: Vec2,
    pub radius: f64,
}
impl Circle {
    pub fn new(center: Vec2, radius: f64) -> Result<Self, String> {
        if !center.is_finite() || !radius.is_finite() || radius < 0.0 {
            return Err("circle center must be finite and radius nonnegative".into());
        }
        Ok(Self { center, radius })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Arc {
    pub center: Vec2,
    pub radius: f64,
    pub start_angle: f64,
    pub end_angle: f64,
}

impl Arc {
    pub fn new(
        center: Vec2,
        radius: f64,
        start_angle: f64,
        end_angle: f64,
    ) -> Result<Self, String> {
        if !center.is_finite()
            || !radius.is_finite()
            || radius < 0.0
            || !start_angle.is_finite()
            || !end_angle.is_finite()
            || (end_angle - start_angle).abs() > std::f64::consts::TAU
        {
            return Err("arc requires finite center, radius, and at most one turn".into());
        }
        Ok(Self {
            center,
            radius,
            start_angle,
            end_angle,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Sphere {
    pub center: Vec3,
    pub radius: f64,
}
impl Sphere {
    pub fn new(center: Vec3, radius: f64) -> Result<Self, String> {
        if !center.is_finite() || !radius.is_finite() || radius < 0.0 {
            return Err("sphere center must be finite and radius nonnegative".into());
        }
        Ok(Self { center, radius })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Triangle {
    pub vertices: [Vec3; 3],
}
impl Triangle {
    pub fn new(vertices: [Vec3; 3]) -> Result<Self, String> {
        if vertices.iter().any(|vertex| !vertex.is_finite()) {
            return Err("triangle vertices must be finite".into());
        }
        Ok(Self { vertices })
    }
}
impl Vec2 {
    pub fn new(x: f64, y: f64) -> Result<Self, String> {
        let p = Self { x, y };
        if p.is_finite() {
            Ok(p)
        } else {
            Err("vector coordinates must be finite".into())
        }
    }
    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }
    pub fn dot(self, rhs: Self) -> f64 {
        self.x * rhs.x + self.y * rhs.y
    }
    pub fn cross(self, rhs: Self) -> f64 {
        self.x * rhs.y - self.y * rhs.x
    }
    pub fn norm(self) -> f64 {
        self.x.hypot(self.y)
    }
    pub fn distance(self, rhs: Self) -> f64 {
        (self - rhs).norm()
    }
}
impl std::ops::Add for Vec2 {
    type Output = Self;
    fn add(self, r: Self) -> Self {
        Self {
            x: self.x + r.x,
            y: self.y + r.y,
        }
    }
}
impl std::ops::Sub for Vec2 {
    type Output = Self;
    fn sub(self, r: Self) -> Self {
        Self {
            x: self.x - r.x,
            y: self.y - r.y,
        }
    }
}
impl std::ops::Mul<f64> for Vec2 {
    type Output = Self;
    fn mul(self, s: f64) -> Self {
        Self {
            x: self.x * s,
            y: self.y * s,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Polygon {
    pub vertices: Vec<Vec2>,
}
impl Polygon {
    pub fn validate(&self) -> Result<(), String> {
        if self.vertices.iter().any(|p| !p.is_finite()) {
            return Err("polygon coordinates must be finite".into());
        }
        Ok(())
    }
    pub fn perimeter(&self) -> f64 {
        if self.vertices.len() < 2 {
            return 0.0;
        }
        (0..self.vertices.len())
            .map(|i| self.vertices[i].distance(self.vertices[(i + 1) % self.vertices.len()]))
            .sum()
    }
    pub fn centroid(&self) -> Option<Vec2> {
        let area6 = self.signed_area() * 6.0;
        if area6.abs() < f64::EPSILON {
            return None;
        }
        // Relative to a vertex, as in `signed_area`.
        let origin = self.vertices[0];
        let mut x = 0.0;
        let mut y = 0.0;
        for i in 0..self.vertices.len() {
            let a = self.vertices[i] - origin;
            let b = self.vertices[(i + 1) % self.vertices.len()] - origin;
            let cross = a.cross(b);
            x += (a.x + b.x) * cross;
            y += (a.y + b.y) * cross;
        }
        Some(Vec2 {
            x: origin.x + x / area6,
            y: origin.y + y / area6,
        })
    }
    pub fn translate(&self, offset: Vec2) -> Result<Self, String> {
        self.validate()?;
        if !offset.is_finite() {
            return Err("translation must be finite".into());
        }
        Ok(Self {
            vertices: self.vertices.iter().map(|p| *p + offset).collect(),
        })
    }
    pub fn scale(&self, origin: Vec2, factor: f64) -> Result<Self, String> {
        self.validate()?;
        if !origin.is_finite() || !factor.is_finite() {
            return Err("scale origin and factor must be finite".into());
        }
        Ok(Self {
            vertices: self
                .vertices
                .iter()
                .map(|p| origin + (*p - origin) * factor)
                .collect(),
        })
    }
    pub fn rotate(&self, origin: Vec2, angle: f64) -> Result<Self, String> {
        self.validate()?;
        if !origin.is_finite() || !angle.is_finite() {
            return Err("rotation origin and angle must be finite".into());
        }
        let (s, c) = angle.sin_cos();
        Ok(Self {
            vertices: self
                .vertices
                .iter()
                .map(|p| {
                    let q = *p - origin;
                    origin
                        + Vec2 {
                            x: q.x * c - q.y * s,
                            y: q.x * s + q.y * c,
                        }
                })
                .collect(),
        })
    }
    pub fn reflect(&self, line_start: Vec2, line_end: Vec2) -> Result<Self, String> {
        self.validate()?;
        if !line_start.is_finite()
            || !line_end.is_finite()
            || line_start.distance(line_end) <= f64::EPSILON
        {
            return Err("reflection axis must be a finite nonzero line".into());
        }
        let direction = (line_end - line_start) * (1.0 / line_start.distance(line_end));
        Ok(Self {
            vertices: self
                .vertices
                .iter()
                .map(|p| {
                    let relative = *p - line_start;
                    let projection = line_start + direction * relative.dot(direction);
                    projection * 2.0 - *p
                })
                .collect(),
        })
    }

    pub fn triangulate(&self) -> Result<Vec<[Vec2; 3]>, String> {
        self.validate()?;
        if self.vertices.len() < 3 {
            return Ok(vec![]);
        }
        if self.vertices.len() > 4096 {
            return Err("polygon triangulation is limited to 4096 vertices".into());
        }
        if self.has_self_intersection()? {
            return self.triangulate_nonzero();
        }
        let mut ids = (0..self.vertices.len()).collect::<Vec<_>>();
        let orientation = self.signed_area().signum();
        if orientation == 0.0 {
            return Ok(vec![]);
        }
        if orientation < 0.0 {
            ids.reverse()
        }
        let mut triangles = Vec::with_capacity(ids.len() - 2);
        let mut work = 0usize;
        while ids.len() > 3 {
            let mut ear = None;
            for i in 0..ids.len() {
                work += 1;
                if work > MAX_TRIANGULATION_WORK {
                    return Err("polygon triangulation exceeded its work budget".into());
                }
                let ia = ids[(i + ids.len() - 1) % ids.len()];
                let ib = ids[i];
                let ic = ids[(i + 1) % ids.len()];
                let (a, b, c) = (self.vertices[ia], self.vertices[ib], self.vertices[ic]);
                let turn = (b - a).cross(c - b);
                // A corner with no area (a repeated vertex, such as a closing copy of the first, or three
                // collinear points) adds nothing: drop it without a triangle.
                if turn.abs() <= 1e-12 * (b - a).norm() * (c - b).norm() {
                    ear = Some((i, None));
                    break;
                }
                if turn <= 1e-12 {
                    continue;
                }
                let mut contains_vertex = false;
                for id in ids
                    .iter()
                    .copied()
                    .filter(|id| *id != ia && *id != ib && *id != ic)
                {
                    work += 1;
                    if work > MAX_TRIANGULATION_WORK {
                        return Err("polygon triangulation exceeded its work budget".into());
                    }
                    if point_in_triangle(self.vertices[id], a, b, c) {
                        contains_vertex = true;
                        break;
                    }
                }
                if contains_vertex {
                    continue;
                }
                ear = Some((i, Some([a, b, c])));
                break;
            }
            if let Some((index, tri)) = ear {
                triangles.extend(tri);
                ids.remove(index);
            } else {
                // Rounding can hide every ear of a valid outline; the winding
                // tessellation does not depend on finding one.
                return self.triangulate_nonzero();
            }
        }
        triangles.push([
            self.vertices[ids[0]],
            self.vertices[ids[1]],
            self.vertices[ids[2]],
        ]);
        Ok(triangles)
    }

    pub fn triangulate_nonzero(&self) -> Result<Vec<[Vec2; 3]>, String> {
        self.validate()?;
        let n = self.vertices.len();
        if n < 3 {
            return Ok(Vec::new());
        }
        if n > 4096 {
            return Err("polygon triangulation is limited to 4096 vertices".into());
        }
        let mut work = 0usize;
        let mut x_events: Vec<f64> = self.vertices.iter().map(|point| point.x).collect();
        for i in 0..n {
            for j in i + 1..n {
                work += 1;
                if work > MAX_WINDING_WORK {
                    return Err("polygon winding tessellation exceeded its work budget".into());
                }
                if adjacent_edges(i, j, n) {
                    continue;
                }
                if let Some(x) = segment_intersection_x(
                    self.vertices[i],
                    self.vertices[(i + 1) % n],
                    self.vertices[j],
                    self.vertices[(j + 1) % n],
                ) {
                    x_events.push(x);
                }
            }
        }
        x_events.sort_by(f64::total_cmp);
        x_events.dedup_by(|a, b| (*a - *b).abs() <= 1e-12 * (1.0 + a.abs().max(b.abs())));
        let mut triangles = Vec::new();
        for slab in x_events.windows(2) {
            let (left, right) = (slab[0], slab[1]);
            if right - left <= 1e-14 * (1.0 + left.abs().max(right.abs())) {
                continue;
            }
            let middle = left / 2.0 + right / 2.0;
            let mut crossings = Vec::new();
            for i in 0..n {
                work += 1;
                if work > MAX_WINDING_WORK {
                    return Err("polygon winding tessellation exceeded its work budget".into());
                }
                let a = self.vertices[i];
                let b = self.vertices[(i + 1) % n];
                if (a.x <= middle && middle < b.x) || (b.x <= middle && middle < a.x) {
                    let y = a.y + (middle - a.x) * ((b.y - a.y) / (b.x - a.x));
                    crossings.push((y, if b.x > a.x { 1_i32 } else { -1_i32 }, a, b));
                }
            }
            crossings.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut winding = 0i32;
            let mut lower = None;
            for crossing in &crossings {
                let before = winding;
                winding += crossing.1;
                if before == 0 && winding != 0 {
                    lower = Some(*crossing);
                } else if before != 0
                    && winding == 0
                    && let Some(bottom) = lower.take()
                {
                    let bottom_left = edge_y(bottom.2, bottom.3, left);
                    let bottom_right = edge_y(bottom.2, bottom.3, right);
                    let top_left = edge_y(crossing.2, crossing.3, left);
                    let top_right = edge_y(crossing.2, crossing.3, right);
                    let quad = [
                        Vec2 {
                            x: left,
                            y: bottom_left,
                        },
                        Vec2 {
                            x: right,
                            y: bottom_right,
                        },
                        Vec2 {
                            x: right,
                            y: top_right,
                        },
                        Vec2 {
                            x: left,
                            y: top_left,
                        },
                    ];
                    push_nonzero_quad(&mut triangles, quad);
                }
            }
        }
        Ok(triangles)
    }

    fn has_self_intersection(&self) -> Result<bool, String> {
        let n = self.vertices.len();
        let mut work = 0usize;
        for i in 0..n {
            for j in i + 1..n {
                work += 1;
                if work > MAX_WINDING_WORK {
                    return Err("polygon intersection check exceeded its work budget".into());
                }
                if !adjacent_edges(i, j, n)
                    && segment_intersection_x(
                        self.vertices[i],
                        self.vertices[(i + 1) % n],
                        self.vertices[j],
                        self.vertices[(j + 1) % n],
                    )
                    .is_some()
                {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    pub fn signed_area(&self) -> f64 {
        if self.vertices.len() < 3 {
            return 0.0;
        }
        // Measured from a vertex: far from the origin, products of absolute coordinates cancel to noise.
        let origin = self.vertices[0];
        let mut sum = 0.0;
        for i in 0..self.vertices.len() {
            let a = self.vertices[i] - origin;
            sum += a.cross(self.vertices[(i + 1) % self.vertices.len()] - origin);
        }
        sum * 0.5
    }
    pub fn area(&self) -> f64 {
        self.signed_area().abs()
    }

    pub fn contains(&self, p: Vec2) -> bool {
        if self.vertices.len() < 3 || !p.is_finite() {
            return false;
        }
        let mut inside = false;
        for i in 0..self.vertices.len() {
            let a = self.vertices[i];
            let b = self.vertices[(i + 1) % self.vertices.len()];
            let ab = b - a;
            let ap = p - a;
            let cross = ab.cross(ap);
            if cross.abs() <= 1e-12 * (1.0 + ab.norm()) && ap.dot(p - b) <= 1e-12 {
                return true;
            }
            if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
                inside = !inside
            }
        }
        inside
    }
}

fn adjacent_edges(a: usize, b: usize, vertex_count: usize) -> bool {
    a == b || (a + 1) % vertex_count == b || (b + 1) % vertex_count == a
}

fn segment_intersection_x(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> Option<f64> {
    let r = b - a;
    let s = d - c;
    let denominator = r.cross(s);
    if denominator.abs() <= 1e-14 * (1.0 + r.norm() * s.norm()) {
        return None;
    }
    let t = (c - a).cross(s) / denominator;
    let u = (c - a).cross(r) / denominator;
    if (1e-12..1.0 - 1e-12).contains(&t) && (1e-12..1.0 - 1e-12).contains(&u) {
        Some(a.x + t * r.x)
    } else {
        None
    }
}

fn edge_y(a: Vec2, b: Vec2, x: f64) -> f64 {
    if (b.x - a.x).abs() <= f64::EPSILON {
        (a.y + b.y) * 0.5
    } else {
        a.y + (x - a.x) * ((b.y - a.y) / (b.x - a.x))
    }
}

fn push_nonzero_quad(output: &mut Vec<[Vec2; 3]>, quad: [Vec2; 4]) {
    if quad.iter().any(|point| !point.is_finite()) {
        return;
    }
    let first_area = (quad[1] - quad[0]).cross(quad[2] - quad[0]);
    let second_area = (quad[2] - quad[0]).cross(quad[3] - quad[0]);
    if first_area.abs() > 1e-14 {
        output.push([quad[0], quad[1], quad[2]]);
    }
    if second_area.abs() > 1e-14 {
        output.push([quad[0], quad[2], quad[3]]);
    }
}

fn point_in_triangle(p: Vec2, a: Vec2, b: Vec2, c: Vec2) -> bool {
    let d1 = (b - a).cross(p - a);
    let d2 = (c - b).cross(p - b);
    let d3 = (a - c).cross(p - c);
    d1 >= -1e-12 && d2 >= -1e-12 && d3 >= -1e-12
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn area_and_centroid_survive_a_distant_origin() {
        let p = Polygon {
            vertices: vec![
                Vec2 { x: 1e8, y: 1e8 },
                Vec2 { x: 1e8 + 3., y: 1e8 },
                Vec2 { x: 1e8, y: 1e8 + 3. },
            ],
        };
        assert_eq!(p.area(), 4.5);
        assert_eq!(p.centroid(), Some(Vec2 { x: 1e8 + 1., y: 1e8 + 1. }));
    }
    #[test]
    fn polygon_area_and_contains() {
        let p = Polygon {
            vertices: vec![
                Vec2 { x: 0., y: 0. },
                Vec2 { x: 2., y: 0. },
                Vec2 { x: 2., y: 1. },
                Vec2 { x: 0., y: 1. },
            ],
        };
        assert_eq!(p.area(), 2.);
        assert!(p.contains(Vec2 { x: 1., y: 0.5 }));
        assert!(!p.contains(Vec2 { x: 3., y: 0.5 }));
    }
    #[test]
    fn nonzero_tessellation_fills_both_bowtie_lobes() {
        let polygon = Polygon {
            vertices: vec![
                Vec2 { x: 0.0, y: 0.0 },
                Vec2 { x: 2.0, y: 2.0 },
                Vec2 { x: 0.0, y: 2.0 },
                Vec2 { x: 2.0, y: 0.0 },
            ],
        };
        let triangles = polygon.triangulate().unwrap();
        assert!(triangles.len() >= 2);
        let area = triangles
            .iter()
            .map(|triangle| {
                Polygon {
                    vertices: triangle.to_vec(),
                }
                .area()
            })
            .sum::<f64>();
        assert!((area - 2.0).abs() < 1e-10);
    }

    #[test]
    fn triangulates_concave_polygon_and_affine_transforms() {
        let p = Polygon {
            vertices: vec![
                Vec2 { x: 0., y: 0. },
                Vec2 { x: 2., y: 0. },
                Vec2 { x: 2., y: 2. },
                Vec2 { x: 1., y: 1. },
                Vec2 { x: 0., y: 2. },
            ],
        };
        let triangles = p.triangulate().unwrap();
        assert_eq!(triangles.len(), 3);
        assert!(
            (triangles
                .iter()
                .map(|t| Polygon {
                    vertices: t.to_vec()
                }
                .area())
                .sum::<f64>()
                - p.area())
            .abs()
                < 1e-12
        );
        let moved = p.translate(Vec2 { x: 3., y: -2. }).unwrap();
        assert_eq!(moved.area(), p.area());
    }
}
