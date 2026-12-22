//! Regressions in parsing, LaTeX translation and tree evaluation.
use locus_core::api::{execute_json, on_engine_stack};
use locus_core::expression::{Context, Value, evaluate};
use locus_core::latex::to_source;

fn value(source: &str) -> Value {
    evaluate(source, &Context::default()).unwrap_or_else(|e| panic!("{source}: {e}"))
}

fn number(source: &str) -> f64 {
    value(source).as_number().unwrap_or_else(|e| panic!("{source}: {e}"))
}

fn latex(source: &str) -> f64 {
    number(&to_source(source).unwrap_or_else(|e| panic!("{source}: {e}")))
}

fn same(source: &str, expected: &str) {
    assert_eq!(value(source), value(expected), "{source} != {expected}");
}

#[test]
fn a_differential_may_follow_the_integrand_without_a_space() {
    for (source, expected) in [
        (r"\int_{0}^{1}xdx", 0.5),
        (r"\int_{0}^{1}2xdx", 1.0),
        (r"\int_{0}^{1}tdt", 0.5),
        (r"\int_{0}^{1}\sin xdx", 1.0 - 1f64.cos()),
        (r"\int_{0}^{1}\pi xdx", std::f64::consts::FRAC_PI_2),
        (r"\int_{0}^{1}xdx+1", 1.5),
        (r"\int_{0}^{1}xdx+\int_{0}^{1}tdt", 1.0),
        (r"\int_{0}^{1}\int_{0}^{1}xydxdy", 0.25),
        (r"\int_{0}^{1}\int_{0}^{1}xydx\,dy", 0.25),
    ] {
        let actual = latex(source);
        assert!((actual - expected).abs() < 1e-9, "{source} = {actual}");
    }
    // A `d` among the factors stays one when the differential is set apart.
    for source in [r"\int_{0}^{1}adx\,dt", r"\int_{0}^{1}a d x\ dx", r"\int_{0}^{1}cd dx"] {
        let translated = to_source(source).unwrap().replace(' ', "");
        assert!(translated.contains("d"), "{translated}");
        assert!(!translated.contains(",b,"), "{translated}");
    }
    assert!(to_source(r"\int_{0}^{1}adb dx").unwrap().contains(",x,"));
    // Names holding a `d` are not cut at it.
    assert!(to_source(r"\int_{0}^{1}distance((0,0),(x,0))dx").unwrap().contains(",x,"));
}

#[test]
fn factorial_maps_over_lists() {
    same("[1,2,3]!", "[1,2,6]");
    same("total(2^n/n!) with n=[0...5]", "1+2+2+4/3+2/3+4/15");
}

#[test]
fn braces_after_an_operator_are_a_value() {
    same("1+{1>0}", "2");
    same("3*{1>0}", "3");
    same("-{1>0}", "-1");
    same("5>{1>0}", "true");
    assert_eq!(value("1+{1<0}"), Value::Undefined);
    same("2{1>0}", "2");
    same("|-2|{1>0}", "2");
}

#[test]
fn a_function_without_parentheses_takes_the_whole_term() {
    for (short, long) in [
        ("sin 2^2", "sin(4)"),
        ("ln e^2", "ln(e^2)"),
        ("sin 2pi", "sin(2pi)"),
        ("sin 30°", "sin(30°)"),
        ("sin 2*3/4", "sin(1.5)"),
        ("sin 2^-1", "sin(0.5)"),
        ("sin 1+1", "sin(1)+1"),
        ("sin 1 cos 2", "sin(1)*cos(2)"),
        ("sin 1*cos 2", "sin(1)*cos(2)"),
        ("sin sin 1", "sin(sin(1))"),
        ("sin 1 < 1", "sin(1)<1"),
        ("sin 3 != 1", "sin(3)!=1"),
        ("[sin 1...3]", "[sin(1)...3]"),
        ("[sin x for x=[1,2]]", "[sin(1),sin(2)]"),
        ("ln y with y=2", "ln(2)"),
    ] {
        same(short, long);
    }
}

#[test]
fn a_product_sign_joins_a_function_to_the_next() {
    let expected = 1f64.sin() * 1f64.cos();
    for source in [r"\sin1\cdot\cos1", r"\sin 1\times \cos 1"] {
        assert!((latex(source) - expected).abs() < 1e-12, "{source}");
    }
    assert!((latex(r"\sin1\cdot-1") - (-1f64).sin()).abs() < 1e-12);
}

#[test]
fn deep_nesting_is_refused_rather_than_overflowing() {
    let mut chain = String::from("1");
    for _ in 0..10 {
        chain = format!("({chain}{})", "+1".repeat(600));
    }
    let signs = format!("{}1", "±".repeat(40));
    let roots = format!("{}1{}", r"\sqrt{".repeat(10_000), "}".repeat(10_000));
    let derivatives = format!("{}x{}", "d/dx(".repeat(10_000), ")".repeat(10_000));
    on_engine_stack(|| {
        for source in [&chain, &signs, &roots, &derivatives] {
            assert!(evaluate(source, &Context::default()).is_err());
        }
        assert!(to_source(&roots).is_err());
        // Ordinary long and nested expressions still compile.
        same(&format!("1{}", "+1".repeat(300)), "301");
        same(&format!("{}1{}", "(".repeat(300), "+1)".repeat(300)), "301");
    });
}

#[test]
fn list_work_counts_against_the_budget() {
    on_engine_stack(|| {
        let error = evaluate("[max([1...65536]) for k=[1...65536]]", &Context::default());
        assert!(error.unwrap_err().contains("work limit"));
        same("length([max([1...65536]) for k=[1...1000]])", "1000");
    });
}

#[test]
fn symbols_stay_apart_from_the_names_around_them() {
    same("√4", "2");
    same("√2x with x=8", "sqrt(2)*8");
    same("x√(4) with x=3", "6");
    same("√x² with x=3", "3");
    same("√√16", "2");
    same("√π", "sqrt(pi)");
    same("a∞>1 with a=1", "true");
}

#[test]
fn small_parsing_and_list_cases() {
    same("50%of10", "5");
    same("[1,2,3][[]]", "[]");
    same("L[[]] with L=[1,2]", "[]");
    same("range(0,0.3,0.1)", "[0,0.1...0.3]");
    same("sum(n*[1,2],n,1,3)", "[6,12]");
    same("sum((n,1),n,1,3)", "(6,3)");
    assert_eq!(value("sum({n>1:n},n,1,3)"), Value::Undefined);
    let error = evaluate("é", &Context::default()).unwrap_err();
    assert!(error.contains("'é'"), "{error}");
}

#[test]
fn a_taylor_series_with_factorials_draws() {
    let request = serde_json::json!({"operation":"scene","latex":true,
        "document":{"expressions":[{"id":"n","source":r"n=\left[0,...,5\right]"},
            {"id":"y","source":r"y=\operatorname{total}\left(\frac{x^{n}}{n!}\right)"}]},
        "viewport":{"x_min":-3,"x_max":3,"y_min":-5,"y_max":5}});
    let out: serde_json::Value =
        serde_json::from_str(&execute_json(&request.to_string()).unwrap()).unwrap();
    let segments = out["rows"][1]["graph"]["segments"].as_array().unwrap();
    assert!(!segments.is_empty(), "{out}");
}
