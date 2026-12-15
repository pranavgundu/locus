//! Extreme and degenerate viewports: far from the origin, zoomed past what a float32 can resolve,
//! absurdly large, empty or inverted. The engine must answer (with geometry or an error) without
//! panicking, never return a non-finite coordinate, and keep the GPU path to views where float32
//! coordinates still resolve a fraction of a pixel (`coordinates_resolve` in `graphing/shader.rs`).
use locus_core::api::{execute_json, on_engine_stack};
use serde_json::{Value as Json, json};

const SOURCES: &[&str] = &["x^2+y^2=1", "sin(x)+y=0", "y=x^2", "y<x^2", "y=sin(1000*x)", "sin(x)*cos(y)=0.3", "sin(x)+sin(y)=sin(x*y)"];

fn scene(source: &str, viewport: [f64; 4], prefer_shader: bool) -> Result<Json, String> {
    let request = json!({
        "operation": "scene",
        "document": {"expressions": [{"id": "a", "source": source}]},
        "viewport": {"x_min": viewport[0], "x_max": viewport[1], "y_min": viewport[2], "y_max": viewport[3]},
        "options": {"samples": 200, "contour_resolution": 24, "prefer_implicit_shader": prefer_shader},
    });
    on_engine_stack(|| execute_json(&request.to_string())).map(|text| serde_json::from_str(&text).unwrap())
}

/// Every number under `value` that is a coordinate must be finite (JSON cannot hold anything else,
/// so this also catches a null where a number was expected in a point list).
fn all_finite(value: &Json) -> bool {
    match value {
        Json::Number(n) => n.as_f64().is_some_and(f64::is_finite),
        Json::Array(items) => items.iter().all(all_finite),
        Json::Object(map) => map.values().all(all_finite),
        _ => true,
    }
}

fn shader_of(scene: &Json) -> bool {
    !scene["rows"][0]["graph"]["implicit_shader"].is_null()
}

#[test]
fn extreme_views_are_answered_or_refused_never_a_panic() {
    let views: &[[f64; 4]] = &[
        [1e8, 1e8 + 1.0, 1e8, 1e8 + 1.0],            // far from the origin
        [1.0, 1.0 + 1e-9, 1.0, 1.0 + 1e-9],         // zoomed past f32
        [-1e300, 1e300, -1e300, 1e300],             // absurdly large
        [1e-300, 2e-300, 1e-300, 2e-300],           // tiny
        [0.0, 0.0, 0.0, 0.0],                       // empty
        [5.0, -5.0, 5.0, -5.0],                     // inverted
        [-1e308, 1e308, -1e308, 1e308],             // span overflows f64
        [-5e-324, 5e-324, -5e-324, 5e-324],         // subnormal
        [0.0, 1e-12, 1e6, 1e6 + 1e-6],              // thin in both, far in y
        [-10.0, 10.0, -7.0, 7.0],                   // an ordinary view, as the control
    ];
    let mut drawn = 0;
    for source in SOURCES {
        for view in views {
            for prefer in [false, true] {
                if let Ok(answer) = scene(source, *view, prefer) {
                    assert!(all_finite(&answer["rows"]), "{source} over {view:?} (shader {prefer}): non-finite output");
                    drawn += usize::from(!answer["rows"][0]["graph"].is_null());
                }
            }
        }
    }
    // The ordinary view alone draws every source, so this fails if the requests above are being refused wholesale.
    assert!(drawn >= SOURCES.len() * 2, "only {drawn} answers carried a graph");
}

#[test]
fn the_gpu_path_is_kept_to_views_float32_can_resolve() {
    // A dense implicit curve over a wide view takes the shader path...
    let ordinary = scene("sin(x)+sin(y)=sin(x*y)", [-95.0, 95.0, -45.0, 45.0], true).unwrap();
    assert!(shader_of(&ordinary), "a wide view of a dense curve should use the shader (as graphing/tests.rs does)");
    // ...and never where one float32 step is a visible fraction of the view.
    for view in [[1e8, 1e8 + 1.0, 1e8, 1e8 + 1.0], [1.0, 1.0 + 1e-9, 1.0, 1.0 + 1e-9], [1e6, 1e6 + 10.0, -5.0, 5.0]] {
        if let Ok(answer) = scene("sin(x)+sin(y)=sin(x*y)", view, true) {
            assert!(!shader_of(&answer), "{view:?} is beyond float32's resolution but took the shader path");
        }
    }
}
