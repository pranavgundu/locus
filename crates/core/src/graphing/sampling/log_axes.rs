//! Logarithmic axes.
//!
//! With a log axis the host works in *view coordinates*: along a log x axis the view
//! coordinate is u = log₁₀ x, so the viewport, the renderer, panning and zooming all stay
//! linear in u and only the tick labels show 10ᵘ. The sampler returns geometry in view
//! coordinates too.
//!
//! Rows defined by an expression in x and y (`y = f(x)`, implicit curves, inequalities and
//! regions) and parametric curves are rewritten into view coordinates and sampled there, so a curve is sampled
//! evenly across the decades on screen: `y = f(x)` on log-log axes is drawn as
//! `v = log₁₀ f(10ᵘ)`. Everything else (points, segments, polygons and polar
//! curves) is sampled in ordinary coordinates over the matching window and its output is
//! mapped through log₁₀. Straight edges are subdivided so a line bends as it should, and a
//! path is cut where it reaches zero or below, which a log axis cannot show.

use super::{GraphExpression, GraphKind, GraphOutput, Point, SamplingOptions, Viewport, empty_output, merge_output};
use crate::graphing::types::{ItemStart, PlotGeometry, Rgb};

/// Where a coordinate that a log axis cannot show (zero or negative) is put, in view
/// coordinates, so that point lists keep their indices: far below anything on screen.
pub const OFF_AXIS: f64 = -1.0e6;
/// View coordinates are clamped to this many decades either way.
const MAX_DECADE: f64 = 300.0;
/// Subdivision depth for one straight edge: at most 2⁸ pieces.
const MAX_DEPTH: u32 = 8;

#[derive(Clone, Copy)]
struct Axes {
    x: bool,
    y: bool,
}

pub(super) fn sample_log_axes(
    expressions: &[GraphExpression],
    viewport: Viewport,
    options: SamplingOptions,
    context: &crate::expression::Context,
) -> Result<Vec<GraphOutput>, String> {
    viewport.validate()?;
    let axes = Axes { x: options.log_x, y: options.log_y };
    let linear = SamplingOptions { log_x: false, log_y: false, ..options };
    let window = axes.linear_viewport(viewport)?;
    expressions
        .iter()
        .map(|graph| axes.sample(graph, viewport, window, linear, context))
        .collect()
}

impl Axes {
    /// The ordinary-coordinate window a view-coordinate viewport shows.
    fn linear_viewport(self, v: Viewport) -> Result<Viewport, String> {
        let exp = |u: f64| 10f64.powf(u.clamp(-MAX_DECADE, MAX_DECADE));
        let window = Viewport {
            x_min: if self.x { exp(v.x_min) } else { v.x_min },
            x_max: if self.x { exp(v.x_max) } else { v.x_max },
            y_min: if self.y { exp(v.y_min) } else { v.y_min },
            y_max: if self.y { exp(v.y_max) } else { v.y_max },
        };
        window.validate()?;
        Ok(window)
    }

    fn sample(
        self,
        graph: &GraphExpression,
        viewport: Viewport,
        window: Viewport,
        options: SamplingOptions,
        context: &crate::expression::Context,
    ) -> Result<GraphOutput, String> {
        let one = |kind: GraphKind, view: Viewport, options: SamplingOptions| {
            let graph = GraphExpression { id: graph.id.clone(), visible: graph.visible, kind };
            super::sample_graphs_with_context(std::slice::from_ref(&graph), view, options, context)
                .map(|mut outputs| outputs.remove(0))
        };
        if let GraphKind::Group { items } = &graph.kind {
            // As for groups on linear axes: one shader slot, so members stay geometry.
            let options = SamplingOptions { prefer_implicit_shader: false, ..options };
            let mut merged = empty_output(&graph.id);
            for kind in items {
                let part = GraphExpression { id: graph.id.clone(), visible: graph.visible, kind: kind.clone() };
                let output = self.sample(&part, viewport, window, options, context)?;
                let start = ItemStart::of(&merged);
                merge_output(&mut merged, output);
                merged.items.push(start);
            }
            return Ok(merged);
        }
        if let Some(kind) = self.rewrite(&graph.kind) {
            return one(kind, viewport, options);
        }
        // A shader would draw in ordinary coordinates; this output is mapped afterwards.
        let mut output = one(graph.kind.clone(), window, SamplingOptions { prefer_implicit_shader: false, ..options })?;
        let tolerance = 1e-3 * (viewport.x_max - viewport.x_min).min(viewport.y_max - viewport.y_min);
        self.map_output(&mut output, viewport, tolerance);
        Ok(output)
    }

