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
            out.contours = polar_contour(
                &compiled,
                parameter,
                viewport,
                n,
                context,
                &mut graph_context,
            )?;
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
