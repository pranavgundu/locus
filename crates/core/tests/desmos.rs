//! Executable examples from Desmos' Supported Functions, Derivatives, Inference,
//! Probability Distributions and Regressions guides.
use locus_core::api::execute_json;
use serde_json::{Value, json};

#[derive(Default)]
struct Audit {
    failures: Vec<String>,
    checked: usize,
}
impl Audit {
    fn request(&mut self, label: &str, request: Value) -> Option<Value> {
        self.checked += 1;
        match execute_json(&request.to_string()) {
            Ok(out) => Some(serde_json::from_str(&out).unwrap()),
            Err(e) => {
                self.failures.push(format!("{label}: {e}"));
                None
            }
        }
    }
    fn number(&mut self, source: &str, expected: f64) {
        if let Some(out) = self.request(source, json!({"operation":"evaluate","source":source}))
            && !out["value"]
                .as_f64()
                .is_some_and(|n| (n - expected).abs() < 1e-7 * expected.abs().max(1.))
        {
            self.failures
                .push(format!("{source}: expected {expected}, got {out}"));
        }
    }
    fn list(&mut self, source: &str, expected: &[f64]) {
        if let Some(out) = self.request(source, json!({"operation":"evaluate","source":source})) {
            let actual = out["value"].as_array().and_then(|v| {
                v.iter()
                    .map(|n| n["value"].as_f64())
                    .collect::<Option<Vec<_>>>()
            });
            if !actual.is_some_and(|a| {
                a.len() == expected.len()
                    && a.iter().zip(expected).all(|(a, b)| (a - b).abs() < 1e-8)
            }) {
                self.failures
                    .push(format!("{source}: expected {expected:?}, got {out}"));
            }
        }
    }
    fn scene(&mut self, sources: &[&str]) -> Option<Value> {
        self.request(&sources.join("; "), json!({"operation":"scene","latex":true,
            "document":{"expressions":sources.iter().enumerate().map(|(i,s)|json!({"id":i.to_string(),"source":s})).collect::<Vec<_>>()},
            "viewport":{"x_min":-3,"x_max":3,"y_min":-5,"y_max":5},
            "options":{"samples":61,"contour_resolution":16,"discontinuity_threshold":8}}))
    }
    fn finish(self) {
        assert!(
            self.failures.is_empty(),
            "{} failures / {} cases:\n{}",
            self.failures.len(),
            self.checked,
            self.failures.join("\n")
        );
        println!("{} compatibility cases passed", self.checked);
    }
}

