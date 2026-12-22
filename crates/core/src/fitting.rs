use crate::{
    document::transitive_dependencies,
    expression::{Context, FunctionDef, Value, compile},
    nonlinear::{self, NonlinearFitOptions, NonlinearParameter},
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegressionSourceRequest {
    pub source: String,
    #[serde(default)]
    pub context: Context,

    #[serde(default)]
    pub initial: Vec<NonlinearParameter>,
    #[serde(default)]
    pub options: NonlinearFitOptions,
    #[serde(default)]
    pub log_mode: bool,
    /// Parameters from the previous fit of this row. Used as a first start when
    /// the names match the model's fitted parameters; otherwise ignored.
    #[serde(default)]
    pub warm_start: Vec<NonlinearParameter>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegressionSourceResult {
    pub parameters: Vec<NonlinearParameter>,
    pub predictions: Vec<Option<f64>>,
    pub residuals: Vec<Option<f64>>,
    pub row_indices: Vec<usize>,

    pub r_squared: f64,
    pub sum_squared_residuals: f64,
    pub rmse: f64,
    pub sample_count: usize,
    pub iterations: usize,
    pub converged: bool,
    /// The model was linear in its parameters and solved exactly.
    #[serde(default)]
    pub is_linear: bool,
    /// Pearson r, only for `y ~ m x + b` style fits with a single input list.
    #[serde(default)]
    pub correlation_r: Option<f64>,
    /// LaTeX for `y = model` with the fitted numbers substituted and the input
    /// list written as `x`. Absent when the model uses several input lists.
    #[serde(default)]
    pub export_source: Option<String>,
    /// The single list the model reads (`x_1` in `y_1 ~ m x_1 + b`), if any.
    #[serde(default)]
    pub input_variable: Option<String>,
    /// Standard errors, p-values and intervals for the fitted parameters, when they can be found.
    #[serde(default)]
    pub diagnostics: Option<crate::diagnostics::RegressionDiagnostics>,
    pub context: Context,
}
enum Observed {
    List(Vec<Value>),
    Scalar(Value),
}
fn split_source(source: &str) -> Result<(&str, &str), String> {
    let mut depth = 0i32;
    let mut at = None;
    for (i, c) in source.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            '~' if depth == 0 && at.replace(i).is_some() => {
                return Err("A fit has exactly one ~".into());
            }
            _ => {}
        }
    }
    let at = at.ok_or("Regression requires observed ~ model")?;
    let (left, right) = (source[..at].trim(), source[at + 1..].trim());
    if left.is_empty() {
        return Err("Write the data to fit before the ~, such as y₁ ~ mx₁+b".into());
    }
    if right.is_empty() {
        return Err("Write the model to fit after the ~, such as mx₁+b".into());
    }
    Ok((left, right))
}

pub(crate) fn split_restrictions(model: &str) -> Result<(&str, Option<&str>), String> {
    let model = model.trim();
    if !model.ends_with('}') {
        return Ok((model, None));
    }
    let bytes = model.as_bytes();
    let mut depth = 0i32;
    let mut open = None;
    for index in (0..bytes.len()).rev() {
        match bytes[index] {
            b'}' | b')' | b']' => depth += 1,
            b'(' | b'[' => depth -= 1,
            b'{' => {
                depth -= 1;
                if depth == 0 {
                    open = Some(index);
                    break;
                }
            }
            _ => {}
        }
    }
    let Some(open) = open else {
        return Err("Regression restriction must be a trailing brace block".into());
    };
    let before = model[..open].trim_end();
    let body = model[open + 1..model.len() - 1].trim();
    if before.ends_with(['^', '_', '}']) || before.is_empty() || !body.contains(['<', '>']) {
        if body.is_empty() && !before.ends_with(['^', '_', '}']) {
            return Err("Regression restriction block cannot be empty".into());
        }
        return Ok((model, None));
    }
    Ok((before, Some(body)))
}

fn restriction_bounds(
    source: &str,
    context: &Context,
) -> Result<Vec<crate::nonlinear::NonlinearParameterBounds>, String> {
    use crate::nonlinear::NonlinearParameterBounds;
    let mut operators = Vec::<&str>::new();
    let mut terms = Vec::<&str>::new();
    let mut start = 0;
    let mut at = 0;
    let bytes = source.as_bytes();
    while at < bytes.len() {
        if matches!(bytes[at], b'<' | b'>') {
            let op_start = at;
            let inclusive = bytes.get(at + 1) == Some(&b'=');
            at += if inclusive { 2 } else { 1 };
            operators.push(&source[op_start..at]);
            terms.push(source[start..op_start].trim());
            start = at;
        } else {
            at += 1;
        }
    }
    terms.push(source[start..].trim());
    if operators.is_empty() || terms.iter().any(|term| term.is_empty()) {
        return Err("Restriction must compare a fitted parameter with a bound".into());
    }
    let mut limits: HashMap<String, (Option<f64>, Option<f64>)> = HashMap::new();
    for (i, op) in operators.iter().enumerate() {
        let left = terms[i];
        let right = terms[i + 1];
        let left_name = is_identifier(left).then_some(left);
        let right_name = is_identifier(right).then_some(right);
        match (left_name, right_name) {
            (Some(name), None) => {
                let value = scalar_bound(right, context)?;
                let bounds = limits.entry(name.to_string()).or_default();
                if op.starts_with('<') {
                    bounds.1 = Some(bounds.1.map_or(value, |old| old.min(value)));
                } else {
                    bounds.0 = Some(bounds.0.map_or(value, |old| old.max(value)));
                }
            }
            (None, Some(name)) => {
                let value = scalar_bound(left, context)?;
                let bounds = limits.entry(name.to_string()).or_default();
                if op.starts_with('<') {
                    bounds.0 = Some(bounds.0.map_or(value, |old| old.max(value)));
                } else {
                    bounds.1 = Some(bounds.1.map_or(value, |old| old.min(value)));
                }
            }
            _ => {
                return Err(
                    "Each restriction must compare one parameter with a scalar bound".into(),
                );
            }
        }
    }
    let mut out = Vec::new();
    for (name, (lower, upper)) in limits {
        if lower.zip(upper).is_some_and(|(low, high)| low > high) {
            return Err(format!("Restriction for '{name}' has empty bounds"));
        }
        out.push(NonlinearParameterBounds { name, lower, upper });
    }
    Ok(out)
}

