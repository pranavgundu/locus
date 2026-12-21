use super::compile;
use super::{
    Context, EvaluationState, Expr, FunctionDef, MAX_RECURSION_TERMS, TokenKind, Value,
    collect_call_names, collect_dependencies, eval_function_frame, function_base_context, shadowed,
};
use std::collections::HashMap;
use std::collections::HashSet;
use std::hash::Hash;
use std::hash::Hasher;

/// A numeric recurrence with a literal base and an unchanged accumulator input:
/// `f(c,n)={n=0: seed, f(c,n-1)^p+c}`. This is an ordinary bounded recurrence,
/// not an escape-time approximation: every iteration uses the interpreter's arithmetic.
pub(super) struct PowerRecurrence {
    index: usize,
    seed: f64,
    exponent: f64,
}

impl PowerRecurrence {
    pub(super) fn recognize(name: &str, parameters: &[String], ast: &Expr) -> Option<Self> {
        if parameters.len() != 2 {
            return None;
        }
        let Expr::Piece(branches) = ast else {
            return None;
        };
        let [(Some(condition), Expr::Num(seed)), (None, update)] = branches.as_slice() else {
            return None;
        };
        let Expr::CompareChain(operands, operators) = condition else {
            return None;
        };
        if !matches!(operators.as_slice(), [TokenKind::Eq | TokenKind::EqEq]) {
            return None;
        }
        let [Expr::Var(index), Expr::Num(0.0)] = operands.as_slice() else {
            return None;
        };
        let index = parameters.iter().position(|p| p == index)?;
        let argument = &parameters[1 - index];
        // The interpreter treats these identifiers as constants even when used as parameter names.
        if &parameters[index] == argument
            || parameters.iter().any(|p| super::evaluation::is_constant_name(p))
        {
            return None;
        }
        let Expr::Binary(TokenKind::Plus, power, value) = update else {
            return None;
        };
        if !matches!(value.as_ref(), Expr::Var(v) if v == argument) {
            return None;
        }
        let Expr::Binary(TokenKind::Caret, previous, exponent) = power.as_ref() else {
            return None;
        };
        let (Expr::Call(callee, args), Expr::Num(exponent)) = (previous.as_ref(), exponent.as_ref()) else {
            return None;
        };
        if callee != name || args.len() != 2
            || !matches!(&args[1 - index], Expr::Var(v) if v == argument)
            || !matches!(&args[index], Expr::Binary(TokenKind::Minus, a, b)
                if matches!(a.as_ref(), Expr::Var(v) if v == &parameters[index]) && matches!(b.as_ref(), Expr::Num(1.0)))
        {
            return None;
        }
        Some(Self { index, seed: *seed, exponent: *exponent })
    }

    pub(super) fn evaluate(
        &self,
        args: &[Value],
        complex_mode: bool,
        depth: usize,
        state: &mut EvaluationState,
    ) -> Option<Result<Value, String>> {
        let Value::Number(count) = args[self.index] else {
            return None;
        };
        let value = &args[1 - self.index];
        let finite_scalar = match value {
            Value::Number(v) => v.is_finite(),
            Value::Complex(re, im) => re.is_finite() && im.is_finite(),
            _ => false,
        };
        if count.fract() != 0.0 || !(0.0..=64.0).contains(&count) || !finite_scalar {
            return None;
        }
        let count = count as usize;
        // Keep the same resource limits as the ordinary evaluator (which remains the fallback).
        if depth + 4 * count + 4 > super::MAX_DEPTH
            || state.function_call_depth + count + 1 > super::MAX_FUNCTION_CALL_DEPTH
        {
            return None;
        }
        // Charge the AST work of the base case and all updates, even if arithmetic fails early.
        state.remaining = state.remaining.checked_sub(5 + 13 * count)?;
        Some((0..count).try_fold(Value::Number(self.seed), |previous, _| {
            let power = super::power_in_mode(previous, Value::Number(self.exponent), complex_mode)?;
            super::binary(&TokenKind::Plus, power, value.clone())
        }))
    }
}

#[test]
fn recognizes_a_literal_decrement_but_not_a_changing_input() {
    let parameters = ["c".into(), "n".into()];
    let body = |source| compile(source).unwrap().ast;
    assert!(PowerRecurrence::recognize("f", &parameters, &body("{n=0:0,f(c,n-1)^2+c}")).is_some());
    assert!(PowerRecurrence::recognize("f", &parameters, &body("{n=0:0,f(2c,n-1)^2+c}")).is_none());
}

