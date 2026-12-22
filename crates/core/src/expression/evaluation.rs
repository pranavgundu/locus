use super::values::list_position;
use super::{
    AngleMode, Context, Expr, MAX_DEPTH, MAX_EVAL_STEPS, MAX_LIST_ITEMS, MAX_VALUE_ITEMS,
    RandomMode, TokenKind, Value, binary, builtin, collect_call_names, compare_lists, eval_call,
    eval_for, eval_integral, eval_list_piecewise, eval_matrix_axis, factorial, finite,
    is_builtin_function, make_points, method_call_or_builtin, nested_matrix, num, power_in_mode,
    project, recompute_dependent_definitions, truth, unary_value, validate_slice_bounds,
    validate_typed_value, value_depth, value_size, vector_norm,
};
use super::{compile, curves, differentiation, numeric};
use std::collections::HashMap;
use std::collections::HashSet;

#[derive(Clone)]
pub(super) struct EvaluationState {
    pub(super) remaining: usize,
    pub(super) rng: crate::statistics::SeededRng,
    pub(super) function_call_depth: usize,
    pub(super) recursive_cache: HashMap<String, Value>,
    pub(super) recursive_in_progress: std::collections::HashSet<String>,
    /// Two-parameter recursions whose calls leave the (n, k) table; they are
    /// evaluated directly.
    pub(super) untabulated: std::collections::HashSet<String>,
    pub(super) parameter_scopes: Vec<Vec<(String, Option<std::sync::Arc<Value>>)>>,
    pub(super) explicit_local_scopes: Vec<HashMap<String, Value>>,
    pub(super) call_sites: HashMap<usize, u64>,
    pub(super) call_path: Vec<u64>,
    /// Each called function's parsed body and recursion class, resolved once per
    /// evaluation (`functions::resolve`) and found by name, valid while the function
    /// table `resolved_for` is the context's.
    pub(super) resolved: HashMap<String, std::rc::Rc<super::functions::ResolvedFunction>>,
    pub(super) resolved_for: Option<super::SharedMap<super::FunctionDef>>,
    /// Results of function calls already made in this evaluation (see
    /// `functions::call_key`), and how many value items they hold.
    pub(super) call_memo: HashMap<(String, Vec<u64>), MemoEntry>,
    pub(super) call_memo_items: usize,
    /// Which of the evaluations sharing `call_memo` this is (see `SharedMemo`).
    pub(super) memo_generation: u64,
    /// Every variable a function's body can read, through the functions it calls too.
    pub(super) free_variables: HashMap<String, std::sync::Arc<[String]>>,
    /// Variable values that already passed the size, depth and validity checks, keyed by the address of their
    /// `Arc`.
    validated_variables: HashMap<usize, std::sync::Arc<Value>>,
}

#[derive(Clone)]
pub(super) struct MemoEntry {
    pub(super) value: Value,
    /// The variable values the key names by identity, kept alive so that no other
    /// value can take their place in memory while the entry exists.
    pub(super) _pinned: Vec<std::sync::Arc<Value>>,
    /// The value items it holds, key included, counted against `MAX_VALUE_ITEMS`.
    pub(super) items: usize,
    /// The evaluation that made it, and whether a later one has used it.
    pub(super) generation: u64,
    pub(super) reused: bool,
}

/// Function call results that successive evaluations of one context share (`Context::share_call_results`).
#[derive(Default)]
pub(crate) struct SharedMemo {
    guard: Option<MemoGuard>,
    entries: HashMap<(String, Vec<u64>), MemoEntry>,
    items: usize,
    free_variables: HashMap<String, std::sync::Arc<[String]>>,
    generation: u64,
}

/// What, besides its arguments and variables, decides a function call's result.
struct MemoGuard {
    functions: super::SharedMap<super::FunctionDef>,
    function_ids: super::SharedMap<String>,
    definitions: super::SharedMap<String>,
    settings: (super::AngleMode, bool, u64, super::RandomMode, bool),
    expression_id: String,
}

impl MemoGuard {
    fn of(c: &Context) -> Self {
        Self {
            functions: c.functions.clone(),
            function_ids: c.function_ids.clone(),
            definitions: c.definitions.clone(),
            settings: (c.angle_mode, c.complex_mode, c.random_seed, c.random_mode, c.three_d),
            expression_id: c.expression_id.clone(),
        }
    }
    fn matches(&self, c: &Context) -> bool {
        self.functions.ptr_eq(&c.functions)
            && self.function_ids.ptr_eq(&c.function_ids)
            && self.definitions.ptr_eq(&c.definitions)
            && self.settings == (c.angle_mode, c.complex_mode, c.random_seed, c.random_mode, c.three_d)
            && self.expression_id == c.expression_id
    }
}

impl SharedMemo {
    /// Hands the results to an evaluation of `c`, dropping them if `c` differs from
    /// the context they were computed in by more than its variables.
    pub(super) fn lend(&mut self, c: &Context, state: &mut EvaluationState) {
        if !self.guard.as_ref().is_some_and(|guard| guard.matches(c)) {
            *self = Self { guard: Some(MemoGuard::of(c)), generation: self.generation, ..Self::default() };
        }
        self.generation += 1;
        state.memo_generation = self.generation;
        state.call_memo = std::mem::take(&mut self.entries);
        state.call_memo_items = self.items;
        state.free_variables = std::mem::take(&mut self.free_variables);
    }
    /// Takes the results back.
    pub(super) fn keep(&mut self, state: &mut EvaluationState) {
        let generation = self.generation;
        let mut entries = std::mem::take(&mut state.call_memo);
        entries.retain(|_, entry| entry.reused || entry.generation == generation);
        self.items = entries.values().map(|entry| entry.items).sum();
        self.entries = entries;
        self.free_variables = std::mem::take(&mut state.free_variables);
    }
}
impl EvaluationState {
    pub(super) fn new(seed: u64) -> Self {
        Self {
            remaining: MAX_EVAL_STEPS,
            rng: crate::statistics::SeededRng::new(seed),
            function_call_depth: 0,
            recursive_cache: HashMap::new(),
            recursive_in_progress: std::collections::HashSet::new(),
            untabulated: std::collections::HashSet::new(),
            parameter_scopes: Vec::new(),
            explicit_local_scopes: Vec::new(),
            call_sites: HashMap::new(),
            call_path: Vec::new(),
            resolved: HashMap::new(),
            resolved_for: None,
            call_memo: HashMap::new(),
            call_memo_items: 0,
            memo_generation: 0,
            free_variables: HashMap::new(),
            validated_variables: HashMap::new(),
        }
    }

