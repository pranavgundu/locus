use locus_core::{
    api::{self, Request},
    document::{Document, ExpressionRow},
    expression::{self, Context, FastProgram, FunctionDef, Value},
    graphing::{SamplingOptions, Viewport},
    runtime::SceneSession,
    scene,
};
use serde_json::json;

fn view() -> Viewport {
    Viewport {
        x_min: -3.,
        x_max: 3.,
        y_min: -3.,
        y_max: 3.,
    }
}
fn doc() -> Document {
    Document {
        expressions: vec![
            ExpressionRow {
                id: "a".into(),
                source: "a=2".into(),
                disabled: false,
            },
            ExpressionRow {
                id: "f".into(),
                source: "f(t)=a*sin(t)".into(),
                disabled: false,
            },
            ExpressionRow {
                id: "g".into(),
                source: "y=f(x)".into(),
                disabled: false,
            },
            ExpressionRow {
                id: "bad".into(),
                source: "y=unknown(x)".into(),
                disabled: false,
            },
        ],
        ..Default::default()
    }
}
#[test]
fn streaming_matches_typed_results_and_preserves_errors() {
    for input in [
        json!({"operation":"evaluate","source":"[1...2000]"}),
        json!({"operation":"evaluate","source":"sqrt(-1)","context":{"complex_mode":true}}),
        json!({"operation":"scene","document":doc(),"viewport":view(),"options":{"samples":32}}),
        json!({"operation":"statistics","request":{"operation":"summary","values":[1,2,3,4]}}),
        json!({"operation":"compile_shader","source":"sin(x*y)","inputs":["x","y"]}),
    ] {
        let request: Request = serde_json::from_value(input.clone()).unwrap();
        let typed = request.execute().unwrap();
        let streamed: serde_json::Value =
            serde_json::from_str(&api::execute_json(&input.to_string()).unwrap()).unwrap();
        assert_eq!(streamed, typed, "{input}");
    }
    assert!(api::response_json(&vec![f64::NAN]).is_err());
    assert!(api::response_json(&json!({"number":123})).is_ok());
    assert!(
        api::parse_request(&" ".repeat(4 * 1024 * 1024 + 1))
            .unwrap_err()
            .contains("4 MiB")
    );
}
#[test]
fn resident_samples_keep_context_order_errors_and_do_not_mutate_definitions() {
    let prepared = scene::prepare(&doc(), false).unwrap();
    let session = SceneSession::from_json(&api::response_json(&prepared).unwrap()).unwrap();
    let ids = vec!["bad".into(), "g".into(), "g".into(), "missing".into()];
    let options = SamplingOptions {
        samples: 32,
        ..Default::default()
    };
    let full = scene::sample(&prepared, view(), options).unwrap();
    let selected = session.sample(Some(&ids), view(), options).unwrap();
    assert_eq!(
        selected
            .rows
            .iter()
            .map(|r| r.result.id.as_str())
            .collect::<Vec<_>>(),
        vec!["g", "bad"]
    );
    for row in &selected.rows {
        let expected = full
            .rows
            .iter()
            .find(|r| r.result.id == row.result.id)
            .unwrap();
        assert_eq!(
            api::response_json(row).unwrap(),
            api::response_json(expected).unwrap()
        );
    }
    let first = session
        .sample_json("[\"g\"]", view(), "{\"samples\":32}")
        .unwrap();
    session
        .sample_json(
            "[\"g\"]",
            Viewport {
                x_min: 0.,
                x_max: 10.,
                ..view()
            },
            "{}",
        )
        .unwrap();
    assert_eq!(
        first,
        session
            .sample_json("[\"g\"]", view(), "{\"samples\":32}")
            .unwrap()
    );
    assert_eq!(
        session
            .sample(Some(&[]), view(), options)
            .unwrap()
            .rows
            .len(),
        0
    );
    assert!(session.sample_json("not JSON", view(), "{}").is_err());
    let invalid: serde_json::Value = serde_json::from_str(
        &session
            .sample_json("[\"g\"]", view(), "{\"samples\":0}")
            .unwrap(),
    )
    .unwrap();
    assert!(
        invalid["rows"][0]["error"]
            .as_str()
            .unwrap()
            .contains("samples")
    );
}
#[test]
fn reused_scratch_handles_inlined_locals_and_rejects_wrong_buffers() {
    let mut context = Context::default();
    let parameters = (0..24).map(|i| format!("p{i}")).collect::<Vec<_>>();
    context.functions.insert(
        "f".into(),
        FunctionDef {
            parameters: parameters.clone(),
            body: parameters.join("+"),
        },
    );
    let source = format!(
        "f({})",
        (0..24)
            .map(|i| format!("x+{i}"))
            .collect::<Vec<_>>()
            .join(",")
    );
    let compiled = expression::compile(&source).unwrap();
    let program = FastProgram::compile(&compiled, &["x"], &[], &context).unwrap();
    assert!(program.scratch_len() > 16);
    let mut scratch = vec![f64::NAN; program.scratch_len()];
    for x in [2., -3., 0., 1e-10] {
        context.variables.insert("x".into(), Value::Number(x));
        assert_eq!(
            program.eval_with_scratch(&[x], &mut scratch),
            Some(compiled.evaluate(&context).unwrap().as_number().unwrap())
        );
    }
    assert!(program.eval_with_scratch(&[], &mut scratch).is_none());
    assert!(program.eval_with_scratch(&[0.], &mut []).is_none());
    assert!(program.eval(&[0., 1.]).is_none());
}
#[test]
fn dynamic_domains_use_the_same_native_and_browser_routing_policy() {
    let document = Document {
        expressions: vec![ExpressionRow {
            id: "curve".into(),
            source: "(t,t^2) for 0<=t<=1".into(),
            disabled: false,
        }],
        ..Default::default()
    };
    assert!(scene::requires_viewport_preparation(&document, false));
    let output = scene::scene(&document, view(), SamplingOptions::default(), false).unwrap();
    assert!(
        output.rows[0]
            .graph
            .as_ref()
            .is_some_and(|g| !g.segments.is_empty())
    );
    let hidden = Document {
        hidden_graphs: vec!["curve".into()],
        ..document
    };
    assert!(!scene::requires_viewport_preparation(&hidden, false));
}
#[test]
fn invalid_numeric_controls_fail_before_solving_or_rendering() {
    use locus_core::{
        domain_coloring,
        ode::{self, Equation, FieldRequest, OdeRequest},
    };
    let request = OdeRequest {
        equations: vec![Equation {
            variable: "y".into(),
            derivative: "y".into(),
            initial: 1.,
        }],
        independent: "t".into(),
        start: 0.,
        end: 1.,
        context: Context::default(),
        tolerance: 1e-8,
        max_step: None,
    };
    for h in [0., -1., f64::NAN, f64::INFINITY] {
        assert!(
            ode::solve(&OdeRequest {
                max_step: Some(h),
                ..request.clone()
            })
            .is_err()
        );
    }
    let mut invalid = request.clone();
    invalid.equations[0].initial = f64::INFINITY;
    assert!(ode::solve(&invalid).is_err());
    let huge = Viewport {
        x_min: -f64::MAX,
        x_max: f64::MAX,
        ..view()
    };
    assert!(huge.validate().is_err());
    assert!(
        ode::field(&FieldRequest {
            dx: "x".into(),
            dy: None,
            viewport: huge,
            density: 8,
            context: Context::default()
        })
        .is_err()
    );
    let image = domain_coloring::DomainColoringRequest {
        source: "z".into(),
        viewport: huge,
        width: 8,
        height: 8,
        variable: "z".into(),
        context: Context::default(),
    };
    assert!(domain_coloring::render(&image).is_err());
    let vectors = ode::field(&FieldRequest {
        dx: "1e300".into(),
        dy: Some("-1e300".into()),
        viewport: Viewport {
            x_min: -1e-200,
            x_max: 1e-200,
            y_min: -1e-200,
            y_max: 1e-200,
        },
        density: 4,
        context: Context::default(),
    })
    .unwrap();
    assert_eq!(vectors.len(), 16);
    assert!(vectors.iter().all(|v| v.start.x.is_finite()
        && v.start.y.is_finite()
        && v.end.x.is_finite()
        && v.end.y.is_finite()));
    assert!(
        vectors
            .iter()
            .any(|v| v.end.x > v.start.x && v.end.y < v.start.y)
    );
    assert_eq!(domain_coloring::colour(1.7e308, 1.7e308)[3], 255);
}

