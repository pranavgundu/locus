//! Validate shared budgets before dispatching to a graph-family sampler.
mod calculus;
mod distributions;
mod functions;
mod geometry;
mod implicit;
pub(super) mod axes;
mod parametric;
mod surfaces;

use super::{
    BoundaryStyle, ConnectedPath, ConnectedPath3d, GraphExpression, GraphKind, GraphOutput,
    HEIGHT_FIELD_GRID, ImplicitShader, InequalityRelation, LineStyle, MAX_CONTOUR_CELLS,
    MAX_EXPRESSIONS, MAX_POINTS_PER_ROW, MAX_TOTAL_EVALUATIONS, MAX_TOTAL_POINTS, PeriodicLines,
    Point, SPACE_FIELD_GRID, SamplingOptions, SamplingQuality, StyledContour, SurfaceTriangle3d,
    Viewport, accumulation_graph_spec, adaptive_function_points, RefineScratch, angle_from_cartesian,
    boolean_contours, checked_options, classify_source, clipped_inequality_mesh, clipped_line,
    compile_restricted, contour, convert_plot_geometry, empty_output, eval_boolean_restricted,
    eval_color, eval_compiled, eval_function_point, eval_function_point_with, eval_restricted, expression_shader_for,
    inequality_shader_for, polar_shader_for, region_shader_for,
    field_arrows_3d, field_arrows_in_space, flush_segment, function_domain_edge,
    function_evaluation_limit, generalized_points, gradient_arrows_3d, height_surface,
    implicit_surface, merge_output, parameter_may_enter, parameter_programs, polar_contour,
    polar_point, polar_programs, push_curve_point, recover_function_interval,
    region_boundary_constraints, replace_identifier, restricted_value, restricted_value_with,
    sample_parameter_curve_bounded, sample_x_values, sphere_mesh, stitch, valid_interval,
    validate_graph_symbols,
};
use crate::plots::PlotValue;
use crate::expression::{AngleMode, Context, FastProgram, Value, compile, evaluate};
use crate::geometry::Polygon;
use crate::geometry::Vec2;
use crate::geometry::Vec3;

/// Sample notebook graph syntax with viewport-aware continuous domains.
pub fn sample_source(
    id: &str,
    source: &str,
    viewport: Viewport,
    options: SamplingOptions,
    context: &Context,
) -> Result<Vec<GraphOutput>, String> {
    let normalized = crate::expression::normalize_symbols(source);
    let source = normalized.as_str();
    let graph = if crate::generalize::has_bindings(source) {
        match crate::generalize::evaluate(source, context, viewport)? {
            crate::generalize::GeneralizedOutput::Graphs(graphs) => GraphExpression {
                id: id.into(),
                visible: true,
                kind: GraphKind::Group {
                    items: graphs.into_iter().map(|graph| graph.kind).collect(),
                },
            },
            // A list comprehension already produced its points: draw them. Re-reading
            // the source as an equation would split `a=[1...3]` at its `=`.
            crate::generalize::GeneralizedOutput::Value(value) => {
                match generalized_points(&value) {
                    Some(kind) => GraphExpression {
                        id: id.into(),
                        visible: true,
                        kind,
                    },
                    None => classify_source(id, source, context)?,
                }
            }
        }
    } else {
        classify_source(id, source, context)?
    };
    sample_graphs_with_context(&[graph], viewport, options, context)
}

pub fn sample_graphs(
    expressions: &[GraphExpression],
    viewport: Viewport,
    options: SamplingOptions,
) -> Result<Vec<GraphOutput>, String> {
    sample_graphs_with_context(expressions, viewport, options, &Context::default())
}

