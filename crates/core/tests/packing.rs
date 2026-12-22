//! The packed route (`api::packed`, used by the WASM worker and the desktop host) must carry exactly what the
//! JSON route does: f64 fields bit for bit.
use locus_core::api::{self, Request, packed};
use locus_core::scene;
use serde_json::{Value, json};

fn sampled(document: Value) -> scene::Scene {
    let request = json!({"operation":"scene","document":document,
        "viewport":{"x_min":-3.0,"x_max":3.0,"y_min":-3.0,"y_max":3.0},"options":{}});
    match api::parse_request(&request.to_string()).unwrap() {
        Request::Scene { document, viewport, options, latex } => {
            scene::scene_with_cancel(&document, viewport, options, latex, &|| Ok(())).unwrap()
        }
        _ => unreachable!(),
    }
}

fn run(range: &Value, f64s: &[f64]) -> Vec<f64> {
    let [at, len] = serde_json::from_value::<[usize; 2]>(range.clone()).unwrap();
    f64s[at..at + len].to_vec()
}
fn run32(range: &Value, f32s: &[f32]) -> Vec<f32> {
    let [at, len] = serde_json::from_value::<[usize; 2]>(range.clone()).unwrap();
    f32s[at..at + len].to_vec()
}
fn flat(points: &Value, keys: &[&str]) -> Vec<f64> {
    points
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|p| keys.iter().map(|k| p[*k].as_f64().unwrap()))
        .collect()
}
fn flat_tris(tris: &Value) -> Vec<f64> {
    tris.as_array().unwrap().iter().flat_map(|t| flat(t, &["x", "y"])).collect()
}
fn rgb(colors: &Value) -> Vec<f32> {
    colors.as_array().unwrap().iter().flat_map(|c| c.as_array().unwrap().iter().map(|v| v.as_f64().unwrap() as f32)).collect()
}
fn paths(list: &Value, key: &str) -> Vec<Vec<f64>> {
    list.as_array().unwrap().iter().map(|p| flat(if key.is_empty() { p } else { &p[key] }, &["x", "y"])).collect()
}

