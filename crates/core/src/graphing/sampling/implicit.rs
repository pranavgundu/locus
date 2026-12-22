use super::{
    BoundaryStyle, Context, FastProgram, GraphExpression, GraphKind, GraphOutput, ImplicitShader,
    InequalityRelation, PeriodicLines, Point, SamplingOptions, SamplingQuality, StyledContour,
    Viewport, angle_from_cartesian, boolean_contours, clipped_inequality_mesh, compile_restricted,
    contour, empty_output, eval_boolean_restricted, eval_restricted, expression_shader_for,
    polar_contour, region_boundary_constraints, restricted_value, sample_parameter_curve_bounded,
    stitch,
};
use crate::graphing::implicit::polar_cell_bound;
use crate::graphing::meshes::{clipped_inequality_mesh_bounded, clipped_inequality_mesh_pruned, fast_cell_bound};

pub(super) fn sample(
    g: &GraphExpression,
    viewport: Viewport,
    o: SamplingOptions,
    mut graph_context: Context,
    context: &Context,
    shader: Option<&Option<ImplicitShader>>,
) -> Result<GraphOutput, String> {
    let mut out = empty_output(&g.id);
    match &g.kind {
        GraphKind::PolarImplicit {
            expression,
            parameter,
        } => {
            let compiled = compile_restricted(expression)?;
            // Drawn by the GPU: a coarse contour keeps picking and a preview.
            let shaded = shader.and_then(|known| known.clone());
            let resolution = if shaded.is_some() { 8 } else { o.contour_resolution };
            if let Some(shader) = shaded {
                out.implicit_shader = Some(shader);
                out.quality = SamplingQuality::Partial;
            }
            out.contours = stitch(
                polar_contour(
                    &compiled,
                    parameter,
                    viewport,
                    resolution,
                    context,
                    &mut graph_context,
                )?
                .into_iter()
                .filter_map(|line| <[Point; 2]>::try_from(line).ok())
                .collect(),
                (viewport.x_max - viewport.x_min) / resolution as f64 * 1e-6,
            );
        }
        GraphKind::Implicit { expression } => {
            let compiled = compile_restricted(expression)?;
            if let Some((x, y)) = compiled.expression.isolated_zero_2d(&graph_context) {
                if (viewport.x_min..=viewport.x_max).contains(&x)
                    && (viewport.y_min..=viewport.y_max).contains(&y)
                    && eval_restricted(&compiled, &[("x", x), ("y", y)], &mut graph_context, false)
                        .is_ok()
                {
                    out.points.push(Point { x, y });
                }
                return Ok(out);
            }
            // The shader built for the work estimate describes this very expression,
            // unless it is rewritten below.
            let mut shader = shader;
            let compiled = match compiled.expression.zero_set_residual(&graph_context) {
                Some(residual) => {
                    shader = None;
                    compiled.with_expression(residual)
                }
                None => compiled,
            };
            // A polynomial with a common monomial is a union of simpler curves
            // whose roots a single sign test can miss; sample each on its own.
            let parts: Vec<_> = match compiled.expression.zero_set_factors(["x", "y"]) {
                Some(factors) => factors
                    .into_iter()
                    .map(|factor| compiled.with_expression(factor))
                    .collect(),
                None => vec![compiled],
            };
            let split = parts.len() > 1;
            if split {
                shader = None;
            }
            for compiled in parts {
                let program =
                    FastProgram::compile(&compiled.expression, &["x", "y"], &[], &graph_context);
                let periodic = compiled
                    .restrictions
                    .is_empty()
                    .then(|| {
                        let program = program.as_ref()?;
                        for (axis, name) in [(0, "x"), (1, "y")] {
                            if let Some(families) = program.periodic_zeros(axis) {
                                return Some(
                                    families
                                        .into_iter()
                                        .map(|(offset, spacing)| PeriodicLines {
                                            axis: name.into(),
                                            offset,
                                            spacing,
                                        })
                                        .collect::<Vec<_>>(),
                                );
                            }
                        }
                        None
                    })
                    .flatten();
                let solved = program
                    .as_ref()
                    .and_then(|program| program.solve_affine_input(1));
                if let Some(lines) = periodic {
                    out.periodic_lines.extend(lines);
                } else if let Some(solved) = solved {
                    let restrictions = compiled
                        .restrictions
                        .iter()
                        .map(|group| {
                            group
                                .iter()
                                .map(|condition| {
                                    FastProgram::compile(
                                        condition,
                                        &["x", "y"],
                                        &[],
                                        &graph_context,
                                    )
                                })
                                .collect::<Option<Vec<_>>>()
                        })
                        .collect::<Option<Vec<_>>>();
                    let (paths, partial) = sample_parameter_curve_bounded(
                        viewport.x_min,
                        viewport.x_max,
                        o,
                        viewport,
                        solved.has_jumps(),
                        |x| {
                            let y = solved.eval(&[x, 0.0])?;
                            restricted_value(
                                &compiled,
                                &[("x", x), ("y", y)],
                                &mut graph_context,
                                false,
                            )?;
                            Some(Point { x, y })
                        },
                        |a, b| {
                            solved
                                .bound(&[(a.min(b), a.max(b)), (0.0, 0.0)])
                                .is_some_and(|range| {
                                    let input = [(a.min(b), a.max(b)), (range.lo, range.hi)];
                                    !range.is_empty()
                                        && range.hi >= viewport.y_min
                                        && range.lo <= viewport.y_max
                                        && !restrictions.as_ref().is_some_and(|groups| {
                                            groups.iter().any(|group| {
                                                group.iter().all(|condition| {
                                                    condition
                                                        .bound(&input)
                                                        .is_some_and(|b| b.is_empty() || b.hi < 0.5)
                                                })
                                            })
                                        })
                                })
                        },
                    );
                    out.contours.extend(paths);
                    if partial {
                        out.quality = SamplingQuality::Partial;
                    }
                } else if o.prefer_implicit_shader
                    && !o.cpu_implicit_ids.contains(&g.id)
                    && !split
                    && let Some(shader) = match shader {
                        Some(known) => known.clone(),
                        None => expression_shader_for(&compiled, viewport, &graph_context).ok(),
                    }
                {
                    // A bounded coarse contour retains picking and a preview while
                    // the driver compiles. It never triggers progressive refinement.
                    let (preview, _) = contour(&compiled, viewport, 8, &mut graph_context)?;
                    out.contours.extend(preview);
                    if let Some(program) = &program {
                        out.shader_tiles = zero_set_tiles(program, viewport);
                    }
                    out.implicit_shader = Some(shader);
                    out.quality = SamplingQuality::Partial;
                } else {
                    let (contours, limited) = contour(
                        &compiled,
                        viewport,
                        o.contour_resolution,
                        &mut graph_context,
                    )?;
                    out.contours.extend(contours);
                    if limited {
                        out.quality = SamplingQuality::Partial;
                    }
                }
            }
        }
        GraphKind::Inequality {
            expression,
            relation,
        } => {
            out.boundary_style = Some(match relation {
                InequalityRelation::Less | InequalityRelation::Greater => BoundaryStyle::Dashed,
                InequalityRelation::LessOrEqual | InequalityRelation::GreaterOrEqual => {
                    BoundaryStyle::Solid
                }
            });
            let compiled = compile_restricted(expression)?;
            if let Some(Some(shader)) = shader {
                // The shader shades the fill and strokes the boundary; a coarse
                // contour keeps picking and a preview.
                let (preview, _) = contour(&compiled, viewport, 8, &mut graph_context)?;
                out.contours = preview;
                out.implicit_shader = Some(shader.clone());
                out.quality = SamplingQuality::Partial;
                return Ok(out);
            }
            let n = o.contour_resolution;
            let program = compiled
                .fast_for(&[("x", 0.0), ("y", 0.0)], false, &graph_context)
                .map(|fast| fast.expression.clone());
            // The proof of a fully-inside block covers the expression only, so a
            // restricted field (whose region the bound cannot see) never uses it.
            let unrestricted = compiled.restrictions.is_empty();
            out.inequality_mesh = clipped_inequality_mesh_pruned(
                viewport,
                n,
                *relation,
                |x, y| restricted_value(&compiled, &[("x", x), ("y", y)], &mut graph_context, false),
                None::<FastProgram>,
                fast_cell_bound(program.as_ref(), unrestricted),
            );
            let (contours, limited) = contour(&compiled, viewport, n, &mut graph_context)?;
            out.contours = contours;
            if limited {
                out.quality = SamplingQuality::Partial;
            }
        }
        GraphKind::PolarInequality {
            expression,
            parameter,
            relation,
        } => {
            out.boundary_style = Some(match relation {
                InequalityRelation::Less | InequalityRelation::Greater => BoundaryStyle::Dashed,
                InequalityRelation::LessOrEqual | InequalityRelation::GreaterOrEqual => {
                    BoundaryStyle::Solid
                }
            });
            let compiled = compile_restricted(expression)?;
            let n = o.contour_resolution;
            let probe = [
                ("x", 0.0),
                ("y", 0.0),
                ("r", 0.0),
                ("theta", 0.0),
                (parameter.as_str(), 0.0),
            ];
            let program = compiled
                .fast_for(&probe, false, &graph_context)
                .map(|fast| fast.expression.clone());
            out.inequality_mesh = clipped_inequality_mesh_bounded(
                viewport,
                n,
                *relation,
                |x, y| {
                    let r = x.hypot(y);
                    let theta = angle_from_cartesian(x, y, context);
                    let values = [
                        ("x", x),
                        ("y", y),
                        ("r", r),
                        ("theta", theta),
                        (parameter.as_str(), theta),
                    ];
                    restricted_value(&compiled, &values, &mut graph_context, false)
                },
                |x, y| polar_cell_bound(program.as_ref()?, x, y, context),
            );
            let lines = polar_contour(
                &compiled,
                parameter,
                viewport,
                n,
                context,
                &mut graph_context,
            )?;
            // A dashed boundary restarts its pattern on every path, so its cell segments are joined.
            out.contours = if out.boundary_style == Some(BoundaryStyle::Dashed) {
                stitch(
                    lines
                        .into_iter()
                        .filter_map(|line| <[Point; 2]>::try_from(line).ok())
                        .collect(),
                    (viewport.x_max - viewport.x_min) / n as f64 * 1e-6,
                )
            } else {
                lines
            };
        }
        GraphKind::Region {
            predicate,
            boundary_style,
        } => {
            out.boundary_style = Some(*boundary_style);
            let compiled = compile_restricted(predicate)?;
            if let Some(Some(shader)) = shader {
                out.contours = boolean_contours(&compiled, viewport, 8, &mut graph_context);
                out.implicit_shader = Some(shader.clone());
                out.quality = SamplingQuality::Partial;
                return Ok(out);
            }
            let n = o.contour_resolution;
            out.inequality_mesh =
                clipped_inequality_mesh(viewport, n, InequalityRelation::Less, |x, y| {
                    eval_boolean_restricted(&compiled, &[("x", x), ("y", y)], &mut graph_context)
                        .ok()
                        .map(|inside| if inside { -1.0 } else { 1.0 })
                });
            out.contours = boolean_contours(&compiled, viewport, n, &mut graph_context);
            let contour_epsilon = (viewport.x_max - viewport.x_min)
                .abs()
                .max((viewport.y_max - viewport.y_min).abs())
                .max(1.0)
                * 1.0e-10;
            for (boundary, style) in region_boundary_constraints(predicate) {
                let boundary =
                    compile_restricted(&format!("({boundary})-({contour_epsilon:.17e})"))?;
                let (contours, limited) = contour(&boundary, viewport, n, &mut graph_context)?;
                if limited {
                    out.quality = SamplingQuality::Partial;
                }
                out.styled_contours.extend(
                    contours
                        .into_iter()
                        .filter(|points| points.len() > 1)
                        .map(|points| StyledContour { points, style }),
                );
            }
        }
        _ => return Err("graph routed to the wrong sampling family".into()),
    }
    Ok(out)
}

