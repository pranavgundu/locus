use super::{
    AngleMode, Context, GraphExpression, GraphKind, GraphOutput, Point, SamplingOptions,
    SamplingQuality, Value, Viewport, compile_restricted, empty_output, eval_function_point,
    restricted_value, field_arrows_3d, field_arrows_in_space, gradient_arrows_3d,
    replace_identifier,
};

pub(super) fn sample(
    g: &GraphExpression,
    viewport: Viewport,
    o: SamplingOptions,
    graph_context: Context,
) -> Result<GraphOutput, String> {
    let mut out = empty_output(&g.id);
    match &g.kind {
        GraphKind::SlopeField { expression } => {
            out.field_segments = crate::ode::field(&crate::ode::FieldRequest {
                dx: expression.clone(),
                dy: None,
                viewport,
                density: o.contour_resolution,
                context: graph_context.clone(),
            })?;
        }
        GraphKind::Gradient { expression } => {
            let dx = crate::expression::differentiate(expression, "x", 1, &graph_context)?;
            let dy = crate::expression::differentiate(expression, "y", 1, &graph_context)?;
            out.field_segments = crate::ode::field(&crate::ode::FieldRequest {
                dx: dx.clone(),
                dy: Some(dy.clone()),
                viewport,
                density: o.contour_resolution,
                context: graph_context.clone(),
            })?;
            out.space_segments = gradient_arrows_3d(expression, dx, dy, viewport, &graph_context)?;
        }
        GraphKind::VectorField {
            dx_expression,
            dy_expression,
        } => {
            out.field_segments = crate::ode::field(&crate::ode::FieldRequest {
                dx: dx_expression.clone(),
                dy: Some(dy_expression.clone()),
                viewport,
                density: o.contour_resolution,
                context: graph_context.clone(),
            })?;
            out.space_segments = field_arrows_3d(
                dx_expression.clone(),
                dy_expression.clone(),
                viewport,
                &graph_context,
            )?;
        }
        GraphKind::VectorField3d {
            dx_expression,
            dy_expression,
            dz_expression,
        } => {
            out.space_segments = field_arrows_in_space(
                [dx_expression, dy_expression, dz_expression],
                viewport,
                &graph_context,
            )?;
        }
        GraphKind::IntegralFamily {
            expression,
            variable,
        } => {
            let slope = replace_identifier(expression, variable, "x");
            out.field_segments = crate::ode::field(&crate::ode::FieldRequest {
                dx: "1".into(),
                dy: Some(slope),
                viewport,
                density: o.contour_resolution,
                context: graph_context.clone(),
            })?;
            let xs: Vec<f64> = (0..o.samples)
                .map(|i| {
                    viewport.x_min
                        + (viewport.x_max - viewport.x_min) * i as f64 / (o.samples - 1) as f64
                })
                .collect();
            let symbolic = (|| -> Result<Vec<Option<f64>>, String> {
                // Symbolic trig primitives assume radians. In degree mode
                // use the numeric path, which evaluates the original slope.
                if graph_context.angle_mode != AngleMode::Radians {
                    return Err("symbolic integration requires radians".into());
                }
                let parsed = crate::expression::symbolic::parse_with(expression, &graph_context)?;
                let primitive = crate::expression::symbolic::antiderivative(&parsed, variable)?;
                let x_symbol = crate::expression::symbolic::parse("x")?;
                let primitive_x = primitive.substitute(variable, &x_symbol);
                let source = crate::expression::symbolic::plain(&primitive_x);
                let compiled = compile_restricted(&source)?;
                let mut ctx = graph_context.clone();
                let mut values: Vec<Option<f64>> = xs
                    .iter()
                    .map(|x| {
                        eval_function_point(&compiled, *x, &mut ctx)
                            .ok()
                            .map(|p| p.y)
                    })
                    .collect();
                // A viewport-local anchor changes C on every pan. Choose
                // a fixed reference, including for primitives undefined at 0.
                let offset = [0.0, 1.0, -1.0]
                    .into_iter()
                    .find_map(|x| {
                        eval_function_point(&compiled, x, &mut ctx)
                            .ok()
                            .map(|p| p.y)
                    })
                    .unwrap_or(0.0);
                for y in values.iter_mut().flatten() {
                    *y -= offset;
                }
                Ok(values)
            })();
            let values = match symbolic {
                Ok(values) => values,
                Err(_) => {
                    let compiled = compile_restricted(expression)?;
                    let mut ctx = graph_context.clone();
                    let f = |x: f64, ctx: &mut Context| -> Option<f64> {
                        ctx.variables.insert(variable.clone(), Value::Number(x));
                        restricted_value(&compiled, &[(variable.as_str(), x)], ctx, false)
                    };
                    let mut vals = vec![None; xs.len()];
                    let anchor = xs
                        .iter()
                        .enumerate()
                        .min_by(|(_, a), (_, b)| a.abs().total_cmp(&b.abs()))
                        .map(|(i, _)| i)
                        .unwrap_or(0);
                    // Integrate from a fixed reference to the first sample,
                    // even when the viewport no longer contains that point.
                    vals[anchor] = [0.0, 1.0, -1.0].into_iter().find_map(|reference| {
                        f(reference, &mut ctx)?;
                        crate::integration::integrate_function(
                            (
                                crate::integration::Bound::Finite(reference),
                                crate::integration::Bound::Finite(xs[anchor]),
                            ),
                            crate::integration::IntegrationOptions::default(),
                            |x| f(x, &mut ctx).ok_or_else(|| "integrand is undefined".into()),
                        )
                        .ok()
                        .map(|result| result.value)
                    });
                    for step in [1isize, -1isize] {
                        let mut i = anchor as isize;
                        while (0..xs.len() as isize).contains(&(i + step)) {
                            let j = i + step;
                            let (a, b) = (xs[i as usize], xs[j as usize]);
                            let h = b - a;
                            if let (Some(fa), Some(fm), Some(fb), Some(ya)) = (
                                f(a, &mut ctx),
                                f((a + b) * 0.5, &mut ctx),
                                f(b, &mut ctx),
                                vals[i as usize],
                            ) {
                                let y = ya + h * (fa + 4.0 * fm + fb) / 6.0;
                                vals[j as usize] = y.is_finite().then_some(y);
                            }
                            i = j;
                        }
                    }
                    vals
                }
            };
            for constant in [-2.0, -1.0, 0.0, 1.0, 2.0] {
                let mut segment = Vec::new();
                for (x, y) in xs.iter().zip(&values) {
                    if let Some(y) = y.filter(|y| y.is_finite()) {
                        segment.push(Point {
                            x: *x,
                            y: y + constant,
                        });
                    } else if segment.len() > 1 {
                        out.segments.push(std::mem::take(&mut segment));
                    } else {
                        segment.clear();
                    }
                }
                if segment.len() > 1 {
                    out.segments.push(segment);
                }
            }
            if values.iter().any(Option::is_none) {
                out.quality = SamplingQuality::Partial;
            }
        }
        _ => return Err("graph routed to the wrong sampling family".into()),
    }
    Ok(out)
}
