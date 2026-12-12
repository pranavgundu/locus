use super::Point;
use crate::expression::{CompiledExpression, Context, FastProgram, Value, compile};

#[derive(Clone)]
pub(crate) struct RestrictedExpression {
    pub(super) expression: CompiledExpression,

    pub(super) restrictions: Vec<Vec<CompiledExpression>>,
    /// Where each restriction changes truth: for `a<b`, the zero set of
    /// `(a)-(b)`, with the index of the restriction group it bounds.
    pub(super) boundaries: Vec<(usize, String)>,
    /// Equality restrictions (`a=b`) as zero-set fields, with their group index.
    pub(super) equalities: Vec<(usize, String)>,
    pub(super) fast: std::cell::OnceCell<(CompileKey, Option<FastRestricted>)>,
    /// The same expression read as a region predicate (`x>0 and y<1`), lowered once.
    region: std::cell::OnceCell<(CompileKey, Option<FastRegion>)>,
}

/// What of a `Context` the fast programs were compiled against. A cached program is only
/// reused for a context with the same key; any other context gets the general evaluator.
#[derive(Clone)]
pub(super) struct CompileKey {
    angle_mode: crate::expression::AngleMode,
    complex_mode: bool,
    three_d: bool,
    functions: crate::expression::SharedMap<crate::expression::FunctionDef>,
    definitions: crate::expression::SharedMap<String>,
}

impl CompileKey {
    fn of(context: &Context) -> Self {
        Self {
            angle_mode: context.angle_mode,
            complex_mode: context.complex_mode,
            three_d: context.three_d,
            functions: context.functions.clone(),
            definitions: context.definitions.clone(),
        }
    }

    fn matches(&self, context: &Context) -> bool {
        self.angle_mode == context.angle_mode
            && self.complex_mode == context.complex_mode
            && self.three_d == context.three_d
            && self.functions.ptr_eq(&context.functions)
            && self.definitions.ptr_eq(&context.definitions)
    }
}

/// Why a fast evaluation produced no value, without allocating a message per sample.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FastMiss {
    TooManyInputs,
    Undefined,
    Restricted,
}

impl FastMiss {
    fn message(self) -> String {
        match self {
            Self::TooManyInputs => "too many plot inputs",
            Self::Undefined => "expression is undefined at this point",
            Self::Restricted => "expression is outside its restriction",
        }
        .into()
    }
}

/// A boolean predicate and its restriction groups lowered to fast programs.
#[derive(Clone)]
pub(super) struct FastRegion {
    inputs: Vec<String>,
    predicate: FastProgram,
    restrictions: Vec<Vec<FastProgram>>,
}

#[derive(Clone)]
pub(super) struct FastRestricted {
    pub(super) inputs: Vec<String>,
    pub(super) inferred_y: bool,
    pub(super) has_jumps: bool,
    pub(super) expression: FastProgram,
    pub(super) restrictions: Vec<Vec<FastProgram>>,
}

impl RestrictedExpression {
    pub(super) fn new(
        expression: CompiledExpression,
        restrictions: Vec<Vec<CompiledExpression>>,
    ) -> Self {
        Self {
            expression,
            restrictions,
            boundaries: Vec::new(),
            equalities: Vec::new(),
            fast: std::cell::OnceCell::new(),
            region: std::cell::OnceCell::new(),
        }
    }

    /// The same field with `expression` in place of its own, keeping its restrictions.
    pub(super) fn with_expression(&self, expression: CompiledExpression) -> Self {
        Self {
            expression,
            restrictions: self.restrictions.clone(),
            boundaries: self.boundaries.clone(),
            equalities: self.equalities.clone(),
            fast: std::cell::OnceCell::new(),
            region: std::cell::OnceCell::new(),
        }
    }

    /// The field without its restrictions, and the region they allow (a field
    /// that is 0 inside it and undefined outside). `None` when unrestricted.
    pub(super) fn split_region(&self) -> Option<(Self, Self)> {
        if self.restrictions.is_empty() {
            return None;
        }
        Some((
            Self::new(self.expression.clone(), Vec::new()),
            self.region_without(None)?,
        ))
    }

