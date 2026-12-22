use super::compile;
use super::{
    CompiledExpression, Context, EvaluationState, Expr, MAX_FUNCTION_CALL_DEPTH,
    MAX_RECURSION_TERMS, RandomMode, TokenKind, Value, append_value_seed, binary, builtin, eval,
    eval_recursive_2d, eval_recursive_fractional, is_reserved_call, recursive_component,
    recursive_key, recursive_prefix, reduce_borrowed_list, register_call_sites, shared_list_variable,
    draws_random_numbers,
};
use super::evaluation::MemoEntry;
use super::{MAX_VALUE_ITEMS, collect_dependencies, collect_function_calls, value_size};
use std::collections::HashMap;
use std::collections::HashSet;

/// Appends an exact fingerprint of `value`, or returns false for a kind it cannot
/// fingerprint exactly; such a call is simply not remembered.
fn exact_seed(value: &Value, out: &mut Vec<u64>) -> bool {
    match value {
        Value::Number(n) => out.extend([1, n.to_bits()]),
        Value::Bool(b) => out.extend([2, u64::from(*b)]),
        Value::Undefined => out.push(3),
        Value::Complex(re, im) => out.extend([4, re.to_bits(), im.to_bits()]),
        Value::List(items) => {
            out.extend([5, items.len() as u64]);
            return items.iter().all(|item| exact_seed(item, out));
        }
        Value::Point(x, y) => out.extend([6, x.to_bits(), y.to_bits()]),
        Value::Point3(x, y, z) => out.extend([7, x.to_bits(), y.to_bits(), z.to_bits()]),
        Value::Vector { start, end } => {
            out.push(8);
            return exact_seed(start, out) && exact_seed(end, out);
        }
        Value::Matrix(m) => {
            out.extend([9, m.rows() as u64, m.cols() as u64]);
            out.extend(m.data().iter().flatten().map(|v| v.to_bits()));
        }
        _ => return false,
    }
    true
}

/// Every name a call of `name` can read from its context: its body's free variables and those of the
/// functions it calls, minus each function's own parameters.
fn free_variables(name: &str, c: &Context, state: &mut EvaluationState) -> Option<std::sync::Arc<[String]>> {
    if let Some(names) = state.free_variables.get(name) {
        return Some(names.clone());
    }
    let mut names = HashSet::new();
    let mut seen = HashSet::new();
    let mut pending = vec![name.to_string()];
    while let Some(function_name) = pending.pop() {
        if !seen.insert(function_name.clone()) {
            continue;
        }
        let Some(function) = c.functions.get(&function_name) else {
            names.insert(function_name);
            continue;
        };
        let ast = resolve(&function_name, function, c, state).ok()?.ast.clone();
        let mut reads = HashSet::new();
        collect_dependencies(&ast, &mut Vec::new(), &mut reads);
        for parameter in &function.parameters {
            reads.remove(parameter);
        }
        names.extend(reads);
        let mut calls = HashSet::new();
        collect_function_calls(&ast, &mut calls);
        pending.extend(calls);
    }
    let mut names: Vec<String> = names.into_iter().collect();
    names.sort();
    let names: std::sync::Arc<[String]> = names.into();
    state.free_variables.insert(name.to_string(), names.clone());
    Some(names)
}

/// A called function's parsed body and, once asked for, the recursive component it belongs to
/// (`recursive_component`), neither of which changes while the function table does not.
pub(super) struct ResolvedFunction {
    pub(super) ast: std::rc::Rc<Expr>,
    component: std::cell::OnceCell<Vec<(String, super::FunctionDef, Expr)>>,
    power_recurrence: Option<super::recursion::PowerRecurrence>,
}

impl ResolvedFunction {
    pub(super) fn component(
        &self,
        c: &Context,
        name: &str,
        function: &super::FunctionDef,
    ) -> &[(String, super::FunctionDef, Expr)] {
        self.component
            .get_or_init(|| recursive_component(c, name, function, &self.ast))
    }
}

