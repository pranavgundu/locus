//! A row's color field: an expression in `x`, `y` and `z` that returns a color,
//! evaluated at every vertex of the sampled geometry.

use super::syntax::replace_identifier;
use super::types::{ItemStart, NO_COLOR, Rgba, VertexColors};
use super::{GraphOutput, Point, SamplingOptions, Viewport};
use crate::expression::{Context, Value, compile};
use crate::geometry::Vec3;
use crate::interaction::Color;
use std::collections::HashMap;

/// Most distinct positions evaluated for one row, so a huge mesh cannot stall a scene.
const MAX_EVALUATIONS: usize = 400_000;

struct Painter {
    expression: super::ColorField,
    context: Context,
    cache: HashMap<[u64; 3], Rgba>,
    log_axes: [bool; 2],
    failure: Option<String>,
    undefined: Option<String>,
    painted: bool,
    evaluations: usize,
}

impl Painter {
    /// The colors at `points`, in order.
    fn colors(&mut self, points: impl Iterator<Item = [f64; 3]>) -> Vec<Rgba> {
        let mut slots: Vec<Result<Rgba, usize>> = Vec::with_capacity(points.size_hint().0);
        let mut jobs: Vec<[f64; 3]> = Vec::new();
        let mut keys: Vec<[u64; 3]> = Vec::new();
        let mut queued: HashMap<[u64; 3], usize> = HashMap::new();
        let mut capped = false;
        for [x, y, z] in points {
            // Geometry from the log-axis sampler is already in view coordinates.
            let world = |v: f64, log: bool| if log { 10f64.powf(v) } else { v };
            let [u, v] = self.log_axes;
            if (u && x == super::sampling::axes::OFF_AXIS) || (v && y == super::sampling::axes::OFF_AXIS) {
                slots.push(Ok(NO_COLOR));
                continue;
            }
            let (x, y) = (world(x, u), world(y, v));
            if !(x.is_finite() && y.is_finite() && z.is_finite()) {
                slots.push(Ok(NO_COLOR));
                continue;
            }
            let key = [x.to_bits(), y.to_bits(), z.to_bits()];
            if let Some(color) = self.cache.get(&key) {
                slots.push(Ok(*color));
            } else if let Some(&job) = queued.get(&key) {
                slots.push(Err(job));
            } else if self.evaluations >= MAX_EVALUATIONS {
                capped = true;
                slots.push(Ok(NO_COLOR));
            } else {
                self.evaluations += 1;
                queued.insert(key, jobs.len());
                slots.push(Err(jobs.len()));
                jobs.push([x, y, z]);
                keys.push(key);
            }
        }
        let mut computed: Vec<Rgba> = Vec::with_capacity(jobs.len());
        if !jobs.is_empty() {
            let column = |axis: usize| -> Vec<f64> { jobs.iter().map(|p| p[axis]).collect() };
            let (xs, ys, zs) = (column(0), column(1), column(2));
            let values = crate::interaction::clamping_channels(|| {
                self.expression
                    .evaluate_block(&["x", "y", "z"], &[&xs, &ys, &zs], &mut self.context)
            });
            for (value, &[x, y, z]) in values.into_iter().zip(&jobs) {
                let color = match value {
                    Ok(Value::Color(color)) => {
                        self.painted = true;
                        rgba(*color)
                    }
                    Ok(Value::Undefined) => {
                        self.undefined.get_or_insert_with(|| "color field is undefined".into());
                        NO_COLOR
                    }
                    Ok(_) => {
                        self.failure.get_or_insert_with(|| {
                            "color field must return a color, like rgb(r, g, b) or hsv(h, s, v)"
                                .into()
                        });
                        NO_COLOR
                    }
                    Err(error) => {
                        // A singularity can affect one vertex without invalidating the rest of the field.
                        let failure = match error.as_str() {
                            "division by zero" | "zero cannot be raised to this power" => &mut self.undefined,
                            _ => &mut self.failure,
                        };
                        failure.get_or_insert_with(|| format!("color field at ({x:.3}, {y:.3}, {z:.3}): {error}"));
                        NO_COLOR
                    }
                };
                computed.push(color);
            }
            for (key, color) in keys.into_iter().zip(&computed) {
                self.cache.insert(key, *color);
            }
        }
        if capped {
            self.failure
                .get_or_insert_with(|| "too many vertices for a color field".into());
        }
        slots
            .into_iter()
            .map(|slot| slot.unwrap_or_else(|job| computed[job]))
            .collect()
    }