#[test]
fn bound_unicode_identifiers_work_across_numerical_backends() {
    use locus_core::{
        calculus, domain_coloring,
        integration::{self, Bound, IntegrationOptions},
        ode::{self, Equation, OdeRequest},
    };
    let integral = integration::integrate(
        "α^2",
        "α",
        (Bound::Finite(0.), Bound::Finite(2.)),
        &Context::default(),
        IntegrationOptions::default(),
    )
    .unwrap();
    assert!((integral.value - 8. / 3.).abs() < 1e-10);
    let solved = ode::solve(&OdeRequest {
        equations: vec![Equation {
            variable: "α".into(),
            derivative: "α".into(),
            initial: 1.,
        }],
        independent: "β".into(),
        start: 0.,
        end: 1.,
        context: Context::default(),
        tolerance: 1e-9,
        max_step: None,
    })
    .unwrap();
    assert!((solved.states["α"].last().unwrap() - std::f64::consts::E).abs() < 1e-8);
    let derivative =
        calculus::wirtinger_derivative("α^2", "α", (2., 0.), &Context::default()).unwrap();
    assert!((derivative.0 - 4.).abs() < 1e-7 && derivative.1.abs() < 1e-7);
    let image = domain_coloring::DomainColoringRequest {
        source: "α^2".into(),
        variable: "α".into(),
        viewport: view(),
        width: 8,
        height: 8,
        context: Context::default(),
    };
    let reference = domain_coloring::DomainColoringRequest {
        source: "z^2".into(),
        variable: "z".into(),
        ..image.clone()
    };
    assert_eq!(
        domain_coloring::render(&image).unwrap().rgba,
        domain_coloring::render(&reference).unwrap().rgba
    );
    for name in ["x+y", "2", "pi", ""] {
        assert!(expression::input_identifier(name).is_err(), "{name}");
    }
}