fn is_identifier(source: &str) -> bool {
    let mut chars = source.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn scalar_bound(source: &str, context: &Context) -> Result<f64, String> {
    match crate::expression::evaluate(source, context)? {
        Value::Number(value) if value.is_finite() => Ok(value),
        _ => Err("Restriction bounds must evaluate to finite scalar numbers".into()),
    }
}

/// Replaces names by `replacements`, leaving `locals` and function calls alone.
/// A name in `products` followed by `(` is a product (`k(x - 1)`), not a call.
fn rewrite_with(
    source: &str,
    replacements: &HashMap<String, String>,
    locals: &HashSet<String>,
    products: &HashSet<String>,
) -> String {
    let chars: Vec<char> = source.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii_digit()
            || (chars[i] == '.' && chars.get(i + 1).is_some_and(char::is_ascii_digit))
        {
            let start = i;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            if chars.get(i) == Some(&'.') && chars.get(i + 1) != Some(&'.') {
                i += 1;
                while i < chars.len() && chars[i].is_ascii_digit() {
                    i += 1;
                }
            }
            if matches!(chars.get(i), Some('e' | 'E')) {
                let exponent = i;
                i += 1;
                if matches!(chars.get(i), Some('+' | '-')) {
                    i += 1;
                }
                let digits = i;
                while i < chars.len() && chars[i].is_ascii_digit() {
                    i += 1;
                }
                if digits == i {
                    i = exponent;
                }
            }
            out.extend(chars[start..i].iter());
        } else if chars[i].is_ascii_alphabetic() || chars[i] == '_' {
            let start = i;
            i += 1;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let name: String = chars[start..i].iter().collect();
            let call = chars[i..].iter().find(|c| !c.is_whitespace()) == Some(&'(')
                && !products.contains(&name);
            if !locals.contains(&name) && !call {
                out.push_str(
                    replacements
                        .get(&name)
                        .map_or(name.as_str(), String::as_str),
                );
            } else {
                out.push_str(&name);
            }
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}
fn rewrite(
    source: &str,
    replacements: &HashMap<String, String>,
    locals: &HashSet<String>,
) -> String {
    rewrite_with(source, replacements, locals, &HashSet::new())
}
/// Names that may be written like a call but are really factors: anything that is
/// not a user function or a name the evaluator reserves.
fn product_names(names: impl Iterator<Item = String>, context: &Context) -> HashSet<String> {
    names
        .filter(|n| !context.functions.contains_key(n) && !crate::expression::is_reserved_call(n))
        .collect()
}
fn real(value: &Value) -> Result<Option<f64>, String> {
    match value {
        Value::Undefined => Ok(None),
        Value::Number(n) if n.is_finite() => Ok(Some(*n)),
        _ => Err("Regression data must contain finite real numbers or undefined cells".into()),
    }
}
pub fn fit(request: &RegressionSourceRequest) -> Result<RegressionSourceResult, String> {
    if request.source.len() > 65536 {
        return Err("Regression source is too long".into());
    }
    if request.initial.len() > 32
        || request.options.bounds.len() > 32
        || request.options.multistarts.len() > 16
        || request
            .options
            .multistarts
            .iter()
            .any(|start| start.len() > 32)
        || !(1..=200).contains(&request.options.max_iterations)
    {
        return Err(
            "Regression allows at most 32 parameters/bounds, 16 starts and 200 iterations"
                .into(),
        );
    }
    let (observed, model_with_restrictions) = split_source(&request.source)?;
    let (model, restriction_source) = split_restrictions(model_with_restrictions)?;
    // `[a + b, a - b] ~ [3, 1]`: when only the left list has free names, the
    // right one is the data, so the residuals and R^2 are against it.
    let (observed, model) = if list_literal_len(observed).is_some()
        && list_literal_len(model).is_some()
        && has_free_names(observed, &request.context)
        && !has_free_names(model, &request.context)
    {
        (model, observed)
    } else {
        (observed, model)
    };
    let mut options = request.options.clone();
    if let Some(source) = restriction_source {
        for restriction in restriction_bounds(source, &request.context)? {
            if let Some(existing) = options
                .bounds
                .iter_mut()
                .find(|bound| bound.name == restriction.name)
            {
                existing.lower = match (existing.lower, restriction.lower) {
                    (Some(a), Some(b)) => Some(a.max(b)),
                    (a, b) => a.or(b),
                };
                existing.upper = match (existing.upper, restriction.upper) {
                    (Some(a), Some(b)) => Some(a.min(b)),
                    (a, b) => a.or(b),
                };
            } else {
                options.bounds.push(restriction);
            }
        }
    }
    if options.bounds.iter().any(|bound| {
        bound
            .lower
            .zip(bound.upper)
            .is_some_and(|(lower, upper)| lower > upper)
    }) {
        return Err("Regression parameter restrictions have empty intersection".into());
    }
    // Free names on the observed side are fitted too: `a + b x ~ c` minimises
    // the squared difference of both sides, so it becomes `model - observed ~ 0`.
    let observed_ast = compile(observed)?;
    let left_parameters = transitive_dependencies(&observed_ast, &request.context)
        .iter()
        .any(|name| {
            !request.context.variables.contains_key(name)
                && !(request.context.complex_mode && name == "i")
        });
    if left_parameters && request.log_mode {
        return Err("Log mode needs an observed side without fitted parameters".into());
    }
    // A lone unknown name on the observed side would be fitted to the model exactly, whatever the data.
    if left_parameters
        && request.initial.is_empty()
        && is_identifier(observed)
        && has_free_names(model, &request.context)
    {
        return Err(if matches!(observed, "x" | "y") {
            not_data(observed)
        } else {
            format!("'{observed}' is not defined, so there is no data to fit")
        });
    }
    let original_model = model;
    let difference;
    let (observed, model) = if left_parameters {
        difference = format!("({model})-({observed})");
        (Observed::Scalar(Value::Number(0.)), difference.as_str())
    } else {
        match crate::expression::evaluate(observed, &request.context)? {
            Value::List(values) => {
                if values.is_empty() || values.len() > 10000 {
                    return Err("A fit needs between 1 and 10000 rows of data".into());
                }
                (Observed::List(values), model)
            }
            value @ Value::Number(_) => (Observed::Scalar(value), model),
            _ => return Err("Regression observations must be a list or a number".into()),
        }
    };
    let model_ast = compile(model)?;
    let dependencies = transitive_dependencies(&model_ast, &request.context);
    let mut names: Vec<String> = if request.initial.is_empty() {
        dependencies
            .iter()
            .filter(|name| {
                !request.context.variables.contains_key(name)
                    && !(request.context.complex_mode && name.as_str() == "i")
            })
            .cloned()
            .collect()
    } else {
        request.initial.iter().map(|p| p.name.clone()).collect()
    };
    names.sort();
    names.dedup();
    if names.is_empty() {
        return Err("This fit has nothing to find: use letters without a value, such as m and b in y₁ ~ mx₁+b".into());
    }
    if names.len() > 32 {
        return Err("A fit can find at most 32 values".into());
    }
    if !request.initial.is_empty() && names.len() != request.initial.len() {
        return Err("Each fitted name needs exactly one starting value".into());
    }
    if names.iter().any(|name| !dependencies.contains(name)) {
        return Err("Every fitted parameter must occur in the model".into());
    }
    for name in &dependencies {
        if !request.context.variables.contains_key(name)
            && !names.contains(name)
            && !(request.context.complex_mode && name == "i")
        {
            return Err(format!("Missing initial value for parameter '{name}'"));
        }
    }
    let columns: Vec<_> = dependencies
        .iter()
        .filter_map(|name| match request.context.variables.get(name) {
            Some(Value::List(values)) => Some((name.clone(), values)),
            _ => None,
        })
        .collect();
    let mut prefix = "__locus_regression_".to_string();
    while request.source.contains(&prefix)
        || request
            .context
            .variables
            .keys()
            .chain(request.context.functions.keys())
            .any(|n| n.starts_with(&prefix))
    {
        prefix.push('_');
    }
    let row_name = format!("{prefix}row");
    let mut replacements = HashMap::new();
    let mut base = request.context.clone();
    for (i, name) in names.iter().enumerate() {
        replacements.insert(name.clone(), format!("{prefix}p{i}"));
    }
    for (i, name) in dependencies.iter().enumerate() {
        if names.contains(name) {
            continue;
        }
        if let Some(value) = request.context.variables.get(name) {
            let alias = format!("{prefix}v{i}");
            base.variables.insert(alias.clone(), value.clone());
            replacements.insert(
                name.clone(),
                if matches!(value, Value::List(_)) {
                    format!("{alias}[{row_name}]")
                } else {
                    alias
                },
            );
        }
    }
    let products = product_names(replacements.keys().cloned(), &request.context);
    base.functions = request
        .context
        .functions
        .iter()
        .map(|(name, f)| {
            let locals = f.parameters.iter().cloned().collect();
            (
                name.clone(),
                FunctionDef {
                    parameters: f.parameters.clone(),
                    body: rewrite_with(&f.body, &replacements, &locals, &products),
                },
            )
        })
        .collect();

    let rewritten = rewrite_with(model, &replacements, &HashSet::new(), &products);
    // A list-valued model (`[a + b, a - b] ~ [3, 1]`) is one observation per
    // element: probe it once, then index it by the row.
    let vector_len = vector_length(&rewritten, model, &names, &replacements, &base, &row_name);
    let rewritten = if vector_len.is_some() {
        format!("(({rewritten})[{row_name}])")
    } else {
        rewritten
    };
    let rewritten = if request.log_mode {
        format!("ln(({rewritten}))")
    } else {
        rewritten
    };
    let rewritten = format!("({rewritten}) with {row_name}=x");
    // A scalar observation repeats against the input lists; with no lists
    // (`3 cos(u) ~ 2`) it is a single observation.
    let start = match &observed {
        Observed::List(values) => values.len(),
        Observed::Scalar(_) if columns.is_empty() => vector_len.unwrap_or(1),
        Observed::Scalar(_) => usize::MAX,
    };
    let len = columns
        .iter()
        .fold(start, |n, (_, values)| n.min(values.len()))
        .min(vector_len.unwrap_or(usize::MAX));
    if len > 10000 {
        return Err("A fit needs between 1 and 10000 rows of data".into());
    }
    let mut row_indices = Vec::new();
    let mut y = Vec::new();
    for row in 0..len {
        let value = match &observed {
            Observed::List(values) => &values[row],
            Observed::Scalar(value) => value,
        };
        let Some(value) = real(value)? else {
            continue;
        };
        let mut defined = true;
        for (_, column) in &columns {
            if real(&column[row])?.is_none() {
                defined = false;
                break;
            }
        }
        if defined {
            if request.log_mode && value <= 0. {
                return Err("Log-mode observations must be positive".into());
            }
            row_indices.push(row + 1);
            y.push(value);
        }
    }
    if y.len() < names.len() {
        if columns.is_empty()
            && let Some(name) = names.iter().find(|name| matches!(name.as_str(), "x" | "y"))
        {
            return Err(not_data(name));
        }
        return Err(format!(
            "Finding {} value{} takes at least as many complete rows of data, and there {} {}",
            names.len(),
            if names.len() == 1 { "" } else { "s" },
            if y.len() == 1 { "is" } else { "are" },
            y.len()
        ));
    }
    let placeholders: Vec<String> = names
        .iter()
        .map(|name| replacements[name].clone())
        .collect();
    for bound in &mut options.bounds {
        bound.name = replacements
            .get(&bound.name)
            .ok_or("Bounds reference an unfitted parameter")?
            .clone();
    }
    let user_initial: Option<Vec<f64>> = (!request.initial.is_empty()).then(|| {
        names
            .iter()
            .map(|name| {
                request
                    .initial
                    .iter()
                    .find(|p| &p.name == name)
                    .map_or(1., |p| p.value)
            })
            .collect()
    });
    let warm: Option<Vec<f64>> = (request.warm_start.len() == names.len())
        .then(|| {
            names
                .iter()
                .map(|name| {
                    request
                        .warm_start
                        .iter()
                        .find(|p| &p.name == name)
                        .map(|p| p.value)
                        .filter(|v| v.is_finite())
                })
                .collect::<Option<Vec<f64>>>()
        })
        .flatten();
    let mut multistarts: Vec<Vec<f64>> = Vec::new();
    for start in &options.multistarts {
        if start.len() != names.len()
            || start.iter().map(|p| &p.name).collect::<HashSet<_>>().len() != names.len()
        {
            return Err("Multistart must contain exactly the fitted parameter names".into());
        }
        multistarts.push(
            names
                .iter()
                .map(|name| {
                    start
                        .iter()
                        .find(|p| &p.name == name)
                        .map(|p| p.value)
                        .ok_or_else(|| "Multistart is missing a fitted parameter".to_string())
                })
                .collect::<Result<_, _>>()?,
        );
    }
    options.multistarts.clear();
    let x: Vec<_> = row_indices.iter().map(|&n| n as f64).collect();
    let objective_y: Vec<_> = y
        .iter()
        .map(|v| if request.log_mode { v.ln() } else { *v })
        .collect();
    let inputs: Vec<(&String, Vec<f64>)> = columns
        .iter()
        .map(|(name, values)| {
            (
                name,
                row_indices
                    .iter()
                    .map(|&r| match &values[r - 1] {
                        Value::Number(n) => *n,
                        _ => f64::NAN,
                    })
                    .collect(),
            )
        })
        .collect();

    let exact = if options.bounds.is_empty() && !request.log_mode {
        linear_fit(&rewritten, &x, &objective_y, &placeholders, &base)
    } else {
        None
    };
    let is_linear = exact.is_some();
    let (fitted, design) = match exact {
        Some((fitted, design)) => (fitted, Some(design)),
        None => {
            add_base_bounds(&rewritten, &placeholders, &mut options);
            let search = Search {
                expression: &rewritten,
                x: &x,
                y: &objective_y,
                names: &placeholders,
                options: &options,
                context: &base,
                span: inputs.first().map_or(x.len() as f64, |(_, v)| span(v)),
                locations: inputs.first().map_or(vec![], |(_, v)| locations(v)),
            };
            (search.run(user_initial, warm, multistarts)?, None)
        }
    };
    let parameters: Vec<_> = names
        .iter()
        .zip(&fitted.parameters)
        .map(|(name, p)| NonlinearParameter {
            name: name.clone(),
            value: p.value,
        })
        .collect();
    let mut context = request.context.clone();
    for p in &parameters {
        context
            .variables
            .insert(p.name.clone(), Value::Number(p.value));
    }
    let mut predictions = vec![None; len];
    let mut residuals = vec![None; len];
    let mut sse = 0.;
    for ((&row, &actual), &prediction) in row_indices.iter().zip(&y).zip(&fitted.predictions) {
        let prediction = if request.log_mode {
            prediction.exp()
        } else {
            prediction
        };
        if !prediction.is_finite() {
            return Err("Regression prediction overflow".into());
        }
        let residual = actual - prediction;
        sse += residual * residual;
        predictions[row - 1] = Some(prediction);
        residuals[row - 1] = Some(residual);
    }
    if !sse.is_finite() {
        return Err("Regression residual overflow".into());
    }
    let correlation_r = design
        .as_deref()
        .and_then(|design| correlation(design, &inputs, &objective_y));
    let export_source = if left_parameters || vector_len.is_some() {
        None
    } else {
        export_latex(original_model, &names, &parameters, &columns)
    };
    let diagnostics = {
        let values: Vec<f64> = parameters.iter().map(|p| p.value).collect();
        let sse_objective: f64 = objective_y
            .iter()
            .zip(&fitted.predictions)
            .map(|(a, b)| (a - b).powi(2))
            .sum();
        crate::diagnostics::numeric_jacobian(&values, |v| {
            crate::nonlinear::predict_expression(&rewritten, &x, &placeholders, v, &base).ok()
        })
        .and_then(|jacobian| {
            crate::diagnostics::parameter_statistics(
                &names,
                &values,
                &jacobian,
                sse_objective,
                fitted.r_squared,
            )
        })
    };
    Ok(RegressionSourceResult {
        parameters,
        predictions,
        residuals,
        row_indices,
        r_squared: fitted.r_squared,
        sum_squared_residuals: sse,
        rmse: (sse / y.len() as f64).sqrt(),
        sample_count: y.len(),
        iterations: fitted.iterations,
        converged: fitted.converged,
        is_linear,
        correlation_r,
        export_source,
        input_variable: match columns.as_slice() {
            [(name, _)] if vector_len.is_none() => Some(name.clone()),
            _ => None,
        },
        diagnostics,
        context,
    })
}

/// Number of elements of a bracketed list literal, `None` for anything else.
fn list_literal_len(source: &str) -> Option<usize> {
    let inner = source.trim().strip_prefix('[')?.strip_suffix(']')?;
    let (mut depth, mut count) = (0i32, 1);
    for c in inner.chars() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => {
                depth -= 1;
                if depth < 0 {
                    return None;
                }
            }
            ',' if depth == 0 => count += 1,
            _ => {}
        }
    }
    (depth == 0 && !inner.trim().is_empty()).then_some(count)
}

