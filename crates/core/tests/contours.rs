use locus_core::{
    expression::Context,
    graphing::{
        SamplingOptions, Viewport, classify_source, sample_graphs_with_context, sample_source,
    },
};

#[test]
fn oscillatory_level_set_vertices_lie_on_the_equation_and_paths_join() {
    let context = Context::default();
    let graph = classify_source("g", "sin(x)+sin(y)=sin(x*y)", &context).unwrap();
    let viewport = Viewport {
        x_min: -10.,
        x_max: 10.,
        y_min: -10.,
        y_max: 10.,
    };
    let output =
        sample_graphs_with_context(&[graph], viewport, SamplingOptions::default(), &context)
            .unwrap();
    let contours = &output[0].contours;
    assert!(!contours.is_empty());
    let mut interior_ends = 0;
    for path in contours {
        for p in path {
            let residual = (p.x.sin() + p.y.sin() - (p.x * p.y).sin()).abs();
            assert!(residual < 1e-6, "off-curve vertex {p:?}: {residual}");
        }
        let (a, b) = (path.first().unwrap(), path.last().unwrap());
        if (a.x - b.x).hypot(a.y - b.y) < 1e-7 {
            continue;
        }
        for p in [a, b] {
            if p.x.abs() < 9.999 && p.y.abs() < 9.999 {
                interior_ends += 1;
            }
        }
    }
    // Regular contour branches have no ends inside the plane. A few lattice
    // tangencies are permitted; hundreds of detached strokes are a regression.
    assert!(
        interior_ends < 16,
        "{interior_ends} dangling interior endpoints across {} paths",
        contours.len()
    );
}

#[test]
fn steep_contours_do_not_turn_poles_into_graphs() {
    let context = Context::default();
    let graph = classify_source("g", "1/x=y", &context).unwrap();
    let viewport = Viewport {
        x_min: -2.,
        x_max: 2.,
        y_min: -2.,
        y_max: 2.,
    };
    let output =
        sample_graphs_with_context(&[graph], viewport, SamplingOptions::default(), &context)
            .unwrap();
    for path in &output[0].contours {
        for p in path {
            assert!((p.x * p.y - 1.).abs() < 1e-6);
        }
        for pair in path.windows(2) {
            assert!(pair[0].x * pair[1].x > 0.);
        }
    }
}

#[test]
fn parametric_curves_refine_curvature_and_break_asymptotes() {
    let context = Context::default();
    let viewport = Viewport {
        x_min: -2.,
        x_max: 2.,
        y_min: -2.,
        y_max: 2.,
    };
    let options = SamplingOptions {
        samples: 8,
        ..SamplingOptions::default()
    };
    let output = sample_source(
        "g",
        "(cos(t),sin(t)) for 0<=t<=2pi",
        viewport,
        options,
        &context,
    )
    .unwrap();
    assert!(output[0].segments.iter().map(Vec::len).sum::<usize>() > 32);
    for path in &output[0].segments {
        for pair in path.windows(2) {
            let x = (pair[0].x + pair[1].x) * 0.5;
            let y = (pair[0].y + pair[1].y) * 0.5;
            assert!((x.hypot(y) - 1.).abs() < 0.002);
        }
    }
    let output =
        sample_source("g", "(t,tan(t)) for -2<=t<=2", viewport, options, &context).unwrap();
    for path in &output[0].segments {
        for pair in path.windows(2) {
            for pole in [-std::f64::consts::FRAC_PI_2, std::f64::consts::FRAC_PI_2] {
                assert!(
                    (pair[0].x - pole) * (pair[1].x - pole) >= 0.,
                    "stroke crosses asymptote: {pair:?}"
                );
            }
        }
    }
}

#[test]
fn translated_contours_do_not_overflow_endpoint_keys() {
    let context = Context::default();
    let center = 1e12;
    let graph =
        classify_source("g", "(x-1000000000000)^2+(y-1000000000000)^2=1", &context).unwrap();
    let viewport = Viewport {
        x_min: center - 2.,
        x_max: center + 2.,
        y_min: center - 2.,
        y_max: center + 2.,
    };
    let output =
        sample_graphs_with_context(&[graph], viewport, SamplingOptions::default(), &context)
            .unwrap();
    assert_eq!(output[0].contours.len(), 1);
    assert!(output[0].contours[0].len() > 100);
    for p in &output[0].contours[0] {
        assert!(((p.x - center).hypot(p.y - center) - 1.).abs() < 0.001);
    }
}

