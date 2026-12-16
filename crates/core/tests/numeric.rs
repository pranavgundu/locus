//! `nsolve`, `minimize`, `maximize`, `limit`, `iterate`, `odesolve` and `odepath` (see
//! `expression/numeric.rs`): the answers, the cases that have none, and the guarantee that a user's
//! own function of the same name still wins.
use locus_core::api::{execute_json, on_engine_stack};
use locus_core::expression::{Context, FunctionDef, Value, evaluate};
use serde_json::json;

fn context() -> Context {
    let mut c = Context::default();
    let mut define = |name: &str, params: &[&str], body: &str| {
        c.functions.insert(name.into(), FunctionDef { parameters: params.iter().map(|p| p.to_string()).collect(), body: body.into() });
    };
    define("C", &["t"], "cos(t)");
    define("H", &["p"], "(p.y+1-1.4*p.x^2, 0.3*p.x)");
    define("E", &["x", "y"], "y");
    define("S", &["x", "y"], "x*y+x");
    c
}

fn value(source: &str) -> Value {
    let c = context();
    on_engine_stack(|| evaluate(source, &c)).unwrap_or_else(|e| panic!("{source}: {e}"))
}

fn number(source: &str) -> f64 {
    match value(source) {
        Value::Number(n) => n,
        other => panic!("{source}: {other:?}"),
    }
}

fn near(source: &str, expected: f64, tolerance: f64) {
    let got = number(source);
    assert!((got - expected).abs() <= tolerance, "{source} = {got}, expected {expected} (±{tolerance})");
}

fn undefined(source: &str) {
    assert_eq!(value(source), Value::Undefined, "{source}");
}

#[test]
fn nsolve_finds_the_smallest_root_in_an_interval() {
    near("nsolve(x^2-2,x,0,3)", 2f64.sqrt(), 1e-14);
    near("nsolve(cos(x)-x,x,0,1)", 0.7390851332151607, 1e-14);
    near("nsolve(sin(x),x,-4,4)", -std::f64::consts::PI, 1e-14);
    near("nsolve(sin(x),x,1,4)", std::f64::consts::PI, 1e-14);
    // The interval's ends may be given either way round.
    near("nsolve(x^2-2,x,3,0)", 2f64.sqrt(), 1e-14);
    near("nsolve(x-0.5,x,0,1)", 0.5, 1e-15);
}

#[test]
fn nsolve_gives_no_value_where_there_is_no_root() {
    undefined("nsolve(x^2+1,x,-5,5)");
    // A sign change across a pole is not a root.
    undefined("nsolve(1/x,x,-1,1)");
    undefined("nsolve(ln(x),x,-3,-1)");
}

#[test]
fn nsolve_from_a_guess_uses_newtons_method() {
    near("nsolve(x^2-2,x,1)", 2f64.sqrt(), 1e-14);
    near("nsolve(x^2-2,x,-1)", -(2f64.sqrt()), 1e-14);
    near("nsolve(x^3-x-1,x,1.5)", 1.324717957244746, 1e-14);
    // A flat start has no step.
    undefined("nsolve(x^2+1,x,0)");
}

#[test]
fn nsolve_sees_variables_defined_elsewhere() {
    let out: serde_json::Value = serde_json::from_str(
        &execute_json(&json!({"operation":"scene","document":{"expressions":[
            {"id":"a","source":"a=2"},{"id":"r","source":"nsolve(x^2-a,x,0,3)"}
        ]},"viewport":{"x_min":-1,"x_max":1,"y_min":-1,"y_max":1}}).to_string()).unwrap(),
    )
    .unwrap();
    let root = out["rows"][1]["value"]["value"].as_f64().unwrap();
    assert!((root - 2f64.sqrt()).abs() < 1e-14, "{root}");
}

#[test]
fn minimize_and_maximize_find_where_a_function_is_least_or_greatest() {
    near("minimize((x-1)^2+3,x,-5,5)", 1.0, 1e-7);
    near("maximize(sin(x),x,0,3)", std::f64::consts::FRAC_PI_2, 1e-7);
    near("minimize(abs(x),x,-1,2)", 0.0, 1e-9);
    near("minimize(x,x,2,5)", 2.0, 0.0);
    near("maximize(x,x,2,5)", 5.0, 0.0);
    // The global one of two dips, not the first.
    near("minimize(x^4-2x^2+0.1x,x,-2,2)", -1.0125, 5e-3);
    // Undefined parts of the interval are skipped.
    near("minimize(sqrt(x)+(x-4)^2,x,-3,6)", 3.8729665, 1e-6);
    undefined("minimize(ln(x),x,-3,-1)");
}

