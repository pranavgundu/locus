use crate::statistics::{
    Distribution, StatsError, StatsResult, cdf, inverse_cdf, summarize, survival_function,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub enum Tail {
    Left,
    #[default]
    Both,
    Right,
}
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ConfidenceInterval {
    pub level: f64,
    pub lower: f64,
    pub upper: f64,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InferenceResult {
    pub test: String,
    pub estimate: f64,
    pub standard_error: f64,
    pub score: f64,
    pub degrees_freedom: Option<f64>,
    pub p_left: f64,
    pub p_right: f64,
    pub p_two: f64,
    pub p_value: f64,
    pub confidence_interval: Option<ConfidenceInterval>,
    pub observations: usize,
    pub warnings: Vec<String>,
    #[serde(default)]
    pub tail: Tail,
    #[serde(default)]
    pub null_metadata: Option<NullMetadata>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NullMetadata {
    OneProportion {
        successes: u64,
        n: u64,
    },
    TwoProportion {
        successes_a: u64,
        n_a: u64,
        successes_b: u64,
        n_b: u64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SampleSummary {
    pub count: usize,
    pub mean: f64,
    pub sample_sd: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct KnownSdSummary {
    pub count: usize,
    pub mean: f64,
    pub population_sd: f64,
}

impl InferenceResult {
    pub fn with_null(&self, null: f64) -> StatsResult<Self> {
        self.with_null_impl(null, false)
    }

    /// Calculator compatibility: Desmos uses the observed (unpooled) standard
    /// error for a nonzero two-proportion difference null. Keep the explicit
    /// inference API's constrained-null score test available via `with_null`.
    pub fn with_calculator_null(&self, null: f64) -> StatsResult<Self> {
        self.with_null_impl(null, true)
    }

    fn with_null_impl(&self, null: f64, calculator: bool) -> StatsResult<Self> {
        if !null.is_finite() {
            return Err(StatsError::NonFiniteInput);
        }
        let (score, distribution) = match self.test.as_str() {
            "z" | "two_sample_z" | "regression_slope_t" | "welch_t" | "t" => {
                let distribution = if let Some(degrees_freedom) = self.degrees_freedom {
                    Distribution::StudentT {
                        degrees_freedom,
                        shift: 0.0,
                        scale: 1.0,
                    }
                } else {
                    Distribution::Normal {
                        mean: 0.0,
                        std_dev: 1.0,
                    }
                };
                ((self.estimate - null) / self.standard_error, distribution)
            }
            "one_proportion_z" => {
                let Some(NullMetadata::OneProportion { successes: _, n }) = &self.null_metadata
                else {
                    return Err(invalid("one-proportion test is missing null metadata"));
                };
                if !(0.0 < null && null < 1.0) {
                    return Err(invalid(
                        "proportion null must be strictly between zero and one",
                    ));
                }
                let se = (null * (1.0 - null) / *n as f64).sqrt();
                (
                    (self.estimate - null) / se,
                    Distribution::Normal {
                        mean: 0.0,
                        std_dev: 1.0,
                    },
                )
            }
            "two_proportion_z" => {
                let Some(NullMetadata::TwoProportion {
                    successes_a,
                    n_a,
                    successes_b,
                    n_b,
                }) = &self.null_metadata
                else {
                    return Err(invalid("two-proportion test is missing null metadata"));
                };
                let (p_a, p_b) =
                    constrained_two_proportion_mle(*successes_a, *n_a, *successes_b, *n_b, null)?;
                let se2 = if calculator && null != 0.0 {
                    self.standard_error * self.standard_error
                } else {
                    p_a * (1.0 - p_a) / *n_a as f64 + p_b * (1.0 - p_b) / *n_b as f64
                };
                if !se2.is_finite() || se2 <= 0.0 {
                    return Err(StatsError::ZeroVariance);
                }
                (
                    (self.estimate - null) / se2.sqrt(),
                    Distribution::Normal {
                        mean: 0.0,
                        std_dev: 1.0,
                    },
                )
            }
            _ => return Err(invalid("null adjustment is unsupported for this test")),
        };
        if !score.is_finite() {
            return Err(StatsError::NumericalFailure);
        }
        let (p_left, p_right, p_two) = tails(distribution, score)?;
        let mut result = self.clone();
        result.score = score;
        result.p_left = p_left;
        result.p_right = p_right;
        result.p_two = p_two;
        result.p_value = match result.tail {
            Tail::Left => p_left,
            Tail::Both => p_two,
            Tail::Right => p_right,
        };
        checked(result)
    }

    pub fn confidence_at(&self, level: f64) -> StatsResult<ConfidenceInterval> {
        validate_level(level)?;
        if self.confidence_interval.is_none() {
            return Err(invalid("this test has no confidence interval"));
        }
        let distribution = if let Some(degrees_freedom) = self.degrees_freedom {
            Distribution::StudentT {
                degrees_freedom,
                shift: 0.0,
                scale: 1.0,
            }
        } else {
            Distribution::Normal {
                mean: 0.0,
                std_dev: 1.0,
            }
        };
        let critical = inverse_cdf(distribution, 1.0 - (1.0 - level) / 2.0)?;
        let half_width = critical * self.standard_error;
        let (mut lower, mut upper) = (self.estimate - half_width, self.estimate + half_width);
        match self.test.as_str() {
            "one_proportion_z" => {
                lower = lower.max(0.0);
                upper = upper.min(1.0);
            }
            "two_proportion_z" => {
                lower = lower.max(-1.0);
                upper = upper.min(1.0);
            }
            _ => {}
        }
        if !lower.is_finite() || !upper.is_finite() {
            return Err(StatsError::NumericalFailure);
        }
        Ok(ConfidenceInterval {
            level,
            lower,
            upper,
        })
    }
}

fn constrained_two_proportion_mle(
    successes_a: u64,
    n_a: u64,
    successes_b: u64,
    n_b: u64,
    difference: f64,
) -> StatsResult<(f64, f64)> {
    if !difference.is_finite() || !(-1.0..=1.0).contains(&difference) {
        return Err(invalid("proportion difference null must be in [-1,1]"));
    }
    let lo = 0.0_f64.max(-difference);
    let hi = 1.0_f64.min(1.0 - difference);
    let likelihood_derivative = |p_b: f64| {
        let p_a = p_b + difference;
        let term = |count: u64, probability: f64, sign: f64| {
            if count == 0 {
                0.0
            } else if probability <= 0.0 {
                sign * f64::INFINITY
            } else {
                sign * count as f64 / probability
            }
        };
        term(successes_a, p_a, 1.0)
            + term(n_a - successes_a, 1.0 - p_a, -1.0)
            + term(successes_b, p_b, 1.0)
            + term(n_b - successes_b, 1.0 - p_b, -1.0)
    };
    let mut lower = lo;
    let mut upper = hi;
    let left_derivative = likelihood_derivative(lower);
    let right_derivative = likelihood_derivative(upper);
    let p_b = if left_derivative <= 0.0 {
        lower
    } else if right_derivative >= 0.0 {
        upper
    } else {
        for _ in 0..100 {
            let middle = lower / 2.0 + upper / 2.0;
            if likelihood_derivative(middle) > 0.0 {
                lower = middle;
            } else {
                upper = middle;
            }
        }
        lower / 2.0 + upper / 2.0
    };
    let p_a = p_b + difference;
    Ok((p_a.clamp(0.0, 1.0), p_b.clamp(0.0, 1.0)))
}

pub fn z_test(
    data: &[f64],
    null_mean: f64,
    population_sd: f64,
    level: f64,
    tail: Tail,
) -> StatsResult<InferenceResult> {
    validate_level(level)?;
    if !null_mean.is_finite() || !population_sd.is_finite() || population_sd <= 0.0 {
        return Err(invalid(
            "null mean must be finite and population standard deviation positive",
        ));
    }
    let s = summarize(data)?;
    let se = population_sd / (s.count as f64).sqrt();
    let score = (s.mean - null_mean) / se;
    let dist = Distribution::Normal {
        mean: 0.0,
        std_dev: 1.0,
    };
    let (left, right, two) = tails(dist, score)?;
    let crit = inverse_cdf(dist, 1.0 - (1.0 - level) / 2.0)?;
    checked(make(
        "z",
        s.mean,
        se,
        score,
        None,
        left,
        right,
        two,
        tail,
        Some(ConfidenceInterval {
            level,
            lower: s.mean - crit * se,
            upper: s.mean + crit * se,
        }),
        s.count,
        Vec::new(),
    ))
}

pub fn z_test_summary(
    n: usize,
    mean: f64,
    null_mean: f64,
    population_sd: f64,
    level: f64,
    tail: Tail,
) -> StatsResult<InferenceResult> {
    if n == 0 {
        return Err(StatsError::EmptyData);
    }
    if !mean.is_finite() {
        return Err(StatsError::NonFiniteInput);
    }
    validate_level(level)?;
    if !null_mean.is_finite() || !population_sd.is_finite() || population_sd <= 0.0 {
        return Err(invalid(
            "invalid null mean or population standard deviation",
        ));
    }
    let se = population_sd / (n as f64).sqrt();
    let score = (mean - null_mean) / se;
    let d = Distribution::Normal {
        mean: 0.0,
        std_dev: 1.0,
    };
    let (l, r, t) = tails(d, score)?;
    let crit = inverse_cdf(d, 1.0 - (1.0 - level) / 2.0)?;
    checked(make(
        "z",
        mean,
        se,
        score,
        None,
        l,
        r,
        t,
        tail,
        Some(ConfidenceInterval {
            level,
            lower: mean - crit * se,
            upper: mean + crit * se,
        }),
        n,
        Vec::new(),
    ))
}
pub fn t_test_summary(
    n: usize,
    mean: f64,
    sample_sd: f64,
    null_mean: f64,
    level: f64,
    tail: Tail,
) -> StatsResult<InferenceResult> {
    if n < 2 {
        return Err(invalid("t test summary needs at least two observations"));
    }
    if !mean.is_finite() || !sample_sd.is_finite() || !null_mean.is_finite() || sample_sd <= 0.0 {
        return Err(invalid("invalid t test summary parameters"));
    }
    validate_level(level)?;
    let se = sample_sd / (n as f64).sqrt();
    let score = (mean - null_mean) / se;
    let dof = (n - 1) as f64;
    let d = Distribution::StudentT {
        degrees_freedom: dof,
        shift: 0.0,
        scale: 1.0,
    };
    let (l, r, t) = tails(d, score)?;
    let crit = inverse_cdf(d, 1.0 - (1.0 - level) / 2.0)?;
    checked(make(
        "t",
        mean,
        se,
        score,
        Some(dof),
        l,
        r,
        t,
        tail,
        Some(ConfidenceInterval {
            level,
            lower: mean - crit * se,
            upper: mean + crit * se,
        }),
        n,
        if n < 30 {
            vec!["small sample: check normality and outliers".into()]
        } else {
            Vec::new()
        },
    ))
}
pub fn t_test(
    data: &[f64],
    null_mean: f64,
    level: f64,
    tail: Tail,
) -> StatsResult<InferenceResult> {
    validate_level(level)?;
    if !null_mean.is_finite() {
        return Err(StatsError::NonFiniteInput);
    }
    let s = summarize(data)?;
    let sd = s
        .std_dev_sample
        .ok_or_else(|| invalid("one-sample t test needs at least two observations"))?;
    if sd == 0.0 {
        return Err(StatsError::ZeroVariance);
    }
    let dof = (s.count - 1) as f64;
    let se = sd / (s.count as f64).sqrt();
    let score = (s.mean - null_mean) / se;
    let d = Distribution::StudentT {
        degrees_freedom: dof,
        shift: 0.0,
        scale: 1.0,
    };
    let (left, right, two) = tails(d, score)?;
    let crit = inverse_cdf(d, 1.0 - (1.0 - level) / 2.0)?;
    checked(make(
        "t",
        s.mean,
        se,
        score,
        Some(dof),
        left,
        right,
        two,
        tail,
        Some(ConfidenceInterval {
            level,
            lower: s.mean - crit * se,
            upper: s.mean + crit * se,
        }),
        s.count,
        if s.count < 30 {
            vec!["small sample: check normality and outliers".into()]
        } else {
            Vec::new()
        },
    ))
}

pub fn welch_t_test(a: &[f64], b: &[f64], level: f64, tail: Tail) -> StatsResult<InferenceResult> {
    validate_level(level)?;
    let x = summarize(a)?;
    let y = summarize(b)?;
    if x.count < 2 || y.count < 2 {
        return Err(invalid(
            "two-sample t test needs at least two values per group",
        ));
    }
    welch_t_test_summary(
        SampleSummary {
            count: x.count,
            mean: x.mean,
            sample_sd: x.std_dev_sample.unwrap(),
        },
        SampleSummary {
            count: y.count,
            mean: y.mean,
            sample_sd: y.std_dev_sample.unwrap(),
        },
        level,
        tail,
    )
}

pub fn welch_t_test_summary(
    a: SampleSummary,
    b: SampleSummary,
    level: f64,
    tail: Tail,
) -> StatsResult<InferenceResult> {
    validate_level(level)?;
    if a.count < 2 || b.count < 2 {
        return Err(invalid(
            "two-sample t test needs at least two values per group",
        ));
    }
    if [a.mean, b.mean, a.sample_sd, b.sample_sd]
        .iter()
        .any(|value| !value.is_finite())
        || a.sample_sd < 0.0
        || b.sample_sd < 0.0
    {
        return Err(invalid(
            "two-sample summaries must be finite with nonnegative deviations",
        ));
    }
    let vx = a.sample_sd * a.sample_sd;
    let vy = b.sample_sd * b.sample_sd;
    if vx == 0.0 && vy == 0.0 {
        return Err(StatsError::ZeroVariance);
    }
    let se2 = vx / a.count as f64 + vy / b.count as f64;
    if se2 <= 0.0 || !se2.is_finite() {
        return Err(StatsError::NumericalFailure);
    }
    let se = se2.sqrt();
    let xn = a.count as f64;
    let yn = b.count as f64;
    let contribution_a = (vx / xn) / se2;
    let contribution_b = (vy / yn) / se2;
    let scaled_denominator =
        contribution_a * contribution_a / (xn - 1.0) + contribution_b * contribution_b / (yn - 1.0);
    let d = 1.0 / scaled_denominator;
    if !d.is_finite() || d <= 0.0 {
        return Err(StatsError::NumericalFailure);
    }
    let estimate = a.mean - b.mean;
    let score = estimate / se;
    let dist = Distribution::StudentT {
        degrees_freedom: d,
        shift: 0.0,
        scale: 1.0,
    };
    let (l, r, t) = tails(dist, score)?;
    let crit = inverse_cdf(dist, 1.0 - (1.0 - level) / 2.0)?;
    checked(make(
        "welch_t",
        estimate,
        se,
        score,
        Some(d),
        l,
        r,
        t,
        tail,
        Some(ConfidenceInterval {
            level,
            lower: estimate - crit * se,
            upper: estimate + crit * se,
        }),
        a.count.saturating_add(b.count),
        Vec::new(),
    ))
}
pub fn two_sample_z_test(
    a: &[f64],
    b: &[f64],
    sigma_a: f64,
    sigma_b: f64,
    level: f64,
    tail: Tail,
) -> StatsResult<InferenceResult> {
    validate_level(level)?;
    let x = summarize(a)?;
    let y = summarize(b)?;
    two_sample_z_test_summary(
        KnownSdSummary {
            count: x.count,
            mean: x.mean,
            population_sd: sigma_a,
        },
        KnownSdSummary {
            count: y.count,
            mean: y.mean,
            population_sd: sigma_b,
        },
        level,
        tail,
    )
}

pub fn two_sample_z_test_summary(
    a: KnownSdSummary,
    b: KnownSdSummary,
    level: f64,
    tail: Tail,
) -> StatsResult<InferenceResult> {
    validate_level(level)?;
    if a.count == 0 || b.count == 0 {
        return Err(StatsError::EmptyData);
    }
    if !a.mean.is_finite() || !b.mean.is_finite() {
        return Err(StatsError::NonFiniteInput);
    }
    if !a.population_sd.is_finite()
        || !b.population_sd.is_finite()
        || a.population_sd <= 0.0
        || b.population_sd <= 0.0
    {
        return Err(invalid(
            "known population standard deviations must be positive and finite",
        ));
    }
    let estimate = a.mean - b.mean;
    let se = (a.population_sd / (a.count as f64).sqrt())
        .hypot(b.population_sd / (b.count as f64).sqrt());
    let score = estimate / se;
    let d = Distribution::Normal {
        mean: 0.0,
        std_dev: 1.0,
    };
    let (l, r, t) = tails(d, score)?;
    let crit = inverse_cdf(d, 1.0 - (1.0 - level) / 2.0)?;
    checked(make(
        "two_sample_z",
        estimate,
        se,
        score,
        None,
        l,
        r,
        t,
        tail,
        Some(ConfidenceInterval {
            level,
            lower: estimate - crit * se,
            upper: estimate + crit * se,
        }),
        a.count.saturating_add(b.count),
        Vec::new(),
    ))
}
pub fn regression_slope_t_test(
    x: &[f64],
    y: &[f64],
    null_slope: f64,
    level: f64,
    tail: Tail,
) -> StatsResult<InferenceResult> {
    if !null_slope.is_finite() {
        return Err(StatsError::NonFiniteInput);
    }
    validate_level(level)?;
    let r = crate::regression::fit(crate::regression::RegressionModel::Linear, x, y)?;
    if x.len() < 3 {
        return Err(invalid(
            "regression slope t test needs at least three observations",
        ));
    }
    let xbar = x.iter().enumerate().fold(0.0, |mean, (i, value)| {
        mean + (value - mean) / (i + 1) as f64
    });
    let sxx = x.iter().map(|v| (v - xbar).powi(2)).sum::<f64>();
    if sxx <= 0.0 || !sxx.is_finite() {
        return Err(StatsError::ZeroVariance);
    }
    let dof = (x.len() - 2) as f64;
    let residual_sd = (r.sum_squared_residuals / dof).sqrt();
    let se = residual_sd / sxx.sqrt();
    if se == 0.0 {
        return Err(StatsError::ZeroVariance);
    }
    let slope = *r.coefficients.get(1).ok_or(StatsError::NumericalFailure)?;
    let score = (slope - null_slope) / se;
    let d = Distribution::StudentT {
        degrees_freedom: dof,
        shift: 0.0,
        scale: 1.0,
    };
    let (l, rr, t) = tails(d, score)?;
    let crit = inverse_cdf(d, 1.0 - (1.0 - level) / 2.0)?;
    checked(make(
        "regression_slope_t",
        slope,
        se,
        score,
        Some(dof),
        l,
        rr,
        t,
        tail,
        Some(ConfidenceInterval {
            level,
            lower: slope - crit * se,
            upper: slope + crit * se,
        }),
        x.len(),
        Vec::new(),
    ))
}
pub fn proportion_z_test(
    successes: u64,
    n: u64,
    null_p: f64,
    level: f64,
    tail: Tail,
) -> StatsResult<InferenceResult> {
    validate_level(level)?;
    validate_proportion(successes, n)?;
    if !null_p.is_finite() || !(0.0..=1.0).contains(&null_p) {
        return Err(invalid("null proportion must be in [0,1]"));
    }
    if null_p == 0.0 || null_p == 1.0 {
        return Err(StatsError::ZeroVariance);
    }
    let estimate = successes as f64 / n as f64;
    let se0 = (null_p * (1.0 - null_p) / n as f64).sqrt();
    let score = (estimate - null_p) / se0;
    let normal = Distribution::Normal {
        mean: 0.0,
        std_dev: 1.0,
    };
    let (l, r, t) = tails(normal, score)?;
    let se = (estimate * (1.0 - estimate) / n as f64).sqrt();
    let crit = inverse_cdf(normal, 1.0 - (1.0 - level) / 2.0)?;
    let mut warnings = Vec::new();
    if (n as f64 * null_p).min(n as f64 * (1.0 - null_p)) < 10.0 {
        warnings.push(
            "normal approximation may be poor: expected successes or failures below 10".into(),
        )
    }
    let mut result = make(
        "one_proportion_z",
        estimate,
        se,
        score,
        None,
        l,
        r,
        t,
        tail,
        Some(ConfidenceInterval {
            level,
            lower: (estimate - crit * se).max(0.0),
            upper: (estimate + crit * se).min(1.0),
        }),
        usize::try_from(n).unwrap_or(usize::MAX),
        warnings,
    );
    result.null_metadata = Some(NullMetadata::OneProportion { successes, n });
    checked(result)
}
pub fn two_proportion_z_test(
    x1: u64,
    n1: u64,
    x2: u64,
    n2: u64,
    level: f64,
    tail: Tail,
) -> StatsResult<InferenceResult> {
    validate_level(level)?;
    validate_proportion(x1, n1)?;
    validate_proportion(x2, n2)?;
    let p1 = x1 as f64 / n1 as f64;
    let p2 = x2 as f64 / n2 as f64;
    let total_n = n1
        .checked_add(n2)
        .ok_or_else(|| invalid("combined sample size overflow"))?;
    let total_success = x1
        .checked_add(x2)
        .ok_or_else(|| invalid("combined success count overflow"))?;
    let pooled = total_success as f64 / total_n as f64;
    let se0 = (pooled * (1.0 - pooled) * (1.0 / n1 as f64 + 1.0 / n2 as f64)).sqrt();
    if se0 == 0.0 {
        return Err(StatsError::ZeroVariance);
    }
    let estimate = p1 - p2;
    let score = estimate / se0;
    let normal = Distribution::Normal {
        mean: 0.0,
        std_dev: 1.0,
    };
    let (l, r, t) = tails(normal, score)?;
    let se = (p1 * (1.0 - p1) / n1 as f64 + p2 * (1.0 - p2) / n2 as f64).sqrt();
    let crit = inverse_cdf(normal, 1.0 - (1.0 - level) / 2.0)?;
    let mut warnings = Vec::new();
    if [
        n1 as f64 * pooled,
        n1 as f64 * (1.0 - pooled),
        n2 as f64 * pooled,
        n2 as f64 * (1.0 - pooled),
    ]
    .into_iter()
    .any(|v| v < 10.0)
    {
        warnings.push("normal approximation may be poor: expected counts below 10".into())
    }
    let mut result = make(
        "two_proportion_z",
        estimate,
        se,
        score,
        None,
        l,
        r,
        t,
        tail,
        Some(ConfidenceInterval {
            level,
            lower: (estimate - crit * se).max(-1.0),
            upper: (estimate + crit * se).min(1.0),
        }),
        usize::try_from(total_n).unwrap_or(usize::MAX),
        warnings,
    );
    result.null_metadata = Some(NullMetadata::TwoProportion {
        successes_a: x1,
        n_a: n1,
        successes_b: x2,
        n_b: n2,
    });
    checked(result)
}

pub fn chi_square_gof(
    observed: &[f64],
    expected: Option<&[f64]>,
    fitted_parameters: usize,
) -> StatsResult<InferenceResult> {
    if observed.len() < 2 {
        return Err(invalid(
            "goodness-of-fit test needs at least two categories",
        ));
    }
    if observed.iter().any(|v| !v.is_finite() || *v < 0.0) {
        return Err(invalid("observed counts must be finite and non-negative"));
    }
    let exp = if let Some(e) = expected {
        if e.len() != observed.len() {
            return Err(StatsError::LengthMismatch);
        }
        e.to_vec()
    } else {
        let v = observed.iter().sum::<f64>() / observed.len() as f64;
        vec![v; observed.len()]
    };
    if exp.iter().any(|v| !v.is_finite() || *v <= 0.0) {
        return Err(invalid("expected counts must be positive and finite"));
    }
    if expected.is_some() {
        let scale = observed.iter().chain(&exp).copied().fold(0.0, f64::max);
        let observed_total = observed.iter().map(|v| v / scale).sum::<f64>();
        let expected_total = exp.iter().map(|v| v / scale).sum::<f64>();
        let tolerance = 8.0 * f64::EPSILON * observed.len() as f64;
        if (observed_total - expected_total).abs() > tolerance * expected_total {
            return Err(invalid(
                "observed and expected counts must have equal totals",
            ));
        }
    }
    let stat = observed
        .iter()
        .zip(&exp)
        .map(|(o, e)| (o - e).powi(2) / e)
        .sum::<f64>();
    let parameter_count = fitted_parameters
        .checked_add(1)
        .ok_or_else(|| invalid("degrees of freedom overflow"))?;
    let dof = observed
        .len()
        .checked_sub(parameter_count)
        .filter(|d| *d > 0)
        .ok_or_else(|| invalid("degrees of freedom must be positive"))? as f64;
    let dist = Distribution::ChiSquare {
        degrees_freedom: dof,
    };
    let p = survival_function(dist, stat)?;
    let warnings = if exp.iter().any(|v| *v < 5.0) {
        vec!["some expected counts are below 5".into()]
    } else {
        Vec::new()
    };
    checked(make(
        "chi_square_gof",
        stat,
        0.0,
        stat,
        Some(dof),
        1.0 - p,
        p,
        (2.0 * p).min(1.0),
        Tail::Right,
        None,
        observed.len(),
        warnings,
    ))
}
pub fn chi_square_independence(
    observed: &[f64],
    rows: usize,
    columns: usize,
) -> StatsResult<InferenceResult> {
    if rows < 2 || columns < 2 || rows.checked_mul(columns) != Some(observed.len()) {
        return Err(invalid(
            "contingency table dimensions must match at least a 2 by 2 table",
        ));
    }
    if observed.iter().any(|v| !v.is_finite() || *v < 0.0) {
        return Err(invalid("observed counts must be finite and non-negative"));
    }
    let mut rt = vec![0.0; rows];
    let mut ct = vec![0.0; columns];
    let total = observed.iter().sum::<f64>();
    if total <= 0.0 || !total.is_finite() {
        return Err(invalid("table total must be positive and finite"));
    }
    for r in 0..rows {
        for c in 0..columns {
            let v = observed[r * columns + c];
            rt[r] += v;
            ct[c] += v
        }
    }
    if rt.iter().chain(&ct).any(|v| !v.is_finite()) {
        return Err(StatsError::NumericalFailure);
    }
    let mut stat = 0.0;
    let mut warning = false;
    for r in 0..rows {
        for c in 0..columns {
            let e = rt[r] * ct[c] / total;
            if e <= 0.0 {
                return Err(invalid("table has a zero-margin row or column"));
            }
            if e < 5.0 {
                warning = true
            }
            stat += (observed[r * columns + c] - e).powi(2) / e
        }
    }
    if !stat.is_finite() {
        return Err(StatsError::NumericalFailure);
    }
    let dof = ((rows - 1) * (columns - 1)) as f64;
    let p = survival_function(
        Distribution::ChiSquare {
            degrees_freedom: dof,
        },
        stat,
    )?;
    checked(make(
        "chi_square_independence",
        stat,
        0.0,
        stat,
        Some(dof),
        1.0 - p,
        p,
        (2.0 * p).min(1.0),
        Tail::Right,
        None,
        observed.len(),
        if warning {
            vec!["some expected counts are below 5".into()]
        } else {
            Vec::new()
        },
    ))
}

fn tails(d: Distribution, score: f64) -> StatsResult<(f64, f64, f64)> {
    let left = cdf(d, score)?.clamp(0.0, 1.0);
    let right = survival_function(d, score)?.clamp(0.0, 1.0);
    Ok((left, right, (2.0 * left.min(right)).min(1.0)))
}

#[allow(clippy::too_many_arguments)]
fn make(
    test: &str,
    estimate: f64,
    se: f64,
    score: f64,
    dof: Option<f64>,
    left: f64,
    right: f64,
    two: f64,
    tail: Tail,
    confidence_interval: Option<ConfidenceInterval>,
    observations: usize,
    warnings: Vec<String>,
) -> InferenceResult {
    let p_value = match tail {
        Tail::Left => left,
        Tail::Both => two,
        Tail::Right => right,
    };
    InferenceResult {
        test: test.into(),
        estimate,
        standard_error: se,
        score,
        degrees_freedom: dof,
        p_left: left,
        p_right: right,
        p_two: two,
        p_value,
        confidence_interval,
        observations,
        warnings,
        tail,
        null_metadata: None,
    }
}
fn checked(result: InferenceResult) -> StatsResult<InferenceResult> {
    let vals = [
        result.estimate,
        result.standard_error,
        result.score,
        result.p_left,
        result.p_right,
        result.p_two,
        result.p_value,
    ];
    if vals.iter().any(|v| !v.is_finite())
        || result.degrees_freedom.is_some_and(|v| !v.is_finite())
        || result.confidence_interval.is_some_and(|ci| {
            !ci.lower.is_finite() || !ci.upper.is_finite() || !ci.level.is_finite()
        })
    {
        Err(StatsError::NumericalFailure)
    } else {
        Ok(result)
    }
}
fn validate_level(level: f64) -> StatsResult<()> {
    if level.is_finite() && level > 0.0 && level < 1.0 {
        Ok(())
    } else {
        Err(invalid("confidence level must be between 0 and 1"))
    }
}
fn validate_proportion(x: u64, n: u64) -> StatsResult<()> {
    if n == 0 || x > n {
        Err(invalid(
            "successes must be between zero and a positive sample size",
        ))
    } else {
        Ok(())
    }
}
fn invalid(s: &str) -> StatsError {
    StatsError::InvalidParameter(s.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chi_square_goodness_of_fit_requires_equal_count_totals() {
        assert!(chi_square_gof(&[1.0, 2.0, 3.0], Some(&[1.0, 2.0, 4.0]), 0).is_err());
        let result = chi_square_gof(&[1.0, 2.0, 3.0], Some(&[2.0, 2.0, 2.0]), 0).unwrap();
        assert!((result.score - 1.0).abs() < 1e-12);
        assert!(chi_square_gof(&[0.1, 0.2, 0.3], Some(&[0.2, 0.2, 0.2]), 0).is_ok());
    }

    #[test]
    fn t_interval_and_tails() {
        let r = t_test(&[2., 4., 6., 8.], 0.0, 0.95, Tail::Both).unwrap();
        assert_eq!(r.degrees_freedom, Some(3.0));
        assert!(r.p_value < 0.1);
        let ci = r.confidence_interval.unwrap();
        assert!(ci.lower < 5.0 && ci.upper > 5.0);
    }
    #[test]
    fn proportions_and_chi_square() {
        let p = proportion_z_test(45, 80, 0.5, 0.95, Tail::Both).unwrap();
        assert!(p.confidence_interval.unwrap().lower < 0.6);
        let c = chi_square_gof(&[30., 20., 25., 25.], None, 0).unwrap();
        assert!((c.score - 2.0).abs() < 1e-12);
        let i = chi_square_independence(&[15., 5., 10., 10.], 2, 2).unwrap();
        assert!(i.p_value > 0.0 && i.p_value < 1.0);
    }

    #[test]
    fn two_sample_summary_overloads_match_raw_data() {
        let left = [1.0, 2.0, 3.0];
        let right = [3.0, 4.0, 5.0, 6.0];
        let welch = welch_t_test(&left, &right, 0.95, Tail::Both).unwrap();
        let from_summary = welch_t_test_summary(
            SampleSummary {
                count: 3,
                mean: 2.0,
                sample_sd: 1.0,
            },
            SampleSummary {
                count: 4,
                mean: 4.5,
                sample_sd: 5.0_f64.sqrt() / 3.0_f64.sqrt(),
            },
            0.95,
            Tail::Both,
        )
        .unwrap();
        assert!((welch.score - from_summary.score).abs() < 1e-12);
        assert!((welch.p_value - from_summary.p_value).abs() < 1e-12);
        let known = two_sample_z_test_summary(
            KnownSdSummary {
                count: 10,
                mean: 1.0,
                population_sd: 2.0,
            },
            KnownSdSummary {
                count: 20,
                mean: 0.0,
                population_sd: 3.0,
            },
            0.95,
            Tail::Both,
        )
        .unwrap();
        assert!((known.standard_error - (0.4_f64 + 0.45).sqrt()).abs() < 1e-12);
    }
    #[test]
    fn validates_inputs() {
        assert!(t_test(&[1.], 0.0, 0.95, Tail::Both).is_err());
        assert!(proportion_z_test(10, 5, 0.5, 0.95, Tail::Both).is_err());
    }
    #[test]
    fn summary_two_sample_and_slope_tests() {
        let a = z_test_summary(25, 3.0, 2.0, 2.0, 0.95, Tail::Right).unwrap();
        assert_eq!(a.p_value, a.p_right);
        assert!(
            (two_sample_z_test(&[3., 4., 5.], &[1., 2., 3.], 1.0, 1.0, 0.95, Tail::Both)
                .unwrap()
                .estimate
                - 2.0)
                .abs()
                < 1e-12
        );
        let slope = regression_slope_t_test(
            &[0., 1., 2., 3., 4.],
            &[1., 3.1, 4.9, 7.1, 8.9],
            0.0,
            0.95,
            Tail::Both,
        )
        .unwrap();
        assert!((slope.estimate - 2.0).abs() < 0.1);
        assert!((slope.p_value - 1.2e-5).abs() < 2.0e-6);
    }

    #[test]
    fn null_adjustment_recomputes_proportion_scores_and_tails() {
        let one = proportion_z_test(62, 100, 0.5, 0.95, Tail::Right).unwrap();
        let changed = one.with_null(0.6).unwrap();
        assert!(changed.score < one.score);
        assert_eq!(changed.p_value, changed.p_right);
        assert!(changed.p_right > one.p_right);

        let two = two_proportion_z_test(70, 100, 50, 100, 0.95, Tail::Both).unwrap();
        let changed = two.with_null(0.1).unwrap();
        assert!(changed.score.abs() < two.score.abs());
        assert!(changed.p_two > two.p_two);
        assert!(two.with_null(1.1).is_err());
        assert_eq!(one.confidence_at(0.99).unwrap().level, 0.99);
    }
}