    /// Charges the work of building or reading a list, which one evaluation step does not cover.
    pub(super) fn charge_items(&mut self, items: usize) -> Result<(), String> {
        let steps = items / ITEMS_PER_STEP;
        if steps > self.remaining {
            return Err("expression evaluation exceeded its work limit".into());
        }
        self.remaining -= steps;
        Ok(())
    }

    /// Run the checks a variable read makes, once per stored value.
    fn validate_variable(
        &mut self,
        name: &str,
        value: &std::sync::Arc<Value>,
    ) -> Result<(), String> {
        let key = std::sync::Arc::as_ptr(value) as usize;
        if self.validated_variables.contains_key(&key) {
            return Ok(());
        }
        if !(value_size(value) <= MAX_VALUE_ITEMS && value_depth(value) <= MAX_DEPTH) {
            return Err(format!("variable '{name}' is too large"));
        }
        crate::finite::validate(value.as_ref())
            .map_err(|_| format!("variable '{name}' contains a non-finite value"))?;
        validate_typed_value(value.as_ref())
            .map_err(|error| format!("variable '{name}' is invalid: {error}"))?;
        if self.validated_variables.len() >= 256 {
            self.validated_variables.clear();
        }
        self.validated_variables.insert(key, value.clone());
        Ok(())
    }
}

/// List items that cost one step of `MAX_EVAL_STEPS`. Short lists are free, and the largest budget still
/// covers hundreds of millions of items.
const ITEMS_PER_STEP: usize = 256;

pub(super) fn is_constant_name(name: &str) -> bool {
    matches!(name, "pi" | "π" | "e" | "tau" | "infinity" | "infty" | "∞" | "__degree")
}

fn shared_list_variable_exists(e: &Expr, c: &Context) -> bool {
    let Expr::Var(s) = e else { return false };
    !is_constant_name(s) && matches!(c.variables.get(s), Some(Value::List(_)))
}

/// A list stored in a variable, read without copying it.
pub(super) fn shared_list_variable(
    e: &Expr,
    c: &Context,
    d: usize,
    budget: &mut EvaluationState,
) -> Option<Result<std::sync::Arc<Value>, String>> {
    let Expr::Var(s) = e else { return None };
    if is_constant_name(s) {
        return None;
    }
    let value = c.variables.get_shared(s)?;
    if !matches!(value.as_ref(), Value::List(_)) {
        return None;
    }
    let value = value.clone();
    if d > MAX_DEPTH {
        return Some(Err("evaluation nesting is too deep".into()));
    }
    if budget.remaining == 0 {
        return Some(Err("expression evaluation exceeded its work limit".into()));
    }
    budget.remaining -= 1;
    Some(budget.validate_variable(s, &value).map(|()| value))
}

/// What a registration changed, so a function frame can undo exactly that when it returns, in time
/// proportional to its body.
struct Sites<'a> {
    map: &'a mut HashMap<usize, u64>,
    added: Vec<(usize, Option<u64>)>,
}
impl Sites<'_> {
    fn insert(&mut self, key: usize, site: u64) {
        let previous = self.map.insert(key, site);
        self.added.push((key, previous));
    }
}

/// Registers the call sites of `ast` and returns how to undo it.
pub(super) fn register_call_sites(
    ast: &Expr,
    prefix: &[u64],
    map: &mut HashMap<usize, u64>,
) -> Vec<(usize, Option<u64>)> {
    let sites = &mut Sites { map, added: Vec::new() };
    register(ast, prefix, sites);
    std::mem::take(&mut sites.added)
}

