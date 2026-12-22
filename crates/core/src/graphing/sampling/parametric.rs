use super::{
    Context, GraphExpression, GraphKind, GraphOutput, Point, SamplingOptions, SamplingQuality,
    Vec3, Viewport, compile, compile_restricted, empty_output, eval_compiled, eval_restricted, restricted_value_with,
    parameter_may_enter, parameter_programs, polar_point, polar_programs,
    valid_interval,
};

pub(super) fn sample(
    g: &GraphExpression,
    viewport: Viewport,
    o: SamplingOptions,
    mut graph_context: Context,
    context: &Context,
) -> Result<GraphOutput, String> {
    let mut out = empty_output(&g.id);
    match &g.kind {
        GraphKind::Parametric {
            x_expression,
            y_expression,
            parameter,
            start,
            end,
        } => {
            let x_compiled = compile_restricted(x_expression)?;
            let y_compiled = compile_restricted(y_expression)?;
            let (a, b) = valid_interval(*start, *end)?;
            let bounds = parameter_programs(&x_compiled, &y_compiled, parameter, &graph_context);
            let x_fast = x_compiled.fast_for(&[(parameter, 0.0)], false, &graph_context);
            let y_fast = y_compiled.fast_for(&[(parameter, 0.0)], false, &graph_context);
            let (segments, partial) = crate::graphing::parametric::sample_parameter_curve_batched(
                a,
                b,
                o,
                viewport,
                [x_fast, y_fast].iter().flatten().any(|fast| fast.has_jumps),
                |t| {
                    let x = restricted_value_with(
                        &x_compiled,
                        x_fast,
                        &[(parameter, t)],
                        &mut graph_context,
                        false,
                    )?;
                    let y = restricted_value_with(
                        &y_compiled,
                        y_fast,
                        &[(parameter, t)],
                        &mut graph_context,
                        false,
                    )?;
                    Some(Point { x, y })
                },
                |ts| crate::graphing::parametric::parameter_block(x_fast, y_fast, ts),
                |a, b| parameter_may_enter(bounds.as_ref(), a, b, viewport),
            );
            out.segments = segments;
            if partial {
                out.quality = SamplingQuality::Partial;
            }
        }
        GraphKind::ParametricDynamic {
            x_expression,
            y_expression,
            parameter,
            start_expression,
            end_expression,
        } => {
            let x_compiled = compile_restricted(x_expression)?;
            let y_compiled = compile_restricted(y_expression)?;
            let start = compile(start_expression)?;
            let end = compile(end_expression)?;
            let (a, b) = valid_interval(
                eval_compiled(&start, &[], &mut graph_context)?,
                eval_compiled(&end, &[], &mut graph_context)?,
            )?;
            let bounds = parameter_programs(&x_compiled, &y_compiled, parameter, &graph_context);
            let x_fast = x_compiled.fast_for(&[(parameter, 0.0)], false, &graph_context);
            let y_fast = y_compiled.fast_for(&[(parameter, 0.0)], false, &graph_context);
            let (segments, partial) = crate::graphing::parametric::sample_parameter_curve_batched(
                a,
                b,
                o,
                viewport,
                [x_fast, y_fast].iter().flatten().any(|fast| fast.has_jumps),
                |t| {
                    let x = restricted_value_with(
                        &x_compiled,
                        x_fast,
                        &[(parameter, t)],
                        &mut graph_context,
                        false,
                    )?;
                    let y = restricted_value_with(
                        &y_compiled,
                        y_fast,
                        &[(parameter, t)],
                        &mut graph_context,
                        false,
                    )?;
                    Some(Point { x, y })
                },
                |ts| crate::graphing::parametric::parameter_block(x_fast, y_fast, ts),
                |a, b| parameter_may_enter(bounds.as_ref(), a, b, viewport),
            );
            out.segments = segments;
            if partial {
                out.quality = SamplingQuality::Partial;
            }
        }
        GraphKind::Polar {
            expression,
            parameter,
            start,
            end,
        } => {
            let compiled = compile_restricted(expression)?;
            let (a, b) = valid_interval(*start, *end)?;
            let bounds = polar_programs(&compiled, parameter, &graph_context);
            let r_fast = compiled.fast_for(&[(parameter, 0.0)], false, &graph_context);
            let (segments, partial) = crate::graphing::parametric::sample_parameter_curve_batched(
                a,
                b,
                o,
                viewport,
                r_fast.is_some_and(|fast| fast.has_jumps),
                |t| {
                    let r = restricted_value_with(
                        &compiled,
                        r_fast,
                        &[(parameter, t)],
                        &mut graph_context,
                        false,
                    )?;
                    Some(polar_point(r, t, context))
                },
                |ts| crate::graphing::parametric::polar_block(r_fast, ts, context),
                |a, b| parameter_may_enter(bounds.as_ref(), a, b, viewport),
            );
            out.segments = segments;
            if partial {
                out.quality = SamplingQuality::Partial;
            }
        }
        GraphKind::PolarDynamic {
            expression,
            parameter,
            start_expression,
            end_expression,
        } => {
            let compiled = compile_restricted(expression)?;
            let start = compile(start_expression)?;
            let end = compile(end_expression)?;
            let (a, b) = valid_interval(
                eval_compiled(&start, &[], &mut graph_context)?,
                eval_compiled(&end, &[], &mut graph_context)?,
            )?;
            let bounds = polar_programs(&compiled, parameter, &graph_context);
            let r_fast = compiled.fast_for(&[(parameter, 0.0)], false, &graph_context);
            let (segments, partial) = crate::graphing::parametric::sample_parameter_curve_batched(
                a,
                b,
                o,
                viewport,
                r_fast.is_some_and(|fast| fast.has_jumps),
                |t| {
                    let r = restricted_value_with(
                        &compiled,
                        r_fast,
                        &[(parameter, t)],
                        &mut graph_context,
                        false,
                    )?;
                    Some(polar_point(r, t, context))
                },
                |ts| crate::graphing::parametric::polar_block(r_fast, ts, context),
                |a, b| parameter_may_enter(bounds.as_ref(), a, b, viewport),
            );
            out.segments = segments;
            if partial {
                out.quality = SamplingQuality::Partial;
            }
        }
        GraphKind::ParametricCurve3d {
            x_expression,
            y_expression,
            z_expression,
            parameter,
            start,
            end,
        } => {
            let (a, b) = valid_interval(*start, *end)?;
            let ex = compile_restricted(x_expression)?;
            let ey = compile_restricted(y_expression)?;
            let ez = compile_restricted(z_expression)?;
            let mut segment = Vec::new();
            for i in 0..o.samples {
                let t = a + (b - a) * i as f64 / (o.samples - 1) as f64;
                let point = match (
                    eval_restricted(&ex, &[(parameter, t)], &mut graph_context, false),
                    eval_restricted(&ey, &[(parameter, t)], &mut graph_context, false),
                    eval_restricted(&ez, &[(parameter, t)], &mut graph_context, false),
                ) {
                    (Ok(x), Ok(y), Ok(z)) => Some(Vec3 { x, y, z }),
                    _ => None,
                };
                if let Some(p) = point {
                    segment.push(p)
                } else if segment.len() > 1 {
                    out.space_segments.push(std::mem::take(&mut segment))
                } else {
                    segment.clear();
                }
            }
            if segment.len() > 1 {
                out.space_segments.push(segment)
            }
        }
        _ => return Err("graph routed to the wrong sampling family".into()),
    }
    Ok(out)
}
