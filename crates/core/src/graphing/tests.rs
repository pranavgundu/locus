use super::*;
use crate::plots::PlotValue;
use crate::expression::{AngleMode, Context, FastProgram, Value, compile, evaluate};
use crate::geometry::{Arc, Line, LineExtent, Vec2, Vec3};
#[test]
fn periodic_tangent_is_exact_and_independent_of_zoom() {
    let context = Context::default();
    let graphs = classify_source("tan", "tan(35.6x)=0", &context).unwrap();
    for span in [10.0, 100.0, 1000.0, 1e12] {
        let viewport = Viewport {
            x_min: -span,
            x_max: span,
            y_min: -span,
            y_max: span,
        };
        let output = sample_graphs_with_context(
            std::slice::from_ref(&graphs),
            viewport,
            SamplingOptions::default(),
            &context,
        )
        .unwrap();
        let family = &output[0].periodic_lines;
        assert_eq!(family.len(), 1);
        assert_eq!(family[0].axis, "x");
        assert_eq!(family[0].offset, 0.0);
        assert!((family[0].spacing - std::f64::consts::PI / 35.6).abs() < 1e-14);
        assert!(output[0].contours.is_empty());
        assert!(serde_json::to_string(&output).unwrap().len() < 1000);
    }
}

#[test]
fn periodic_lines_respect_angles_offsets_and_targets() {
    for (source, degrees, axis, families) in [
        ("tan(-2x+1)=3", false, "x", 1),
        ("sin(3y+1)=0.5", false, "y", 2),
        ("cos(2x)=1", false, "x", 1),
        ("tan(35.6x)=0", true, "x", 1),
        ("sin(2x)=2", false, "x", 0),
    ] {
        let mut context = Context::default();
        if degrees {
            context.angle_mode = AngleMode::Degrees;
        }
        let graphs = classify_source("g", source, &context).unwrap();
        let viewport = Viewport {
            x_min: -10.0,
            x_max: 10.0,
            y_min: -10.0,
            y_max: 10.0,
        };
        let output = sample_graphs_with_context(
            std::slice::from_ref(&graphs),
            viewport,
            SamplingOptions::default(),
            &context,
        )
        .unwrap();
        assert_eq!(output[0].periodic_lines.len(), families, "{source}");
        let (lhs, rhs) = source.split_once('=').unwrap();
        let target: f64 = rhs.parse().unwrap();
        for family in &output[0].periodic_lines {
            assert_eq!(family.axis, axis);
            for k in -5..=5 {
                context.variables.insert(
                    axis.into(),
                    Value::Number(family.offset + k as f64 * family.spacing),
                );
                let value = evaluate(lhs, &context).unwrap().as_number().unwrap();
                assert!((value - target).abs() < 1e-10, "{source}: {value}");
            }
        }
    }
}

#[test]
fn restrictions_and_two_dimensional_relations_keep_contour_sampling() {
    let context = Context::default();
    let viewport = Viewport {
        x_min: -2.0,
        x_max: 2.0,
        y_min: -2.0,
        y_max: 2.0,
    };
    for source in ["tan(x)=0{y>0}", "sin(x)=cos(y)"] {
        let graphs = classify_source("g", source, &context).unwrap();
        let output = sample_graphs_with_context(
            std::slice::from_ref(&graphs),
            viewport,
            SamplingOptions::default(),
            &context,
        )
        .unwrap();
        assert!(output[0].periodic_lines.is_empty(), "{source}");
        assert!(!output[0].contours.is_empty(), "{source}");
    }
}

fn g(kind: GraphKind) -> GraphExpression {
    GraphExpression {
        id: "g".into(),
        kind,
        visible: true,
    }
}
#[test]
fn converts_statistical_plot_values_into_bounded_geometry() {
    let viewport = Viewport {
        x_min: -2.0,
        x_max: 4.0,
        y_min: -1.0,
        y_max: 5.0,
    };
    let histogram = g(GraphKind::DataPlot {
        plot: PlotValue::Histogram(crate::plots::HistogramSeries {
            bins: vec![crate::statistics::HistogramBin {
                lower: 0.0,
                upper: 1.0,
                count: 2,
                density: 0.5,
            }],
            alignment: crate::plots::BinAlignment::Left,
            height: crate::plots::HistogramHeight::Relative,
            bin_width: 1.0,
        }),
    });
    let result = sample_graphs(&[histogram], viewport, SamplingOptions::default()).unwrap();
    assert!(matches!(
        result[0].data_plot,
        Some(PlotGeometry::Histogram { ref bars }) if bars.len() == 1 && bars[0].height == 0.5
    ));

    let invalid = g(GraphKind::DataPlot {
        plot: PlotValue::DotPlot(crate::plots::DotPlot {
            stacks: vec![crate::plots::DotStack {
                x: f64::NAN,
                count: 1,
            }],
            bin_width: 1.0,
            position: crate::plots::DotPosition::Exact,
        }),
    });
    assert!(sample_graphs(&[invalid], viewport, SamplingOptions::default()).is_err());
}

#[test]
fn line_extent_clips_and_arc_uses_signed_radian_range() {
    let viewport = Viewport {
        x_min: -2.0,
        x_max: 2.0,
        y_min: -2.0,
        y_max: 2.0,
    };
    let infinite = Line::new(
        Vec3::default(),
        Vec3 {
            x: 1.0,
            y: 1.0,
            z: 0.0,
        },
        2,
    )
    .unwrap();
    let mut ray = Line::new(
        Vec3::default(),
        Vec3 {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        },
        2,
    )
    .unwrap();
    ray.extent = LineExtent::Ray;
    let mut segment = Line::new(
        Vec3::default(),
        Vec3 {
            x: 5.0,
            y: 0.0,
            z: 0.0,
        },
        2,
    )
    .unwrap();
    segment.extent = LineExtent::Segment;
    let arc = Arc::new(Vec2::default(), 1.0, 0.0, std::f64::consts::FRAC_PI_2).unwrap();
    let outputs = sample_graphs(
        &[
            g(GraphKind::Line2d { line: infinite }),
            g(GraphKind::Line2d { line: ray }),
            g(GraphKind::Line2d { line: segment }),
            g(GraphKind::Arc { arc }),
        ],
        viewport,
        SamplingOptions::default(),
    )
    .unwrap();
    assert_eq!(
        outputs[0].segments[0],
        vec![Point { x: -2.0, y: -2.0 }, Point { x: 2.0, y: 2.0 }]
    );
    assert_eq!(outputs[1].segments[0][0], Point { x: 0.0, y: 0.0 });
    assert_eq!(outputs[1].segments[0][1], Point { x: 2.0, y: 0.0 });
    assert_eq!(outputs[2].segments[0][1], Point { x: 2.0, y: 0.0 });
    assert_eq!(
        outputs[3].segments[0].first(),
        Some(&Point { x: 1.0, y: 0.0 })
    );
    let last = outputs[3].segments[0].last().unwrap();
    assert!(last.x.abs() < 1e-12 && (last.y - 1.0).abs() < 1e-12);

    let context = Context::default();
    let classified = classify_source("source-line", "segment((0,0),(5,0))", &context).unwrap();
    assert!(
        matches!(classified.kind, GraphKind::Line2d { line } if line.extent == LineExtent::Segment)
    );
    let classified_arc =
        classify_source("source-arc", "arc((1,0),(0,1),(-1,0))", &context).unwrap();
    assert!(matches!(classified_arc.kind, GraphKind::Arc { .. }));
}

#[test]
fn affine_functions_use_two_vertices_at_high_density_and_extreme_zoom() {
    for span in [10.0, 1e6, 1e12] {
        for expression in ["2*x+1", "1000*x", "3", "(2*x-1)/3"] {
            let sampled = sample_graphs(
                &[g(GraphKind::Function {
                    expression: expression.into(),
                })],
                Viewport {
                    x_min: -span,
                    x_max: span,
                    y_min: -span,
                    y_max: span,
                },
                SamplingOptions {
                    samples: 10_000,
                    ..SamplingOptions::default()
                },
            )
            .unwrap();
            assert_eq!(sampled[0].segments.len(), 1, "{expression}");
            assert_eq!(sampled[0].segments[0].len(), 2, "{expression}");
            assert!(matches!(sampled[0].quality, SamplingQuality::Complete));
        }
    }
}

#[test]
fn samples_function_and_splits_pole() {
    let r = sample_graphs(
        &[g(GraphKind::Function {
            expression: "1/x".into(),
        })],
        Viewport {
            x_min: -1.0,
            x_max: 1.0,
            y_min: -5.0,
            y_max: 5.0,
        },
        SamplingOptions::default(),
    )
    .unwrap();
    assert!(r[0].segments.len() >= 2);
}

#[test]
fn function_sampling_refines_curved_intervals() {
    let graph = g(GraphKind::Function {
        expression: "x^2".into(),
    });
    let sampled = sample_graphs(
        &[graph],
        Viewport {
            x_min: -1.0,
            x_max: 1.0,
            y_min: -0.1,
            y_max: 1.0,
        },
        SamplingOptions {
            samples: 2,
            ..SamplingOptions::default()
        },
    )
    .unwrap();
    assert!(sampled[0].segments.iter().map(Vec::len).sum::<usize>() > 2);
}

#[test]
fn zoomed_out_parabola_keeps_its_vertex_and_smooth_visible_branches() {
    for (span, samples) in [100.0, 10_000.0, 1_000_000.0, 1e9, 1e12]
        .into_iter()
        .flat_map(|span| [1200, 6000, 10_000].map(|samples| (span, samples)))
    {
        let sampled = sample_graphs(
            &[g(GraphKind::Function {
                expression: "x^2".into(),
            })],
            Viewport {
                x_min: -span,
                x_max: span,
                y_min: -span,
                y_max: span,
            },
            SamplingOptions {
                samples,
                ..SamplingOptions::default()
            },
        )
        .unwrap();
        let graph = &sampled[0];
        assert_eq!(graph.quality, SamplingQuality::Complete, "span {span}");
        let points: Vec<_> = graph.segments.iter().flatten().collect();
        assert!(
            points.iter().any(|p| p.y < span * 0.0002),
            "missing vertex at span {span}"
        );
        // Check the interpolation error of every visible chord, in pixels on a 2000px viewport, rather than
        // just counting sampled points.
        let px = |v: f64| v / (2.0 * span) * 2000.0;
        for segment in &graph.segments {
            for pair in segment.windows(2) {
                let [a, b] = [pair[0], pair[1]];
                if a.y.min(b.y) > span {
                    continue;
                }
                let x = (a.x + b.x) * 0.5;
                let (dx, dy) = (px(b.x - a.x), px(b.y - a.y));
                let (cx, cy) = (px(x - a.x), px(x * x - a.y));
                let error_px = (dx * cy - dy * cx).abs() / dx.hypot(dy);
                assert!(
                    error_px <= 0.25,
                    "{error_px}px error at span {span}: {a:?} to {b:?}"
                );
            }
        }
        assert!(
            points.len() < samples + 2000,
            "offscreen refinement at span {span}"
        );
    }
}