/// Packs a scene, round-trips it through the binary frame, and checks every row
/// against the JSON route.
fn check(document: Value) -> Vec<Value> {
    let expected: Value = serde_json::from_str(&api::response_json(&sampled(document.clone())).unwrap()).unwrap();
    let frame = packed::pack(sampled(document)).unwrap().into_frame();
    let got = packed::decode_frame(&frame).unwrap();
    let layout: Vec<Value> = serde_json::from_str(&got.layout).unwrap();
    let rest: Value = serde_json::from_str(&got.json).unwrap();
    assert_eq!(layout.len(), expected["rows"].as_array().unwrap().len());
    for (i, lay) in layout.iter().enumerate() {
        let want = &expected["rows"][i]["graph"];
        if lay.is_null() {
            assert_eq!(rest["rows"][i], expected["rows"][i]);
            continue;
        }
        // Everything not packed is identical JSON.
        let mut remaining = want.clone();
        let object = remaining.as_object_mut().unwrap();
        for key in ["segments","contours","points","inequality_mesh","polygon_mesh","connected_paths","styled_contours","space_segments","points3d","connected_paths3d","polygons","vertex_colors","surface_triangles"] {
            object.remove(key);
        }
        let mut seen = rest["rows"][i]["graph"].clone();
        let object = seen.as_object_mut().unwrap();
        for key in ["segments","contours","points","inequality_mesh","polygon_mesh","connected_paths","styled_contours","space_segments","points3d","connected_paths3d","polygons","vertex_colors","surface_triangles"] {
            object.remove(key);
        }
        assert_eq!(remaining, seen);
        let f = &got.f64s;
        for (key, lay_key) in [("segments", "segments"), ("contours", "contours")] {
            let runs: Vec<Vec<f64>> = lay.get(lay_key).map_or(vec![], |r| r.as_array().unwrap().iter().map(|r| run(r, f)).collect());
            assert_eq!(runs, paths(&want[key], ""), "{key}");
        }
        if let Some(r) = lay.get("points") { assert_eq!(run(r, f), flat(&want["points"], &["x", "y"])); }
        for key in ["inequality_mesh", "polygon_mesh"] {
            if let Some(r) = lay.get(key) { assert_eq!(run(r, f), flat_tris(&want[key])); }
        }
        for key in ["connected_paths", "styled_contours"] {
            let runs: Vec<Vec<f64>> = lay.get(key).map_or(vec![], |r| r.as_array().unwrap().iter().map(|r| run(r, f)).collect());
            assert_eq!(runs, paths(&want[key], "points"), "{key}");
        }
        if let Some(r) = lay.get("polygons") {
            let runs: Vec<Vec<f64>> = r.as_array().unwrap().iter().map(|r| run(r, f)).collect();
            assert_eq!(runs, paths(&want["polygons"], "vertices"));
        }
        if let Some(r) = lay.get("points3d") { assert_eq!(run(r, f), flat(&want["points3d"], &["x", "y", "z"])); }
        if let Some(r) = lay.get("space_segments") {
            let runs: Vec<Vec<f64>> = r.as_array().unwrap().iter().map(|r| run(r, f)).collect();
            let wanted: Vec<Vec<f64>> = want["space_segments"].as_array().unwrap().iter().map(|p| flat(p, &["x", "y", "z"])).collect();
            assert_eq!(runs, wanted);
        }
        if let Some(colors) = lay.get("vertex_colors") {
            let wanted = &want["vertex_colors"];
            for key in ["segments","contours","styled_contours","connected_paths","space_segments","connected_paths3d","polygons"] {
                let Some(list) = wanted.get(key) else { assert!(colors[key].as_array().unwrap().is_empty()); continue };
                let got: Vec<Vec<f32>> = colors[key].as_array().unwrap().iter().map(|r| run(r, f).iter().map(|&v| v as f32).collect()).collect();
                let want: Vec<Vec<f32>> = list.as_array().unwrap().iter().map(rgb).collect();
                assert_eq!(got, want, "colors {key}");
            }
            for key in ["points","points3d","polygon_mesh","inequality_mesh"] {
                let Some(list) = wanted.get(key) else { continue };
                let got: Vec<f32> = run(&colors[key], f).iter().map(|&v| v as f32).collect();
                assert_eq!(got, rgb(list), "colors {key}");
            }
        } else {
            assert!(want.get("vertex_colors").is_none_or(Value::is_null));
        }
        if let Some(surface) = lay.get("surface") {
            let tris = want["surface_triangles"].as_array().unwrap();
            let verts: Vec<f32> = tris.iter().flat_map(|t| flat(&t["vertices"], &["x","y","z"])).map(|v| v as f32).collect();
            assert_eq!(run32(&surface["positions"], &got.f32s), verts);
            if let Some(n) = surface.get("normals") {
                let normals: Vec<f32> = tris.iter().flat_map(|t| flat(&t["normals"], &["x","y","z"])).map(|v| v as f32).collect();
                assert_eq!(run32(n, &got.f32s), normals);
            } else {
                assert!(tris.iter().all(|t| t.get("normals").is_none_or(Value::is_null)));
            }
            assert_eq!(surface.get("colors").is_some(), tris.iter().any(|t| !t["colors"].is_null()));
        } else {
            assert!(want["surface_triangles"].as_array().unwrap().is_empty() || !rest["rows"][i]["graph"]["surface_triangles"].is_null());
        }
    }
    layout
}

#[test]
fn curves_points_and_polygons_round_trip() {
    let layout = check(json!({"expressions":[
        {"id":"a","source":"y=sin(x)"},{"id":"b","source":"x^2+y^2=4"},
        {"id":"c","source":"(1,2)"},{"id":"d","source":"y>x^2"},
        {"id":"e","source":"polygon((0,0),(1,0),(1,1))"},
        {"id":"f","source":"(cos(t),sin(t))"}]}));
    assert!(layout.iter().any(|r| r.get("polygons").is_some()));
}

#[test]
fn surfaces_without_exact_normals_pack_positions_only() {
    let layout = check(json!({"three_d":true,"expressions":[{"id":"a","source":"(cos(u),sin(u),v)"}]}));
    let surface = &layout[0]["surface"];
    assert!(surface["positions"].is_array() && surface.get("normals").is_none());
}

#[test]
fn surfaces_with_exact_normals_pack_them() {
    let layout = check(json!({"three_d":true,"expressions":[{"id":"a","source":"x^2+y^2+z^2=1"}]}));
    assert!(layout[0]["surface"].get("normals").is_some());
}

