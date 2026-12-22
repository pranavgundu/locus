use super::{
    MAX_POINTS_PER_ROW, PlotBar, PlotBoxGeometry, PlotGeometry, PlotStackGeometry, Viewport,
};
use crate::plots::PlotValue;
use crate::expression::{CompiledExpression, Context, Value, compile};
use crate::geometry::Vec3;
use crate::geometry::{Line, LineExtent};
use crate::interaction::Color;

/// Arrows per side for fields drawn in the 3D cube, where they overlap quickly.
const SPACE_ARROW_GRID: usize = 14;

/// Base mesh cells per side of a z = f(x, y) height field, before adaptive refinement.
pub(super) const HEIGHT_FIELD_GRID: usize = SPACE_ARROW_GRID * 4;

/// Arrows per axis for true 3D fields (n³ arrows).
pub(super) const SPACE_FIELD_GRID: usize = 7;

/// A polyline arrow from `start` along the unit `direction`, with barbs swept back from the tip.
/// The barbs lie in the plane through the arrow and the vertical, so they read from any camera angle.
fn arrow_3d(start: Vec3, direction: Vec3, reach: f64) -> Vec<Vec3> {
    let mut side = Vec3 {
        x: direction.y,
        y: -direction.x,
        z: 0.0,
    };
    let length = side.x.hypot(side.y);
    side = if length > 1e-9 {
        Vec3 {
            x: side.x / length,
            y: side.y / length,
            z: 0.0,
        }
    } else {
        Vec3 {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        }
    };
    let at = |back: f64, wing: f64| Vec3 {
        x: start.x + reach * (direction.x * (1.0 - back) + side.x * wing),
        y: start.y + reach * (direction.y * (1.0 - back) + side.y * wing),
        z: start.z + reach * (direction.z * (1.0 - back) + side.z * wing),
    };
    vec![
        start,
        at(0.0, 0.0),
        at(0.3, 0.15),
        at(0.0, 0.0),
        at(0.3, -0.15),
    ]
}

/// One 3D vector: its shaft and a head of four barbs, two in the plane of `arrow_3d` and two across it, so
/// that it shows from every side. The proportions are those of a vector in the plane.
pub(super) fn vector_3d(start: Vec3, end: Vec3) -> Vec<Vec3> {
    let (x, y, z) = (end.x - start.x, end.y - start.y, end.z - start.z);
    let reach = x.hypot(y).hypot(z);
    if reach == 0.0 || !reach.is_finite() {
        return vec![start, end];
    }
    let direction = Vec3 { x: x / reach, y: y / reach, z: z / reach };
    let flat = direction.x.hypot(direction.y);
    let side = if flat > 1e-9 {
        Vec3 { x: direction.y / flat, y: -direction.x / flat, z: 0.0 }
    } else {
        Vec3 { x: 1.0, y: 0.0, z: 0.0 }
    };
    let across = Vec3 {
        x: direction.y * side.z - direction.z * side.y,
        y: direction.z * side.x - direction.x * side.z,
        z: direction.x * side.y - direction.y * side.x,
    };
    let mut path = vec![start, end];
    for (wing, sign) in [(side, 1.0), (side, -1.0), (across, 1.0), (across, -1.0)] {
        let at = |tip: f64, d: f64, w: f64| tip - 0.15 * reach * (d - 0.5 * sign * w);
        path.push(Vec3 {
            x: at(end.x, direction.x, wing.x),
            y: at(end.y, direction.y, wing.y),
            z: at(end.z, direction.z, wing.z),
        });
        path.push(end);
    }
    path.pop();
    path
}

