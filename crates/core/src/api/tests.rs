use super::*;
use crate::expression;
#[test]
fn json_round_trip() {
    let out = execute_json(r#"{"operation":"evaluate","source":"2^3+1"}"#).unwrap();
    assert_eq!(
        serde_json::from_str::<expression::Value>(&out).unwrap(),
        expression::Value::Number(9.)
    );
    assert_eq!(
        execute_json(
            r#"{"operation":"matrix","matrix":[[1,2],[3,4]],"action":{"type":"determinant"}}"#
        )
        .unwrap(),
        "-2.0"
    );
    assert!(
        execute_json(r#"{"operation":"matrix","matrix":[[1],[2,3]],"action":{"type":"inverse"}}"#)
            .is_err()
    );
    assert!(execute_json(r#"{"operation":"unsupported"}"#).is_err());
    let action: String = serde_json::from_str(
        &execute_json(r#"{"operation":"latex_source","latex":"a\\to a+1"}"#).unwrap(),
    )
    .unwrap();
    assert_eq!(action.replace(' ', ""), "a->a+1");
}

#[test]
fn symbolic_requests_round_trip_json() {
    let response = execute_json(
        r#"{"operation":"symbolic","action":"antiderivative","source":"\\frac{1}{1+x^2}","latex":true}"#,
    )
    .unwrap();
    assert!(response.contains("atan(x)"), "{response}");
    let response =
        execute_json(r#"{"operation":"symbolic","action":"solve","source":"x^2=2"}"#).unwrap();
    assert!(
        response.contains("sqrt(2)") && response.contains("1.414213562373095"),
        "{response}"
    );
}

#[test]
fn browser_prepare_routes_continuous_domain_rows_through_scene_fallback() {
    let response = execute_json(
        r#"{"operation":"prepare_scene","latex":true,"document":{"expressions":[{"id":"curve","source":"(\\cos(t),\\sin(t))\\,for\\,0\\le t\\le 2\\cdot pi"}]}}"#,
    ).unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&response).unwrap()["fallback"],
        true
    );
}

/// A comprehension runs over its lists, not the viewport, so a document built with
/// them (a network's weights, its layers as functions, points along a list) is
/// prepared once and sampled in parallel, and draws what the whole-scene path draws.
/// A continuous domain, `for 0<=t<=2pi`, still needs the viewport.
#[test]
fn comprehensions_over_lists_are_prepared() {
    let document = r#"{"expressions":[
        {"id":"n","source":"n=3"},
        {"id":"w","source":"w=[a^2 for a=[1...4]]"},
        {"id":"weights","source":"A(p)=p[r]^2 for r=[1...n]"},
        {"id":"layer","source":"T(M)=tanh(M[r;c]) for r=[1...count(rows(M))]; c=[1]"},
        {"id":"net","source":"N(x,p)=total(A(p))*sin(x)/50+p[4]/8"},
        {"id":"curve","source":"y=N(x,w)"},
        {"id":"points","source":"(r, N(r,w)) for r=[1...n]"}
    ]}"#;
    let prepare = |doc: &str| {
        let response = execute_json(&format!(
            r#"{{"operation":"prepare_scene","latex":false,"document":{doc}}}"#
        ))
        .unwrap();
        serde_json::from_str::<serde_json::Value>(&response).unwrap()
    };
    let prepared = prepare(document);
    assert!(prepared.get("fallback").is_none(), "{prepared}");
    for continuous in [
        "f(t)=(cos(t),sin(t)) for 0<=t<=2pi",
        "(cos(t),sin(t)) for 0<=t<=2pi",
        "(t,a) for a=[1,2] for 0<=t<=1",
    ] {
        let doc = format!(r#"{{"expressions":[{{"id":"f","source":"{continuous}"}}]}}"#);
        assert_eq!(prepare(&doc)["fallback"], true, "{continuous}");
    }

    let viewport = r#"{"x_min":-5,"x_max":5,"y_min":-5,"y_max":5}"#;
    let options = r#"{"samples":200,"discontinuity_threshold":8}"#;
    let run = |request: String| -> serde_json::Value {
        serde_json::from_str(&execute_json(&request).unwrap()).unwrap()
    };
    let sampled = run(format!(
        r#"{{"operation":"sample_scene","prepared":{prepared},"viewport":{viewport},"options":{options}}}"#
    ));
    let whole = run(format!(
        r#"{{"operation":"scene","latex":false,"document":{document},"viewport":{viewport},"options":{options}}}"#
    ));
    let graph = |scene: &serde_json::Value, id: &str| {
        scene["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == id)
            .map(|row| row["graph"].clone())
            .unwrap_or_default()
    };
    assert!(graph(&whole, "curve")["segments"].as_array().is_some_and(|s| !s.is_empty()), "{whole}");
    assert!(graph(&whole, "points")["points"].as_array().is_some_and(|p| p.len() == 3), "{whole}");
    for id in ["curve", "points"] {
        assert_eq!(graph(&sampled, id), graph(&whole, id), "{id}");
    }
}

#[test]
fn differential_equation_and_complex_image_requests() {
    let response = execute_json(
        r#"{"operation":"ode","equations":[{"variable":"y","derivative":"y","initial":1}],"start":0,"end":1}"#,
    )
    .unwrap();
    let solution: crate::ode::OdeSolution = serde_json::from_str(&response).unwrap();
    assert!((solution.states["y"].last().unwrap() - std::f64::consts::E).abs() < 1e-7);
    let response = execute_json(
        r#"{"operation":"field","dx":"x-y","viewport":{"x_min":-1,"x_max":1,"y_min":-1,"y_max":1},"density":3}"#,
    )
    .unwrap();
    assert_eq!(
        serde_json::from_str::<Vec<crate::ode::FieldSegment>>(&response)
            .unwrap()
            .len(),
        9
    );
    let response = execute_json(
        r#"{"operation":"domain_coloring","source":"z^3-1","viewport":{"x_min":-2,"x_max":2,"y_min":-2,"y_max":2},"width":3,"height":2}"#,
    )
    .unwrap();
    assert!(
        response.contains("\"rgba\":\"") && response.contains("\"width\":3"),
        "{response}"
    );
}

#[test]
fn catalog_lists_functions_with_signatures() {
    let out = execute_json(r#"{"operation":"catalog"}"#).unwrap();
    let list: Vec<serde_json::Value> = serde_json::from_str(&out).unwrap();
    let sin = list.iter().find(|f| f["name"] == "sin").unwrap();
    assert_eq!(sin["signature"], "sin(x)");
    assert!(list.len() > 150);
}
