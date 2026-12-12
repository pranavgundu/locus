//! Logarithmic axes: the viewport and the geometry are in view coordinates, log₁₀ of the
//! value along each log axis.
use locus_core::api::execute_json;
use serde_json::{Value, json};

fn scene(sources: &[&str], log_x: bool, log_y: bool) -> Value {
    let out = execute_json(
        &json!({"operation":"scene","latex":true,
            "document":{"expressions":sources.iter().enumerate().map(|(i,s)|json!({"id":i.to_string(),"source":s})).collect::<Vec<_>>()},
            "viewport":{"x_min":-2,"x_max":2,"y_min":-4,"y_max":4},
            "options":{"samples":200,"contour_resolution":64,"discontinuity_threshold":8,"log_x":log_x,"log_y":log_y}})
        .to_string(),
    )
    .unwrap();
    serde_json::from_str(&out).unwrap()
}

/// Every vertex of a row's curves and contours.
fn vertices(out: &Value, row: usize) -> Vec<(f64, f64)> {
    let r = &out["rows"][row];
    assert!(r["error"].is_null(), "row {row}: {}", r["error"]);
    let v: Vec<(f64, f64)> = ["segments", "contours"]
        .iter()
        .flat_map(|k| r["graph"][k].as_array().cloned().unwrap_or_default())
        .flat_map(|s| s.as_array().cloned().unwrap_or_default())
        .map(|p| (p["x"].as_f64().unwrap(), p["y"].as_f64().unwrap()))
        .collect();
    assert!(v.len() > 10, "row {row} drew {} vertices: {r}", v.len());
    v
}

fn all(v: &[(f64, f64)], what: &str, ok: impl Fn(f64, f64) -> bool) {
    if let Some(bad) = v.iter().find(|&&(u, w)| !ok(u, w)) {
        panic!("{what}: ({}, {}) is off the curve", bad.0, bad.1);
    }
}

#[test]
fn powers_are_straight_lines_on_log_log() {
    let out = scene(&["y=x^2", "y=\\frac{d}{dx}x^3", "f(x)=x^3", "y=f(x)"], true, true);
    all(&vertices(&out, 0), "x²", |u, v| (v - 2.0 * u).abs() < 1e-6);
    all(&vertices(&out, 1), "d/dx x³", |u, v| (v - 3f64.log10() - 2.0 * u).abs() < 1e-5);
    all(&vertices(&out, 3), "f(x)", |u, v| (v - 3.0 * u).abs() < 1e-6);
    // The whole visible range is covered: x from 10⁻² to 10².
    let us: Vec<f64> = vertices(&out, 0).iter().map(|p| p.0).collect();
    assert!(us.iter().any(|&u| u < -1.9) && us.iter().any(|&u| u > 1.9), "{us:?}");
}

#[test]
fn semi_log_axes() {
    // Exponentials are straight on a log y axis, logarithms on a log x axis.
    all(&vertices(&scene(&["y=10^x"], false, true), 0), "10^x", |u, v| (v - u).abs() < 1e-6);
    all(&vertices(&scene(&["y=\\log x"], true, false), 0), "log x", |u, v| (v - u).abs() < 1e-6);
}

#[test]
fn restrictions_see_the_real_value() {
    let v = vertices(&scene(&["y=x^2\\left\\{x>1\\right\\}"], true, true), 0);
    all(&v, "x² for x>1", |u, w| u > -1e-3 && (w - 2.0 * u).abs() < 1e-6);
}

#[test]
fn implicit_curves_and_regions() {
    // The quarter of the circle x² + y² = 4 in the first quadrant.
    let v = vertices(&scene(&["x^2+y^2=4"], true, true), 0);
    all(&v, "circle", |u, w| (10f64.powf(2.0 * u) + 10f64.powf(2.0 * w) - 4.0).abs() < 0.05);
    let out = scene(&["y>x^2"], true, true);
    let r = &out["rows"][0];
    assert!(r["error"].is_null(), "{r}");
    let mesh = r["graph"]["inequality_mesh"].as_array().cloned().unwrap_or_default();
    assert!(!mesh.is_empty() || r["graph"]["implicit_shader"].is_object(), "{r}");
    for t in &mesh {
        for p in t.as_array().unwrap() {
            let (u, v) = (p["x"].as_f64().unwrap(), p["y"].as_f64().unwrap());
            assert!(v >= 2.0 * u - 0.1, "({u}, {v}) is below y = x²");
        }
    }
}

#[test]
fn points() {
    let out = scene(&["\\left[\\left(10,100\\right),\\left(-1,5\\right),\\left(0.1,1\\right)\\right]"], true, true);
    let points = out["rows"][0]["graph"]["points"].as_array().cloned().unwrap();
    let p: Vec<(f64, f64)> = points.iter().map(|p| (p["x"].as_f64().unwrap(), p["y"].as_f64().unwrap())).collect();
    // (−1, 5) has no place on a log x axis and is left out, as points off screen are.
    assert_eq!(p.len(), 2, "{p:?}");
    assert!((p[0].0 - 1.0).abs() < 1e-12 && (p[0].1 - 2.0).abs() < 1e-12, "{p:?}");
    assert!((p[1].0 + 1.0).abs() < 1e-12 && p[1].1.abs() < 1e-12, "{p:?}");
}

#[test]
fn straight_edges_bend() {
    // x + y = 11 between (1,10) and (10,1) is a curve on log-log axes.
    let out = scene(&["\\operatorname{segment}\\left(\\left(1,10\\right),\\left(10,1\\right)\\right)"], true, true);
    let r = &out["rows"][0];
    assert!(r["error"].is_null(), "{r}");
    let v: Vec<(f64, f64)> = ["segments", "connected_paths"]
        .iter()
        .flat_map(|k| r["graph"][k].as_array().cloned().unwrap_or_default())
        .flat_map(|s| s.get("points").cloned().unwrap_or(s).as_array().cloned().unwrap_or_default())
        .map(|p| (p["x"].as_f64().unwrap(), p["y"].as_f64().unwrap()))
        .collect();
    assert!(v.len() > 8, "{r}");
    all(&v, "segment", |u, w| (10f64.powf(u) + 10f64.powf(w) - 11.0).abs() < 1e-9);
    // A parametric curve is mapped too: (t, t²) is v = 2u.
    // Inside the view; the curve is cut a decade below it, where it is off screen.
    let v = vertices(&scene(&["\\left(t,t^{2}\\right)"], true, true), 0);
    let inside: Vec<_> = v.into_iter().filter(|&(u, w)| u >= -2.0 && w >= -4.0).collect();
    all(&inside, "(t, t²)", |u, w| (w - 2.0 * u).abs() < 1e-6);
}

#[test]
fn linear_axes_are_unchanged() {
    let a = scene(&["y=x^2", "x^2+y^2=4", "(1,2)"], false, false);
    let rows = ["y=x^2", "x^2+y^2=4", "(1,2)"];
    let b = execute_json(
        &json!({"operation":"scene","latex":true,
            "document":{"expressions":rows.iter().enumerate().map(|(i,s)|json!({"id":i.to_string(),"source":s})).collect::<Vec<_>>()},
            "viewport":{"x_min":-2,"x_max":2,"y_min":-4,"y_max":4},
            "options":{"samples":200,"contour_resolution":64,"discontinuity_threshold":8}})
        .to_string(),
    )
    .unwrap();
    assert_eq!(a, serde_json::from_str::<Value>(&b).unwrap());
}
