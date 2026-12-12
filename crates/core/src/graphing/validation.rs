use super::{
    GraphExpression, GraphKind, MAX_SAMPLES, RestrictedExpression, SamplingOptions,
    compile_restricted,
};
use crate::expression::{CompiledExpression, Context, compile};
use std::collections::HashSet;

fn validate_compiled_symbols(
    expression: &CompiledExpression,
    context: &Context,
    allowed_variables: &HashSet<String>,
    function_stack: &mut HashSet<String>,
) -> Result<(), String> {
    for name in expression.dependencies() {
        let builtin_complex_unit = name == "i" && context.complex_mode;
        if !builtin_complex_unit
            && !allowed_variables.contains(&name)
            && !context.variables.contains_key(&name)
            && !context.functions.contains_key(&name)
        {
            return Err(format!("unknown variable '{name}' in graph expression"));
        }
    }
    for name in expression.function_calls() {
        if let Some(function) = context.functions.get(&name) {
            if !function_stack.insert(name.clone()) {
                continue;
            }
            let body = compile(&function.body)
                .map_err(|error| format!("invalid body for function '{name}': {error}"))?;
            let mut locals = allowed_variables.clone();
            locals.extend(function.parameters.iter().cloned());
            validate_compiled_symbols(&body, context, &locals, function_stack)?;
            function_stack.remove(&name);
        } else if !crate::expression::is_reserved_call(&name)
            && !allowed_variables.contains(&name)
            && !context.variables.contains_key(&name)
        {
            return Err(format!("unknown function '{name}' in graph expression"));
        }
    }
    Ok(())
}

fn validate_restricted_symbols(
    expression: &RestrictedExpression,
    context: &Context,
    allowed_variables: &HashSet<String>,
) -> Result<(), String> {
    let mut stack = HashSet::new();
    validate_compiled_symbols(
        &expression.expression,
        context,
        allowed_variables,
        &mut stack,
    )?;
    for group in &expression.restrictions {
        for condition in group {
            validate_compiled_symbols(condition, context, allowed_variables, &mut stack)?;
        }
    }
    Ok(())
}

fn validate_source_symbols(source: &str, context: &Context, locals: &[&str]) -> Result<(), String> {
    let compiled = compile_restricted(source)?;
    let allowed = locals.iter().map(|name| (*name).to_string()).collect();
    validate_restricted_symbols(&compiled, context, &allowed)
}

