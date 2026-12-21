use locus_core::api::execute_json;
use locus_core::expression::{Context, FunctionDef, Value, evaluate};
use locus_core::{document::Document, scene};
use serde_json::{Value as Json, json};

fn request(input: Json) -> Json {
    serde_json::from_str(&execute_json(&input.to_string()).unwrap()).unwrap()
}

#[test]
fn a_straight_line_samples_its_color_between_geometry_endpoints() {
    for half in [std::f64::consts::FRAC_PI_2, std::f64::consts::PI, 8.0] {
        let input = |field| {
            json!({"operation":"scene", "document":{
            "expressions":[{"id":"line", "source":"y=x"}], "colors":{"line":field}},
            "viewport":{"x_min":-half,"x_max":half,"y_min":-half,"y_max":half}})
        };
        let output = request(input("rgb(255*sin(x)^2,0,0)"));
        let graph = &output["rows"][0]["graph"];
        let points = graph["segments"][0].as_array().unwrap();
        let colors = graph["vertex_colors"]["segments"][0].as_array().unwrap();
        assert_eq!(points.len(), colors.len());
        assert!(points.len() > 2);
        let center = points
            .iter()
            .position(|p| p["x"].as_f64().unwrap().abs() < 1e-12)
            .unwrap();
        assert!(colors[center][0].as_f64().unwrap() < 1e-12);
        let output = request(input("oklab(0.6,x/10,y/10)"));
        assert!(
            output["rows"][0]["error"].is_null(),
            "{}",
            output["rows"][0]["error"]
        );
    }
    let context = Context::default();
    assert_eq!(
        evaluate("oklab((0.6,0.1,0.1))", &context),
        evaluate("oklab(0.6,0.1,0.1)", &context)
    );
    assert!(evaluate("oklab(0.6,0.8,0.8)", &context).is_err());
}

#[test]
fn color_fields_read_world_coordinates_even_through_helpers_on_log_axes() {
    let output = request(json!({"operation":"scene", "document":{
        "expressions":[{"id":"helper","source":"C(t)=rgb(x,0,0,0.25)"},{"id":"g","source":"y=1"}],
        "colors":{"g":"C(0)"}}, "options":{"log_x":true},
        "viewport":{"x_min":-1,"x_max":2,"y_min":-2,"y_max":2}}));
    let row = &output["rows"][1];
    assert!(row["error"].is_null(), "{}", row["error"]);
    let graph = &row["graph"];
    assert_eq!(
        graph["segments"][0].as_array().unwrap().last().unwrap()["x"],
        2.0
    );
    let color = graph["vertex_colors"]["segments"][0]
        .as_array()
        .unwrap()
        .last()
        .unwrap();
    assert!((color[0].as_f64().unwrap() - 100.0 / 255.0).abs() < 1e-7);
    assert_eq!(color[3], 0.25);
}

#[test]
fn a_periodic_color_is_not_lost_to_aligned_samples() {
    let output = request(json!({"operation":"scene", "document":{
        "expressions":[{"id":"g","source":"y=x"}],
        "colors":{"g":"rgb(255*sin(64*pi*x)^2,0,0)"}},
        "viewport":{"x_min":-1,"x_max":1,"y_min":-1,"y_max":1}}));
    let red = output["rows"][0]["graph"]["vertex_colors"]["segments"][0]
        .as_array()
        .unwrap();
    assert!(red.iter().any(|c| c[0].as_f64().unwrap() > 0.9));
    assert!(red.iter().any(|c| c[0].as_f64().unwrap() < 0.01));
}

#[test]
fn grouped_surfaces_keep_parameter_colors_and_alpha() {
    let output = request(json!({"operation":"scene", "document":{
        "three_d":true,"expressions":[{"id":"g","source":"(u,v,u+v+a) for a=[0,1],0<u<1,0<v<1"}],
        "colors":{"g":"rgb(100u,0,0,0.25)"}}, "options":{"samples":16,"implicit_surface_resolution":16},
        "viewport":{"x_min":-2,"x_max":2,"y_min":-2,"y_max":2}}));
    let row = &output["rows"][0];
    assert!(row["error"].is_null(), "{}", row["error"]);
    let triangles = row["graph"]["surface_triangles"].as_array().unwrap();
    assert!(!triangles.is_empty());
    assert!(triangles.iter().all(|t| t["colors"][0]["a"] == 0.25));
    assert!(
        triangles
            .iter()
            .any(|t| t["vertices"][0]["z"].as_f64().unwrap() > 2.0)
    );
}