#[test]
fn limit_approaches_a_point_the_function_may_not_be_defined_at() {
    near("limit(sin(x)/x,x,0)", 1.0, 1e-9);
    near("limit((x^2-1)/(x-1),x,1)", 2.0, 1e-9);
    near("limit(x*sin(1/x),x,0)", 0.0, 1e-9);
    near("limit((1-cos(x))/x^2,x,0)", 0.5, 1e-9);
    near("limit((e^x-1)/x,x,0)", 1.0, 1e-9);
    near("limit(sqrt(x+1),x,3)", 2.0, 1e-9);
}

#[test]
fn limit_at_infinity_and_infinite_limits() {
    near("limit((1+1/x)^x,x,∞)", std::f64::consts::E, 1e-6);
    near("limit(1/x,x,∞)", 0.0, 1e-9);
    near("limit((3x^2+1)/(x^2-5),x,∞)", 3.0, 1e-7);
    assert_eq!(number("limit(1/x^2,x,0)"), f64::INFINITY);
    assert_eq!(number("limit(-1/x^2,x,0)"), f64::NEG_INFINITY);
    assert_eq!(number("limit(x^2,x,∞)"), f64::INFINITY);
}

#[test]
fn limit_where_the_sides_disagree_has_no_value() {
    undefined("limit(1/x,x,0)");
    undefined("limit(abs(x)/x,x,0)");
    undefined("limit(sin(1/x),x,0)");
    // One side at a time is a value.
    near("limit(abs(x)/x,x,0,1)", 1.0, 1e-12);
    near("limit(abs(x)/x,x,0,-1)", -1.0, 1e-12);
    assert_eq!(number("limit(1/x,x,0,1)"), f64::INFINITY);
    assert_eq!(number("limit(1/x,x,0,-1)"), f64::NEG_INFINITY);
}

#[test]
fn iterate_applies_a_function_repeatedly() {
    near("iterate(C,1,100)", 0.7390851332151607, 1e-13);
    near("iterate(C,1,0)", 1.0, 0.0);
    near("iterate(C,1,1)", 1f64.cos(), 0.0);
    // Points iterate too: the Hénon map.
    let Value::Point(x, y) = value("iterate(H,(0,0),3)") else { panic!("not a point") };
    let step = |(x, y): (f64, f64)| (y + 1.0 - 1.4 * x * x, 0.3 * x);
    let expected = step(step(step((0.0, 0.0))));
    assert!((x - expected.0).abs() < 1e-14 && (y - expected.1).abs() < 1e-14, "({x},{y})");
}

#[test]
fn odesolve_integrates_a_differential_equation() {
    near("odesolve(E,0,1,1)", std::f64::consts::E, 1e-8);
    near("odesolve(E,0,1,-1)", (-1f64).exp(), 1e-8);
    // y' = x y + x, y(0)=0: y = e^(x²/2) - 1.
    near("odesolve(S,0,0,1.5)", (1.5f64 * 1.5 / 2.0).exp() - 1.0, 1e-7);
    let Value::List(path) = value("odepath(E,0,1,1,5)") else { panic!("not a list") };
    assert_eq!(path.len(), 5);
    let Value::Point(x, y) = path[4] else { panic!() };
    assert!((x - 1.0).abs() < 1e-15 && (y - std::f64::consts::E).abs() < 1e-7);
}

#[test]
fn odesolve_reaches_the_end_of_any_interval() {
    // The last step used to land a rounding error short of the end and report "stopped".
    for span in [0.01, 0.13, 0.5, 0.9, 1.0, 2.3] {
        near(&format!("odesolve(E,0,0.5,{span})"), 0.5 * f64::exp(span), 1e-8);
    }
}

#[test]
fn a_users_own_function_of_the_same_name_wins() {
    // `nsolve(a,b,c)` defined as a sum: the user's definition is called, not the form.
    let mut c = context();
    c.functions.insert("nsolve".into(), FunctionDef { parameters: vec!["a".into(), "b".into(), "c".into()], body: "a+b+c".into() });
    assert_eq!(on_engine_stack(|| evaluate("nsolve(1,2,3)", &c)).unwrap(), Value::Number(6.0));
    // Another name's form is not affected.
    assert!(matches!(on_engine_stack(|| evaluate("limit(sin(x)/x,x,0)", &c)).unwrap(), Value::Number(_)));
}

#[test]
fn misuse_is_an_error_not_a_hang() {
    for source in ["iterate(C,1,-1)", "iterate(nothing,1,3)", "iterate(C,1,1000000)", "odesolve(C,0,1,1)", "nsolve(x,3,0,1)"] {
        let c = context();
        assert!(on_engine_stack(|| evaluate(source, &c)).is_err(), "{source}");
    }
}