#[test]
fn compiled_data_tables_match_the_interpreter_and_have_bounded_interval_cost() {
    let mut context = Context::default();
    context.variables.insert(
        "a".into(),
        Value::List(vec![
            Value::Number(-2.),
            Value::Undefined,
            Value::Number(7.),
            Value::Number(4.),
        ]),
    );
    for source in ["a[x]", "2*a[x]+1", "a[floor(x)]"] {
        let ast = expression::compile(source).unwrap();
        let program = FastProgram::compile(&ast, &["x"], &[], &context).unwrap();
        assert!(program.has_jumps());
        for x in [-1., 0., 1., 1.5, 2., 3., 4., 5., f64::INFINITY] {
            context.variables.insert("x".into(), Value::Number(x));
            let expected = ast
                .evaluate(&context)
                .ok()
                .and_then(|v| v.as_number().ok())
                .filter(|v| v.is_finite());
            assert_eq!(program.eval(&[x]), expected, "{source} at {x}");
        }
        let range = program.bound(&[(1., 4.)]).unwrap();
        assert!(range.lo <= -2. && range.hi >= 7.);
        assert!(program.bound(&[]).is_none());
        assert!(program.to_shader(128).is_err());
    }
    let ast = expression::compile("a[x]").unwrap();
    let program = FastProgram::compile(&ast, &["x"], &[], &context).unwrap();
    assert!(program.bound(&[(5., 6.)]).unwrap().is_empty());
    // A compiled table is a snapshot of this compilation's context, not a
    // mutable/global cache that could leak data between fits or documents.
    context
        .variables
        .insert("a".into(), Value::List(vec![Value::Number(100.)]));
    assert_eq!(program.eval(&[1.]), Some(-2.));
    assert_eq!(
        FastProgram::compile(&ast, &["x"], &[], &context)
            .unwrap()
            .eval(&[1.]),
        Some(100.)
    );
}