fn register(ast: &Expr, prefix: &[u64], sites: &mut Sites) {
    fn visit(expr: &Expr, path: &mut Vec<u64>, sites: &mut Sites) {
        match expr {
            Expr::Call(name, args) => {
                let site = crate::random::derive_seed(0, name, 0, path, &[]);
                sites.insert(expr as *const Expr as usize, site);
                for (index, arg) in args.iter().enumerate() {
                    path.push(index as u64 + 1);
                    visit(arg, path, sites);
                    path.pop();
                }
            }
            Expr::MethodCall(base, method, args) => {
                let site = crate::random::derive_seed(0, method, 1, path, &[]);
                sites.insert(expr as *const Expr as usize, site);
                path.push(0);
                visit(base, path, sites);
                path.pop();
                for (index, arg) in args.iter().enumerate() {
                    path.push(index as u64 + 1);
                    visit(arg, path, sites);
                    path.pop();
                }
            }
            Expr::Unary(_, child) | Expr::Factorial(child) | Expr::Projection(child, _) => {
                path.push(0);
                visit(child, path, sites);
                path.pop();
            }
            Expr::Binary(_, a, b) | Expr::Point(a, b) | Expr::Index(a, b) => {
                path.push(0);
                visit(a, path, sites);
                path.pop();
                path.push(1);
                visit(b, path, sites);
                path.pop();
            }
            Expr::List(values) => {
                for (index, value) in values.iter().enumerate() {
                    path.push(index as u64);
                    visit(value, path, sites);
                    path.pop();
                }
            }
            Expr::Comprehension(bindings, body) => {
                for (index, (_, value)) in bindings.iter().enumerate() {
                    path.push(index as u64);
                    visit(value, path, sites);
                    path.pop();
                }
                path.push(u64::MAX);
                visit(body, path, sites);
                path.pop();
            }
            Expr::Sequence(start, step, end) => {
                path.push(0);
                visit(start, path, sites);
                path.pop();
                if let Some(step) = step {
                    path.push(1);
                    visit(step, path, sites);
                    path.pop();
                }
                path.push(2);
                visit(end, path, sites);
                path.pop();
            }
            Expr::With(body, bindings) => {
                path.push(0);
                visit(body, path, sites);
                path.pop();
                for (index, (_, value)) in bindings.iter().enumerate() {
                    path.push(index as u64 + 1);
                    visit(value, path, sites);
                    path.pop();
                }
            }
            Expr::Slice(start, end) => {
                if let Some(start) = start {
                    path.push(0);
                    visit(start, path, sites);
                    path.pop();
                }
                if let Some(end) = end {
                    path.push(1);
                    visit(end, path, sites);
                    path.pop();
                }
            }
            Expr::MatrixIndex(base, rows, cols) => {
                path.push(0);
                visit(base, path, sites);
                path.pop();
                if let Some(rows) = rows {
                    path.push(1);
                    visit(rows, path, sites);
                    path.pop();
                }
                if let Some(cols) = cols {
                    path.push(2);
                    visit(cols, path, sites);
                    path.pop();
                }
            }
            Expr::Piece(branches) => {
                for (index, (condition, value)) in branches.iter().enumerate() {
                    path.push((index as u64) * 2);
                    if let Some(condition) = condition {
                        visit(condition, path, sites);
                    }
                    path.pop();
                    path.push((index as u64) * 2 + 1);
                    visit(value, path, sites);
                    path.pop();
                }
            }
            Expr::CompareChain(values, _) => {
                for (index, value) in values.iter().enumerate() {
                    path.push(index as u64);
                    visit(value, path, sites);
                    path.pop();
                }
            }
            Expr::Num(_) | Expr::Bool(_) | Expr::Var(_) => {}
        }
    }
    let mut path = prefix.to_vec();
    visit(ast, &mut path, sites);
}

fn call_site(expr: &Expr, state: &EvaluationState) -> u64 {
    state
        .call_sites
        .get(&(expr as *const Expr as usize))
        .copied()
        .unwrap_or_default()
}

