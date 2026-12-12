//! A corpus of published equations (classical curves and functions from Wikipedia's
//! curve lists, the UCI 3DXM gallery and hand-checked classics), pushed through the
//! LaTeX reader and the graph sampler. `tests/data/curve_corpus.tsv` holds one
//! `origin<TAB>latex` row per equation.
//!
//! Three things are checked for every row that the engine accepts:
//!   * the sampler returns without panicking and every coordinate is finite;
//!   * output size stays within the sampler's own budgets;
//!   * each contour vertex of an `lhs = rhs` row satisfies the equation, and each
//!     vertex of a `y = f(x)` row equals the interpreter's value of `f`.
//!
//! Rows the engine rejects, or whose output breaks those properties, are listed in
//! `tests/data/curve_corpus_known.txt`. That file is a ratchet: a new failure is a
//! regression, and a listed row that now passes must be removed (run with
//! `UPDATE_CORPUS=1` to rewrite it after reviewing the report this test prints).
use locus_core::api::execute_json;
use locus_core::expression::{Context, Value, evaluate};
use serde_json::{Value as Json, json};
use std::collections::BTreeSet;

const CORPUS: &str = include_str!("data/curve_corpus.tsv");
const KNOWN: &str = include_str!("data/curve_corpus_known.txt");
#[allow(clippy::approx_constant)] // 6.28 is a slider value, not TAU
const PARAMETERS: &[(&str, f64)] = &[
    ("a", 2.0),
    ("b", 1.5),
    ("c", 1.0),
    ("d", 0.5),
    ("k", 3.0),
    ("m", 2.0),
    ("n", 3.0),
    ("p", 1.0),
    ("q", 2.0),
    ("s", 1.0),
    ("RR", 2.0),
    ("bb", 1.0),
    ("L", 1.5),
    ("growth", 0.2),
    ("xfrequency", 3.0),
    ("yfrequency", 2.0),
    ("tmax", 6.28),
    ("exponent", 1.0),
    ("param", 2.0),
    ("stick", 1.0),
];

fn context() -> Context {
    let mut context = Context::default();
    for (name, value) in PARAMETERS {
        context
            .variables
            .insert((*name).into(), Value::Number(*value));
    }
    context
}

/// The row's `lhs`/`rhs` when its single top-level `=` splits it.
fn sides(source: &str) -> Option<(String, String)> {
    let mut depth = 0i32;
    let mut split = None;
    let chars: Vec<char> = source.chars().collect();
    for (i, c) in chars.iter().enumerate() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            '=' if depth == 0 => {
                let before = i.checked_sub(1).map(|j| chars[j]);
                let after = chars.get(i + 1);
                if matches!(before, Some('<' | '>' | '!' | '=')) || after == Some(&'=') {
                    return None;
                }
                if split.replace(i).is_some() {
                    return None;
                }
            }
            _ => {}
        }
    }
    let i = split?;
    Some((
        chars[..i].iter().collect::<String>().trim().to_string(),
        chars[i + 1..].iter().collect::<String>().trim().to_string(),
    ))
}

fn number(context: &Context, source: &str, x: f64, y: f64) -> Option<f64> {
    let mut context = context.clone();
    context.variables.insert("x".into(), Value::Number(x));
    context.variables.insert("y".into(), Value::Number(y));
    match evaluate(source, &context).ok()? {
        Value::Number(n) => Some(n),
        _ => None,
    }
}