#[test]
fn documented_scalar_and_list_functions() {
    let mut a = Audit::default();
    for (s, n) in [
        ("mean([1,5,5,10])", 5.25),
        ("median([1,5,5,10])", 5.),
        ("min([1,5,5,10])", 1.),
        ("max([1,5,5,10])", 10.),
        ("quartile([1,5,5,10],0)", 1.),
        ("quartile([1,5,5,10],1)", 3.),
        ("quartile([1,5,5,10],2)", 5.),
        ("quartile([1,5,5,10],3)", 7.5),
        ("quartile([1,5,5,10],4)", 10.),
        ("quantile([1,5,5,10],0)", 1.),
        ("quantile([1,5,5,10],1)", 10.),
        ("stdev([1,2,3])", 1.),
        ("stdevp([1,2,3])", (2f64 / 3.).sqrt()),
        ("var([1,2,3])", 1.),
        ("varp([1,2,3])", 2. / 3.),
        ("cov([1,2,3],[2,4,6])", 2.),
        ("covp([1,2,3],[2,4,6])", 4. / 3.),
        ("corr([1,2,3],[6,4,2])", -1.),
        ("spearman([1,2,3],[6,4,2])", -1.),
        ("mad([1,5,5,10])", 2.375),
        ("count([1,5,5,10])", 4.),
        ("total([1,5,5,10])", 21.),
        ("stats([1,2,3]).min", 1.),
        ("stats([1,2,3]).max", 3.),
        ("stats([1,2,3]).median", 2.),
        ("gcd(6,12,18)", 6.),
        ("lcm(2,3,4)", 12.),
        ("mod(17,5)", 2.),
        ("mod(-1,5)", 4.),
        ("ceil(13.5)", 14.),
        ("floor(13.5)", 13.),
        ("round(1.3254,2)", 1.33),
        ("sign(-20)", -1.),
        ("nPr(6,2)", 30.),
        ("nCr(6,2)", 15.),
        ("5!", 120.),
        ("exp(0)", 1.),
        ("ln(e)", 1.),
        ("log(100)", 2.),
        ("log(8,2)", 3.),
        ("sin(pi/2)", 1.),
        ("cos(pi)", -1.),
        ("tan(pi/4)", 1.),
        ("sec(0)", 1.),
        ("csc(pi/2)", 1.),
        ("cot(pi/4)", 1.),
        ("arcsin(1)", std::f64::consts::FRAC_PI_2),
        ("arccos(1)", 0.),
        ("arctan(1)", std::f64::consts::FRAC_PI_4),
        ("sinh(0)", 0.),
        ("cosh(0)", 1.),
        ("tanh(0)", 0.),
        ("sech(0)", 1.),
        ("sum(n^2,n,1,4)", 30.),
        ("product(n,n,1,5)", 120.),
        ("integral(x^2,x,0,1)", 1. / 3.),
        ("mean(1,5,5,10)", 5.25),
        ("length([1...100])", 100.),
        ("m/n+m with m=10,n=2", 15.),
    ] {
        a.number(s, n);
    }
    for (s, ns) in [
        ("repeat([1,5],[3,2])", vec![1., 1., 1., 5., 5.]),
        ("join([1,2],[3,4])", vec![1., 2., 3., 4.]),
        ("sort([5,1,5,10])", vec![1., 5., 5., 10.]),
        ("sort([10,20,30],[3,1,2])", vec![20., 30., 10.]),
        ("unique([1,5,5,10])", vec![1., 5., 10.]),
        ("[1,2,3]+2", vec![3., 4., 5.]),
        ("[1,2,3]^2", vec![1., 4., 9.]),
        ("[10,20,30][[3,1]]", vec![30., 10.]),
        ("[1,2,3,4][[1,2,3,4]>2]", vec![3., 4.]),
        ("[1,2,3,4][2...3]", vec![2., 3.]),
        ("[1,3...9]", vec![1., 3., 5., 7., 9.]),
        ("n^2 for n=[1...4]", vec![1., 4., 9., 16.]),
        ("normaldist().cdf([0,0])", vec![0.5, 0.5]),
    ] {
        a.list(s, &ns);
    }
    // Analytically known values, not comparisons against another engine path.
    for k in 1..=20 {
        a.number(&format!("mean([1...{k}])"), (k + 1) as f64 / 2.);
        a.number(&format!("total([1...{k}])"), (k * (k + 1) / 2) as f64);
        a.number(&format!("normaldist({k},2).cdf({k})"), 0.5);
        a.number(
            &format!("uniformdist(0,{k}).inversecdf(0.25)"),
            k as f64 / 4.,
        );
    }
    a.finish();
}