    /// The region allowed by every restriction group except `skip`.
    pub(super) fn region_without(&self, skip: Option<usize>) -> Option<Self> {
        let groups = self
            .restrictions
            .iter()
            .enumerate()
            .filter(|(index, _)| Some(*index) != skip)
            .map(|(_, group)| group.clone())
            .collect();
        Some(Self::new(compile("0").ok()?, groups))
    }

    pub(super) fn fast_for(
        &self,
        vars: &[(&str, f64)],
        inferred_y: bool,
        context: &Context,
    ) -> Option<&FastRestricted> {
        let (key, fast) = self.fast.get_or_init(|| {
            let compiled = (|| {
                let names: Vec<&str> = vars.iter().map(|(name, _)| *name).collect();
                let infers = inferred_y && !names.contains(&"y");
                let unavailable: &[&str] = if infers { &["y"] } else { &[] };
                let expression =
                    FastProgram::compile(&self.expression, &names, unavailable, context)
                        .filter(|program| !program.is_bool())?;
                let mut condition_inputs = names.clone();
                if infers {
                    condition_inputs.push("y");
                }
                let restrictions = self
                    .restrictions
                    .iter()
                    .map(|group| {
                        group
                            .iter()
                            .map(|condition| {
                                FastProgram::compile(condition, &condition_inputs, &[], context)
                                    .filter(FastProgram::is_bool)
                            })
                            .collect::<Option<Vec<_>>>()
                    })
                    .collect::<Option<Vec<_>>>()?;
                Some(FastRestricted {
                    inputs: names.iter().map(|s| s.to_string()).collect(),
                    inferred_y,
                    has_jumps: expression.has_jumps(),
                    expression,
                    restrictions,
                })
            })();
            (CompileKey::of(context), compiled)
        });
        let fast = fast.as_ref().filter(|_| key.matches(context))?;
        (fast.inferred_y == inferred_y
            && fast.inputs.len() == vars.len()
            && fast.inputs.iter().zip(vars).all(|(a, (b, _))| a == b))
        .then_some(fast)
    }
}

impl FastRestricted {
    pub(super) fn eval(&self, vars: &[(&str, f64)]) -> Result<f64, FastMiss> {
        let mut inputs = [0.0; 9];
        let n = vars.len();
        if n >= inputs.len() {
            return Err(FastMiss::TooManyInputs);
        }
        for (slot, (_, value)) in inputs.iter_mut().zip(vars) {
            *slot = *value;
        }
        let value = self
            .expression
            .eval(&inputs[..n])
            .ok_or(FastMiss::Undefined)?;
        // As in `eval_compiled`: a final value of +-infinity (ln(0), 1/0) is undefined here.
        // The fast IR keeps infinities as intermediate values, so check at the boundary.
        if !value.is_finite() {
            return Err(FastMiss::Undefined);
        }
        let width = if self.inferred_y && !self.inputs.iter().any(|name| name == "y") {
            inputs[n] = value;
            n + 1
        } else {
            n
        };
        for group in &self.restrictions {
            if !group
                .iter()
                .any(|condition| condition.eval(&inputs[..width]).is_some_and(|v| v != 0.0))
            {
                return Err(FastMiss::Restricted);
            }
        }
        Ok(value)
    }
}

impl RestrictedExpression {
    /// The expression and its restrictions lowered as a boolean predicate over
    /// `vars`, or `None` when any part needs the interpreter.
    pub(super) fn region_for(&self, vars: &[(&str, f64)], context: &Context) -> Option<&FastRegion> {
        let (key, region) = self.region.get_or_init(|| {
            let compiled = (|| {
                let names: Vec<&str> = vars.iter().map(|(name, _)| *name).collect();
                let predicate = FastProgram::compile(&self.expression, &names, &[], context)
                    .filter(FastProgram::is_bool)?;
                let restrictions = self
                    .restrictions
                    .iter()
                    .map(|group| {
                        group
                            .iter()
                            .map(|condition| {
                                FastProgram::compile(condition, &names, &[], context)
                                    .filter(FastProgram::is_bool)
                            })
                            .collect::<Option<Vec<_>>>()
                    })
                    .collect::<Option<Vec<_>>>()?;
                Some(FastRegion {
                    inputs: names.iter().map(|s| s.to_string()).collect(),
                    predicate,
                    restrictions,
                })
            })();
            (CompileKey::of(context), compiled)
        });
        let region = region.as_ref().filter(|_| key.matches(context))?;
        (region.inputs.len() == vars.len()
            && region.inputs.iter().zip(vars).all(|(a, (b, _))| a == b))
        .then_some(region)
    }
}