    /// `expression` with every log axis's variable read from its view coordinate.
    fn substitute(self, expression: &str) -> String {
        let bindings: Vec<&str> = [(self.x, "x=10^x"), (self.y, "y=10^y")]
            .into_iter()
            .filter_map(|(on, binding)| on.then_some(binding))
            .collect();
        format!("({expression}) with {}", bindings.join(", "))
    }

    /// The same row in view coordinates, for the kinds defined by an expression in x and y.
    fn rewrite(self, kind: &GraphKind) -> Option<GraphKind> {
        Some(match kind {
            GraphKind::Function { expression } => {
                let value = if self.y { format!("log10({expression})") } else { expression.clone() };
                let expression = if self.x { Axes { x: true, y: false }.substitute(&value) } else { value };
                GraphKind::Function { expression }
            }
            GraphKind::Parametric { x_expression, y_expression, parameter, start, end } => GraphKind::Parametric {
                x_expression: self.coordinate_expression(self.x, x_expression),
                y_expression: self.coordinate_expression(self.y, y_expression),
                parameter: parameter.clone(),
                start: *start,
                end: *end,
            },
            GraphKind::ParametricDynamic { x_expression, y_expression, parameter, start_expression, end_expression } => {
                GraphKind::ParametricDynamic {
                    x_expression: self.coordinate_expression(self.x, x_expression),
                    y_expression: self.coordinate_expression(self.y, y_expression),
                    parameter: parameter.clone(),
                    start_expression: start_expression.clone(),
                    end_expression: end_expression.clone(),
                }
            }
            GraphKind::Implicit { expression } => GraphKind::Implicit { expression: self.substitute(expression) },
            GraphKind::Inequality { expression, relation } => GraphKind::Inequality {
                expression: self.substitute(expression),
                relation: *relation,
            },
            GraphKind::Region { predicate, boundary_style } => GraphKind::Region {
                predicate: self.substitute(predicate),
                boundary_style: *boundary_style,
            },
            _ => return None,
        })
    }

    fn coordinate_expression(self, log: bool, expression: &str) -> String {
        if log { format!("log10({expression})") } else { expression.to_string() }
    }

    fn coordinate(log: bool, value: f64) -> Option<f64> {
        if !log {
            Some(value)
        } else if value > 0.0 {
            Some(value.log10())
        } else {
            None
        }
    }

    fn view(self, p: Point) -> Option<Point> {
        Some(Point { x: Self::coordinate(self.x, p.x)?, y: Self::coordinate(self.y, p.y)? })
    }

    /// A point that keeps its place in a list even when an axis cannot show it.
    fn view_or_off(self, p: Point) -> Point {
        Point {
            x: Self::coordinate(self.x, p.x).unwrap_or(OFF_AXIS),
            y: Self::coordinate(self.y, p.y).unwrap_or(OFF_AXIS),
        }
    }

    /// The part of the straight edge `a`→`b` (as fractions 0..1 along it) where every log
    /// coordinate is at least `floor`, a decade below the view: nearer zero the edge is off
    /// screen anyway, and stopping there keeps it from running down to −∞.
    fn clip(self, a: Point, b: Point, floor: Point) -> Option<(f64, f64)> {
        let (mut t0, mut t1) = (0.0f64, 1.0f64);
        for (log, a, b, low) in [(self.x, a.x, b.x, floor.x), (self.y, a.y, b.y, floor.y)] {
            if !log {
                continue;
            }
            let d = b - a;
            if d == 0.0 {
                if a < low {
                    return None;
                }
            } else {
                let t = (low - a) / d;
                if d > 0.0 { t0 = t0.max(t) } else { t1 = t1.min(t) }
            }
        }
        (t0 <= t1 && t0.is_finite() && t1.is_finite()).then_some((t0, t1))
    }

