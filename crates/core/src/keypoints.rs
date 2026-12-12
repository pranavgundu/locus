//! Exact positions for the key points the UI finds on sampled curves.
//!
//! The UI spots intercepts, extrema and intersections on the drawn polyline,
//! which is only as accurate as the sampling: fine at normal zoom, visibly off
//! when zoomed far out. Each candidate is refined here against the function
//! itself, with the graph's own context (definitions, sliders, angle mode):
//! roots and intersections by bisection on a sign change, extrema as roots of
//! the symbolic derivative, falling back to a golden-section search when the
//! derivative is unavailable. Implicit curves use their equation on the axes,
//! and a two-equation solve for intersections and turning points. Unconfirmed
//! candidates return `None`; they must not be presented as exact points.

use crate::expression::{Context, differentiate};
use crate::graphing::{
    GraphExpression, GraphKind, compile_restricted, eval_function_point, eval_restricted,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyKind {
    Root,
    Minimum,
    Maximum,
    Leftmost,
    Rightmost,
    YIntercept,
    Intersection,
    Trace,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KeyPointQuery {
    pub kind: KeyKind,
    pub graph: String,
    /// The second curve of an intersection.
    #[serde(default)]
    pub other: Option<String>,
    pub x: f64,
    #[serde(default)]
    pub y: Option<f64>,
    /// How far the sampled candidate may be from the true point, in x.
    pub window: f64,
    #[serde(default)]
    pub window_y: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RefinedPoint {
    pub x: f64,
    pub y: f64,
}

/// Bisection halves per refinement; 200 reaches adjacent doubles from any finite bracket.
const BISECTIONS: usize = 200;
/// Bracket search widens the window by doubling, at most this many times.
const WIDENINGS: usize = 8;
const MAX_QUERIES: usize = 2_000;

type Eval = Box<dyn FnMut(f64) -> Option<f64>>;

/// `source` as a function of x, evaluated in graph `id`'s own context.
fn evaluator(source: &str, id: &str, context: &Context) -> Option<Eval> {
    let compiled = compile_restricted(source).ok()?;
    let mut local = context.clone();
    local.expression_id = id.to_string();
    Some(Box::new(move |x| {
        eval_function_point(&compiled, x, &mut local)
            .ok()
            .map(|p| p.y)
            .filter(|y| y.is_finite())
    }))
}

fn function_of(graphs: &[GraphExpression], context: &Context, id: &str) -> Option<(String, Eval)> {
    let graph = graphs.iter().find(|g| g.id == id)?;
    let GraphKind::Function { expression } = &graph.kind else {
        return None;
    };
    Some((expression.clone(), evaluator(expression, id, context)?))
}

/// The root of `h` nearest `x`, from a sign change within a few windows of it.
fn bracketed_root(h: &mut Eval, x: f64, window: f64) -> Option<f64> {
    let hx = h(x)?;
    if hx == 0.0 {
        return Some(x);
    }
    let mut w = window;
    for _ in 0..WIDENINGS {
        // The nearer side first, so a window holding two roots still finds the closer one.
        for (a, b) in [(x - w, x), (x, x + w)] {
            let (Some(ha), Some(hb)) = (h(a), h(b)) else {
                continue;
            };
            if ha.signum() == hb.signum() && ha != 0.0 && hb != 0.0 {
                continue;
            }
            return Some(bisect(h, a, ha, b));
        }
        w *= 2.0;
    }
    None
}

fn bisect(h: &mut Eval, mut lo: f64, mut hlo: f64, mut hi: f64) -> f64 {
    if hlo == 0.0 {
        return lo;
    }
    for _ in 0..BISECTIONS {
        let mid = lo + (hi - lo) / 2.0;
        if mid <= lo.min(hi) || mid >= lo.max(hi) {
            break;
        }
        match h(mid) {
            Some(0.0) => return mid,
            Some(hm) if hm.signum() == hlo.signum() => {
                lo = mid;
                hlo = hm;
            }
            Some(_) => hi = mid,
            // An undefined gap inside the bracket: stop at what is known.
            None => break,
        }
    }
    lo + (hi - lo) / 2.0
}

/// A small field value is not enough near a repeated root (the heart has
/// cubic axis roots), and a sign change alone is not enough at a pole.
fn confirmed_root(h: &mut Eval, x: f64) -> bool {
    let Some(value) = h(x) else { return false };
    let step = f64::EPSILON.sqrt() * x.abs().max(1e-12);
    let neighbors: Vec<_> = [h(x - step), h(x + step)].into_iter().flatten().collect();
    if neighbors.is_empty() || neighbors.iter().all(|&v| v == value) {
        return false;
    }
    if value == 0.0 {
        return true;
    }
    let scale = neighbors.iter().map(|v| v.abs()).fold(0.0, f64::max);
    value.abs() <= scale * 1e-6
}

fn scalar_root(h: &mut Eval, x: f64, window: f64) -> Option<f64> {
    if let Some(root) = bracketed_root(h, x, window).filter(|&root| confirmed_root(h, root)) {
        return Some(root);
    }
    // Tangencies have no sign change. Minimize the magnitude, then confirm
    // against the equation instead of accepting every near-axis extremum.
    let mut magnitude = |at: f64| h(at).map(f64::abs);
    let root = golden(&mut magnitude, x, window, false)?;
    confirmed_root(h, root).then_some(root)
}

/// Golden-section search for the extremum of `f` in `[x - w, x + w]`.
fn golden<F: FnMut(f64) -> Option<f64> + ?Sized>(
    f: &mut F,
    x: f64,
    w: f64,
    maximum: bool,
) -> Option<f64> {
    let sign = if maximum { -1.0 } else { 1.0 };
    let r = (5f64.sqrt() - 1.0) / 2.0;
    let (mut a, mut b) = (x - w, x + w);
    let mut c = b - r * (b - a);
    let mut d = a + r * (b - a);
    let (mut fc, mut fd) = (sign * f(c)?, sign * f(d)?);
    for _ in 0..BISECTIONS {
        if (b - a).abs() <= f64::EPSILON * x.abs().max(1.0) {
            break;
        }
        if fc < fd {
            b = d;
            d = c;
            fd = fc;
            c = b - r * (b - a);
            fc = sign * f(c)?;
        } else {
            a = c;
            c = d;
            fc = fd;
            d = a + r * (b - a);
            fd = sign * f(d)?;
        }
    }
    Some((a + b) / 2.0)
}

fn extremum(
    graphs: &[GraphExpression],
    context: &Context,
    q: &KeyPointQuery,
    maximum: bool,
) -> Option<RefinedPoint> {
    let (expression, mut f) = function_of(graphs, context, &q.graph)?;
    let fx = f(q.x)?;
    let better = |y: f64| if maximum { y >= fx } else { y <= fx };
    let step = (q.window * 1e-3).max(f64::EPSILON.sqrt() * q.x.abs().max(1e-12));
    let turning = |f: &mut Eval, x: f64| -> bool {
        let Some(y) = f(x) else { return false; };
        let yl = f(x - step);
        let yr = f(x + step);
        match (yl, yr) {
            (Some(yl), Some(yr)) if maximum => y > yl && y > yr,
            (Some(yl), Some(yr)) => y < yl && y < yr,
            _ => false,
        }
    };
    // The derivative's root is exact, but only when the derivative actually changes sign
    // (a flat/constant region has derivative zero everywhere and is not a turning point).
    let from_derivative = differentiate(&expression, "x", 1, context)
        .ok()
        .and_then(|derivative| evaluator(&derivative, &q.graph, context))
        .and_then(|mut d| {
            let root = bracketed_root(&mut d, q.x, q.window)?;
            let dl = d(root - step)?;
            let dr = d(root + step)?;
            let sign_change = if maximum { dl > 0.0 && dr < 0.0 } else { dl < 0.0 && dr > 0.0 };
            sign_change.then_some(root)
        });
    // A derivative sign change already proves a turning point, even where the function is too
    // flat (e.g. a quartic) for neighbouring values to differ in floating point. Only the
    // function-value search needs the explicit check, since it can land in a flat region.
    let x = from_derivative
        .filter(|&x| f(x).is_some_and(better))
        .or_else(|| {
            golden(&mut f, q.x, q.window, maximum)
                .filter(|&x| f(x).is_some_and(better))
                .filter(|&x| turning(&mut f, x))
        })?;
    Some(RefinedPoint { x, y: f(x)? })
}

type Eval2 = Box<dyn FnMut(f64, f64) -> Option<f64>>;

fn evaluator2(source: &str, id: &str, context: &Context) -> Option<Eval2> {
    let compiled = compile_restricted(source).ok()?;
    let mut local = context.clone();
    local.expression_id = id.to_string();
    Some(Box::new(move |x, y| {
        eval_restricted(&compiled, &[("x", x), ("y", y)], &mut local, false)
            .ok()
            .filter(|v| v.is_finite())
    }))
}

struct Field {
    source: String,
    value: Eval2,
    dx: Eval2,
    dy: Eval2,
}

impl Field {
    fn new(source: &str, id: &str, context: &Context) -> Option<Self> {
        let derivative = |axis| {
            differentiate(source, axis, 1, context)
                .ok()
                .and_then(|s| evaluator2(&s, id, context))
        };
        Some(Self {
            source: source.into(),
            value: evaluator2(source, id, context)?,
            dx: derivative("x")?,
            dy: derivative("y")?,
        })
    }

    fn of(graphs: &[GraphExpression], context: &Context, id: &str) -> Option<Self> {
        let graph = graphs.iter().find(|g| g.id == id)?;
        let source = match &graph.kind {
            GraphKind::Implicit { expression } => expression.clone(),
            GraphKind::Function { expression } => format!("y-({expression})"),
            _ => return None,
        };
        Self::new(&source, id, context)
    }

    fn confirmed(&mut self, p: RefinedPoint) -> bool {
        let Some(value) = (self.value)(p.x, p.y) else {
            return false;
        };
        if value == 0.0 {
            return true;
        }
        let h = f64::EPSILON.sqrt() * p.x.abs().max(p.y.abs()).max(1e-12);
        let scale = [
            (p.x - h, p.y),
            (p.x + h, p.y),
            (p.x, p.y - h),
            (p.x, p.y + h),
        ]
        .into_iter()
        .filter_map(|(x, y)| (self.value)(x, y))
        .map(f64::abs)
        .fold(0.0, f64::max);
        value.abs() <= scale * 1e-6
    }
}

/// Solve two fields in local coordinates. Scaling both equations and both
/// axes prevents the viewport size or a field's units from setting accuracy.
fn solve_pair(
    f: &mut Field,
    g: &mut Field,
    seed: RefinedPoint,
    wx: f64,
    wy: f64,
) -> Option<RefinedPoint> {
    let mut p = seed;
    for _ in 0..160 {
        let (a, b) = ((f.value)(p.x, p.y)?, (g.value)(p.x, p.y)?);
        if a == 0.0 && b == 0.0 {
            break;
        }
        let (fx, fy, gx, gy) = (
            (f.dx)(p.x, p.y)?,
            (f.dy)(p.x, p.y)?,
            (g.dx)(p.x, p.y)?,
            (g.dy)(p.x, p.y)?,
        );
        let fs = a
            .abs()
            .max((fx * wx).abs())
            .max((fy * wy).abs())
            .max(f64::MIN_POSITIVE);
        let gs = b
            .abs()
            .max((gx * wx).abs())
            .max((gy * wy).abs())
            .max(f64::MIN_POSITIVE);
        let (a, b, fx, fy, gx, gy) = (
            a / fs,
            b / gs,
            fx * wx / fs,
            fy * wy / fs,
            gx * wx / gs,
            gy * wy / gs,
        );
        let det = fx * gy - fy * gx;
        if det == 0.0 || !det.is_finite() {
            return None;
        }
        let (mut dx, mut dy) = ((fy * b - gy * a) / det, (gx * a - fx * b) / det);
        let length = dx.abs().max(dy.abs()).max(1.0);
        dx /= length;
        dy /= length;
        let mut accepted = None;
        for _ in 0..16 {
            let next = RefinedPoint {
                x: p.x + dx * wx,
                y: p.y + dy * wy,
            };
            if (next.x - seed.x).abs() <= wx * 8.0
                && (next.y - seed.y).abs() <= wy * 8.0
                && let (Some(fv), Some(gv)) = ((f.value)(next.x, next.y), (g.value)(next.x, next.y))
                && (fv / fs).abs().max((gv / gs).abs()) <= a.abs().max(b.abs())
            {
                accepted = Some(next);
                break;
            }
            dx *= 0.5;
            dy *= 0.5;
        }
        let next = accepted?;
        if next.x == p.x && next.y == p.y {
            break;
        }
        p = next;
    }
    (f.confirmed(p) && g.confirmed(p)).then_some(p)
}

fn implicit_point(
    graphs: &[GraphExpression],
    context: &Context,
    q: &KeyPointQuery,
) -> Option<RefinedPoint> {
    let source = match &graphs.iter().find(|g| g.id == q.graph)?.kind {
        GraphKind::Implicit { expression } => expression.clone(),
        _ => return None,
    };
    let y = q.y.unwrap_or(0.0);
    let wy = q.window_y.unwrap_or(q.window);
    if !y.is_finite() || !wy.is_finite() || wy <= 0.0 {
        return None;
    }
    if matches!(q.kind, KeyKind::Root | KeyKind::YIntercept) {
        let mut f = evaluator2(&source, &q.graph, context)?;
        return if q.kind == KeyKind::Root {
            let mut axis: Eval = Box::new(move |x| f(x, 0.0));
            Some(RefinedPoint {
                x: scalar_root(&mut axis, q.x, q.window)?,
                y: 0.0,
            })
        } else {
            let mut axis: Eval = Box::new(move |y| f(0.0, y));
            Some(RefinedPoint {
                x: 0.0,
                y: scalar_root(&mut axis, y, wy)?,
            })
        };
    }
    let horizontal = matches!(q.kind, KeyKind::Leftmost | KeyKind::Rightmost);
    let maximum = matches!(q.kind, KeyKind::Maximum | KeyKind::Rightmost);
    let mut f = Field::new(&source, &q.graph, context)?;
    let condition =
        differentiate(&f.source, if horizontal { "y" } else { "x" }, 1, context).ok()?;
    let mut g = Field::new(&condition, &q.graph, context)?;
    let p = solve_pair(&mut f, &mut g, RefinedPoint { x: q.x, y }, q.window, wy)?;
    // At singular points F and its derivative may both vanish without there
    // being an extremum (e.g. the heart's x-axis crossings). Confirm the local
    // curve on both sides instead of labelling every singularity a turn.
    let (free, dependent, window, other_window) = if horizontal {
        (p.y, p.x, wy, q.window)
    } else {
        (p.x, p.y, q.window, wy)
    };
    let mut step = (window / 16.0).min(1e-4 * free.abs().max(window).max(1e-12));
    let tolerance = f64::EPSILON * dependent.abs().max(other_window).max(1e-12) * 128.0;
    for _ in 0..6 {
        if free - step == free || free + step == free {
            return None;
        }
        let mut neighbors = Vec::new();
        for at in [free - step, free + step] {
            let mut value = evaluator2(&source, &q.graph, context)?;
            let mut axis: Eval = if horizontal {
                Box::new(move |x| value(x, at))
            } else {
                Box::new(move |y| value(at, y))
            };
            neighbors.push(scalar_root(&mut axis, dependent, other_window)?);
        }
        let difference: Vec<_> = neighbors
            .iter()
            .map(|&v| {
                if maximum {
                    dependent - v
                } else {
                    v - dependent
                }
            })
            .collect();
        if difference.iter().any(|&d| d < -tolerance) {
            return None;
        }
        if difference.iter().any(|&d| d > tolerance) {
            return Some(p);
        }
        step = (step * 4.0).min(window / 4.0);
    }
    None
}

fn refine(
    graphs: &[GraphExpression],
    context: &Context,
    q: &KeyPointQuery,
) -> Option<RefinedPoint> {
    if !(q.x.is_finite() && q.window.is_finite() && q.window > 0.0) {
        return None;
    }
    if q.kind == KeyKind::Trace {
        let seed = RefinedPoint { x: q.x, y: q.y? };
        let wy = q.window_y.unwrap_or(q.window);
        if !seed.y.is_finite() || !wy.is_finite() || wy <= 0.0 {
            return None;
        }
        let mut f = Field::of(graphs, context, &q.graph)?;
        let mut p = seed;
        // Project in screen-scaled coordinates, with domain-aware backtracking.
        for _ in 0..32 {
            if f.confirmed(p) {
                return Some(p);
            }
            let value = (f.value)(p.x, p.y)?;
            let gx = (f.dx)(p.x, p.y)? * q.window;
            let gy = (f.dy)(p.x, p.y)? * wy;
            let scale = gx.abs().max(gy.abs());
            if scale == 0.0 || !scale.is_finite() {
                return None;
            }
            let (gx, gy) = (gx / scale, gy / scale);
            let step = (value / scale) / (gx * gx + gy * gy);
            let mut fraction = 1.0;
            let mut accepted = None;
            for _ in 0..16 {
                let next = RefinedPoint {
                    x: p.x - fraction * step * gx * q.window,
                    y: p.y - fraction * step * gy * wy,
                };
                if ((next.x - seed.x) / q.window).hypot((next.y - seed.y) / wy) <= 1.0
                    && (f.value)(next.x, next.y).is_some_and(|v| v.abs() < value.abs())
                {
                    accepted = Some(next);
                    break;
                }
                fraction *= 0.5;
            }
            p = accepted?;
        }
        return f.confirmed(p).then_some(p);
    }
    let implicit = |id: &str| {
        graphs
            .iter()
            .any(|g| g.id == id && matches!(g.kind, GraphKind::Implicit { .. }))
    };
    if q.kind == KeyKind::Intersection
        && (implicit(&q.graph) || q.other.as_deref().is_some_and(implicit))
    {
        let mut f = Field::of(graphs, context, &q.graph)?;
        let mut g = Field::of(graphs, context, q.other.as_deref()?)?;
        let y = q.y?;
        let wy = q.window_y.unwrap_or(q.window);
        if !y.is_finite() || !wy.is_finite() || wy <= 0.0 {
            return None;
        }
        return solve_pair(&mut f, &mut g, RefinedPoint { x: q.x, y }, q.window, wy);
    }
    if implicit(&q.graph) {
        return implicit_point(graphs, context, q);
    }
    match q.kind {
        KeyKind::YIntercept => {
            let (_, mut f) = function_of(graphs, context, &q.graph)?;
            Some(RefinedPoint { x: 0.0, y: f(0.0)? })
        }
        KeyKind::Root => {
            let (_, mut f) = function_of(graphs, context, &q.graph)?;
            Some(RefinedPoint {
                x: scalar_root(&mut f, q.x, q.window)?,
                y: 0.0,
            })
        }
        KeyKind::Intersection => {
            let (_, mut f) = function_of(graphs, context, &q.graph)?;
            let (_, mut g) = function_of(graphs, context, q.other.as_deref()?)?;
            let mut h: Eval = Box::new(move |x| Some(f(x)? - g(x)?));
            let x = bracketed_root(&mut h, q.x, q.window)?;
            let (_, mut f) = function_of(graphs, context, &q.graph)?;
            Some(RefinedPoint { x, y: f(x)? })
        }
        KeyKind::Minimum => extremum(graphs, context, q, false),
        KeyKind::Maximum => extremum(graphs, context, q, true),
        KeyKind::Leftmost | KeyKind::Rightmost => None,
        KeyKind::Trace => unreachable!(),
    }
}

pub fn refine_key_points(
    prepared: &crate::scene::PreparedScene,
    points: &[KeyPointQuery],
) -> Result<Vec<Option<RefinedPoint>>, String> {
    if points.len() > MAX_QUERIES {
        return Err(format!(
            "at most {MAX_QUERIES} key points can be refined at once"
        ));
    }
    Ok(points
        .iter()
        .map(|q| refine(&prepared.graphs, &prepared.context, q))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::{Document, ExpressionRow};
    use std::f64::consts::PI;

    #[test]
    fn trace_projects_coarse_hover_onto_equation_and_rejects_false_hits() {
        let p = prepared(
            &[
                ("wave", "sin(x)+sin(y)=sin(x)*y"),
                ("circle", "x^2+y^2=1"),
                ("pole", "1/x=0"),
                ("gap", "sqrt(x)=y"),
            ],
            false,
        );
        let query = |graph: &str, x, y, wx, wy| KeyPointQuery {
            kind: KeyKind::Trace,
            graph: graph.into(),
            other: None,
            x,
            y: Some(y),
            window: wx,
            window_y: Some(wy),
        };
        let out = refine_key_points(
            &p,
            &[
                query("wave", -2.3612, 0.3677, 0.13, 0.13),
                query("circle", 0.7, 0.7, 0.2, 0.02),
                query("pole", 0.01, 0.0, 0.1, 0.1),
                query("gap", -0.01, 0.0, 0.1, 0.1),
                query("circle", 0.0, 0.0, 0.1, 0.1),
            ],
        )
        .unwrap();
        let wave = out[0].unwrap();
        assert!((wave.x.sin() + wave.y.sin() - wave.x.sin() * wave.y).abs() < 1e-12);
        assert!(wave.y > 0.4);
        let circle = out[1].unwrap();
        assert!((circle.x * circle.x + circle.y * circle.y - 1.0).abs() < 1e-12);
        assert!((circle.y - 0.7).abs() < (circle.x - 0.7).abs());
        assert!(out[2..].iter().all(Option::is_none));
    }

    fn prepared(sources: &[(&str, &str)], degrees: bool) -> crate::scene::PreparedScene {
        let document = Document {
            expressions: sources
                .iter()
                .map(|(id, source)| ExpressionRow {
                    id: (*id).into(),
                    source: (*source).into(),
                    disabled: false,
                })
                .collect(),
            angle_mode: if degrees {
                crate::expression::AngleMode::Degrees
            } else {
                crate::expression::AngleMode::Radians
            },
            ..Default::default()
        };
        crate::scene::prepare(&document, false).unwrap()
    }
    fn query(kind: KeyKind, graph: &str, x: f64, window: f64) -> KeyPointQuery {
        KeyPointQuery {
            kind,
            graph: graph.into(),
            other: None,
            x,
            window,
            y: None,
            window_y: None,
        }
    }

    #[test]
    fn sampled_candidates_become_exact() {
        let p = prepared(&[("s", "y=sin(x)")], false);
        // Candidates as far off as a coarse, zoomed-out sampling leaves them.
        let out = refine_key_points(
            &p,
            &[
                query(KeyKind::Root, "s", -317.0 * PI + 0.3, 0.8),
                query(KeyKind::Maximum, "s", -317.5 * PI + 0.02, 0.8),
                query(KeyKind::Minimum, "s", PI * 1.5 - 0.1, 0.5),
                query(KeyKind::YIntercept, "s", 0.0, 0.1),
            ],
        )
        .unwrap();
        let root = out[0].unwrap();
        assert!((root.x + 317.0 * PI).abs() < 1e-12 * 1000.0, "{root:?}");
        let max = out[1].unwrap();
        assert!((max.x + 317.5 * PI).abs() < 1e-9, "{max:?}");
        assert!((max.y - 1.0).abs() < 1e-15, "{max:?}");
        let min = out[2].unwrap();
        assert!(
            (min.x - 1.5 * PI).abs() < 1e-12 && (min.y + 1.0).abs() < 1e-15,
            "{min:?}"
        );
        assert_eq!(out[3], Some(RefinedPoint { x: 0.0, y: 0.0 }));
    }

    #[test]
    fn context_and_intersections_are_respected() {
        let p = prepared(&[("a", "a=2"), ("f", "y=x^2-a"), ("g", "y=x")], false);
        let out = refine_key_points(
            &p,
            &[
                query(KeyKind::Root, "f", 1.41, 0.01),
                KeyPointQuery {
                    kind: KeyKind::Intersection,
                    graph: "f".into(),
                    other: Some("g".into()),
                    x: 1.99,
                    window: 0.05,
                    y: None,
                    window_y: None,
                },
                query(KeyKind::Minimum, "f", 0.003, 0.01),
            ],
        )
        .unwrap();
        assert!((out[0].unwrap().x - 2f64.sqrt()).abs() < 1e-15);
        let i = out[1].unwrap();
        assert!(
            (i.x - 2.0).abs() < 1e-15 && (i.y - 2.0).abs() < 1e-14,
            "{i:?}"
        );
        let m = out[2].unwrap();
        assert!(m.x.abs() < 1e-15 && (m.y + 2.0).abs() < 1e-15, "{m:?}");
    }

    #[test]
    fn degrees_and_unrefinable_points() {
        let p = prepared(&[("s", "y=sin(x)"), ("c", "x^2+y^2=1")], true);
        let out = refine_key_points(
            &p,
            &[
                query(KeyKind::Maximum, "s", 90.3, 1.0),
                query(KeyKind::Root, "c", 1.0, 0.1),
            ],
        )
        .unwrap();
        assert!((out[0].unwrap().x - 90.0).abs() < 1e-10);
        assert_eq!(out[1], Some(RefinedPoint { x: 1.0, y: 0.0 }));
    }

    fn at(kind: KeyKind, graph: &str, x: f64, y: f64) -> KeyPointQuery {
        KeyPointQuery {
            kind,
            graph: graph.into(),
            other: None,
            x,
            y: Some(y),
            window: 0.3,
            window_y: Some(0.3),
        }
    }

    #[test]
    fn heart_intercepts_solve_repeated_axis_roots_and_pin_the_other_coordinate() {
        let p = prepared(&[("heart", "(x^2+y^2-1)^3-x^2*y^3=0")], false);
        for (q, expected) in [
            (
                at(KeyKind::Root, "heart", 0.9487, 0.0),
                RefinedPoint { x: 1.0, y: 0.0 },
            ),
            (
                at(KeyKind::Root, "heart", -0.9487, 0.0),
                RefinedPoint { x: -1.0, y: 0.0 },
            ),
            (
                at(KeyKind::YIntercept, "heart", 0.0, 1.25),
                RefinedPoint { x: 0.0, y: 1.0 },
            ),
            (
                at(KeyKind::YIntercept, "heart", 0.0, -0.8),
                RefinedPoint { x: 0.0, y: -1.0 },
            ),
        ] {
            let point = refine_key_points(&p, &[q]).unwrap()[0].unwrap();
            assert!(
                (point.x - expected.x).abs() < 1e-12 && (point.y - expected.y).abs() < 1e-12,
                "{point:?}"
            );
            assert!(point.x == 0.0 || point.y == 0.0);
        }
    }

    #[test]
    fn heart_turns_lie_on_the_equation_and_false_cusp_maxima_are_rejected() {
        let p = prepared(&[("heart", "(x^2+y^2-1)^3-x^2*y^3=0")], false);
        for q in [
            at(KeyKind::Maximum, "heart", 0.5, 1.25),
            at(KeyKind::Maximum, "heart", -0.5, 1.25),
            at(KeyKind::Minimum, "heart", 0.0, -1.1),
            at(KeyKind::Minimum, "heart", 0.0, 1.2),
            at(KeyKind::Leftmost, "heart", -1.1, 0.5),
            at(KeyKind::Rightmost, "heart", 1.1, 0.5),
        ] {
            let point = refine_key_points(&p, std::slice::from_ref(&q)).unwrap()[0]
                .unwrap_or_else(|| panic!("{q:?}"));
            let residual = (point.x * point.x + point.y * point.y - 1.0).powi(3)
                - point.x * point.x * point.y.powi(3);
            assert!(
                residual.abs() < 1e-12,
                "{q:?}: {point:?}, residual {residual}"
            );
            if q.kind == KeyKind::Maximum {
                assert!(point.x.abs() > 0.4 && point.y > 1.2, "{point:?}");
            }
        }
        assert!(
            refine_key_points(&p, &[at(KeyKind::Maximum, "heart", 0.0, 1.25)]).unwrap()[0]
                .is_none()
        );
        assert!(
            refine_key_points(&p, &[at(KeyKind::Rightmost, "heart", 1.0, 0.0)]).unwrap()[0]
                .is_none()
        );
    }

    #[test]
    fn implicit_intersections_and_axis_tangencies_are_confirmed() {
        let p = prepared(
            &[
                ("c", "x^2+y^2=1"),
                ("line", "y=x"),
                ("touch", "(x-1)^2+y^2=0"),
            ],
            false,
        );
        let mut q = at(KeyKind::Intersection, "c", 0.65, 0.75);
        q.other = Some("line".into());
        let point = refine_key_points(&p, &[q]).unwrap()[0].unwrap();
        assert!(
            (point.x - 0.5f64.sqrt()).abs() < 1e-12 && (point.x - point.y).abs() < 1e-12,
            "{point:?}"
        );
        let tangent =
            refine_key_points(&p, &[at(KeyKind::Root, "touch", 0.96, 0.0)]).unwrap()[0].unwrap();
        assert!(
            (tangent.x - 1.0).abs() < 1e-12 && tangent.y == 0.0,
            "{tangent:?}"
        );
        let p = prepared(&[("pole", "y=1/(x-1)"), ("gap", "y=(x-1)^2+0.01")], false);
        assert!(
            refine_key_points(
                &p,
                &[
                    at(KeyKind::Root, "pole", 0.96, 0.0),
                    at(KeyKind::Root, "gap", 0.96, 0.0)
                ]
            )
            .unwrap()
            .iter()
            .all(Option::is_none)
        );
    }
}