#[test]
fn variable_limit_integral_refines_both_branches_near_their_poles() {
    let viewport = Viewport {
        x_min: -33.,
        x_max: 47.,
        y_min: -17.,
        y_max: 17.,
    };
    let graph = sample_source(
        "g",
        "integral(t*sin(t)/(sin(t)+cos(t)),t,0,pi/x)",
        viewport,
        SamplingOptions {
            samples: 2400,
            ..SamplingOptions::default()
        },
        &Context::default(),
    )
    .unwrap()
    .remove(0);
    assert_eq!(graph.segments.len(), 2);
    let left = &graph.segments[0];
    let right = &graph.segments[1];
    assert!(
        left.last().unwrap().y <= viewport.y_min,
        "left stops at {:?}",
        left.last()
    );
    assert!(
        right.first().unwrap().y >= viewport.y_max,
        "right stops at {:?}",
        right.first()
    );
    assert!(left.iter().all(|p| p.x < -4.));
    assert!(right.iter().all(|p| p.x > 4. / 3.));
}

#[test]
fn cartesian_domain_edges_refine_in_both_directions() {
    let viewport = Viewport {
        x_min: -2.,
        x_max: 2.,
        y_min: -10.,
        y_max: 10.,
    };
    for source in ["ln(x)", "ln(-x)", "1/sqrt(x)", "1/sqrt(-x)"] {
        let graph = sample_source(
            "g",
            source,
            viewport,
            SamplingOptions {
                samples: 64,
                ..SamplingOptions::default()
            },
            &Context::default(),
        )
        .unwrap()
        .remove(0);
        assert!(
            graph
                .segments
                .iter()
                .flatten()
                .any(|p| p.y <= -10. || p.y >= 10.),
            "{source}: branch cut short"
        );
        assert!(
            graph
                .segments
                .iter()
                .flatten()
                .all(|p| if source.contains("-x") {
                    p.x < 0.
                } else {
                    p.x > 0.
                })
        );
    }
}

#[test]
fn implicit_roots_near_domain_boundaries_survive_zooming_out() {
    for span in [10., 7000., 1e6] {
        for source in ["x^(1/x)=1", "y^(1/y)=1"] {
            let viewport = Viewport {
                x_min: -span / 6.,
                x_max: span,
                y_min: -span / 6.,
                y_max: span,
            };
            let graph = sample_source(
                "g",
                source,
                viewport,
                SamplingOptions::default(),
                &Context::default(),
            )
            .unwrap()
            .remove(0);
            assert_eq!(graph.contours.len(), 1, "{source} at {span}");
            let path = &graph.contours[0];
            for p in path {
                let root = if source.starts_with('x') { p.x } else { p.y };
                assert!((root - 1.).abs() < 1e-7, "{source}: {p:?}");
            }
            let along =
                |p: &locus_core::graphing::Point| if source.starts_with('x') { p.y } else { p.x };
            let lo = path.iter().map(along).fold(f64::INFINITY, f64::min);
            let hi = path.iter().map(along).fold(f64::NEG_INFINITY, f64::max);
            assert!((lo + span / 6.).abs() < span * 1e-8 && (hi - span).abs() < span * 1e-8);
        }
    }
}

#[test]
fn finite_domain_endpoints_and_restrictions_are_not_extended_as_poles() {
    let viewport = Viewport {
        x_min: -2.,
        x_max: 2.,
        y_min: -10.,
        y_max: 10.,
    };
    for source in [
        "sqrt(x)",
        "sqrt(-x)",
        "x^(1/10)",
        "x^(1/100)",
        "ln(x){x>0.1}",
        "ln(-x){x< -0.1}",
    ] {
        let graph = sample_source(
            "g",
            source,
            viewport,
            SamplingOptions {
                samples: 64,
                ..SamplingOptions::default()
            },
            &Context::default(),
        )
        .unwrap()
        .remove(0);
        assert!(
            graph
                .segments
                .iter()
                .flatten()
                .all(|p| p.y > -3. && p.y < 2.),
            "{source}: finite endpoint was extended"
        );
    }
    let graph = sample_source(
        "g",
        "1000000sqrt(x)",
        viewport,
        SamplingOptions {
            samples: 64,
            ..SamplingOptions::default()
        },
        &Context::default(),
    )
    .unwrap()
    .remove(0);
    assert!(
        graph.segments.iter().flatten().any(|p| p.y < 1.),
        "visible domain endpoint missed when first sample is offscreen"
    );
}