pub(super) fn recursive_prefix(
    name: &str,
    context: &Context,
    parameter: &str,
    ast: &Expr,
) -> String {
    let mut dependencies = HashSet::new();
    collect_dependencies(ast, &mut Vec::new(), &mut dependencies);
    dependencies.remove(parameter);
    let mut pending: Vec<String> = collect_call_names(ast).into_iter().collect();
    let mut visited = HashSet::new();
    while let Some(callee) = pending.pop() {
        if callee == name || !visited.insert(callee.clone()) {
            continue;
        }
        let Some(definition) = context.functions.get(&callee) else {
            continue;
        };
        let Ok(body) = compile(&definition.body) else {
            continue;
        };
        let body = body.ast;
        let mut local = HashSet::new();
        collect_dependencies(&body, &mut Vec::new(), &mut local);
        for parameter in &definition.parameters {
            local.remove(parameter);
        }
        dependencies.extend(local);
        pending.extend(collect_call_names(&body));
    }
    let mut variables: Vec<_> = dependencies
        .iter()
        .filter_map(|key| context.variables.get(key).map(|value| (key, value)))
        .collect();
    variables.sort_by(|a, b| a.0.cmp(b.0));
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    name.hash(&mut hasher);
    for (key, value) in variables {
        key.hash(&mut hasher);
        format!("{value:?}").hash(&mut hasher);
    }
    format!("{name}|{:016x}", hasher.finish())
}
pub(super) fn recursive_key(prefix: &str, n: i64) -> String {
    format!("{prefix}|{n}")
}

fn recursive_prefix_parameters(
    name: &str,
    context: &Context,
    parameters: &[String],
    ast: &Expr,
) -> String {
    let mut dependencies = HashSet::new();
    collect_dependencies(ast, &mut Vec::new(), &mut dependencies);
    for parameter in parameters {
        dependencies.remove(parameter);
    }
    let mut variables: Vec<_> = dependencies
        .iter()
        .filter_map(|key| context.variables.get(key).map(|value| (key, value)))
        .collect();
    variables.sort_by(|a, b| a.0.cmp(b.0));
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    name.hash(&mut hasher);
    for (key, value) in variables {
        key.hash(&mut hasher);
        format!("{value:?}").hash(&mut hasher);
    }
    format!("{name}|{:016x}", hasher.finish())
}

fn recursive_key_2d(prefix: &str, n: i64, k: i64) -> String {
    format!("{prefix}|{n}|{k}")
}

fn recursive_float_key(prefix: &str, value: f64) -> String {
    let bits = if value == 0.0 {
        0.0f64.to_bits()
    } else {
        value.to_bits()
    };
    format!("{prefix}|f64:{bits:016x}")
}