fn not_data(name: &str) -> String {
    format!("'{name}' is not a list of data; fit the lists by name, such as y₁ ~ mx₁+b")
}

fn has_free_names(source: &str, context: &Context) -> bool {
    compile(source).is_ok_and(|ast| {
        transitive_dependencies(&ast, context).iter().any(|name| {
            !context.variables.contains_key(name) && !(context.complex_mode && name == "i")
        })
    })
}

/// Length of the list a model returns per row, or `None` for a scalar model.
fn vector_length(
    rewritten: &str,
    model: &str,
    names: &[String],
    replacements: &HashMap<String, String>,
    base: &Context,
    row_name: &str,
) -> Option<usize> {
    let mut probe = base.clone();
    probe.variables.insert(row_name.into(), Value::Number(1.));
    for trial in [1., 0.5, 2.5] {
        for name in names {
            probe
                .variables
                .insert(replacements[name].clone(), Value::Number(trial));
        }
        match crate::expression::evaluate(rewritten, &probe) {
            Ok(Value::List(values)) if !values.is_empty() => return Some(values.len()),
            Ok(Value::Number(_)) => return None,
            _ => {}
        }
    }
    // Every probe was undefined (`[ln(a - 2), b]`): trust the written form.
    list_literal_len(model)
}

fn magnitude(values: &[f64]) -> f64 {
    values.iter().fold(0.0, |m, v| m.max(v.abs()))
}

fn span(values: &[f64]) -> f64 {
    let (lo, hi) = values
        .iter()
        .filter(|v| v.is_finite())
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
            (lo.min(*v), hi.max(*v))
        });
    if hi > lo { hi - lo } else { 1. }
}

fn locations(values: &[f64]) -> Vec<f64> {
    let mut sorted: Vec<f64> = values.iter().copied().filter(|v| v.is_finite()).collect();
    sorted.sort_by(f64::total_cmp);
    let (Some(&lo), Some(&hi)) = (sorted.first(), sorted.last()) else {
        return vec![];
    };
    let mean = sorted.iter().sum::<f64>() / sorted.len() as f64;
    vec![lo, hi, mean, sorted[sorted.len() / 2]]
}

fn norm(values: &[f64]) -> f64 {
    values.iter().map(|v| v * v).sum::<f64>().sqrt()
}

fn parameter_list(names: &[String], values: &[f64]) -> Vec<NonlinearParameter> {
    names
        .iter()
        .zip(values)
        .map(|(name, value)| NonlinearParameter {
            name: name.clone(),
            value: *value,
        })
        .collect()
}

/// Least squares by Gram-Schmidt with one reorthogonalization pass. `None` when
/// the columns are (numerically) dependent, so the caller can fall back.
fn least_squares(columns: &[Vec<f64>], target: &[f64], dependent: f64) -> Option<Vec<f64>> {
    let m = columns.len();
    let mut q: Vec<Vec<f64>> = columns.to_vec();
    let mut r = vec![vec![0.0; m]; m];
    for j in 0..m {
        let original = norm(&q[j]);
        if !original.is_finite() || original == 0. {
            return None;
        }
        for _ in 0..2 {
            for k in 0..j {
                let dot: f64 = q[k].iter().zip(&q[j]).map(|(a, b)| a * b).sum();
                r[k][j] += dot;
                let (previous, current) = q.split_at_mut(j);
                for (qj, qk) in current[0].iter_mut().zip(&previous[k]) {
                    *qj -= dot * qk;
                }
            }
        }
        let remaining = norm(&q[j]);
        if remaining.is_nan() || remaining <= dependent * original {
            return None;
        }
        r[j][j] = remaining;
        for value in &mut q[j] {
            *value /= remaining;
        }
    }
    let mut rhs: Vec<f64> = q
        .iter()
        .map(|column| column.iter().zip(target).map(|(a, b)| a * b).sum())
        .collect();
    for i in (0..m).rev() {
        for j in i + 1..m {
            rhs[i] -= r[i][j] * rhs[j];
        }
        rhs[i] /= r[i][i];
    }
    rhs.iter().all(|v| v.is_finite()).then_some(rhs)
}