/// `None` when the row passes, otherwise why it does not.
fn check(latex: &str) -> Option<String> {
    let source = match latex.strip_prefix("src:") {
        Some(source) => source.to_string(),
        None => match locus_core::latex::to_source(latex) {
            Ok(source) => source,
            Err(error) => return Some(format!("latex: {error}")),
        },
    };
    let viewport = json!({"x_min": -6.0, "x_max": 6.0, "y_min": -4.0, "y_max": 4.0});
    let variables: serde_json::Map<String, Json> = PARAMETERS
        .iter()
        .map(|(name, value)| ((*name).into(), json!({"type": "number", "value": value})))
        .collect();
    let request = json!({
        "operation": "graph_source", "id": "g", "source": source, "viewport": viewport,
        "options": {"samples": 600, "discontinuity_threshold": 8, "contour_resolution": 100},
        "context": {"variables": variables},
    });
    let response = std::panic::catch_unwind(|| execute_json(&request.to_string()));
    let response = match response {
        Err(_) => return Some("panic".into()),
        Ok(Err(error)) => return Some(format!("engine: {error}")),
        Ok(Ok(text)) => text,
    };
    let graphs: Json = serde_json::from_str(&response).unwrap();
    let Some(graph) = graphs.get(0) else {
        return Some("no graph".into());
    };
    let context = context();
    let mut vertices = 0usize;
    let mut worst: f64 = 0.0;
    let equation = sides(&source);
    let explicit = equation
        .as_ref()
        .filter(|(lhs, _)| lhs == "y")
        .map(|(_, rhs)| rhs.clone());
    for (family, paths) in [
        ("segments", &graph["segments"]),
        ("contours", &graph["contours"]),
    ] {
        for path in paths.as_array().into_iter().flatten() {
            for point in path.as_array().into_iter().flatten() {
                let (x, y) = (point["x"].as_f64(), point["y"].as_f64());
                let (Some(x), Some(y)) = (x, y) else {
                    return Some(format!("non-finite coordinate in {family}"));
                };
                vertices += 1;
                // Residual of an implicit row, scaled by the size of its terms.
                // Only checked where the row is a function of x and y alone.
                if let (Some((lhs, rhs)), "contours") = (&equation, family)
                    && !source.contains("theta")
                    && let (Some(l), Some(r)) =
                        (number(&context, lhs, x, y), number(&context, rhs, x, y))
                {
                    worst = worst.max((l - r).abs() / (1.0 + l.abs() + r.abs()));
                }
                if let (Some(rhs), "segments") = (&explicit, family)
                    && let Some(value) = number(&context, rhs, x, y)
                {
                    worst = worst.max((value - y).abs() / (1.0 + value.abs()));
                }
            }
        }
    }
    if vertices > 400_000 {
        return Some(format!("{vertices} vertices"));
    }
    if worst > 1e-5 {
        return Some(format!("vertex off the curve by {worst:.1e}"));
    }
    None
}

fn rows() -> Vec<(&'static str, &'static str)> {
    CORPUS
        .lines()
        .filter(|line| !line.trim().is_empty() && !line.starts_with('#'))
        .filter_map(|line| line.split_once('\t'))
        .collect()
}

#[test]
fn published_equations_sample_and_satisfy_their_equations() {
    let rows = rows();
    assert!(rows.len() > 100, "corpus missing: {} rows", rows.len());
    let known: BTreeSet<&str> = KNOWN
        .lines()
        .filter_map(|line| line.split_once('\t').map(|(latex, _)| latex))
        .collect();
    let mut failing = Vec::new();
    for (origin, latex) in &rows {
        if let Some(reason) = check(latex) {
            failing.push((*origin, *latex, reason));
        }
    }
    let mut by_reason: std::collections::BTreeMap<String, usize> = Default::default();
    for (_, _, reason) in &failing {
        let key = reason.split(':').next().unwrap_or(reason).to_string();
        *by_reason.entry(key).or_default() += 1;
    }
    println!(
        "{} equations, {} fail: {by_reason:?}",
        rows.len(),
        failing.len()
    );
    if std::env::var_os("UPDATE_CORPUS").is_some() {
        let mut text = String::new();
        for (origin, latex, reason) in &failing {
            text.push_str(&format!("{latex}\t{origin}: {reason}\n"));
        }
        std::fs::write(
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/data/curve_corpus_known.txt"
            ),
            text,
        )
        .unwrap();
        return;
    }
    let failing_set: BTreeSet<&str> = failing.iter().map(|(_, latex, _)| *latex).collect();
    let regressions: Vec<_> = failing
        .iter()
        .filter(|(_, latex, _)| !known.contains(latex))
        .map(|(origin, latex, reason)| format!("{origin}: {latex}  ->  {reason}"))
        .collect();
    let fixed: Vec<_> = known
        .iter()
        .filter(|latex| !failing_set.contains(**latex))
        .collect();
    assert!(
        regressions.is_empty(),
        "new failures:\n{}",
        regressions.join("\n")
    );
    assert!(
        fixed.is_empty(),
        "rows that now pass; remove them from curve_corpus_known.txt (UPDATE_CORPUS=1):\n{fixed:?}"
    );
}
