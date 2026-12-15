//! End-to-end contracts for the notebook's math engine, without a UI or editor.
use locus_core::{
    api::execute_json,
    expression::{Context, Value, evaluate},
    matrix::Matrix,
};
use serde_json::{Value as Json, json};

fn request(input: Json) -> Json {
    serde_json::from_str(
        &execute_json(&input.to_string()).unwrap_or_else(|error| panic!("{input}: {error}")),
    )
    .unwrap()
}

fn number(source: &str, expected: f64) {
    let actual = evaluate(source, &Context::default())
        .unwrap_or_else(|error| panic!("{source}: {error}"))
        .as_number()
        .unwrap_or_else(|error| panic!("{source}: {error}"));
    assert!(
        (actual - expected).abs() <= 1e-9 * expected.abs().max(1.0),
        "{source}: {actual} != {expected}"
    );
}

#[test]
fn powers_roots_spaces_and_real_derivatives() {
    for (source, expected) in [
        ("-2^2", -4.0),
        ("2^3^2", 512.0),
        ("(-8)^(1/3)", -2.0),
        ("(-8)^(2/3)", 4.0),
        ("2⁻³", 0.125),
        ("2¹⁰", 1024.0),
        ("cbrt(-27)", -3.0),
        ("nthroot(-32,5)", -2.0),
        ("2 * ( 3 + 4 )", 14.0),
        ("derivative(nthroot(x,3),x) with x=-8", 1.0 / 12.0),
        ("derivative(x^2*y,x) with x=3,y=4", 24.0),
        ("speed_at([t,t^2,t^3,t^4],t,1)", 30.0_f64.sqrt()),
    ] {
        number(source, expected);
    }
    for source in ["(-8)^(1e-20)", "nthroot(-8,1e20)"] {
        assert!(
            matches!(
                evaluate(source, &Context::default()),
                Ok(Value::Undefined) | Err(_)
            ),
            "{source}: a tiny nonzero exponent is not zero"
        );
    }
    assert_eq!(
        request(json!({"operation":"derivative","expression":"10000000000000000+x","x":1})),
        json!(1.0)
    );
    assert!(
        execute_json(&json!({"operation":"derivative","expression":"abs(x)","x":0}).to_string())
            .is_err()
    );
}

#[test]
fn integrals_vectors_matrices_and_complex_values() {
    number("integral(t^2,t,0,2)", 8.0 / 3.0);
    number("integral(cos(t),t,0,pi/2)", 1.0);
    number(
        "integral((1+cos(t))^2,t,0,2pi)/2",
        1.5 * std::f64::consts::PI,
    );
    let Value::Point(x, y) = evaluate("integral((t,t^2),t,0,1)", &Context::default()).unwrap()
    else {
        panic!("expected vector integral");
    };
    assert!((x - 0.5).abs() < 1e-12 && (y - 1.0 / 3.0).abs() < 1e-12);
    number("det(identity(128))", 1.0);
    number("rank(identity(128))", 128.0);
    number("trace(diag([1,2,3,4]))", 10.0);
    for source in ["rref(identity(64))", "ref(identity(64))"] {
        let Value::Matrix(matrix) = evaluate(source, &Context::default()).unwrap() else {
            panic!("{source}: expected matrix");
        };
        assert_eq!((matrix.rows(), matrix.cols()), (64, 64));
    }
    number("trace(tanh(matrix([[0,0],[0,0]])))", 0.0);
    number(
        "trace(derivative(matrix([[x^2,0],[0,x^3]]),x)) with x=2",
        16.0,
    );
    number("trace(adj(matrix([[1,2],[3,4]])))", 5.0);
    number("length([1...20000])", 20000.0);
    let complex = request(
        json!({"operation":"evaluate","source":"sqrt(-1)","context":{"complex_mode":true}}),
    );
    assert_eq!(complex["type"], "complex");
    assert_eq!(complex["value"], json!([0.0, 1.0]));
    let eigen =
        request(json!({"operation":"evaluate","source":"eigenvalues(matrix([[0,-1],[1,0]]))"}));
    assert_eq!(eigen["value"].as_array().unwrap().len(), 2);
}

#[test]
fn scaled_determinants_and_direct_linear_solves() {
    for diagonal in [
        vec![1e200, 1e200, 1e-200, 1e-200],
        vec![1e-200, 1e-200, 1e200, 1e200],
    ] {
        let data = (0..4)
            .map(|i| {
                (0..4)
                    .map(|j| if i == j { diagonal[i] } else { 0.0 })
                    .collect()
            })
            .collect();
        assert!((Matrix::new(data).unwrap().determinant().unwrap() - 1.0).abs() < 1e-12);
    }
    let a = Matrix::new(vec![vec![0., 2., 1.], vec![1., 1., 0.], vec![2., 0., 3.]]).unwrap();
    let b = Matrix::new(vec![vec![3., 4.], vec![2., 1.], vec![5., 6.]]).unwrap();
    let x = a.solve(&b).unwrap();
    let recovered = a.multiply(&x).unwrap();
    for (actual, expected) in recovered
        .data()
        .iter()
        .flatten()
        .zip(b.data().iter().flatten())
    {
        assert!((actual - expected).abs() < 1e-12);
    }
    assert!(a.solve(&Matrix::identity(2).unwrap()).is_err());
}

