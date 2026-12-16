use locus_core::{expression::Context, graphing::*};

fn view() -> Viewport {
    Viewport { x_min: -4.0, x_max: 4.0, y_min: -4.0, y_max: 4.0 }
}

fn sample(kind: GraphKind, prefer: bool, cpu_ids: &[&str]) -> GraphOutput {
    sample_graphs_with_context(
        &[GraphExpression { id: "g".into(), visible: true, kind }],
        view(),
        SamplingOptions {
            contour_resolution: 32,
            prefer_implicit_shader: prefer,
            cpu_implicit_ids: CpuImplicitIds::new(cpu_ids.iter().map(|s| s.to_string()).collect()),
            ..SamplingOptions::default()
        },
        &Context::default(),
    )
    .unwrap()
    .remove(0)
}

fn families() -> Vec<(&'static str, GraphKind)> {
    let inequality = |e: &str, r| GraphKind::Inequality { expression: e.into(), relation: r };
    vec![
        ("y<=x^2-1", inequality("y-(x^2-1)", InequalityRelation::LessOrEqual)),
        ("x^2+y^2<=4", inequality("x^2+y^2-4", InequalityRelation::LessOrEqual)),
        ("sin(x)>=y", inequality("y-sin(x)", InequalityRelation::LessOrEqual)),
        (
            "region",
            GraphKind::Region { predicate: "x>=-1 and y<=2".into(), boundary_style: BoundaryStyle::Solid },
        ),
        (
            "polar",
            GraphKind::PolarImplicit { expression: "r-2-cos(theta)".into(), parameter: "theta".into() },
        ),
    ]
}

#[test]
fn defaults_and_cpu_ids_keep_geometry_unchanged() {
    for (name, kind) in families() {
        let base = sample(kind.clone(), false, &[]);
        assert!(base.implicit_shader.is_none(), "{name}");
        let forced = sample(kind.clone(), true, &["g"]);
        assert_eq!(base, forced, "{name}: cpu_implicit_ids must restore the CPU output");
        let other = sample(kind, false, &["g"]);
        assert_eq!(base, other, "{name}");
    }
}

#[test]
fn enabled_families_carry_a_shader_and_a_coarse_preview() {
    for (name, kind) in families() {
        let shaded = sample(kind.clone(), true, &[]);
        let cpu = sample(kind.clone(), false, &[]);
        let shader = shaded.implicit_shader.as_ref().unwrap_or_else(|| panic!("{name}: no shader"));
        match (&kind, shader) {
            (GraphKind::Inequality { .. } | GraphKind::Region { .. }, ImplicitShader::Fill { boundaries, .. }) => {
                assert!(!boundaries.is_empty(), "{name}");
                assert!(shaded.inequality_mesh.is_empty(), "{name}: fill geometry replaced");
                assert!(shaded.styled_contours.is_empty(), "{name}");
                assert_eq!(shaded.boundary_style, cpu.boundary_style, "{name}");
                assert!(!shaded.contours.is_empty(), "{name}: coarse picking contour");
            }
            (GraphKind::PolarImplicit { .. }, ImplicitShader::Expression { mask: None, .. }) => {
                assert!(!shaded.contours.is_empty(), "{name}");
            }
            _ => panic!("{name}: unexpected shader shape"),
        }
        assert_eq!(shaded.quality, SamplingQuality::Partial, "{name}");
        assert!(!cpu.inequality_mesh.is_empty() || !cpu.contours.is_empty(), "{name}");
        // The wire format round-trips.
        let json = serde_json::to_string(&shaded).unwrap();
        let back: GraphOutput = serde_json::from_str(&json).unwrap();
        assert_eq!(back.implicit_shader, shaded.implicit_shader, "{name}");
    }
}

#[test]
fn dashed_boundaries_stay_on_the_cpu() {
    for kind in [
        GraphKind::Inequality { expression: "y-x^2".into(), relation: InequalityRelation::Less },
        GraphKind::Inequality { expression: "y-x^2".into(), relation: InequalityRelation::Greater },
        GraphKind::Region { predicate: "x>0 and y<=1".into(), boundary_style: BoundaryStyle::Mixed },
        GraphKind::Region { predicate: "x>0 and y<1".into(), boundary_style: BoundaryStyle::Dashed },
        GraphKind::Region { predicate: "x>=0 and y<=1".into(), boundary_style: BoundaryStyle::Dashed },
    ] {
        let mut on = sample(kind.clone(), true, &[]);
        assert!(on.implicit_shader.is_none());
        // The GPU was offered the graph and said why it did not take it.
        let note = on.shader_note.take().expect("a declined graph carries its reason");
        assert!(note.contains("dashed"), "{note}");
        assert_eq!(on, sample(kind, false, &[]));
    }
}

#[test]
fn polar_shader_is_flagged_and_old_payloads_parse() {
    let out = sample(
        GraphKind::PolarImplicit { expression: "r-2-cos(theta)".into(), parameter: "theta".into() },
        true,
        &[],
    );
    let Some(ImplicitShader::Expression { polar: true, .. }) = &out.implicit_shader else {
        panic!("polar flag")
    };
    let mut json = serde_json::to_value(&out.implicit_shader).unwrap();
    assert_eq!(json["polar"], true);
    json.as_object_mut().unwrap().remove("polar");
    let Ok(ImplicitShader::Expression { polar: false, .. }) = serde_json::from_value(json) else {
        panic!("old payload")
    };
    let plain = sample(GraphKind::Implicit { expression: "x^2+y^2-1".into() }, true, &[]);
    assert!(serde_json::to_value(&plain.implicit_shader).unwrap().get("polar").is_none());
}

#[test]
fn unproven_fills_fall_back_to_cpu() {
    // Jumps, equality restrictions and restricted polar fields stay numerical.
    for kind in [
        GraphKind::Inequality { expression: "y-floor(x)".into(), relation: InequalityRelation::Less },
        GraphKind::Inequality { expression: "(y-x){x=1}".into(), relation: InequalityRelation::Less },
        GraphKind::PolarImplicit { expression: "(r-2){theta>0}".into(), parameter: "theta".into() },
    ] {
        let out = sample(kind, true, &[]);
        assert!(out.implicit_shader.is_none());
    }
}

#[test]
fn restricted_inequality_mask_and_old_payloads_parse() {
    let out = sample(
        GraphKind::Inequality { expression: "y-x".into(), relation: InequalityRelation::LessOrEqual },
        true,
        &[],
    );
    assert!(matches!(out.implicit_shader, Some(ImplicitShader::Fill { .. })));
    let restricted = sample(GraphKind::Implicit { expression: "(x^2+y^2-1){x>0}".into() }, true, &[]);
    assert!(matches!(restricted.implicit_shader, Some(ImplicitShader::Expression { mask: Some(_), .. })));
    // An output without any shader field and options without the new flags still parse.
    let json = serde_json::to_value(sample(GraphKind::Implicit { expression: "x-y".into() }, false, &[])).unwrap();
    let mut old = json.clone();
    old.as_object_mut().unwrap().remove("implicit_shader");
    let parsed: GraphOutput = serde_json::from_value(old).unwrap();
    assert!(parsed.implicit_shader.is_none());
    let options: SamplingOptions = serde_json::from_str(r#"{"contour_resolution":16}"#).unwrap();
    assert!(!options.prefer_implicit_shader && !options.cpu_implicit_ids.contains("g"));
}