#[test]
fn json_boundary_preserves_finite_double_bits_including_subnormals() {
    let mut values = vec![
        0.0,
        -0.0,
        f64::MIN_POSITIVE,
        f64::from_bits(1),
        f64::MAX,
        -f64::MAX,
        0.1,
    ];
    let mut bits = 0x1234_5678_9abc_def0u64;
    for _ in 0..4096 {
        bits = bits
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let value = f64::from_bits(bits);
        if value.is_finite() {
            values.push(value);
        }
    }
    let decoded: Vec<f64> = serde_json::from_str(&api::response_json(&values).unwrap()).unwrap();
    assert_eq!(
        values.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
        decoded.iter().map(|v| v.to_bits()).collect::<Vec<_>>()
    );
}

#[test]
fn fresh_scalar_substitutions_compile_with_simultaneous_and_function_scope_semantics() {
    let mut context = Context::default();
    context.functions.insert(
        "f".into(),
        FunctionDef {
            parameters: vec!["t".into()],
            body: "a*t".into(),
        },
    );
    for source in [
        "a*x with a=2",
        "a+b with a=x,b=2*x",
        "f(x) with a=3",
        "(a*x with a=2) with b=3",
        "a[row] with row=x",
    ] {
        let mut local = context.clone();
        if source.contains("a[") {
            local.variables.insert(
                "a".into(),
                Value::List(vec![Value::Number(1.), Value::Number(5.)]),
            );
        }
        let ast = expression::compile(source).unwrap();
        let program = FastProgram::compile(&ast, &["x"], &[], &local).unwrap();
        for x in [1., 2.] {
            local.variables.insert("x".into(), Value::Number(x));
            assert_eq!(
                program.eval(&[x]),
                Some(ast.evaluate(&local).unwrap().as_number().unwrap()),
                "{source}"
            );
        }
    }
    context.variables.insert("a".into(), Value::Number(1.));
    assert!(
        FastProgram::compile(
            &expression::compile("a with a=2").unwrap(),
            &["x"],
            &[],
            &context
        )
        .is_none()
    );
    // Dependent definitions require recomputation by the interpreter.
    context.definitions.insert("b".into(), "q*2".into());
    assert!(
        FastProgram::compile(
            &expression::compile("b with q=x").unwrap(),
            &["x"],
            &[],
            &context
        )
        .is_none()
    );
}

#[test]
fn potentially_undefined_unused_bindings_retain_the_interpreter() {
    let mut context = Context::default();
    context.functions.insert(
        "f".into(),
        FunctionDef {
            parameters: vec!["t".into()],
            body: "1".into(),
        },
    );
    context.variables.insert("x".into(), Value::Number(1.));
    for source in ["f(1/0)", "x with a=1/0", "x with a=ln(-1)"] {
        let ast = expression::compile(source).unwrap();
        assert_eq!(ast.evaluate(&context).unwrap().as_number().unwrap(), 1.);
        assert!(
            FastProgram::compile(&ast, &["x"], &[], &context).is_none(),
            "{source}"
        );
    }
}

/// A slider-driven document: cross-row functions, a random list, colors, a
/// regression and rows that never depend on the slider.
fn animated(a: f64, b: f64, seed: u64, extra: bool) -> Document {
    let row = |id: &str, source: &str| ExpressionRow {
        id: id.into(),
        source: source.into(),
        disabled: false,
    };
    let mut expressions = vec![
        row("a", &format!("a={a}")),
        row("b", &format!("b={b}")),
        row("h", "h(t)=a*sin(t)+c"),
        row("c", "c=b/2"),
        row("curve", "y=h(x)"),
        row("fixed", "y=x^2/9"),
        row("circle", "x^2+y^2=4"),
        row("shifted", "(x-b)^2+y^2=1"),
        row("points", "(random(5),random(5))"),
        row("xs", "x_1=[1,2,3,4,5]"),
        row("ys", "y_1=[2.1,3.9,6.2,7.8,10.1]"),
        row("fit", "y_1~m*x_1+k"),
        row("painted", "y=sin(x)"),
    ];
    if extra {
        expressions.push(row("extra", "y=a*x"));
    }
    let mut document = Document {
        expressions,
        random_seed: seed,
        ..Default::default()
    };
    document.colors.insert("painted".into(), "hsv(360*a/6,1,1)".into());
    document.regressions.insert("fit".into(), Default::default());
    document
}