#[test]
fn offscreen_probes_do_not_hide_a_shifted_quadratic_minimum() {
    let sampled = sample_graphs(
        &[g(GraphKind::Function {
            expression: "(x-50000)^2".into(),
        })],
        Viewport {
            x_min: -5e8,
            x_max: 5e8,
            y_min: -5e8,
            y_max: 5e8,
        },
        SamplingOptions {
            samples: 6000,
            ..SamplingOptions::default()
        },
    )
    .unwrap();
    assert!(sampled[0].segments.iter().flatten().any(|p| p.y < 1e5));
    assert_eq!(sampled[0].quality, SamplingQuality::Complete);
}

#[test]
fn interval_bounds_recover_a_narrow_cartesian_peak() {
    let context = Context::default();
    let graph = classify_source("peak", "y=exp(-1e14*(x-0.123)^2)", &context).unwrap();
    let viewport = Viewport {
        x_min: -2.0,
        x_max: 2.0,
        y_min: -2.0,
        y_max: 2.0,
    };
    let output = sample_graphs_with_context(
        std::slice::from_ref(&graph),
        viewport,
        SamplingOptions::default(),
        &context,
    )
    .unwrap();
    let peak = output[0]
        .segments
        .iter()
        .flatten()
        .map(|p| p.y)
        .fold(0.0f64, f64::max);
    assert!(peak > 0.9, "recovered peak only reached {peak}");
}

#[test]
fn function_refinement_reports_partial_detail_when_its_budget_runs_out() {
    let samples = 64;
    let sampled = sample_graphs(
        &[g(GraphKind::Function {
            expression: "sin(1000x)".into(),
        })],
        Viewport {
            x_min: -1.0,
            x_max: 1.0,
            y_min: -1.0,
            y_max: 1.0,
        },
        SamplingOptions {
            samples,
            ..SamplingOptions::default()
        },
    )
    .unwrap();
    assert_eq!(sampled[0].quality, SamplingQuality::Partial);
    assert!(
        sampled[0].segments.iter().map(Vec::len).sum::<usize>()
            <= function_evaluation_limit(samples)
    );
}

#[test]
fn zoomed_out_oscillation_spans_the_viewport_without_running_out() {
    for span in [100.0, 1_000.0, 100_000.0] {
        let sampled = sample_graphs(
            &[g(GraphKind::Function {
                expression: "10sin(x)".into(),
            })],
            Viewport {
                x_min: -span,
                x_max: span,
                y_min: -span,
                y_max: span,
            },
            SamplingOptions::default(),
        )
        .unwrap();
        assert_eq!(sampled[0].quality, SamplingQuality::Complete, "span {span}");
        let xs: Vec<f64> = sampled[0].segments.iter().flatten().map(|p| p.x).collect();
        let (lo, hi) = xs
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), &x| {
                (a.min(x), b.max(x))
            });
        assert!(
            lo <= -span * 0.99 && hi >= span * 0.99,
            "span {span}: covered {lo}..{hi}"
        );
        assert_eq!(
            sampled[0].segments.len(),
            1,
            "span {span}: the band stays one stroke"
        );
    }
}

#[test]
fn accumulation_graphs_integrate_once_across_ordered_samples() {
    let context = Context::default();
    let graph = classify_source("area", "y=integral(t^2,t,0,x)", &context).unwrap();
    let sampled = sample_graphs_with_context(
        &[graph],
        Viewport {
            x_min: 0.0,
            x_max: 1.0,
            y_min: 0.0,
            y_max: 0.5,
        },
        SamplingOptions {
            samples: 5,
            ..SamplingOptions::default()
        },
        &context,
    )
    .unwrap();
    let endpoint = sampled[0].segments.last().unwrap().last().unwrap();
    assert!((endpoint.y - 1.0 / 3.0).abs() < 1e-8);
}
#[test]
fn logarithmic_x_sampling_covers_each_visible_decade() {
    let context = Context::default();
    let graph = classify_source("decades", "y=log10(x)", &context).unwrap();
    let viewport = Viewport {
        x_min: 1e-6,
        x_max: 1e6,
        y_min: -8.,
        y_max: 8.,
    };
    let outputs = sample_graphs_with_context(
        &[graph],
        viewport,
        SamplingOptions {
            samples: 13,
            x_scale: SamplingScale::Log,
            ..SamplingOptions::default()
        },
        &context,
    )
    .unwrap();
    let points: Vec<Point> = outputs[0].segments.iter().flatten().copied().collect();
    for decade in -6..=6 {
        let x = 10_f64.powi(decade);
        assert!(
            points
                .iter()
                .any(|p| (p.x / x - 1.0).abs() < 1e-9 && (p.y - decade as f64).abs() < 1e-8),
            "missing decade {decade}"
        );
    }
}
#[test]
fn samples_slope_fields_gradients_and_vector_fields() {
    let context = Context::default();
    let viewport = Viewport {
        x_min: -2.,
        x_max: 2.,
        y_min: -2.,
        y_max: 2.,
    };
    let options = SamplingOptions {
        contour_resolution: 13,
        ..SamplingOptions::default()
    };
    for source in ["slopefield(x+y)", "gradient(x^2+y^2)", "vectorfield(y,-x)"] {
        let graph = classify_source("field", source, &context).unwrap();
        let output = sample_graphs_with_context(&[graph], viewport, options, &context).unwrap();
        assert_eq!(output[0].field_segments.len(), 169, "{source}");
    }
    let graph = classify_source("gradient", "gradient(x^2+y^2)", &context).unwrap();
    let output = sample_graphs_with_context(&[graph], viewport, options, &context).unwrap();
    let center = output[0]
        .field_segments
        .iter()
        .find(|segment| segment.start.x == 0.0 && segment.start.y == 0.0)
        .unwrap();
    assert_eq!(center.magnitude, 0.0);
}

#[test]
fn gradient_draws_space_arrows_on_the_surface_pointing_uphill() {
    let context = Context::default();
    let viewport = Viewport {
        x_min: -2.,
        x_max: 2.,
        y_min: -2.,
        y_max: 2.,
    };
    let graph = classify_source("gradient", "gradient(x^2+y^2)", &context).unwrap();
    let output =
        sample_graphs_with_context(&[graph], viewport, SamplingOptions::default(), &context)
            .unwrap();
    let arrows = &output[0].space_segments;
    assert!(!arrows.is_empty());
    for arrow in arrows {
        let (start, tip) = (arrow[0], arrow[1]);
        // Tails sit on z = x^2 + y^2 and every arrow climbs, away from the origin.
        assert!((start.z - (start.x * start.x + start.y * start.y)).abs() < 1e-9);
        assert!(tip.z > start.z);
        assert!(tip.x.hypot(tip.y) > start.x.hypot(start.y));
    }
}

#[test]
fn zoomed_out_gradient_arrows_start_on_vertices_of_the_surface_mesh() {
    // f oscillates far faster than the mesh can follow at this zoom, so a surface that merely
    // approximates f would leave the arrows floating. Each tail must be a mesh vertex.
    let context = Context::default();
    let viewport = Viewport {
        x_min: -300.,
        x_max: 300.,
        y_min: -300.,
        y_max: 300.,
    };
    let f = "cos(x)+sin(y)+sin(x*y)";
    let graphs = [
        classify_source("surface", &format!("z={f}"), &context).unwrap(),
        classify_source("gradient", &format!("gradient({f})"), &context).unwrap(),
    ];
    let output =
        sample_graphs_with_context(&graphs, viewport, SamplingOptions::default(), &context)
            .unwrap();
    let vertices: Vec<_> = output[0]
        .surface_triangles
        .iter()
        .flat_map(|triangle| triangle.vertices)
        .collect();
    assert!(!vertices.is_empty());
    let arrows = &output[1].space_segments;
    assert!(!arrows.is_empty());
    for arrow in arrows {
        let tail = arrow[0];
        assert!(
            vertices.iter().any(|v| (v.x - tail.x).abs() < 1e-6
                && (v.y - tail.y).abs() < 1e-6
                && (v.z - tail.z).abs() < 1e-9),
            "arrow tail {tail:?} is not on the surface mesh"
        );
    }
}

#[test]
fn angle_bracket_vectors_graph_from_the_origin() {
    let context = Context::default();
    let viewport = Viewport {
        x_min: -5.,
        x_max: 5.,
        y_min: -5.,
        y_max: 5.,
    };
    let options = SamplingOptions::default();
    let graph = classify_source("v", "<3,4>", &context).unwrap();
    let output = sample_graphs_with_context(&[graph], viewport, options, &context).unwrap();
    let path = &output[0].connected_paths[0].points;
    assert_eq!(
        (path[0].x, path[0].y, path[1].x, path[1].y),
        (0.0, 0.0, 3.0, 4.0)
    );
    let graph = classify_source("w", "<1,2,3>", &context).unwrap();
    let output = sample_graphs_with_context(&[graph], viewport, options, &context).unwrap();
    let end = output[0].connected_paths3d[0].points[1];
    assert_eq!((end.x, end.y, end.z), (1.0, 2.0, 3.0));
    // Components may be expressions, and comparison keeps working.
    assert_eq!(
        evaluate("<1+1,2*3>", &context).unwrap(),
        evaluate("vector((0,0),(2,6))", &context).unwrap()
    );
    assert!(evaluate("<1>", &context).is_err());
    assert_eq!(evaluate("1<2", &context).unwrap(), Value::Bool(true));
}

#[test]
fn angle_bracket_fields_in_three_variables_fill_the_cube() {
    let context = Context::default();
    let viewport = Viewport {
        x_min: -3.,
        x_max: 3.,
        y_min: -3.,
        y_max: 3.,
    };
    for source in ["<y,-x,z>", "vectorfield(y,-x,z)"] {
        let graph = classify_source("f", source, &context).unwrap();
        assert!(
            matches!(graph.kind, GraphKind::VectorField3d { .. }),
            "{source}"
        );
        let output =
            sample_graphs_with_context(&[graph], viewport, SamplingOptions::default(), &context)
                .unwrap();
        assert!(output[0].field_segments.is_empty());
        let arrows = &output[0].space_segments;
        // 7^3 grid, minus the centre sample at the origin where this field vanishes.
        assert_eq!(arrows.len(), 342, "{source}");
        let zs: Vec<f64> = arrows.iter().map(|a| a[0].z).collect();
        assert!(zs.iter().any(|z| *z > 1.0) && zs.iter().any(|z| *z < -1.0));
        // Rotation about z plus a z-component: radial component is zero in x/y.
        for arrow in arrows {
            let (tail, tip) = (arrow[0], arrow[1]);
            let radial = tail.x * (tip.x - tail.x) + tail.y * (tip.y - tail.y);
            assert!(radial.abs() < 1e-9, "{radial}");
        }
    }
    // Constants stay a single 3D vector, and unknown names are still reported.
    let graph = classify_source("v", "<1,2,3>", &context).unwrap();
    assert!(!matches!(graph.kind, GraphKind::VectorField3d { .. }));
    let graph = classify_source("u", "<q*x,1,z>", &context).unwrap();
    assert!(
        sample_graphs_with_context(&[graph], viewport, SamplingOptions::default(), &context)
            .is_err()
    );
}