fn finish(
    expression: &str,
    names: &[String],
    values: Vec<f64>,
    predictions: Vec<f64>,
    y: &[f64],
    iterations: usize,
    converged: bool,
) -> nonlinear::NonlinearRegressionResult {
    let residuals: Vec<f64> = y.iter().zip(&predictions).map(|(a, b)| a - b).collect();
    let (r_squared, rmse, sse) = crate::regression::fit_metrics(y, &residuals);
    nonlinear::NonlinearRegressionResult {
        expression: expression.to_string(),
        parameters: parameter_list(names, &values),
        predictions,
        residuals,
        r_squared,
        sum_squared_residuals: sse,
        rmse,
        sample_count: y.len(),
        iterations,
        converged,
    }
}

/// Solves models that are linear in every parameter exactly.
#[allow(clippy::type_complexity)]
fn linear_fit(
    expression: &str,
    x: &[f64],
    y: &[f64],
    names: &[String],
    context: &Context,
) -> Option<(nonlinear::NonlinearRegressionResult, Vec<Vec<f64>>)> {
    let p = names.len();
    let eval =
        |values: &[f64]| nonlinear::predict_expression(expression, x, names, values, context).ok();
    let offset = eval(&vec![0.; p])?;
    let slack = 1e-14 * magnitude(y);
    let mut design = Vec::with_capacity(p);
    for i in 0..p {
        let mut at = vec![0.; p];
        at[i] = 1.;
        let one = eval(&at)?;
        at[i] = 2.;
        let two = eval(&at)?;
        for r in 0..x.len() {
            let scale = offset[r].abs().max(one[r].abs()).max(two[r].abs());
            if (two[r] - (2. * one[r] - offset[r])).abs() > 1e-9 * scale + slack {
                return None;
            }
        }
        design.push(
            one.iter()
                .zip(&offset)
                .map(|(a, b)| a - b)
                .collect::<Vec<f64>>(),
        );
    }
    const COEFFICIENTS: [f64; 5] = [0.7, -1.3, 0.45, 2.1, -0.85];
    for shift in [0, 2] {
        let at: Vec<f64> = (0..p)
            .map(|i| COEFFICIENTS[(i + shift) % COEFFICIENTS.len()])
            .collect();
        let actual = eval(&at)?;
        for r in 0..x.len() {
            let expected = offset[r]
                + at.iter()
                    .zip(&design)
                    .map(|(c, col)| c * col[r])
                    .sum::<f64>();
            // The terms can cancel, so they set the size of the rounding error.
            let terms: f64 = at.iter().zip(&design).map(|(c, col)| (c * col[r]).abs()).sum();
            let scale = actual[r].abs().max(offset[r].abs() + terms);
            if (actual[r] - expected).abs() > 1e-9 * scale + slack {
                return None;
            }
        }
    }
    let target: Vec<f64> = y.iter().zip(&offset).map(|(a, b)| a - b).collect();
    // Powers of an uncentred input (years, timestamps) are nearly dependent but
    // still determine the fit; only rounding-level remainders are rejected.
    let values = least_squares(&design, &target, 1e-14)?;
    let predictions = eval(&values)?;
    Some((
        finish(expression, names, values, predictions, y, 0, true),
        design,
    ))
}

/// Pearson r for fits of the form `m g(input) + b` where `g` is proportional to
/// the single input list. `design` holds each parameter's model column.
fn correlation(design: &[Vec<f64>], inputs: &[(&String, Vec<f64>)], y: &[f64]) -> Option<f64> {
    let [(_, input)] = inputs else { return None };
    let [first, second] = design else { return None };
    let constant = |c: &[f64]| {
        c.iter()
            .all(|v| (v - c[0]).abs() <= 1e-12 * c[0].abs())
    };
    let varying = match (constant(first), constant(second)) {
        (true, false) => second,
        (false, true) => first,
        _ => return None,
    };
    let pearson = |a: &[f64], b: &[f64]| {
        let n = a.len() as f64;
        let (ma, mb) = (a.iter().sum::<f64>() / n, b.iter().sum::<f64>() / n);
        let cov: f64 = a.iter().zip(b).map(|(u, v)| (u - ma) * (v - mb)).sum();
        let (va, vb): (f64, f64) = (
            a.iter().map(|u| (u - ma).powi(2)).sum(),
            b.iter().map(|v| (v - mb).powi(2)).sum(),
        );
        (va > 0. && vb > 0.).then(|| cov / (va * vb).sqrt())
    };
    if pearson(varying, input)?.abs() < 1. - 1e-9 {
        return None;
    }
    pearson(input, y).filter(|r| r.is_finite())
}

/// A fitted parameter used as the base of `^` with a non-numeric exponent
/// (`a b^x`) is kept positive, since a negative base is not real-valued.
fn add_base_bounds(expression: &str, names: &[String], options: &mut NonlinearFitOptions) {
    const FLOOR: f64 = 1e-9;
    for name in names {
        let mut from = 0;
        let mut is_base = false;
        while let Some(found) = expression[from..].find(name.as_str()) {
            let at = from + found;
            let end = at + name.len();
            from = end;
            let boundary =
                |c: Option<char>| !c.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
            if !boundary(expression[..at].chars().next_back())
                || !boundary(expression[end..].chars().next())
            {
                continue;
            }
            let rest = expression[end..].trim_start();
            if let Some(exponent) = rest.strip_prefix('^') {
                let exponent = exponent.trim_start();
                let numeric = exponent
                    .trim_start_matches('-')
                    .chars()
                    .take_while(|c| c.is_ascii_digit() || *c == '.')
                    .count();
                let literal = exponent.trim_start_matches('-');
                let follows = literal[numeric..].chars().next();
                if numeric == 0
                    || follows.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '(')
                {
                    is_base = true;
                }
            }
        }
        if !is_base {
            continue;
        }
        match options.bounds.iter_mut().find(|bound| &bound.name == name) {
            Some(bound) => bound.lower = Some(bound.lower.map_or(FLOOR, |l| l.max(FLOOR))),
            None => options.bounds.push(nonlinear::NonlinearParameterBounds {
                name: name.clone(),
                lower: Some(FLOOR),
                upper: None,
            }),
        }
    }
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }
}

struct Search<'a> {
    expression: &'a str,
    x: &'a [f64],
    y: &'a [f64],
    names: &'a [String],
    options: &'a NonlinearFitOptions,
    context: &'a Context,
    /// Range of the (first) input list; sets the scale of frequency-like starts.
    span: f64,
    /// Min, max, mean and median of the (first) input list: starts for
    /// location-like parameters (a logistic midpoint, a Gaussian centre, a breakpoint).
    locations: Vec<f64>,
}

