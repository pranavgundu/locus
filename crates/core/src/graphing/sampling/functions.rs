use super::{
    Context, FastProgram, GraphExpression, GraphKind, GraphOutput, MAX_TOTAL_EVALUATIONS, Point,
    SamplingOptions, SamplingQuality, Viewport, accumulation_graph_spec, adaptive_function_points,
    compile_restricted, empty_output, eval_function_point_with, flush_segment, function_domain_edge,
    function_evaluation_limit, push_curve_point, RefineScratch, recover_function_interval, sample_x_values,
};

pub(super) fn sample(
    g: &GraphExpression,
    viewport: Viewport,
    o: SamplingOptions,
    mut graph_context: Context,
) -> Result<GraphOutput, String> {
    let mut out = empty_output(&g.id);
    match &g.kind {
        GraphKind::Function { expression } => {
            // A proven straight line needs two vertices at any zoom or sampling density.
            let linear = compile_restricted(expression)?;
            let affine = if linear.restrictions.is_empty() {
                FastProgram::compile(&linear.expression, &["x"], &["y"], &graph_context)
                    .and_then(|p| p.affine_coefficients(0))
            } else {
                None
            };
            let xs = if let Some((m, b)) = affine {
                let (mut lo, mut hi) = (viewport.x_min, viewport.x_max);
                if m != 0.0 {
                    let a = (viewport.y_min - b) / m;
                    let c = (viewport.y_max - b) / m;
                    lo = lo.max(a.min(c)).min(viewport.x_max);
                    hi = hi.min(a.max(c)).max(lo);
                }
                vec![lo, hi]
            } else {
                sample_x_values(viewport, o)?
            };
            let accumulated = if let Some((integrand, variable, start)) =
                accumulation_graph_spec(expression, &graph_context)?
            {
                crate::integration::accumulate(
                    &integrand,
                    &variable,
                    start,
                    &xs,
                    &graph_context,
                    crate::integration::IntegrationOptions {
                        // The UI requests up to 6000 samples; even
                        // smooth panels use 120 evaluations per step.
                        max_evaluations: MAX_TOTAL_EVALUATIONS,
                        ..crate::integration::IntegrationOptions::default()
                    },
                )
                .ok()
            } else {
                None
            };
            // Accumulation is an optimization. A pole or an undefined
            // tail must not suppress the rest of the function's domain.
            let (compiled, samples) = if let Some(accumulated) = accumulated {
                let samples: Vec<Option<Point>> = xs
                    .iter()
                    .zip(accumulated.values)
                    .map(|(x, y)| Some(Point { x: *x, y }))
                    .collect();
                (None, samples)
            } else {
                let compiled = compile_restricted(expression)?;
                let fast = compiled.fast_for(&[("x", 0.0)], true, &graph_context);
                let samples: Vec<Option<Point>> = match fast {
                    Some(fast)
                        if fast.inputs.len() == 1
                            && xs.len() >= crate::graphing::curves::MIN_BLOCK =>
                    {
                        crate::graphing::curves::eval_fast_block(fast, &xs)
                            .into_iter()
                            .zip(&xs)
                            .map(|(y, x)| y.map(|y| Point { x: *x, y }))
                            .collect()
                    }
                    _ => xs
                        .iter()
                        .map(|x| {
                            eval_function_point_with(&compiled, fast, *x, &mut graph_context).ok()
                        })
                        .collect(),
                };
                (Some(compiled), samples)
            };
            let mut seg = vec![];
            let mut scratch = RefineScratch::default();
            let mut remaining = function_evaluation_limit(o.samples).saturating_sub(xs.len());
            // Searching undefined stretches for narrow domains can use any budget up, so it has its own:
            // refinement must still be able to tell a step from a riser.
            let mut recovery = remaining;
            let mut partial = false;
            if let Some(point) = samples[0] {
                push_curve_point(
                    &mut out.segments,
                    &mut seg,
                    point,
                    viewport,
                    o.discontinuity_threshold,
                );
            }
            for i in 0..samples.len() - 1 {
                match (samples[i], samples[i + 1]) {
                    (Some(p0), Some(p1)) => {
                        let refined: &[Option<Point>] = if affine.is_some() {
                            &[Some(p1)]
                        } else if let Some(compiled) = &compiled {
                            adaptive_function_points(
                                &mut scratch,
                                compiled,
                                xs[i],
                                p0,
                                xs[i + 1],
                                p1,
                                viewport,
                                &mut graph_context,
                                32,
                                &mut remaining,
                                &mut partial,
                            )
                        } else {
                            &[Some(p1)]
                        };
                        for &point in refined {
                            if let Some(point) = point {
                                push_curve_point(
                                    &mut out.segments,
                                    &mut seg,
                                    point,
                                    viewport,
                                    o.discontinuity_threshold,
                                );
                            } else {
                                flush_segment(&mut out.segments, &mut seg);
                            }
                        }
                    }
                    (None, Some(point)) => {
                        if let Some(compiled) = &compiled {
                            let mut edge = function_domain_edge(
                                compiled,
                                xs[i + 1],
                                point,
                                xs[i],
                                viewport,
                                &mut graph_context,
                                &mut remaining,
                                &mut partial,
                            );
                            edge.reverse();
                            flush_segment(&mut out.segments, &mut seg);
                            for p in edge {
                                if let Some(p) = p {
                                    push_curve_point(
                                        &mut out.segments,
                                        &mut seg,
                                        p,
                                        viewport,
                                        o.discontinuity_threshold,
                                    );
                                } else {
                                    flush_segment(&mut out.segments, &mut seg);
                                }
                            }
                            push_curve_point(
                                &mut out.segments,
                                &mut seg,
                                point,
                                viewport,
                                o.discontinuity_threshold,
                            );
                            continue;
                        }
                        flush_segment(&mut out.segments, &mut seg);
                        push_curve_point(
                            &mut out.segments,
                            &mut seg,
                            point,
                            viewport,
                            o.discontinuity_threshold,
                        );
                    }
                    (Some(point), None) => {
                        if let Some(compiled) = &compiled {
                            for p in function_domain_edge(
                                compiled,
                                xs[i],
                                point,
                                xs[i + 1],
                                viewport,
                                &mut graph_context,
                                &mut remaining,
                                &mut partial,
                            ) {
                                if let Some(p) = p {
                                    push_curve_point(
                                        &mut out.segments,
                                        &mut seg,
                                        p,
                                        viewport,
                                        o.discontinuity_threshold,
                                    );
                                } else {
                                    flush_segment(&mut out.segments, &mut seg);
                                }
                            }
                        }
                        flush_segment(&mut out.segments, &mut seg);
                    }
                    (None, None) => {
                        flush_segment(&mut out.segments, &mut seg);
                        if let Some(compiled) = &compiled {
                            for point in recover_function_interval(
                                compiled,
                                xs[i],
                                xs[i + 1],
                                viewport,
                                &mut graph_context,
                                40,
                                &mut recovery,
                                &mut partial,
                            ) {
                                if let Some(point) = point {
                                    push_curve_point(
                                        &mut out.segments,
                                        &mut seg,
                                        point,
                                        viewport,
                                        o.discontinuity_threshold,
                                    );
                                } else {
                                    flush_segment(&mut out.segments, &mut seg);
                                }
                            }
                            flush_segment(&mut out.segments, &mut seg);
                        }
                    }
                }
            }
            flush_segment(&mut out.segments, &mut seg);
            if partial {
                out.quality = SamplingQuality::Partial;
            }
        }
        _ => return Err("graph routed to the wrong sampling family".into()),
    }
    Ok(out)
}