#[test]
fn angle_bracket_fields_plot_in_the_plane_and_in_space() {
    let context = Context::default();
    let viewport = Viewport {
        x_min: -2.,
        x_max: 2.,
        y_min: -2.,
        y_max: 2.,
    };
    let options = SamplingOptions {
        contour_resolution: 9,
        ..SamplingOptions::default()
    };
    let graph = classify_source("f", "<y,-x>", &context).unwrap();
    assert!(matches!(graph.kind, GraphKind::VectorField { .. }));
    let output = sample_graphs_with_context(&[graph], viewport, options, &context).unwrap();
    assert_eq!(output[0].field_segments.len(), 81);
    let arrows = &output[0].space_segments;
    assert!(!arrows.is_empty());
    for arrow in arrows {
        let (tail, tip) = (arrow[0], arrow[1]);
        // On the floor plane, and a rotation field is perpendicular to the radius.
        assert_eq!((tail.z, tip.z), (0.0, 0.0));
        let along = tail.x * (tip.x - tail.x) + tail.y * (tip.y - tail.y);
        assert!(along.abs() < 1e-9, "{along}");
    }
    // Sliders keep working and constants stay a single vector.
    let mut defined = Context::default();
    defined.variables.insert("a".into(), Value::Number(2.0));
    let graph = classify_source("g", "<a*x,1>", &defined).unwrap();
    assert!(matches!(graph.kind, GraphKind::VectorField { .. }));
    let graph = classify_source("v", "<a,1>", &defined).unwrap();
    assert!(!matches!(graph.kind, GraphKind::VectorField { .. }));
    // An unknown name is reported rather than drawn as an empty field.
    let graph = classify_source("u", "<q*x,1>", &context).unwrap();
    assert!(sample_graphs_with_context(&[graph], viewport, options, &context).is_err());
}

#[test]
fn indefinite_integral_scene_samples_solution_family() {
    let context = Context::default();
    let graph = classify_source("family", "antiderivative(x,x)", &context).unwrap();
    assert!(matches!(graph.kind, GraphKind::IntegralFamily { .. }));
    let outputs = sample_graphs(
        &[graph],
        Viewport {
            x_min: -2.0,
            x_max: 2.0,
            y_min: -3.0,
            y_max: 3.0,
        },
        SamplingOptions {
            samples: 9,
            ..SamplingOptions::default()
        },
    )
    .unwrap();
    assert_eq!(outputs[0].segments.len(), 5);
    assert_eq!(outputs[0].field_segments.len(), 180 * 180);
    let center = outputs[0]
        .segments
        .iter()
        .map(|s| s[4].y)
        .collect::<Vec<_>>();
    assert_eq!(center, vec![-2.0, -1.0, 0.0, 1.0, 2.0]);
    let nonlinear = classify_source("family", "indefinite_integral(sin(x),x)", &context).unwrap();
    let outputs = sample_graphs(
        &[nonlinear],
        Viewport {
            x_min: -1.0,
            x_max: 1.0,
            y_min: -3.0,
            y_max: 3.0,
        },
        SamplingOptions {
            samples: 17,
            ..SamplingOptions::default()
        },
    )
    .unwrap();
    assert!((outputs[0].segments[2][12].y - (1.0 - (0.5f64).cos())).abs() < 1e-10);
}

#[test]
fn integral_families_keep_their_reference_when_panning() {
    let context = Context::default();
    let options = SamplingOptions {
        samples: 17,
        contour_resolution: 8,
        ..SamplingOptions::default()
    };
    for (source, expected, tolerance) in [
        ("antiderivative(x,x)", 0.5, 1e-10),
        ("indefinite_integral(sin(x),x)", 1.0 - 1.0f64.cos(), 1e-10),
        ("antiderivative(e^(-x^2),x)", 0.746824132812427, 1e-5),
    ] {
        let graph = classify_source("family", source, &context).unwrap();
        for (lo, hi, index) in [(-1.0, 1.0, 16), (1.0, 3.0, 0)] {
            let viewport = Viewport {
                x_min: lo,
                x_max: hi,
                y_min: -3.0,
                y_max: 3.0,
            };
            let outputs = sample_graphs_with_context(
                std::slice::from_ref(&graph),
                viewport,
                options,
                &context,
            )
            .unwrap();
            let actual = outputs[0].segments[2][index].y;
            assert!(
                (actual - expected).abs() < tolerance,
                "{source}: {actual} at {lo}..{hi}"
            );
        }
    }
}

#[test]
fn integral_family_respects_degree_mode() {
    let context = Context {
        angle_mode: AngleMode::Degrees,
        ..Context::default()
    };
    let graph = classify_source("family", "antiderivative(sin(x),x)", &context).unwrap();
    let viewport = Viewport {
        x_min: 0.0,
        x_max: 90.0,
        y_min: -100.0,
        y_max: 100.0,
    };
    let outputs = sample_graphs_with_context(
        &[graph],
        viewport,
        SamplingOptions {
            samples: 101,
            contour_resolution: 8,
            ..SamplingOptions::default()
        },
        &context,
    )
    .unwrap();
    assert!((outputs[0].segments[2][100].y - 180.0 / std::f64::consts::PI).abs() < 1e-6);
}

#[test]
fn samples_parametric_and_polar() {
    let v = Viewport {
        x_min: -2.0,
        x_max: 2.0,
        y_min: -2.0,
        y_max: 2.0,
    };
    let gs = [
        g(GraphKind::Parametric {
            x_expression: "cos(t)".into(),
            y_expression: "sin(t)".into(),
            parameter: "t".into(),
            start: 0.0,
            end: std::f64::consts::TAU,
        }),
        g(GraphKind::Polar {
            expression: "1".into(),
            parameter: "t".into(),
            start: 0.0,
            end: std::f64::consts::TAU,
        }),
    ];
    let r = sample_graphs(&gs, v, SamplingOptions::default()).unwrap();
    assert_eq!(r[0].segments[0].len(), 1200);
    assert_eq!(r[1].segments[0].len(), 1200);
}
#[test]
fn dense_implicit_curve_keeps_only_resolved_strokes_when_its_budget_runs_out() {
    let v = Viewport {
        x_min: -70.0,
        x_max: 95.0,
        y_min: -45.0,
        y_max: 45.0,
    };
    let r = sample_graphs(
        &[g(GraphKind::Implicit {
            expression: "sin(x)+sin(y)-sin(x*y)".into(),
        })],
        v,
        SamplingOptions {
            contour_resolution: 300,
            ..SamplingOptions::default()
        },
    )
    .unwrap();
    let points: Vec<_> = r[0].contours.iter().flatten().collect();
    // The preview stays partial where the lattice cannot resolve the
    // waves. Forcing strokes out to the edges invented aliased geometry.
    assert_eq!(r[0].quality, SamplingQuality::Partial);
    assert!(points.iter().any(|p| p.y < -1.0));
    assert!(points.iter().any(|p| p.y > 1.0));
    assert!(points.iter().any(|p| p.x < -1.0));
    assert!(points.iter().any(|p| p.x > 1.0));
    let program = FastProgram::compile(
        &compile("sin(x)+sin(y)-sin(x*y)").unwrap(),
        &["x", "y"],
        &[],
        &Context::default(),
    )
    .unwrap();
    for path in &r[0].contours {
        for edge in path.windows(2) {
            let (_, phase) = program
                .contour_bound(&[
                    (edge[0].x.min(edge[1].x), edge[0].x.max(edge[1].x)),
                    (edge[0].y.min(edge[1].y), edge[0].y.max(edge[1].y)),
                ])
                .unwrap();
            assert!(phase <= MAX_CONTOUR_PHASE + 1e-10);
        }
    }
}
#[test]
fn dense_trig_implicit_uses_general_shader_when_requested() {
    let v = Viewport {
        x_min: -70.0,
        x_max: 95.0,
        y_min: -45.0,
        y_max: 45.0,
    };
    let r = sample_graphs(
        &[g(GraphKind::Implicit {
            expression: "sin(x)+sin(y)-sin(x*y)".into(),
        })],
        v,
        SamplingOptions {
            contour_resolution: 32,
            prefer_implicit_shader: true,
            ..SamplingOptions::default()
        },
    )
    .unwrap();
    assert_eq!(r[0].quality, SamplingQuality::Partial);
    assert!(matches!(
        r[0].implicit_shader,
        Some(ImplicitShader::Expression { .. })
    ));
}
#[test]
fn list_comprehension_of_points_graphs_as_points() {
    let ctx = Context::default();
    for source in [
        "(a,b) for a=[1...5], b=[1...5]",
        "[(a,b) for a=[1...5],b=[1...5]]",
    ] {
        let graph = classify_source("grid", source, &ctx).unwrap();
        let GraphKind::Points { points } = graph.kind else {
            panic!("{source}: expected points")
        };
        assert_eq!(points.len(), 25, "{source}");
    }
}
#[test]
fn bare_coordinate_triple_is_a_space_curve() {
    let ctx = Context::default();
    let curve = classify_source("c", "(cos(t),sin(t),t/4)", &ctx).unwrap();
    assert!(
        matches!(curve.kind, GraphKind::ParametricCurve3d { ref parameter, start, end, .. } if parameter == "t" && start == 0.0 && end == 1.0)
    );
    let implicit_product = classify_source("c", "(cos(6t),sin(6t),4t-2)", &ctx).unwrap();
    assert!(matches!(
        implicit_product.kind,
        GraphKind::ParametricCurve3d { .. }
    ));
    let point = classify_source("p", "(1,1,1)", &ctx).unwrap();
    assert!(matches!(point.kind, GraphKind::Points3d { .. }));
}
#[test]
fn implicit_circle_has_contour() {
    let r = sample_graphs(
        &[g(GraphKind::Implicit {
            expression: "x^2+y^2-1".into(),
        })],
        Viewport {
            x_min: -2.0,
            x_max: 2.0,
            y_min: -2.0,
            y_max: 2.0,
        },
        SamplingOptions {
            contour_resolution: 40,
            ..SamplingOptions::default()
        },
    )
    .unwrap();
    assert_eq!(r[0].contours.len(), 1);
    let ring = &r[0].contours[0];
    assert!(ring.len() > 50);
    assert!(ring.iter().all(|p| (p.x.hypot(p.y) - 1.0).abs() < 2e-3));
    let (first, last) = (ring[0], ring[ring.len() - 1]);
    assert!((first.x - last.x).hypot(first.y - last.y) < 1e-9);
}

