//! The regression templates, residual rows and per-row options exactly as the
//! frontend sends them (LaTeX sources through the scene operation). The LaTeX
//! strings mirror `regressionLatex` in `src/lib/table.ts`.
use locus_core::api::execute_json;
use serde_json::{Value, json};

type Truth = Box<dyn Fn(f64) -> f64>;

fn scene(expressions: Vec<Value>, regressions: Value) -> Value {
    let request = json!({
        "operation": "scene", "latex": true,
        "document": { "expressions": expressions, "regressions": regressions },
        "viewport": { "x_min": -10, "x_max": 10, "y_min": -10, "y_max": 50 },
        "options": { "samples": 61, "contour_resolution": 16, "discontinuity_threshold": 8 },
    });
    serde_json::from_str(&execute_json(&request.to_string()).unwrap()).unwrap()
}

fn rows(x: &[f64], y: &[f64]) -> Vec<Value> {
    let list = |v: &[f64]| v.iter().map(f64::to_string).collect::<Vec<_>>().join(",");
    vec![
        json!({"id": "x", "source": format!(r"x_1=\left[{}\right]", list(x))}),
        json!({"id": "y", "source": format!(r"y_1=\left[{}\right]", list(y))}),
    ]
}

fn template(model: &str) -> String {
    let (a, b, c, d, f) = ("a_{1}", "b_{1}", "c_{1}", "d_{1}", "f_{1}");
    let x = "x_1";
    let rhs = match model {
        "Linear" => format!(r"{a}\cdot {x}+{b}"),
        "Quadratic" => format!(r"{a}\cdot {x}^{{2}}+{b}\cdot {x}+{c}"),
        "Cubic" => format!(r"{a}\cdot {x}^{{3}}+{b}\cdot {x}^{{2}}+{c}\cdot {x}+{d}"),
        "Quartic" => {
            format!(r"{a}\cdot {x}^{{4}}+{b}\cdot {x}^{{3}}+{c}\cdot {x}^{{2}}+{d}\cdot {x}+{f}")
        }
        "Exponential" => format!(r"{a}\cdot e^{{{b}\cdot {x}}}"),
        "Logarithmic" => format!(r"{a}\cdot \ln\left({x}\right)+{b}"),
        "Power" => format!(r"{a}\cdot {x}^{{{b}}}"),
        "Logistic" => format!(r"\frac{{{c}}}{{1+{a}\cdot e^{{-{b}\cdot {x}}}}}"),
        "Sinusoidal" => format!(r"{a}\cdot \sin\left({b}\cdot {x}+{c}\right)+{d}"),
        _ => unreachable!(),
    };
    format!(r"y_1\sim {rhs}")
}

