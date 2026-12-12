use locus_core::{
    api::execute_json,
    expression::{Context, Value, evaluate},
};
use serde_json::{Value as Json, json};
use std::f64::consts::PI;

fn request(input: Json) -> Json {
    serde_json::from_str(
        &execute_json(&input.to_string()).unwrap_or_else(|e| panic!("{input}: {e}")),
    )
    .unwrap()
}
fn close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-8 * expected.abs().max(1.0),
        "{actual} != {expected}"
    );
}
fn number(source: &str, context: &Context, expected: f64) {
    close(
        evaluate(source, context)
            .unwrap_or_else(|e| panic!("{source}: {e}"))
            .as_number()
            .unwrap(),
        expected,
    );
}
fn point(source: &str, context: &Context, expected: (f64, f64)) {
    let Value::Point(x, y) = evaluate(source, context).unwrap_or_else(|e| panic!("{source}: {e}"))
    else {
        panic!("{source}: expected point")
    };
    close(x, expected.0);
    close(y, expected.1);
}
fn context(definitions: &[&str]) -> Context {
    let document = request(
        json!({"operation":"document","document":{"expressions":definitions.iter().enumerate().map(|(i,s)|json!({"id":i.to_string(),"source":s})).collect::<Vec<_>>()}}),
    );
    serde_json::from_value(document["context"].clone()).unwrap()
}
fn scene(sources: &[&str]) -> Json {
    request(
        json!({"operation":"scene","document":{"expressions":sources.iter().enumerate().map(|(i,s)|json!({"id":i.to_string(),"source":s})).collect::<Vec<_>>()},
        "viewport":{"x_min":-12,"x_max":12,"y_min":-12,"y_max":12},
        "options":{"samples":128,"contour_resolution":16,"discontinuity_threshold":8}}),
    )
}
fn points(row: &Json) -> Vec<(f64, f64)> {
    assert!(row["error"].is_null(), "{row}");
    let points: Vec<_> = row["graph"]["segments"]
        .as_array()
        .unwrap_or_else(|| panic!("{row}"))
        .iter()
        .flat_map(|s| s.as_array().unwrap())
        .map(|p| (p["x"].as_f64().unwrap(), p["y"].as_f64().unwrap()))
        .collect();
    assert!(!points.is_empty(), "{row}");
    points
}

#[test]
fn polar_coordinates_round_trip_and_negative_radii() {
    let c = context(&["A=(3,4)"]);
    point("polar(2,pi/2)", &c, (0., 2.));
    point("polar(-2,pi/2)", &c, (0., -2.));
    point("polarcoords(A)", &c, (5., 4.0_f64.atan2(3.)));
    point("polarcoords((0,0))", &c, (0., 0.));
    point("polarcoords(polar(2,-pi/4))", &c, (2., -PI / 4.));
    let mut degrees = c.clone();
    degrees.angle_mode = locus_core::expression::AngleMode::Degrees;
    point("polar(2,90)", &degrees, (0., 2.));
    point("polarcoords((0,-2))", &degrees, (2., -90.));
    assert!(evaluate("polarcoords((1,2,3))", &c).is_err());
}