#[test]
fn polar_equations_that_are_not_r_of_theta() {
    let context = Context::default();
    let viewport = Viewport {
        x_min: -3.0,
        x_max: 3.0,
        y_min: -3.0,
        y_max: 3.0,
    };
    let sample = |source: &str| {
        let graph = classify_source("p", source, &context).unwrap();
        assert!(
            matches!(graph.kind, GraphKind::PolarImplicit { .. }),
            "{source}"
        );
        sample_graphs_with_context(&[graph], viewport, SamplingOptions::default(), &context)
            .unwrap()
            .remove(0)
            .contours
    };
    let ray = sample("theta=1");
    assert!(!ray.is_empty());
    for point in ray.iter().flatten() {
        assert!((point.y.atan2(point.x) - 1.0).abs() < 1e-4, "{point:?}");
    }
    let lemniscate = sample("r^2=4cos(2theta)");
    let points: Vec<_> = lemniscate.iter().flatten().collect();
    assert!(
        points
            .iter()
            .any(|p| (p.x - 2.0).abs() < 0.05 && p.y.abs() < 0.05)
    );
    assert!(
        points
            .iter()
            .all(|p| (p.x.hypot(p.y).powi(2) - 4.0 * (2.0 * p.y.atan2(p.x)).cos()).abs() < 0.05)
    );
}

#[test]
fn interval_bounds_find_loops_between_samples() {
    let viewport = Viewport {
        x_min: -10.0,
        x_max: 10.0,
        y_min: -10.0,
        y_max: 10.0,
    };
    for expression in [
        "(x-3.31)^2+(y-1.73)^2-0.0004",
        "((x+2.17)^2+(y-4.41)^2-0.0009)((x-6.03)^2+(y+5.29)^2-0.0016)",
    ] {
        let found = sample_graphs(
            &[g(GraphKind::Implicit {
                expression: expression.into(),
            })],
            viewport,
            SamplingOptions::default(),
        )
        .unwrap();
        let loops = found[0].contours.len();
        assert!(
            loops >= expression.matches("0.00").count(),
            "{expression}: {loops} loops"
        );
    }
    let empty = sample_graphs(
        &[g(GraphKind::Implicit {
            expression: "x^2+y^2+1".into(),
        })],
        viewport,
        SamplingOptions::default(),
    )
    .unwrap();
    assert!(empty[0].contours.is_empty());
}

#[test]
fn adaptive_contour_finds_small_loops_and_skips_poles() {
    let viewport = Viewport {
        x_min: -10.0,
        x_max: 10.0,
        y_min: -10.0,
        y_max: 10.0,
    };
    let small = sample_graphs(
        &[g(GraphKind::Implicit {
            expression: "(x-3.3)^2+(y-1.7)^2-0.0025".into(),
        })],
        viewport,
        SamplingOptions::default(),
    )
    .unwrap();
    assert!(!small[0].contours.is_empty());
    let tangent = sample_graphs(
        &[g(GraphKind::Implicit {
            expression: "tan(x)-y".into(),
        })],
        viewport,
        SamplingOptions::default(),
    )
    .unwrap();
    let pole = std::f64::consts::FRAC_PI_2;
    for line in &tangent[0].contours {
        for pair in line.windows(2) {
            let crosses = (pair[0].x - pole) * (pair[1].x - pole) < 0.0;
            assert!(!crosses || (pair[0].y - pair[1].y).abs() < 1.0);
        }
    }
}
#[test]
fn inequality_produces_mesh() {
    let r = sample_graphs(
        &[g(GraphKind::Inequality {
            expression: "x^2+y^2-1".into(),
            relation: InequalityRelation::LessOrEqual,
        })],
        Viewport {
            x_min: -2.0,
            x_max: 2.0,
            y_min: -2.0,
            y_max: 2.0,
        },
        SamplingOptions {
            contour_resolution: 20,
            ..SamplingOptions::default()
        },
    )
    .unwrap();
    assert!(!r[0].inequality_mesh.is_empty());
    assert!(!r[0].contours.is_empty());
}

#[test]
fn tan_poles_split_curve_and_shared_variables_work() {
    let viewport = Viewport {
        x_min: -2.0,
        x_max: 2.0,
        y_min: -5.0,
        y_max: 5.0,
    };
    let tan = g(GraphKind::Function {
        expression: "tan(x)".into(),
    });
    let sampled = sample_graphs(&[tan], viewport, SamplingOptions::default()).unwrap();
    assert!(sampled[0].segments.len() >= 3);

    let mut context = crate::expression::Context::default();
    context
        .variables
        .insert("a".into(), crate::expression::Value::Number(3.0));
    let linear = g(GraphKind::Function {
        expression: "a*x".into(),
    });
    let sampled =
        sample_graphs_with_context(&[linear], viewport, SamplingOptions::default(), &context)
            .unwrap();
    assert_eq!(sampled[0].segments[0].len(), 2);
    for point in &sampled[0].segments[0] {
        assert_eq!(point.y, 3.0 * point.x);
    }
}

#[test]
fn suffix_restrictions_clip_graphs_and_compose() {
    let viewport = Viewport {
        x_min: -2.0,
        x_max: 2.0,
        y_min: -1.0,
        y_max: 5.0,
    };
    let restricted = g(GraphKind::Function {
        expression: "x^2 {x>0}{y<2}".into(),
    });
    let sampled = sample_graphs(&[restricted], viewport, SamplingOptions::default()).unwrap();
    let points = &sampled[0].segments[0];
    assert!(points.iter().all(|p| p.x > 0.0 && p.y < 2.0));

    let or_group = g(GraphKind::Function {
        expression: "x {x< -1, x>1}".into(),
    });
    let sampled = sample_graphs(&[or_group], viewport, SamplingOptions::default()).unwrap();
    assert_eq!(sampled[0].segments.len(), 2);
}

#[test]
fn rejects_excessive_total_work_and_nan_points() {
    let viewport = Viewport {
        x_min: -2.0,
        x_max: 2.0,
        y_min: -2.0,
        y_max: 2.0,
    };
    let lines = (0..MAX_EXPRESSIONS)
        .map(|n| GraphExpression {
            id: n.to_string(),
            kind: GraphKind::Function {
                expression: "x".into(),
            },
            visible: true,
        })
        .collect::<Vec<_>>();
    assert!(
        sample_graphs(
            &lines,
            viewport,
            SamplingOptions {
                samples: 10_000,
                ..SamplingOptions::default()
            }
        )
        .is_err()
    );
    let bad = g(GraphKind::Points {
        points: vec![Point {
            x: f64::NAN,
            y: 0.0,
        }],
    });
    assert!(sample_graphs(&[bad], viewport, SamplingOptions::default()).is_err());
}

#[test]
fn connected_points_polygons_and_inequality_style_are_serializable_geometry() {
    let viewport = Viewport {
        x_min: -5.,
        x_max: 5.,
        y_min: -5.,
        y_max: 5.,
    };
    let connected = g(GraphKind::ConnectedPoints {
        points: vec![
            Point { x: 0., y: 0. },
            Point { x: 1., y: 0. },
            Point { x: 1., y: 1. },
        ],
        style: LineStyle::Dotted,
        show_points: true,
        closed: true,
    });
    let polygon = g(GraphKind::Polygon {
        vertices: vec![
            Point { x: 0., y: 0. },
            Point { x: 2., y: 0. },
            Point { x: 2., y: 2. },
            Point { x: 1., y: 1. },
            Point { x: 0., y: 2. },
        ],
    });
    let strict = g(GraphKind::Inequality {
        expression: "y-x".into(),
        relation: InequalityRelation::Less,
    });
    let result = sample_graphs(
        &[connected, polygon, strict],
        viewport,
        SamplingOptions {
            contour_resolution: 16,
            ..SamplingOptions::default()
        },
    )
    .unwrap();
    assert_eq!(result[0].connected_paths[0].style, LineStyle::Dotted);
    assert_eq!(result[1].polygon_mesh.len(), 3);
    assert_eq!(result[2].boundary_style, Some(BoundaryStyle::Dashed));
}

#[test]
fn dynamic_parametric_bounds_and_3d_colored_meshes_sample() {
    let viewport = Viewport {
        x_min: -2.,
        x_max: 2.,
        y_min: -2.,
        y_max: 2.,
    };
    let mut context = Context::default();
    context.variables.insert("lo".into(), Value::Number(0.0));
    context.variables.insert("hi".into(), Value::Number(2.0));
    let dynamic = g(GraphKind::ParametricDynamic {
        x_expression: "t".into(),
        y_expression: "t^2".into(),
        parameter: "t".into(),
        start_expression: "lo".into(),
        end_expression: "hi".into(),
    });
    let surface = g(GraphKind::ParametricSurface3d {
        x_expression: "u".into(),
        y_expression: "v".into(),
        z_expression: "u+v".into(),
        u_parameter: "u".into(),
        v_parameter: "v".into(),
        u_start: 0.,
        u_end: 1.,
        v_start: 0.,
        v_end: 1.,
        color_expression: Some("hsv(240*z,1,1)".into()),
    });
    let result = sample_graphs_with_context(
        &[dynamic, surface],
        viewport,
        SamplingOptions {
            samples: 9,
            contour_resolution: 8,
            ..SamplingOptions::default()
        },
        &context,
    )
    .unwrap();
    assert_eq!(result[0].segments[0].first().unwrap().x, 0.0);
    assert!(!result[1].surface_triangles.is_empty());
    assert!(
        result[1]
            .surface_triangles
            .iter()
            .any(|triangle| triangle.colors.is_some())
    );
}

#[test]
fn classifies_and_meshes_colored_implicit_sphere() {
    let context = Context::default();
    let mut graph = classify_source("sphere", "x^2+y^2+z^2=1", &context).unwrap();
    // The viewport below is the ±1.5 view cube, so z spans ±1.5 as well.
    let GraphKind::ImplicitSurface3d {
        color_expression, ..
    } = &mut graph.kind
    else {
        panic!("expected implicit 3D surface");
    };
    *color_expression = Some("hsv(120*z,1,1)".into());
    let result = sample_graphs_with_context(
        &[graph],
        Viewport {
            x_min: -1.5,
            x_max: 1.5,
            y_min: -1.5,
            y_max: 1.5,
        },
        SamplingOptions {
            implicit_surface_resolution: 16,
            ..SamplingOptions::default()
        },
        &context,
    )
    .unwrap();
    assert!(result[0].surface_triangles.len() > 100);
    assert!(
        result[0]
            .surface_triangles
            .iter()
            .all(|triangle| triangle.colors.is_some())
    );
    assert!(result[0].surface_triangles.iter().all(|triangle| {
        triangle
            .vertices
            .iter()
            .all(|p| (p.x * p.x + p.y * p.y + p.z * p.z - 1.0).abs() < 0.1)
    }));
}