fn find_recursive_step(ast: &Expr, name: &str, parameter: &str) -> Option<f64> {
    fn visit(expr: &Expr, name: &str, parameter: &str, step: &mut Option<f64>) -> bool {
        let mut children_valid = true;
        match expr {
            Expr::Call(callee, args) => {
                if callee == name {
                    let Some(Expr::Binary(op, lhs, rhs)) = args.first() else {
                        return false;
                    };
                    let decrement = match (op, lhs.as_ref(), rhs.as_ref()) {
                        (TokenKind::Minus, Expr::Var(lhs), Expr::Num(value))
                            if lhs == parameter && *value > 0.0 =>
                        {
                            *value
                        }
                        (TokenKind::Plus, Expr::Var(lhs), Expr::Num(value))
                            if lhs == parameter && *value < 0.0 =>
                        {
                            -*value
                        }
                        _ => return false,
                    };
                    if !decrement.is_finite()
                        || step.is_some_and(|previous| previous.to_bits() != decrement.to_bits())
                    {
                        return false;
                    }
                    *step = Some(decrement);
                }
                children_valid &= args.iter().all(|arg| visit(arg, name, parameter, step));
            }
            Expr::Unary(_, child) | Expr::Factorial(child) | Expr::Projection(child, _) => {
                children_valid &= visit(child, name, parameter, step);
            }
            Expr::Binary(_, lhs, rhs) | Expr::Point(lhs, rhs) | Expr::Index(lhs, rhs) => {
                children_valid &= visit(lhs, name, parameter, step);
                children_valid &= visit(rhs, name, parameter, step);
            }
            Expr::List(values) => {
                children_valid &= values
                    .iter()
                    .all(|value| visit(value, name, parameter, step));
            }
            Expr::MethodCall(base, _, args) => {
                children_valid &= visit(base, name, parameter, step);
                children_valid &= args.iter().all(|arg| visit(arg, name, parameter, step));
            }
            Expr::Comprehension(bindings, body) => {
                children_valid &= bindings
                    .iter()
                    .all(|(_, value)| visit(value, name, parameter, step));
                children_valid &= visit(body, name, parameter, step);
            }
            Expr::Sequence(start, step_expr, end) => {
                children_valid &= visit(start, name, parameter, step);
                if let Some(step_expr) = step_expr {
                    children_valid &= visit(step_expr, name, parameter, step);
                }
                children_valid &= visit(end, name, parameter, step);
            }
            Expr::With(body, bindings) => {
                children_valid &= visit(body, name, parameter, step);
                children_valid &= bindings
                    .iter()
                    .all(|(_, value)| visit(value, name, parameter, step));
            }
            Expr::Slice(start, end) => {
                if let Some(start) = start {
                    children_valid &= visit(start, name, parameter, step);
                }
                if let Some(end) = end {
                    children_valid &= visit(end, name, parameter, step);
                }
            }
            Expr::MatrixIndex(base, rows, cols) => {
                children_valid &= visit(base, name, parameter, step);
                if let Some(rows) = rows {
                    children_valid &= visit(rows, name, parameter, step);
                }
                if let Some(cols) = cols {
                    children_valid &= visit(cols, name, parameter, step);
                }
            }
            Expr::Piece(branches) => {
                for (condition, value) in branches {
                    if let Some(condition) = condition {
                        children_valid &= visit(condition, name, parameter, step);
                    }
                    children_valid &= visit(value, name, parameter, step);
                }
            }
            Expr::CompareChain(values, _) => {
                children_valid &= values
                    .iter()
                    .all(|value| visit(value, name, parameter, step));
            }
            Expr::Num(_) | Expr::Bool(_) | Expr::Var(_) => {}
        }
        children_valid
    }
    let mut step = None;
    visit(ast, name, parameter, &mut step)
        .then_some(step?)
        .filter(|value| *value > 0.0)
}

#[cfg(test)]
thread_local! {
    /// Test hook: run the plain 10,000-step walk so the guard cut can be compared with it.
    pub(super) static FRACTIONAL_CUT_DISABLED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn fractional_cut_enabled() -> bool {
    #[cfg(test)]
    {
        !FRACTIONAL_CUT_DISABLED.with(|flag| flag.get())
    }
    #[cfg(not(test))]
    {
        true
    }
}

/// Guard analysis of a one-parameter recursive body.
struct GuardAnalysis<'a> {
    name: &'a str,
    parameter: &'a str,
    context: &'a Context,
    min_threshold: f64,
}