#[test]
fn distributions_and_inference_examples() {
    let mut a = Audit::default();
    for (s, n) in [
        (
            "normaldist(0,1).pdf(0)",
            1. / (2. * std::f64::consts::PI).sqrt(),
        ),
        ("normaldist().cdf(-1,1)", 0.682689492137086),
        ("normaldist().inversecdf(0.975)", 1.95996398454005),
        ("tdist(10).cdf(0)", 0.5),
        ("tdist(10).inversecdf(0.5)", 0.),
        ("chisqdist(2).cdf(2)", 1. - (-1f64).exp()),
        ("uniformdist(0,4).pdf(2)", 0.25),
        ("uniformdist(0,4).cdf(1,3)", 0.5),
        ("binomialdist(4,0.5).pdf(2)", 0.375),
        ("binomialdist(4,0.5).cdf(1,2)", 0.625),
        ("binomialdist(4,0.5).cdf(2)", 0.6875),
        ("poissondist(2).pdf(0)", (-2f64).exp()),
        ("geodist(0.5).pdf(1)", 0.5),
        ("geodist(0.5).cdf(2)", 0.75),
        ("discretedist([1,2,3],[1,2,1]).pdf(2)", 0.5),
        ("discretedist([1,2,3],[1,2,1]).cdf(1,2)", 0.75),
        ("ttest([-1,0,1]).p", 1.),
        ("ttest([1,2,3]).estimate", 2.),
        ("ttest([1,2,3]).dof", 2.),
        ("ttest([1,2,3]).stderr", 1. / 3f64.sqrt()),
        ("ttest([1,2,3]).null(2).p", 1.),
        ("ztest([1,2,3],0.5).estimate", 2.),
        ("ztest([1,2,3],0.5).null(2).p", 1.),
        ("zproptest(45,80).estimate", 0.5625),
        ("zproptest(40,80).p", 1.),
        ("chisqgof([30,20,25,25]).score", 2.),
        ("chisqgof([30,20,25,25]).dof", 3.),
        ("chisqtest([2,8],[4,6]).dof", 1.),
        ("ttest([1,2,3],[1,2,3]).p", 1.),
        ("ttest(3,2,1).estimate", 2.),
        ("ttest(3,2,1).dof", 2.),
        ("ztest(3,2,0.5).estimate", 2.),
        ("ttest(3,2,1,3,2,1).p", 1.),
        ("ztest([1,2,3],1,[1,2,3],1).p", 1.),
        ("ztest(3,2,1,3,2,1).p", 1.),
        ("zproptest(40,80,40,80).p", 1.),
        ("zproptest(45,80,40,80).null(0.1).p", 0.6339280000035957),
    ] {
        a.number(s, n);
    }
    a.finish();
}