#[test]
fn curve_calculus_obeys_units_orientation_and_component_rules() {
    let c = context(&["P(t)=(t^2,t^3)", "R(u)=1+cos(u)", "H(t)=(cos(t),sin(t),t)"]);
    // Polar area, arc length and slope are editor templates over integral and
    // derivative (src/lib/polar-templates.ts), not engine functions.
    number("1/2*integral((R(theta))^2,theta,0,2pi)", &c, 1.5 * PI);
    number("1/2*integral((2)^2,theta,2pi,0)", &c, -4. * PI);
    number(
        "integral(sqrt((2)^2+(derivative(2,theta))^2),theta,0,2pi)",
        &c,
        4. * PI,
    );
    number(
        "integral(sqrt((R(theta))^2+(derivative(R(theta),theta))^2),theta,0,2pi)",
        &c,
        8.,
    );
    number(
        "derivative((2)*sin(theta),theta)/derivative((2)*cos(theta),theta) with theta=pi/4",
        &c,
        -1.,
    );
    number("parametricslope(P(t),t) with t=2", &c, 3.);
    number("parametricarea(P(t),t,0,1)", &c, 0.4);
    number("parametricarea(P(t),t,1,0)", &c, -0.4);
    number("arclength((3t,4t),t,2,-1)", &c, 15.);
    number("arclength(H(t),t,0,2pi)", &c, 2. * PI * 2_f64.sqrt());
    number("derivative(P(t).x,t) with t=2", &c, 4.);
    point("P'(2)", &c, (4., 12.));
    point("P''(2)", &c, (2., 12.));
    point("derivative(polar(2,t),t) with t=0", &c, (0., 2.));
    point("integral(P(t),t,0,1)", &c, (1. / 3., 1. / 4.));
    point("integral(polar(1,t),t,0,pi)", &c, (0., 2.));
    let Value::Point3(x, y, z) = evaluate("H'(0)", &c).unwrap() else {
        panic!("3D derivative")
    };
    close(x, 0.);
    close(y, 1.);
    close(z, 1.);
    let mut degrees = c.clone();
    degrees.angle_mode = locus_core::expression::AngleMode::Degrees;
    // Degree templates carry the pi/180 factor explicitly.
    number(
        "1/2*pi/180*integral((R(theta))^2,theta,0,360)",
        &degrees,
        1.5 * PI,
    );
    number(
        "integral(sqrt((pi/180)^2*(2)^2+(derivative(2,theta))^2),theta,0,360)",
        &degrees,
        4. * PI,
    );
    number(
        "integral(sqrt((pi/180)^2*(R(theta))^2+(derivative(R(theta),theta))^2),theta,0,360)",
        &degrees,
        8.,
    );
    number(
        "derivative((2)*sin(theta),theta)/derivative((2)*cos(theta),theta) with theta=45",
        &degrees,
        -1.,
    );
    number("arclength(polar(2,3t),t,0,120)", &degrees, 4. * PI);
    point(
        "derivative(polar(2,t),t) with t=0",
        &degrees,
        (0., PI / 90.),
    );
    for source in [
        "parametricslope((1,t),t) with t=0",
        "parametricslope((t^2,t^3),t) with t=0",
    ] {
        assert!(
            matches!(evaluate(source, &c), Ok(Value::Undefined) | Err(_)),
            "{source}"
        );
    }
    for source in [
        "polararea(2,theta,0,1)",
        "polarslope(2,theta)",
        "polararclength(2,theta,0,1)",
        "arclength(t,t,0,1)",
        "parametricslope((t,t,t),t)",
    ] {
        assert!(evaluate(source, &c).is_err(), "{source}");
    }
}

#[test]
fn named_paths_polars_and_derivatives_plot_on_explicit_domains() {
    let result = scene(&[
        "P(s)=(s,s^2){2<s<=3}",
        "P(t) for 2<t<=3",
        "P'(t) for 2<t<=3",
        "polar(1+t,2t) for 0<=t<=pi",
        "r=2 for 0<=theta<=pi",
        "(t,t^2) for 3>=t>2",
        "(t,t^2) for 0<t<1",
    ]);
    let named = points(&result["rows"][1]);
    assert!(
        named
            .iter()
            .all(|(x, y)| *x > 2. && *x <= 3. && (y - x * x).abs() < 1e-8)
    );
    assert!(named.iter().any(|(x, _)| *x == 3.));
    let derivative = points(&result["rows"][2]);
    assert!(
        derivative
            .iter()
            .all(|(x, y)| (*x - 1.).abs() < 1e-8 && *y > 4. && *y <= 6.)
    );
    let polar = points(&result["rows"][3]);
    assert!(
        polar
            .iter()
            .any(|(x, y)| (*x - (1. + PI)).abs() < 1e-8 && y.abs() < 1e-8)
    );
    let semicircle = points(&result["rows"][4]);
    assert!(
        semicircle
            .iter()
            .all(|(x, y)| (x.hypot(*y) - 2.).abs() < 1e-8 && *y >= -1e-8)
    );
    assert!(semicircle.iter().any(|(x, _)| *x < -1.99));
    assert!(
        points(&result["rows"][5])
            .iter()
            .all(|(x, _)| *x > 2. && *x <= 3.)
    );
    assert!(
        points(&result["rows"][6])
            .iter()
            .all(|(x, _)| *x > 0. && *x < 1.)
    );
}

#[test]
fn functions_are_classified_without_domain_probes_and_bounds_recompute() {
    let result = scene(&["P(s)=(s,s^2){0.6<s<0.8}", "P(t)", "polar(1,t)"]);
    // Defining a point-valued function draws nothing; `P(t)` draws it.
    assert!(result["rows"][0]["graph"].is_null(), "{}", result["rows"][0]);
    assert!(
        points(&result["rows"][1])
            .iter()
            .all(|(x, _)| *x > 0.6 && *x < 0.8)
    );
    points(&result["rows"][2]);
    for end in ["b=2", "b=4"] {
        let result = scene(&["a=-1", end, "P(t)=(t,t)", "P(q) for a<=q<=b"]);
        let p = points(&result["rows"][3]);
        close(p.first().unwrap().0, -1.);
        close(p.last().unwrap().0, if end == "b=2" { 2. } else { 4. });
    }
    // The parameter passed to P must not be captured by its inner integral.
    let scoped = scene(&["P(s)=(integral(s*t,t,0,1),s)", "P(t) for 2<=t<=3"]);
    assert!(
        points(&scoped["rows"][1])
            .iter()
            .all(|(x, y)| (2. * x - y).abs() < 1e-8)
    );
    // A product of points is a number, not a point: it is not traced as a curve
    // through (t,t), but as the unnamed function 2t², over x like any other.
    let dot = scene(&["(t,t)*(t,t)"]);
    assert!(
        points(&dot["rows"][0])
            .iter()
            .all(|(x, y)| (y - 2. * x * x).abs() < 1e-8)
    );
}