    /// A path in ordinary coordinates as one or more runs in view coordinates, each straight
    /// edge subdivided until it is within `tolerance` of the true curve.
    fn path(self, points: &[Point], colors: Option<&[Rgb]>, floor: Point, tolerance: f64) -> Vec<(Vec<Point>, Vec<Rgb>)> {
        let mut runs = Vec::new();
        let mut run: (Vec<Point>, Vec<Rgb>) = (Vec::new(), Vec::new());
        let color = |i: usize| colors.and_then(|c| c.get(i)).copied();
        let lerp = |a: Point, b: Point, t: f64| Point { x: a.x + (b.x - a.x) * t, y: a.y + (b.y - a.y) * t };
        if points.len() == 1 {
            if let Some(p) = self.view(points[0]) {
                runs.push((vec![p], color(0).into_iter().collect()));
            }
            return runs;
        }
        for i in 1..points.len() {
            let (a, b) = (points[i - 1], points[i]);
            let Some((t0, t1)) = self.clip(a, b, floor) else {
                if !run.0.is_empty() {
                    runs.push(std::mem::take(&mut run));
                }
                continue;
            };
            let (start, end) = (lerp(a, b, t0), lerp(a, b, t1));
            let (Some(vs), Some(ve)) = (self.view(start), self.view(end)) else { continue };
            if t0 > 0.0 && !run.0.is_empty() {
                runs.push(std::mem::take(&mut run));
            }
            let (ca, cb) = (color(i - 1), color(i));
            if run.0.is_empty() {
                run.0.push(vs);
                run.1.extend(ca);
            }
            let before = run.0.len();
            self.subdivide(start, end, vs, ve, tolerance, 0, &mut run.0);
            if let (Some(ca), Some(cb)) = (ca, cb) {
                let added = run.0.len() - before;
                run.1.extend((0..added).map(|k| if 2 * (k + 1) <= added { ca } else { cb }));
            }
            if t1 < 1.0 {
                runs.push(std::mem::take(&mut run));
            }
        }
        if !run.0.is_empty() {
            runs.push(run);
        }
        runs
    }

    /// Push the view-coordinate points after `a` up to and including `b`.
    fn subdivide(self, a: Point, b: Point, va: Point, vb: Point, tolerance: f64, depth: u32, out: &mut Vec<Point>) {
        let m = Point { x: (a.x + b.x) / 2.0, y: (a.y + b.y) / 2.0 };
        if depth < MAX_DEPTH
            && let Some(vm) = self.view(m)
            && (vm.x - (va.x + vb.x) / 2.0).hypot(vm.y - (va.y + vb.y) / 2.0) > tolerance
        {
            self.subdivide(a, m, va, vm, tolerance, depth + 1, out);
            self.subdivide(m, b, vm, vb, tolerance, depth + 1, out);
        } else {
            out.push(vb);
        }
    }

