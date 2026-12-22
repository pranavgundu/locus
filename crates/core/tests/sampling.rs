//! Regression contracts for graph-sampling behaviour.
use locus_core::api::execute_json;
use serde_json::{Value, json};

fn graph(source: &str, three_d: bool) -> Value {
    let request = json!({
        "operation": "graph_source",
        "id": "graph",
        "source": source,
        "viewport": {"x_min": -2.0, "x_max": 2.0, "y_min": -2.0, "y_max": 2.0},
        "context": {"three_d": three_d}
    });
    let response: Value = serde_json::from_str(
        &execute_json(&request.to_string()).unwrap_or_else(|error| panic!("{source}: {error}")),
    )
    .unwrap();
    response[0].clone()
}

#[test]
fn even_multiplicity_implicit_circle_is_sampled() {
    let output = graph("(x^2+y^2-1)^2=0", false);
    let contours = output["contours"].as_array().expect("contours");
    assert!(!contours.is_empty());
    assert!(
        contours
            .iter()
            .flat_map(|path| path.as_array().unwrap())
            .all(|point| {
                let x = point["x"].as_f64().unwrap();
                let y = point["y"].as_f64().unwrap();
                (x.hypot(y) - 1.0).abs() < 1e-5
            })
    );
}

#[test]
fn isolated_implicit_zero_is_emitted_as_a_point() {
    let output = graph("(x-0.123)^2+(y+0.321)^2=0", false);
    let points = output["points"].as_array().expect("points");
    assert_eq!(points.len(), 1);
    assert!((points[0]["x"].as_f64().unwrap() - 0.123).abs() < 1e-12);
    assert!((points[0]["y"].as_f64().unwrap() + 0.321).abs() < 1e-12);
}

#[test]
fn strictly_empty_inequality_has_no_degenerate_fill() {
    let output = graph("x^2+y^2<0", false);
    assert_eq!(output["inequality_mesh"], json!([]));
}

#[test]
fn even_multiplicity_implicit_sphere_has_on_surface_triangles() {
    let output = graph("(x^2+y^2+z^2-1)^2=0", true);
    let triangles = output["surface_triangles"]
        .as_array()
        .expect("surface triangles");
    assert!(!triangles.is_empty());
    for vertex in triangles
        .iter()
        .flat_map(|triangle| triangle["vertices"].as_array().unwrap())
    {
        let radius = vertex["x"].as_f64().unwrap().powi(2)
            + vertex["y"].as_f64().unwrap().powi(2)
            + vertex["z"].as_f64().unwrap().powi(2);
        assert!(
            (radius - 1.0).abs() < 0.08,
            "vertex is off the sphere: {vertex}"
        );
    }
}

#[test]
fn narrow_restricted_height_field_produces_surface() {
    let output = graph("z=1{0.001<x<0.00101}", true);
    let triangles = output["surface_triangles"].as_array().unwrap();
    assert!(!triangles.is_empty());
    for triangle in triangles {
        for vertex in triangle["vertices"].as_array().unwrap() {
            let x = vertex["x"].as_f64().unwrap();
            assert!(x > 0.001 && x < 0.00101);
            assert_eq!(vertex["z"], 1.0);
        }
    }
}

#[test]
fn height_mesh_does_not_bridge_a_vertical_pole() {
    for source in ["z=1/(x-0.123)", "z=1/(x-0.123)^2"] {
        let output = graph(source, true);
        let triangles = output["surface_triangles"].as_array().unwrap();
        let mut sides = [false; 2];
        for triangle in triangles {
            let vertices = triangle["vertices"].as_array().unwrap();
            let left = vertices[0]["x"].as_f64().unwrap() < 0.123;
            assert!(
                vertices
                    .iter()
                    .all(|v| (v["x"].as_f64().unwrap() < 0.123) == left)
            );
            sides[usize::from(left)] = true;
        }
        assert_eq!(sides, [true; 2], "surface missing on one side: {source}");
    }
}

#[test]
fn interval_analysis_recovers_a_narrow_cartesian_spike() {
    let output = graph("y=exp(-1e14*(x-0.123)^2)", false);
    let points = output["segments"].as_array().expect("segments");
    let peak = points
        .iter()
        .flat_map(|path| path.as_array().unwrap())
        .map(|point| point["y"].as_f64().unwrap())
        .fold(0.0_f64, f64::max);
    assert!(peak > 0.9, "narrow peak was flattened to {peak}");
}

#[test]
fn powers_with_no_values_left_of_zero_finish() {
    // A tile the curve never enters must not ask to be refined.
    for source in [
        "y=x^0.5", "y=x^(1/2)", "y=x^(1/4)", "y=x^2.5", "y=x^-0.5", "y=x^pi", "y=nthroot(x,4)", "y=(x-3)^1.5",
        "y=x^(5/3)", "y=x^(2/3)", "y=x^(-1/3)", "y=nthroot(x,20001)", "y=2x^0.5+1",
    ] {
        let output = graph(source, false);
        assert_ne!(output["quality"], "partial", "{source}");
    }
}

#[test]
fn a_vector_in_space_has_a_head() {
    let output = graph("vector((0,0,0),(3,4,3))", true);
    let path = output["connected_paths3d"][0]["points"].as_array().unwrap();
    let at = |i: usize| ["x", "y", "z"].map(|k| path[i][k].as_f64().unwrap());
    assert_eq!(at(0), [0.0; 3]);
    assert_eq!(path.len(), 9);
    for tip in [1, 3, 5, 7] {
        assert_eq!(at(tip), [3.0, 4.0, 3.0]);
    }
    let length = 34f64.sqrt();
    for barb in [2, 4, 6, 8] {
        let p = at(barb);
        let along = (p[0] * 3.0 + p[1] * 4.0 + p[2] * 3.0) / length;
        assert!((along - 0.85 * length).abs() < 1e-9);
        let off = (p.iter().map(|c| c * c).sum::<f64>() - along * along).sqrt();
        assert!((off - 0.075 * length).abs() < 1e-9);
    }
    // Straight up has no horizontal side of its own.
    assert_eq!(graph("vector((0,0,0),(0,0,2))", true)["connected_paths3d"][0]["points"].as_array().unwrap().len(), 9);
}
