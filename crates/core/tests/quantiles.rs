use locus_core::{
    expression::{Context, evaluate},
    statistics::{self, Distribution},
};

fn number(source: &str) -> f64 {
    evaluate(source, &Context::default())
        .expect(source)
        .as_number()
        .expect("numeric expression")
}

#[test]
fn distribution_numerical_regressions() {
    // The reflected upper-tail interval must retain the same mass as its lower-tail counterpart.
    let upper = number("normaldist(0,1).cdf(9,10)");
    let lower = number("normaldist(0,1).cdf(-10,-9)");
    assert!(
        upper > 0.0 && (upper / lower - 1.0).abs() < 1e-10,
        "{upper:e} vs {lower:e}"
    );

    assert_eq!(number("poissondist(1000).logpdf(0)"), -1000.0);
    assert_eq!(number("geodist(0.3).inversecdf(1e-20)"), 1.0);
    assert_eq!(number("geodist(1).inversecdf(1)"), 1.0);
    assert_eq!(number("binomialdist(10,0).inversecdf(1)"), 0.0);

    let beta_quantile = statistics::inverse_cdf(
        Distribution::Beta {
            alpha: 1.0,
            beta: 1.0,
        },
        1e-100,
    )
    .unwrap();
    assert!(
        (beta_quantile / 1e-100 - 1.0).abs() < 1e-12,
        "{beta_quantile:e}"
    );
    assert_eq!(
        statistics::inverse_cdf(
            Distribution::StudentT {
                degrees_freedom: 1.0,
                shift: 0.0,
                scale: 1.0
            },
            0.5,
        )
        .unwrap(),
        0.0,
    );

    let wide_normal = number("normaldist(0,1e308).pdf(0)");
    assert!(wide_normal > 0.0 && (wide_normal / 3.989422804014327e-309 - 1.0).abs() < 1e-3);
    let standardized = statistics::cdf(
        Distribution::Normal {
            mean: -1e308,
            std_dev: 1e308,
        },
        1e308,
    )
    .unwrap();
    assert!(
        (standardized - 0.9772498680518208).abs() < 1e-12,
        "{standardized}"
    );

    let lognormal_density = statistics::pdf(
        Distribution::LogNormal {
            mean_log: 0.0,
            std_dev_log: 700.0,
        },
        1e308,
    )
    .unwrap();
    assert!(
        lognormal_density > 0.0 && (lognormal_density / 3.4e-312 - 1.0).abs() < 0.1,
        "{lognormal_density:e}"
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
        1.0,
    );

    assert_eq!(number("uniformdist(1e308,1.1e308).mean"), 1.05e308);
    assert_eq!(number("normaldist(0,1e308).mean"), 0.0);
    assert_eq!(number("normaldist(0,1e-200).stdev"), 1e-200);
}