    fn map_output(self, o: &mut GraphOutput, viewport: Viewport, tolerance: f64) {
        let floor = Point { x: 10f64.powf((viewport.x_min - 1.0).max(-MAX_DECADE)), y: 10f64.powf((viewport.y_min - 1.0).max(-MAX_DECADE)) };
        let mut colors = o.vertex_colors.take();
        let paths = |paths: Vec<Vec<Point>>, colors: Option<&mut Vec<Vec<Rgb>>>| {
            let mut out_paths = Vec::new();
            let mut out_colors = Vec::new();
            let old = colors.as_ref().map(|c| (*c).clone()).unwrap_or_default();
            for (i, path) in paths.iter().enumerate() {
                for (p, c) in self.path(path, old.get(i).map(Vec::as_slice), floor, tolerance) {
                    if p.len() > 1 {
                        out_paths.push(p);
                        out_colors.push(c);
                    }
                }
            }
            if let Some(colors) = colors
                && !colors.is_empty()
            {
                *colors = out_colors;
            }
            out_paths
        };
        o.segments = paths(std::mem::take(&mut o.segments), colors.as_mut().map(|c| &mut c.segments));
        o.contours = paths(std::mem::take(&mut o.contours), colors.as_mut().map(|c| &mut c.contours));
        let styled = std::mem::take(&mut o.styled_contours);
        for contour in styled {
            for (points, _) in self.path(&contour.points, None, floor, tolerance) {
                o.styled_contours.push(crate::graphing::types::StyledContour { points, style: contour.style });
            }
        }
        if let Some(c) = colors.as_mut() {
            c.styled_contours.clear();
        }
        for p in &mut o.points {
            *p = self.view_or_off(*p);
        }
        let connected = std::mem::take(&mut o.connected_paths);
        let old_colors = colors.as_ref().map(|c| c.connected_paths.clone()).unwrap_or_default();
        let mut new_colors = Vec::new();
        for (i, path) in connected.into_iter().enumerate() {
            let mut points = path.points.clone();
            if path.closed && points.len() > 2 {
                points.push(points[0]);
            }
            let mut c = old_colors.get(i).cloned().unwrap_or_default();
            if path.closed && !c.is_empty() {
                c.push(c[0]);
            }
            let runs = self.path(&points, (!c.is_empty()).then_some(c.as_slice()), floor, tolerance);
            let whole = runs.len() == 1;
            for (mut run, mut run_colors) in runs {
                // A closed path that survived whole stays closed: drop the repeated start.
                let closed = path.closed && whole && run.len() > 2;
                if closed {
                    run.pop();
                    run_colors.pop();
                }
                o.connected_paths.push(super::ConnectedPath { points: run, closed, ..path.clone() });
                new_colors.push(run_colors);
            }
        }
        if let Some(c) = colors.as_mut()
            && !c.connected_paths.is_empty()
        {
            c.connected_paths = new_colors;
        }
        for polygon in &mut o.polygons {
            let mut ring: Vec<Point> = polygon.vertices.iter().map(|v| Point { x: v.x, y: v.y }).collect();
            if let Some(&first) = ring.first() {
                ring.push(first);
            }
            let longest = self.path(&ring, None, floor, tolerance).into_iter().map(|(p, _)| p).max_by_key(Vec::len).unwrap_or_default();
            polygon.vertices = longest.iter().map(|p| crate::geometry::Vec2 { x: p.x, y: p.y }).collect();
        }
        if let Some(c) = colors.as_mut() {
            c.polygons.clear();
        }
        let triangles = |mesh: &mut Vec<[Point; 3]>| {
            *mesh = mesh
                .iter()
                .filter_map(|t| Some([self.view(t[0])?, self.view(t[1])?, self.view(t[2])?]))
                .collect();
        };
        triangles(&mut o.inequality_mesh);
        triangles(&mut o.polygon_mesh);
        if let Some(c) = colors.as_mut() {
            c.polygon_mesh.clear();
        }
        o.field_segments.retain_mut(|s| match (self.view(s.start), self.view(s.end)) {
            (Some(a), Some(b)) => {
                (s.start, s.end) = (a, b);
                true
            }
            _ => false,
        });
        o.periodic_lines.clear();
        // Data plots stand on y = 0, which a log y axis cannot show; only their x positions move.
        if self.x
            && let Some(plot) = o.data_plot.as_mut()
        {
            let x = |v: &mut f64| *v = Self::coordinate(true, *v).unwrap_or(OFF_AXIS);
            match plot {
                PlotGeometry::Histogram { bars } => bars.iter_mut().for_each(|b| {
                    x(&mut b.lower);
                    x(&mut b.upper);
                }),
                PlotGeometry::DotPlot { stacks, .. } => stacks.iter_mut().for_each(|s| x(&mut s.x)),
                PlotGeometry::BoxPlot { box_plot: b } => {
                    for v in [&mut b.min, &mut b.q1, &mut b.median, &mut b.q3, &mut b.max, &mut b.lower_fence, &mut b.upper_fence] {
                        x(v);
                    }
                    b.outliers.iter_mut().for_each(x);
                }
            }
        }
        o.vertex_colors = colors;
    }
}
