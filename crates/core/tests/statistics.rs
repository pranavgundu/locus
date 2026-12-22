use locus_core::{
    expression::{Context, evaluate},
    inference::{self, Tail},
    regression::{self, RegressionModel},
    statistics::{self, Distribution},
};

fn number(source: &str) -> f64 {
    evaluate(source, &Context::default())
        .expect(source)
        .as_number()
        .expect("numeric expression")
}

#[test]
fn sample_population_and_moore_mccabe_expression_goldens() {
    assert!((number("var([1,2,3])") - 1.0).abs() < 1e-12);
    assert!((number("varp([1,2,3])") - 2.0 / 3.0).abs() < 1e-12);
    assert!((number("stdev([1,2,3])") - 1.0).abs() < 1e-12);
    assert!((number("stdevp([1,2,3])") - (2.0_f64 / 3.0).sqrt()).abs() < 1e-12);
    assert!((number("quartile([1,2,3,4,5,6],1)") - 2.0).abs() < 1e-12);
    assert!((number("quartile([1,2,3,4,5,6],3)") - 5.0).abs() < 1e-12);
}

#[test]
fn distribution_density_cdf_and_quantile_goldens() {
    let normal = Distribution::Normal {
        mean: 0.0,
        std_dev: 1.0,
    };
    assert!((statistics::pdf(normal, 0.0).unwrap() - 0.3989422804014327).abs() < 1e-14);
    assert!((statistics::cdf(normal, 1.959963984540054).unwrap() - 0.975).abs() < 2e-7);
    assert!((statistics::inverse_cdf(normal, 0.975).unwrap() - 1.959963984540054).abs() < 1e-7);

    let poisson = Distribution::Poisson { lambda: 2.0 };
    assert!((statistics::pdf(poisson, 3.0).unwrap() - 0.18044704431548356).abs() < 1e-14);
    assert!((statistics::cdf(poisson, 2.0).unwrap() - 0.6766764161830635).abs() < 1e-14);
    let large_poisson = Distribution::Poisson { lambda: 1000.0 };
    assert!(
        (statistics::cdf(large_poisson, 1000.0).unwrap() - 0.508_409_367_168_506).abs() < 2e-12
    );
    assert!((statistics::pdf(large_poisson, 1000.0).unwrap() - 0.0126146).abs() < 5e-6);

    let binomial = Distribution::Binomial {
        trials: 10,
        probability: 0.3,
    };
    assert!((statistics::pdf(binomial, 3.0).unwrap() - 0.266827932).abs() < 1e-9);
    assert!((statistics::cdf(binomial, 3.0).unwrap() - 0.6496107184).abs() < 1e-9);
    assert_eq!(statistics::inverse_cdf(binomial, 0.5).unwrap(), 3.0);

    let high_p = Distribution::Binomial {
        trials: 1000,
        probability: 0.99,
    };
    assert!((statistics::cdf(high_p, 990.0).unwrap() - 0.542_699_407_825_110_3).abs() < 2e-12);
    assert_eq!(
        statistics::cdf(
            Distribution::Binomial {
                trials: 1,
                probability: 0.75,
            },
            1.0,
        )
        .unwrap(),
        1.0
    );
    assert!(
        (statistics::cdf(
            Distribution::Binomial {
                trials: 1,
                probability: 0.75,
            },
            0.0,
        )
        .unwrap()
            - 0.25)
            .abs()
            < 1e-12
    );
}

#[test]
fn probability_and_statistics_regressions() {
    let eval = |s: &str| number(s);
    let interval = eval("normaldist(0,1).cdf(9,10)");
    assert!(
        (interval / 1.12858840595384e-19 - 1.0).abs() < 1e-3,
        "{interval:e}"
    );
    assert_eq!(eval("poissondist(1000).logpdf(0)"), -1000.0);
    assert_eq!(eval("geodist(0.3).inversecdf(1e-20)"), 1.0);
    assert_eq!(eval("geodist(1).inversecdf(1)"), 1.0);
    assert_eq!(eval("binomialdist(10,0).inversecdf(1)"), 0.0);
    assert!(
        (statistics::inverse_cdf(
            Distribution::Beta {
                alpha: 1.0,
                beta: 1.0
            },
            1e-100
        )
        .unwrap()
            / 1e-100
            - 1.0)
            .abs()
            < 1e-10
    );
    assert_eq!(
        statistics::inverse_cdf(
            Distribution::StudentT {
                degrees_freedom: 1.0,
                shift: 0.0,
                scale: 1.0
            },
            0.5
        )
        .unwrap(),
        0.0
    );
    assert!((eval("normaldist(0,1e308).pdf(0)") / 3.989422804014327e-309 - 1.0).abs() < 1e-3);
    assert!(
        (statistics::cdf(
            Distribution::Normal {
                mean: -1e308,
                std_dev: 1e308
            },
            1e308
        )
        .unwrap()
            - 0.9772498680518208)
            .abs()
            < 1e-12
    );
    assert!(
        statistics::pdf(
            Distribution::LogNormal {
                mean_log: 0.0,
                std_dev_log: 700.0
            },
            1e308
        )
        .unwrap()
            > 0.0
    );
    assert_eq!(
        statistics::cdf(
            Distribution::Gamma {
                shape: 2.0,
                rate: 1e308
            },
            2.0
        )
        .unwrap(),
        1.0
    );
    assert_eq!(eval("uniformdist(1e308,1.1e308).mean"), 1.05e308);
    assert_eq!(eval("normaldist(0,1e-200).stdev"), 1e-200);
    assert!(
        (statistics::correlation(
            &[1e308, 9.999999999999998e307, 9.999999999999996e307],
            &[3.0, 2.0, 1.0]
        )
        .unwrap()
            - 1.0)
            .abs()
            < 1e-12
    );
}

