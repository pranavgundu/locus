//! What a row says when it cannot be read or worked out, and where in the row it says it.

use locus_core::{
    document::Document,
    graphing::{SamplingOptions, Viewport},
    scene::{SceneRow, scene},
};

fn rows(latex: bool, value: serde_json::Value) -> Vec<SceneRow> {
    let document: Document = serde_json::from_value(value).unwrap();
    let view = Viewport { x_min: -5.0, x_max: 5.0, y_min: -5.0, y_max: 5.0 };
    let options = SamplingOptions { samples: 50, contour_resolution: 8, ..Default::default() };
    scene(&document, view, options, latex).unwrap().rows
}

fn errors(sources: &[&str]) -> Vec<String> {
    let expressions: Vec<_> = sources
        .iter()
        .enumerate()
        .map(|(i, source)| serde_json::json!({"id": i.to_string(), "source": source}))
        .collect();
    rows(false, serde_json::json!({ "expressions": expressions }))
        .into_iter()
        .map(|row| row.result.error.unwrap_or_default())
        .collect()
}

#[test]
fn syntax_errors_count_from_the_start_of_the_row() {
    for (source, at) in [
        ("y=x+", 4),
        ("y=x^2+", 6),
        ("y = x+", 6),
        ("abcd=x+", 7),
        ("f(x)=2*", 7),
        ("x+", 2),
        ("y<x+", 4),
        ("y=x+3*", 6),
        ("a_1~x+", 6),
        ("y=x+1)", 5),
        ("y=k(x)+1)", 8),
        ("(1,2+)", 5),
    ] {
        let error = errors(&[source]).remove(0);
        assert!(error.ends_with(&format!(" at byte {at}")), "{source}: {error}");
    }
}

#[test]
fn names_say_what_is_wrong_with_them() {
    for (sources, row, expected) in [
        (&["f(x)=x^2", "f(1,2)"][..], 1, "f expects 1 argument"),
        (&["f(x,y)=x+y", "f(1)"], 1, "f expects 2 arguments"),
        (&["a=1", "a=2"], 1, "'a' is already defined in another row"),
        (&["f(x)=1", "f(x)=2"], 1, "'f' is already defined in another row"),
        (&["a=a+1"], 0, "'a' is defined in terms of itself"),
        (&["a=b", "b=a"], 0, "'a' and 'b' are defined in terms of each other"),
        (&["a=a+1", "c=a"], 1, "'c' depends on 'a', which is defined in terms of itself"),
        (&["area=5"], 0, "'area' is a built-in function; choose another name"),
        (&["speed=3", "y=speed*x"], 0, "'speed' is a built-in function; choose another name"),
        (&["e=2"], 0, "'e' is a built-in constant; choose another name"),
    ] {
        assert_eq!(errors(sources)[row], expected, "{sources:?}");
    }
    // A constant can stand on the left of an equation.
    assert_eq!(errors(&["e=x", "sin(x)=y"]), ["", ""]);
}

#[test]
fn a_function_without_its_argument_is_not_a_missing_value() {
    let rows = rows(false, serde_json::json!({ "expressions": [{"id": "a", "source": "y=sin"}, {"id": "b", "source": "y=k*x"}] }));
    assert!(rows[0].missing.is_empty());
    assert!(rows[0].result.error.is_some());
    assert_eq!(rows[1].missing, ["k"]);
}

#[test]
fn a_color_field_problem_is_not_blamed_on_the_row() {
    for (source, field) in [("y=x^2", "blue("), ("y=x^2", "x+"), ("(u,v,u*v)", "hsv(u,"), ("(u,v,u*v)", "rgb(u,nope,1)")] {
        let row = rows(false, serde_json::json!({
            "expressions": [{"id": "a", "source": source}], "colors": {"a": field}, "three_d": source.contains('u'),
        }))
        .remove(0);
        let error = row.result.error.unwrap();
        assert!(error.starts_with("color field: ") && !error.contains("at byte"), "{source} {field}: {error}");
        assert!(row.graph.is_some(), "{source} {field}");
    }
}

#[test]
fn fits_say_what_they_need() {
    for (sources, expected) in [
        (&["y_1~"][..], "after the ~"),
        (&["x_1=[1,2]", "y_1=[1,2]", "x_1~y_1"], "nothing to find"),
        (&["y~m*x+b"], "not a list of data"),
        (&["x_1=[1]", "y_1=[1]", "y_1~m*x_1+b"], "Finding 2 values"),
    ] {
        let error = errors(sources).pop().unwrap();
        assert!(error.contains(expected), "{sources:?}: {error}");
    }
}