impl Search<'_> {
    fn single(
        &self,
        start: &[f64],
        iterations: usize,
    ) -> Result<nonlinear::NonlinearRegressionResult, String> {
        let options = NonlinearFitOptions {
            bounds: self.options.bounds.clone(),
            multistarts: Vec::new(),
            max_iterations: iterations,
        };
        nonlinear::fit_nonlinear_with_context(
            self.expression,
            self.x,
            self.y,
            &parameter_list(self.names, start),
            &options,
            self.context,
        )
        .map_err(|e| e.to_string())
    }

    /// A sum of squared residuals this small, for data of this size, is an exact fit.
    fn exact_sse(&self) -> f64 {
        1e-24 * self.y.iter().map(|v| v * v).sum::<f64>()
    }

    fn bound(&self, index: usize) -> (Option<f64>, Option<f64>) {
        self.options
            .bounds
            .iter()
            .find(|b| b.name == self.names[index])
            .map_or((None, None), |b| (b.lower, b.upper))
    }

    fn clamp(&self, index: usize, value: f64) -> f64 {
        let (lower, upper) = self.bound(index);
        let value = lower.map_or(value, |l| value.max(l));
        upper.map_or(value, |u| value.min(u))
    }

    /// Desmos-like starts: values in roughly [-5000, 5000] with most of the
    /// mass near 0, mixed with scales read off the data.
    fn starts(&self, count: usize) -> Vec<Vec<f64>> {
        let n = self.y.len() as f64;
        let (lo, hi) = self
            .y
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), v| {
                (l.min(*v), h.max(*v))
            });
        let mean = self.y.iter().sum::<f64>() / n;
        let range = (hi - lo).max(1e-9);
        let tau = std::f64::consts::TAU;
        let mut pool = vec![
            1.,
            0.5,
            2.,
            0.1,
            10.,
            mean,
            range / 2.,
            range,
            lo,
            hi,
            self.y[0],
            1. / self.span,
            tau / self.span,
            0.5 * tau / self.span,
            2. * tau / self.span,
            3. * tau / self.span,
            std::f64::consts::PI / self.span,
        ];
        pool.extend(&self.locations);
        pool.retain(|v| v.is_finite());
        let mut rng = Rng(0x10C0_5EED ^ ((self.names.len() as u64) << 32) ^ self.y.len() as u64);
        let pick = |rng: &mut Rng| pool[(rng.next() * pool.len() as f64) as usize % pool.len()];
        (0..count)
            .map(|_| {
                (0..self.names.len())
                    .map(|j| {
                        let value = match self.bound(j) {
                            // Both ends known: sample inside, or reuse a data scale.
                            (Some(lower), Some(upper)) if rng.next() < 0.5 => {
                                lower + (upper - lower) * rng.next()
                            }
                            (Some(_), Some(_)) => pick(&mut rng),
                            _ if rng.next() < 0.5 => {
                                let scale = pick(&mut rng);
                                if rng.next() < 0.3 { -scale } else { scale }
                            }
                            // Log-uniform magnitude in [0.01, ~5000]: most mass near 0.
                            _ => {
                                let sign = if rng.next() < 0.5 { -1. } else { 1. };
                                sign * 10f64.powf(-2. + 5.7 * rng.next())
                            }
                        };
                        self.clamp(j, value)
                    })
                    .collect()
            })
            .collect()
    }

    /// Replaces the parameters the model is affine in (`L` in a logistic, `A` and `k` in a damped cosine) by
    /// their exact least-squares values given the others.
    fn project(&self, start: &[f64]) -> Vec<f64> {
        let p = start.len();
        let eval = |values: &[f64]| {
            nonlinear::predict_expression(self.expression, self.x, self.names, values, self.context)
                .ok()
                .filter(|v| v.iter().all(|n| n.is_finite()))
        };
        if eval(start).is_none() {
            return start.to_vec();
        }
        let slack = magnitude(self.y);
        let close = |a: f64, b: f64| (a - b).abs() <= 1e-9 * (slack + a.abs().max(b.abs()));
        let mut affine = Vec::new();
        for j in 0..p {
            let at = |v: f64| {
                let mut values = start.to_vec();
                values[j] = v;
                eval(&values)
            };
            let (Some(zero), Some(one), Some(two)) = (at(0.), at(1.), at(2.)) else {
                continue;
            };
            if (0..self.x.len()).all(|r| close(two[r], 2. * one[r] - zero[r])) {
                affine.push(j);
            }
        }
        if affine.is_empty() {
            return start.to_vec();
        }
        let mut base = start.to_vec();
        for &j in &affine {
            base[j] = 0.;
        }
        let (Some(zero), columns) = (
            eval(&base),
            affine
                .iter()
                .map(|&j| {
                    let mut values = base.clone();
                    values[j] = 1.;
                    eval(&values)
                })
                .collect::<Vec<_>>(),
        ) else {
            return start.to_vec();
        };
        let Some(columns): Option<Vec<Vec<f64>>> = columns
            .into_iter()
            .map(|c| c.map(|c| c.iter().zip(&zero).map(|(a, b)| a - b).collect()))
            .collect()
        else {
            return start.to_vec();
        };
        let target: Vec<f64> = self.y.iter().zip(&zero).map(|(a, b)| a - b).collect();
        let Some(values) = least_squares(&columns, &target, 1e-10) else {
            return start.to_vec();
        };
        // The affine parameters must also be jointly affine (`a*b` is not).
        let mut joint = base.clone();
        for (&j, v) in affine.iter().zip(&values) {
            joint[j] = *v;
        }
        let expected: Vec<f64> = (0..self.x.len())
            .map(|r| {
                zero[r]
                    + columns
                        .iter()
                        .zip(&values)
                        .map(|(c, v)| c[r] * v)
                        .sum::<f64>()
            })
            .collect();
        match eval(&joint) {
            Some(actual) if actual.iter().zip(&expected).all(|(a, b)| close(*a, *b)) => {
                let (lo, hi) = self
                    .y
                    .iter()
                    .fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), v| {
                        (l.min(*v), h.max(*v))
                    });
                let mut out = start.to_vec();
                for ((&j, v), column) in affine.iter().zip(&values).zip(&columns) {
                    // A factor projected to ~0 (`a` in `a sin(b x)` at a wrong `b`)
                    // would zero the gradient of the others; keep the original start.
                    let reach = column.iter().fold(0f64, |m, c| m.max(c.abs())) * v.abs();
                    if reach >= 0.01 * (hi - lo) {
                        out[j] = self.clamp(j, *v);
                    }
                }
                out
            }
            _ => start.to_vec(),
        }
    }

    fn better(
        &self,
        a: &nonlinear::NonlinearRegressionResult,
        b: &nonlinear::NonlinearRegressionResult,
    ) -> bool {
        let (sa, sb) = (a.sum_squared_residuals, b.sum_squared_residuals);
        if (sa - sb).abs() <= 1e-7 * sa.max(sb) + self.exact_sse() {
            // Same error: a converged answer, then small parameters, win.
            if a.converged != b.converged {
                return a.converged;
            }
            // Equivalent fits (e.g. sin(b x) with b or b + 2 pi / dx): prefer
            // the smaller parameters, which biases trig models to low frequency.
            let size = |r: &nonlinear::NonlinearRegressionResult| {
                norm(&r.parameters.iter().map(|p| p.value).collect::<Vec<_>>())
            };
            return size(a) < size(b);
        }
        sa < sb
    }

    /// Keeps `candidate` if it beats `best`; a failed start only records why.
    fn consider(
        &self,
        candidate: Result<nonlinear::NonlinearRegressionResult, String>,
        best: &mut Option<nonlinear::NonlinearRegressionResult>,
        error: &mut Option<String>,
    ) {
        match candidate {
            Ok(c) => {
                if best.as_ref().is_none_or(|b| self.better(&c, b)) {
                    *best = Some(c);
                }
            }
            Err(e) => *error = Some(e),
        }
    }

    fn run(
        &self,
        explicit: Option<Vec<f64>>,
        warm: Option<Vec<f64>>,
        extra: Vec<Vec<f64>>,
    ) -> Result<nonlinear::NonlinearRegressionResult, String> {
        let full = self.options.max_iterations;
        let mut best: Option<nonlinear::NonlinearRegressionResult> = None;
        let mut error: Option<String> = None;
        // A start the caller chose (or last time's answer) is honoured first.
        let lead = match (&explicit, &warm) {
            (Some(start), _) => {
                let mut options = self.options.clone();
                options.multistarts = extra
                    .iter()
                    .map(|s| parameter_list(self.names, s))
                    .collect();
                Some(
                    nonlinear::fit_nonlinear_with_context(
                        self.expression,
                        self.x,
                        self.y,
                        &parameter_list(self.names, start),
                        &options,
                        self.context,
                    )
                    .map_err(|e| e.to_string()),
                )
            }
            (None, Some(start)) => Some(self.single(start, full)),
            _ => None,
        };
        if let Some(lead) = lead {
            self.consider(lead, &mut best, &mut error);
            if best.as_ref().is_some_and(|b| b.converged) {
                return Ok(best.unwrap());
            }
        }
        let p = self.names.len();
        let budget = 250_000 / (self.y.len() * (2 * p + 1) * 20).max(1);
        let mut starts = vec![vec![1.; p]];
        if explicit.is_none() {
            starts.extend(extra);
        }
        starts.extend(self.starts(budget.clamp(4, 16)));
        let mut trials = Vec::new();
        for start in starts {
            let start: Vec<f64> = start
                .iter()
                .enumerate()
                .map(|(j, v)| self.clamp(j, *v))
                .collect();
            let start = self.project(&start);
            match self.single(&start, 20) {
                // An exact fit is final; ties between equivalent exact fits are
                // broken by `better` (smallest parameters), not by start order.
                Ok(result) if result.sum_squared_residuals <= self.exact_sse() => {
                    self.consider(Ok(result), &mut best, &mut error)
                }
                Ok(result) => trials.push(result),
                Err(e) => error = Some(e),
            }
        }
        trials.sort_by(|a, b| a.sum_squared_residuals.total_cmp(&b.sum_squared_residuals));
        let mut refined: Vec<Vec<f64>> = Vec::new();
        for trial in trials {
            let values: Vec<f64> = trial.parameters.iter().map(|p| p.value).collect();
            if refined.iter().any(|r| {
                r.iter()
                    .zip(&values)
                    .all(|(a, b)| (a - b).abs() <= 1e-6 * (1. + a.abs().max(b.abs())))
            }) {
                continue;
            }
            if refined.len() < 3 {
                refined.push(values.clone());
                self.consider(self.single(&values, full), &mut best, &mut error);
            }
            self.consider(Ok(trial), &mut best, &mut error);
        }
        best.ok_or_else(|| error.unwrap_or_else(|| "Regression could not be fitted".into()))
    }
}

fn mentions(source: &str, name: &str) -> bool {
    let probe = HashMap::from([(name.to_string(), "\u{1}".to_string())]);
    rewrite(source, &probe, &HashSet::new()).contains('\u{1}')
}

fn export_latex(
    model: &str,
    names: &[String],
    parameters: &[NonlinearParameter],
    columns: &[(String, &Vec<Value>)],
) -> Option<String> {
    let mut replacements: HashMap<String, String> = names
        .iter()
        .zip(parameters)
        .map(|(name, p)| (name.clone(), number_source(p.value)))
        .collect();
    match columns {
        [] => {}
        [(name, _)] if mentions(model, name) => {
            replacements.insert(name.clone(), "x".into());
        }
        _ => return None,
    }
    if parameters.iter().any(|p| !p.value.is_finite()) {
        return None;
    }
    let products: HashSet<String> = replacements
        .keys()
        .filter(|n| !crate::expression::is_reserved_call(n))
        .cloned()
        .collect();
    Some(source_to_latex(&rewrite_with(
        model,
        &replacements,
        &HashSet::new(),
        &products,
    )))
}