    fn flat(&mut self, points: &[Point]) -> Vec<Rgba> {
        self.colors(points.iter().map(|p| [p.x, p.y, 0.0]))
    }
    fn space(&mut self, points: &[Vec3]) -> Vec<Rgba> {
        self.colors(points.iter().map(|p| [p.x, p.y, p.z]))
    }
}

/// Inlines definitions that could not evaluate on their own because they use the plot variables, as in
/// `C=rgb(x,y,z)`.
pub fn expand_definitions(source: &str, context: &Context) -> (String, Vec<String>) {
    expand_definitions_except(source, context, |_| false)
}

pub(crate) fn expand_definitions_except(
    source: &str,
    context: &Context,
    bound: impl Fn(&str) -> bool,
) -> (String, Vec<String>) {
    let mut source = source.to_string();
    let mut used = Vec::new();
    for _ in 0..8 {
        let Ok(expression) = compile(&source) else {
            break;
        };
        let mut names: Vec<_> = expression
            .dependencies()
            .into_iter()
            .filter(|name| {
                !["x", "y", "z"].contains(&name.as_str())
                    && !bound(name)
                    && !context.variables.contains_key(name)
                    && context.definitions.contains_key(name)
            })
            .collect();
        if names.is_empty() {
            break;
        }
        names.sort();
        for name in names {
            source =
                replace_identifier(&source, &name, &format!("({})", context.definitions[&name]));
            used.push(name);
        }
    }
    (source, used)
}

/// Geometry samplers may reduce a straight line to two endpoints, but the color along it
/// need not be linear. Keep short existing edges and add samples along long chords.
fn subdivide<P: Copy>(
    path: &mut Vec<P>,
    coords: impl Fn(P) -> [f64; 3],
    point: impl Fn([f64; 3]) -> P,
    steps_per_unit: [f64; 3],
    remaining: &mut usize,
) {
    let parts = |a, b| {
        let a = coords(a);
        let b = coords(b);
        let length = (0..3)
            .map(|i| (b[i] - a[i]).abs() * steps_per_unit[i])
            .fold(0.0_f64, f64::max);
        // Use an even count on split edges so that the midpoint is evaluated, not interpolated.
        if length > 1.0 { 2 * (length / 2.0).ceil().clamp(1.0, 512.0) as usize } else { 1 }
    };
    if *remaining == 0 || !path.windows(2).any(|pair| parts(pair[0], pair[1]) > 1) {
        return;
    }
    let original = std::mem::take(path);
    *path = Vec::with_capacity(original.len());
    path.push(original[0]);
    for pair in original.windows(2) {
        let [a, b] = [coords(pair[0]), coords(pair[1])];
        let count = parts(pair[0], pair[1]).min(*remaining + 1);
        for k in 1..count {
            // Keep the midpoint exact. Dither the other positions within their cells so
            // a periodic field cannot vanish just because its zeros match the grid.
            let jitter = if 2 * k == count { 0.0 } else { ((k as f64 * 0.618_033_988_75).fract() - 0.5) * 0.5 };
            let t = (k as f64 + jitter) / count as f64;
            path.push(point(std::array::from_fn(|i| (1.0 - t) * a[i] + t * b[i])));
        }
        *remaining -= count - 1;
        path.push(pair[1]);
    }
}

