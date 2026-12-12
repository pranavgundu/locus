//! `±` and `∓`: `a ± b` is the list [a+b, a-b], so values come out as two-item lists and
//! graphs draw one curve per sign.
use locus_core::api::execute_json;
use serde_json::{Value, json};

fn run(request: Value) -> Value {
    serde_json::from_str(&execute_json(&request.to_string()).unwrap()).unwrap()
}

/// The value of a row, read through the same LaTeX path as the app.
fn list(source: &str) -> Vec<f64> {
    let out = scene(&[source])["rows"][0].clone();
    out["value"]["value"]
        .as_array()
        .unwrap_or_else(|| panic!("{source}: expected a list, got {out}"))
        .iter()
        .map(|n| n["value"].as_f64().unwrap_or(f64::NAN))
        .collect()
}

fn scene(sources: &[&str]) -> Value {
    run(json!({"operation":"scene","latex":true,
        "document":{"expressions":sources.iter().enumerate().map(|(i,s)|json!({"id":i.to_string(),"source":s})).collect::<Vec<_>>()},
        "viewport":{"x_min":-3,"x_max":3,"y_min":-5,"y_max":5},
        "options":{"samples":61,"contour_resolution":16,"discontinuity_threshold":8}}))
}

fn close(source: &str, expected: &[f64]) {
    let actual = list(source);
    assert!(
        actual.len() == expected.len() && actual.iter().zip(expected).all(|(a, b)| (a - b).abs() < 1e-9),
        "{source}: expected {expected:?}, got {actual:?}"
    );
}

#[test]
fn values() {
    close("1\\pm2", &[3.0, -1.0]);
    close("1\\mp2", &[-1.0, 3.0]);
    close("\\pm3", &[3.0, -3.0]);
    close("\\mp3", &[-3.0, 3.0]);
    close("1±2", &[3.0, -1.0]);
    close("1∓2", &[-1.0, 3.0]);
    // Same precedence as + and -: the product binds first.
    close("1\\pm2\\cdot3", &[7.0, -5.0]);
    close("2^{\\pm1}", &[2.0, 0.5]);
    // Signs pair up: ± with ±, and ∓ opposite.
    close("10\\pm1\\pm2", &[13.0, 7.0]);
    close("10\\pm1\\mp2", &[9.0, 11.0]);
    // The quadratic formula, x² - 5x + 6.
    close("\\frac{5\\pm\\sqrt{5^2-4\\cdot6}}{2}", &[3.0, 2.0]);
    // A prefix function's argument stops at ± as it does at + and -.
    close("\\sin0\\pm1", &[1.0, -1.0]);
    close("\\ln e\\pm1", &[2.0, 0.0]);
}

fn segments(source: &str) -> Vec<Vec<(f64, f64)>> {
    let out = scene(&[source]);
    let row = &out["rows"][0];
    assert!(row["error"].is_null(), "{source}: {}", row["error"]);
    row["graph"]["segments"]
        .as_array()
        .unwrap_or_else(|| panic!("{source}: no segments in {row}"))
        .iter()
        .map(|s| s.as_array().unwrap().iter().map(|p| (p["x"].as_f64().unwrap(), p["y"].as_f64().unwrap())).collect())
        .collect()
}

#[test]
fn graphs() {
    // Both halves of the sideways parabola.
    let parabola = segments("y=\\pm\\sqrt{x}");
    assert_eq!(parabola.len(), 2);
    assert!(parabola[0].iter().all(|&(x, y)| (y - x.sqrt()).abs() < 1e-9));
    assert!(parabola[1].iter().all(|&(x, y)| (y + x.sqrt()).abs() < 1e-9));
    // Both halves of a circle.
    let circle = segments("y=\\pm\\sqrt{4-x^2}");
    assert_eq!(circle.len(), 2);
    assert!(circle.iter().flatten().all(|&(x, y)| (x * x + y * y - 4.0).abs() < 1e-6));
    // Two parallel lines.
    let lines = segments("y=x\\pm1");
    assert_eq!(lines.len(), 2);
    assert!(lines[0].iter().all(|&(x, y)| (y - x - 1.0).abs() < 1e-9));
    assert!(lines[1].iter().all(|&(x, y)| (y - x + 1.0).abs() < 1e-9));
}

#[test]
fn implicit() {
    // Two circles, of radius √5 and √3.
    let out = scene(&["x^2+y^2=4\\pm1"]);
    let row = &out["rows"][0];
    assert!(row["error"].is_null(), "{row}");
    let radii: Vec<f64> = ["segments", "contours"]
        .iter()
        .flat_map(|k| row["graph"][k].as_array().cloned().unwrap_or_default())
        .flat_map(|s| s.as_array().cloned().unwrap_or_default())
        .filter_map(|p| Some(p["x"].as_f64()?.hypot(p["y"].as_f64()?)))
        .collect();
    assert!(radii.iter().any(|r| (r - 5f64.sqrt()).abs() < 0.05), "{radii:?}");
    assert!(radii.iter().any(|r| (r - 3f64.sqrt()).abs() < 0.05), "{radii:?}");
    assert!(radii.iter().all(|r| (r - 5f64.sqrt()).abs() < 0.05 || (r - 3f64.sqrt()).abs() < 0.05));
}

#[test]
fn vertical_lines_and_points() {
    let out = scene(&["x=\\pm2", "\\left(\\pm1,0\\right)"]);
    let lines = &out["rows"][0];
    assert!(lines["error"].is_null(), "{lines}");
    let xs: Vec<f64> = ["segments", "contours"]
        .iter()
        .flat_map(|k| lines["graph"][k].as_array().cloned().unwrap_or_default())
        .flat_map(|s| s.as_array().cloned().unwrap_or_default())
        .filter_map(|p| p["x"].as_f64())
        .collect();
    assert!(!xs.is_empty(), "x=±2 drew nothing: {lines}");
    assert!(xs.iter().any(|x| (x - 2.0).abs() < 1e-6) && xs.iter().any(|x| (x + 2.0).abs() < 1e-6), "{xs:?}");
    assert!(xs.iter().all(|x| (x.abs() - 2.0).abs() < 1e-6), "{xs:?}");
    let points = &out["rows"][1];
    assert!(points["error"].is_null(), "{points}");
    let mut px: Vec<f64> = points["graph"]["points"]
        .as_array()
        .unwrap_or_else(|| panic!("{points}"))
        .iter()
        .filter_map(|p| p["x"].as_f64())
        .collect();
    px.sort_by(f64::total_cmp);
    assert_eq!(px, vec![-1.0, 1.0], "{points}");
}

/// Each lane of an implicit `±` relation compiles for the GPU with its own sign folded in.
#[test]
fn implicit_lanes_compile_for_the_gpu() {
    use locus_core::{expression::Context, graphing::*};
    for (lane, constant) in [(1, 5.0), (2, 3.0)] {
        let out = sample_graphs_with_context(
            &[GraphExpression {
                id: "g".into(),
                visible: true,
                kind: GraphKind::Implicit { expression: format!("(x^2+y^2-(4±1))[{lane}]") },
            }],
            Viewport { x_min: -4.0, x_max: 4.0, y_min: -4.0, y_max: 4.0 },
            SamplingOptions { contour_resolution: 32, prefer_implicit_shader: true, ..SamplingOptions::default() },
            &Context::default(),
        )
        .unwrap()
        .remove(0);
        let Some(ImplicitShader::Expression { program, .. }) = &out.implicit_shader else {
            panic!("lane {lane}: expected a shader");
        };
        assert_eq!(program.constants.last(), Some(&constant), "lane {lane}: {:?}", program.constants);
    }
}
