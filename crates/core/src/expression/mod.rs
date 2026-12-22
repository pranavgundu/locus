//! Expression syntax, values, evaluation, and compilation.

use std::collections::HashMap;

mod ast;
mod curves;
mod differentiation;
mod fast;
mod limits;
pub mod symbolic;
mod zeros;
pub(crate) use curves::coordinate_sources;
pub use fast::{Bound, BoundInfo, FastProgram, FillRelation, Simplified};
mod analysis;
mod arithmetic;
mod builtins;
mod catalog;
mod collections;
mod context;
mod evaluation;
mod functions;
mod integrals;
mod numeric;
pub(crate) use integrals::integral_feature_breakpoints_for_source;
mod methods;
mod normalize;
mod parser;
mod recursion;
mod signatures;
#[cfg(test)]
mod tests;
mod values;

use analysis::{collect_call_names, collect_dependencies, collect_function_calls};
use arithmetic::{
    as_complex, binary, c_cos, c_cosh, c_div, c_exp, c_ln, c_mul, c_sin, c_sinh, c_sqrt, complex_value,
    finite, power_in_mode, real_nth_root, real_power,
};
pub use ast::CompiledExpression;
use ast::{Expr, Token, TokenKind};
use builtins::{builtin, draws_random_numbers, factorial, reduce_borrowed_list};
#[cfg(test)]
use catalog::BUILTIN_NAMES;
pub use catalog::is_builtin_function;
pub use signatures::{FunctionInfo, function_catalog};
pub(crate) use catalog::is_reserved_call;
use collections::{compare_lists, eval_for, eval_list_piecewise, nested_matrix};
pub use context::{AngleMode, Context, FunctionDef, RandomMode, SharedMap, Variables};
use evaluation::{
    EvaluationState, append_value_seed, eval, register_call_sites, shared_list_variable,
};
use functions::{
    eval_call, eval_function_frame, function_base_context, recompute_dependent_definitions,
    shadowed,
};
use integrals::eval_integral;
use limits::{
    MAX_DEPTH, MAX_EVAL_STEPS, MAX_FUNCTION_CALL_DEPTH, MAX_LIST_ITEMS, MAX_RECURSION_TERMS,
    MAX_SOURCE_BYTES, MAX_SYNTAX_DEPTH, MAX_TOKENS, MAX_VALUE_ITEMS,
};
use methods::{distribution_method, method_call_or_builtin, multivariate_cholesky};
pub(crate) use normalize::normalize_symbols;
pub(crate) use limits::MAX_SYNTAX_DEPTH as MAX_NESTING;
use normalize::{
    normalize_absolute_bars, normalize_domain_restriction, normalize_function_prefixes,
    normalize_latex, normalize_leibniz_notation, normalize_prime_notation,
};
pub use parser::implicit_products;
use recursion::{
    eval_recursive_2d, eval_recursive_fractional, recursive_component, recursive_key,
    recursive_prefix,
};
pub use values::Value;
use values::{
    as_list, eval_matrix_axis, magnitude, make_points, num, numeric_values, point_coordinates,
    point_from_coordinates, positive_count, project, settle_infinite, to_geometry_vec2,
    to_geometry_vec3, truth, unary_value, validate_slice_bounds, validate_typed_value, value_depth,
    value_size, vector_components, vector_from_components, vector_norm,
};

pub fn evaluate(source: &str, context: &Context) -> Result<Value, String> {
    compile(source)?.evaluate(context)
}

/// The error for calling `name` with a number of arguments other than `count`.
pub(crate) fn wrong_count(name: &str, count: usize) -> String {
    format!("{name} expects {count} argument{}", if count == 1 { "" } else { "s" })
}

pub fn compile(source: &str) -> Result<CompiledExpression, String> {
    compile_shared(source).map(|compiled| (*compiled).clone())
}

/// Entries kept by the per-thread compile cache.
const COMPILE_CACHE_CAPACITY: usize = 512;
/// Sources longer than this are compiled without caching.
const COMPILE_CACHE_MAX_SOURCE: usize = 4096;

#[derive(Default)]
struct CompileCache {
    entries: HashMap<String, (u64, std::sync::Arc<CompiledExpression>)>,
    tick: u64,
}

thread_local! {
    static COMPILE_CACHE: std::cell::RefCell<CompileCache> = std::cell::RefCell::new(CompileCache::default());
}