impl GuardAnalysis<'_> {
    fn is_comparison(op: &TokenKind) -> bool {
        matches!(
            op,
            TokenKind::Eq
                | TokenKind::EqEq
                | TokenKind::Ne
                | TokenKind::Lt
                | TokenKind::Le
                | TokenKind::Gt
                | TokenKind::Ge
        )
    }

    fn literal(expr: &Expr) -> Option<f64> {
        match expr {
            Expr::Num(value) if !value.is_nan() => Some(*value),
            Expr::Unary(TokenKind::Minus, inner) => match inner.as_ref() {
                Expr::Num(value) if !value.is_nan() => Some(-*value),
                _ => None,
            },
            _ => None,
        }
    }

    fn is_parameter(&self, expr: &Expr) -> bool {
        matches!(expr, Expr::Var(name) if name == self.parameter)
    }

    /// Whether the parameter is read anywhere outside a recursive call's arguments.
    fn mentions(&self, expr: &Expr) -> bool {
        match expr {
            Expr::Var(name) => name == self.parameter,
            Expr::Num(_) | Expr::Bool(_) => false,
            Expr::Call(callee, _) if callee == self.name => false,
            Expr::Call(_, args) | Expr::List(args) => args.iter().any(|a| self.mentions(a)),
            Expr::Unary(_, a) | Expr::Factorial(a) | Expr::Projection(a, _) => self.mentions(a),
            Expr::Binary(_, a, b) | Expr::Point(a, b) | Expr::Index(a, b) => {
                self.mentions(a) || self.mentions(b)
            }
            Expr::MethodCall(base, _, args) => {
                self.mentions(base) || args.iter().any(|a| self.mentions(a))
            }
            Expr::Comprehension(bindings, body) => {
                bindings.iter().any(|(_, v)| self.mentions(v)) || self.mentions(body)
            }
            Expr::With(body, bindings) => {
                bindings.iter().any(|(n, v)| n == self.parameter || self.mentions(v))
                    || self.mentions(body)
            }
            Expr::Sequence(a, b, c) => {
                self.mentions(a)
                    || b.as_ref().is_some_and(|b| self.mentions(b))
                    || self.mentions(c)
            }
            Expr::Slice(a, b) => {
                a.as_ref().is_some_and(|a| self.mentions(a))
                    || b.as_ref().is_some_and(|b| self.mentions(b))
            }
            Expr::MatrixIndex(base, a, b) => {
                self.mentions(base)
                    || a.as_ref().is_some_and(|a| self.mentions(a))
                    || b.as_ref().is_some_and(|b| self.mentions(b))
            }
            Expr::Piece(branches) => branches.iter().any(|(cond, value)| {
                cond.as_ref().is_some_and(|c| self.mentions(c)) || self.mentions(value)
            }),
            Expr::CompareChain(values, _) => values.iter().any(|v| self.mentions(v)),
        }
    }

    fn record(&mut self, threshold: f64) {
        self.min_threshold = self.min_threshold.min(threshold);
    }

    fn condition(&mut self, expr: &Expr) -> bool {
        match expr {
            Expr::Binary(op, a, b) if Self::is_comparison(op) => {
                if self.is_parameter(a)
                    && let Some(c) = Self::literal(b)
                {
                    self.record(c);
                    true
                } else if self.is_parameter(b)
                    && let Some(c) = Self::literal(a)
                {
                    self.record(c);
                    true
                } else {
                    !self.mentions(expr)
                }
            }
            Expr::Binary(TokenKind::And | TokenKind::Or, a, b) => {
                self.condition(a) && self.condition(b)
            }
            Expr::CompareChain(values, _) => {
                if values
                    .iter()
                    .all(|v| self.is_parameter(v) || Self::literal(v).is_some())
                {
                    for value in values {
                        if let Some(c) = Self::literal(value) {
                            self.record(c);
                        }
                    }
                    true
                } else {
                    !self.mentions(expr)
                }
            }
            _ => !self.mentions(expr),
        }
    }

    fn safe(&mut self, expr: &Expr) -> bool {
        match expr {
            Expr::Num(_) | Expr::Bool(_) | Expr::Var(_) => true,
            Expr::Unary(_, a) => self.safe(a),
            Expr::Binary(op, a, b) => {
                if Self::is_comparison(op) || matches!(op, TokenKind::And | TokenKind::Or) {
                    self.condition(expr)
                } else {
                    self.safe(a) && self.safe(b)
                }
            }
            Expr::CompareChain(..) => self.condition(expr),
            Expr::Piece(branches) => branches.iter().all(|(cond, value)| {
                cond.as_ref().is_none_or(|c| self.condition(c)) && self.safe(value)
            }),
            Expr::Call(callee, _) if callee == self.name => true,
            Expr::Call(callee, args) if callee == "if" && args.len() == 3 => {
                self.condition(&args[0]) && self.safe(&args[1]) && self.safe(&args[2])
            }
            Expr::Call(callee, args) => {
                if matches!(callee.as_str(), "sum" | "total" | "prod" | "product" | "if")
                    || self.context.functions.contains_key(callee)
                {
                    !self.mentions(expr)
                } else {
                    args.iter().all(|a| self.safe(a))
                }
            }
            Expr::List(values) => values.iter().all(|v| self.safe(v)),
            Expr::Point(a, b) => self.safe(a) && self.safe(b),
            _ => !self.mentions(expr),
        }
    }
}

fn guard_min_threshold(ast: &Expr, name: &str, parameter: &str, context: &Context) -> Option<f64> {
    let mut analysis = GuardAnalysis {
        name,
        parameter,
        context,
        min_threshold: f64::INFINITY,
    };
    analysis.safe(ast).then_some(analysis.min_threshold)
}

/// Whether a cached fractional entry of `prefix` could sit on the walk at or below `from`.
fn cache_has_entry_at_or_below(
    cache: &HashMap<String, Value>,
    prefix: &str,
    from: f64,
) -> bool {
    let head = format!("{prefix}|f64:");
    cache.keys().any(|key| {
        key.strip_prefix(&head)
            .and_then(|hex| u64::from_str_radix(hex, 16).ok())
            .is_some_and(|bits| {
                let value = f64::from_bits(bits);
                value.is_nan() || value <= from
            })
    })
}

