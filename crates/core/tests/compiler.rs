use locus_core::{api::Request, expression::Context, graphing::*};
fn graph(expression: &str, prefer: bool, viewport: Viewport) -> GraphOutput {
    sample_graphs_with_context(
        &[GraphExpression {
            id: "g".into(),
            visible: true,
            kind: GraphKind::Implicit {
                expression: expression.into(),
            },
        }],
        viewport,
        SamplingOptions {
            contour_resolution: 32,
            prefer_implicit_shader: prefer,
            ..SamplingOptions::default()
        },
        &Context::default(),
    )
    .unwrap()
    .remove(0)
}
fn view() -> Viewport {
    Viewport {
        x_min: -4.0,
        x_max: 4.0,
        y_min: -4.0,
        y_max: 4.0,
    }
}
#[test]
fn general_expressions_are_gpu_eligible_but_default_requests_keep_geometry() {
    for source in [
        "sin(1.3*x)+cos(.7*y)-sin(x*y+.2*x)",
        "x^2+y^2-1",
        "exp(x*y)-2",
    ] {
        let shader = graph(source, true, view());
        assert!(shader.implicit_shader.is_some(), "{source}");
        assert!(graph(source, false, view()).implicit_shader.is_none());
    }
}
#[test]
fn unsupported_and_low_precision_views_retain_numerical_sampling() {
    // A restriction that is not provably defined over the view stays numerical;
    // a provably safe one (`{x>0}`) is a shader mask instead.
    for source in [
        "floor(x)*floor(y)-1",
        "x^y-2",
        "(x^2+y^2-1){sqrt(x)>0}",
        "(x^2+y^2-1){x=1}",
    ] {
        assert!(
            graph(source, true, view()).implicit_shader.is_none(),
            "{source}"
        );
    }
    let masked = graph("(x^2+y^2-1){x>0}", true, view());
    assert!(matches!(
        masked.implicit_shader,
        Some(ImplicitShader::Expression { mask: Some(_), .. })
    ));
    let c = 1e12;
    let far = graph(
        "(x-1000000000000)^2+(y-1000000000000)^2-1",
        true,
        Viewport {
            x_min: c - 2.0,
            x_max: c + 2.0,
            y_min: c - 2.0,
            y_max: c + 2.0,
        },
    );
    assert!(far.implicit_shader.is_none());
    assert!(!far.contours.is_empty());
}
#[test]
fn multiplicity_is_removed_only_for_graphs_and_empty_fields_are_excluded() {
    let GraphOutput {
        implicit_shader: Some(ImplicitShader::Expression { program, .. }),
        ..
    } = graph("(x*y-0.5)^100", true, view())
    else {
        panic!("expected shader")
    };
    assert!(!program.function.contains("ls_power"));
    let scalar = Request::CompileShader {
        source: "(x*y-0.5)^100".into(),
        inputs: vec!["x".into(), "y".into()],
        context: Context::default(),
    }
    .execute()
    .unwrap();
    assert!(scalar["function"].as_str().unwrap().contains("ls_power"));
    let empty = graph("x^2+y^2+0.0000000001", true, view());
    assert!(empty.implicit_shader.is_none());
    assert!(empty.contours.is_empty());
}
#[test]
fn standalone_api_rejects_ambiguous_inputs_and_preserves_piecewise_programs() {
    let request = |inputs: Vec<String>| Request::CompileShader {
        source: "{x>0:ln(x),sqrt(-x)}".into(),
        inputs,
        context: Context::default(),
    };
    assert!(request(vec!["x".into(), "x".into()]).execute().is_err());
    let output = request(vec!["x".into()]).execute().unwrap();
    assert!(output["function"].as_str().unwrap().contains("ls_select"));
}

/// The rectangles reported for a shader-drawn curve must contain every point of the curve the CPU
/// path finds, and a localized curve must leave most of the view out.
#[test]
fn shader_tiles_contain_the_curve_and_skip_the_rest() {
    let wide = Viewport { x_min: -20.0, x_max: 20.0, y_min: -20.0, y_max: 20.0 };
    let mut shaded_count = 0;
    for (source, localized) in [
        ("(x-3)^2+(y+5)^2-4", true),
        ("x^2/9+y^2/4-1", true),
        ("x*y-1", false),
        ("sin(x)+sin(y)-sin(x*y)", false),
        ("y-x^2+15", false),
        ("x^2+y^2-400", false),
    ] {
        let shaded = graph(source, true, wide);
        let reference = graph(source, false, wide);
        if shaded.implicit_shader.is_none() {
            eprintln!("{source}: not drawn by shader ({:?})", shaded.shader_note);
            continue;
        }
        shaded_count += 1;
        let tiles = &shaded.shader_tiles;
        if tiles.is_empty() {
            assert!(!localized, "{source}: expected a localized curve to be culled");
            continue;
        }
        let area: f64 = tiles.iter().map(|t| (t[1] - t[0]) * (t[3] - t[2])).sum();
        if localized {
            assert!(area < 0.3 * 40.0 * 40.0, "{source}: tiles cover {area}");
        }
        let points = reference.contours.iter().flatten();
        let mut checked = 0;
        for p in points {
            checked += 1;
            assert!(
                tiles.iter().any(|t| p.x >= t[0] && p.x <= t[1] && p.y >= t[2] && p.y <= t[3]),
                "{source}: ({}, {}) lies outside every tile",
                p.x,
                p.y
            );
        }
        assert!(checked > 0, "{source}: no reference curve");
    }
    assert!(shaded_count > 0, "no curve was drawn by the shader");
}