/// Arrows of a planar field (dx, dy) drawn in space on the floor plane z = 0.
pub(super) fn field_arrows_3d(
    dx: String,
    dy: String,
    viewport: Viewport,
    context: &Context,
) -> Result<Vec<Vec<Vec3>>, String> {
    let field = crate::ode::field(&crate::ode::FieldRequest {
        dx,
        dy: Some(dy),
        viewport,
        density: SPACE_ARROW_GRID,
        context: context.clone(),
    })?;
    Ok(field
        .into_iter()
        .filter_map(|segment| {
            let (ex, ey) = (
                segment.end.x - segment.start.x,
                segment.end.y - segment.start.y,
            );
            let reach = ex.hypot(ey);
            (reach > 0.0).then(|| {
                let start = Vec3 {
                    x: segment.start.x,
                    y: segment.start.y,
                    z: 0.0,
                };
                let direction = Vec3 {
                    x: ex / reach,
                    y: ey / reach,
                    z: 0.0,
                };
                arrow_3d(start, direction, reach)
            })
        })
        .collect())
}

/// Arrows of a true 3D field (dx, dy, dz) on a regular grid filling the cube spanned by the
/// viewport (z shares the x range, as the 3D view is a cube). Length follows magnitude.
pub(super) fn field_arrows_in_space(
    components: [&String; 3],
    viewport: Viewport,
    context: &Context,
) -> Result<Vec<Vec<Vec3>>, String> {
    viewport.validate()?;
    let compiled = [
        compile(components[0])?,
        compile(components[1])?,
        compile(components[2])?,
    ];
    let n = SPACE_FIELD_GRID;
    let (lo, hi) = (viewport.x_min, viewport.x_max);
    let cell = [
        (hi - lo) / n as f64,
        (viewport.y_max - viewport.y_min) / n as f64,
        (hi - lo) / n as f64,
    ];
    let mut context = context.clone();
    let mut vectors = Vec::with_capacity(n * n * n);
    for k in 0..n {
        for j in 0..n {
            for i in 0..n {
                let p = [
                    lo + (i as f64 + 0.5) * cell[0],
                    viewport.y_min + (j as f64 + 0.5) * cell[1],
                    lo + (k as f64 + 0.5) * cell[2],
                ];
                for (name, value) in ["x", "y", "z"].into_iter().zip(p) {
                    context.variables.insert(name.into(), Value::Number(value));
                }
                let mut v = [0.0; 3];
                let mut ok = true;
                for (slot, expression) in v.iter_mut().zip(&compiled) {
                    match expression
                        .evaluate(&context)
                        .ok()
                        .and_then(|value| value.as_number().ok())
                        .filter(|value| value.is_finite())
                    {
                        Some(value) => *slot = value,
                        None => ok = false,
                    }
                }
                if ok && (v[0].hypot(v[1])).hypot(v[2]).is_finite() {
                    vectors.push((p, v));
                }
            }
        }
    }
    let magnitude = |v: &[f64; 3]| v[0].hypot(v[1]).hypot(v[2]);
    let largest = vectors
        .iter()
        .map(|(_, v)| magnitude(v))
        .fold(0.0, f64::max);
    Ok(vectors
        .into_iter()
        .filter_map(|(p, v)| {
            let m = magnitude(&v);
            // Rescale first so huge components cannot overflow the norm.
            if m.is_nan() || m <= 0.0 || largest.is_nan() || largest <= 0.0 {
                return None;
            }
            let reach = 0.8 * cell[0].min(cell[1]).min(cell[2]) * (m / largest).max(0.15);
            let direction = Vec3 {
                x: v[0] / m,
                y: v[1] / m,
                z: v[2] / m,
            };
            Some(arrow_3d(
                Vec3 {
                    x: p[0],
                    y: p[1],
                    z: p[2],
                },
                direction,
                reach,
            ))
        })
        .collect())
}

