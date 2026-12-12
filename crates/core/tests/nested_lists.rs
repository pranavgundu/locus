//! Lists of lists: indexing, reducing column by column, `flatten`, and graphing every item.
use locus_core::api::execute_json;
use serde_json::{Value, json};

fn scene(sources: &[&str]) -> Vec<Value> {
    let exprs: Vec<_> = sources.iter().enumerate().map(|(i, s)| json!({"id": i.to_string(), "source": s})).collect();
    let out = execute_json(&json!({"operation":"scene","latex":false,"document":{"expressions":exprs},
        "viewport":{"x_min":-10,"x_max":10,"y_min":-10,"y_max":10},
        "options":{"samples":40,"contour_resolution":8,"discontinuity_threshold":8}}).to_string()).unwrap();
    serde_json::from_str::<Value>(&out).unwrap()["rows"].as_array().unwrap().clone()
}

/// A value as nested numbers, for comparing: `[[1,2],[3]]`.
fn plain(v: &Value) -> Value {
    match v["type"].as_str() {
        Some("list") => Value::Array(v["value"].as_array().unwrap().iter().map(plain).collect()),
        Some("number") => v["value"].clone(),
        _ => v.clone(),
    }
}

#[test]
fn indexing_and_reducing() {
    let rows = scene(&[
        "L=[[1,2],[3,4,5]]", "L[2]", "L[2][3]", "length(L)", "total(L)", "mean(L)", "max(L)",
        "total(L[2])", "A=[[1,2],[3,4]]", "total([A,A])", "flatten([[1,2],[3,[4]]])", "total(flatten(L))",
        "[total(l) for l=L]", "L+1", "total([[1],[2,3]])", "total([1,2,3])", "mean([1,2],[3,10])",
    ]);
    let expect = [
        json!([[1.0, 2.0], [3.0, 4.0, 5.0]]), json!([3.0, 4.0, 5.0]), json!(5.0), json!(2.0),
        // Column by column, as long as the shortest inner list.
        json!([4.0, 6.0]), json!([2.0, 3.0]), json!([3.0, 4.0]),
        json!(12.0), json!([[1.0, 2.0], [3.0, 4.0]]), json!([[2.0, 4.0], [6.0, 8.0]]),
        json!([1.0, 2.0, 3.0, 4.0]), json!(15.0),
        json!([3.0, 12.0]), json!([[2.0, 3.0], [4.0, 5.0, 6.0]]), json!([3.0]), json!(6.0), json!([2.0, 6.0]),
    ];
    for (i, want) in expect.iter().enumerate() {
        assert!(rows[i]["error"].is_null(), "row {i}: {}", rows[i]["error"]);
        assert_eq!(&plain(&rows[i]["value"]), want, "row {i}");
    }
}

#[test]
fn graphs_draw_every_item() {
    let rows = scene(&[
        "y=[[1,2],[3]]x",
        "[[(1,2),(3,4)],[(5,6)]]",
        "polygon([[(0,0),(1,0),(0,1)],[(2,2),(3,2),(2,3)]])",
    ]);
    // One line per number: slopes 1, 2 and 3.
    let segments = rows[0]["graph"]["segments"].as_array().unwrap();
    assert_eq!(segments.len(), 3, "{}", rows[0]["graph"]);
    let mut slopes: Vec<f64> = segments
        .iter()
        .map(|s| {
            let p = s.as_array().unwrap().last().unwrap();
            p["y"].as_f64().unwrap() / p["x"].as_f64().unwrap()
        })
        .collect();
    slopes.sort_by(f64::total_cmp);
    assert!(slopes.iter().zip([1.0, 2.0, 3.0]).all(|(a, b)| (a - b).abs() < 1e-9), "{slopes:?}");
    // Every point of every inner list.
    let points = rows[1]["graph"]["points"].as_array().unwrap();
    assert_eq!(points.len(), 3, "{}", rows[1]["graph"]);
    // One polygon per inner list.
    assert_eq!(rows[2]["graph"]["polygons"].as_array().unwrap().len(), 2, "{}", rows[2]["graph"]);
}