/// The resolved function `name`, parsed and classified once per evaluation rather than on every call.
fn resolve(
    name: &str,
    function: &super::FunctionDef,
    c: &Context,
    state: &mut EvaluationState,
) -> Result<std::rc::Rc<ResolvedFunction>, String> {
    if !state.resolved_for.as_ref().is_some_and(|table| table.ptr_eq(&c.functions)) {
        state.resolved.clear();
        state.resolved_for = Some(c.functions.clone());
    }
    if let Some(resolved) = state.resolved.get(name) {
        return Ok(resolved.clone());
    }
    let ast = compile(&function.body)?.ast;
    let resolved = std::rc::Rc::new(ResolvedFunction {
        power_recurrence: super::recursion::PowerRecurrence::recognize(name, &function.parameters, &ast),
        ast: std::rc::Rc::new(ast),
        component: std::cell::OnceCell::new(),
    });
    state.resolved.insert(name.to_string(), resolved.clone());
    Ok(resolved)
}

/// The names `reduce_borrowed_list` answers.
fn is_list_reducer(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "length" | "count" | "sum" | "total" | "prod" | "product" | "mean" | "median"
            | "variance" | "stddev" | "stdev" | "var" | "stdevp" | "varp"
    )
}

/// A function's name and the fingerprint of everything its result depends on.
type MemoKey = (String, Vec<u64>);

/// What decides the result of calling the non-recursive function `name`: its arguments and the values its
/// body can read in `base`, the context it runs in.
fn call_key(
    name: &str,
    values: &[Value],
    base: &Context,
    state: &mut EvaluationState,
) -> Option<(MemoKey, Vec<std::sync::Arc<Value>>)> {
    if base.random_mode == RandomMode::LegacyStream {
        return None;
    }
    let free = free_variables(name, base, state)?;
    let mut key = Vec::new();
    for value in values {
        if !exact_seed(value, &mut key) {
            return None;
        }
    }
    let mut pinned = Vec::new();
    for variable in free.iter() {
        match base.variables.get_shared(variable) {
            Some(value) => {
                key.extend([1, std::sync::Arc::as_ptr(value) as usize as u64]);
                pinned.push(value.clone());
            }
            None => key.push(0),
        }
    }
    Some(((name.to_string(), key), pinned))
}

pub(super) fn function_base_context(c: &Context, state: &EvaluationState) -> Context {
    let mut base = c.clone();

    for frame in state.parameter_scopes.iter().rev() {
        for (name, previous) in frame {
            if let Some(value) = previous {
                base.variables.bind_shared(name.clone(), value.clone());
            } else {
                base.variables.unbind(name);
            }
        }
    }
    for frame in &state.explicit_local_scopes {
        for (name, value) in frame {
            base.variables.bind(name.clone(), value.clone());
        }
    }
    base
}

pub(super) fn expanded_dependencies(
    expression: &CompiledExpression,
    context: &Context,
) -> std::collections::HashSet<String> {
    let mut dependencies = expression.dependencies();
    let mut pending: Vec<String> = expression.function_calls().into_iter().collect();
    let mut seen = HashSet::new();
    while let Some(function_name) = pending.pop() {
        if !seen.insert(function_name.clone()) {
            continue;
        }
        let Some(function) = context.functions.get(&function_name) else {
            continue;
        };
        let Ok(body) = compile(&function.body) else {
            continue;
        };
        let mut function_dependencies = body.dependencies();
        for parameter in &function.parameters {
            function_dependencies.remove(parameter);
        }
        dependencies.extend(function_dependencies);
        pending.extend(body.function_calls());
    }
    dependencies
}