#[test]
fn complex_log_and_exp_keep_finite_cartesian_results() {
    let context = Context {
        complex_mode: true,
        ..Context::default()
    };
    let Value::Complex(real, imag) = evaluate("ln(1.5e308+1.5e308i)", &context).unwrap() else {
        panic!("expected complex log")
    };
    assert!((real - (1.5e308_f64.ln() + std::f64::consts::LN_2 / 2.0)).abs() < 1e-12);
    assert_eq!(imag, std::f64::consts::FRAC_PI_4);
    let Value::Complex(real, imag) = evaluate("exp(710+i*pi/4)", &context).unwrap() else {
        panic!("expected complex exp")
    };
    let expected = 355.0_f64.exp() * (355.0_f64.exp() * std::f64::consts::FRAC_1_SQRT_2);
    assert!((real / expected - 1.0).abs() < 1e-14);
    assert!((imag / expected - 1.0).abs() < 1e-14);
    assert!(evaluate("exp(711+i*pi/4)", &context).is_err());
}

#[test]
fn a_named_point_supports_mixed_discrete_and_continuous_domains() {
    let document = json!({"three_d":true,"complex_mode":true,"expressions":[
        {"id":"c","source":"c=a+b*i"},
        {"id":"o","source":"o=(real(c^2),imag(c^2),k)"},
        {"id":"k","source":"k=-2"},
        {"id":"o1","source":"o for a=[-2,1],-2<b<2,0<k<1"},
        {"id":"o2","source":"o for b=[-2,1],-2<a<2,0<k<1"}
    ],"colors":{"o1":"oklab((0.6,x/4,y/4))","o2":"rgb((80+z,100,120))"}});
    let typed: Document = serde_json::from_value(document.clone()).unwrap();
    assert!(scene::requires_viewport_preparation(&typed, false));
    let output = request(json!({"operation":"scene", "document":document,
        "viewport":{"x_min":-8,"x_max":8,"y_min":-8,"y_max":8}, "options":{"samples":32,"contour_resolution":24}}));
    for row in &output["rows"].as_array().unwrap()[3..] {
        assert!(row["error"].is_null(), "{}", row["error"]);
        let triangles = row["graph"]["surface_triangles"].as_array().unwrap();
        assert!(!triangles.is_empty());
        assert!(
            triangles
                .iter()
                .all(|triangle| !triangle["colors"].is_null())
        );
        for triangle in triangles {
            for vertex in triangle["vertices"].as_array().unwrap() {
                assert!((0.0..1.0).contains(&vertex["z"].as_f64().unwrap()));
            }
        }
    }
}

#[test]
fn polynomial_recurrence_matches_the_interpreter_for_complex_inputs() {
    let mut context = Context {
        complex_mode: true,
        ..Context::default()
    };
    for (name, body) in [
        ("m", "{n=0:0,m(c,n-1)^2+c}"),
        ("r", "{n=0:0,r(c,n-(2-1))^2+c}"),
    ] {
        context.functions.insert(
            name.into(),
            FunctionDef {
                parameters: vec!["c".into(), "n".into()],
                body: body.into(),
            },
        );
    }
    locus_core::api::on_engine_stack(move || {
        for c in ["0.03+0.4i", "-1+i/8", "-2", "i", "0"] {
            for n in [0, 1, 2, 24] {
                let fast = evaluate(&format!("m({c},{n})"), &context);
                let tree = evaluate(&format!("r({c},{n})"), &context);
                assert_eq!(fast, tree, "{c} at {n}");
            }
        }
        assert_eq!(evaluate("m(i,1)", &context), Ok(Value::Complex(0.0, 1.0)));
    });
}