/// Arrows of a scalar field's gradient, drawn in space: each starts on the surface z = f(x, y) and points
/// along the tangent of steepest ascent, so the slope of the arrow shows how fast f rises.
pub(super) fn gradient_arrows_3d(
    expression: &str,
    dx: String,
    dy: String,
    viewport: Viewport,
    context: &Context,
) -> Result<Vec<Vec<Vec3>>, String> {
    let height = compile(expression)?;
    let mut context = context.clone();
    let field = crate::ode::field(&crate::ode::FieldRequest {
        dx,
        dy: Some(dy),
        viewport,
        density: SPACE_ARROW_GRID,
        context: context.clone(),
    })?;
    let mut arrows = Vec::with_capacity(field.len());
    for segment in field {
        let (ex, ey) = (
            segment.end.x - segment.start.x,
            segment.end.y - segment.start.y,
        );
        let reach = ex.hypot(ey);
        if reach == 0.0 {
            continue;
        }
        context
            .variables
            .insert("x".into(), Value::Number(segment.start.x));
        context
            .variables
            .insert("y".into(), Value::Number(segment.start.y));
        let Some(z) = height
            .evaluate(&context)
            .ok()
            .and_then(|v| v.as_number().ok())
            .filter(|z| z.is_finite())
        else {
            continue;
        };
        // Unit steepest-ascent tangent: horizontally along the gradient, rising by |grad| per unit run.
        let norm = 1.0 / (1.0 + segment.magnitude * segment.magnitude).sqrt();
        let direction = Vec3 {
            x: ex / reach * norm,
            y: ey / reach * norm,
            z: segment.magnitude * norm,
        };
        arrows.push(arrow_3d(
            Vec3 {
                x: segment.start.x,
                y: segment.start.y,
                z,
            },
            direction,
            reach,
        ));
    }
    Ok(arrows)
}

pub(super) fn clipped_line(
    line: Line,
    viewport: Viewport,
    dimensions: u8,
) -> Result<Option<(Vec3, Vec3)>, String> {
    let mut checked = Line::new(line.point, line.direction, dimensions)?;
    checked.extent = line.extent;
    let (mut low, mut high) = match checked.extent {
        LineExtent::Infinite => (f64::NEG_INFINITY, f64::INFINITY),
        LineExtent::Ray => (0.0, f64::INFINITY),
        LineExtent::Segment => (0.0, 1.0),
    };
    for (origin, direction, min, max) in [
        (
            checked.point.x,
            checked.direction.x,
            viewport.x_min,
            viewport.x_max,
        ),
        (
            checked.point.y,
            checked.direction.y,
            viewport.y_min,
            viewport.y_max,
        ),
    ] {
        if direction == 0.0 {
            if origin < min || origin > max {
                return Ok(None);
            }
            continue;
        }
        let mut a = (min - origin) / direction;
        let mut b = (max - origin) / direction;
        if a > b {
            std::mem::swap(&mut a, &mut b);
        }
        low = low.max(a);
        high = high.min(b);
    }
    if low > high {
        return Ok(None);
    }
    if !low.is_finite() || !high.is_finite() {
        let fallback = (viewport.x_max - viewport.x_min)
            .abs()
            .max((viewport.y_max - viewport.y_min).abs())
            .max(1.0);
        if !low.is_finite() {
            low = match checked.extent {
                LineExtent::Ray | LineExtent::Segment => 0.0,
                LineExtent::Infinite => -fallback,
            };
        }
        if !high.is_finite() {
            high = match checked.extent {
                LineExtent::Segment => 1.0,
                _ => fallback,
            };
        }
    }
    let start = checked.point + checked.direction * low;
    let end = checked.point + checked.direction * high;
    if !start.is_finite() || !end.is_finite() {
        return Err("line clipping produced non-finite coordinates".into());
    }
    Ok(Some((start, end)))
}