#[test]
fn greek_input_is_consistent_in_source_latex_and_documents() {
    for (symbol, alias) in [
        ('α', "alpha"),
        ('β', "beta"),
        ('γ', "greekGamma"),
        ('ϑ', "vartheta"),
        ('Ω', "GreekOmega"),
        ('ς', "sigma"),
    ] {
        let mut context = Context::default();
        context.variables.insert(alias.into(), Value::Number(3.0));
        assert_eq!(
            evaluate(&format!("{symbol}^2"), &context).unwrap(),
            Value::Number(9.0)
        );
        let latex = locus_core::latex::to_source(&format!("{symbol}^2")).unwrap();
        assert_eq!(evaluate(&latex, &context).unwrap(), Value::Number(9.0));
    }
    let scene = request(json!({"operation":"scene","document":{"expressions":[
        {"id":"a","source":"α=3"},{"id":"b","source":"β=4"},{"id":"c","source":"αβ"}
    ]},"viewport":{"x_min":-2,"x_max":2,"y_min":-2,"y_max":2}}));
    assert_eq!(scene["rows"][2]["value"]["value"], 12.0);
}

#[test]
fn statistics_broadcast_and_high_dimensional_log_densities() {
    number("mean([2,4,4,7,9])", 5.2);
    number("normaldist(0,1).cdf(0)", 0.5);
    number("NORMALDIST(0,1).cdf(0)", 0.5);
    number(
        "normaldist([0,0],identity(2)).pdf([0,0])",
        1.0 / (2.0 * std::f64::consts::PI),
    );
    number(
        "normaldist([0,0],identity(2)).logpdf([0,0])",
        -(2.0 * std::f64::consts::PI).ln(),
    );
    number(
        "normaldist(0,1).logpdf(100)",
        -5000.0 - 0.5 * (2.0 * std::f64::consts::PI).ln(),
    );
    assert_eq!(
        evaluate("normaldist().cdf([0,0])", &Context::default()).unwrap(),
        Value::List(vec![Value::Number(0.5), Value::Number(0.5)])
    );
    let density = request(
        json!({"operation":"evaluate","source":"normaldist((0 for k=[1...64]),identity(64)).logpdf((0 for k=[1...64]))"}),
    );
    assert!(density["value"].as_f64().unwrap().is_finite());
    assert!(
        evaluate(
            "normaldist([0,0],matrix([[1,2],[2,1]]))",
            &Context::default()
        )
        .is_err()
    );
}

#[test]
fn graph_families_surfaces_fields_and_geometry_are_available() {
    for (source, output) in [
        ("r=1+cos(theta)", "segments"),
        ("(cos(t),sin(t)) for 0<=t<=2pi", "segments"),
        ("(cos(θ),sin(θ)) for 0≤θ≤2π", "segments"),
        ("x=y^2", "contours"),
        ("x^2+y^2=1", "contours"),
        ("gradient(x^2+y^2)", "field_segments"),
        ("antiderivative(x^2,x)", "field_segments"),
        ("slopefield(x-y)", "field_segments"),
        ("z=x+y", "surface_triangles"),
        ("arc((1,0),(0,1),(-1,0))", "segments"),
        ("segment((0,0),(1,1))", "segments"),
        ("(1,2)", "points"),
    ] {
        let graphs = request(json!({"operation":"graph_source","id":"g","source":source,
            "viewport":{"x_min":-2,"x_max":2,"y_min":-2,"y_max":2},
            "options":{"samples":121,"discontinuity_threshold":8,"contour_resolution":24,"implicit_surface_resolution":8}}));
        assert!(
            !graphs[0][output]
                .as_array()
                .unwrap_or_else(|| panic!("{source}: missing {output}: {graphs}"))
                .is_empty(),
            "{source}: {graphs}"
        );
    }
}

#[test]
fn implicit_zero_sets_keep_even_multiplicity_and_isolated_roots() {
    let graph = |source: &str, three_d: bool| {
        let result = request(json!({
            "operation": "graph_source", "id": "g", "source": source,
            "viewport": { "x_min": -2.0, "x_max": 2.0, "y_min": -2.0, "y_max": 2.0 },
            "context": { "three_d": three_d }
        }));
        result.as_array().unwrap()[0].clone()
    };
    for source in ["(x^2+y^2-1)^2=0", "0=abs(x^2+y^2-1)"] {
        let output = graph(source, false);
        let contours = output["contours"].as_array().unwrap();
        assert!(!contours.is_empty(), "{source}");
        for point in contours.iter().flat_map(|path| path.as_array().unwrap()) {
            let (x, y) = (point["x"].as_f64().unwrap(), point["y"].as_f64().unwrap());
            assert!((x.hypot(y) - 1.0).abs() < 1.0e-6);
        }
    }
    for (source, x, y) in [
        ("x^2+y^2=0", 0.0, 0.0),
        ("(x-0.123)^2+(y+0.321)^2=0", 0.123, -0.321),
        ("(x+y-1)^2+(2x-y)^2=0", 1.0 / 3.0, 2.0 / 3.0),
    ] {
        let output = graph(source, false);
        let points = output["points"].as_array().unwrap();
        assert_eq!(points.len(), 1, "{source}");
        assert!((points[0]["x"].as_f64().unwrap() - x).abs() < 1e-14);
        assert!((points[0]["y"].as_f64().unwrap() - y).abs() < 1e-14);
    }
    let empty = graph("x^2+y^2<0", false);
    assert_eq!(empty["inequality_mesh"], json!([]));
    assert_eq!(empty["contours"], json!([]));
    let sphere = graph("(x^2+y^2+z^2-1)^4=0", true);
    let triangles = sphere["surface_triangles"].as_array().unwrap();
    assert!(!triangles.is_empty());
}
