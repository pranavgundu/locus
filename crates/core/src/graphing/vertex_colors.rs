//! A row's color field: an expression in `x`, `y` and `z` that returns a color,
//! evaluated at every vertex of the sampled geometry.

use super::syntax::replace_identifier;
use super::types::{ItemStart, NO_COLOR, Rgb, VertexColors};
use super::{GraphOutput, Point};
use crate::expression::{Context, Value, compile};
use crate::geometry::Vec3;
use crate::interaction::Color;
use std::collections::HashMap;

/// Most distinct positions evaluated for one row, so a huge mesh cannot stall a scene.
const MAX_EVALUATIONS: usize = 400_000;

struct Painter {
    expression: super::ColorField,
    context: Context,
    cache: HashMap<[u64; 3], Rgb>,
    failure: Option<String>,
    evaluations: usize,
}

impl Painter {
    /// The colors at `points`, in order. Positions already seen reuse their color; the rest are
    /// evaluated together as blocks. Failures, the evaluation cap and the cache behave as if each
    /// position had been evaluated one after another in this order.
    fn colors(&mut self, points: impl Iterator<Item = [f64; 3]>) -> Vec<Rgb> {
        let mut slots: Vec<Result<Rgb, usize>> = Vec::with_capacity(points.size_hint().0);
        let mut jobs: Vec<[f64; 3]> = Vec::new();
        let mut keys: Vec<[u64; 3]> = Vec::new();
        let mut queued: HashMap<[u64; 3], usize> = HashMap::new();
        let mut capped = false;
        for [x, y, z] in points {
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
        let mut computed: Vec<Rgb> = Vec::with_capacity(jobs.len());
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
                        let Color { r, g, b, .. } = *color;
                        [r as f32, g as f32, b as f32]
                    }
                    Ok(_) => {
                        self.failure.get_or_insert_with(|| {
                            "color field must return a color, like rgb(r, g, b) or hsv(h, s, v)"
                                .into()
                        });
                        NO_COLOR
                    }
                    Err(error) => {
                        self.failure.get_or_insert_with(|| {
                            format!("color field at ({x:.3}, {y:.3}, {z:.3}): {error}")
                        });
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

    fn flat(&mut self, points: &[Point]) -> Vec<Rgb> {
        self.colors(points.iter().map(|p| [p.x, p.y, 0.0]))
    }
    fn space(&mut self, points: &[Vec3]) -> Vec<Rgb> {
        self.colors(points.iter().map(|p| [p.x, p.y, p.z]))
    }
}

/// Inlines definitions that could not evaluate on their own because they use the
/// plot variables, as in `C=rgb(x,y,z)`. Returns the expanded source and the
/// names that were inlined.
pub fn expand_definitions(source: &str, context: &Context) -> (String, Vec<String>) {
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

/// Colors every vertex of `output` by `source`, an expression such as `C(x,y,z)`
/// or `rgb(255*abs(sin(x)), 40, 200)`. A failing vertex keeps the row's own
/// color and the first failure is returned, so one bad point still shows the rest.
pub fn apply_color_field(
    output: &mut GraphOutput,
    source: &str,
    context: &Context,
) -> Result<(), String> {
    let (source, _) = expand_definitions(source, context);
    let expression = compile(&source)?;
    // A field that does not read the position is one color, or one color per
    // item of a list graph: evaluate it once.
    let positional = expression
        .dependencies()
        .iter()
        .any(|name| matches!(name.as_str(), "x" | "y" | "z") && !context.variables.contains_key(name));
    if !positional {
        return match crate::interaction::clamping_channels(|| expression.evaluate(context))? {
            Value::Color(color) => {
                output.color = Some(rgb(*color));
                Ok(())
            }
            Value::List(items) => {
                let colors = items
                    .iter()
                    .map(|item| match item {
                        Value::Color(color) => Ok(rgb(**color)),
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
    let mut painter = Painter {
        expression: expression.into(),
        context: context.clone(),
        cache: HashMap::new(),
        failure: None,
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
    for (triangle, vertex) in output.surface_triangles.iter_mut().zip(surface.chunks_exact(3)) {
        let [a, b, c] = [vertex[0], vertex[1], vertex[2]];
        let color = |[r, g, b]: Rgb| {
            if r < 0.0 {
                // The surface keeps the row's color wherever the field is undefined.
                None
            } else {
                Some(Color {
                    r: r as f64,
                    g: g as f64,
                    b: b as f64,
                    a: 1.0,
                })
            }
        };
        triangle.colors = match (color(a), color(b), color(c)) {
            (Some(a), Some(b), Some(c)) => Some([a, b, c]),
            _ => None,
        };
    }
    output.vertex_colors = Some(colors);
    painter.failure.map_or(Ok(()), Err)
}

fn rgb(color: Color) -> Rgb {
    [color.r as f32, color.g as f32, color.b as f32]
}

/// Item k of a list graph takes color k. A plain point list is one item per point.
fn paint_items(output: &mut GraphOutput, colors: &[Rgb]) {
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
            a: 1.0,
        };
        for i in span(k, |s| s.surface_triangles) {
            output.surface_triangles[i].colors = Some([color; 3]);
        }
    }
    output.vertex_colors = Some(paint);
}
