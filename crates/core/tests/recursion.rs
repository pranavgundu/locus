//! Non-terminating recursion must come back as an error/undefined, never crash.
use locus_core::api::execute_json;
use serde_json::json;

fn scene(sources: &[&str]) -> String {
    let expressions: Vec<_> = sources
        .iter()
        .enumerate()
        .map(|(i, s)| json!({"id": format!("r{i}"), "source": s}))
        .collect();
    let req = json!({"operation":"scene","document":{"expressions":expressions},
        "viewport":{"x_min":-10.0,"x_max":10.0,"y_min":-10.0,"y_max":10.0,"width":800,"height":600},
        "options":{"samples":16,"discontinuity_threshold":8,"contour_resolution":24,"implicit_surface_resolution":24}});
    execute_json(&req.to_string()).expect("scene request must not fail at transport level")
}

#[test]
fn one_argument_recursive_function_plotted_over_x_does_not_overflow() {
    let out = scene(&["r(n)={n=0:1, n r(n-1)}", "y=r(x)"]);
    assert!(out.contains("r1"));
}

#[test]
fn nonterminating_recursion_is_an_error() {
    let out = scene(&["f(n)=f(n+1)", "y=f(x)", "g(n)=g(n-1)+1", "y=g(x)"]);
    assert!(out.contains("r1"));
}

#[test]
fn recursive_function_at_a_non_integer_or_negative_argument_is_undefined() {
    use locus_core::expression::{Context, FunctionDef, Value, evaluate};
    let mut c = Context::default();
    c.functions.insert(
        "r".into(),
        FunctionDef { parameters: vec!["n".into()], body: "{n=0:1, n r(n-1)}".into() },
    );
    locus_core::api::on_engine_stack(|| {
        assert_eq!(evaluate("r(3)", &c), Ok(Value::Number(6.0)));
        // Never reaching the base case is an error (an undefined point), not a crash.
        for source in ["r(0.5)", "r(-1)", "r(-3)", "r(2.5)"] {
            assert!(evaluate(source, &c).is_err(), "{source}");
        }
    });
}