pub(super) fn eval_recursive_fractional(
    name: &str,
    function: &FunctionDef,
    ast: &Expr,
    values: &[Value],
    context: &Context,
    depth: usize,
    state: &mut EvaluationState,
) -> Option<Result<Value, String>> {
    if function.parameters.len() != 1 || !collect_call_names(ast).contains(name) {
        return None;
    }
    let Value::Number(target) = values.first()? else {
        return None;
    };
    if !target.is_finite() {
        return None;
    }
    let step = find_recursive_step(ast, name, &function.parameters[0])?;
    let base = function_base_context(context, state);
    let prefix = recursive_prefix(name, &base, &function.parameters[0], ast);
    let fractional_marker = format!("fractional:{prefix}");
    let target_key = recursive_float_key(&prefix, *target);
    if target.fract() == 0.0 {
        if !state.recursive_in_progress.contains(&fractional_marker) {
            return None;
        }
        return Some(match state.recursive_cache.get(&target_key) {
            Some(value) => Ok(value.clone()),
            None => Err("recursive dependency is not available in the sequence cache".into()),
        });
    }
    if let Some(value) = state.recursive_cache.get(&target_key) {
        return Some(Ok(value.clone()));
    }
    if state.recursive_in_progress.contains(&prefix) {
        return Some(Err(
            "recursive dependency is not available in the sequence cache".into(),
        ));
    }

    let mut trial = state.clone();
    trial.recursive_in_progress.insert(prefix.clone());
    trial
        .recursive_in_progress
        .insert(fractional_marker.clone());
    let mut pending = Vec::new();
    let mut current = *target;
    let mut base_found = false;
    // Guard stabilisation: once the walk is below every threshold the body compares the parameter with, each
    // step takes the same branch and reports the same missing dependency.
    let cut_threshold = if fractional_cut_enabled() {
        guard_min_threshold(ast, name, &function.parameters[0], context)
    } else {
        None
    };
    let mut cut_threshold = cut_threshold;
    let mut stable_cost: Option<usize> = None;
    let mut stable_streak = 0usize;
    for step_index in 0..MAX_RECURSION_TERMS {
        let key = recursive_float_key(&prefix, current);
        if let Some(value) = trial.recursive_cache.get(&key) {
            let _ = value;
            base_found = true;
            break;
        }
        let mut iteration_base = function_base_context(context, &trial);
        iteration_base.expression_id = context
            .function_ids
            .get(name)
            .cloned()
            .unwrap_or_else(|| name.to_string());
        let mut iteration = iteration_base.clone();
        iteration
            .variables
            .insert(function.parameters[0].clone(), Value::Number(current));
        trial.function_call_depth = state.function_call_depth.saturating_add(1);
        let arguments = [Value::Number(current)];
        let remaining_before = trial.remaining;
        let result = eval_function_frame(
            ast,
            &iteration,
            shadowed(&function.parameters, &iteration_base),
            depth + 1,
            &mut trial,
            name,
            &arguments,
        );
        trial.function_call_depth = state.function_call_depth;
        match result {
            Ok(value) => {
                trial.recursive_cache.insert(key, value);
                base_found = true;
                break;
            }
            Err(error) if error.contains("recursive dependency is not available") => {
                pending.push(current);
                if let Some(threshold) = cut_threshold {
                    let cost = remaining_before.saturating_sub(trial.remaining);
                    if current < threshold {
                        if stable_cost == Some(cost) {
                            stable_streak += 1;
                        } else {
                            stable_streak = 1;
                            stable_cost = Some(cost);
                        }
                    } else {
                        stable_streak = 0;
                        stable_cost = None;
                    }
                }
                let next = current - step;
                if !next.is_finite() || next == current {
                    break;
                }
                current = next;
                if cut_threshold.is_some() && stable_streak >= 3 {
                    // Count the steps the plain walk would still take, by the
                    // same subtraction it uses.
                    let mut count = 0usize;
                    let mut at = current;
                    for _ in 0..(MAX_RECURSION_TERMS - 1 - step_index) {
                        count += 1;
                        let following = at - step;
                        if !following.is_finite() || following == at {
                            break;
                        }
                        at = following;
                    }
                    let total = stable_cost.and_then(|cost| cost.checked_mul(count));
                    match total {
                        Some(total)
                            if total < trial.remaining
                                && !cache_has_entry_at_or_below(
                                    &trial.recursive_cache,
                                    &prefix,
                                    current,
                                ) =>
                        {
                            trial.remaining -= total;
                            break;
                        }
                        _ => cut_threshold = None,
                    }
                }
            }
            Err(error) => {
                trial.recursive_in_progress.remove(&prefix);
                trial.recursive_in_progress.remove(&fractional_marker);
                state.remaining = trial.remaining;
                state.recursive_cache = trial.recursive_cache;
                state.recursive_in_progress = trial.recursive_in_progress;
                return Some(Err(error));
            }
        }
    }
    if base_found {
        for current in pending.into_iter().rev() {
            let key = recursive_float_key(&prefix, current);
            let mut iteration_base = function_base_context(context, &trial);
            iteration_base.expression_id = context
                .function_ids
                .get(name)
                .cloned()
                .unwrap_or_else(|| name.to_string());
            let mut iteration = iteration_base.clone();
            iteration
                .variables
                .insert(function.parameters[0].clone(), Value::Number(current));
            trial.function_call_depth = state.function_call_depth.saturating_add(1);
            let arguments = [Value::Number(current)];
            let result = eval_function_frame(
                ast,
                &iteration,
                shadowed(&function.parameters, &iteration_base),
                depth + 1,
                &mut trial,
                name,
                &arguments,
            );
            trial.function_call_depth = state.function_call_depth;
            match result {
                Ok(value) => {
                    trial.recursive_cache.insert(key, value);
                }
                Err(error) => {
                    trial.recursive_in_progress.remove(&prefix);
                    trial.recursive_in_progress.remove(&fractional_marker);
                    state.remaining = trial.remaining;
                    state.recursive_cache = trial.recursive_cache;
                    state.recursive_in_progress = trial.recursive_in_progress;
                    return Some(Err(error));
                }
            }
        }
    }
    trial.recursive_in_progress.remove(&prefix);
    trial.recursive_in_progress.remove(&fractional_marker);
    if let Some(value) = trial.recursive_cache.get(&target_key).cloned() {
        *state = trial;
        Some(Ok(value))
    } else {
        state.remaining = trial.remaining;
        Some(Err(format!(
            "recursive function '{name}' has no well-founded base case within the 10,000 step limit"
        )))
    }
}

