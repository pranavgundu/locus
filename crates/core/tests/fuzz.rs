//! Property tests: input the engine was never written for must not panic it, and the compiled
//! fast path must agree with the interpreter on any expression, not only the hand-picked ones.
//!
//! Cases are drawn from a fixed seed, so a failure replays exactly; proptest also records the
//! failing input under `proptest-regressions/` (commit it) and replays it on every run.
use locus_core::api::{execute_json, on_engine_stack};
use locus_core::expression::{AngleMode, Context, FastProgram, Value, compile, evaluate};
use proptest::prelude::*;
use proptest::test_runner::RngSeed;
use serde_json::{Value as Json, json};

/// `FUZZ_CASES=50000 cargo test --test fuzz` runs a longer pass (the default is quick enough for every push).
fn config(cases: u32) -> ProptestConfig {
    let cases = std::env::var("FUZZ_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(cases);
    ProptestConfig { cases, rng_seed: RngSeed::Fixed(20261215), ..ProptestConfig::default() }
}

/// Pieces of the syntax, glued at random: mostly broken, often nearly valid.
const TOKENS: &[&str] = &[
    "x", "y", "i", "e", "pi", "π", "∞", "1", "0", "2.5", "1e308", "1e-320", "(", ")", "[", "]", "{", "}",
    ",", ":", ";", "=", "<", ">", "<=", "≤", "+", "-", "*", "/", "^", "%", "|", "!", "'", "_", ".", "...",
    "for", "with", "and", "or", "sum", "total", "prod", "int", "sin", "sqrt", "√", "ln", "floor", "mod",
    "abs", "length", "sort", "join", "polygon", "random", "normaldist(0,1)", ".pdf(", ".cdf(", "[1...10]",
    "f(x)=", "g(n)={n=0:1,n g(n-1)}", "\\frac", "\\left(", "\\right)", "α", "\n", " ", "  ", "\u{0}", "𝔸",
];

fn soup(max: usize) -> impl Strategy<Value = String> {
    prop::collection::vec(prop::sample::select(TOKENS), 0..max).prop_map(|t| t.concat())
}

fn degrees() -> Context {
    Context { angle_mode: AngleMode::Degrees, ..Context::default() }
}

/// Whatever the request, the engine answers (with a value or an error); it must not panic.
fn survives(request: Json) {
    let text = request.to_string();
    on_engine_stack(|| { let _ = execute_json(&text); });
}

proptest! {
    #![proptest_config(config(400))]

    #[test]
    fn evaluating_token_soup_never_panics(source in soup(40)) {
        on_engine_stack(|| {
            let _ = evaluate(&source, &Context::default());
            let _ = evaluate(&source, &degrees());
            let _ = compile(&source);
        });
    }

    #[test]
    fn evaluating_arbitrary_text_never_panics(source in "\\PC{0,120}") {
        on_engine_stack(|| { let _ = evaluate(&source, &Context::default()); });
    }

    #[test]
    fn requests_with_soup_never_panic(source in soup(30)) {
        survives(json!({"operation":"evaluate","source":source}));
        survives(json!({"operation":"analyze","source":source}));
        survives(json!({"operation":"derivative","expression":source,"x":1.5}));
    }

    #[test]
    fn garbage_requests_are_errors_not_panics(text in "\\PC{0,200}") {
        let answer = on_engine_stack(|| execute_json(&text));
        prop_assert!(answer.is_err(), "{:?} was accepted as a request", text);
    }
}

proptest! {
    // A scene runs the whole pipeline (dependencies, sampling, classification), so fewer cases.
    #![proptest_config(config(120))]

    #[test]
    fn scenes_of_soup_never_panic(a in soup(24), b in soup(24), c in soup(24)) {
        survives(json!({"operation":"scene","document":{"expressions":[
            {"id":"a","source":a},{"id":"b","source":b},{"id":"c","source":c}
        ]},"viewport":{"x_min":-3,"x_max":3,"y_min":-3,"y_max":3},"options":{"samples":40,"contour_resolution":12}}));
    }
}

/// Nesting far past the engine's limits is an error, not a stack overflow.
#[test]
fn deep_nesting_is_refused_not_crashed() {
    on_engine_stack(|| {
        for depth in [10, 100, 299, 300, 301, 1_000, 10_000, 100_000] {
            for (open, close) in [("(", ")"), ("[", "]"), ("sin(", ")"), ("{", "}"), ("-(", ")"), ("|", "|")] {
                let source = format!("{}1{}", open.repeat(depth), close.repeat(depth));
                let _ = evaluate(&source, &Context::default());
            }
            let _ = evaluate(&"-".repeat(depth), &Context::default());
            let _ = evaluate(&format!("1{}", "+1".repeat(depth)), &Context::default());
            let _ = evaluate(&format!("x{}", "^2".repeat(depth)), &Context::default());
        }
    });
}

// ---- The compiled path against the interpreter ----

fn leaf() -> impl Strategy<Value = String> {
    prop::sample::select(&["x", "x", "x", "1", "2", "0.5", "-1", "3", "10", "0", "pi", "1e-9", "1e9"][..]).prop_map(String::from)
}

/// Conditions that are defined for every x. An undefined condition is the one place the two
/// paths are known to differ (see `an_undefined_piecewise_condition_is_read_differently`).
fn condition() -> impl Strategy<Value = String> {
    (prop::sample::select(&["x", "abs(x)", "sin(x)", "floor(x)", "x^2", "min(x,1)"][..]),
     prop::sample::select(&[">", "<", ">=", "<="][..]),
     prop::sample::select(&["0", "1", "-1", "2", "0.5", "3"][..]))
        .prop_map(|(a, op, b)| format!("{a}{op}{b}"))
}

fn expression() -> impl Strategy<Value = String> {
    leaf().prop_recursive(4, 24, 3, |inner| {
        prop_oneof![
            (prop::sample::select(&[
                "sin", "cos", "tan", "sqrt", "abs", "ln", "exp", "floor", "ceil", "sign", "atan", "cbrt", "sinh",
                "tanh", "round", "trunc", "arcsin", "log", "erf",
            ][..]), inner.clone()).prop_map(|(f, e)| format!("{f}({e})")),
            (inner.clone(), prop::sample::select(&["+", "-", "*", "/", "^", "%"][..]), inner.clone())
                .prop_map(|(a, op, b)| format!("({a}){op}({b})")),
            (prop::sample::select(&["min", "max", "mod", "atan2", "pow"][..]), inner.clone(), inner.clone())
                .prop_map(|(f, a, b)| format!("{f}({a},{b})")),
            inner.clone().prop_map(|e| format!("-({e})")),
            (condition(), inner.clone(), inner).prop_map(|(c, a, b)| format!("{{{c}:({a}),({b})}}")),
        ]
    })
}

proptest! {
    #![proptest_config(config(600))]

    /// Compiling to the fast tape must not change a value: every expression it accepts gives
    /// the interpreter's answer to the last bit, at every input, in either angle unit.
    #[test]
    fn the_fast_path_agrees_with_the_interpreter(source in expression()) {
        let outcome: Result<(), TestCaseError> = on_engine_stack(|| {
            let Ok(ast) = compile(&source) else { return Ok(()) };
            for angle_mode in [AngleMode::Radians, AngleMode::Degrees] {
                let mut context = Context { angle_mode, ..Context::default() };
                let Some(program) = FastProgram::compile(&ast, &["x"], &[], &context) else { continue };
                for x in [-2.5, -1.0, -0.0, 0.0, 0.3, 1.0, 2.0, 7.25, 1e-300, 1e300, 89.99] {
                    context.variables.insert("x".into(), Value::Number(x));
                    let slow = match evaluate(&source, &context) {
                        Ok(Value::Number(n)) => Some(n),
                        Ok(Value::Bool(b)) => Some(f64::from(u8::from(b))),
                        _ => None,
                    };
                    let fast = program.eval(&[x]);
                    prop_assert!(
                        fast.map(f64::to_bits) == slow.map(f64::to_bits),
                        "{source} at x={x} ({angle_mode:?}): fast {fast:?}, interpreter {slow:?}"
                    );
                }
            }
            Ok(())
        });
        outcome?;
    }
}

/// A known difference, pinned so it is noticed the day it is resolved. When a piecewise condition
/// is undefined, the interpreter reads it as false and takes the next branch; the compiled path
/// (eval, tape, SIMD) makes the whole piecewise undefined (see `fast/tape.rs`, "An undefined
/// condition makes the whole piecewise undefined"), though it follows the interpreter's rule for
/// `or` (a true side overrules an undefined one) and `and`. The engine's other comments disagree
/// about which is intended: the shader code says "the CPU reads an undefined condition as false".
#[test]
fn an_undefined_piecewise_condition_is_read_differently() {
    let mut context = Context::default();
    context.variables.insert("x".into(), Value::Number(-2.5));
    for source in ["{arcsin(x)>0:1,2}", "{arcsin(x)>0 and x<0:1,2}", "{ln(x)>0:1,2}"] {
        let slow = evaluate(source, &context).unwrap();
        let program = FastProgram::compile(&compile(source).unwrap(), &["x"], &[], &context).unwrap();
        assert_eq!(slow, Value::Number(2.0), "{source}: interpreter");
        assert_eq!(program.eval(&[-2.5]), None, "{source}: compiled");
    }
}