#[test]
fn implicit_cone_vertices_lie_on_the_surface_with_gradient_normals() {
    let context = Context::default();
    let graph = classify_source("cone", "x^2+y^2=z^2", &context).unwrap();
    let result = sample_graphs_with_context(
        &[graph],
        Viewport {
            x_min: -10.0,
            x_max: 10.0,
            y_min: -10.0,
            y_max: 10.0,
        },
        SamplingOptions {
            implicit_surface_resolution: 32,
            ..SamplingOptions::default()
        },
        &context,
    )
    .unwrap();
    let triangles = &result[0].surface_triangles;
    assert!(triangles.len() > 500);
    let mut with_normals = 0;
    for triangle in triangles {
        for p in triangle.vertices {
            // Interpolating linearly leaves errors of order 0.1 here; refined vertices sit on the cone.
            assert!((p.x * p.x + p.y * p.y - p.z * p.z).abs() < 1e-6, "{p:?}");
        }
        if let Some(normals) = triangle.normals {
            with_normals += 1;
            for (p, n) in triangle.vertices.iter().zip(normals) {
                assert!((n.norm() - 1.0).abs() < 1e-9);
                // grad(x^2+y^2-z^2) = (2x, 2y, -2z)
                let g = Vec3 {
                    x: p.x,
                    y: p.y,
                    z: -p.z,
                };
                assert!(n.dot(g) / g.norm() > 0.999 || n.dot(g) / g.norm() < -0.999);
            }
        }
    }
    assert!(with_normals * 10 > triangles.len() * 9);
}

#[test]
fn classifies_common_graph_row_syntax() {
    let context = Context::default();
    assert!(matches!(
        classify_source("a", "y=x^2", &context).unwrap().kind,
        GraphKind::Function { .. }
    ));
    assert!(matches!(
        classify_source("b", "x^2+y^2=1", &context).unwrap().kind,
        GraphKind::Implicit { .. }
    ));
    assert!(matches!(
        classify_source("c", "y<=2*x", &context).unwrap().kind,
        GraphKind::Inequality {
            relation: InequalityRelation::LessOrEqual,
            ..
        }
    ));
    assert!(matches!(
        classify_source("polar-region", "r<1+cos(theta)", &context)
            .unwrap()
            .kind,
        GraphKind::PolarInequality {
            relation: InequalityRelation::Less,
            ..
        }
    ));
    assert!(matches!(
        classify_source("d", "r=1+sin(theta)", &context)
            .unwrap()
            .kind,
        GraphKind::Polar { .. }
    ));
    assert!(matches!(
        classify_source("e", "(cos(t),sin(t))", &context)
            .unwrap()
            .kind,
        GraphKind::Parametric { .. }
    ));
    assert!(matches!(
        classify_source("f", "(2,3)", &context).unwrap().kind,
        GraphKind::Points { .. }
    ));
    let degrees = Context {
        angle_mode: AngleMode::Degrees,
        ..Context::default()
    };
    let polar = classify_source("g", "r=1", &degrees).unwrap();
    assert!(matches!(polar.kind,GraphKind::Polar{end,..} if (end-2160.0).abs()<1e-9));
    let period = classify_source("period", "r=sin(theta)", &context).unwrap();
    assert!(
        matches!(period.kind,GraphKind::Polar{end,..} if (end-std::f64::consts::PI).abs()<1e-8),
        "unexpected period graph {:?}",
        period.kind
    );
    let high_frequency = classify_source("high", "r=cos(4theta)", &context).unwrap();
    assert!(
        matches!(high_frequency.kind,GraphKind::Polar{end,..} if (end-std::f64::consts::TAU).abs()<1e-8)
    );
    let odd_rose = classify_source("odd-rose", "r=sin(3theta)", &context).unwrap();
    assert!(
        matches!(odd_rose.kind,GraphKind::Polar{end,..} if (end-std::f64::consts::PI).abs()<1e-8)
    );
    let even_rose = classify_source("even-rose", "r=sin(2theta)", &context).unwrap();
    assert!(
        matches!(even_rose.kind,GraphKind::Polar{end,..} if (end-std::f64::consts::TAU).abs()<1e-8)
    );
}

#[test]
fn complex_functions_and_3d_point_lists_keep_their_geometry() {
    let viewport = Viewport {
        x_min: -2.0,
        x_max: 2.0,
        y_min: -2.0,
        y_max: 2.0,
    };
    let complex = Context {
        complex_mode: true,
        ..Context::default()
    };
    let complex_graph = classify_source("complex", "i*x", &complex).unwrap();
    let sampled = sample_graphs_with_context(
        &[complex_graph],
        viewport,
        SamplingOptions {
            samples: 16,
            ..SamplingOptions::default()
        },
        &complex,
    )
    .unwrap();
    assert!(!sampled[0].segments.is_empty());
    assert!(
        sampled[0]
            .segments
            .iter()
            .flatten()
            .all(|p| { (p.x * p.x + p.y * p.y).is_finite() })
    );

    let mut context = Context::default();
    context.variables.insert(
        "path3".into(),
        Value::List(vec![
            Value::Point3(0.0, 0.0, 0.0),
            Value::Point3(1.0, 0.0, 0.0),
            Value::Undefined,
            Value::Point3(1.0, 1.0, 0.0),
            Value::Point3(2.0, 1.0, 1.0),
        ]),
    );
    let graph = classify_source("path3", "path3", &context).unwrap();
    assert!(matches!(graph.kind, GraphKind::ConnectedPoints3d { .. }));
    let sampled =
        sample_graphs_with_context(&[graph], viewport, SamplingOptions::default(), &context)
            .unwrap();
    assert_eq!(sampled[0].points3d.len(), 4);
    assert_eq!(sampled[0].connected_paths3d.len(), 2);
    assert_eq!(sampled[0].connected_paths3d[0].points.len(), 2);
    assert_eq!(sampled[0].connected_paths3d[1].points.len(), 2);
}

#[test]
fn inequality_fill_clips_cells_to_the_boundary() {
    let context = Context::default();
    let graph = classify_source("half-plane", "y<=x", &context).unwrap();
    let result = sample_graphs_with_context(
        &[graph],
        Viewport {
            x_min: -1.0,
            x_max: 1.0,
            y_min: -1.0,
            y_max: 1.0,
        },
        SamplingOptions {
            contour_resolution: 16,
            ..SamplingOptions::default()
        },
        &context,
    )
    .unwrap();
    let mesh = &result[0].inequality_mesh;
    assert!(!mesh.is_empty());
    assert!(
        mesh.iter()
            .flatten()
            .all(|point| point.y <= point.x + 1e-12)
    );
    assert!(
        mesh.iter()
            .flatten()
            .any(|point| (point.y - point.x).abs() < 1e-10)
    );
    let always_false = classify_source("empty", "y<y", &context).unwrap();
    let empty = sample_graphs_with_context(
        &[always_false],
        Viewport {
            x_min: -1.0,
            x_max: 1.0,
            y_min: -1.0,
            y_max: 1.0,
        },
        SamplingOptions {
            contour_resolution: 8,
            ..SamplingOptions::default()
        },
        &context,
    )
    .unwrap();
    assert!(empty[0].inequality_mesh.is_empty());
}

#[test]
fn polar_inequality_maps_positive_radius_region_to_cartesian_mesh() {
    let context = Context::default();
    let graph = classify_source("polar-region", "r<=1", &context).unwrap();
    let viewport = Viewport {
        x_min: -2.0,
        x_max: 2.0,
        y_min: -2.0,
        y_max: 2.0,
    };
    let sampled = sample_graphs_with_context(
        &[graph],
        viewport,
        SamplingOptions {
            contour_resolution: 24,
            ..SamplingOptions::default()
        },
        &context,
    )
    .unwrap();
    let result = &sampled[0];
    assert!(!result.inequality_mesh.is_empty());
    assert!(result.contours.len() > 8);
    assert_eq!(result.boundary_style, Some(BoundaryStyle::Solid));

    let covers = |x: f64, y: f64| {
        result.inequality_mesh.iter().any(|[a, b, c]| {
            let area = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
            if area.abs() < 1e-12 {
                return false;
            }
            let side = |p: &Point, q: &Point| (q.x - p.x) * (y - p.y) - (q.y - p.y) * (x - p.x);
            let (d1, d2, d3) = (side(a, b), side(b, c), side(c, a));
            !((d1 < 0.0 || d2 < 0.0 || d3 < 0.0) && (d1 > 0.0 || d2 > 0.0 || d3 > 0.0))
        })
    };
    assert!(covers(0.05, 0.07) && covers(-0.6, 0.4));
    assert!(!covers(1.6, 0.1) && !covers(-1.2, -1.2));
}

#[test]
fn undefined_point_list_slots_break_connected_paths() {
    let viewport = Viewport {
        x_min: -5.0,
        x_max: 5.0,
        y_min: -5.0,
        y_max: 5.0,
    };
    let graph = g(GraphKind::ConnectedPointList {
        points: vec![
            Some(Point { x: 0.0, y: 0.0 }),
            Some(Point { x: 1.0, y: 1.0 }),
            None,
            Some(Point { x: 2.0, y: 2.0 }),
            Some(Point { x: 3.0, y: 3.0 }),
        ],
        style: LineStyle::Solid,
        show_points: true,
        closed: true,
        join_on_request: false,
    });
    let output = sample_graphs(&[graph], viewport, SamplingOptions::default()).unwrap();
    assert_eq!(output[0].connected_paths.len(), 2);
    assert!(
        output[0]
            .connected_paths
            .iter()
            .all(|path| path.points.len() == 2 && !path.closed)
    );
    assert_eq!(output[0].points.len(), 4);
}