#[test]
fn invalid_accumulation_samples_do_not_hide_valid_integral_branches() {
    let viewport = Viewport {
        x_min: -2.,
        x_max: 2.,
        y_min: -4.,
        y_max: 4.,
    };
    for source in [
        "y=integral(sqrt(t),t,0,x)",
        "y=integral(1/t,t,1,x)",
        "y=integral(1/(t-1),t,0,x)",
    ] {
        let graph = sample_source(
            "g",
            source,
            viewport,
            SamplingOptions {
                samples: 101,
                ..SamplingOptions::default()
            },
            &Context::default(),
        )
        .unwrap()
        .remove(0);
        let points: Vec<_> = graph.segments.iter().flatten().collect();
        assert!(points.len() > 20, "{source}: valid branch disappeared");
        for p in points {
            let expected = if source.contains("sqrt") {
                assert!(p.x >= 0.);
                (2. / 3.) * p.x.powf(1.5)
            } else if source.contains("1/t") {
                assert!(p.x > 0.);
                p.x.ln()
            } else {
                assert!(
                    p.x < 1. || (p.x - 1.).abs() < 1e-10 && p.y < viewport.y_min,
                    "{source}: invalid point {p:?}"
                );
                (1. - p.x).ln()
            };
            // An integral pole's final vertical continuation is below pixel resolution.
            if p.y > viewport.y_min && p.y < viewport.y_max {
                assert!(
                    (p.y - expected).abs() < 1e-6,
                    "{source}: {p:?}, expected {expected}"
                );
            }
        }
    }
}

#[test]
fn narrow_function_domains_between_uniform_samples_are_recovered() {
    let viewport = Viewport {
        x_min: -10.,
        x_max: 10.,
        y_min: -1.,
        y_max: 1.,
    };
    for source in [
        "y=x{0.1234<x<0.1235}",
        "y=x{0.1234<y<0.1235}",
        "y={0.1234<x<0.1235:x}",
        "y=sqrt(0.00000001-(x-0.12345)^2)",
    ] {
        let graph = sample_source(
            "g",
            source,
            viewport,
            SamplingOptions {
                samples: 64,
                ..SamplingOptions::default()
            },
            &Context::default(),
        )
        .unwrap()
        .remove(0);
        assert_eq!(graph.segments.len(), 1, "{source}");
        let path = &graph.segments[0];
        let (lo, hi) = (path.first().unwrap().x, path.last().unwrap().x);
        if source.contains("sqrt") {
            assert!(lo < 0.12336 && hi > 0.12354, "{source}: {lo}..{hi}");
        } else {
            assert!(
                (0.1234..0.123401).contains(&lo) && hi <= 0.1235 && hi > 0.123499,
                "{source}: {lo}..{hi}"
            );
        }
    }
}

#[test]
fn connected_points_and_degenerate_polygons_keep_visible_vertices() {
    use locus_core::graphing::{GraphExpression, GraphKind, LineStyle, Point, sample_graphs};
    let viewport = Viewport {
        x_min: -2.,
        x_max: 2.,
        y_min: -2.,
        y_max: 2.,
    };
    let point = Point { x: 1., y: 1. };
    for kind in [
        GraphKind::ConnectedPoints {
            points: vec![point],
            style: LineStyle::Solid,
            show_points: true,
            closed: false,
        },
        GraphKind::Polygon {
            vertices: vec![point],
        },
    ] {
        let graph = sample_graphs(
            &[GraphExpression {
                id: "g".into(),
                kind,
                visible: true,
            }],
            viewport,
            SamplingOptions::default(),
        )
        .unwrap()
        .remove(0);
        assert_eq!(graph.points, vec![point]);
    }
}