pub(super) fn convert_plot_geometry(plot: &PlotValue) -> Result<PlotGeometry, String> {
    match plot {
        PlotValue::Histogram(series) => {
            if series.bins.len() > MAX_POINTS_PER_ROW
                || !series.bin_width.is_finite()
                || series.bin_width <= 0.0
            {
                return Err("histogram geometry exceeds limits or has invalid bin width".into());
            }
            let bars = series
                .bins
                .iter()
                .map(|bin| {
                    if !bin.lower.is_finite()
                        || !bin.upper.is_finite()
                        || !bin.density.is_finite()
                        || bin.lower >= bin.upper
                        || bin.density < 0.0
                    {
                        return Err("histogram contains invalid bin geometry".to_string());
                    }
                    Ok(PlotBar {
                        lower: bin.lower,
                        upper: bin.upper,
                        height: bin.density,
                    })
                })
                .collect::<Result<Vec<_>, _>>()?;
            Ok(PlotGeometry::Histogram { bars })
        }
        PlotValue::DotPlot(plot) => {
            if plot.stacks.len() > MAX_POINTS_PER_ROW
                || !plot.bin_width.is_finite()
                || plot.bin_width <= 0.0
                || plot
                    .stacks
                    .iter()
                    .any(|stack| !stack.x.is_finite() || stack.count == 0)
            {
                return Err("dot plot contains invalid stack geometry".into());
            }
            Ok(PlotGeometry::DotPlot {
                stacks: plot
                    .stacks
                    .iter()
                    .map(|stack| PlotStackGeometry {
                        x: stack.x,
                        count: stack.count,
                    })
                    .collect(),
                bin_width: plot.bin_width,
            })
        }
        PlotValue::BoxPlot(plot) => {
            let summary = &plot.summary;
            if plot.displayed_outliers.len() > MAX_POINTS_PER_ROW
                || ![
                    summary.min,
                    summary.q1,
                    summary.median,
                    summary.q3,
                    summary.max,
                    summary.lower_fence,
                    summary.upper_fence,
                    plot.vertical_offset,
                    plot.box_height,
                ]
                .iter()
                .all(|x| x.is_finite())
                || plot.box_height <= 0.0
                || summary.min > summary.q1
                || summary.q1 > summary.median
                || summary.median > summary.q3
                || summary.q3 > summary.max
                || summary.lower_fence > summary.upper_fence
                || plot.displayed_outliers.iter().any(|x| !x.is_finite())
            {
                return Err("box plot contains invalid geometry".into());
            }
            Ok(PlotGeometry::BoxPlot {
                box_plot: PlotBoxGeometry {
                    min: summary.min,
                    q1: summary.q1,
                    median: summary.median,
                    q3: summary.q3,
                    max: summary.max,
                    lower_fence: summary.lower_fence,
                    upper_fence: summary.upper_fence,
                    y: plot.vertical_offset,
                    box_height: plot.box_height,
                    outliers: plot.displayed_outliers.clone(),
                },
            })
        }
    }
}

/// A color expression evaluated at many positions.
pub(crate) struct ColorField {
    expression: CompiledExpression,
    fast: std::cell::OnceCell<Option<FastColor>>,
}

pub(super) struct FastColor {
    inputs: Vec<String>,
    name: String,
    channels: Vec<crate::expression::FastProgram>,
}

impl From<CompiledExpression> for ColorField {
    fn from(expression: CompiledExpression) -> Self {
        Self {
            expression,
            fast: std::cell::OnceCell::new(),
        }
    }
}

impl ColorField {
    pub(super) fn fast_for(&self, vars: &[(&str, f64)], context: &Context) -> Option<&FastColor> {
        let fast = self
            .fast
            .get_or_init(|| {
                let names: Vec<&str> = vars.iter().map(|(name, _)| *name).collect();
                let (name, channels) = self.expression.color_channels(context)?;
                let channels = channels
                    .iter()
                    .map(|channel| {
                        crate::expression::FastProgram::compile(channel, &names, &[], context)
                            .filter(|program| !program.is_bool())
                    })
                    .collect::<Option<Vec<_>>>()?;
                Some(FastColor {
                    inputs: names.iter().map(|name| name.to_string()).collect(),
                    name,
                    channels,
                })
            })
            .as_ref()?;
        (fast.inputs.len() == vars.len()
            && fast.inputs.iter().zip(vars).all(|(a, (b, _))| a == b))
        .then_some(fast)
    }