pub(super) fn append_value_seed(value: &Value, output: &mut Vec<u64>) {
    match value {
        Value::Number(number) => {
            output.push(1);
            output.push(if *number == 0.0 { 0 } else { number.to_bits() });
        }
        Value::Bool(value) => output.extend([2, u64::from(*value)]),
        Value::Undefined => output.push(3),
        Value::Complex(re, im) => output.extend([
            4,
            if *re == 0.0 { 0 } else { re.to_bits() },
            if *im == 0.0 { 0 } else { im.to_bits() },
        ]),
        Value::List(values) => {
            output.extend([5, values.len() as u64]);
            for value in values {
                append_value_seed(value, output);
            }
        }
        Value::Point(x, y) => output.extend([
            6,
            if *x == 0.0 { 0 } else { x.to_bits() },
            if *y == 0.0 { 0 } else { y.to_bits() },
        ]),
        Value::Point3(x, y, z) => output.extend([
            7,
            if *x == 0.0 { 0 } else { x.to_bits() },
            if *y == 0.0 { 0 } else { y.to_bits() },
            if *z == 0.0 { 0 } else { z.to_bits() },
        ]),
        Value::Vector { start, end } => {
            output.push(8);
            append_value_seed(start, output);
            append_value_seed(end, output);
        }
        _ => {
            output.push(9);
            if let Ok(bytes) = serde_json::to_vec(value) {
                let mut hash = 0xcbf2_9ce4_8422_2325_u64;
                for byte in bytes {
                    hash = (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
                }
                output.push(hash);
            }
        }
    }
}

pub(super) fn eval(
    e: &Expr,
    c: &Context,
    d: usize,
    budget: &mut EvaluationState,
) -> Result<Value, String> {
    if d > MAX_DEPTH {
        return Err("evaluation nesting is too deep".into());
    }
    if budget.remaining == 0 {
        return Err("expression evaluation exceeded its work limit".into());
    }
    budget.remaining -= 1;
    match e {
        Expr::Num(n) => Ok(Value::Number(*n)),
        Expr::Bool(b) => Ok(Value::Bool(*b)),
        Expr::Var(s) => match s.as_str() {
            "pi" | "π" => Ok(Value::Number(std::f64::consts::PI)),
            "e" => Ok(Value::Number(std::f64::consts::E)),
            "tau" => Ok(Value::Number(std::f64::consts::TAU)),
            "infinity" | "infty" | "∞" => Ok(Value::Number(f64::INFINITY)),
            "__degree" => Ok(Value::Number(match c.angle_mode {
                AngleMode::Degrees => 1.0,
                AngleMode::Radians => std::f64::consts::PI / 180.0,
            })),
            // A parameter or loop variable named `i` shadows the imaginary unit, as
            // in Desmos: in `f(i)=i+1` or `[i^2 for i=L]`, `i` is the bound value.
            "i" if c.complex_mode && !c.variables.contains_key("i") => Ok(Value::Complex(0.0, 1.0)),
            _ => match c.variables.get(s) {
                // Scalars pass every check below except a NaN number; skip the
                // size, depth and serialization walks for them.
                Some(Value::Number(n)) if !n.is_nan() => Ok(Value::Number(*n)),
                Some(Value::Bool(b)) => Ok(Value::Bool(*b)),
                Some(value) => {
                    let shared = c.variables.get_shared(s).expect("variable was just read");
                    budget.validate_variable(s, shared)?;
                    if let Value::List(items) = value {
                        budget.charge_items(items.len())?;
                    }
                    Ok(value.clone())
                }
                None => Err(format!("unknown variable '{s}'")),
            },
        },
        Expr::List(xs) => {
            // A 1×1 matrix in a list is its entry, as in Desmos: `[O,2]` is a list of
            // numbers.
            let values = xs
                .iter()
                .map(|x| {
                    eval(x, c, d + 1, budget).map(|value| match value {
                        Value::Matrix(m) if m.rows() == 1 && m.cols() == 1 => {
                            Value::Number(m.data()[0][0])
                        }
                        value => value,
                    })
                })
                .collect::<Result<Vec<_>, _>>()?;
            if values.iter().map(value_size).sum::<usize>() > MAX_VALUE_ITEMS {
                return Err("expression result is too large".into());
            }
            Ok(Value::List(values))
        }
        Expr::Point(x, y) => make_points(eval(x, c, d + 1, budget)?, eval(y, c, d + 1, budget)?),
        // `dist.random` is a draw, the same as `dist.random()`.
        Expr::Projection(value, property)
            if property == "random"
                && matches!(
                    eval(value, c, d + 1, budget),
                    Ok(Value::Distribution(_)
                        | Value::DiscreteDistribution(_)
                        | Value::MultivariateNormal { .. })
                ) =>
        {
            eval_method_call(e, value, property, &[], c, d, budget)
        }
        Expr::Projection(value, property) => {
            let value = eval(value, c, d + 1, budget)?;
            project_value(value, property, c, budget)
        }
        Expr::MethodCall(value, method, args) => eval_method_call(e, value, method, args, c, d, budget),
        Expr::Comprehension(bindings, body) => {
            // As in Desmos, the first variable changes fastest: `10a+b for a=[1,2], b=[1,2,3]` is
            // [11,21,12,22,13,23].
            let names = bindings
                .iter()
                .map(|(name, _)| name.clone())
                .collect::<Vec<_>>();
            let independent = bindings.len() > 1
                && bindings.iter().all(|(_, source)| {
                    let mut used = HashSet::new();
                    super::analysis::collect_dependencies(source, &mut Vec::new(), &mut used);
                    !names.iter().any(|name| used.contains(name))
                });
            if independent {
                let reversed = bindings.iter().rev().cloned().collect::<Vec<_>>();
                eval_for(&reversed, body, 0, c, d + 1, budget)
            } else {
                eval_for(bindings, body, 0, c, d + 1, budget)
            }
        }
        // `body with a=v` substitutes `v` for `a`, lists included: `Z[Z>3] with Z=[1...6]` filters the whole
        // list and `total(L) with L=[1,2.
        Expr::With(body, bindings) => {
            let values = bindings
                .iter()
                .map(|(name, value)| Ok((name.clone(), eval(value, c, d + 1, budget)?)))
                .collect::<Result<Vec<_>, String>>()?;
            let mut child = c.clone();
            let mut local_frame = HashMap::new();
            for (name, value) in values {
                child.variables.bind(name.clone(), value.clone());
                local_frame.insert(name, value);
            }
            let changed = local_frame.keys().cloned().collect::<HashSet<_>>();
            budget.explicit_local_scopes.push(local_frame);
            if let Err(error) = recompute_dependent_definitions(&mut child, &changed, body, d + 1, budget)
            {
                budget.explicit_local_scopes.pop();
                return Err(error);
            }
            let result = eval(body, &child, d + 1, budget);
            budget.explicit_local_scopes.pop();
            result
        }
        Expr::Sequence(start, step, end) => {
            let start = num(eval(start, c, d + 1, budget)?)?;
            let end = num(eval(end, c, d + 1, budget)?)?;
            // Without a second value the range counts by one toward its end: `[5...1]` is 5,4,3,2,1.
            let step = if let Some(second) = step {
                num(eval(second, c, d + 1, budget)?)? - start
            } else if end < start {
                -1.0
            } else {
                1.0
            };
            if step == 0.0 {
                return Err("sequence step cannot be zero".into());
            }
            let tolerance = (step.abs().max(start.abs()).max(end.abs()) * 1e-12)
                .min(step.abs() * 0.25);
            let mut result = Vec::new();
            let mut x = start;
            while if step > 0.0 {
                x <= end + tolerance
            } else {
                x >= end - tolerance
            } {
                if result.len() >= MAX_LIST_ITEMS {
                    return Err("sequence is too large".into());
                }
                let snapped = if (x - end).abs() <= tolerance { end } else { x };
                result.push(Value::Number(snapped));
                if snapped == end {
                    break;
                }
                // start + i*step does not accumulate rounding error.
                x = start + result.len() as f64 * step;
                if !x.is_finite() {
                    return Err("sequence overflow".into());
                }
            }
            budget.charge_items(result.len())?;
            Ok(Value::List(result))
        }
        Expr::Factorial(x) => match eval(x, c, d + 1, budget)? {
            Value::Undefined => Ok(Value::Undefined),
            // `L!` maps over the list, as `factorial(L)` does.
            list @ Value::List(_) => builtin(
                "factorial",
                vec![list],
                c.angle_mode,
                c.complex_mode,
                &mut budget.rng,
            ),
            v => factorial(num(v)?),
        },
        Expr::Unary(op, x) => {
            let v = eval(x, c, d + 1, budget)?;
            unary_value(op, v)
        }
        Expr::Binary(TokenKind::Caret, a, b) if matches!(b.as_ref(), Expr::Var(t) if t == "T" && !c.variables.contains_key("T")) =>
        {
            let base = eval(a, c, d + 1, budget)?;
            builtin(
                "transpose",
                vec![base],
                c.angle_mode,
                c.complex_mode,
                &mut budget.rng,
            )
        }
        Expr::Binary(op, a, b) => {
            let x = eval(a, c, d + 1, budget)?;
            // A list on the left (`L>2 and L<8`) combines element by element.
            if !matches!(x, Value::List(_)) {
                if matches!(x, Value::Undefined) && matches!(op, TokenKind::And | TokenKind::Or) {
                    // Undefined on the left still lets a decisive right operand win.
                    let y = eval(b, c, d + 1, budget)?;
                    if !matches!(y, Value::List(_) | Value::Undefined) {
                        if *op == TokenKind::Or && truth(&y)? {
                            return Ok(Value::Bool(true));
                        }
                        if *op == TokenKind::And && !truth(&y)? {
                            return Ok(Value::Bool(false));
                        }
                    }
                    return Ok(Value::Undefined);
                }
                if matches!(x, Value::Undefined) {
                    return Ok(Value::Undefined);
                }
                if *op == TokenKind::And && !truth(&x)? {
                    return Ok(Value::Bool(false));
                }
                if *op == TokenKind::Or && truth(&x)? {
                    return Ok(Value::Bool(true));
                }
            }
            let y = eval(b, c, d + 1, budget)?;
            for operand in [&x, &y] {
                if let Value::List(items) = operand {
                    budget.charge_items(items.len())?;
                }
            }
            if *op == TokenKind::Caret {
                return power_in_mode(x, y, c.complex_mode);
            }
            binary(op, x, y)
        }
        Expr::CompareChain(operands, operators) => {
            let mut previous = eval(&operands[0], c, d + 1, budget)?;
            for (index, (operator, operand)) in
                operators.iter().zip(operands.iter().skip(1)).enumerate()
            {
                let next = eval(operand, c, d + 1, budget)?;
                if matches!(previous, Value::List(_)) || matches!(next, Value::List(_)) {
                    let mut values = vec![previous, next];
                    for operand in &operands[index + 2..] {
                        values.push(eval(operand, c, d + 1, budget)?);
                    }
                    return compare_lists(&values, &operators[index..]);
                }
                let holds = binary(operator, previous, next.clone())?;
                if matches!(holds, Value::Undefined) {
                    return Ok(Value::Undefined);
                }
                if !truth(&holds)? {
                    return Ok(Value::Bool(false));
                }
                previous = next;
            }
            Ok(Value::Bool(true))
        }
        Expr::Call(name, args) if name == "if" => {
            if args.len() != 3 {
                return Err("if expects three arguments".into());
            }
            let condition = eval(&args[0], c, d + 1, budget)?;
            if !matches!(condition, Value::Undefined) && truth(&condition)? {
                eval(&args[1], c, d + 1, budget)
            } else {
                eval(&args[2], c, d + 1, budget)
            }
        }
        Expr::Call(name, args)
            if matches!(name.as_str(), "sum" | "total" | "prod" | "product")
                && (args.len() == 4 || args.len() == 5) =>
        {
            let variable = match &args[1] {
                Expr::Var(s) => s,
                _ => return Err("aggregate variable must be an identifier".into()),
            };
            let start = num(eval(&args[2], c, d + 1, budget)?)?.ceil();
            let end = num(eval(&args[3], c, d + 1, budget)?)?.floor();
            let step = if args.len() == 5 {
                num(eval(&args[4], c, d + 1, budget)?)?
            } else {
                1.0
            };
            if step == 0.0 || step.fract() != 0.0 {
                return Err("aggregate step must be a nonzero integer".into());
            }
            let mut child = c.clone();
            let mut x = start;
            let mut count = 0usize;
            let is_product = matches!(name.as_str(), "prod" | "product");
            let mut result = if is_product { 1.0 } else { 0.0 };
            let mut correction = 0.0;
            // Set once a term is a point or a list, or is undefined; numbers never pay for it.
            let mut general: Option<Value> = None;
            // One scope frame for the whole loop, updated in place each iteration.
            budget
                .explicit_local_scopes
                .push(HashMap::from([(variable.clone(), Value::Number(x))]));
            let mut first = true;
            let looped = (|| -> Result<(), String> {
                while if step > 0.0 { x <= end } else { x >= end } {
                    if count >= MAX_LIST_ITEMS {
                        return Err("aggregate range is too large".into());
                    }
                    if first {
                        child.variables.bind(variable.clone(), Value::Number(x));
                        first = false;
                    } else {
                        *child
                            .variables
                            .get_mut(variable)
                            .expect("loop variable was inserted") = Value::Number(x);
                        *budget
                            .explicit_local_scopes
                            .last_mut()
                            .and_then(|frame| frame.get_mut(variable))
                            .expect("loop scope frame is on top") = Value::Number(x);
                    }
                    let value = eval(&args[0], &child, d + 1, budget)?;
                    if general.is_some()
                        || matches!(
                            value,
                            Value::List(_) | Value::Point(..) | Value::Point3(..) | Value::Undefined
                        )
                    {
                        if let Value::List(items) = &value {
                            budget.charge_items(items.len())?;
                        }
                        let op = if is_product { TokenKind::Star } else { TokenKind::Plus };
                        general = Some(match general.take() {
                            Some(total) => binary(&op, total, value)?,
                            None if count == 0 => value,
                            None => binary(&op, Value::Number(result), value)?,
                        });
                        x += step;
                        count += 1;
                        continue;
                    }
                    let value = num(value)?;
                    if is_product {
                        result *= value;
                    } else {
                        let adjusted = value - correction;
                        let next = result + adjusted;
                        correction = (next - result) - adjusted;
                        result = next;
                    }
                    if !result.is_finite() {
                        return Err("aggregate produced a non-finite result".into());
                    }
                    x += step;
                    count += 1;
                }
                Ok(())
            })();
            budget.explicit_local_scopes.pop();
            looped?;
            match general {
                Some(total) => Ok(total),
                None => finite(result),
            }
        }
        Expr::Call(name, args)
            if matches!(name.as_str(), "derivative" | "diff") && args.len() == 2 =>
        {
            let variable = match &args[1] {
                Expr::Var(s) => s,
                _ => return Err("derivative variable must be an identifier".into()),
            };
            let derivative = differentiation::differentiate(&args[0], variable, c, 1)?;
            eval(&derivative, c, d + 1, budget)
        }
        Expr::Call(name, args)
            if matches!(name.as_str(), "speed" | "speed_at") && args.len() == 3 =>
        {
            let variable = match &args[1] {
                Expr::Var(s) => s,
                _ => return Err("speed variable must be an identifier".into()),
            };
            let at = eval(&args[2], c, d + 1, budget)?;
            let derivative = differentiation::differentiate(&args[0], variable, c, 1)?;
            let mut child = c.clone();
            child.variables.bind(variable.clone(), at.clone());
            budget
                .explicit_local_scopes
                .push(HashMap::from([(variable.clone(), at)]));
            let value = eval(&derivative, &child, d + 1, budget);
            budget.explicit_local_scopes.pop();
            finite(vector_norm(value?)?)
        }
        Expr::Call(name, args) if name == "is_defined" && args.len() == 1 => {
            // Symbolic derivatives retain the source expression's domain.
            match eval(&args[0], c, d + 1, budget) {
                Ok(Value::Undefined) | Err(_) => Ok(Value::Bool(false)),
                Ok(_) => Ok(Value::Bool(true)),
            }
        }
        Expr::Call(name, args) if name == "restrict" && args.len() == 2 => {
            let condition = eval(&args[1], c, d + 1, budget)?;
            match condition {
                Value::Bool(false) | Value::Undefined => Ok(Value::Undefined),
                Value::Bool(true) => eval(&args[0], c, d + 1, budget),
                Value::List(conditions) => {
                    let mut mask = Vec::with_capacity(conditions.len());
                    for condition in conditions {
                        match condition {
                            Value::Bool(value) => mask.push(value),
                            Value::Undefined => mask.push(false),
                            _ => return Err("domain restriction must be boolean".into()),
                        }
                    }
                    if !mask.iter().any(|accepted| *accepted) {
                        return Ok(Value::List(vec![Value::Undefined; mask.len()]));
                    }
                    let body = eval(&args[0], c, d + 1, budget)?;
                    let Value::List(values) = body else {
                        return Ok(Value::List(
                            mask.into_iter()
                                .map(|accepted| {
                                    if accepted {
                                        body.clone()
                                    } else {
                                        Value::Undefined
                                    }
                                })
                                .collect(),
                        ));
                    };
                    let count = mask.len().min(values.len());
                    Ok(Value::List(
                        mask.into_iter()
                            .zip(values)
                            .take(count)
                            .map(
                                |(accepted, value)| {
                                    if accepted { value } else { Value::Undefined }
                                },
                            )
                            .collect(),
                    ))
                }
                _ => Err("domain restriction must be boolean".into()),
            }
        }
        Expr::Call(name, args) if name == "derivative_at" && args.len() >= 3 => {
            let function_name = match &args[0] {
                Expr::Var(name) => name,
                _ => return Err("prime notation requires a named function".into()),
            };
            let order = match args[args.len() - 1] {
                Expr::Num(order) if order.fract() == 0.0 && (1.0..=6.0).contains(&order) => {
                    order as usize
                }
                _ => return Err("derivative order must be an integer from 1 to 6".into()),
            };
            let function = c
                .functions
                .get(function_name)
                .ok_or_else(|| format!("unknown function '{function_name}'"))?;
            if function.parameters.len() != args.len() - 2 {
                return Err(format!(
                    "{} expects {} derivative arguments",
                    function_name,
                    function.parameters.len()
                ));
            }
            let at = args[1..args.len() - 1]
                .iter()
                .map(|arg| eval(arg, c, d + 1, budget))
                .collect::<Result<Vec<_>, _>>()?;
            let function_body = compile(&function.body)?;
            if c.complex_mode
                && at.first().is_some_and(|value| match value {
                    Value::Number(_) => true,
                    Value::Complex(_, imaginary) => *imaginary == 0.0,
                    _ => false,
                })
                && collect_call_names(&function_body.ast).contains("abs")
            {
                return Err("complex absolute value is not differentiable on the real axis".into());
            }
            let derivative = cached_derivative(function_name, &function_body, order, c)?;
            let mut child = c.clone();
            let mut scope = HashMap::new();
            for (parameter, value) in function.parameters.iter().zip(at) {
                child.variables.bind(parameter.clone(), value.clone());
                scope.insert(parameter.clone(), value);
            }
            // Differentiating drops names whose derivative is zero, so check
            // them here: `g'(1)` must fail where `g(1)` would.
            for name in derivative.free.iter() {
                let bound = child.variables.contains_key(name)
                    || (name == "i" && c.complex_mode)
                    || budget
                        .explicit_local_scopes
                        .iter()
                        .any(|scope| scope.contains_key(name));
                if !bound {
                    return Err(format!("unknown variable '{name}'"));
                }
            }
            let derivative = &derivative.expr;
            budget.explicit_local_scopes.push(scope);
            let result = eval(derivative, &child, d + 1, budget);
            budget.explicit_local_scopes.pop();
            result
        }
        Expr::Call(name, args)
            if matches!(name.as_str(), "integral" | "integrate") && args.len() == 4 =>
        {
            eval_integral(args, c, d, budget)
        }
        // A function the user defined under one of these names wins, so existing graphs keep working.
        Expr::Call(name, args) if numeric::is_form(name, args.len()) && !c.functions.contains_key(name) => {
            numeric::eval_form(name, args, c, d, budget)
        }
        Expr::Call(name, args) if name.eq_ignore_ascii_case("polarcoords") => {
            if args.len() != 1 {
                return Err("polarcoords expects 1 argument".into());
            }
            let Value::Point(x, y) = eval(&args[0], c, d + 1, budget)? else {
                return Err("polarcoords expects a 2D point".into());
            };
            let angle = y.atan2(x);
            let radius = x.hypot(y);
            if !radius.is_finite() {
                return Err("polar radius is not finite".into());
            }
            Ok(Value::Point(
                radius,
                if c.angle_mode == AngleMode::Degrees {
                    angle.to_degrees()
                } else {
                    angle
                },
            ))
        }
        Expr::Call(name, args) if curves::is_operation(&name.to_ascii_lowercase()) => {
            let expanded = curves::expand(&name.to_ascii_lowercase(), args, c)?;
            eval(&expanded, c, d + 1, budget)
        }
        Expr::Call(name, args) => eval_call(name, args, c, d, call_site(e, budget), budget),
        Expr::Slice(_, _) => Err("open-ended slices are valid only inside list indexing".into()),
        Expr::MatrixIndex(base, rows, cols) => {
            let base = eval(base, c, d + 1, budget)?;
            let Some(matrix) = (match base {
                Value::Matrix(matrix) => Some(matrix),
                other => nested_matrix(&other),
            }) else {
                return Err("semicolon indexing expects a matrix".into());
            };
            let (row_indices, row_scalar) =
                eval_matrix_axis(rows.as_deref(), matrix.rows(), c, d + 1, budget)?;
            let (col_indices, col_scalar) =
                eval_matrix_axis(cols.as_deref(), matrix.cols(), c, d + 1, budget)?;
            let in_range = |axis: Option<Vec<Option<usize>>>| {
                axis.map(|a| a.into_iter().collect::<Option<Vec<_>>>())
            };
            let (Some(row_indices), Some(col_indices)) = (
                in_range(row_indices).map_or(Some(None), |a| a.map(Some)),
                in_range(col_indices).map_or(Some(None), |a| a.map(Some)),
            ) else {
                // A single entry out of range is undefined, as `L[4]` is for a list of
                // three; a block cannot have holes.
                if row_scalar && col_scalar {
                    return Ok(Value::Undefined);
                }
                return Err("matrix index is out of range".into());
            };
            let selected = matrix.select(row_indices.as_deref(), col_indices.as_deref())?;
            if row_scalar && col_scalar {
                finite(selected.data()[0][0])
            } else {
                Ok(Value::Matrix(selected))
            }
        }
        Expr::Index(a, b) if shared_list_variable_exists(a, c) => {
            let base = shared_list_variable(a, c, d + 1, budget).expect("checked above")?;
            let Value::List(xs) = base.as_ref() else {
                unreachable!("shared variables are lists")
            };
            if let Expr::Slice(start, end) = b.as_ref() {
                let first = start
                    .as_deref()
                    .map(|expr| eval(expr, c, d + 1, budget).and_then(num))
                    .transpose()?
                    .unwrap_or(1.0);
                let last = end
                    .as_deref()
                    .map(|expr| eval(expr, c, d + 1, budget).and_then(num))
                    .transpose()?
                    .unwrap_or(xs.len() as f64);
                let (first, last) = validate_slice_bounds(first, last, xs.len())?;
                return Ok(Value::List(xs[first..last].to_vec()));
            }
            match eval(b, c, d + 1, budget)? {
                Value::List(indices) => {
                    if !indices.is_empty() && indices.iter().all(|i| matches!(i, Value::Bool(_))) {
                        if indices.len() != xs.len() {
                            return Err(
                                "boolean index list must match the indexed list length".into()
                            );
                        }
                        Ok(Value::List(
                            xs.iter()
                                .zip(indices)
                                .filter_map(|(x, i)| {
                                    if matches!(i, Value::Bool(true)) {
                                        Some(x.clone())
                                    } else {
                                        None
                                    }
                                })
                                .collect(),
                        ))
                    } else {
                        if indices.len() > MAX_LIST_ITEMS {
                            return Err("index list is too large".into());
                        }
                        let mut selected = Vec::with_capacity(indices.len());
                        for i in indices {
                            let i = num(i)?;
                            selected.push(
                                list_position(i, xs.len())
                                    .map_or(Value::Undefined, |i| xs[i].clone()),
                            );
                        }
                        Ok(Value::List(selected))
                    }
                }
                Value::Bool(keep) => Ok(Value::List(if keep { xs.clone() } else { Vec::new() })),
                index => {
                    let i = num(index)?;
                    Ok(list_position(i, xs.len()).map_or(Value::Undefined, |i| xs[i].clone()))
                }
            }
        }
        Expr::Index(a, b) => {
            let base = eval(a, c, d + 1, budget)?;
            if let Value::List(xs) = &base
                && let Expr::Slice(start, end) = b.as_ref()
            {
                let first = start
                    .as_deref()
                    .map(|expr| eval(expr, c, d + 1, budget).and_then(num))
                    .transpose()?
                    .unwrap_or(1.0);
                let last = end
                    .as_deref()
                    .map(|expr| eval(expr, c, d + 1, budget).and_then(num))
                    .transpose()?
                    .unwrap_or(xs.len() as f64);
                let (first, last) = validate_slice_bounds(first, last, xs.len())?;
                return Ok(Value::List(xs[first..last].to_vec()));
            }
            let index = eval(b, c, d + 1, budget)?;
            match (base, index) {
                (Value::List(xs), Value::List(indices)) => {
                    if !indices.is_empty() && indices.iter().all(|i| matches!(i, Value::Bool(_))) {
                        if indices.len() != xs.len() {
                            return Err(
                                "boolean index list must match the indexed list length".into()
                            );
                        }
                        Ok(Value::List(
                            xs.into_iter()
                                .zip(indices)
                                .filter_map(|(x, i)| {
                                    if matches!(i, Value::Bool(true)) {
                                        Some(x)
                                    } else {
                                        None
                                    }
                                })
                                .collect(),
                        ))
                    } else {
                        if indices.len() > MAX_LIST_ITEMS {
                            return Err("index list is too large".into());
                        }
                        let mut selected = Vec::with_capacity(indices.len());
                        // As in Desmos, indices round down and those out of range
                        // pick undefined: `[10,20,30][[1.5,5]]` is [10, undefined].
                        for i in indices {
                            let i = num(i)?;
                            selected.push(
                                list_position(i, xs.len())
                                    .map_or(Value::Undefined, |i| xs[i].clone()),
                            );
                        }
                        Ok(Value::List(selected))
                    }
                }
                // A condition that does not depend on the items keeps all of
                // them or none, as a filter with a constant predicate.
                (Value::List(xs), Value::Bool(keep)) => {
                    Ok(Value::List(if keep { xs } else { Vec::new() }))
                }
                (Value::List(xs), index) => {
                    let i = num(index)?;
                    Ok(list_position(i, xs.len()).map_or(Value::Undefined, |i| xs[i].clone()))
                }
                _ => Err("indexing expects a list".into()),
            }
        }
        Expr::Piece(branches) => {
            for (index, (cond, val)) in branches.iter().enumerate() {
                let Some(cond) = cond else {
                    return eval(val, c, d + 1, budget);
                };
                match eval(cond, c, d + 1, budget)? {
                    Value::List(mask) => {
                        return eval_list_piecewise(
                            mask,
                            val,
                            &branches[index + 1..],
                            c,
                            d,
                            budget,
                        );
                    }
                    Value::Undefined => {}
                    value if truth(&value)? => return eval(val, c, d + 1, budget),
                    _ => {}
                }
            }
            Ok(Value::Undefined)
        }
    }
}

/// `value.property`: a property of the value, else a one-argument builtin of that name (`z.real`).
fn project_value(
    value: Value,
    property: &str,
    c: &Context,
    budget: &mut EvaluationState,
) -> Result<Value, String> {
    let error = match project(value.clone(), property) {
        Ok(result) => return Ok(result),
        Err(error) => error,
    };
    // `L.max` is `max(L)`: a function applies to the whole value first.
    if is_builtin_function(property)
        && let Ok(result) = builtin(
            property,
            vec![value.clone()],
            c.angle_mode,
            c.complex_mode,
            &mut budget.rng,
        )
    {
        return Ok(result);
    }
    // A property a list does not have belongs to its items: `[c_1, c_2].radius`.
    if let Value::List(items) = value {
        return items
            .into_iter()
            .map(|item| match item {
                Value::Undefined => Ok(Value::Undefined),
                item => project_value(item, property, c, budget),
            })
            .collect::<Result<Vec<_>, _>>()
            .map(Value::List)
            .map_err(|_| error);
    }
    Err(error)
}

fn eval_method_call(
    e: &Expr,
    value: &Expr,
    method: &str,
    args: &[Expr],
    c: &Context,
    d: usize,
    budget: &mut EvaluationState,
) -> Result<Value, String> {
    let value = eval(value, c, d + 1, budget)?;
    let args = args
        .iter()
        .map(|a| eval(a, c, d + 1, budget))
        .collect::<Result<Vec<_>, _>>()?;

            if c.random_mode == RandomMode::LegacyStream {
                method_call_or_builtin(value, method, args, c, &mut budget.rng)
            } else {
                let mut seeds = Vec::new();
                append_value_seed(&value, &mut seeds);
                for arg in &args {
                    append_value_seed(arg, &mut seeds);
                }
                let seed = crate::random::derive_seed(
                    c.random_seed,
                    &c.expression_id,
                    call_site(e, budget),
                    &budget.call_path,
                    &seeds,
                );
                let mut rng = crate::statistics::SeededRng::new(seed);
                method_call_or_builtin(value, method, args, c, &mut rng)
            }
}

thread_local! {
    /// Symbolic derivatives of named functions. `f'(x)` inside an integral or on a
    /// sampled curve is evaluated thousands of times; differentiating once is enough.
    static DERIVATIVES: std::cell::RefCell<HashMap<String, std::rc::Rc<Derivative>>> =
        std::cell::RefCell::new(HashMap::new());
}
const MAX_CACHED_DERIVATIVES: usize = 256;

struct Derivative {
    expr: Expr,
    /// Names the function reads besides its parameters, including through the
    /// functions it calls.
    free: Vec<String>,
}

/// The derivative of `function_name` depends only on the definitions it reaches (functions are inlined
/// through the chain rule), the angle mode and complex mode; never on variable values.
fn cached_derivative(
    function_name: &str,
    body: &super::CompiledExpression,
    order: usize,
    c: &Context,
) -> Result<std::rc::Rc<Derivative>, String> {
    let key = derivative_key(function_name, order, c);
    if let Some(hit) = DERIVATIVES.with(|cache| cache.borrow().get(&key).cloned()) {
        return Ok(hit);
    }
    let function = &c.functions[function_name];
    let expr = differentiation::differentiate(&body.ast, &function.parameters[0], c, order)?;
    let mut free: Vec<String> = super::functions::expanded_dependencies(body, c)
        .into_iter()
        .filter(|name| !function.parameters.contains(name) && !c.functions.contains_key(name))
        .collect();
    free.sort();
    let derivative = std::rc::Rc::new(Derivative { expr, free });
    DERIVATIVES.with(|cache| {
        let mut cache = cache.borrow_mut();
        if cache.len() >= MAX_CACHED_DERIVATIVES {
            cache.clear();
        }
        cache.insert(key, derivative.clone());
    });
    Ok(derivative)
}
fn derivative_key(function_name: &str, order: usize, c: &Context) -> String {
    let mut key = format!(
        "{function_name}'{order}|{:?}|{}",
        c.angle_mode, c.complex_mode
    );
    let mut pending = vec![function_name.to_string()];
    let mut seen = std::collections::HashSet::new();
    while let Some(name) = pending.pop() {
        if !seen.insert(name.clone()) {
            continue;
        }
        let Some(function) = c.functions.get(&name) else {
            continue;
        };
        key.push('|');
        key.push_str(&name);
        key.push('(');
        key.push_str(&function.parameters.join(","));
        key.push_str(")=");
        key.push_str(&function.body);
        // Every identifier that names a function may be inlined; reading too
        // many only makes the key longer.
        let bytes = function.body.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i].is_ascii_alphabetic() || bytes[i] == b'_' {
                let start = i;
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                let word = &function.body[start..i];
                if c.functions.contains_key(word) && !seen.contains(word) {
                    pending.push(word.to_string());
                }
            } else {
                i += 1;
            }
        }
    }
    key
}