#[test]
fn implicit_root_survives_grid_edges_that_cross_a_domain_hole() {
    let viewport = Viewport {
        x_min: -1000.,
        x_max: 6500.,
        y_min: -1500.,
        y_max: 1500.,
    };
    for resolution in [32, 100, 128, 300] {
        let graph = sample_source(
            "g",
            "x^(1/x)=1",
            viewport,
            SamplingOptions {
                contour_resolution: resolution,
                ..SamplingOptions::default()
            },
            &Context::default(),
        )
        .unwrap()
        .remove(0);
        assert_eq!(graph.contours.len(), 1, "resolution {resolution}");
        assert!(graph.contours[0].iter().all(|p| (p.x - 1.).abs() < 1e-7));
    }
}

#[test]
fn tiled_cotangent_branches_reach_the_visible_window_edges() {
    let context = Context::default();
    let mut tops = Vec::new();
    let mut bottoms = Vec::new();
    // The screenshot's broad view: refine it in the same 4x4 tiles as the UI.
    for j in 0..4 {
        for i in 0..4 {
            let viewport = Viewport {
                x_min: -50. + i as f64 * 120.,
                x_max: -50. + (i + 1) as f64 * 120.,
                y_min: -90. + j as f64 * 72.5,
                y_max: -90. + (j + 1) as f64 * 72.5,
            };
            let graph = sample_source(
                "g",
                "cot(x)^1+y^1=1",
                viewport,
                SamplingOptions {
                    contour_resolution: 100,
                    ..SamplingOptions::default()
                },
                &context,
            )
            .unwrap()
            .remove(0);
            for p in graph.contours.iter().flatten() {
                if p.y > 199.99 {
                    tops.push(p.x);
                }
                if p.y < -89.99 {
                    bottoms.push(p.x);
                }
            }
        }
    }
    assert!(tops.len() > 130, "only {} upper branches", tops.len());
    assert!(bottoms.len() > 130, "only {} lower branches", bottoms.len());
}

#[test]
fn affine_implicit_solver_preserves_nonlinear_equations_and_domains() {
    use locus_core::expression::{FastProgram, compile};
    let context = Context::default();
    for source in ["cot(x)+y-1", "cot(x)^1+y^1-1", "3*y/2+sin(x)", "1/x-y"] {
        let program =
            FastProgram::compile(&compile(source).unwrap(), &["x", "y"], &[], &context).unwrap();
        let solved = program.solve_affine_input(1).unwrap();
        for x in [-1.1, -0.2, 0.2, 1.1] {
            let y = solved.eval(&[x, 0.0]).unwrap();
            assert!(program.eval(&[x, y]).unwrap().abs() < 1e-10, "{source}");
        }
        if source == "1/x-y" {
            assert!(solved.eval(&[0.0, 0.0]).is_none());
        }
    }
    for source in ["y^2+x^2-1", "x*y-1", "sin(y)-x", "y-y+x", "y^0+x", "y/x-1"] {
        let program =
            FastProgram::compile(&compile(source).unwrap(), &["x", "y"], &[], &context).unwrap();
        assert!(program.solve_affine_input(1).is_none(), "{source}");
    }
}