/// Rebinds the definitions `body` reads that depend on a substituted name. Definitions it does not read
/// are left alone, so one that cannot be evaluated does not fail the substitution.
pub(super) fn recompute_dependent_definitions(
    context: &mut Context,
    changed: &HashSet<String>,
    body: &Expr,
    depth: usize,
    state: &mut EvaluationState,
) -> Result<(), String> {
    if changed.is_empty() || context.definitions.is_empty() {
        return Ok(());
    }
    let mut read = HashSet::new();
    collect_dependencies(body, &mut Vec::new(), &mut read);
    collect_function_calls(body, &mut read);
    let mut unvisited: Vec<String> = read.into_iter().collect();
    let mut visited = HashSet::new();
    let mut compiled = HashMap::new();
    let mut reads: HashMap<String, HashSet<String>> = HashMap::new();
    while let Some(name) = unvisited.pop() {
        if !visited.insert(name.clone()) {
            continue;
        }
        if let Some(function) = context.functions.get(&name)
            && let Ok(body) = compile(&function.body)
        {
            let mut uses = body.dependencies();
            uses.extend(body.function_calls());
            unvisited.extend(uses.into_iter().filter(|used| !function.parameters.contains(used)));
        }
        if changed.contains(&name) {
            continue;
        }
        if let Some(source) = context.definitions.get(&name) {
            let expression = compile(source)?;
            // A call of a name that is not a function, `q(2)`, reads that variable.
            let mut uses = expanded_dependencies(&expression, context);
            uses.extend(expression.function_calls());
            unvisited.extend(uses.iter().cloned());
            compiled.insert(name.clone(), expression);
            reads.insert(name, uses);
        }
    }
    let mut affected = changed.clone();
    loop {
        let additions = reads
            .iter()
            .filter(|(name, uses)| {
                !affected.contains(*name) && uses.iter().any(|used| affected.contains(used))
            })
            .map(|(name, _)| name.clone())
            .collect::<Vec<_>>();
        if additions.is_empty() {
            break;
        }
        affected.extend(additions);
    }
    let mut pending: HashSet<String> = affected
        .into_iter()
        .filter(|name| compiled.contains_key(name))
        .collect();
    while !pending.is_empty() {
        let ready = pending
            .iter()
            .filter(|name| {
                reads[*name].iter().all(|used| !pending.contains(used))
            })
            .cloned()
            .collect::<Vec<_>>();
        if ready.is_empty() {
            return Err(format!(
                "substitution creates a circular dependency among: {}",
                pending.iter().cloned().collect::<Vec<_>>().join(", ")
            ));
        }
        for name in ready {
            let expression = &compiled[&name];
            let value = eval(&expression.ast, context, depth + 1, state)?;
            context.variables.bind(name.clone(), value);
            pending.remove(&name);
        }
    }
    Ok(())
}

/// The values a call's parameters hide, so the body's own calls see the globals.
pub(super) fn shadowed(parameters: &[String], outer: &Context) -> Vec<(String, Option<std::sync::Arc<Value>>)> {
    parameters
        .iter()
        .map(|name| (name.clone(), outer.variables.get_shared(name).cloned()))
        .collect()
}

fn eval_function_body(
    ast: &Expr,
    context: &Context,
    shadowed: Vec<(String, Option<std::sync::Arc<Value>>)>,
    depth: usize,
    state: &mut EvaluationState,
) -> Result<Value, String> {
    state.parameter_scopes.push(shadowed);
    let result = eval(ast, context, depth, state);
    state.parameter_scopes.pop();
    result
}

#[allow(clippy::too_many_arguments)]
pub(super) fn eval_function_frame(
    ast: &Expr,
    context: &Context,
    shadowed: Vec<(String, Option<std::sync::Arc<Value>>)>,
    depth: usize,
    state: &mut EvaluationState,
    name: &str,
    values: &[Value],
) -> Result<Value, String> {
    let prior_path_len = state.call_path.len();
    let mut arg_seeds = Vec::new();
    for value in values {
        append_value_seed(value, &mut arg_seeds);
    }
    let frame = crate::random::derive_seed(0, name, 0, &[], &arg_seeds);
    state.call_path.clear();
    state.call_path.push(frame);
    let added = register_call_sites(ast, &state.call_path, &mut state.call_sites);
    let result = eval_function_body(ast, context, shadowed, depth, state);
    for (key, previous) in added.into_iter().rev() {
        match previous {
            Some(site) => state.call_sites.insert(key, site),
            None => state.call_sites.remove(&key),
        };
    }
    state.call_path.truncate(prior_path_len);
    result
}

