use crate::{data_visualization as viz, inference, nonlinear, regression, statistics as stats};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case")]
pub enum StatisticsRequest {
    Summary {
        values: Vec<f64>,
    },
    Histogram {
        values: Vec<f64>,
        bins: usize,
    },
    HistogramPlot {
        values: Vec<f64>,
        #[serde(default = "default_bin_width")]
        bin_width: f64,
        #[serde(default)]
        alignment: viz::BinAlignment,
        #[serde(default)]
        height: viz::HistogramHeight,
    },
    DotPlot {
        values: Vec<f64>,
        #[serde(default = "default_bin_width")]
        bin_width: f64,
        #[serde(default)]
        position: viz::DotPosition,
    },
    BoxPlot {
        values: Vec<f64>,
        #[serde(default = "default_offset")]
        vertical_offset: f64,
        #[serde(default = "default_height")]
        box_height: f64,
        #[serde(default)]
        exclude_outliers: bool,
    },
    FiveNumberSummary {
        values: Vec<f64>,
    },
    MeanAbsoluteDeviation {
        values: Vec<f64>,
    },
    Spearman {
        x: Vec<f64>,
        y: Vec<f64>,
    },
    Covariance {
        x: Vec<f64>,
        y: Vec<f64>,
        #[serde(default)]
        sample: bool,
    },
    Correlation {
        x: Vec<f64>,
        y: Vec<f64>,
    },
    Distribution {
        distribution: stats::Distribution,
        function: DistributionFunction,
        value: f64,
    },
    DistributionSummary {
        distribution: stats::Distribution,
    },
    DistributionProbability {
        distribution: stats::Distribution,
        region: CumulativeRegion,
        #[serde(default)]
        lower: Option<f64>,
        #[serde(default)]
        upper: Option<f64>,
    },
    DiscreteDistribution {
        distribution: stats::DiscreteDistribution,
        function: DistributionFunction,
        value: f64,
    },
    DiscreteProbability {
        distribution: stats::DiscreteDistribution,
        region: CumulativeRegion,
        #[serde(default)]
        lower: Option<f64>,
        #[serde(default)]
        upper: Option<f64>,
    },
    Regression {
        model: regression::RegressionModel,
        x: Vec<f64>,
        y: Vec<f64>,
        #[serde(default)]
        log_mode: bool,
    },
    NonlinearRegression {
        expression: String,
        x: Vec<f64>,
        y: Vec<f64>,
        initial: Vec<nonlinear::NonlinearParameter>,
    },
    NonlinearRegressionWithOptions {
        expression: String,
        x: Vec<f64>,
        y: Vec<f64>,
        initial: Vec<nonlinear::NonlinearParameter>,
        options: nonlinear::NonlinearFitOptions,
    },
    ZTest {
        values: Vec<f64>,
        null_mean: f64,
        population_sd: f64,
        level: f64,
        tail: inference::Tail,
    },
    ZTestSummary {
        n: usize,
        mean: f64,
        null_mean: f64,
        population_sd: f64,
        level: f64,
        tail: inference::Tail,
    },
    TwoSampleZTest {
        a: Vec<f64>,
        b: Vec<f64>,
        sigma_a: f64,
        sigma_b: f64,
        level: f64,
        tail: inference::Tail,
    },
    TwoSampleZTestSummary {
        n_a: usize,
        mean_a: f64,
        sigma_a: f64,
        n_b: usize,
        mean_b: f64,
        sigma_b: f64,
        level: f64,
        tail: inference::Tail,
    },
    TTest {
        values: Vec<f64>,
        null_mean: f64,
        level: f64,
        tail: inference::Tail,
    },
    TTestSummary {
        n: usize,
        mean: f64,
        sample_sd: f64,
        null_mean: f64,
        level: f64,
        tail: inference::Tail,
    },
    WelchTTest {
        a: Vec<f64>,
        b: Vec<f64>,
        level: f64,
        tail: inference::Tail,
    },
    WelchTTestSummary {
        n_a: usize,
        mean_a: f64,
        sample_sd_a: f64,
        n_b: usize,
        mean_b: f64,
        sample_sd_b: f64,
        level: f64,
        tail: inference::Tail,
    },
    ProportionZTest {
        successes: u64,
        n: u64,
        null_p: f64,
        level: f64,
        tail: inference::Tail,
    },
    TwoProportionZTest {
        successes_a: u64,
        n_a: u64,
        successes_b: u64,
        n_b: u64,
        level: f64,
        tail: inference::Tail,
    },
    ChiSquareGof {
        observed: Vec<f64>,
        expected: Option<Vec<f64>>,
        #[serde(default)]
        fitted_parameters: usize,
    },
    ChiSquareIndependence {
        observed: Vec<f64>,
        rows: usize,
        columns: usize,
    },
    RegressionSlopeTTest {
        x: Vec<f64>,
        y: Vec<f64>,
        null_slope: f64,
        level: f64,
        tail: inference::Tail,
    },
    RandomUniform {
        seed: u64,
        count: usize,
    },
    RandomSample {
        seed: u64,
        distribution: stats::Distribution,
        count: usize,
    },
    RandomList {
        seed: u64,
        values: Vec<f64>,
        count: usize,
    },
    Shuffle {
        seed: u64,
        values: Vec<f64>,
    },
}
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DistributionFunction {
    Pdf,
    Cdf,
    InverseCdf,
}
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CumulativeRegion {
    Left,
    Right,
    Inner,
    Outer,
}
impl StatisticsRequest {
    pub fn execute(self) -> Result<serde_json::Value, String> {
        self.execute_to(serde_json::value::Serializer)
    }
    pub(crate) fn execute_to<S: serde::Serializer>(self, serializer: S) -> Result<S::Ok, String> {
        macro_rules! emit {
            ($value:expr $(,)?) => {{
                let value = $value;
                crate::finite::validate(&value)?;
                value.serialize(serializer).map_err(|e| e.to_string())
            }};
        }
        use StatisticsRequest::*;
        let result =
            match self {
                Summary { values } => emit!(stats::summarize(&values).map_err(err)?),
                Histogram { values, bins } => emit!(stats::histogram(&values, bins).map_err(err)?),
                HistogramPlot {
                    values,
                    bin_width,
                    alignment,
                    height,
                } => emit!(viz::histogram(&values, bin_width, alignment, height).map_err(err)?),
                DotPlot {
                    values,
                    bin_width,
                    position,
                } => emit!(viz::dotplot(&values, bin_width, position).map_err(err)?),
                BoxPlot {
                    values,
                    vertical_offset,
                    box_height,
                    exclude_outliers,
                } => emit!(
                    viz::boxplot(&values, vertical_offset, box_height, exclude_outliers)
                        .map_err(err)?,
                ),
                FiveNumberSummary { values } => {
                    emit!(viz::five_number_summary(&values).map_err(err)?)
                }
                MeanAbsoluteDeviation { values } => {
                    emit!(stats::mean_absolute_deviation(&values).map_err(err)?)
                }
                Spearman { x, y } => emit!(stats::spearman_correlation(&x, &y).map_err(err)?),
                Covariance { x, y, sample } => {
                    emit!(stats::covariance(&x, &y, sample).map_err(err)?)
                }
                Correlation { x, y } => emit!(stats::correlation(&x, &y).map_err(err)?),
                Distribution {
                    distribution,
                    function,
                    value,
                } => emit!(apply_dist(distribution, function, value).map_err(err)?),
                DistributionSummary { distribution } => {
                    emit!(stats::distribution_summary(distribution).map_err(err)?)
                }
                DistributionProbability {
                    distribution,
                    region,
                    lower,
                    upper,
                } => emit!(probability_region(distribution, region, lower, upper).map_err(err)?),
                DiscreteDistribution {
                    distribution,
                    function,
                    value,
                } => {
                    let r = match function {
                        DistributionFunction::Pdf => distribution.pdf(value),
                        DistributionFunction::Cdf => distribution.cdf(value),
                        DistributionFunction::InverseCdf => distribution.inverse_cdf(value),
                    };
                    emit!(r.map_err(err)?)
                }
                DiscreteProbability {
                    distribution,
                    region,
                    lower,
                    upper,
                } => emit!(discrete_probability_region(
                    &distribution,
                    region,
                    lower,
                    upper,
                )?),
                Regression {
                    model,
                    x,
                    y,
                    log_mode,
                } => emit!(regression::fit_with_log_mode(model, &x, &y, log_mode).map_err(err)?),
                NonlinearRegression {
                    expression,
                    x,
                    y,
                    initial,
                } => emit!(nonlinear::fit_nonlinear(&expression, &x, &y, &initial).map_err(err)?),
                NonlinearRegressionWithOptions {
                    expression,
                    x,
                    y,
                    initial,
                    options,
                } => emit!(
                    nonlinear::fit_nonlinear_with_options(&expression, &x, &y, &initial, &options)
                        .map_err(err)?,
                ),
                ZTest {
                    values,
                    null_mean,
                    population_sd,
                    level,
                    tail,
                } => emit!(
                    inference::z_test(&values, null_mean, population_sd, level, tail)
                        .map_err(err)?,
                ),
                ZTestSummary {
                    n,
                    mean,
                    null_mean,
                    population_sd,
                    level,
                    tail,
                } => emit!(
                    inference::z_test_summary(n, mean, null_mean, population_sd, level, tail)
                        .map_err(err)?,
                ),
                TwoSampleZTest {
                    a,
                    b,
                    sigma_a,
                    sigma_b,
                    level,
                    tail,
                } => emit!(
                    inference::two_sample_z_test(&a, &b, sigma_a, sigma_b, level, tail)
                        .map_err(err)?,
                ),
                TwoSampleZTestSummary {
                    n_a,
                    mean_a,
                    sigma_a,
                    n_b,
                    mean_b,
                    sigma_b,
                    level,
                    tail,
                } => emit!(
                    inference::two_sample_z_test_summary(
                        inference::KnownSdSummary {
                            count: n_a,
                            mean: mean_a,
                            population_sd: sigma_a,
                        },
                        inference::KnownSdSummary {
                            count: n_b,
                            mean: mean_b,
                            population_sd: sigma_b,
                        },
                        level,
                        tail,
                    )
                    .map_err(err)?,
                ),
                TTest {
                    values,
                    null_mean,
                    level,
                    tail,
                } => emit!(inference::t_test(&values, null_mean, level, tail).map_err(err)?),
                TTestSummary {
                    n,
                    mean,
                    sample_sd,
                    null_mean,
                    level,
                    tail,
                } => emit!(
                    inference::t_test_summary(n, mean, sample_sd, null_mean, level, tail)
                        .map_err(err)?,
                ),
                WelchTTest { a, b, level, tail } => {
                    emit!(inference::welch_t_test(&a, &b, level, tail).map_err(err)?)
                }
                WelchTTestSummary {
                    n_a,
                    mean_a,
                    sample_sd_a,
                    n_b,
                    mean_b,
                    sample_sd_b,
                    level,
                    tail,
                } => emit!(
                    inference::welch_t_test_summary(
                        inference::SampleSummary {
                            count: n_a,
                            mean: mean_a,
                            sample_sd: sample_sd_a,
                        },
                        inference::SampleSummary {
                            count: n_b,
                            mean: mean_b,
                            sample_sd: sample_sd_b,
                        },
                        level,
                        tail,
                    )
                    .map_err(err)?,
                ),
                ProportionZTest {
                    successes,
                    n,
                    null_p,
                    level,
                    tail,
                } => emit!(
                    inference::proportion_z_test(successes, n, null_p, level, tail).map_err(err)?,
                ),
                TwoProportionZTest {
                    successes_a,
                    n_a,
                    successes_b,
                    n_b,
                    level,
                    tail,
                } => emit!(
                    inference::two_proportion_z_test(
                        successes_a,
                        n_a,
                        successes_b,
                        n_b,
                        level,
                        tail
                    )
                    .map_err(err)?,
                ),
                ChiSquareGof {
                    observed,
                    expected,
                    fitted_parameters,
                } => emit!(
                    inference::chi_square_gof(&observed, expected.as_deref(), fitted_parameters)
                        .map_err(err)?,
                ),
                ChiSquareIndependence {
                    observed,
                    rows,
                    columns,
                } => {
                    emit!(
                        inference::chi_square_independence(&observed, rows, columns)
                            .map_err(err)?
                    )
                }
                RegressionSlopeTTest {
                    x,
                    y,
                    null_slope,
                    level,
                    tail,
                } => emit!(
                    inference::regression_slope_t_test(&x, &y, null_slope, level, tail)
                        .map_err(err)?,
                ),
                RandomUniform { seed, count } => {
                    let mut rng = stats::SeededRng::new(seed);
                    emit!(rng.random_values(count).map_err(err)?)
                }
                RandomSample {
                    seed,
                    distribution,
                    count,
                } => {
                    let mut rng = stats::SeededRng::new(seed);
                    emit!(rng.sample_many(distribution, count).map_err(err)?)
                }
                RandomList {
                    seed,
                    values,
                    count,
                } => {
                    let mut rng = stats::SeededRng::new(seed);
                    emit!(rng.sample_list(&values, count).map_err(err)?)
                }
                Shuffle { seed, mut values } => {
                    let mut rng = stats::SeededRng::new(seed);
                    rng.shuffle(&mut values).map_err(err)?;
                    emit!(values)
                }
            }
            .map_err(|e| e.to_string())?;
        Ok(result)
    }
}
fn probability_region(
    distribution: stats::Distribution,
    region: CumulativeRegion,
    lower: Option<f64>,
    upper: Option<f64>,
) -> Result<f64, String> {
    let bound = |value: Option<f64>| -> Result<f64, String> {
        value
            .filter(|value| value.is_finite())
            .ok_or_else(|| "probability region requires finite bounds".into())
    };
    let is_discrete = matches!(
        distribution,
        stats::Distribution::Binomial { .. }
            | stats::Distribution::Poisson { .. }
            | stats::Distribution::Geometric { .. }
            | stats::Distribution::NegativeBinomial { .. }
    );
    match region {
        CumulativeRegion::Left => {
            let upper = bound(upper)?;
            stats::cdf(
                distribution,
                if is_discrete { upper.floor() } else { upper },
            )
            .map(|value| value.clamp(0.0, 1.0))
            .map_err(err)
        }
        CumulativeRegion::Right => {
            let lower = bound(lower)?;
            let threshold = if is_discrete {
                lower.ceil() - 1.0
            } else {
                lower
            };
            stats::survival_function(distribution, threshold)
                .map(|value| value.clamp(0.0, 1.0))
                .map_err(err)
        }
        CumulativeRegion::Inner | CumulativeRegion::Outer => {
            let a = bound(lower)?;
            let b = bound(upper)?;
            let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
            if is_discrete {
                let first = lo.ceil();
                let last = hi.floor();
                if first > last {
                    return Ok(if region == CumulativeRegion::Inner {
                        0.0
                    } else {
                        1.0
                    });
                }
                let before = first - 1.0;
                let cdf_before = stats::cdf(distribution, before).map_err(err)?;
                let cdf_last = stats::cdf(distribution, last).map_err(err)?;
                let sf_before = stats::survival_function(distribution, before).map_err(err)?;
                let sf_last = stats::survival_function(distribution, last).map_err(err)?;
                let inside = if cdf_last <= 0.5 {
                    cdf_last - cdf_before
                } else if sf_before <= 0.5 {
                    sf_before - sf_last
                } else {
                    (cdf_last - cdf_before).max(sf_before - sf_last)
                }
                .clamp(0.0, 1.0);
                return Ok(match region {
                    CumulativeRegion::Inner => inside,
                    CumulativeRegion::Outer => (cdf_before + sf_last).clamp(0.0, 1.0),
                    _ => unreachable!(),
                });
            }
            let cdf_lo = stats::cdf(distribution, lo).map_err(err)?;
            let cdf_hi = stats::cdf(distribution, hi).map_err(err)?;
            let sf_lo = stats::survival_function(distribution, lo).map_err(err)?;
            let sf_hi = stats::survival_function(distribution, hi).map_err(err)?;
            let inside = if cdf_hi <= 0.5 {
                cdf_hi - cdf_lo
            } else if sf_lo <= 0.5 {
                sf_lo - sf_hi
            } else {
                (cdf_hi - cdf_lo).max(sf_lo - sf_hi)
            }
            .clamp(0.0, 1.0);
            Ok(match region {
                CumulativeRegion::Inner => inside,
                CumulativeRegion::Outer => (cdf_lo + sf_hi).clamp(0.0, 1.0),
                _ => unreachable!(),
            })
        }
    }
}