impl FastRegion {
    /// Mirrors the interpreter: an undefined or failing predicate is outside.
    fn contains(&self, vars: &[(&str, f64)]) -> Option<bool> {
        let mut inputs = [0.0; 9];
        if vars.len() >= inputs.len() {
            return None;
        }
        for (slot, (_, value)) in inputs.iter_mut().zip(vars) {
            *slot = *value;
        }
        let inputs = &inputs[..vars.len()];
        let truth = |program: &FastProgram| program.eval(inputs).is_some_and(|v| v != 0.0);
        Some(
            truth(&self.predicate)
                && self
                    .restrictions
                    .iter()
                    .all(|group| group.iter().any(&truth)),
        )
    }
}

pub(crate) fn compile_restricted(source: &str) -> Result<RestrictedExpression, String> {
    let Ok((core, groups)) = split_restrictions(source) else {
        return Ok(RestrictedExpression::new(compile(source)?, Vec::new()));
    };
    let expression = compile(core.trim())?;
    let mut boundaries = Vec::new();
    let mut equalities = Vec::new();
    let restrictions = groups
        .iter()
        .enumerate()
        .map(|(index, group)| {
            split_condition_or(group)
                .into_iter()
                .map(|condition| {
                    let sides = comparison_sides(condition);
                    let eq = is_equality_condition(condition);
                    for pair in sides.windows(2) {
                        let expr = format!("({})-({})", pair[0], pair[1]);
                        if eq {
                            equalities.push((index, expr.clone()));
                        }
                        boundaries.push((index, expr));
                    }
                    compile(condition.trim())
                })
                .collect::<Result<Vec<_>, _>>()
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut restricted = RestrictedExpression::new(expression, restrictions);
    restricted.boundaries = boundaries;
    restricted.equalities = equalities;
    Ok(restricted)
}

fn is_equality_condition(condition: &str) -> bool {
    let bytes = condition.as_bytes();
    let (mut depth, mut i, mut saw) = (0i32, 0usize, false);
    while i < bytes.len() {
        match bytes[i] {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            b'<' | b'>' if depth == 0 => return false,
            b'=' if depth == 0 => {
                // exclude := style? no such token here; == or =
                saw = true;
                if i + 1 < bytes.len() && bytes[i+1] == b'=' { i += 1; }
            }
            _ => {}
        }
        i += 1;
    }
    saw
}

/// The operands of a comparison chain, `-1<z<=0` → `["-1", "z", "0"]`; empty
/// when the condition compares nothing at its top level.
fn comparison_sides(condition: &str) -> Vec<&str> {
    let bytes = condition.as_bytes();
    let (mut sides, mut start, mut depth, mut i) = (Vec::new(), 0usize, 0i32, 0usize);
    while i < bytes.len() {
        match bytes[i] {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            b'<' | b'>' | b'=' if depth == 0 => {
                sides.push(condition[start..i].trim());
                while i + 1 < bytes.len() && matches!(bytes[i + 1], b'=' | b'<' | b'>') {
                    i += 1;
                }
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    if sides.is_empty() {
        return sides;
    }
    sides.push(condition[start..].trim());
    if sides.iter().any(|side| side.is_empty()) {
        return Vec::new();
    }
    sides
}

pub(super) fn split_restrictions(source: &str) -> Result<(&str, Vec<String>), String> {
    let mut end = source.trim_end().len();
    let mut groups = Vec::new();
    loop {
        while end > 0 && source.as_bytes()[end - 1].is_ascii_whitespace() {
            end -= 1;
        }
        if end == 0 || source.as_bytes()[end - 1] != b'}' {
            break;
        }
        let mut depth = 0usize;
        let mut open = None;
        for i in (0..end).rev() {
            match source.as_bytes()[i] {
                b'}' => depth += 1,
                b'{' => {
                    depth -= 1;
                    if depth == 0 {
                        open = Some(i);
                        break;
                    }
                }
                _ => {}
            }
        }
        let Some(start) = open else {
            return Err("unmatched restriction brace".into());
        };
        let before = start;
        if before == 0 {
            break;
        }
        let body = &source[start + 1..end - 1];
        let operand = source[..before]
            .trim_end()
            .ends_with(['=', '+', '-', '±', '∓', '*', '/', '^', '(', ',', '<', '>', '['])
            || top_level_colon(body);
        if operand {
            break;
        }
        groups.push(body.to_string());
        end = before;
    }
    if groups.is_empty() {
        return Err("invalid expression".into());
    }
    groups.reverse();
    Ok((source[..end].trim_end(), groups))
}

fn top_level_colon(source: &str) -> bool {
    let mut depth = 0i32;
    source.chars().any(|c| {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            _ => {}
        }
        c == ':' && depth == 0
    })
}

pub(super) fn split_condition_or(source: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut start, mut depth) = (0usize, 0i32);
    for (i, c) in source.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => {
                out.push(source[start..i].trim());
                start = i + 1
            }
            _ => {}
        }
    }
    out.push(source[start..].trim());
    out.into_iter().filter(|s| !s.is_empty()).collect()
}

pub(super) fn eval_compiled(
    expr: &CompiledExpression,
    vars: &[(&str, f64)],
    context: &mut Context,
) -> Result<f64, String> {
    for (name, value) in vars {
        context
            .variables
            .insert((*name).to_string(), Value::Number(*value));
    }
    let value = expr.evaluate(context)?;
    let number = value.as_number()?;
    if number.is_finite() {
        Ok(number)
    } else {
        Err("expression produced a non-finite value".into())
    }
}

pub(crate) fn eval_restricted(
    expr: &RestrictedExpression,
    vars: &[(&str, f64)],
    context: &mut Context,
    inferred_y: bool,
) -> Result<f64, String> {
    if let Some(fast) = expr.fast_for(vars, inferred_y, context) {
        return fast.eval(vars).map_err(FastMiss::message);
    }
    if inferred_y && !vars.iter().any(|(name, _)| *name == "y") {
        context.variables.remove("y");
    }
    let value = eval_compiled(&expr.expression, vars, context)?;
    if inferred_y && !vars.iter().any(|(name, _)| *name == "y") {
        context.variables.insert("y".into(), Value::Number(value));
    }
    for group in &expr.restrictions {
        let mut allowed = false;
        for condition in group {
            match condition.evaluate(context) {
                Ok(Value::Bool(true)) => {
                    allowed = true;
                    break;
                }
                Ok(Value::Bool(false)) | Ok(Value::Undefined) | Err(_) => {}
                Ok(_) => return Err("restriction must evaluate to a boolean".into()),
            }
        }
        if !allowed {
            return Err("expression is outside its restriction".into());
        }
    }
    Ok(value)
}

/// [`eval_restricted`] for callers that only need the value: the fast path
/// reports a missing value without building an error message.
pub(crate) fn restricted_value(
    expr: &RestrictedExpression,
    vars: &[(&str, f64)],
    context: &mut Context,
    inferred_y: bool,
) -> Option<f64> {
    if let Some(fast) = expr.fast_for(vars, inferred_y, context) {
        return fast.eval(vars).ok();
    }
    eval_restricted(expr, vars, context, inferred_y).ok()
}

/// [`restricted_value`] with the fast program already resolved by the caller
/// (`expr.fast_for(vars, inferred_y, _)` for the same variable names).
pub(super) fn restricted_value_with(
    expr: &RestrictedExpression,
    fast: Option<&FastRestricted>,
    vars: &[(&str, f64)],
    context: &mut Context,
    inferred_y: bool,
) -> Option<f64> {
    if let Some(fast) = fast {
        return fast.eval(vars).ok();
    }
    eval_restricted(expr, vars, context, inferred_y).ok()
}

pub(crate) fn eval_function_point(
    expr: &RestrictedExpression,
    x: f64,
    context: &mut Context,
) -> Result<Point, String> {
    let fast = expr.fast_for(&[("x", x)], true, context);
    eval_function_point_with(expr, fast, x, context)
}

/// [`eval_function_point`] with the fast program already resolved by the
/// caller (`expr.fast_for(&[("x", _)], true, _)`), so a sampling loop does the
/// lookup once instead of per sample.
pub(super) fn eval_function_point_with(
    expr: &RestrictedExpression,
    fast: Option<&FastRestricted>,
    x: f64,
    context: &mut Context,
) -> Result<Point, String> {
    if let Some(fast) = fast {
        return fast
            .eval(&[("x", x)])
            .map(|y| Point { x, y })
            .map_err(FastMiss::message);
    }
    context.variables.insert("x".into(), Value::Number(x));
    context.variables.remove("y");
    let value = expr.expression.evaluate(context)?;
    let point = match value {
        Value::Number(y) if y.is_finite() => {
            context.variables.insert("y".into(), Value::Number(y));
            Point { x, y }
        }
        Value::Complex(re, im) if context.complex_mode && re.is_finite() && im.is_finite() => {
            context.variables.insert("y".into(), Value::Complex(re, im));
            Point { x: re, y: im }
        }
        Value::Point(px, py) if px.is_finite() && py.is_finite() => Point { x: px, y: py },
        Value::Undefined => return Err("function is undefined".into()),
        _ => return Err("function must return a finite number or plottable point".into()),
    };
    for group in &expr.restrictions {
        let mut allowed = false;
        for condition in group {
            match condition.evaluate(context) {
                Ok(Value::Bool(true)) => {
                    allowed = true;
                    break;
                }
                Ok(Value::Bool(false)) | Ok(Value::Undefined) | Err(_) => {}
                Ok(_) => return Err("restriction must evaluate to a boolean".into()),
            }
        }
        if !allowed {
            return Err("function is outside its restriction".into());
        }
    }
    Ok(point)
}

pub(super) fn eval_boolean_restricted(
    expr: &RestrictedExpression,
    vars: &[(&str, f64)],
    context: &mut Context,
) -> Result<bool, String> {
    if let Some(inside) = expr
        .region_for(vars, context)
        .and_then(|region| region.contains(vars))
    {
        return Ok(inside);
    }
    interpret_boolean_restricted(expr, vars, context)
}

/// The interpreter's reading of a region predicate and its restrictions.
pub(super) fn interpret_boolean_restricted(
    expr: &RestrictedExpression,
    vars: &[(&str, f64)],
    context: &mut Context,
) -> Result<bool, String> {
    for (name, value) in vars {
        context
            .variables
            .insert((*name).to_string(), Value::Number(*value));
    }
    let test =
        |compiled: &CompiledExpression, context: &mut Context| match compiled.evaluate(context) {
            Ok(Value::Bool(value)) => Ok(value),
            Ok(Value::Undefined) => Ok(false),
            Ok(_) => Err("region condition must evaluate to a boolean".to_string()),
            Err(_) => Ok(false),
        };
    if !test(&expr.expression, context)? {
        return Ok(false);
    }
    for group in &expr.restrictions {
        let mut accepted = false;
        for condition in group {
            if test(condition, context)? {
                accepted = true;
                break;
            }
        }
        if !accepted {
            return Ok(false);
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::expression::AngleMode;

    #[test]
    fn a_compiled_program_is_not_reused_for_another_angle_mode() {
        let expr = RestrictedExpression::new(compile("sin(x)").unwrap(), Vec::new());
        let radians = Context::default();
        let degrees = Context { angle_mode: AngleMode::Degrees, ..Context::default() };
        let vars = [("x", 90.0)];
        let fast = expr.fast_for(&vars, false, &radians).expect("compiles in radians");
        assert!((fast.eval(&vars).unwrap() - 90f64.sin()).abs() < 1e-12);
        assert!(expr.fast_for(&vars, false, &degrees).is_none());
        // A fresh expression compiled for degrees evaluates in degrees.
        let fresh = RestrictedExpression::new(compile("sin(x)").unwrap(), Vec::new());
        let fast = fresh.fast_for(&vars, false, &degrees).expect("compiles in degrees");
        assert!((fast.eval(&vars).unwrap() - 1.0).abs() < 1e-12);
        assert!(fresh.fast_for(&vars, false, &radians).is_none());
    }
}