    /// The color at `vars`, evaluated as `CompiledExpression::evaluate` would
    /// with `vars` bound in `context`.
    pub(crate) fn evaluate(
        &self,
        vars: &[(&str, f64)],
        context: &mut Context,
    ) -> Result<Value, String> {
        if let Some(fast) = self.fast_for(vars, context) {
            let mut inputs = [0.0; 9];
            if vars.len() < inputs.len() {
                for (slot, (_, value)) in inputs.iter_mut().zip(vars) {
                    *slot = *value;
                }
                let mut channels = [0.0; 4];
                let defined = fast
                    .channels
                    .iter()
                    .zip(&mut channels)
                    .all(|(program, channel)| {
                        program
                            .eval(&inputs[..vars.len()])
                            .map(|value| *channel = value)
                            .is_some()
                    });
                if defined {
                    return crate::expression::color_from_channels(
                        &fast.name,
                        &channels[..fast.channels.len()],
                        context,
                    );
                }
            }
        }
        for (name, value) in vars {
            context
                .variables
                .insert((*name).to_string(), Value::Number(*value));
        }
        self.expression.evaluate(context)
    }
}

impl ColorField {
    /// [`ColorField::evaluate`] at many positions at once: lane `l` binds `names[a]` to `columns[a][l]` and
    /// gives exactly what `evaluate` would there.
    pub(crate) fn evaluate_block(
        &self,
        names: &[&str],
        columns: &[&[f64]],
        context: &mut Context,
    ) -> Vec<Result<Value, String>> {
        let n = columns.first().map_or(0, |c| c.len());
        let lane = |l: usize, context: &mut Context| {
            let vars: Vec<(&str, f64)> = names
                .iter()
                .zip(columns)
                .map(|(name, column)| (*name, column[l]))
                .collect();
            self.evaluate(&vars, context)
        };
        // Below a block's worth of lanes the per-block setup costs more than it saves.
        const MIN_LANES: usize = 16;
        let probe: Vec<(&str, f64)> = names.iter().map(|name| (*name, 0.0)).collect();
        let fast = match self.fast_for(&probe, context) {
            Some(fast)
                if n >= MIN_LANES
                    && names.len() < 9
                    && fast.channels.len() <= 4
                    && columns.len() == names.len() =>
            {
                fast
            }
            _ => return (0..n).map(|l| lane(l, context)).collect(),
        };
        let mut values = vec![vec![0.0; n]; fast.channels.len()];
        let mut defined = vec![vec![false; n]; fast.channels.len()];
        for ((program, out), valid) in fast.channels.iter().zip(&mut values).zip(&mut defined) {
            if !program.eval_block(columns, out, valid) {
                return (0..n).map(|l| lane(l, context)).collect();
            }
        }
        (0..n)
            .map(|l| {
                if defined.iter().all(|valid| valid[l]) {
                    let mut channels = [0.0; 4];
                    for (slot, out) in channels.iter_mut().zip(&values) {
                        *slot = out[l];
                    }
                    crate::expression::color_from_channels(
                        &fast.name,
                        &channels[..fast.channels.len()],
                        context,
                    )
                } else {
                    for (name, column) in names.iter().zip(columns) {
                        context
                            .variables
                            .insert((*name).to_string(), Value::Number(column[l]));
                    }
                    self.expression.evaluate(context)
                }
            })
            .collect()
    }
}

pub(super) fn eval_color(
    expr: &ColorField,
    vars: &[(&str, f64)],
    context: &mut Context,
) -> Result<Color, String> {
    match expr.evaluate(vars, context)? {
        Value::Color(color) => Ok(*color),
        _ => Err("surface color expression must return a color".into()),
    }
}
