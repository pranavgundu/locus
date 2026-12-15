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