pub(super) fn validate_graph_symbols(
    graph: &GraphExpression,
    context: &Context,
) -> Result<(), String> {
    match &graph.kind {
        GraphKind::Group { .. } => Ok(()),
        GraphKind::Distribution { expression } | GraphKind::Function { expression } => {
            validate_source_symbols(expression, context, &["x", "y"])
        }
        GraphKind::SlopeField { expression } | GraphKind::Gradient { expression } => {
            validate_source_symbols(expression, context, &["x", "y"])
        }
        GraphKind::IntegralFamily {
            expression,
            variable,
        } => validate_source_symbols(expression, context, &["x", variable.as_str()]),
        GraphKind::VectorField {
            dx_expression,
            dy_expression,
        } => {
            validate_source_symbols(dx_expression, context, &["x", "y"])?;
            validate_source_symbols(dy_expression, context, &["x", "y"])
        }
        GraphKind::VectorField3d {
            dx_expression,
            dy_expression,
            dz_expression,
        } => {
            for expression in [dx_expression, dy_expression, dz_expression] {
                validate_source_symbols(expression, context, &["x", "y", "z"])?;
            }
            Ok(())
        }
        GraphKind::Parametric {
            x_expression,
            y_expression,
            parameter,
            ..
        } => {
            let locals = ["x", "y", parameter.as_str()];
            validate_source_symbols(x_expression, context, &locals)?;
            validate_source_symbols(y_expression, context, &locals)
        }
        GraphKind::ParametricDynamic {
            x_expression,
            y_expression,
            parameter,
            start_expression,
            end_expression,
        } => {
            let locals = ["x", "y", parameter.as_str()];
            validate_source_symbols(x_expression, context, &locals)?;
            validate_source_symbols(y_expression, context, &locals)?;
            validate_source_symbols(start_expression, context, &locals)?;
            validate_source_symbols(end_expression, context, &locals)
        }
        GraphKind::Polar {
            expression,
            parameter,
            ..
        } => validate_source_symbols(expression, context, &["x", "y", parameter]),
        GraphKind::PolarDynamic {
            expression,
            parameter,
            start_expression,
            end_expression,
        } => {
            validate_source_symbols(expression, context, &["x", "y", parameter])?;
            validate_source_symbols(start_expression, context, &[parameter])?;
            validate_source_symbols(end_expression, context, &[parameter])
        }
        GraphKind::PolarInequality {
            expression,
            parameter,
            ..
        }
        | GraphKind::PolarImplicit {
            expression,
            parameter,
        } => validate_source_symbols(expression, context, &["x", "y", "r", "theta", parameter]),
        GraphKind::Implicit { expression } | GraphKind::Inequality { expression, .. } => {
            validate_source_symbols(expression, context, &["x", "y"])
        }
        GraphKind::HeightSurface3d { expression } => {
            validate_source_symbols(expression, context, &["x", "y"])
        }
        GraphKind::ImplicitSurface3d {
            expression,
            color_expression,
            ..
        } => {
            validate_source_symbols(expression, context, &["x", "y", "z"])?;
            if let Some(color) = color_expression {
                validate_source_symbols(color, context, &["x", "y", "z"])?;
            }
            Ok(())
        }
        GraphKind::Region { predicate, .. } => {
            validate_source_symbols(predicate, context, &["x", "y"])
        }
        GraphKind::Inequality3d { expression, .. } => {
            validate_source_symbols(expression, context, &["x", "y", "z"])
        }
        GraphKind::ParametricCurve3d {
            x_expression,
            y_expression,
            z_expression,
            parameter,
            ..
        } => {
            let locals = ["x", "y", "z", parameter.as_str()];
            validate_source_symbols(x_expression, context, &locals)?;
            validate_source_symbols(y_expression, context, &locals)?;
            validate_source_symbols(z_expression, context, &locals)
        }
        GraphKind::ParametricSurface3d {
            x_expression,
            y_expression,
            z_expression,
            u_parameter,
            v_parameter,
            color_expression,
            ..
        } => {
            let locals = ["x", "y", "z", u_parameter.as_str(), v_parameter.as_str()];
            validate_source_symbols(x_expression, context, &locals)?;
            validate_source_symbols(y_expression, context, &locals)?;
            validate_source_symbols(z_expression, context, &locals)?;
            if let Some(color) = color_expression {
                validate_source_symbols(color, context, &locals)?;
            }
            Ok(())
        }
        GraphKind::Sphere3d {
            color_expression, ..
        }
        | GraphKind::Triangle3d {
            color_expression, ..
        } => {
            if let Some(color) = color_expression {
                validate_source_symbols(color, context, &["x", "y", "z"])?;
            }
            Ok(())
        }
        GraphKind::Points { .. }
        | GraphKind::Points3d { .. }
        | GraphKind::ConnectedPoints3d { .. }
        | GraphKind::Segment3d { .. }
        | GraphKind::Circle { .. }
        | GraphKind::Line2d { .. }
        | GraphKind::Line3d { .. }
        | GraphKind::Arc { .. }
        | GraphKind::ConnectedPointList { .. }
        | GraphKind::ConnectedPoints { .. }
        | GraphKind::Polygon { .. }
        | GraphKind::DataPlot { .. } => Ok(()),
    }
}

pub(super) fn checked_options(o: SamplingOptions) -> Result<SamplingOptions, String> {
    if !(2..=MAX_SAMPLES).contains(&o.samples) {
        return Err(format!("samples must be between 2 and {MAX_SAMPLES}"));
    }
    if !o.discontinuity_threshold.is_finite() || o.discontinuity_threshold <= 0.0 {
        return Err("discontinuity threshold must be finite and positive".into());
    }
    if !(8..=512).contains(&o.contour_resolution) {
        return Err("contour resolution must be between 8 and 512".into());
    }
    if !(4..=32).contains(&o.implicit_surface_resolution) {
        return Err("implicit surface resolution must be between 4 and 32".into());
    }
    if !o.x_scale_constant.is_finite() || o.x_scale_constant <= 0.0 {
        return Err("x-axis symlog constant must be finite and positive".into());
    }
    if !o.x_scale_exponent.is_finite() || !(0.125..=8.0).contains(&o.x_scale_exponent) {
        return Err("x-axis power exponent must be between 0.125 and 8".into());
    }
    Ok(o)
}