/// `compile`, memoized per thread (bounded, least recently used evicted first).
pub fn compile_shared(source: &str) -> Result<std::sync::Arc<CompiledExpression>, String> {
    if source.len() > COMPILE_CACHE_MAX_SOURCE {
        return compile_uncached(source).map(std::sync::Arc::new);
    }
    let hit = COMPILE_CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        cache.tick += 1;
        let tick = cache.tick;
        cache.entries.get_mut(source).map(|entry| {
            entry.0 = tick;
            entry.1.clone()
        })
    });
    if let Some(hit) = hit {
        return Ok(hit);
    }
    let compiled = std::sync::Arc::new(compile_uncached(source)?);
    COMPILE_CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        if cache.entries.len() >= COMPILE_CACHE_CAPACITY
            && let Some(oldest) = cache
                .entries
                .iter()
                .min_by_key(|(_, entry)| entry.0)
                .map(|(key, _)| key.clone())
        {
            cache.entries.remove(&oldest);
        }
        cache.tick += 1;
        let tick = cache.tick;
        cache.entries.insert(source.to_string(), (tick, compiled.clone()));
    });
    Ok(compiled)
}

fn compile_uncached(source: &str) -> Result<CompiledExpression, String> {
    let symbols = normalize_symbols(source);
    let leibniz = normalize_leibniz_notation(&symbols)?;
    let primed = normalize_prime_notation(&leibniz)?;
    let latex = normalize_latex(&primed)?;
    let prefixed = normalize_function_prefixes(&latex);
    let domain = normalize_domain_restriction(&prefixed)?;
    let normalized = normalize_absolute_bars(&domain)?;
    parser::parse(&normalized)
}

/// Normalize a bound input using the same syntax as expression parsing. Solvers
/// must bind aliases (e.g. α -> alpha) rather than the user's original spelling.
pub fn input_identifier(source: &str) -> Result<String, String> {
    match compile(source.trim())?.ast {
        Expr::Var(name) if !matches!(name.as_str(), "pi" | "e" | "tau" | "__degree") => Ok(name),
        _ => Err("input must be a single variable identifier".into()),
    }
}

pub fn differentiate(
    source: &str,
    variable: &str,
    order: usize,
    context: &Context,
) -> Result<String, String> {
    let expression = compile(source)?;
    let variable = normalize_symbols(variable);
    let derivative =
        differentiation::differentiate(&expression.ast, variable.trim(), context, order)?;
    differentiation::format_expression(&derivative)
}
impl CompiledExpression {
    pub fn evaluate(&self, context: &Context) -> Result<Value, String> {
        let mut budget = EvaluationState::new(context.random_seed);
        let mut shared = context.call_results.lock();
        if let Some(memo) = shared.as_deref_mut() {
            memo.lend(context, &mut budget);
        }
        register_call_sites(&self.ast, &[], &mut budget.call_sites);
        let value = eval(&self.ast, context, 0, &mut budget);
        if let Some(memo) = shared.as_deref_mut() {
            memo.keep(&mut budget);
        }
        let value = value?;
        if value_size(&value) > MAX_VALUE_ITEMS {
            return Err("expression result is too large".into());
        }
        Ok(settle_infinite(value))
    }

    /// Variables read directly or by user functions called by this expression.
    pub(crate) fn dependencies_with_functions(&self, context: &Context) -> std::collections::HashSet<String> {
        functions::expanded_dependencies(self, context)
    }

    pub fn dependencies(&self) -> std::collections::HashSet<String> {
        let mut output = std::collections::HashSet::new();
        collect_dependencies(&self.ast, &mut Vec::new(), &mut output);
        output
    }

    pub fn function_calls(&self) -> std::collections::HashSet<String> {
        let mut output = std::collections::HashSet::new();
        collect_function_calls(&self.ast, &mut output);
        output
    }

    /// The builtin and channel expressions of a top-level color call such as `rgb(a, b, c)` or `hsv(h, s, v,
    /// alpha)`, so each channel can be evaluated separately.
    pub fn color_channels(&self, context: &Context) -> Option<(String, Vec<CompiledExpression>)> {
        let Expr::Call(name, args) = &self.ast else {
            return None;
        };
        let color = matches!(
            name.as_str(),
            "rgb" | "rgb255" | "hsv" | "okhsv" | "oklab" | "oklch"
        );
        if !color || !(3..=4).contains(&args.len()) || context.functions.contains_key(name) {
            return None;
        }
        Some((
            name.clone(),
            args.iter()
                .map(|arg| CompiledExpression { ast: arg.clone() })
                .collect(),
        ))
    }
}

/// What a color builtin returns for channels that are already evaluated: the
/// same value as evaluating the call with these numbers as its arguments.
pub fn color_from_channels(name: &str, channels: &[f64], context: &Context) -> Result<Value, String> {
    // Color builtins draw no random numbers; the generator is never read.
    let mut rng = crate::statistics::SeededRng::new(0);
    let values = channels.iter().map(|channel| Value::Number(*channel)).collect();
    builtin(name, values, context.angle_mode, context.complex_mode, &mut rng).map(settle_infinite)
}

pub fn evaluate_number(source: &str, variables: &HashMap<String, f64>) -> Result<f64, String> {
    let c = Context {
        variables: variables
            .iter()
            .map(|(k, v)| (k.clone(), Value::Number(*v)))
            .collect(),
        functions: SharedMap::new(),
        ..Context::default()
    };
    evaluate(source, &c)?.as_number()
}