#[test]
fn unknown_symbols_error_but_domain_holes_are_sampled() {
    let viewport = Viewport {
        x_min: -2.0,
        x_max: 2.0,
        y_min: -2.0,
        y_max: 2.0,
    };
    let missing = GraphExpression {
        id: "missing".into(),
        kind: GraphKind::Function {
            expression: "missing*x".into(),
        },
        visible: true,
    };
    assert!(
        sample_graphs(&[missing], viewport, SamplingOptions::default())
            .unwrap_err()
            .contains("unknown variable 'missing'")
    );

    let domain = GraphExpression {
        id: "domain".into(),
        kind: GraphKind::Function {
            expression: "sqrt(x)".into(),
        },
        visible: true,
    };
    let result = sample_graphs(
        &[domain],
        viewport,
        SamplingOptions {
            samples: 64,
            ..SamplingOptions::default()
        },
    )
    .unwrap();
    assert!(!result[0].segments.is_empty());
    assert!(
        result[0]
            .segments
            .iter()
            .flatten()
            .all(|point| point.x >= 0.0 && point.y.is_finite())
    );

    let imaginary = GraphExpression {
        id: "imaginary".into(),
        kind: GraphKind::Function {
            expression: "i*x".into(),
        },
        visible: true,
    };
    assert!(
        sample_graphs(
            std::slice::from_ref(&imaginary),
            viewport,
            SamplingOptions::default()
        )
        .unwrap_err()
        .contains("unknown variable 'i'")
    );
    let complex = Context {
        complex_mode: true,
        ..Context::default()
    };
    let argument = GraphExpression {
        id: "argument".into(),
        kind: GraphKind::Function {
            expression: "arg(i*x)".into(),
        },
        visible: true,
    };
    assert!(
        sample_graphs_with_context(
            &[argument],
            viewport,
            SamplingOptions {
                samples: 16,
                ..SamplingOptions::default()
            },
            &complex,
        )
        .unwrap()
        .iter()
        .all(|graph| !graph.segments.is_empty())
    );

    let mut context = Context::default();
    context.functions.insert(
        "f".into(),
        crate::expression::FunctionDef {
            parameters: vec!["t".into()],
            body: "t + missing".into(),
        },
    );
    let captured = GraphExpression {
        id: "captured".into(),
        kind: GraphKind::Function {
            expression: "f(x)".into(),
        },
        visible: true,
    };
    assert!(
        sample_graphs_with_context(&[captured], viewport, SamplingOptions::default(), &context,)
            .unwrap_err()
            .contains("unknown variable 'missing'")
    );

    context.functions.insert(
        "f".into(),
        crate::expression::FunctionDef {
            parameters: vec!["t".into()],
            body: "gamma(t)".into(),
        },
    );
    let builtin_function = GraphExpression {
        id: "builtin_function".into(),
        kind: GraphKind::Function {
            expression: "f(x+3)".into(),
        },
        visible: true,
    };
    assert!(
        sample_graphs_with_context(
            &[builtin_function],
            viewport,
            SamplingOptions {
                samples: 16,
                ..SamplingOptions::default()
            },
            &context,
        )
        .unwrap()
        .iter()
        .all(|graph| !graph.segments.is_empty())
    );
}

#[test]
fn classifies_and_samples_chained_and_boolean_regions() {
    let context = Context::default();
    let viewport = Viewport {
        x_min: -2.,
        x_max: 2.,
        y_min: -2.,
        y_max: 2.,
    };
    let band = classify_source("band", "0<y<=1", &context).unwrap();
    assert!(matches!(
        band.kind,
        GraphKind::Region {
            boundary_style: BoundaryStyle::Mixed,
            ..
        }
    ));
    let quadrant = classify_source("q", "x>=0 and y>0", &context).unwrap();
    assert!(matches!(
        quadrant.kind,
        GraphKind::Region {
            boundary_style: BoundaryStyle::Mixed,
            ..
        }
    ));
    let output = sample_graphs(
        &[band, quadrant],
        viewport,
        SamplingOptions {
            contour_resolution: 24,
            ..SamplingOptions::default()
        },
    )
    .unwrap();
    assert!(!output[0].inequality_mesh.is_empty() && !output[0].contours.is_empty());
    assert!(
        output[0]
            .styled_contours
            .iter()
            .any(|path| path.style == BoundaryStyle::Dashed)
    );
    assert!(
        output[0]
            .styled_contours
            .iter()
            .any(|path| path.style == BoundaryStyle::Solid)
    );
    assert!(!output[1].inequality_mesh.is_empty());
    assert!(
        output[1]
            .styled_contours
            .iter()
            .any(|path| path.style == BoundaryStyle::Dashed)
    );
    assert!(
        output[1]
            .styled_contours
            .iter()
            .any(|path| path.style == BoundaryStyle::Solid)
    );

    let restricted =
        classify_source("restricted", "x>0 and y>0{x<0.5,y>1}{x<1}", &context).unwrap();
    let restricted_output = sample_graphs(
        &[restricted],
        viewport,
        SamplingOptions {
            contour_resolution: 24,
            ..SamplingOptions::default()
        },
    )
    .unwrap();
    assert!(!restricted_output[0].inequality_mesh.is_empty());
    assert!(
        restricted_output[0]
            .inequality_mesh
            .iter()
            .all(|triangle| { triangle.iter().all(|point| point.x <= 1.0 + 1e-9) })
    );
}

#[test]
fn height_surface_refines_oscillation_without_cracks() {
    let context = Context::default();
    let vp = Viewport {
        x_min: -6.0,
        x_max: 6.0,
        y_min: -6.0,
        y_max: 6.0,
    };
    let result = sample_graphs_with_context(
        &[g(GraphKind::HeightSurface3d {
            expression: "sin(x*y)".into(),
        })],
        vp,
        SamplingOptions::default(),
        &context,
    )
    .unwrap();
    let triangles = &result[0].surface_triangles;
    let uniform = 2 * HEIGHT_FIELD_GRID * HEIGHT_FIELD_GRID;
    assert!(
        triangles.len() > uniform,
        "expected refinement beyond the base grid"
    );
    let key = |p: Vec3| ((p.x * 1e6).round() as i64, (p.y * 1e6).round() as i64);
    let mut edges: std::collections::HashMap<_, usize> = Default::default();
    for t in triangles {
        assert!(
            t.vertices
                .iter()
                .all(|p| (p.z - (p.x * p.y).sin()).abs() < 1e-9)
        );
        for k in 0..3 {
            let (a, b) = (key(t.vertices[k]), key(t.vertices[(k + 1) % 3]));
            *edges
                .entry(if a < b { (a, b) } else { (b, a) })
                .or_default() += 1;
        }
    }
    let border = |p: (i64, i64)| p.0.abs() == 6_000_000 || p.1.abs() == 6_000_000;
    for ((a, b), count) in edges {
        if count == 1 {
            assert!(
                border(a) && border(b) && (a.0 == b.0 || a.1 == b.1),
                "crack at {a:?}-{b:?}"
            );
        }
    }
}

#[test]
fn poles_resolved_below_a_pixel_are_complete() {
    // A pole is resolved once the recursion has narrowed it far below a pixel;
    // more refinement cannot change the picture, so it must not report partial.
    for (expression, viewport) in [
        ("tan(x)", (-15.0, 15.0, -12.0, 12.0)),
        ("tan(x)", (-0.7, 0.7, -0.5, 0.5)),
        ("1/(x-0.3)", (-1.0, 1.0, -1.0, 1.0)),
        ("sec(3x)", (-4.0, 4.0, -3.0, 3.0)),
    ] {
        let (x_min, x_max, y_min, y_max) = viewport;
        let sampled = sample_graphs(
            &[g(GraphKind::Function {
                expression: expression.into(),
            })],
            Viewport {
                x_min,
                x_max,
                y_min,
                y_max,
            },
            SamplingOptions {
                samples: 2400,
                ..SamplingOptions::default()
            },
        )
        .unwrap();
        assert_eq!(
            sampled[0].quality,
            SamplingQuality::Complete,
            "{expression} on {viewport:?}"
        );
    }
}

#[test]
fn three_d_coordinates_classify_as_surfaces_and_two_d_keeps_its_meaning() {
    let three_d = Context {
        three_d: true,
        ..Context::default()
    };
    let flat = Context::default();
    let kind =
        |source: &str, context: &Context| classify_source("g", source, context).unwrap().kind;
    assert!(matches!(
        kind("rho=1+sin(phi)/4", &three_d),
        GraphKind::ParametricSurface3d { .. }
    ));
    assert!(matches!(
        kind("r=1+z/4", &three_d),
        GraphKind::ImplicitSurface3d { .. }
    ));
    assert!(matches!(
        kind("r=2", &three_d),
        GraphKind::ImplicitSurface3d { .. }
    ));
    assert!(matches!(
        kind("z=r^2", &three_d),
        GraphKind::HeightSurface3d { .. }
    ));
    assert!(matches!(
        kind("z=sin(2theta)", &three_d),
        GraphKind::HeightSurface3d { .. }
    ));
    // In 2D, r=… is still a polar curve.
    assert!(matches!(kind("r=2", &flat), GraphKind::Polar { .. }));
    // A free u and v make a surface over the unit square; one parameter is still a curve.
    assert!(matches!(
        kind("(u,v,u*v)", &flat),
        GraphKind::ParametricSurface3d {
            u_start: 0.0,
            u_end: 1.0,
            v_start: 0.0,
            v_end: 1.0,
            ..
        }
    ));
    assert!(matches!(
        kind("(cos(t),sin(t),t)", &flat),
        GraphKind::ParametricCurve3d { .. }
    ));
    assert!(matches!(
        kind("y=sin(x)+z", &flat),
        GraphKind::ImplicitSurface3d { .. }
    ));
    assert!(matches!(
        kind("y=sin(x)", &flat),
        GraphKind::Function { .. }
    ));
    assert!(matches!(
        kind("z<x^2+y^2", &flat),
        GraphKind::Inequality3d { .. }
    ));
    assert!(matches!(kind("y<x^2", &flat), GraphKind::Inequality { .. }));
}

/// Desmos 3D extends a curve to a surface when its equation mentions z, and `+0z` is the documented way to
/// write that.
#[test]
fn a_zero_z_term_extends_a_curve_to_a_surface() {
    let three_d = Context {
        three_d: true,
        ..Context::default()
    };
    let kind = |source: &str| classify_source("g", source, &three_d).unwrap().kind;
    for source in ["y=x^2-2+0z", "x^2+y^2=1+0z", "x^2+y^2+0z=1", "y=x+2.5z"] {
        assert!(
            matches!(kind(source), GraphKind::ImplicitSurface3d { .. }),
            "{source}"
        );
    }
    assert!(matches!(kind("y=x^2-2"), GraphKind::Function { .. }));
}

#[test]
fn a_three_d_inequality_is_a_solid_clipped_to_the_view_cube() {
    let viewport = Viewport {
        x_min: -2.0,
        x_max: 2.0,
        y_min: -2.0,
        y_max: 2.0,
    };
    let graph = g(GraphKind::Inequality3d {
        expression: "(x^2+y^2+z^2)-(1)".into(),
        relation: InequalityRelation::Less,
    });
    let out = sample_graphs_with_context(
        &[graph],
        viewport,
        SamplingOptions::default(),
        &Context::default(),
    )
    .unwrap()
    .remove(0);
    // The unit ball lies inside the cube: only its boundary sphere is drawn, no cube faces.
    assert!(!out.surface_triangles.is_empty());
    for vertex in out.surface_triangles.iter().flat_map(|t| t.vertices) {
        let radius = (vertex.x.powi(2) + vertex.y.powi(2) + vertex.z.powi(2)).sqrt();
        assert!((radius - 1.0).abs() < 1e-6, "{vertex:?}");
    }
    // Everything below a plane touches the cube: its floor and side faces are drawn too.
    let graph = g(GraphKind::Inequality3d {
        expression: "(z)-(0)".into(),
        relation: InequalityRelation::Less,
    });
    let out = sample_graphs_with_context(
        &[graph],
        viewport,
        SamplingOptions::default(),
        &Context::default(),
    )
    .unwrap()
    .remove(0);
    let floor = out
        .surface_triangles
        .iter()
        .filter(|t| t.vertices.iter().all(|v| (v.z + 2.0).abs() < 1e-3))
        .count();
    assert!(floor > 0, "the bottom face is inside the region");
    assert!(
        out.surface_triangles
            .iter()
            .flat_map(|t| t.vertices)
            .all(|v| v.z <= 1e-9),
        "nothing above the plane"
    );
}