fn number_source(value: f64) -> String {
    let text = format!("{value:.10e}");
    let rounded: f64 = text.parse().unwrap_or(value);
    let exponent = rounded.abs().log10().floor();
    let out = if rounded == 0. || (-4. ..=12.).contains(&exponent) {
        format!("{rounded}")
    } else {
        let mantissa = rounded / 10f64.powf(exponent);
        let mantissa = format!("{mantissa:.10}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string();
        if mantissa == "1" {
            format!("10^({exponent})")
        } else {
            format!("{mantissa}*10^({exponent})")
        }
    };
    if rounded < 0. {
        format!("({out})")
    } else {
        out
    }
}

const LATEX_FUNCTIONS: &[&str] = &[
    "sin", "cos", "tan", "sec", "csc", "cot", "sinh", "cosh", "tanh", "arcsin", "arccos", "arctan",
    "ln", "log", "exp",
];

/// Turns the engine's plain syntax (`2*e^(1.5*x)+sin(x)`) back into editor
/// LaTeX. Handles only what the engine's own `to_source` emits.
fn source_to_latex(source: &str) -> String {
    /// Index of the `)` matching the `(` at `open`.
    fn close_of(chars: &[char], open: usize) -> Option<usize> {
        let mut depth = 0;
        for (k, c) in chars.iter().enumerate().skip(open) {
            match c {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(k);
                    }
                }
                _ => {}
            }
        }
        None
    }
    /// `(A)/(B)` as the engine writes `\frac{A}{B}`: the numerator and denominator.
    fn frac_parts(inner: &[char]) -> Option<(&[char], &[char])> {
        let end = close_of(inner, 0).filter(|_| inner.first() == Some(&'('))?;
        let last = inner.len() - 1;
        (inner.get(end + 1) == Some(&'/')
            && inner.get(end + 2) == Some(&'(')
            && close_of(inner, end + 2) == Some(last))
        .then(|| (&inner[1..end], &inner[end + 3..last]))
    }
    /// `-1.5` (digits only after the sign): the body of a parenthesised negative number.
    fn signed_literal(inner: &[char]) -> Option<String> {
        let digits = inner.strip_prefix(&['-'])?;
        (!digits.is_empty() && digits.iter().all(|c| c.is_ascii_digit() || *c == '.'))
            .then(|| digits.iter().collect())
    }
    fn group(inner: &[char]) -> String {
        match frac_parts(inner) {
            Some((n, d)) => format!("\\frac{{{}}}{{{}}}", convert(n), convert(d)),
            None => convert(inner),
        }
    }
    fn atom(chars: &[char], i: &mut usize) -> String {
        let mut sign = String::new();
        if chars.get(*i) == Some(&'-') {
            sign.push('-');
            *i += 1;
        }
        let body = match chars.get(*i) {
            Some('(') => {
                let start = *i + 1;
                let mut depth = 0;
                let mut end = start;
                for (k, c) in chars.iter().enumerate().skip(*i) {
                    match c {
                        '(' => depth += 1,
                        ')' => {
                            depth -= 1;
                            if depth == 0 {
                                end = k;
                                break;
                            }
                        }
                        _ => {}
                    }
                }
                *i = end + 1;
                group(&chars[start..end])
            }
            Some(c) if c.is_ascii_digit() || *c == '.' => {
                let start = *i;
                while chars
                    .get(*i)
                    .is_some_and(|c| c.is_ascii_digit() || *c == '.')
                {
                    *i += 1;
                }
                chars[start..*i].iter().collect()
            }
            _ => {
                let start = *i;
                while chars
                    .get(*i)
                    .is_some_and(|c| c.is_ascii_alphanumeric() || *c == '_')
                {
                    *i += 1;
                }
                subscript(&chars[start..*i].iter().collect::<String>())
            }
        };
        sign + &body
    }
    fn subscript(name: &str) -> String {
        match name.split_once('_') {
            Some((base, sub)) if !sub.is_empty() => format!("{base}_{{{sub}}}"),
            _ => name.to_string(),
        }
    }
    fn convert(chars: &[char]) -> String {
        let mut out = String::new();
        let mut i = 0;
        while i < chars.len() {
            let c = chars[i];
            if c.is_ascii_alphabetic() || c == '_' {
                let start = i;
                while chars
                    .get(i)
                    .is_some_and(|c| c.is_ascii_alphanumeric() || *c == '_')
                {
                    i += 1;
                }
                let name: String = chars[start..i].iter().collect();
                // The engine writes `sin (x)`; look past the space for the call.
                let mut call = i;
                while chars.get(call).is_some_and(|c| c.is_whitespace()) {
                    call += 1;
                }
                if chars.get(call) == Some(&'(') && name == "sqrt" {
                    i = call;
                    let inner = atom(chars, &mut i);
                    out += &format!("\\sqrt{{{inner}}}");
                } else if chars.get(call) == Some(&'(') && LATEX_FUNCTIONS.contains(&name.as_str())
                {
                    out += &format!("\\{name}");
                    i = call;
                } else {
                    out += &subscript(&name);
                }
            } else if c.is_ascii_digit() || c == '.' {
                let start = i;
                while chars
                    .get(i)
                    .is_some_and(|c| c.is_ascii_digit() || *c == '.')
                {
                    i += 1;
                }
                out.extend(&chars[start..i]);
            } else if c == '^' {
                i += 1;
                out += &format!("^{{{}}}", atom(chars, &mut i));
            } else if c.is_whitespace() {
                // Spacing carries no meaning in math mode; implicit products stay adjacent.
                i += 1;
            } else if let (true, Some(end)) = (c == '(', close_of(chars, i)) {
                let inner = &chars[i + 1..end];
                let mut after = end + 1;
                while chars.get(after).is_some_and(|c| c.is_whitespace()) {
                    after += 1;
                }
                let powered = chars.get(after) == Some(&'^');
                i = end + 1;
                match signed_literal(inner) {
                    // `a+(-3)` reads `a-3`; `(-3)^2` and `2*(-3)` keep their parentheses.
                    Some(n) if !powered && out.ends_with('+') => {
                        out.pop();
                        out += &format!("-{n}");
                    }
                    Some(n) if !powered && out.ends_with('-') => {
                        out.pop();
                        out += &format!("+{n}");
                    }
                    Some(n) if !powered && (out.is_empty() || out.ends_with(['{', '('])) => {
                        out += &format!("-{n}");
                    }
                    _ => match frac_parts(inner) {
                        Some(_) if !powered => out += &group(inner),
                        _ => out += &format!("\\left({}\\right)", group(inner)),
                    },
                }
            } else {
                match c {
                    '*' => out += "\\cdot ",
                    other => out.push(other),
                }
                i += 1;
            }
        }
        out
    }
    let mut chars: Vec<char> = source.chars().collect();
    // A model that is one parenthesised group needs no outer parentheses.
    while chars.first() == Some(&'(')
        && close_of(&chars, 0) == Some(chars.len() - 1)
        && frac_parts(&chars).is_none()
    {
        chars = chars[1..chars.len() - 1].to_vec();
    }
    group(&chars)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn numbers(v: &[Option<f64>]) -> Value {
        Value::List(
            v.iter()
                .map(|n| n.map_or(Value::Undefined, Value::Number))
                .collect(),
        )
    }
    #[test]
    fn rewriting_preserves_numeric_tokens_and_function_names() {
        let replacements = HashMap::from([
            ("e3".into(), "parameter".into()),
            ("f".into(), "coefficient".into()),
        ]);
        assert_eq!(
            rewrite("1e3 + .2E-3*e3 + f(x) + f", &replacements, &HashSet::new()),
            "1e3 + .2E-3*parameter + f(x) + coefficient"
        );
    }
    #[test]
    fn fits_source_and_keeps_missing_rows() {
        let context = Context {
            variables: crate::expression::Variables::from([
                ("x_1".into(), numbers(&[Some(0.), None, Some(1.), Some(2.)])),
                (
                    "y_1".into(),
                    numbers(&[Some(1.), Some(100.), Some(3.), Some(5.)]),
                ),
            ]),
            ..Default::default()
        };
        let r = fit(&RegressionSourceRequest {
            source: "y_1~m*x_1+b".into(),
            context,
            initial: vec![],
            options: Default::default(),
            log_mode: false,
            warm_start: vec![],
        })
        .unwrap();
        assert_eq!(r.row_indices, vec![1, 3, 4]);
        assert!(r.predictions[1].is_none());
        assert!((r.context.variables["m"].as_number().unwrap() - 2.).abs() < 1e-6);
        assert!(r.r_squared > 0.999999);
    }
    #[test]
    fn function_globals_multi_predictors_and_column_named_x() {
        let context = Context {
            variables: crate::expression::Variables::from([
                (
                    "x".into(),
                    numbers(&[Some(0.), Some(1.), Some(2.), Some(3.)]),
                ),
                (
                    "z".into(),
                    numbers(&[Some(0.), Some(1.), Some(4.), Some(9.)]),
                ),
                (
                    "y".into(),
                    numbers(&[Some(1.), Some(6.), Some(17.), Some(34.)]),
                ),
            ]),
            functions: crate::expression::SharedMap::from([(
                "f".into(),
                FunctionDef {
                    parameters: vec!["x".into()],
                    body: "m*x+n*z+b".into(),
                },
            )]),
            ..Default::default()
        };
        let r = fit(&RegressionSourceRequest {
            source: "y~f(x)".into(),
            context,
            initial: vec![],
            options: Default::default(),
            log_mode: false,
            warm_start: vec![],
        })
        .unwrap();
        assert!((r.context.variables["m"].as_number().unwrap() - 2.).abs() < 1e-5);
        assert!((r.context.variables["n"].as_number().unwrap() - 3.).abs() < 1e-5);
        assert!((r.context.variables["b"].as_number().unwrap() - 1.).abs() < 1e-5);
    }

    #[test]
    fn inline_brace_restrictions_are_applied_to_the_fit() {
        let context = Context {
            variables: crate::expression::Variables::from([
                ("x".into(), numbers(&[Some(1.), Some(2.), Some(3.)])),
                ("y".into(), numbers(&[Some(4.), Some(8.), Some(12.)])),
            ]),
            ..Default::default()
        };
        let result = fit(&RegressionSourceRequest {
            source: "y~a*x {1<a<3}".into(),
            context,
            initial: vec![NonlinearParameter {
                name: "a".into(),
                value: 2.0,
            }],
            options: Default::default(),
            log_mode: false,
            warm_start: vec![],
        })
        .unwrap();
        assert!(result.parameters[0].value <= 3.0);
        assert!((result.parameters[0].value - 3.0).abs() < 1e-5);
    }

    #[test]
    fn rejects_empty_or_unfitted_restrictions() {
        let context = Context {
            variables: crate::expression::Variables::from([
                ("x".into(), numbers(&[Some(1.), Some(2.)])),
                ("y".into(), numbers(&[Some(1.), Some(2.)])),
            ]),
            ..Default::default()
        };
        let request = |source: &str| RegressionSourceRequest {
            source: source.into(),
            context: context.clone(),
            initial: vec![NonlinearParameter {
                name: "a".into(),
                value: 1.0,
            }],
            options: Default::default(),
            log_mode: false,
            warm_start: vec![],
        };
        assert!(fit(&request("y~a*x {2<a<1}")).is_err());
        assert!(fit(&request("y~a*x {0<b<1}")).is_err());
    }

    fn data(x: &[f64], y: &[f64]) -> Context {
        let list = |v: &[f64]| Value::List(v.iter().map(|n| Value::Number(*n)).collect());
        Context {
            variables: crate::expression::Variables::from([("x_1".into(), list(x)), ("y_1".into(), list(y))]),
            ..Default::default()
        }
    }
    fn request(source: &str, context: Context) -> RegressionSourceRequest {
        RegressionSourceRequest {
            source: source.into(),
            context,
            initial: vec![],
            options: Default::default(),
            log_mode: false,
            warm_start: vec![],
        }
    }
    fn value(result: &RegressionSourceResult, name: &str) -> f64 {
        result
            .parameters
            .iter()
            .find(|p| p.name == name)
            .unwrap()
            .value
    }

    #[test]
    fn linear_in_parameters_models_are_solved_exactly() {
        let x: Vec<f64> = (0..8).map(f64::from).collect();
        let y: Vec<f64> = x.iter().map(|v| 2. * v * v - 3. * v + 5.).collect();
        let fit = fit(&request("y_1 ~ a*x_1^2 + b*x_1 + c", data(&x, &y))).unwrap();
        assert!(fit.is_linear && fit.converged && fit.iterations == 0);
        assert!((value(&fit, "a") - 2.).abs() < 1e-9);
        assert!((value(&fit, "b") + 3.).abs() < 1e-9);
        assert!((value(&fit, "c") - 5.).abs() < 1e-9);
        assert!(fit.correlation_r.is_none());
        // Linear in a, b even though the model is not a polynomial in x.
        let y: Vec<f64> = x.iter().map(|v| 4. * v.sin() - 2.).collect();
        let fit = super::fit(&request("y_1 ~ a*sin(x_1) + b", data(&x, &y))).unwrap();
        assert!(fit.is_linear);
        assert!((value(&fit, "a") - 4.).abs() < 1e-9);
    }

    #[test]
    fn nonlinear_models_are_not_mistaken_for_linear() {
        let x: Vec<f64> = (1..8).map(f64::from).collect();
        let y: Vec<f64> = x.iter().map(|v| 2. * v.powf(1.5)).collect();
        for source in [
            "y_1 ~ a*x_1^b",
            "y_1 ~ a*sin(b*x_1)",
            "y_1 ~ a/b*x_1",
            "y_1 ~ a*b*x_1",
        ] {
            assert!(
                !super::fit(&request(source, data(&x, &y))).is_ok_and(|f| f.is_linear),
                "{source}"
            );
        }
    }

    #[test]
    fn uncentred_polynomials_are_solved_accurately() {
        let steps: Vec<f64> = (0..12).map(f64::from).collect();
        let months: Vec<f64> = steps.iter().map(|i| 2020.0 + i / 12.0).collect();
        let cubic: Vec<f64> = months.iter().map(|x| (x - 2020.0).powi(3) + 1.0).collect();
        let fitted = fit(&request(
            "y_1 ~ a x_1^3 + b x_1^2 + c x_1 + d",
            data(&months, &cubic),
        ))
        .unwrap();
        assert!(fitted.is_linear && fitted.r_squared > 0.999, "{}", fitted.r_squared);
        let stamps: Vec<f64> = steps.iter().map(|i| 1.7e12 + i).collect();
        let fitted = fit(&request("y_1 ~ m x_1 + b", data(&stamps, &steps))).unwrap();
        assert!((value(&fitted, "m") - 1.0).abs() < 1e-6, "{}", value(&fitted, "m"));
        let offset: Vec<f64> = steps.iter().map(|i| 200000.0 + i).collect();
        let square: Vec<f64> = steps.iter().map(|i| i * i).collect();
        let fitted = fit(&request("y_1 ~ a x_1^2 + b x_1 + c", data(&offset, &square))).unwrap();
        assert!((value(&fitted, "a") - 1.0).abs() < 1e-3, "{}", value(&fitted, "a"));
    }

    #[test]
    fn small_magnitude_data_is_fitted_like_any_other() {
        let x = [1.0, 2.0, 3.0, 4.0, 5.0];
        let tiny: Vec<f64> = x.iter().map(|x: &f64| 3e-12 * (0.5 * x).exp()).collect();
        let fitted = fit(&request("y_1 ~ a e^(b x_1)", data(&x, &tiny))).unwrap();
        assert!((value(&fitted, "a") / 3e-12 - 1.0).abs() < 1e-5, "{}", value(&fitted, "a"));
        assert!((value(&fitted, "b") - 0.5).abs() < 1e-5, "{}", value(&fitted, "b"));
        for scale in [1e-6, 1e-8, 1e-10] {
            let input = x.map(|x| x * scale);
            let output = input.map(|x| 9.0 * x);
            let fitted = fit(&request("y_1 ~ a^2 x_1", data(&input, &output))).unwrap();
            assert!(!fitted.is_linear);
            assert!(
                (value(&fitted, "a").abs() - 3.0).abs() < 1e-5,
                "{scale}: {}",
                value(&fitted, "a")
            );
        }
    }

    #[test]
    fn simple_linear_fits_report_pearson_r() {
        let x = [0., 1., 2., 3., 4.];
        let y = [1.1, 2.9, 5.2, 7.1, 8.8];
        let fit = super::fit(&request("y_1 ~ m*x_1 + b", data(&x, &y))).unwrap();
        let r = fit.correlation_r.unwrap();
        assert!(r > 0.99 && (r * r - fit.r_squared).abs() < 1e-9);
        let down: Vec<f64> = y.iter().map(|v| -v).collect();
        assert!(
            super::fit(&request("y_1 ~ b + m*x_1", data(&x, &down)))
                .unwrap()
                .correlation_r
                .unwrap()
                < -0.99
        );
    }

    #[test]
    fn multiple_input_columns_are_solved_exactly() {
        let context = Context {
            variables: crate::expression::Variables::from([
                (
                    "x_1".into(),
                    numbers(&[Some(0.), Some(1.), Some(2.), Some(3.), Some(4.)]),
                ),
                (
                    "z_1".into(),
                    numbers(&[Some(1.), Some(0.), Some(3.), Some(1.), Some(5.)]),
                ),
                (
                    "y_1".into(),
                    numbers(&[Some(4.), Some(3.), Some(14.), Some(10.), Some(24.)]),
                ),
            ]),
            ..Default::default()
        };
        let fit = super::fit(&request("y_1 ~ a*x_1 + b*z_1 + c", context)).unwrap();
        assert!(fit.is_linear && fit.correlation_r.is_none());
        assert!((value(&fit, "a") - 2.).abs() < 1e-9 && (value(&fit, "b") - 3.).abs() < 1e-9);
        assert!((value(&fit, "c") - 1.).abs() < 1e-9);
        assert!(fit.export_source.is_none());
    }

    #[test]
    fn sinusoid_recovers_the_low_frequency() {
        let x: Vec<f64> = (0..40).map(|i| f64::from(i) * 0.5).collect();
        let noise = [0.05, -0.04, 0.03, -0.02, 0.06, -0.05, 0.01, -0.03];
        let y: Vec<f64> = x
            .iter()
            .enumerate()
            .map(|(i, v)| 3. * (0.7 * v + 0.4).sin() + 1. + noise[i % noise.len()])
            .collect();
        let fit = super::fit(&request("y_1 ~ a*sin(b*x_1 + c) + d", data(&x, &y))).unwrap();
        assert!(fit.r_squared > 0.99, "R^2 = {}", fit.r_squared);
        assert!(
            (value(&fit, "b").abs() - 0.7).abs() < 0.02,
            "b = {}",
            value(&fit, "b")
        );
        assert!((value(&fit, "d") - 1.).abs() < 0.1);
    }

    #[test]
    fn logistic_and_power_models_converge() {
        let x: Vec<f64> = (0..16).map(|i| f64::from(i) * 0.5).collect();
        let y: Vec<f64> = x
            .iter()
            .map(|v| 8. / (1. + 20. * (-1.1 * v).exp()))
            .collect();
        let fit = super::fit(&request("y_1 ~ c/(1+a*e^(-b*x_1))", data(&x, &y))).unwrap();
        assert!(fit.r_squared > 0.9999, "R^2 = {}", fit.r_squared);
        let x: Vec<f64> = (1..10).map(f64::from).collect();
        let y: Vec<f64> = x.iter().map(|v| 0.3 * v.powf(2.4)).collect();
        let fit = super::fit(&request("y_1 ~ a*x_1^b", data(&x, &y))).unwrap();
        assert!((value(&fit, "b") - 2.4).abs() < 1e-4 && (value(&fit, "a") - 0.3).abs() < 1e-4);
    }

    #[test]
    fn a_model_undefined_at_the_default_start_still_fits() {
        // ln(x - b) is undefined at b = 1 when x = 1, the old all-ones start.
        let x: Vec<f64> = (1..11).map(f64::from).collect();
        let y: Vec<f64> = x.iter().map(|v| 2. * (v - 0.5).ln()).collect();
        let fit = super::fit(&request("y_1 ~ a*ln(x_1 - b)", data(&x, &y))).unwrap();
        assert!(fit.r_squared > 0.99999, "R^2 = {}", fit.r_squared);
        assert!((value(&fit, "b") - 0.5).abs() < 1e-3);
    }

    #[test]
    fn restrictions_hold_for_nonlinear_models() {
        let x: Vec<f64> = (1..8).map(f64::from).collect();
        let y: Vec<f64> = x.iter().map(|v| 2. * v.powi(3)).collect();
        let fit = super::fit(&request("y_1 ~ a*x_1^b {1<b<2.5}", data(&x, &y))).unwrap();
        assert!(
            value(&fit, "b") <= 2.5 && value(&fit, "b") > 2.4,
            "b = {}",
            value(&fit, "b")
        );
    }

    #[test]
    fn negative_r_squared_is_reported_for_poor_models() {
        let x = [1., 2., 3., 4., 5., 6.];
        let y = [5., 3., 6., 2., 7., 1.];
        let fit = super::fit(&request("y_1 ~ a*x_1^b {b>2}", data(&x, &y))).unwrap();
        assert!(fit.r_squared < 0., "R^2 = {}", fit.r_squared);
    }

    #[test]
    fn warm_started_refits_take_one_short_pass() {
        let x: Vec<f64> = (0..12).map(f64::from).collect();
        let y: Vec<f64> = x.iter().map(|v| 1.5 * 1.3f64.powf(*v)).collect();
        let cold = super::fit(&request("y_1 ~ a*b^x_1", data(&x, &y))).unwrap();
        assert!(cold.converged && !cold.is_linear);
        let nudged: Vec<f64> = y
            .iter()
            .enumerate()
            .map(|(i, v)| v * (1. + 1e-3 * (i % 3) as f64))
            .collect();
        let mut warm = request("y_1 ~ a*b^x_1", data(&x, &nudged));
        warm.warm_start = cold.parameters.clone();
        let warm = super::fit(&warm).unwrap();
        assert!(
            warm.converged && warm.iterations <= 30,
            "iterations = {}",
            warm.iterations
        );
        assert!((value(&warm, "b") - 1.3).abs() < 0.01);
        // Names that do not match the model's parameters are ignored, not an error.
        let mut stale = request("y_1 ~ a*b^x_1", data(&x, &y));
        stale.warm_start = vec![NonlinearParameter {
            name: "q".into(),
            value: 1.,
        }];
        assert!(super::fit(&stale).unwrap().converged);
    }

    #[test]
    fn export_substitutes_numbers_and_the_input_list() {
        let x: Vec<f64> = (0..6).map(f64::from).collect();
        let y: Vec<f64> = x.iter().map(|v| 2. * v + 1.).collect();
        let fit = super::fit(&request("y_1 ~ m*x_1 + b", data(&x, &y))).unwrap();
        assert_eq!(fit.export_source.as_deref(), Some("2\\cdot x+1"));
        let y: Vec<f64> = x.iter().map(|v| 2. * (0.5 * v).exp()).collect();
        let fit = super::fit(&request("y_1 ~ a*e^(k*x_1)", data(&x, &y))).unwrap();
        assert_eq!(
            fit.export_source.as_deref(),
            Some("2\\cdot e^{0.5\\cdot x}")
        );
        let y: Vec<f64> = x.iter().map(|v| 2. * (-0.2 * v).exp()).collect();
        let fit = super::fit(&request("y_1 ~ a*e^(k*x_1)", data(&x, &y))).unwrap();
        assert_eq!(
            fit.export_source.as_deref(),
            Some("2\\cdot e^{-0.2\\cdot x}")
        );
        let y: Vec<f64> = x.iter().map(|v| 2. * v - 1.3).collect();
        let fit = super::fit(&request("y_1 ~ m*x_1 + b", data(&x, &y))).unwrap();
        assert_eq!(fit.export_source.as_deref(), Some("2\\cdot x-1.3"));
    }

    #[test]
    fn plain_source_converts_to_latex() {
        assert_eq!(
            source_to_latex("a_1*x^2+sin(x)/(2*x)"),
            "a_{1}\\cdot x^{2}+\\sin\\left(x\\right)/\\left(2\\cdot x\\right)"
        );
        assert_eq!(source_to_latex("x^(-1)+sqrt(x)"), "x^{-1}+\\sqrt{x}");
        assert_eq!(number_source(-2.5), "(-2.5)");
        assert_eq!(number_source(1.5e-7), "1.5*10^(-7)");
        assert_eq!(number_source(1e-7), "10^(-7)");
        assert_eq!(source_to_latex("x-(-3)"), "x+3");
        assert_eq!(source_to_latex("x+(-3)*x"), "x-3\\cdot x");
        assert_eq!(source_to_latex("(-2)^2"), "\\left(-2\\right)^{2}");
        assert_eq!(source_to_latex("2*(-3)"), "2\\cdot \\left(-3\\right)");
        assert_eq!(source_to_latex("((1)/(x+1))"), "\\frac{1}{x+1}");
        assert_eq!(
            source_to_latex("((1)/(x+1))^2"),
            "\\left(\\frac{1}{x+1}\\right)^{2}"
        );
        assert_eq!(source_to_latex("e^((-0.2)*x)"), "e^{-0.2\\cdot x}");
    }

    #[test]
    fn exact_periodic_data_returns_the_lowest_frequency() {
        let x: Vec<f64> = (0..21).map(f64::from).collect();
        let y: Vec<f64> = x.iter().map(|v| 2. * (0.7 * v).sin()).collect();
        let fit = super::fit(&request("y_1 ~ a*sin(b*x_1)", data(&x, &y))).unwrap();
        assert!(fit.r_squared > 0.999999);
        assert!(
            (value(&fit, "b").abs() - 0.7).abs() < 1e-3,
            "b = {}",
            value(&fit, "b")
        );
    }

    #[test]
    fn scalar_and_parameterised_observed_sides_fit() {
        let none = Context::default();
        let fit = super::fit(&request("3*cos(u) ~ 2", none.clone())).unwrap();
        assert!(
            (value(&fit, "u").abs() - (2f64 / 3.).acos()).abs() < 1e-6,
            "u = {}",
            value(&fit, "u")
        );
        assert_eq!(fit.residuals.len(), 1);
        assert!(fit.export_source.is_none());
        let fit = super::fit(&request("a ~ 3", none)).unwrap();
        assert!((value(&fit, "a") - 3.).abs() < 1e-9);

        let x = [1., 2., 3., 6.];
        let fit = super::fit(&request("0 ~ x_1 - a", data(&x, &x))).unwrap();
        assert!((value(&fit, "a") - 3.).abs() < 1e-9);
        let y = [3., 5., 7., 9.];
        let fit = super::fit(&request("y_1 + c ~ 2*x_1", data(&[1., 2., 3., 4.], &y))).unwrap();
        assert!((value(&fit, "c") + 1.).abs() < 1e-9);

        let mut log = request("a ~ 3", Context::default());
        log.log_mode = true;
        assert!(super::fit(&log).is_err());
    }

    #[test]
    fn failing_models_report_why() {
        let x = [1., 2., 3., 4.];
        let y = [1., 2., 3., 4.];
        // ln of a negative number everywhere: no start can evaluate the model.
        let error = super::fit(&request("y_1 ~ a*ln(-x_1^2-b^2)", data(&x, &y))).unwrap_err();
        assert!(
            !error.contains("could not be fitted") && error.contains("number"),
            "{error}"
        );
    }
}