#[test]
fn undersampled_oscillations_are_partial_and_do_not_connect_different_waves() {
    use locus_core::{
        expression::{FastProgram, compile},
        graphing::SamplingQuality,
    };
    let context = Context::default();
    let program = FastProgram::compile(
        &compile("sin(x)+sin(y)-sin(x*y)").unwrap(),
        &["x", "y"],
        &[],
        &context,
    )
    .unwrap();
    let viewport = Viewport {
        x_min: -50.,
        x_max: 50.,
        y_min: -50.,
        y_max: 50.,
    };
    let graph = sample_source(
        "g",
        "sin(x)+sin(y)=sin(x*y)",
        viewport,
        SamplingOptions {
            contour_resolution: 64,
            ..SamplingOptions::default()
        },
        &context,
    )
    .unwrap()
    .remove(0);
    assert_eq!(graph.quality, SamplingQuality::Partial);
    for path in &graph.contours {
        for edge in path.windows(2) {
            let (_, phase) = program
                .contour_bound(&[
                    (edge[0].x.min(edge[1].x), edge[0].x.max(edge[1].x)),
                    (edge[0].y.min(edge[1].y), edge[0].y.max(edge[1].y)),
                ])
                .unwrap();
            assert!(
                phase <= std::f64::consts::FRAC_PI_2 + 1e-10,
                "aliased chord {edge:?}: phase {phase}"
            );
        }
    }
    // Local subdivision recovers complete geometry away from the origin.
    let tile = sample_source(
        "g",
        "sin(x)+sin(y)=sin(x*y)",
        Viewport {
            x_min: 40.,
            x_max: 41.,
            y_min: 40.,
            y_max: 41.,
        },
        SamplingOptions {
            contour_resolution: 64,
            ..SamplingOptions::default()
        },
        &context,
    )
    .unwrap()
    .remove(0);
    assert_eq!(tile.quality, SamplingQuality::Complete);
    assert!(!tile.contours.is_empty());
}

#[test]
fn oscillation_bounds_include_nested_functions_and_degree_mode() {
    use locus_core::expression::{AngleMode, FastProgram, compile};
    let mut context = Context::default();
    for (source, expected) in [("sin(x*y)", 22.), ("sin(10*sin(x))", 10.)] {
        let program =
            FastProgram::compile(&compile(source).unwrap(), &["x", "y"], &[], &context).unwrap();
        let (_, phase) = program.contour_bound(&[(0., 2.), (10., 11.)]).unwrap();
        assert!((phase - expected).abs() < 1e-10, "{source}: {phase}");
    }
    context.angle_mode = AngleMode::Degrees;
    let program = FastProgram::compile(&compile("sin(x)").unwrap(), &["x"], &[], &context).unwrap();
    assert!(
        (program.contour_bound(&[(0., 90.)]).unwrap().1 - std::f64::consts::FRAC_PI_2).abs()
            < 1e-10
    );
}

#[test]
fn branches_that_cross_at_a_small_angle_meet() {
    // Every point of a branch near the crossing has some drawn segment within one lattice cell of it.
    let context = Context::default();
    let (half, resolution) = (10.0, 100);
    let pi = std::f64::consts::PI;
    type Branch = fn(f64) -> f64;
    let shallow: [Branch; 2] = [|x| 0.31 * x, |x| 0.45 * x];
    let waves: [Branch; 2] = [|x| (6.5 * std::f64::consts::PI - x) / x, |x| (0.5 * std::f64::consts::PI + x) / x];
    for (source, branches, at) in [
        ("(y-0.31x)*(y-0.45x)+0*sin(x*y)=0", shallow, 0.0),
        ("sin(x*y)=cos(x)", waves, 3.0 * pi),
    ] {
        for shift in [0.0, 0.0123, 0.0377] {
            let viewport = Viewport { x_min: -half + shift, x_max: half + shift, y_min: -half + shift, y_max: half + shift };
            let options = SamplingOptions { contour_resolution: resolution, ..SamplingOptions::default() };
            let graph = classify_source("c", source, &context).unwrap();
            let contours = sample_graphs_with_context(&[graph], viewport, options, &context).unwrap().remove(0).contours;
            let cell = 2.0 * half / (4 * resolution) as f64;
            for i in -40..=40 {
                let x = at + f64::from(i) * cell * 0.25;
                for branch in branches {
                    let y = branch(x);
                    if x == 0.0 && !y.is_finite() || x > viewport.x_max || y.abs() > half {
                        continue;
                    }
                    let nearest = contours.iter().flat_map(|path| path.windows(2)).map(|s| {
                        let (ex, ey) = (s[1].x - s[0].x, s[1].y - s[0].y);
                        let t = (((x - s[0].x) * ex + (y - s[0].y) * ey) / (ex * ex + ey * ey)).clamp(0.0, 1.0);
                        (s[0].x + t * ex - x).hypot(s[0].y + t * ey - y)
                    }).fold(f64::INFINITY, f64::min);
                    assert!(nearest < cell, "{source} shift {shift} at ({x}, {y}): {} cells", nearest / cell);
                }
            }
        }
    }
}