/// Finest subdivision of the view, per axis, that `zero_set_tiles` resolves (2^5 = 32).
const TILE_DEPTH: u32 = 5;
/// Most rectangles reported; beyond it the answer is their bounding box.
const MAX_TILES: usize = 48;

/// The parts of `viewport` where the zero set of `program` (inputs x, y) can be drawn, as merged
/// rectangles, or empty when the whole view must be drawn. A cell is dropped only when the interval
/// enclosure of the field excludes zero over it and over its eight neighbours, so a stroke that
/// reaches across a cell edge is kept.
fn zero_set_tiles(program: &FastProgram, viewport: Viewport) -> Vec<[f64; 4]> {
    let n = 1usize << TILE_DEPTH;
    let mut live = vec![false; n * n];
    let (w, h) = (viewport.x_max - viewport.x_min, viewport.y_max - viewport.y_min);
    if !(w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0) {
        return vec![];
    }
    // Quadtree descent: only the parts that may hold the curve are refined.
    let mut stack = vec![(0usize, 0usize, n)];
    while let Some((i, j, size)) = stack.pop() {
        let x0 = viewport.x_min + w * i as f64 / n as f64;
        let x1 = viewport.x_min + w * (i + size) as f64 / n as f64;
        let y0 = viewport.y_min + h * j as f64 / n as f64;
        let y1 = viewport.y_min + h * (j + size) as f64 / n as f64;
        let excluded = program
            .bound(&[(x0, x1), (y0, y1)])
            .is_some_and(|b| !b.is_empty() && (b.lo > 0.0 || b.hi < 0.0));
        if excluded {
            continue;
        }
        if size == 1 {
            live[j * n + i] = true;
        } else {
            let half = size / 2;
            for (di, dj) in [(0, 0), (half, 0), (0, half), (half, half)] {
                stack.push((i + di, j + dj, half));
            }
        }
    }
    let seed = live.clone();
    let mut any = false;
    for j in 0..n {
        for i in 0..n {
            if seed[j * n + i] {
                any = true;
                for dj in j.saturating_sub(1)..=(j + 1).min(n - 1) {
                    for di in i.saturating_sub(1)..=(i + 1).min(n - 1) {
                        live[dj * n + di] = true;
                    }
                }
            }
        }
    }
    if live.iter().all(|&cell| cell) {
        return vec![];
    }
    if !any {
        // Nothing to draw: one empty rectangle, so the renderer skips the layer.
        return vec![[viewport.x_min, viewport.x_min, viewport.y_min, viewport.y_min]];
    }
    // Horizontal runs, then runs with the same extent in adjacent rows are stacked.
    let mut rects: Vec<(usize, usize, usize, usize)> = vec![];
    for j in 0..n {
        let mut i = 0;
        while i < n {
            if !live[j * n + i] {
                i += 1;
                continue;
            }
            let start = i;
            while i < n && live[j * n + i] {
                i += 1;
            }
            match rects.iter_mut().find(|r| r.0 == start && r.1 == i && r.3 == j) {
                Some(r) => r.3 = j + 1,
                None => rects.push((start, i, j, j + 1)),
            }
        }
    }
    if rects.len() > MAX_TILES {
        let lo_i = rects.iter().map(|r| r.0).min().unwrap_or(0);
        let hi_i = rects.iter().map(|r| r.1).max().unwrap_or(n);
        let lo_j = rects.iter().map(|r| r.2).min().unwrap_or(0);
        let hi_j = rects.iter().map(|r| r.3).max().unwrap_or(n);
        rects = vec![(lo_i, hi_i, lo_j, hi_j)];
    }
    rects
        .into_iter()
        .map(|(i0, i1, j0, j1)| {
            [
                viewport.x_min + w * i0 as f64 / n as f64,
                viewport.x_min + w * i1 as f64 / n as f64,
                viewport.y_min + h * j0 as f64 / n as f64,
                viewport.y_min + h * j1 as f64 / n as f64,
            ]
        })
        .collect()
}