#[test]
fn latex_and_dependency_resolution_cover_curve_operations() {
    let result = request(
        json!({"operation":"scene","latex":true,"document":{"expressions":[
        {"id":"a","source":r"\frac{1}{2}\int_{0}^{2\pi}\left(2\right)^{2}d\theta"},
        {"id":"b","source":r"\operatorname{polar}\left(1+t,2t\right)\operatorname{for}0\le t\le\pi"},
        {"id":"r","source":r"r=1+\cos\theta"},
        {"id":"dr","source":r"\frac{dr}{d\theta}\operatorname{with}\theta=0"}
    ]},"viewport":{"x_min":-5,"x_max":5,"y_min":-5,"y_max":5},"options":{"samples":64,"contour_resolution":16,"discontinuity_threshold":8}}),
    );
    close(
        result["rows"][0]["value"]["value"].as_f64().unwrap(),
        4. * PI,
    );
    assert_eq!(result["rows"][0]["missing"], json!([]));
    points(&result["rows"][1]);
    assert!(
        result["rows"][3]["error"].is_null(),
        "{}",
        result["rows"][3]
    );
    close(result["rows"][3]["value"]["value"].as_f64().unwrap(), 0.);
}

#[test]
fn polar_declarations_graph_as_polar_and_plain_definitions_as_functions() {
    let result = scene(&[
        "polar(R(theta))=sin(theta)",
        "F(theta)=sin(theta)",
        "R'(0)",
        "polar(S(t))=2",
        "polar(R(theta))==1",
    ]);
    let rows = &result["rows"];
    // r=sin(theta) is the circle x^2+(y-1/2)^2=1/4.
    for (x, y) in points(&rows[0]) {
        assert!((x * x + (y - 0.5).powi(2) - 0.25).abs() < 1e-6, "({x},{y})");
    }
    // Without polar(...) the engine samples an ordinary y=sin(x); the app only
    // draws function definitions in x, so that row stays undrawn there.
    let wave = points(&rows[1]);
    assert!(wave.iter().any(|p| p.0 < -10.) && wave.iter().any(|p| p.0 > 10.));
    assert!(wave.iter().all(|(x, y)| (y - x.sin()).abs() < 1e-6));
    // R is an ordinary function too, and its parameter name is free.
    close(rows[2]["value"]["value"].as_f64().unwrap(), 1.);
    for (x, y) in points(&rows[3]) {
        close(x.hypot(y), 2.);
    }
    // `==` is a comparison, never a declaration.
    assert!(rows[4]["graph"].is_null(), "{}", rows[4]);
}

#[test]
fn latex_polar_templates_and_declarations() {
    let result = request(
        json!({"operation":"scene","latex":true,"document":{"expressions":[
        {"id":"d","source":r"\operatorname{polar}\left(R\left(\theta\right)\right)=1+\cos\left(\theta\right)"},
        {"id":"area","source":r"\frac{1}{2}\int_{0}^{2\pi}\left(R\left(\theta\right)\right)^{2}d\theta"},
        {"id":"length","source":r"\int_{0}^{2\pi}\sqrt{\left(R\left(\theta\right)\right)^{2}+\left(\frac{d}{d\theta}\left(R\left(\theta\right)\right)\right)^{2}}d\theta"},
        {"id":"slope","source":r"\frac{\frac{d}{d\theta}\left(\left(2\right)\sin\theta\right)}{\frac{d}{d\theta}\left(\left(2\right)\cos\theta\right)}\operatorname{with}\theta=\frac{\pi}{4}"}
    ]},"viewport":{"x_min":-5,"x_max":5,"y_min":-5,"y_max":5},"options":{"samples":64,"contour_resolution":16,"discontinuity_threshold":8}}),
    );
    let rows = &result["rows"];
    points(&rows[0]);
    for (row, expected) in [(1, 1.5 * PI), (2, 8.), (3, -1.)] {
        assert!(rows[row]["error"].is_null(), "{}", rows[row]);
        assert_eq!(rows[row]["missing"], json!([]), "{}", rows[row]);
        close(rows[row]["value"]["value"].as_f64().unwrap(), expected);
    }
}