pub fn sample_graphs_with_context(
    expressions: &[GraphExpression],
    viewport: Viewport,
    options: SamplingOptions,
    context: &Context,
) -> Result<Vec<GraphOutput>, String> {
    viewport.validate()?;
    if options.log_x || options.log_y {
        return axes::sample_log_axes(expressions, viewport, options, context);
    }
    if expressions
        .iter()
        .any(|g| matches!(g.kind, GraphKind::Group { .. }))
    {
        return expressions
            .iter()
            .map(|g| {
                let GraphKind::Group { items } = &g.kind else {
                    return sample_graphs_with_context(
                        std::slice::from_ref(g),
                        viewport,
                        options,
                        context,
                    )
                    .map(|mut outputs| outputs.remove(0));
                };
                let parts: Vec<GraphExpression> = items
                    .iter()
                    .map(|kind| GraphExpression {
                        id: g.id.clone(),
                        kind: kind.clone(),
                        visible: g.visible,
                    })
                    .collect();
                // A grouped output has one shader slot; preserve all members
                // as geometry instead of silently retaining only its first field.
                let group_options = SamplingOptions {
                    prefer_implicit_shader: false,
                    ..options
                };
                let outputs = parts
                    .chunks(MAX_EXPRESSIONS)
                    .map(|chunk| {
                        sample_graphs_with_context(chunk, viewport, group_options, context)
                    })
                    .collect::<Result<Vec<_>, _>>()?
                    .into_iter()
                    .flatten();
                let mut merged = empty_output(&g.id);
                for output in outputs {
                    let start = super::types::ItemStart::of(&merged);
                    merge_output(&mut merged, output);
                    merged.items.push(start);
                }
                Ok(merged)
            })
            .collect();
    }
    let o = checked_options(options)?;
    if expressions.len() > MAX_EXPRESSIONS {
        return Err(format!(
            "at most {MAX_EXPRESSIONS} expressions may be sampled at once"
        ));
    }
    for graph in expressions.iter().filter(|graph| graph.visible) {
        validate_graph_symbols(graph, context)?;
    }
    // Whether an implicit curve is drawn by a shader decides its share of the work,
    // and the sampler needs the same shader: build it once for both.
    let (shaders, declines): (Vec<Option<Option<ImplicitShader>>>, Vec<Option<String>>) = expressions
        .iter()
        .map(|graph| {
            if !(graph.visible
                && o.prefer_implicit_shader
                && !o.cpu_implicit_ids.contains(&graph.id))
            {
                return (None, None);
            }
            let result: Option<Result<ImplicitShader, String>> = match &graph.kind {
                GraphKind::Implicit { expression } => compile_restricted(expression)
                    .ok()
                    .map(|e| expression_shader_for(&e, viewport, context)),
                GraphKind::Inequality {
                    expression,
                    relation,
                } => compile_restricted(expression)
                    .ok()
                    .map(|e| inequality_shader_for(&e, *relation, viewport, context, o.hidden_line_ids.contains(&graph.id))),
                GraphKind::Region {
                    predicate,
                    boundary_style: BoundaryStyle::Solid,
                } => compile_restricted(predicate)
                    .ok()
                    .map(|e| region_shader_for(&e, predicate, viewport, context)),
                GraphKind::PolarImplicit {
                    expression,
                    parameter,
                } => compile_restricted(expression)
                    .ok()
                    .map(|e| polar_shader_for(&e, parameter, viewport, context)),
                // Not routed to the GPU at all, but worth saying why.
                GraphKind::Region { .. } => {
                    return (None, Some("it has a dashed boundary, which the GPU cannot draw".into()));
                }
                _ => return (None, None),
            };
            match result {
                Some(Ok(shader)) => (Some(Some(shader)), None),
                Some(Err(why)) => (Some(None), Some(why)),
                None => (Some(None), None),
            }
        })
        .unzip();
    let per_graph_work =
        expressions
            .iter()
            .zip(&shaders)
            .try_fold(0usize, |work, (graph, shader)| {
                let next = match &graph.kind {
                    GraphKind::Group { .. } => 0,
                    GraphKind::Distribution { .. } => MAX_POINTS_PER_ROW,
                    GraphKind::SlopeField { .. }
                    | GraphKind::Gradient { .. }
                    | GraphKind::VectorField { .. } => 2usize
                        .saturating_mul(o.contour_resolution.saturating_mul(o.contour_resolution)),
                    GraphKind::VectorField3d { .. } => 3 * SPACE_FIELD_GRID.pow(3),
                    GraphKind::IntegralFamily { .. } => 5usize
                        .saturating_mul(o.samples)
                        .saturating_add(2usize.saturating_mul(
                            o.contour_resolution.saturating_mul(o.contour_resolution),
                        )),
                    GraphKind::Function { expression } => {
                        if accumulation_graph_spec(expression, context)?.is_some() {
                            200_000
                        } else {
                            function_evaluation_limit(o.samples)
                        }
                    }
                    GraphKind::Polar { .. } | GraphKind::PolarDynamic { .. } => {
                        function_evaluation_limit(o.samples).saturating_add(2)
                    }
                    GraphKind::Parametric { .. } | GraphKind::ParametricDynamic { .. } => 2usize
                        .saturating_mul(function_evaluation_limit(o.samples))
                        .saturating_add(2),
                    GraphKind::ParametricCurve3d { .. } => 3usize.saturating_mul(o.samples),
                    GraphKind::ParametricSurface3d {
                        color_expression, ..
                    } => (3 + usize::from(color_expression.is_some())).saturating_mul(
                        (o.contour_resolution + 1).saturating_mul(o.contour_resolution + 1),
                    ),
                    GraphKind::HeightSurface3d { .. } => {
                        5usize.saturating_mul((HEIGHT_FIELD_GRID + 1).pow(2))
                    }
                    GraphKind::Inequality3d { .. } => {
                        let n = o.implicit_surface_resolution;
                        let faces = 6usize.saturating_mul((o.contour_resolution + 1).pow(2));
                        (n + 1)
                            .saturating_mul(n + 1)
                            .saturating_mul(n + 1)
                            .saturating_add(faces)
                    }
                    GraphKind::ImplicitSurface3d {
                        color_expression, ..
                    } => {
                        let n = o.implicit_surface_resolution;
                        let vertices = (n + 1).saturating_mul(n + 1).saturating_mul(n + 1);
                        vertices.saturating_add(if color_expression.is_some() {
                            36usize.saturating_mul(n.saturating_mul(n).saturating_mul(n))
                        } else {
                            0
                        })
                    }
                    GraphKind::Circle { .. } | GraphKind::Arc { .. } => o.samples + 1,
                    GraphKind::Line2d { .. } | GraphKind::Line3d { .. } => 2,
                    GraphKind::Sphere3d {
                        color_expression, ..
                    } => (2 + 3 * usize::from(color_expression.is_some()))
                        .saturating_mul((o.implicit_surface_resolution + 1).pow(2)),
                    GraphKind::Triangle3d {
                        color_expression, ..
                    } => 3 * usize::from(color_expression.is_some()),
                    GraphKind::Implicit { .. } => {
                        if shader.as_ref().is_some_and(Option::is_some) {
                            0
                        } else {
                            4usize
                                .saturating_mul(
                                    o.contour_resolution.saturating_mul(o.contour_resolution),
                                )
                                .min(MAX_CONTOUR_CELLS)
                        }
                    }
                    GraphKind::PolarImplicit { .. }
                    | GraphKind::Inequality { .. }
                    | GraphKind::Region { .. }
                        if shader.as_ref().is_some_and(Option::is_some) =>
                    {
                        0
                    }
                    GraphKind::PolarImplicit { .. } => 4usize
                        .saturating_mul(o.contour_resolution.saturating_mul(o.contour_resolution))
                        .min(MAX_CONTOUR_CELLS),
                    GraphKind::Inequality { .. } | GraphKind::PolarInequality { .. } => 5usize
                        .saturating_mul(o.contour_resolution.saturating_mul(o.contour_resolution))
                        .min(MAX_TOTAL_EVALUATIONS),
                    GraphKind::Region { predicate, .. } => {
                        let cell_work = 5usize.saturating_mul(
                            o.contour_resolution.saturating_mul(o.contour_resolution),
                        );
                        let boundary_work = 4usize
                            .saturating_mul(
                                o.contour_resolution.saturating_mul(o.contour_resolution),
                            )
                            .saturating_mul(region_boundary_constraints(predicate).len());
                        cell_work
                            .saturating_add(boundary_work)
                            .min(MAX_TOTAL_EVALUATIONS)
                    }
                    GraphKind::DataPlot { plot } => match plot {
                        PlotValue::Histogram(series) => series.bins.len(),
                        PlotValue::DotPlot(plot) => plot.stacks.len(),
                        PlotValue::BoxPlot(plot) => plot.displayed_outliers.len().saturating_add(1),
                    },
                    GraphKind::Points { .. }
                    | GraphKind::Points3d { .. }
                    | GraphKind::ConnectedPoints3d { .. }
                    | GraphKind::Segment3d { .. }
                    | GraphKind::ConnectedPointList { .. } => 0,
                    GraphKind::ConnectedPoints { .. } | GraphKind::Polygon { .. } => 0,
                };
                work.checked_add(if graph.visible { next } else { 0 })
                    .ok_or_else(|| "sampling work exceeds limit".to_string())
            })?;
    let point_count = expressions.iter().try_fold(0usize, |count, graph| {
        let len = match &graph.kind {
            GraphKind::Points { points } | GraphKind::ConnectedPoints { points, .. } => {
                points.len()
            }
            GraphKind::ConnectedPointList { points, .. } => points.len(),
            GraphKind::Polygon { vertices } => vertices.len(),
            GraphKind::DataPlot { plot } => match plot {
                PlotValue::Histogram(series) => series.bins.len(),
                PlotValue::DotPlot(plot) => plot.stacks.len(),
                PlotValue::BoxPlot(plot) => plot.displayed_outliers.len().saturating_add(1),
            },
            GraphKind::Points3d { points } => points.len(),
            GraphKind::ConnectedPoints3d { points, .. } => points.len(),
            GraphKind::Segment3d { .. }
            | GraphKind::Circle { .. }
            | GraphKind::Line2d { .. }
            | GraphKind::Line3d { .. }
            | GraphKind::Arc { .. } => 0,
            GraphKind::Sphere3d { .. } | GraphKind::Triangle3d { .. } => 0,
            _ => 0,
        };
        if len > MAX_POINTS_PER_ROW {
            return Err(format!("graph row exceeds {MAX_POINTS_PER_ROW} points"));
        }
        count
            .checked_add(if graph.visible { len } else { 0 })
            .ok_or_else(|| "point count exceeds limit".to_string())
    })?;
    if point_count > MAX_TOTAL_POINTS {
        return Err(format!("graph request exceeds {MAX_TOTAL_POINTS} points"));
    }
    if per_graph_work > MAX_TOTAL_EVALUATIONS {
        return Err(format!(
            "sampling request exceeds {MAX_TOTAL_EVALUATIONS} expression evaluations"
        ));
    }
    let build = |(g, shader): (&GraphExpression, &Option<Option<ImplicitShader>>)| {
        if !g.visible {
            return Ok(empty_output(&g.id));
        }
        let mut graph_context = context.clone();
        graph_context.expression_id = g.id.clone();
        // Samples differ only in the plot variables; calls that do not read them
        // are evaluated once for the whole graph.
        graph_context.share_call_results();
        match &g.kind {
            GraphKind::Group { .. } => {
                Err("grouped geometry must be expanded before sampling".into())
            }
            GraphKind::Distribution { .. } | GraphKind::DataPlot { .. } => {
                distributions::sample(g, viewport, o, graph_context)
            }
            GraphKind::SlopeField { .. }
            | GraphKind::Gradient { .. }
            | GraphKind::VectorField { .. }
            | GraphKind::VectorField3d { .. }
            | GraphKind::IntegralFamily { .. } => calculus::sample(g, viewport, o, graph_context),
            GraphKind::Function { .. } => functions::sample(g, viewport, o, graph_context),
            GraphKind::Parametric { .. }
            | GraphKind::ParametricDynamic { .. }
            | GraphKind::Polar { .. }
            | GraphKind::PolarDynamic { .. }
            | GraphKind::ParametricCurve3d { .. } => {
                parametric::sample(g, viewport, o, graph_context, context)
            }
            GraphKind::PolarImplicit { .. }
            | GraphKind::Implicit { .. }
            | GraphKind::Inequality { .. }
            | GraphKind::PolarInequality { .. }
            | GraphKind::Region { .. } => {
                implicit::sample(g, viewport, o, graph_context, context, shader.as_ref())
            }
            GraphKind::Points { .. }
            | GraphKind::Points3d { .. }
            | GraphKind::ConnectedPoints3d { .. }
            | GraphKind::ConnectedPoints { .. }
            | GraphKind::ConnectedPointList { .. }
            | GraphKind::Polygon { .. }
            | GraphKind::Circle { .. }
            | GraphKind::Arc { .. }
            | GraphKind::Line2d { .. }
            | GraphKind::Line3d { .. }
            | GraphKind::Segment3d { .. } => geometry::sample(g, viewport, o),
            GraphKind::HeightSurface3d { .. }
            | GraphKind::ImplicitSurface3d { .. }
            | GraphKind::Inequality3d { .. }
            | GraphKind::Sphere3d { .. }
            | GraphKind::Triangle3d { .. }
            | GraphKind::ParametricSurface3d { .. } => {
                surfaces::sample(g, viewport, o, graph_context, context)
            }
        }
    };
    #[cfg(not(target_arch = "wasm32"))]
    let sampled: Result<Vec<GraphOutput>, String> = if expressions.len() > 1 {
        use rayon::prelude::*;
        expressions.par_iter().zip(&shaders).map(build).collect()
    } else {
        expressions.iter().zip(&shaders).map(build).collect()
    };
    #[cfg(target_arch = "wasm32")]
    let sampled: Result<Vec<GraphOutput>, String> = expressions.iter().zip(&shaders).map(build).collect();
    // A graph the GPU was offered and declined says why, for the row to show.
    sampled.map(|mut outputs| {
        for (output, why) in outputs.iter_mut().zip(declines) {
            if output.implicit_shader.is_none() {
                output.shader_note = why;
            }
        }
        outputs
    })
}