fn discrete_probability_region(
    distribution: &stats::DiscreteDistribution,
    region: CumulativeRegion,
    lower: Option<f64>,
    upper: Option<f64>,
) -> Result<f64, String> {
    let bound = |value: Option<f64>| -> Result<f64, String> {
        value
            .filter(|value| value.is_finite())
            .ok_or_else(|| "probability region requires finite bounds".into())
    };
    let (lo, hi) = match region {
        CumulativeRegion::Left => (None, Some(bound(upper)?)),
        CumulativeRegion::Right => (Some(bound(lower)?), None),
        CumulativeRegion::Inner | CumulativeRegion::Outer => {
            let a = bound(lower)?;
            let b = bound(upper)?;
            (Some(a.min(b)), Some(a.max(b)))
        }
    };
    let weights = distribution.normalized_weights().map_err(err)?;
    let probabilities = distribution
        .values
        .iter()
        .zip(&weights)
        .map(|(value, weight)| {
            let is_inside = lo.is_none_or(|lo| *value >= lo) && hi.is_none_or(|hi| *value <= hi);
            (is_inside, *weight)
        });
    Ok(probabilities
        .filter(|(inside, _)| *inside == (region != CumulativeRegion::Outer))
        .map(|(_, weight)| weight)
        .sum::<f64>()
        .clamp(0.0, 1.0))
}