#[test]
fn color_fields_pack_vertex_and_triangle_colors() {
    let layout = check(json!({"three_d":true,"expressions":[
        {"id":"a","source":"y=sin(x)"},{"id":"b","source":"z=x*y"},{"id":"c","source":"(t,t^2)"}],
        "colors":{"a":"rgb(255*x/3,0,128)","b":"rgb(255*x/3,128,y*20)","c":"rgb(10,y*40,200)"}}));
    assert!(layout.iter().any(|r| r.get("vertex_colors").is_some()));
    assert!(layout.iter().any(|r| r.get("surface").is_some_and(|s| s.get("colors").is_some())));
}

#[test]
fn non_finite_is_still_the_json_error() {
    let mut scene = sampled(json!({"expressions":[{"id":"a","source":"y=x"}]}));
    scene.rows[0].graph.as_mut().unwrap().points.push(locus_core::graphing::Point { x: f64::NAN, y: 0.0 });
    let error = packed::pack(scene).err().unwrap();
    assert_eq!(error, "Non-finite result cannot be represented in JSON");
}

#[test]
fn hosts_keep_a_non_finite_number_to_its_row() {
    let mut scene = sampled(json!({"expressions":[{"id":"a","source":"y=x"},{"id":"b","source":"y=1"}]}));
    let clean = packed::pack(scene.clone()).unwrap();
    let bad = locus_core::graphing::Point { x: f64::NAN, y: 0.0 };
    scene.rows[0].graph.as_mut().unwrap().points.push(bad);
    let packed = packed::pack_contained(scene).unwrap();
    let rows: serde_json::Value = serde_json::from_str(&packed.json).unwrap();
    assert!(rows["rows"][0]["graph"].is_null());
    assert_eq!(rows["rows"][0]["error"], "Non-finite result cannot be represented in JSON");
    assert!(rows["rows"][1]["error"].is_null());
    let layout: serde_json::Value = serde_json::from_str(&packed.layout).unwrap();
    assert!(layout[0].is_null());
    // Nothing of the rejected row stays in the buffers.
    assert!(packed.f64s.len() < clean.f64s.len() && packed.f64s.iter().all(|v| v.is_finite()));
}

/// `cargo test -p locus-core --test packing --release -- --ignored --nocapture`
#[test]
#[ignore]
fn measure_parametric_surface() {
    let document = json!({"three_d":true,"expressions":[{"id":"a","source":"(cos(u),sin(u),v)"}]});
    let base = sampled(document.clone());
    let triangles = base.rows[0].graph.as_ref().unwrap().surface_triangles.len();
    let time = |f: &dyn Fn() -> usize| {
        let mut best = f64::MAX;
        let mut size = 0;
        for _ in 0..7 {
            let t = std::time::Instant::now();
            size = f();
            best = best.min(t.elapsed().as_secs_f64() * 1e3);
        }
        (size, best)
    };
    let (json_bytes, json_ms) = time(&|| api::response_json(&sampled(document.clone())).unwrap().len());
    let sample_ms = time(&|| { sampled(document.clone()); 0 }).1;
    let (packed_bytes, packed_ms) = time(&|| {
        let p = packed::pack(sampled(document.clone())).unwrap();
        p.json.len() + p.layout.len() + p.f64s.len() * 8 + p.f32s.len() * 4
    });
    println!("triangles {triangles}\nsample alone {sample_ms:.2} ms\nJSON route: {json_bytes} B, sample+serialize {json_ms:.2} ms\npacked route: {packed_bytes} B, sample+pack {packed_ms:.2} ms");
}

/// A mesh where only some triangles have exact normals keeps its JSON triangles.
#[test]
fn mixed_normals_stay_json() {
    let mut scene = sampled(json!({"three_d":true,"expressions":[{"id":"a","source":"x^2+y^2+z^2=1"}]}));
    let graph = scene.rows[0].graph.as_mut().unwrap();
    let count = graph.surface_triangles.len();
    graph.surface_triangles[0].normals = None;
    let got = packed::pack(scene).unwrap();
    let layout: Vec<Value> = serde_json::from_str(&got.layout).unwrap();
    assert!(layout[0].get("surface").is_none());
    let rest: Value = serde_json::from_str(&got.json).unwrap();
    assert_eq!(rest["rows"][0]["graph"]["surface_triangles"].as_array().unwrap().len(), count);
}