pub(super) fn eval_call(
    name: &str,
    args: &[Expr],
    c: &Context,
    d: usize,
    site: u64,
    state: &mut EvaluationState,
) -> Result<Value, String> {
    // A read-only reducer of a list held in a variable (`total(L)`, `length(L)`) reads
    // it where it is stored; evaluating the argument would copy the whole list.
    let mut shared_argument = None;
    if let [argument] = args
        && matches!(argument, Expr::Var(_))
        && !c.functions.contains_key(name)
        && (is_reserved_call(name) || !c.variables.contains_key(name))
        && is_list_reducer(name)
        && let Some(shared) = shared_list_variable(argument, c, d + 1, state)
    {
        let shared = shared?;
        if let Value::List(items) = shared.as_ref() {
            state.charge_items(items.len())?;
        }
        if let Value::List(items) = shared.as_ref()
            && let Some(result) = reduce_borrowed_list(name, items)
        {
            return result;
        }
        shared_argument = Some(shared);
    }
    let values = match shared_argument {
        Some(shared) => vec![std::sync::Arc::unwrap_or_clone(shared)],
        None => args
            .iter()
            .map(|x| eval(x, c, d + 1, state))
            .collect::<Result<Vec<_>, _>>()?,
    };
    for value in &values {
        if let Value::List(items) = value {
            state.charge_items(items.len())?;
        }
    }
    let Some(function) = c.functions.get(name) else {
        // `k(x - 1)` with `k` a variable (not a function) is the product `k * (x - 1)`.
        if values.len() == 1
            && !is_reserved_call(name)
            && let Some(factor) = c.variables.get(name)
        {
            return binary(&TokenKind::Star, factor.clone(), values[0].clone());
        }
        if c.random_mode == RandomMode::LegacyStream {
            return builtin(name, values, c.angle_mode, c.complex_mode, &mut state.rng);
        }
        // Only a function that draws random numbers reads the generator, so the
        // others skip working out its seed from every item of their arguments.
        if !draws_random_numbers(name) {
            let mut unused = crate::statistics::SeededRng::new(0);
            return builtin(name, values, c.angle_mode, c.complex_mode, &mut unused);
        }
        let mut seeds = Vec::new();
        for value in &values {
            append_value_seed(value, &mut seeds);
        }
        let seed = crate::random::derive_seed(
            c.random_seed,
            &c.expression_id,
            site,
            &state.call_path,
            &seeds,
        );
        let mut rng = crate::statistics::SeededRng::new(seed);
        return builtin(name, values, c.angle_mode, c.complex_mode, &mut rng);
    };
    if function.parameters.len() != values.len() {
        return Err(format!(
            "{} expects {} arguments",
            name,
            function.parameters.len()
        ));
    }
    let resolved = resolve(name, function, c, state)?;
    if let Some(recurrence) = &resolved.power_recurrence
        && let Some(result) = recurrence.evaluate(&values, c.complex_mode, d, state)
    {
        return result;
    }
    let ast = resolved.ast.clone();
    // A recursive function applied to a list maps over it item by item, like any other function: with r(n)=n
    // r(n-1), r([1...5]) is [1,2,6,24,120].
    if values.iter().any(|v| matches!(v, Value::List(_)))
        && !resolved.component(c, name, function).is_empty()
    {
        let count = values
            .iter()
            .filter_map(|v| match v {
                Value::List(items) => Some(items.len()),
                _ => None,
            })
            .min()
            .unwrap_or(0);
        let mut child = c.clone();
        let arguments: Vec<Expr> = (0..values.len())
            .map(|j| Expr::Var(format!("__item_{j}")))
            .collect();
        let mut out = Vec::with_capacity(count);
        for k in 0..count {
            for (j, value) in values.iter().enumerate() {
                let item = match value {
                    Value::List(items) => items[k].clone(),
                    other => other.clone(),
                };
                child.variables.bind(format!("__item_{j}"), item);
            }
            out.push(
                eval_call(name, &arguments, &child, d + 1, site, state)
                    .unwrap_or(Value::Undefined),
            );
        }
        return Ok(Value::List(out));
    }
    if let Some(result) = eval_recursive_2d(name, function, &ast, &values, c, d, state) {
        return result;
    }
    if let Some(result) = eval_recursive_fractional(name, function, &ast, &values, c, d, state) {
        return result;
    }
    let mut child = function_base_context(c, state);
    child.expression_id = c
        .function_ids
        .get(name)
        .cloned()
        .unwrap_or_else(|| name.to_string());
    let component = resolved.component(c, name, function);
    let memo = if component.is_empty() {
        call_key(name, &values, &child, state)
    } else {
        None
    };
    if let Some((key, _)) = &memo
        && let Some(entry) = state.call_memo.get_mut(key)
    {
        entry.reused |= entry.generation != state.memo_generation;
        return Ok(entry.value.clone());
    }
    let hidden = shadowed(&function.parameters, &child);
    for (param, value) in function.parameters.iter().zip(values.iter().cloned()) {
        child.variables.bind(param.clone(), value);
    }

    let tabulated_before = !component.is_empty() && was_untabulated(&child, state, name, component);
    let mut table_failure: Option<String> = None;
    let recursive_index = if !component.is_empty() && !tabulated_before {
        match &values[0] {
            Value::Number(index) if *index >= 0.0 && index.fract() == 0.0 => Some(*index),
            _ => None,
        }
    } else {
        None
    };
    if let Some(index) = recursive_index {
        if index > MAX_RECURSION_TERMS as f64 {
            return Err("recursive sequence exceeds the 10,000 term limit".into());
        }
        let n = index as i64;
        let recursive_context = function_base_context(c, state);
        let prefixes = component
            .iter()
            .map(|(function_name, definition, body)| {
                (
                    function_name.clone(),
                    recursive_prefix(
                        function_name,
                        &recursive_context,
                        &definition.parameters[0],
                        body,
                    ),
                )
            })
            .collect::<HashMap<_, _>>();
        let prefix = prefixes
            .get(name)
            .expect("recursive component contains its root")
            .clone();
        let target_key = recursive_key(&prefix, n);
        if let Some(value) = state.recursive_cache.get(&target_key) {
            return Ok(value.clone());
        }
        if prefixes
            .values()
            .any(|prefix| state.recursive_in_progress.contains(prefix))
        {
            return Err("recursive dependency is not available in the sequence cache".into());
        }
        let mut trial = state.clone();
        trial
            .recursive_in_progress
            .extend(prefixes.values().cloned());
        for k in 0..=n {
            loop {
                let mut unresolved = 0;
                let mut progress = false;
                for (function_name, definition, body) in component {
                    let function_prefix = &prefixes[function_name];
                    let key = recursive_key(function_prefix, k);
                    if trial.recursive_cache.contains_key(&key) {
                        continue;
                    }
                    let mut iteration_base = function_base_context(c, &trial);
                    iteration_base.expression_id = c
                        .function_ids
                        .get(function_name)
                        .cloned()
                        .unwrap_or_else(|| function_name.clone());
                    let mut iteration = iteration_base.clone();
                    iteration
                        .variables
                        .insert(definition.parameters[0].clone(), Value::Number(k as f64));
                    trial.function_call_depth = state.function_call_depth.saturating_add(1);
                    let recursive_values = [Value::Number(k as f64)];
                    let result = eval_function_frame(
                        body,
                        &iteration,
                        shadowed(&definition.parameters, &iteration_base),
                        d + 1,
                        &mut trial,
                        function_name,
                        &recursive_values,
                    );
                    trial.function_call_depth = state.function_call_depth;
                    match result {
                        Ok(value) => {
                            trial.recursive_cache.insert(key, value);
                            progress = true;
                        }
                        Err(error) if error.contains("recursive dependency is not available") => {
                            unresolved += 1;
                        }
                        Err(error) => {
                            state.remaining = trial.remaining;
                            return Err(error);
                        }
                    }
                }
                if unresolved == 0 || !progress {
                    break;
                }
            }
        }
        for prefix in prefixes.values() {
            trial.recursive_in_progress.remove(prefix);
        }
        if let Some(value) = trial.recursive_cache.get(&target_key).cloned() {
            *state = trial;
            return Ok(value);
        }
        // No integer base case through `n`, such as `s(n/2)` or `w(n-0.5)`:
        // evaluate directly, which reaches the base case through non-integers.
        state.remaining = trial.remaining;
        state.untabulated.insert(prefix);
        table_failure = Some(format!(
            "recursive function has no integer base case through index {n}"
        ));
    }
    if !component.is_empty() {
        let recursive_context = function_base_context(c, state);
        if component.iter().any(|(function_name, definition, body)| {
            let prefix = recursive_prefix(
                function_name,
                &recursive_context,
                &definition.parameters[0],
                body,
            );
            state.recursive_in_progress.contains(&prefix)
        }) {
            return Err("recursive dependency is not available in the sequence cache".into());
        }
    }
    if state.function_call_depth >= MAX_FUNCTION_CALL_DEPTH {
        return Err(format!(
            "function recursion/dependency depth exceeded while evaluating '{name}'"
        ));
    }
    let saved_depth = state.function_call_depth;
    if table_failure.is_some() {
        // The direct fallback is for recursions that step off the integer table (`s(n/2)`).
        state.function_call_depth = saved_depth.max(MAX_FUNCTION_CALL_DEPTH - FALLBACK_CALL_DEPTH);
    }
    state.function_call_depth += 1;
    let result = eval_function_frame(
        &ast,
        &child,
        hidden,
        d + 1,
        state,
        name,
        &values,
    );
    state.function_call_depth = saved_depth;
    // A recursion that never reaches a base case keeps the clearer message.
    let result = match (result, table_failure) {
        (Err(error), Some(failure))
            if error.contains("too deep")
                || error.contains("depth exceeded")
                || error.contains("recursive") =>
        {
            Err(failure)
        }
        (result, _) => result,
    };
    // Remembered results hold at most as many items as one largest value may.
    if let (Some((key, pinned)), Ok(value)) = (memo, &result) {
        let items = value_size(value) + key.1.len();
        if state.call_memo_items + items <= MAX_VALUE_ITEMS {
            state.call_memo_items += items;
            let entry = MemoEntry {
                value: value.clone(),
                _pinned: pinned,
                items,
                generation: state.memo_generation,
                reused: false,
            };
            state.call_memo.insert(key, entry);
        }
    }
    result
}

/// Call levels the direct fallback after a failed table may nest.
// Debug frames are an order of magnitude larger, and test threads have 2MB.
pub(super) const FALLBACK_CALL_DEPTH: usize = if cfg!(debug_assertions) { 12 } else { 48 };

/// Whether tabulating `name` already failed in this evaluation. Kept out of
/// `eval_call` so its stack frame stays small on deep recursion.
#[inline(never)]
fn was_untabulated(
    recursive_context: &Context,
    state: &EvaluationState,
    name: &str,
    component: &[(String, super::FunctionDef, Expr)],
) -> bool {
    component.iter().any(|(function_name, definition, body)| {
        function_name == name
            && state.untabulated.contains(&recursive_prefix(
                function_name,
                recursive_context,
                &definition.parameters[0],
                body,
            ))
    })
}