fn subdivide_strokes(output: &mut GraphOutput, viewport: Viewport) {
    let width = viewport.x_max - viewport.x_min;
    let height = viewport.y_max - viewport.y_min;
    let scale = [512.0 / width, 512.0 / height, 512.0 / width.max(height)];
    let mut remaining = 32_768;
    for path in output.segments.iter_mut().chain(&mut output.contours)
        .chain(output.styled_contours.iter_mut().map(|c| &mut c.points))
        .chain(output.connected_paths.iter_mut().map(|p| &mut p.points))
    {
        subdivide(path, |p| [p.x, p.y, 0.0], |[x, y, _]| Point { x, y }, scale, &mut remaining);
    }
    for path in output.space_segments.iter_mut()
        .chain(output.connected_paths3d.iter_mut().map(|p| &mut p.points))
    {
        subdivide(path, |p| [p.x, p.y, p.z], |[x, y, z]| Vec3 { x, y, z }, scale, &mut remaining);
    }
}

/// Colors every vertex of `output` by `source`, an expression such as `C(x,y,z)` or `rgb(255*abs(sin(x)), 40,
/// 200)`.
pub fn apply_color_field(
    output: &mut GraphOutput,
    source: &str,
    context: &Context,
    viewport: Viewport,
    options: SamplingOptions,
) -> Result<(), String> {
    let (source, _) = expand_definitions(source, context);
    let expression = compile(&source)?;
    // A field that does not read the position is one color, or one color per
    // item of a list graph: evaluate it once.
    let positional = expression
        .dependencies_with_functions(context)
        .iter()
        .any(|name| matches!(name.as_str(), "x" | "y" | "z") && !context.variables.contains_key(name));
    if !positional {
        return match crate::interaction::clamping_channels(|| expression.evaluate(context))? {
            Value::Color(color) => {
                output.color = Some(rgba(*color));
                Ok(())
            }
            Value::List(items) => {
                let colors = items
                    .iter()
                    .map(|item| match item {
                        Value::Color(color) => Ok(rgba(**color)),
                        Value::Undefined => Ok(NO_COLOR),
                        _ => Err("a list of colors must hold only colors".to_string()),
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                paint_items(output, &colors);
                Ok(())
            }
            _ => Err("color must be a color like rgb(r, g, b), or a list of colors".into()),
        };
    }
    subdivide_strokes(output, viewport);
    let mut painter = Painter {
        expression: expression.into(),
        context: context.clone(),
        cache: HashMap::new(),
        log_axes: [options.log_x, options.log_y],
        failure: None,
        undefined: None,
        painted: false,
        evaluations: 0,
    };
    let mut colors = VertexColors {
        segments: output.segments.iter().map(|p| painter.flat(p)).collect(),
        ..VertexColors::default()
    };
    colors.contours = output.contours.iter().map(|p| painter.flat(p)).collect();
    colors.styled_contours = output
        .styled_contours
        .iter()
        .map(|c| painter.flat(&c.points))
        .collect();
    colors.connected_paths = output
        .connected_paths
        .iter()
        .map(|p| painter.flat(&p.points))
        .collect();
    colors.points = painter.flat(&output.points);
    colors.space_segments = output
        .space_segments
        .iter()
        .map(|p| painter.space(p))
        .collect();
    colors.connected_paths3d = output
        .connected_paths3d
        .iter()
        .map(|p| painter.space(&p.points))
        .collect();
    colors.points3d = painter.space(&output.points3d);
    let centroid = |t: &[Point; 3]| {
        Point {
            x: (t[0].x + t[1].x + t[2].x) / 3.0,
            y: (t[0].y + t[1].y + t[2].y) / 3.0,
        }
    };
    colors.polygons = output
        .polygons
        .iter()
        .map(|p| painter.colors(p.vertices.iter().map(|v| [v.x, v.y, 0.0])))
        .collect();
    colors.polygon_mesh = painter.colors(output.polygon_mesh.iter().map(|t| {
        let c = centroid(t);
        [c.x, c.y, 0.0]
    }));
    colors.inequality_mesh = painter.colors(output.inequality_mesh.iter().map(|t| {
        let c = centroid(t);
        [c.x, c.y, 0.0]
    }));
    let surface = painter.colors(
        output
            .surface_triangles
            .iter()
            .flat_map(|t| t.vertices.map(|v| [v.x, v.y, v.z])),
    );
    let (face_colors, _) = surface.as_chunks::<3>();
    for (triangle, &[a, b, c]) in output.surface_triangles.iter_mut().zip(face_colors) {
        let color = |[r, g, b, a]: Rgba| {
            if r < 0.0 {
                // The surface keeps the row's color wherever the field is undefined.
                None
            } else {
                Some(Color {
                    r: r as f64,
                    g: g as f64,
                    b: b as f64,
                    a: a as f64,
                })
            }
        };
        triangle.colors = match (color(a), color(b), color(c)) {
            (Some(a), Some(b), Some(c)) => Some([a, b, c]),
            _ => None,
        };
    }
    output.vertex_colors = Some(colors);
    painter.failure.or(if painter.painted { None } else { painter.undefined }).map_or(Ok(()), Err)
}

fn rgba(color: Color) -> Rgba {
    [color.r as f32, color.g as f32, color.b as f32, color.a as f32]
}

/// Item k of a list graph takes color k. A plain point list is one item per point.
fn paint_items(output: &mut GraphOutput, colors: &[Rgba]) {
    let mut items = output.items.clone();
    if items.is_empty() {
        items = (0..output.points.len().max(output.points3d.len()))
            .map(|k| ItemStart {
                points: k.min(output.points.len()),
                points3d: k.min(output.points3d.len()),
                ..ItemStart::default()
            })
            .collect();
    }
    let end = ItemStart::of(output);
    let color_of = |k: usize| colors.get(k).copied().unwrap_or(NO_COLOR);
    let span = |k: usize, field: fn(&ItemStart) -> usize| {
        let from = field(&items[k]);
        let to = items.get(k + 1).map_or(field(&end), field);
        from..to.max(from)
    };
    let mut paint = VertexColors {
        segments: output.segments.iter().map(|p| vec![NO_COLOR; p.len()]).collect(),
        connected_paths: output
            .connected_paths
            .iter()
            .map(|p| vec![NO_COLOR; p.points.len()])
            .collect(),
        points: vec![NO_COLOR; output.points.len()],
        space_segments: output.space_segments.iter().map(|p| vec![NO_COLOR; p.len()]).collect(),
        connected_paths3d: output
            .connected_paths3d
            .iter()
            .map(|p| vec![NO_COLOR; p.points.len()])
            .collect(),
        points3d: vec![NO_COLOR; output.points3d.len()],
        polygons: output
            .polygons
            .iter()
            .map(|p| vec![NO_COLOR; p.vertices.len()])
            .collect(),
        polygon_mesh: vec![NO_COLOR; output.polygon_mesh.len()],
        inequality_mesh: vec![NO_COLOR; output.inequality_mesh.len()],
        ..VertexColors::default()
    };
    for k in 0..items.len() {
        let c = color_of(k);
        if c[0] < 0.0 {
            continue;
        }
        for i in span(k, |s| s.segments) {
            paint.segments[i].fill(c);
        }
        for i in span(k, |s| s.connected_paths) {
            paint.connected_paths[i].fill(c);
        }
        for i in span(k, |s| s.points) {
            paint.points[i] = c;
        }
        for i in span(k, |s| s.space_segments) {
            paint.space_segments[i].fill(c);
        }
        for i in span(k, |s| s.connected_paths3d) {
            paint.connected_paths3d[i].fill(c);
        }
        for i in span(k, |s| s.points3d) {
            paint.points3d[i] = c;
        }
        for i in span(k, |s| s.polygons) {
            paint.polygons[i].fill(c);
        }
        for i in span(k, |s| s.polygon_mesh) {
            paint.polygon_mesh[i] = c;
        }
        for i in span(k, |s| s.inequality_mesh) {
            paint.inequality_mesh[i] = c;
        }
        let color = Color {
            r: c[0] as f64,
            g: c[1] as f64,
            b: c[2] as f64,
            a: c[3] as f64,
        };
        for i in span(k, |s| s.surface_triangles) {
            output.surface_triangles[i].colors = Some([color; 3]);
        }
    }
    output.vertex_colors = Some(paint);
}