#[test]
fn region_predicates_take_the_fast_path_with_the_interpreters_answers() {
    let mut context = Context::default();
    context.variables.insert("a".into(), Value::Number(0.5));
    context.variables.insert(
        "L".into(),
        Value::List(vec![Value::Number(1.0), Value::Number(2.0), Value::Number(3.0)]),
    );
    let points: Vec<f64> = (-12..=12).map(|i| f64::from(i) * 0.25).collect();
    for (source, lowers) in [
        ("x^2+y^2<4 and y>sin(x)", true),
        ("0<y<=1 {x>0}", true),
        ("x>0 or y>0", true),
        ("sqrt(y)>1 or x>0", true),
        ("x>0 or sqrt(y)>1", true),
        ("{x>0:y>1,y<-1}", false),
        ("ln(x)<y and y<a {x^2<3}{y>-1,x<0}", true),
        ("x=y", true),
        ("is_defined(sqrt(x)) and y>0", true),
        ("y<total(L)*sin(x) and x>mean(L)-4", true),
        ("1/x>y and x<2", true),
        ("-1<x<=y<2", true),
    ] {
        let compiled = compile_restricted(source).unwrap();
        assert_eq!(
            compiled.region_for(&[("x", 0.0), ("y", 0.0)], &context).is_some(),
            lowers,
            "{source}"
        );
        let mut fast_context = context.clone();
        let mut slow_context = context.clone();
        for &x in &points {
            for &y in &points {
                let vars = [("x", x), ("y", y)];
                assert_eq!(
                    eval_boolean_restricted(&compiled, &vars, &mut fast_context),
                    super::restrictions::interpret_boolean_restricted(
                        &compiled,
                        &vars,
                        &mut slow_context
                    ),
                    "{source} at ({x}, {y})"
                );
            }
        }
    }
    // A predicate that is not boolean keeps the interpreter and its error.
    let number = compile_restricted("x+y").unwrap();
    assert!(number.region_for(&[("x", 0.0), ("y", 0.0)], &context).is_none());
    assert!(eval_boolean_restricted(&number, &[("x", 1.0), ("y", 1.0)], &mut context).is_err());
}

#[test]
fn color_fields_take_the_fast_path_with_the_interpreters_colors() {
    let mut context = Context::default();
    context.variables.insert("a".into(), Value::Number(0.25));
    let points: Vec<f64> = (-8..=8).map(|i| f64::from(i) * 0.4).collect();
    for (source, lowers) in [
        ("rgb(255*abs(sin(x)),40,200)", true),
        ("rgb(x,y,z)", true),
        ("hsv(360*abs(sin(x*y)),1,a+z^2)", true),
        ("hsv(60x,0.5,1,0.5)", true),
        ("okhsv(x,0.5,0.5)", true),
        ("oklab(0.5,x/10,y/10)", true),
        ("rgb(sqrt(x),y,1)", true),
        ("rgb(1/x,0,0)", true),
        ("{x>0:rgb(1,0,0),rgb(0,0,1)}", false),
    ] {
        let field = ColorField::from(compile(source).unwrap());
        assert_eq!(
            field
                .fast_for(&[("x", 0.0), ("y", 0.0), ("z", 0.0)], &context)
                .is_some(),
            lowers,
            "{source}"
        );
        let slow = compile(source).unwrap();
        for clamp in [false, true] {
            let run = |f: &mut dyn FnMut() -> Result<Value, String>| {
                if clamp {
                    crate::interaction::clamping_channels(f)
                } else {
                    f()
                }
            };
            let mut fast_context = context.clone();
            let mut slow_context = context.clone();
            for &x in &points {
                for &y in &points {
                    let z = x - y;
                    let vars = [("x", x), ("y", y), ("z", z)];
                    let fast = run(&mut || field.evaluate(&vars, &mut fast_context));
                    for (name, value) in vars {
                        slow_context
                            .variables
                            .insert(name.into(), Value::Number(value));
                    }
                    let expected = run(&mut || slow.evaluate(&slow_context));
                    assert_eq!(fast, expected, "{source} at ({x}, {y}, {z}), clamped: {clamp}");
                }
            }
        }
    }
}

#[test]
fn implicit_and_solid_surfaces_fill_a_box_with_separate_bounds() {
    // The 3D view may show x, y and z over different, off-center ranges: the x and y bounds
    // are the viewport and the z bounds ride in the options.
    let context = Context::default();
    let viewport = Viewport { x_min: 0.0, x_max: 4.0, y_min: -2.0, y_max: 2.0 };
    let options = SamplingOptions {
        implicit_surface_resolution: 32,
        z_min: Some(10.0),
        z_max: Some(20.0),
        ..SamplingOptions::default()
    };
    let bounds = |graph: &GraphOutput| {
        let vs: Vec<Vec3> = graph
            .surface_triangles
            .iter()
            .flat_map(|t| t.vertices.iter().copied())
            .collect();
        assert!(!vs.is_empty());
        let span = |f: fn(&Vec3) -> f64| {
            vs.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| (a.min(f(v)), b.max(f(v))))
        };
        (span(|v| v.x), span(|v| v.y), span(|v| v.z))
    };
    let surface = classify_source("s", "sin(x)+sin(y)=sin(z)", &context).unwrap();
    let result = sample_graphs_with_context(&[surface], viewport, options, &context).unwrap();
    let (x, y, z) = bounds(&result[0]);
    assert!(x.0 >= -1e-9 && x.1 <= 4.0 + 1e-9, "x {x:?}");
    assert!(y.0 >= -2.0 - 1e-9 && y.1 <= 2.0 + 1e-9, "y {y:?}");
    assert!(z.0 >= 10.0 - 1e-9 && z.1 <= 20.0 + 1e-9 && z.1 - z.0 > 7.5, "z {z:?}");
    // The solid of an inequality is closed by faces of the same box, not of a cube.
    let solid = classify_source("i", "z<x+y+12", &context).unwrap();
    let result = sample_graphs_with_context(&[solid], viewport, options, &context).unwrap();
    let (x, y, z) = bounds(&result[0]);
    assert!(x.0 >= -1e-9 && x.1 <= 4.0 + 1e-9 && y.0 >= -2.0 - 1e-9 && y.1 <= 2.0 + 1e-9, "{x:?} {y:?}");
    assert!(z.0 >= 10.0 - 1e-9 && z.1 <= 20.0 + 1e-9, "z {z:?}");
    assert!(z.1 - z.0 > 5.0, "the solid reaches across the box: {z:?}");
}

#[test]
fn half_given_z_bounds_are_rejected_and_old_requests_mean_the_cube() {
    let context = Context::default();
    let graph = classify_source("s", "sin(x)+sin(y)=sin(z)", &context).unwrap();
    let viewport = Viewport { x_min: -3.0, x_max: 3.0, y_min: -3.0, y_max: 3.0 };
    let lone = SamplingOptions { z_min: Some(0.0), ..SamplingOptions::default() };
    assert!(sample_graphs_with_context(std::slice::from_ref(&graph), viewport, lone, &context).is_err());
    let backwards = SamplingOptions { z_min: Some(5.0), z_max: Some(1.0), ..SamplingOptions::default() };
    assert!(sample_graphs_with_context(&[graph], viewport, backwards, &context).is_err());
    let json: SamplingOptions = serde_json::from_str(r#"{"samples": 10}"#).unwrap();
    assert_eq!((json.z_min, json.z_max), (None, None));
    let json: SamplingOptions = serde_json::from_str(r#"{"z_min": -1, "z_max": 2}"#).unwrap();
    assert_eq!((json.z_min, json.z_max), (Some(-1.0), Some(2.0)));
}

#[test]
fn implicit_surface_fills_the_view_cube_at_every_zoom() {
    // An implicit surface spans the whole cube the 3D view sends, in z as well as
    // x and y, rather than stopping at a fixed height when zoomed out.
    let context = Context::default();
    let graph = classify_source("s", "sin(x)+sin(y)=sin(z)", &context).unwrap();
    assert!(matches!(graph.kind, GraphKind::ImplicitSurface3d { .. }));
    let half = 20.0;
    let result = sample_graphs_with_context(
        &[graph],
        Viewport {
            x_min: -half,
            x_max: half,
            y_min: -half,
            y_max: half,
        },
        SamplingOptions {
            implicit_surface_resolution: 32,
            ..SamplingOptions::default()
        },
        &context,
    )
    .unwrap();
    let zs: Vec<f64> = result[0]
        .surface_triangles
        .iter()
        .flat_map(|triangle| triangle.vertices.iter().map(|v| v.z))
        .collect();
    assert!(!zs.is_empty());
    let (low, high) = zs
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), &z| (a.min(z), b.max(z)));
    assert!(low < -0.75 * half && high > 0.75 * half, "z spans {low}..{high}");
    assert!(zs.iter().all(|z| z.abs() <= half + 1e-9));
}

#[test]
fn product_of_close_factors_survives_zooming_out() {
    let context = Context::default();
    // x y (x y - 1) = 0: both axes plus the hyperbola, at every zoom level.
    for radius in [5.0, 50.0, 500.0, 5000.0] {
        let viewport = Viewport { x_min: -radius, x_max: radius, y_min: -radius, y_max: radius };
        let graph = classify_source("p", "x^2*y^2=x*y", &context).unwrap();
        let out = sample_graphs_with_context(&[graph], viewport, SamplingOptions::default(), &context)
            .unwrap()
            .remove(0);
        let points: Vec<_> = out.contours.iter().flatten().collect();
        let cell = 2.0 * radius / SamplingOptions::default().contour_resolution as f64;
        for p in &points {
            let on_axis = p.x.abs() < 1e-6 * radius || p.y.abs() < 1e-6 * radius;
            let on_hyperbola = (p.x * p.y - 1.0).abs() < cell * p.x.abs().max(p.y.abs()) + 1e-6;
            assert!(on_axis || on_hyperbola, "radius {radius}: stray point {p:?}");
        }
        assert!(points.iter().any(|p| p.y.abs() < 1e-6 * radius && p.x.abs() > radius * 0.5), "x-axis at {radius}");
        assert!(points.iter().any(|p| p.x.abs() < 1e-6 * radius && p.y.abs() > radius * 0.5), "y-axis at {radius}");
    }
}