pub(super) fn eval_recursive_2d(
    name: &str,
    function: &FunctionDef,
    ast: &Expr,
    values: &[Value],
    context: &Context,
    depth: usize,
    state: &mut EvaluationState,
) -> Option<Result<Value, String>> {
    if function.parameters.len() != 2 || !collect_call_names(ast).contains(name) {
        return None;
    }
    let (Value::Number(n), Value::Number(k)) = (&values[0], &values[1]) else {
        return None;
    };
    if [*n, *k]
        .iter()
        .any(|value| !value.is_finite() || value.fract() != 0.0 || *value < 0.0)
    {
        return None;
    }
    if *n > MAX_RECURSION_TERMS as f64 || *k > MAX_RECURSION_TERMS as f64 {
        return Some(Err(
            "recursive sequence exceeds the 10,000 term limit".into()
        ));
    }
    let n = *n as usize;
    let k = *k as usize;
    let states = n.saturating_add(1).saturating_mul(k.saturating_add(1));
    if states > 100_000 {
        return Some(Err(
            "two-parameter recursion exceeds the 100,000 state limit".into(),
        ));
    }
    let mut base = function_base_context(context, state);
    base.expression_id = context
        .function_ids
        .get(name)
        .cloned()
        .unwrap_or_else(|| name.to_string());
    let prefix = recursive_prefix_parameters(name, &base, &function.parameters, ast);
    if state.untabulated.contains(&prefix) {
        return None;
    }
    let target_key = recursive_key_2d(&prefix, n as i64, k as i64);
    if let Some(value) = state.recursive_cache.get(&target_key) {
        return Some(Ok(value.clone()));
    }
    if state.recursive_in_progress.contains(&prefix) {
        return Some(Err(
            "recursive dependency is not available in the sequence cache".into(),
        ));
    }

    let mut trial = state.clone();
    trial.recursive_in_progress.insert(prefix.clone());
    for total in 0..=n.saturating_add(k) {
        let start_n = total.saturating_sub(k);
        let end_n = total.min(n);
        if start_n > end_n {
            continue;
        }
        let mut pending = (start_n..=end_n)
            .map(|current_n| (current_n, total - current_n))
            .filter(|(current_n, current_k)| {
                !trial.recursive_cache.contains_key(&recursive_key_2d(
                    &prefix,
                    *current_n as i64,
                    *current_k as i64,
                ))
            })
            .collect::<Vec<_>>();
        loop {
            let mut next_pending = Vec::new();
            let mut progress = false;
            for (current_n, current_k) in pending {
                let key = recursive_key_2d(&prefix, current_n as i64, current_k as i64);
                if trial.recursive_cache.contains_key(&key) {
                    continue;
                }
                let mut iteration_base = function_base_context(context, &trial);
                iteration_base.expression_id = base.expression_id.clone();
                let mut iteration = iteration_base.clone();
                iteration.variables.bind(
                    function.parameters[0].clone(),
                    Value::Number(current_n as f64),
                );
                iteration.variables.bind(
                    function.parameters[1].clone(),
                    Value::Number(current_k as f64),
                );
                // A cell only needs table lookups; keep a runaway one shallow.
                trial.function_call_depth = state
                    .function_call_depth
                    .saturating_add(1)
                    .max(super::MAX_FUNCTION_CALL_DEPTH - super::functions::FALLBACK_CALL_DEPTH);
                let arguments = [
                    Value::Number(current_n as f64),
                    Value::Number(current_k as f64),
                ];
                let result = eval_function_frame(
                    ast,
                    &iteration,
                    shadowed(&function.parameters, &iteration_base),
                    depth + 1,
                    &mut trial,
                    name,
                    &arguments,
                );
                trial.function_call_depth = state.function_call_depth;
                match result {
                    Ok(value) => {
                        trial.recursive_cache.insert(key, value);
                        progress = true;
                    }
                    Err(error) if error.contains("recursive dependency is not available") => {
                        next_pending.push((current_n, current_k));
                    }
                    // A cell the target does not depend on (`c(0,1)` below `c(1,1)`)
                    // may recurse forever; skip it and let the target decide.
                    Err(_) if (current_n, current_k) != (n, k) => {}
                    Err(error) => {
                        state.remaining = trial.remaining;
                        state.recursive_cache = trial.recursive_cache;
                        state.recursive_in_progress = trial.recursive_in_progress;
                        state.recursive_in_progress.remove(&prefix);
                        return Some(Err(error));
                    }
                }
            }
            if next_pending.is_empty() || !progress {
                break;
            }
            pending = next_pending;
        }
    }
    trial.recursive_in_progress.remove(&prefix);
    if let Some(value) = trial.recursive_cache.get(&target_key).cloned() {
        *state = trial;
        Some(Ok(value))
    } else {
        // The table holds only (n', k') with n' <= n and k' <= k. A recursion that steps outside it, such as
        // an accumulator `h(n-1, k+1)`, is evaluated directly instead.
        state.remaining = trial.remaining;
        state.recursive_cache = trial.recursive_cache;
        state.recursive_in_progress = trial.recursive_in_progress;
        state.untabulated.insert(prefix);
        None
    }
}