#[test]
fn confidence_intervals_tails_and_regression_slope_goldens() {
    let z = inference::z_test(&[2.0, 4.0, 6.0], 0.0, 2.0, 0.95, Tail::Both).unwrap();
    assert!((z.score - 3.4641016151377544).abs() < 1e-12);
    assert!((z.standard_error - 2.0 / 3.0_f64.sqrt()).abs() < 1e-12);
    assert!((z.p_value - 0.0005320055).abs() < 2e-7);
    let right = inference::z_test(&[2.0, 4.0, 6.0], 0.0, 2.0, 0.95, Tail::Right).unwrap();
    assert_eq!(right.p_value, right.p_right);
    assert!(right.confidence_interval.unwrap().lower < right.estimate);
    let extreme_z = inference::z_test_summary(1, 8.0, 0.0, 1.0, 0.95, Tail::Right).unwrap();
    assert!((extreme_z.p_right / 6.22096057427178e-16 - 1.0).abs() < 0.02);
    let extreme_chi = statistics::survival_function(
        Distribution::ChiSquare {
            degrees_freedom: 2.0,
        },
        80.0,
    )
    .unwrap();
    assert!((extreme_chi / (-40.0_f64).exp() - 1.0).abs() < 1e-12);

    let t = inference::t_test(&[2.0, 4.0, 6.0], 0.0, 0.95, Tail::Both).unwrap();
    assert!((t.score - 3.4641016151377544).abs() < 1e-12);
    assert_eq!(t.degrees_freedom, Some(2.0));
    assert!((t.p_value - 0.0741799).abs() < 1e-6);

    let regression = regression::fit(
        RegressionModel::Linear,
        &[0.0, 1.0, 2.0, 3.0],
        &[1.0, 3.0, 5.0, 7.0],
    )
    .unwrap();
    assert_eq!(regression.coefficients, vec![1.0, 2.0]);
    assert_eq!(regression::predict(&regression, 4.0).unwrap(), 9.0);
    let slope = inference::regression_slope_t_test(
        &[0.0, 1.0, 2.0, 3.0, 4.0],
        &[1.0, 3.1, 4.9, 7.1, 8.9],
        0.0,
        0.95,
        Tail::Both,
    )
    .unwrap();
    assert!((slope.p_value - 1.2e-5).abs() < 2e-6);

    assert!((slope.standard_error - 0.0012_f64.sqrt()).abs() < 1e-12);
    let noisy = regression::fit(RegressionModel::Linear, &[0., 1., 2.], &[1., 2., 2.]).unwrap();
    assert!((noisy.r_squared - 0.75).abs() < 1e-12);
    assert!((noisy.correlation_r.unwrap() - 0.75_f64.sqrt()).abs() < 1e-12);
}

#[test]
fn gamma_and_factorial_goldens() {
    assert!((number("4.5!") - 52.34277778455352).abs() < 1e-10);
    assert!((number("ncr(10,3)") - 120.0).abs() < 1e-12);
    assert!((number("npr(21,21)") - 5.109094217170944e19).abs() < 1e5);
}

#[test]
fn quartiles_agree_everywhere() {
    for list in ["[1,2,3,4,5,6,7,8]", "[52,61,68,68,70,74,75,77,79,82,81,85]", "[3,1,2]", "[7]", "[1,2,3,4,100]"] {
        for (k, property) in [(1, "q1"), (2, "median"), (3, "q3"), (0, "min"), (4, "max")] {
            assert_eq!(number(&format!("quartile({list},{k})")), number(&format!("stats({list}).{property}")), "{list} {property}");
        }
        // The editor types a digit after a letter as a subscript.
        assert_eq!(number(&format!("stats({list}).q_1")), number(&format!("stats({list}).q1")));
        assert_eq!(number(&format!("stats({list}).q_3")), number(&format!("stats({list}).q3")));
    }
}