#[test]
fn angle_as_function_of_radius_traces_a_spiral() {
    let context = Context::default();
    let viewport = Viewport { x_min: -12.0, x_max: 12.0, y_min: -12.0, y_max: 12.0 };
    let graph = classify_source("p", "theta=r", &context).unwrap();
    let out = sample_graphs_with_context(&[graph], viewport, SamplingOptions::default(), &context)
        .unwrap()
        .remove(0);
    let points: Vec<_> = out.segments.iter().flatten().collect();
    assert!(points.len() > 100);
    // The arm keeps winding out past the first turn, and every point has angle r.
    assert!(points.iter().map(|p| p.x.hypot(p.y)).fold(0.0, f64::max) > 10.0);
    for p in &points {
        let gap = (p.y.atan2(p.x) - p.x.hypot(p.y)).rem_euclid(std::f64::consts::TAU);
        assert!(gap < 1e-4 || gap > std::f64::consts::TAU - 1e-4, "{p:?}");
    }
}

mod pruning {
    use super::*;
    use crate::graphing::implicit::polar_contour_with;
    use crate::graphing::meshes::clipped_inequality_mesh_bounded;

    const RELATIONS: [InequalityRelation; 4] = [
        InequalityRelation::Less,
        InequalityRelation::LessOrEqual,
        InequalityRelation::Greater,
        InequalityRelation::GreaterOrEqual,
    ];

    const CARTESIAN: &[&str] = &[
        "x^2+y^2-4",
        "(x^2+y^2-1)^3-x^2*y^3",
        "sin(x)+sin(y)-0.5",
        "sin(x*y)-0.3",
        "x*y-1",
        "1/x-y",
        "1/(x^2+y^2-1)",
        "sqrt(x)-y",
        "ln(x*y)",
        "tan(x)-y",
        "abs(x)-abs(y)+1",
        "floor(x)+y",
        "x^3-y^2",
        "x^2+y^2-4 {x>0}",
        "y-x^2 {y<2}",
        "x^2+y^2-0.01",
        "x^2+y^2+1",
        "0-x^2-y^2-1",
        "1000-x",
    ];

    const POLAR: &[&str] = &[
        "r-2",
        "r-1-sin(3theta)",
        "theta-1",
        "r*theta-2",
        "ln(r)-1",
        "r-theta",
        "1/(r-1)",
        "sqrt(theta)-r",
        "r^2-4 {theta>0}",
        "r+1",
    ];

    fn viewports() -> Vec<Viewport> {
        let v = |x_min, x_max, y_min, y_max| Viewport { x_min, x_max, y_min, y_max };
        vec![
            v(-5.0, 5.0, -5.0, 5.0),
            v(-10.0, 10.0, -3.0, 3.0),
            v(0.3, 8.1, -2.2, 4.4),
            v(-40.0, -10.0, -20.0, 20.0),
            v(-0.5, 0.5, -0.5, 0.5),
            v(-1e3, 1e3, -1e3, 1e3),
        ]
    }

    #[test]
    fn pruned_inequality_fill_matches_the_dense_mesh() {
        let context = Context::default();
        let mut pruned_any = false;
        for source in CARTESIAN {
            let compiled = compile_restricted(source).unwrap();
            let mut ctx = context.clone();
            let probe = [("x", 0.0), ("y", 0.0)];
            let program = compiled
                .fast_for(&probe, false, &ctx)
                .map(|f| f.expression.clone());
            for viewport in viewports() {
                for n in [7, 16, 33, 64] {
                    for relation in RELATIONS {
                        let mut dense_evals = 0usize;
                        let dense = clipped_inequality_mesh(viewport, n, relation, |x, y| {
                            dense_evals += 1;
                            restricted_value(&compiled, &[("x", x), ("y", y)], &mut ctx, false)
                        });
                        let mut evals = 0usize;
                        let pruned = clipped_inequality_mesh_bounded(
                            viewport,
                            n,
                            relation,
                            |x, y| {
                                evals += 1;
                                restricted_value(&compiled, &[("x", x), ("y", y)], &mut ctx, false)
                            },
                            |x, y| {
                                program
                                    .as_ref()?
                                    .contour_bound(&[x, y])
                                    .map(|(b, _)| (b.lo, b.hi))
                            },
                        );
                        assert_eq!(
                            format!("{dense:?}"),
                            format!("{pruned:?}"),
                            "{source} {relation:?} n={n} {viewport:?}"
                        );
                        assert!(evals <= dense_evals);
                        pruned_any |= evals < dense_evals;
                    }
                }
            }
        }
        assert!(pruned_any, "the corpus never exercised pruning");
    }

    #[test]
    fn inside_proofs_and_simplified_programs_match_the_dense_mesh() {
        use crate::graphing::meshes::{clipped_inequality_mesh_pruned, fast_cell_bound};
        const FAMILIES: &[&str] = &[
            "x^2+y^2-4",
            "(x^2+y^2-1)^3-x^2*y^3",
            "sin(x)+sin(y)-0.5",
            "sin(x)+sin(y)-3",
            "0-x^2-y^2-1",
            "1000-x",
            "min(x,y)-1",
            "max(abs(x),abs(y))-3",
            "{x>0:x-y,y-x}",
            "{x>2:x^2-y,{y>0:y-1,0-1}}",
            "{x^2+y^2<4:0-1,1}",
            "1/x-y",
            "1/(x^2+y^2-1)",
            "ln(x)-y",
            "sqrt(4-x^2-y^2)-0.5",
            "1/x+0-100",
            "tan(x)-y",
            "{x>0 and y>0:x*y-1,x+y}",
            "{x>3 or y>3:0-1,x^2+y^2-5}",
            "x^2+y^2-4 {x>0}",
            "0-x^2-y^2-1 {y>0}",
            "0-1 {x>0 or y>0}",
        ];
        let context = Context::default();
        let (mut proved, mut fewer) = (false, false);
        for source in FAMILIES {
            let Ok(compiled) = compile_restricted(source) else { continue };
            let mut ctx = context.clone();
            let program = compiled
                .fast_for(&[("x", 0.0), ("y", 0.0)], false, &ctx)
                .map(|f| f.expression.clone());
            let unrestricted = compiled.restrictions.is_empty();
            for viewport in viewports() {
                for n in [7, 16, 33, 64] {
                    for relation in RELATIONS {
                        let mut dense_evals = 0usize;
                        let dense = clipped_inequality_mesh(viewport, n, relation, |x, y| {
                            dense_evals += 1;
                            restricted_value(&compiled, &[("x", x), ("y", y)], &mut ctx, false)
                        });
                        let mut evals = 0usize;
                        let pruned = clipped_inequality_mesh_pruned(
                            viewport,
                            n,
                            relation,
                            |x, y| {
                                evals += 1;
                                restricted_value(&compiled, &[("x", x), ("y", y)], &mut ctx, false)
                            },
                            None,
                            fast_cell_bound(program.as_ref(), unrestricted),
                        );
                        assert_eq!(
                            format!("{dense:?}"),
                            format!("{pruned:?}"),
                            "{source} {relation:?} n={n} {viewport:?}"
                        );
                        proved |= evals < dense_evals;
                        fewer |= evals * 2 < dense_evals;
                    }
                }
            }
        }
        assert!(proved && fewer, "the corpus never exercised pruning");
    }

    #[test]
    fn pruned_polar_contour_matches_the_dense_scan() {
        for mode in [AngleMode::Radians, AngleMode::Degrees] {
            let angle = Context { angle_mode: mode, ..Context::default() };
            for source in POLAR {
                let compiled = compile_restricted(source).unwrap();
                for viewport in viewports() {
                    for n in [8, 24, 50] {
                        let run = |prune| {
                            let mut ctx = angle.clone();
                            polar_contour_with(
                                &compiled, "theta", viewport, n, &angle, &mut ctx, prune,
                            )
                            .unwrap()
                        };
                        // Dense first: it initialises the shared fast program identically.
                        let dense = run(false);
                        let pruned = run(true);
                        assert_eq!(
                            format!("{dense:?}"),
                            format!("{pruned:?}"),
                            "{source} {mode:?} n={n} {viewport:?}"
                        );
                    }
                }
            }
        }
    }
}

fn sampled(source: &str, half: f64, options: SamplingOptions) -> GraphOutput {
    let context = Context::default();
    let graph = classify_source("row", source, &context).unwrap();
    let viewport = Viewport {
        x_min: -half,
        x_max: half,
        y_min: -half,
        y_max: half,
    };
    sample_graphs_with_context(&[graph], viewport, options, &context)
        .unwrap()
        .remove(0)
}

#[test]
fn steps_stay_apart_under_with_and_on_log_axes() {
    let log_x = SamplingOptions {
        log_x: true,
        ..SamplingOptions::default()
    };
    assert_eq!(sampled("y={x<1:1,2}", 3.0, log_x).segments.len(), 2);
    let substituted = sampled("y={x<1:1,2} with x=2x", 3.0, SamplingOptions::default());
    assert_eq!(substituted.segments.len(), 2);
}

#[test]
fn steps_stay_apart_after_searching_undefined_stretches() {
    for source in ["y=ln(floor(x))", "y=floor(x)^0.5"] {
        let output = sampled(source, 10.0, SamplingOptions::default());
        assert!(output.segments.len() >= 9, "{source}: {}", output.segments.len());
    }
}

#[test]
fn a_dashed_polar_boundary_is_joined_into_paths() {
    let output = sampled("r<2", 10.0, SamplingOptions::default());
    assert_eq!(output.boundary_style, Some(BoundaryStyle::Dashed));
    assert_eq!(output.contours.len(), 1, "one circle, one path");
}

#[test]
fn parametric_and_polar_curves_break_at_jumps_only() {
    let viewport = Viewport {
        x_min: -10.0,
        x_max: 10.0,
        y_min: -10.0,
        y_max: 10.0,
    };
    let pieces = |kind: GraphKind| {
        let output = sample_graphs(&[g(kind)], viewport, SamplingOptions::default()).unwrap();
        output[0].segments.len()
    };
    let parametric = |y: &str, start: f64, end: f64| {
        pieces(GraphKind::Parametric {
            x_expression: "t".into(),
            y_expression: y.into(),
            parameter: "t".into(),
            start,
            end,
        })
    };
    let polar = |expression: &str| {
        pieces(GraphKind::Polar {
            expression: expression.into(),
            parameter: "t".into(),
            start: 0.0,
            end: 2.0,
        })
    };
    assert_eq!(parametric("floor(t)", 0.0, 4.5), 5);
    assert_eq!(parametric("sign(t)", -5.0, 5.0), 2);
    assert_eq!(parametric("{t<1:0,5}", 0.0, 2.0), 2);
    assert_eq!(polar("{t<1:1,3}"), 2);
    // Piecewise, so checked for jumps, but continuous however steep.
    assert_eq!(parametric("{t<0:atan(10000t),atan(10000t)}", -5.0, 5.0), 1);
    assert_eq!(parametric("{t<0:100t,100t}", -5.0, 5.0), 1);
    assert_eq!(polar("{t<1:1,t}"), 1);
    // An equation solved for y is drawn by the same sampler.
    let solved = sampled("y-floor(x)=0", 3.0, SamplingOptions::default());
    assert!(solved.contours.len() >= 6, "{}", solved.contours.len());
}