#[test]
fn latex_calculus_and_named_functions() {
    let mut a = Audit::default();
    for s in [
        r"\frac{d}{dx}\left(f\left(x\right)\right)",
        r"f'\left(x\right)",
        r"f''\left(x\right)",
        r"\frac{df}{dx}",
        r"\frac{d}{dx}\left(\frac{d}{dx}x^3\right)",
        r"\frac{d}{dx}\left(f'\left(x\right)\right)",
        r"\frac{d}{dx}\left(g\left(x\right)\right)",
    ] {
        if let Some(out) = a.scene(&["f(x)=x^3", "g(t)=f(t)+t", s]) {
            let r = &out["rows"][2];
            if !r["error"].is_null()
                || r["graph"]["segments"]
                    .as_array()
                    .is_none_or(|v| v.is_empty())
            {
                a.failures.push(format!("{s}: {}", r["error"]));
            } else {
                let second = s.contains("f''")
                    || (s.contains("frac{d}") && s.contains("f'\\left"))
                    || s.matches("frac{d}").count() > 1;
                for p in r["graph"]["segments"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .flat_map(|v| v.as_array().unwrap())
                {
                    let x = p["x"].as_f64().unwrap();
                    let y = p["y"].as_f64().unwrap();
                    let expected = if second {
                        6. * x
                    } else {
                        3. * x * x + if s.contains("g\\left") { 1. } else { 0. }
                    };
                    if (y - expected).abs() > 1e-7 {
                        a.failures.push(format!("{s} at {x}: {y} != {expected}"));
                        break;
                    }
                }
            }
        }
    }
    for (s, n) in [
        (r"f'\left(2\right)", 12.),
        (r"f''\left(2\right)", 12.),
        (r"f'''\left(2\right)", 6.),
        (r"\int_0^1 f(x)dx", 0.25),
        (r"\sum_{n=1}^{4}n^2", 30.),
        (r"\prod_{n=1}^{4}n", 24.),
    ] {
        if let Some(out) = a.scene(&["f(x)=x^3", s]) {
            let r = &out["rows"][1];
            if !r["value"]["value"]
                .as_f64()
                .is_some_and(|v| (v - n).abs() < 1e-7)
            {
                a.failures.push(format!("{s}: {r}"));
            }
        }
    }
    a.finish();
}

#[test]
fn regressions_and_statistical_plot_examples() {
    let mut a = Audit::default();
    for (ys, model, params) in [
        (
            "[3,5,7,9,11]",
            r"y_1\sim m x_1+b",
            vec![("m", 2.), ("b", 1.)],
        ),
        (
            "[6,11,18,27,38]",
            r"y_1\sim a x_1^2+b x_1+c",
            vec![("a", 1.), ("b", 2.), ("c", 3.)],
        ),
        (
            "[6,12,24,48,96]",
            r"y_1\sim a b^{x_1}",
            vec![("a", 3.), ("b", 2.)],
        ),
        (
            "[3,12,27,48,75]",
            r"y_1\sim a x_1^b",
            vec![("a", 3.), ("b", 2.)],
        ),
    ] {
        let y = format!("y_1={ys}");
        let mut sources = vec!["x_1=[1,2,3,4,5]", y.as_str(), model];
        sources.extend(params.iter().map(|(p, _)| *p));
        if let Some(out) = a.scene(&sources) {
            let r = &out["rows"][2];
            if !r["error"].is_null()
                || r["regression"]["r_squared"]
                    .as_f64()
                    .is_none_or(|v| v < 0.99999)
            {
                a.failures.push(format!("{model}: {r}"));
            }
            for (i, (p, n)) in params.iter().enumerate() {
                let value = &out["rows"][i + 3]["value"];
                if value["value"].as_f64().is_none_or(|v| (v - n).abs() > 1e-4) {
                    a.failures.push(format!("{model}, {p}: {value}"));
                }
            }
        }
    }
    for (s, field) in [
        (r"\operatorname{histogram}([1,5,5,10])", "data_plot"),
        (r"\operatorname{dotplot}([1,5,5,10])", "data_plot"),
        (r"\operatorname{boxplot}([1,5,5,10])", "data_plot"),
        (r"\operatorname{normaldist}(0,1)", "segments"),
        (r"\operatorname{binomialdist}(10,0.3)", "points"),
        (r"\operatorname{poissondist}(5)", "points"),
        (r"\operatorname{geodist}(0.7)", "points"),
    ] {
        if let Some(out) = a.scene(&[s]) {
            let r = &out["rows"][0];
            let g = &r["graph"][field];
            if !r["error"].is_null() || g.is_null() || g.as_array().is_some_and(|v| v.is_empty()) {
                a.failures.push(format!("{s}: {r}"));
            }
        }
    }
    a.finish();
}

/// `f(r,c) for r=R; c=C` builds a matrix, and names bound by a function or a
/// comprehension shadow the imaginary unit. Both appear in Desmos graphs that
/// build neural networks out of matrices (`W=X(n,1)random() for r=[1...n]; c=[1]`).
#[test]
fn matrix_comprehensions_and_parameters_named_i() {
    let mut a = Audit::default();
    let rows = [
        "n=3",
        "W=r+10c for r=[1...n]; c=[1,2]",
        "V=1 for r=[1,2]; c=[1]",
        "W V",
        "T(M)=tanh(M[r;c]) for r=[1...count(rows(M))]; c=[1...count(columns(M))]",
        "T(W)[3;2]",
        "A(p)=p[r] for r=[1...3]; c=[1]",
        "A([4,5,6])",
        "R=random() for r=[1...n]; c=[1...n]",
        "X(i,o)=sqrt(6/(i+o))",
        "X(2,1)",
        "[i^2 for i=[1,2]]",
        "3+4i",
    ];
    if let Some(out) = a.scene(&rows) {
        let value = |k: usize| out["rows"][k]["value"].clone();
        for (k, row) in out["rows"].as_array().unwrap().iter().enumerate() {
            if !row["error"].is_null() {
                a.failures.push(format!("{}: {}", rows[k], row["error"]));
            }
        }
        let expect = |a: &mut Audit, k: usize, expected: Value| {
            if value(k) != expected {
                a.failures.push(format!(
                    "{}: expected {expected}, got {}",
                    rows[k],
                    value(k)
                ));
            }
        };
        expect(
            &mut a,
            1,
            json!({"type":"matrix","value":[[11.,21.],[12.,22.],[13.,23.]]}),
        );
        expect(
            &mut a,
            3,
            json!({"type":"matrix","value":[[32.],[34.],[36.]]}),
        );
        expect(&mut a, 5, json!({"type":"number","value":23f64.tanh()}));
        expect(&mut a, 7, json!({"type":"matrix","value":[[4.],[5.],[6.]]}));
        expect(&mut a, 10, json!({"type":"number","value":2f64.sqrt()}));
        expect(
            &mut a,
            11,
            json!({"type":"list","value":[{"type":"number","value":1.},{"type":"number","value":4.}]}),
        );
        expect(&mut a, 12, json!({"type":"complex","value":[3.,4.]}));
        let draws: Vec<f64> = value(8)["value"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|row| row.as_array().cloned().unwrap_or_default())
            .filter_map(|v| v.as_f64())
            .collect();
        let distinct = draws
            .iter()
            .map(|v| v.to_bits())
            .collect::<std::collections::HashSet<_>>();
        if draws.len() != 9 || distinct.len() != 9 {
            a.failures.push(format!(
                "random() should draw anew in every cell: {draws:?}"
            ));
        }
    }
    a.finish();
}

/// Values observed in the Desmos calculator: indices round down and are undefined
/// out of range, and a 1×1 matrix is a number wherever a matrix operation does not
/// apply. Desmos graphs rely on both: a network's 1×1 output is added to a bias, and
/// `10(x+1)+1` lands on 1.9999999999999996 when it indexes a matrix.
#[test]
fn desmos_index_rounding_and_one_by_one_matrices() {
    let mut a = Audit::default();
    let n = |v: f64| json!({"type":"number","value":v});
    let undefined = json!({"type":"undefined"});
    let cases: Vec<(&str, Value)> = vec![
        (
            "L=[10,20,30]",
            json!({"type":"list","value":[n(10.),n(20.),n(30.)]}),
        ),
        ("L[1.5]", n(10.)),
        ("L[1.9999999999999996]", n(10.)),
        ("L[2.6]", n(20.)),
        ("L[3.9]", n(30.)),
        ("L[0.5]", undefined.clone()),
        (
            "L[[1.5,5,0]]",
            json!({"type":"list","value":[n(10.),undefined.clone(),undefined.clone()]}),
        ),
        (
            "M=r+10c for r=[1,2]; c=[1,2]",
            json!({"type":"matrix","value":[[11.,21.],[12.,22.]]}),
        ),
        ("M[1.9999999999999996;1]", n(11.)),
        ("M[2.9;2.1]", n(22.)),
        ("M[3;1]", undefined.clone()),
        ("M[0.5;1]", undefined.clone()),
        (
            "M[[1.5,2];1]",
            json!({"type":"matrix","value":[[11.],[12.]]}),
        ),
        (
            "O=r for r=[1]; c=[1]",
            json!({"type":"matrix","value":[[1.]]}),
        ),
        ("O+5", n(6.)),
        ("O-5", n(-4.)),
        ("2/O", n(2.)),
        ("O^2", json!({"type":"matrix","value":[[1.]]})),
        ("5O", json!({"type":"matrix","value":[[5.]]})),
        ("O/2", json!({"type":"matrix","value":[[0.5]]})),
        ("OO", json!({"type":"matrix","value":[[1.]]})),
        (
            "O M",
            json!({"type":"matrix","value":[[11.,21.],[12.,22.]]}),
        ),
        ("|O|", n(1.)),
        ("sqrt(O)", n(1.)),
        ("max(O,2)", n(2.)),
        ("{O<3:1,0}", n(1.)),
        ("[O,2]", json!({"type":"list","value":[n(1.),n(2.)]})),
        ("O-[1,2]", json!({"type":"list","value":[n(0.),n(-1.)]})),
        ("(O,2)", json!({"type":"point","value":[1.,2.]})),
    ];
    let sources: Vec<&str> = cases.iter().map(|(s, _)| *s).chain(["M+5"]).collect();
    if let Some(out) = a.scene(&sources) {
        for (k, (source, expected)) in cases.iter().enumerate() {
            let row = &out["rows"][k];
            if !row["error"].is_null() || &row["value"] != expected {
                a.failures.push(format!(
                    "{source}: expected {expected}, got {} {}",
                    row["value"], row["error"]
                ));
            }
        }
        if out["rows"][cases.len()]["error"].is_null() {
            a.failures.push(
                "M+5: adding a number to a 2×2 matrix should be an error, as in Desmos".into(),
            );
        }
    }
    a.finish();
}