#[test]
fn every_template_fits_exact_data_and_plots_a_curve() {
    let xs: Vec<f64> = (1..=6).map(f64::from).collect();
    let functions: Vec<(&str, Truth)> = vec![
        ("Linear", Box::new(|x| 2. * x + 1.)),
        ("Quadratic", Box::new(|x| 2. * x * x + 3. * x + 1.)),
        ("Cubic", Box::new(|x| x.powi(3) + 2. * x * x + 3. * x + 1.)),
        (
            "Quartic",
            Box::new(|x| x.powi(4) - x.powi(3) + 2. * x * x + 3. * x + 1.),
        ),
        ("Exponential", Box::new(|x| 2. * (0.2 * x).exp())),
        ("Logarithmic", Box::new(|x| 2. * x.ln() + 1.)),
        ("Power", Box::new(|x| 2. * x.powf(1.5))),
        ("Logistic", Box::new(|x| 5. / (1. + 8. * (-x).exp()))),
        ("Sinusoidal", Box::new(|x| 2. * (0.9 * x + 0.5).sin() + 1.)),
    ];
    let mut failures = Vec::new();
    for (model, f) in &functions {
        let ys: Vec<f64> = xs.iter().map(|x| f(*x)).collect();
        let mut expressions = rows(&xs, &ys);
        expressions.push(json!({"id": "fit", "source": template(model)}));
        let out = scene(
            expressions,
            json!({"fit": {"log_mode": false, "residual_variable": "e_1"}}),
        );
        let r = &out["rows"][2];
        let fit = &r["regression"];
        let ok = r["error"].is_null()
            && fit["sample_count"] == 6
            && fit["r_squared"].as_f64().is_some_and(|v| v > 0.99999)
            && fit["rmse"].as_f64().is_some_and(|v| v < 0.001)
            && r["graph"]["segments"]
                .as_array()
                .is_some_and(|s| !s.is_empty());
        if !ok {
            failures.push(format!("{model}: {r}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn residual_rows_plot_and_options_flow_through() {
    let xs = [1., 2., 3., 4., 5., 6.];
    let ys = [2.1, 3.9, 6.2, 7.8, 10.1, 12.2];
    let mut expressions = rows(&xs, &ys);
    expressions.push(json!({"id": "fit", "source": template("Linear")}));
    // The companion row the "Plot" toggle inserts, and a row that reads the residuals.
    expressions.push(json!({"id": "points", "source": r"\left(x_1,e_{1}\right)"}));
    expressions.push(json!({"id": "sum", "source": r"\operatorname{total}\left(e_{1}\right)"}));
    let out = scene(
        expressions,
        json!({"fit": {"log_mode": false, "residual_variable": "e_1"}}),
    );
    let fit = &out["rows"][2]["regression"];
    assert_eq!(fit["residual_variable"], "e_1");
    assert_eq!(fit["is_linear"], true);
    assert!(fit["correlation_r"].as_f64().unwrap() > 0.99);
    assert_eq!(fit["input_variable"], "x_1");
    assert!(
        fit["export_source"].as_str().unwrap().contains(r"\cdot x"),
        "{fit}"
    );
    assert_eq!(
        out["rows"][3]["graph"]["points"].as_array().unwrap().len(),
        6,
        "{}",
        out["rows"][3]
    );
    // Least-squares residuals with an intercept sum to zero.
    assert!(
        out["rows"][4]["value"]["value"].as_f64().unwrap().abs() < 1e-9,
        "{}",
        out["rows"][4]
    );
}

#[test]
fn log_mode_and_warm_start_are_per_row_options() {
    let xs: Vec<f64> = (0..8).map(f64::from).collect();
    let ys: Vec<f64> = xs
        .iter()
        .map(|x| 1.5 * 1.4f64.powf(*x) * (1. + 0.01 * (x % 3.)))
        .collect();
    let mut expressions = rows(&xs, &ys);
    expressions.push(json!({"id": "fit", "source": r"y_1\sim a_{1}\cdot e^{b_{1}\cdot x_1}"}));
    let cold = scene(
        expressions.clone(),
        json!({"fit": {"log_mode": true, "residual_variable": "e_1"}}),
    );
    let fit = &cold["rows"][2]["regression"];
    let params = fit["parameters"].clone();
    assert!(fit["converged"].as_bool().unwrap(), "{fit}");
    let warm = scene(
        expressions,
        json!({"fit": {"log_mode": true, "residual_variable": "e_1", "warm_start": params}}),
    );
    let again = &warm["rows"][2]["regression"];
    assert!(again["converged"].as_bool().unwrap());
    let b = |v: &Value| {
        v["parameters"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["name"] == "b_1")
            .unwrap()["value"]
            .as_f64()
            .unwrap()
    };
    assert!(
        (b(fit) - b(again)).abs() < 1e-6 && (b(fit) - 1.4f64.ln()).abs() < 0.02,
        "{} vs {}",
        b(fit),
        b(again)
    );
}

#[test]
fn hand_typed_custom_models_get_a_residual_name_and_export() {
    let xs: Vec<f64> = (0..30).map(|i| f64::from(i) * 0.4).collect();
    let ys: Vec<f64> = xs
        .iter()
        .map(|x| 2. * (1.3 * x).sin() + 0.5 + 0.02 * (x * 7.).cos())
        .collect();
    let mut expressions = rows(&xs, &ys);
    expressions.push(json!({"id": "fit", "source": r"y_1\sim p\sin\left(q x_1+r\right)+s"}));
    let out = scene(expressions, json!({}));
    let fit = &out["rows"][2]["regression"];
    assert!(out["rows"][2]["error"].is_null(), "{}", out["rows"][2]);
    assert_eq!(fit["residual_variable"], "e_1");
    assert!(fit["r_squared"].as_f64().unwrap() > 0.99, "{fit}");
    assert!(
        fit["export_source"]
            .as_str()
            .unwrap()
            .contains(r"\sin\left("),
        "{fit}"
    );
}

#[test]
fn parameters_on_the_observed_side_fit_without_a_curve() {
    let out = scene(
        vec![json!({"id": "fit", "source": r"3\cos u\sim2"})],
        json!({}),
    );
    let row = &out["rows"][0];
    assert!(row["error"].is_null(), "{row}");
    let u = row["regression"]["parameters"][0]["value"]
        .as_f64()
        .unwrap();
    assert!((u.abs() - (2f64 / 3.).acos()).abs() < 1e-6, "{row}");
    assert!(row["regression"]["export_source"].is_null(), "{row}");
}

fn param(row: &Value, name: &str) -> f64 {
    row["regression"]["parameters"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == name)
        .unwrap_or_else(|| panic!("no parameter {name}: {row}"))["value"]
        .as_f64()
        .unwrap()
}

/// Deterministic pseudo-noise in [-0.15, 0.15].
fn noise(x: f64) -> f64 {
    0.3 * ((x * 12.9898).sin() * 43758.5453).fract()
}

#[test]
fn pasted_advanced_models_fit() {
    let xs: Vec<f64> = (0..25).map(|i| f64::from(i) * 0.5).collect();
    let positive: Vec<f64> = (1..25).map(|i| f64::from(i) * 0.25).collect();
    type Case = (
        &'static str,
        &'static str,
        Vec<f64>,
        Box<dyn Fn(f64) -> f64 + Sync>,
    );
    let cases: Vec<Case> = vec![
        (
            "logistic",
            r"y_{1}\sim \frac{L}{1+e^{-k(x_{1}-x_{0})}}",
            xs.clone(),
            Box::new(|x| 50. / (1. + (-1.2 * (x - 6.)).exp())),
        ),
        (
            "gompertz",
            r"y_{1}\sim a\cdot e^{-b\cdot e^{-c\cdot x_{1}}}",
            xs.clone(),
            Box::new(|x| 40. * (-3. * (-0.5 * x).exp()).exp()),
        ),
        (
            "damped",
            r"y_{1}\sim A\cdot e^{-b\cdot x_{1}}\cdot \cos (w\cdot x_{1}+\phi )+k",
            xs.clone(),
            Box::new(|x| 5. * (-0.2 * x).exp() * (2.1 * x + 0.7).cos() + 1.),
        ),
        (
            "fourier",
            r"y_{1}\sim a_{0}+a_{1}\cos (w\cdot x_{1})+b_{1}\sin (w\cdot x_{1})+a_{2}\cos (2w\cdot x_{1})+b_{2}\sin (2w\cdot x_{1})",
            xs.clone(),
            Box::new(|x| {
                1. + 2. * (1.3 * x).cos() - 0.5 * (1.3 * x).sin()
                    + 0.8 * (2.6 * x).cos()
                    + 0.3 * (2.6 * x).sin()
            }),
        ),
        (
            "gaussian",
            r"y_{1}\sim a\cdot e^{-\frac{(x_{1}-b)^{2}}{2c^{2}}}",
            xs.clone(),
            Box::new(|x| 7. * (-(x - 5.).powi(2) / (2. * 1.5 * 1.5)).exp()),
        ),
        (
            "weibull",
            r"y_{1}\sim \left(\frac{k}{\lambda }\right)\cdot \left(\frac{x_{1}}{\lambda }\right)^{k-1}\cdot e^{-(x_{1}/\lambda )^{k}}",
            positive,
            Box::new(|x| (2. / 3.) * (x / 3.) * (-(x / 3.).powi(2)).exp()),
        ),
        (
            "forced intercept",
            r"y_{1}\sim m\cdot x_{1}+5",
            xs.clone(),
            Box::new(|x| 2. * x + 5.),
        ),
        (
            "piecewise",
            r"y_{1}\sim \left\{x_{1}<c:m_{1}\cdot x_{1}+b_{1},m_{2}\cdot (x_{1}-c)+(m_{1}\cdot c+b_{1})\right\}",
            xs.clone(),
            Box::new(|x| {
                if x < 4.3 {
                    2. * x + 1.
                } else {
                    9.6 - (x - 4.3)
                }
            }),
        ),
        (
            "restricted",
            r"y_{1}\sim\frac{L}{1+e^{-k\cdot x_{1}}}\left\{L>0\right\}",
            xs.clone(),
            Box::new(|x| 50. / (1. + (-0.8 * x).exp())),
        ),
    ];
    // Every fit is independent and the slow ones are seconds in a debug build.
    let failures: Vec<String> = std::thread::scope(|scope| {
        let handles: Vec<_> = cases
            .iter()
            .flat_map(|case| {
                [("clean", 0., 0.99999), ("noisy", 0.02, 0.99)].map(|setting| (case, setting))
            })
            .map(|((name, source, x, f), (label, amplitude, floor))| {
                scope.spawn(move || {
                    let clean: Vec<f64> = x.iter().map(|v| f(*v)).collect();
                    let (lo, hi) = clean
                        .iter()
                        .fold((f64::MAX, f64::MIN), |(l, h), v| (l.min(*v), h.max(*v)));
                    let ys: Vec<f64> = x
                        .iter()
                        .zip(&clean)
                        .map(|(v, y)| y + amplitude * (hi - lo) * noise(*v) / 0.15)
                        .collect();
                    let mut expressions = rows(x, &ys);
                    expressions.push(json!({"id": "fit", "source": source}));
                    let out = scene(expressions, json!({}));
                    let r = &out["rows"][2];
                    let ok = r["error"].is_null()
                        && r["regression"]["r_squared"]
                            .as_f64()
                            .is_some_and(|v| v > floor)
                        && r["graph"]["segments"]
                            .as_array()
                            .is_some_and(|s| !s.is_empty());
                    (!ok).then(|| format!("{name} ({label}): {r}"))
                })
            })
            .collect();
        handles
            .into_iter()
            .filter_map(|h| h.join().unwrap())
            .collect()
    });
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn logistic_midpoint_is_found_inside_the_data() {
    let xs: Vec<f64> = (0..25).map(|i| f64::from(i) * 0.5).collect();
    let ys: Vec<f64> = xs
        .iter()
        .map(|x| 50. / (1. + (-1.2 * (x - 6.)).exp()))
        .collect();
    let mut expressions = rows(&xs, &ys);
    expressions.push(
        json!({"id": "fit", "source": r"y_1\sim\frac{L}{1+e^{-k\cdot\left(x_1-x_0\right)}}"}),
    );
    let row = &scene(expressions, json!({}))["rows"][2].clone();
    assert!(row["error"].is_null(), "{row}");
    assert!((param(row, "x_0") - 6.).abs() < 1e-3 && (param(row, "L") - 50.).abs() < 1e-3);
}

#[test]
fn list_systems_fit_each_element() {
    let fit = |source: &str| {
        let out = scene(vec![json!({"id": "fit", "source": source})], json!({}));
        out["rows"][0].clone()
    };
    for source in [
        r"\left[a+b,a-b\right]\sim\left[3,1\right]",
        r"\left[3,1\right]\sim\left[a+b,a-b\right]",
    ] {
        let row = fit(source);
        assert!(row["error"].is_null(), "{source}: {row}");
        assert!((param(&row, "a") - 2.).abs() < 1e-9 && (param(&row, "b") - 1.).abs() < 1e-9);
        assert_eq!(row["regression"]["sample_count"], 2);
        assert!(row["regression"]["export_source"].is_null());
    }
    let row = fit(r"\left[a^{2}+b,ab\right]\sim\left[5,2\right]");
    assert!(row["error"].is_null(), "{row}");
    assert!(row["regression"]["rmse"].as_f64().unwrap() < 1e-6, "{row}");
    // Undefined at the first probes, still recognised as a system.
    let row = fit(r"\left[\ln\left(a-2\right),b\right]\sim\left[0,1\right]");
    assert!(row["error"].is_null(), "{row}");
    assert!((param(&row, "a") - 3.).abs() < 1e-6, "{row}");
}

#[test]
fn a_variable_followed_by_parentheses_multiplies() {
    let out = scene(
        vec![
            json!({"id": "a", "source": "a=2"}),
            json!({"id": "v", "source": r"a\left(3+1\right)"}),
            json!({"id": "g", "source": r"y=a\left(x+1\right)"}),
            json!({"id": "bad", "source": r"q\left(2\right)"}),
        ],
        json!({}),
    );
    assert_eq!(out["rows"][1]["value"]["value"], 8.0, "{}", out["rows"][1]);
    assert!(out["rows"][2]["error"].is_null(), "{}", out["rows"][2]);
    assert!(
        out["rows"][2]["graph"]["segments"]
            .as_array()
            .is_some_and(|s| !s.is_empty()),
        "{}",
        out["rows"][2]
    );
    assert!(out["rows"][3]["error"].is_string(), "{}", out["rows"][3]);
}

#[test]
fn regression_reports_parameter_diagnostics() {
    // The textbook line through (1,2)(2,4)(3,5)(4,4)(5,5): slope 0.6 (se sqrt(0.08)), intercept 2.2.
    let mut expressions = rows(&[1., 2., 3., 4., 5.], &[2., 4., 5., 4., 5.]);
    expressions.push(json!({"id": "fit", "source": template("Linear")}));
    let out = scene(expressions, json!({}));
    let d = &out["rows"][2]["regression"]["diagnostics"];
    assert_eq!(d["dof"], 3, "{d}");
    let slope = &d["parameters"][0];
    assert_eq!(slope["name"], "a_1");
    assert!((slope["std_error"].as_f64().unwrap() - 0.08_f64.sqrt()).abs() < 1e-6, "{d}");
    assert!((slope["p_value"].as_f64().unwrap() - 0.1240).abs() < 5e-4, "{d}");
    assert!((d["adjusted_r_squared"].as_f64().unwrap() - (1.0 - 0.4 * 4.0 / 3.0)).abs() < 1e-9);
    assert!((d["parameters"][1]["std_error"].as_f64().unwrap() - 0.88_f64.sqrt()).abs() < 1e-6);
}

#[test]
fn nonlinear_regression_diagnostics_are_finite_and_log_mode_works() {
    let xs: Vec<f64> = (1..=8).map(f64::from).collect();
    let ys: Vec<f64> = xs
        .iter()
        .enumerate()
        .map(|(i, x)| 2. * (0.3 * x).exp() * (1. + if i % 2 == 0 { 0.02 } else { -0.02 }))
        .collect();
    for log_mode in [false, true] {
        let mut expressions = rows(&xs, &ys);
        expressions.push(json!({"id": "fit", "source": template("Exponential")}));
        let out = scene(expressions, json!({"fit": {"log_mode": log_mode}}));
        let d = &out["rows"][2]["regression"]["diagnostics"];
        assert_eq!(d["dof"], 6, "{d}");
        for p in d["parameters"].as_array().unwrap() {
            assert!(p["std_error"].as_f64().unwrap() > 0.0, "{p}");
            assert!(p["ci_lower"].as_f64().unwrap() < p["ci_upper"].as_f64().unwrap());
        }
    }
}