fn same(left: &scene::Scene, right: &scene::Scene, context: &str) {
    assert_eq!(
        serde_json::to_value(left).unwrap(),
        serde_json::to_value(right).unwrap(),
        "{context}"
    );
}

#[test]
fn cached_rows_and_plan_deltas_match_a_fresh_full_evaluation() {
    let options = SamplingOptions {
        samples: 64,
        contour_resolution: 24,
        ..Default::default()
    };
    let steps = [
        (1.0, 2.0, 7, false),
        (1.5, 2.0, 7, false), // a moves: dependents resample, `fixed`/`circle` do not
        (1.5, 2.5, 7, false), // b moves
        (1.5, 2.5, 8, false), // new random seed
        (1.5, 2.5, 8, true),  // a row is added
        (1.0, 2.0, 7, false), // back to the first state, row removed
    ];
    let cache = std::sync::Mutex::new(scene::RowCache::default());
    let mut held: Option<SceneSession> = None;
    let mut previous: Option<scene::PreparedScene> = None;
    let (mut reused, mut deltas) = (0, 0);
    for (step, &(a, b, seed, extra)) in steps.iter().enumerate() {
        let document = animated(a, b, seed, extra);
        let prepared = scene::prepare(&document, false).unwrap();
        let fresh = scene::sample(&prepared, view(), options).unwrap();
        // Prepared rows survive a JSON round trip, as when handed to a worker.
        let text = serde_json::to_string(&prepared).unwrap();
        let cached = scene::sample_cached_with_cancel(&prepared, view(), options, &|| Ok(()), &cache).unwrap();
        same(&cached, &fresh, &format!("cached step {step}"));
        let again = scene::sample_cached_with_cancel(&prepared, view(), options, &|| Ok(()), &cache).unwrap();
        same(&again, &fresh, &format!("repeat step {step}"));
        if let Some(previous) = &previous {
            reused += prepared
                .fingerprints
                .iter()
                .filter(|(id, print)| previous.fingerprints.get(*id) == Some(*print))
                .count();
        }
        // A session that was sent only the delta equals one built from the whole plan.
        match held.as_mut() {
            None => held = Some(SceneSession::from_json(&text).unwrap()),
            Some(session) => {
                let delta = session.replace_from_json(&text).unwrap();
                let mut follower = SceneSession::new(previous.clone().unwrap());
                if !delta.is_empty() {
                    deltas += 1;
                    follower.apply_delta_json(&delta).unwrap();
                    assert_eq!(
                        serde_json::to_value(follower.prepared()).unwrap(),
                        serde_json::to_value(&prepared).unwrap(),
                        "delta step {step}"
                    );
                }
                same(
                    &follower.sample(None, view(), options).unwrap(),
                    &fresh,
                    &format!("delta session step {step}"),
                );
            }
        }
        previous = Some(prepared);
    }
    assert!(reused > 0, "unchanged rows keep their fingerprints");
    assert!(deltas > 0, "some plan changes are small enough to travel as deltas");
}

#[test]
fn fingerprints_follow_what_a_graph_reads() {
    let print = |a: f64, b: f64| {
        scene::prepare(&animated(a, b, 7, false), false)
            .unwrap()
            .fingerprints
    };
    let (base, moved_a, moved_b) = (print(1.0, 2.0), print(1.5, 2.0), print(1.0, 2.5));
    for id in ["fixed", "circle", "points", "fit"] {
        assert_eq!(base[id], moved_a[id], "{id} ignores a");
    }
    for id in ["curve", "painted"] {
        assert_ne!(base[id], moved_a[id], "{id} reads a");
    }
    // `h` reads `c`, which reads `b`: the dependency is transitive.
    assert_ne!(base["curve"], moved_b["curve"]);
    assert_ne!(base["shifted"], moved_b["shifted"]);
    assert_eq!(base["circle"], moved_b["circle"]);
}