fn apply_dist(d: stats::Distribution, f: DistributionFunction, x: f64) -> stats::StatsResult<f64> {
    match f {
        DistributionFunction::Pdf => stats::pdf(d, x),
        DistributionFunction::Cdf => stats::cdf(d, x),
        DistributionFunction::InverseCdf => stats::inverse_cdf(d, x),
    }
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn default_offset() -> f64 {
    1.0
}
fn default_height() -> f64 {
    1.0
}
fn default_bin_width() -> f64 {
    1.0
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tagged_request_and_finite_guard() {
        let r: StatisticsRequest =
            serde_json::from_str(r#"{"operation":"summary","values":[1,2,3]}"#).unwrap();
        assert_eq!(r.execute().unwrap()["mean"], 2.0);
        let r = StatisticsRequest::Distribution {
            distribution: stats::Distribution::Normal {
                mean: 0.0,
                std_dev: 1.0,
            },
            function: DistributionFunction::InverseCdf,
            value: 0.0,
        };
        assert!(r.execute().is_err());
        let defaults: StatisticsRequest =
            serde_json::from_str(r#"{"operation":"histogram_plot","values":[0.2,0.8]}"#).unwrap();
        let value = defaults.execute().unwrap();
        assert_eq!(value["alignment"], "centered");
        assert_eq!(value["height"], "count");
        assert_eq!(value["bin_width"], 1.0);
    }
    #[test]
    fn seeded_sampling_repeats() {
        let req = |seed| {
            StatisticsRequest::RandomUniform { seed, count: 4 }
                .execute()
                .unwrap()
        };
        assert_eq!(req(7), req(7));
    }
    #[test]
    fn cumulative_probability_regions_preserve_discrete_atoms_and_tails() {
        let normal = stats::Distribution::Normal {
            mean: 0.0,
            std_dev: 1.0,
        };
        let right_tail =
            probability_region(normal, CumulativeRegion::Right, Some(8.0), None).unwrap();
        assert!((right_tail - 6.22096057427178e-16).abs() < 1e-21);
        let central =
            probability_region(normal, CumulativeRegion::Inner, Some(-1.0), Some(1.0)).unwrap();
        assert!((central - 0.6826894921370859).abs() < 1e-7);

        let binomial = stats::Distribution::Binomial {
            trials: 2,
            probability: 0.5,
        };
        let atom =
            probability_region(binomial, CumulativeRegion::Inner, Some(1.0), Some(1.0)).unwrap();
        assert!((atom - 0.5).abs() < 1e-12);
        let far_left = stats::Distribution::Binomial {
            trials: 100,
            probability: 0.5,
        };
        let left_mass =
            probability_region(far_left, CumulativeRegion::Inner, Some(0.0), Some(1.0)).unwrap();
        assert!((left_mass / (101.0 / 2.0_f64.powi(100)) - 1.0).abs() < 1e-8);

        let custom = stats::DiscreteDistribution {
            values: vec![0.1, 0.2],
            weights: None,
        };
        assert!(
            (discrete_probability_region(&custom, CumulativeRegion::Inner, Some(0.2), Some(0.2),)
                .unwrap()
                - 0.5)
                .abs()
                < 1e-12
        );
    }
}