pub(super) fn recursive_component(
    context: &Context,
    root: &str,
    root_definition: &FunctionDef,
    root_ast: &Expr,
) -> Vec<(String, FunctionDef, Expr)> {
    if root_definition.parameters.len() != 1 {
        return Vec::new();
    }
    let mut asts = HashMap::from([(root.to_owned(), root_ast.clone())]);
    let mut pending: Vec<_> = collect_call_names(root_ast).into_iter().collect();
    while let Some(name) = pending.pop() {
        if asts.contains_key(&name) {
            continue;
        }
        let Some(definition) = context.functions.get(&name) else {
            continue;
        };
        if definition.parameters.len() != 1 {
            continue;
        }
        let Ok(expression) = compile(&definition.body) else {
            continue;
        };
        pending.extend(collect_call_names(&expression.ast));
        asts.insert(name, expression.ast);
    }
    let mut component = HashSet::from([root.to_owned()]);
    loop {
        let mut added = false;
        for (name, ast) in &asts {
            if !component.contains(name)
                && collect_call_names(ast)
                    .iter()
                    .any(|called| component.contains(called))
            {
                component.insert(name.clone());
                added = true;
            }
        }
        if !added {
            break;
        }
    }
    if !collect_call_names(root_ast)
        .iter()
        .any(|called| component.contains(called))
    {
        return Vec::new();
    }
    let mut result = component
        .into_iter()
        .filter_map(|name| {
            let definition = context.functions.get(&name)?.clone();
            let ast = asts.remove(&name)?;
            Some((name, definition, ast))
        })
        .collect::<Vec<_>>();
    result.sort_by(|a, b| a.0.cmp(&b.0));
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::expression::{evaluate};

    fn run(body: &str, call: &str, cut: bool) -> String {
        let mut context = Context::default();
        context.functions.insert(
            "f".into(),
            FunctionDef {
                parameters: vec!["n".into()],
                body: body.into(),
            },
        );
        FRACTIONAL_CUT_DISABLED.with(|flag| flag.set(!cut));
        let result = crate::api::on_engine_stack(|| evaluate(call, &context));
        FRACTIONAL_CUT_DISABLED.with(|flag| flag.set(false));
        format!("{result:?}")
    }

    /// The guard cut must give exactly the result of the plain walk, errors included.
    #[test]
    fn guard_cut_matches_the_plain_walk() {
        let mut bodies = Vec::new();
        for step in ["1", "0.5", "0.25", "2", "0.1", "0.3"] {
            for (base, guard) in [
                ("0", "n=0"),
                ("0", "n<=0"),
                ("0", "n<0"),
                ("1", "n<1"),
                ("-1", "n<=-1"),
                ("2", "n=2"),
                ("0", "n>=0"),
                ("0", "n!=0"),
                ("0", "-1<n<=0"),
                ("0", "n<=0 or n=3"),
            ] {
                let _ = base;
                bodies.push(format!("{{{guard}:1, n f(n-{step})}}"));
                bodies.push(format!("{{{guard}:7, f(n-{step})+2}}"));
            }
            bodies.push(format!("f(n-{step})+1"));
            bodies.push(format!("{{n<=0:1, n^2<30:f(n-{step}), 2 f(n-{step})}}"));
            bodies.push(format!("{{n<=0:1, f(n-{step})}}+0"));
            bodies.push(format!("if(n<=0, 1, n f(n-{step}))"));
            // Error-capable arithmetic on the parameter (pole at n=-2, ln/sqrt domains).
            bodies.push(format!("{{n>5:1, 1/(n+2)+f(n-{step})}}"));
            bodies.push(format!("{{n>5:1, ln(n+2)+f(n-{step})}}"));
            bodies.push(format!("{{n>5:1, sqrt(n+2)+f(n-{step})}}"));
            bodies.push(format!("{{n>5:1, (n+2)^(-1)+f(n-{step})}}"));
            bodies.push(format!("{{n>5:1, mod(1,n+2)+f(n-{step})}}"));
            bodies.push(format!("{{n>5:1, nCr(20,2n)+f(n-{step})}}"));
            bodies.push(format!("{{n>5:1, f(n-{step})+gcd(2,2n)}}"));
            bodies.push(format!("{{n>5:1, n>=0:f(n-{step}), nCr(5,n+0.25)}}"));
        }
        let offsets = ["3.5", "0.5", "2.5", "3", "0.3", "-0.5", "-2.25", "7.75", "0.1", "2.4"];
        let (mut values, mut errors) = (0, 0);
        for body in &bodies {
            for offset in offsets {
                let cut = run(body, &format!("f({offset})"), true);
                let plain = run(body, &format!("f({offset})"), false);
                assert_eq!(cut, plain, "body {body} at {offset}");
                if plain.starts_with("Ok(Number") {
                    values += 1;
                } else if plain.starts_with("Err") {
                    errors += 1;
                }
            }
        }
        // Both outcomes must be exercised for the comparison to mean anything.
        assert!(values > 50 && errors > 200, "{values} values, {errors} errors");
    }

    /// The work budget the skipped steps would have used is still charged, so
    /// later items of one evaluation see the same state.
    #[test]
    fn guard_cut_charges_the_same_budget() {
        for body in ["{n=0:1, n f(n-1)}", "{n<=0:1, f(n-0.5)+1}", "f(n-1)+1"] {
            let call = "f([0.5, 1.5, 2.5, 3.5, 4.5, 5.5, 6.5, 7.5, 8.5, 9.5, 10.5, 11.5, 12.5, 13.5, 14.5, 2, 3, 4, 1.5, 0.5, 6, 0])";
            assert_eq!(run(body, call, true), run(body, call, false), "{body}");
        }
    }
}
