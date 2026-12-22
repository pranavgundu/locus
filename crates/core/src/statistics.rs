use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum StatsError {
    EmptyData,
    NonFiniteInput,
    LengthMismatch,
    InvalidParameter(String),
    InvalidProbability,
    ZeroVariance,
    NumericalFailure,
}

impl std::fmt::Display for StatsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyData => write!(f, "data must not be empty"),
            Self::NonFiniteInput => write!(f, "input values must be finite"),
            Self::LengthMismatch => write!(f, "paired inputs must have equal length"),
            Self::InvalidParameter(s) => write!(f, "invalid parameter: {s}"),
            Self::InvalidProbability => write!(f, "probability must be in [0, 1]"),
            Self::ZeroVariance => write!(f, "variance is zero"),
            Self::NumericalFailure => write!(f, "numerical computation failed"),
        }
    }
}
impl std::error::Error for StatsError {}
pub type StatsResult<T> = Result<T, StatsError>;

fn validate(data: &[f64]) -> StatsResult<()> {
    if data.is_empty() {
        return Err(StatsError::EmptyData);
    }
    if data.len() > 1_000_000 {
        return Err(StatsError::InvalidParameter(
            "data size exceeds 1,000,000".into(),
        ));
    }
    if data.iter().any(|x| !x.is_finite()) {
        return Err(StatsError::NonFiniteInput);
    }
    Ok(())
}

pub fn quantile(data: &[f64], p: f64) -> StatsResult<f64> {
    validate(data)?;
    if !p.is_finite() || !(0.0..=1.0).contains(&p) {
        return Err(StatsError::InvalidProbability);
    }
    let mut v = data.to_vec();
    v.sort_by(f64::total_cmp);
    quantile_sorted(&v, p)
}

/// `quantile` of data already sorted ascending by `f64::total_cmp`; the same
/// interpolation without the copy and sort.
pub fn quantile_sorted(sorted: &[f64], p: f64) -> StatsResult<f64> {
    if sorted.is_empty() {
        return Err(StatsError::EmptyData);
    }
    if !p.is_finite() || !(0.0..=1.0).contains(&p) {
        return Err(StatsError::InvalidProbability);
    }
    let h = (sorted.len() - 1) as f64 * p;
    let lo = h.floor() as usize;
    let hi = h.ceil() as usize;
    let t = h - lo as f64;
    Ok(sorted[lo] * (1.0 - t) + sorted[hi] * t)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SummaryStats {
    pub count: usize,
    pub mean: f64,
    pub median: f64,
    pub modes: Vec<f64>,
    pub min: f64,
    pub max: f64,
    pub range: f64,
    pub q1: f64,
    pub q3: f64,
    pub variance_population: f64,
    pub variance_sample: Option<f64>,
    pub std_dev_population: f64,
    pub std_dev_sample: Option<f64>,
}

/// Values tied for the highest count (none when every value is unique), ascending.
fn modes_of_sorted(data: &[f64], sorted: &[f64]) -> Vec<f64> {
    let key = |x: f64| if x == 0.0 { 0 } else { x.to_bits() };
    let (mut modes, mut max_count) = (Vec::new(), 0usize);
    let mut i = 0;
    while i < sorted.len() {
        let k = key(sorted[i]);
        let mut j = i + 1;
        while j < sorted.len() && key(sorted[j]) == k {
            j += 1;
        }
        let count = j - i;
        let x = if sorted[i] == 0.0 {
            data.iter().copied().find(|v| *v == 0.0).unwrap_or(sorted[i])
        } else {
            sorted[i]
        };
        if count > max_count {
            max_count = count;
            modes.clear();
            modes.push(x);
        } else if count == max_count {
            modes.push(x);
        }
        i = j;
    }
    if max_count == 1 {
        modes.clear();
    }
    modes.sort_by(f64::total_cmp);
    modes
}

/// The first and third quartiles of sorted data whose median is `median`: the medians of its lower and
/// upper halves, leaving out the middle value of an odd count. `quartile`, `stats` and `boxplot` all use it.
fn quartiles_sorted(sorted: &[f64], median: f64) -> StatsResult<(f64, f64)> {
    let half = |half: &[f64]| {
        if half.is_empty() {
            Ok(median)
        } else {
            quantile_sorted(half, 0.5)
        }
    };
    Ok((
        half(&sorted[..sorted.len() / 2])?,
        half(&sorted[sorted.len().div_ceil(2)..])?,
    ))
}

pub fn summarize(data: &[f64]) -> StatsResult<SummaryStats> {
    validate(data)?;
    let n = data.len();
    let scale = data.iter().map(|x| x.abs()).fold(0.0, f64::max);
    let normalized_mean = if scale == 0.0 {
        0.0
    } else {
        compensated_sum(data.iter().map(|x| x / scale)) / n as f64
    };
    let mean = normalized_mean * scale;
    let mut sorted = data.to_vec();
    sorted.sort_by(f64::total_cmp);
    let median = quantile_sorted(&sorted, 0.5)?;
    let modes = modes_of_sorted(data, &sorted);
    if !mean.is_finite() {
        return Err(StatsError::NumericalFailure);
    }
    let normalized_ss = if scale == 0.0 {
        0.0
    } else {
        let direct = data
            .iter()
            .map(|x| (x / scale - normalized_mean).powi(2))
            .sum::<f64>();
        // A spread that is tiny next to the values themselves (timestamps) is
        // mostly rounding error when each value is scaled first.
        if direct < n as f64 * 1e-6 {
            deviations(data, scale).iter().map(|d| d * d).sum::<f64>()
        } else {
            direct
        }
    };
    let normalized_vp = normalized_ss / n as f64;
    let std_dev_population = normalized_vp.sqrt() * scale;
    let vp = std_dev_population * std_dev_population;
    let std_dev_sample = if n > 1 {
        Some((normalized_ss / (n - 1) as f64).sqrt() * scale)
    } else {
        None
    };
    let range = sorted[n - 1] - sorted[0];
    let (q1, q3) = quartiles_sorted(&sorted, median)?;
    if !vp.is_finite() || !range.is_finite() || !q1.is_finite() || !q3.is_finite() {
        return Err(StatsError::NumericalFailure);
    }
    Ok(SummaryStats {
        count: n,
        mean,
        median,
        modes,
        min: sorted[0],
        max: sorted[n - 1],
        range,
        q1,
        q3,
        variance_population: vp,
        variance_sample: std_dev_sample.map(|sd| sd * sd),
        std_dev_population,
        std_dev_sample,
    })
}

fn compensated_sum(values: impl Iterator<Item = f64>) -> f64 {
    let (sum, _) = values.fold((0.0, 0.0), |(sum, correction), value| {
        let adjusted = value - correction;
        let next = sum + adjusted;
        (next, (next - sum) - adjusted)
    });
    sum
}

/// Deviations from the mean, divided by `scale` (the largest magnitude in `data`).
fn deviations(data: &[f64], scale: f64) -> Vec<f64> {
    // Subtract an observed anchor before scaling. Scaling raw values first
    // compresses adjacent large floats into nearly identical normalized values.
    let anchor = data[0];
    let mut out: Vec<f64> = data
        .iter()
        .map(|&value| {
            let delta = value - anchor;
            if delta.is_finite() {
                delta / scale
            } else {
                value / scale - anchor / scale
            }
        })
        .collect();
    let mean = compensated_sum(out.iter().copied()) / data.len() as f64;
    for value in &mut out {
        *value -= mean;
    }
    out
}

pub fn mean(data: &[f64]) -> StatsResult<f64> {
    validate(data)?;
    let scale = data.iter().map(|x| x.abs()).fold(0.0, f64::max);
    if scale == 0.0 {
        return Ok(0.0);
    }
    let value = compensated_sum(data.iter().map(|x| x / scale)) / data.len() as f64 * scale;
    if value.is_finite() {
        Ok(value)
    } else {
        Err(StatsError::NumericalFailure)
    }
}
pub fn median(data: &[f64]) -> StatsResult<f64> {
    quantile(data, 0.5)
}

pub fn mean_absolute_deviation(data: &[f64]) -> StatsResult<f64> {
    validate(data)?;
    let scale = data.iter().map(|x| x.abs()).fold(0.0, f64::max);
    if scale == 0.0 {
        return Ok(0.0);
    }
    let normalized_deviation =
        compensated_sum(deviations(data, scale).iter().map(|d| d.abs())) / data.len() as f64;
    let value = normalized_deviation * scale;
    if value.is_finite() {
        Ok(value)
    } else {
        Err(StatsError::NumericalFailure)
    }
}

pub fn spearman_correlation(x: &[f64], y: &[f64]) -> StatsResult<f64> {
    validate(x)?;
    validate(y)?;
    if x.len() != y.len() {
        return Err(StatsError::LengthMismatch);
    }
    fn ranks(v: &[f64]) -> Vec<f64> {
        let mut pairs: Vec<(usize, f64)> = v.iter().copied().enumerate().collect();
        pairs.sort_by(|a, b| a.1.total_cmp(&b.1));
        let mut out = vec![0.0; v.len()];
        let mut i = 0;
        while i < pairs.len() {
            let mut j = i + 1;
            while j < pairs.len() && pairs[j].1 == pairs[i].1 {
                j += 1
            }
            let rank = ((i + 1 + j) as f64) / 2.0;
            for k in i..j {
                out[pairs[k].0] = rank
            }
            i = j
        }
        out
    }
    correlation(&ranks(x), &ranks(y))
}
pub fn variance(data: &[f64], sample: bool) -> StatsResult<f64> {
    let s = summarize(data)?;
    if sample {
        s.variance_sample.ok_or_else(|| {
            StatsError::InvalidParameter("sample variance requires at least two values".into())
        })
    } else {
        Ok(s.variance_population)
    }
}
pub fn covariance(x: &[f64], y: &[f64], sample: bool) -> StatsResult<f64> {
    validate(x)?;
    validate(y)?;
    if x.len() != y.len() {
        return Err(StatsError::LengthMismatch);
    }
    if sample && x.len() < 2 {
        return Err(StatsError::InvalidParameter(
            "sample covariance requires at least two pairs".into(),
        ));
    }
    let (sx, sy) = (
        x.iter().map(|v| v.abs()).fold(0.0, f64::max),
        y.iter().map(|v| v.abs()).fold(0.0, f64::max),
    );
    if sx == 0.0 || sy == 0.0 {
        return Ok(0.0);
    }
    let normalized = deviations(x, sx)
        .iter()
        .zip(deviations(y, sy))
        .map(|(a, b)| a * b)
        .sum::<f64>()
        / (x.len() - usize::from(sample)) as f64;
    let value = (normalized * sx) * sy;
    if value.is_finite() {
        Ok(value)
    } else {
        Err(StatsError::NumericalFailure)
    }
}
pub fn correlation(x: &[f64], y: &[f64]) -> StatsResult<f64> {
    validate(x)?;
    validate(y)?;
    if x.len() != y.len() {
        return Err(StatsError::LengthMismatch);
    }
    let (sx, sy) = (
        x.iter().map(|v| v.abs()).fold(0.0, f64::max),
        y.iter().map(|v| v.abs()).fold(0.0, f64::max),
    );
    if sx == 0.0 || sy == 0.0 {
        return Err(StatsError::ZeroVariance);
    }
    let (mut c, mut vx, mut vy) = (0.0, 0.0, 0.0);
    for (dx, dy) in deviations(x, sx).into_iter().zip(deviations(y, sy)) {
        c += dx * dy;
        vx += dx * dx;
        vy += dy * dy;
    }
    if vx == 0.0 || vy == 0.0 {
        return Err(StatsError::ZeroVariance);
    }
    let r = c / (vx.sqrt() * vy.sqrt());
    if r.is_finite() {
        Ok(r.clamp(-1.0, 1.0))
    } else {
        Err(StatsError::NumericalFailure)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HistogramBin {
    pub lower: f64,
    pub upper: f64,
    pub count: usize,
    pub density: f64,
}
pub fn histogram(data: &[f64], bins: usize) -> StatsResult<Vec<HistogramBin>> {
    validate(data)?;
    if bins == 0 || bins > 10_000 {
        return Err(StatsError::InvalidParameter(
            "bins must be between 1 and 10,000".into(),
        ));
    }
    let min = data.iter().copied().fold(f64::INFINITY, f64::min);
    let max = data.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    if min == max {
        return Ok((0..bins)
            .map(|i| HistogramBin {
                lower: min,
                upper: max,
                count: if i == 0 { data.len() } else { 0 },
                density: 0.0,
            })
            .collect());
    }
    let width = max / bins as f64 - min / bins as f64;
    if !width.is_finite() || width <= 0.0 {
        return Err(StatsError::NumericalFailure);
    }
    let mut counts = vec![0; bins];
    for &x in data {
        let position = ((x / 2.0 - min / 2.0) / (max / 2.0 - min / 2.0)).clamp(0.0, 1.0);
        let i = ((position * bins as f64).floor() as usize).min(bins - 1);
        counts[i] += 1;
    }
    let result: Vec<HistogramBin> = (0..bins)
        .map(|i| HistogramBin {
            lower: min * (1.0 - i as f64 / bins as f64) + max * (i as f64 / bins as f64),
            upper: if i + 1 == bins {
                max
            } else {
                min * (1.0 - (i + 1) as f64 / bins as f64) + max * ((i + 1) as f64 / bins as f64)
            },
            count: counts[i],
            density: (counts[i] as f64 / data.len() as f64) / width,
        })
        .collect();
    if result.iter().any(|b| !b.density.is_finite()) {
        return Err(StatsError::NumericalFailure);
    }
    Ok(result)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoxPlot {
    pub min: f64,
    pub q1: f64,
    pub median: f64,
    pub q3: f64,
    pub max: f64,
    pub lower_fence: f64,
    pub upper_fence: f64,
    pub outliers: Vec<f64>,
}
pub fn box_plot(data: &[f64]) -> StatsResult<BoxPlot> {
    validate(data)?;
    let mut sorted = data.to_vec();
    sorted.sort_by(f64::total_cmp);
    let med = quantile_sorted(&sorted, 0.5)?;
    let (q1, q3) = quartiles_sorted(&sorted, med)?;
    let iqr = q3 - q1;
    let (lf, uf) = (q1 - 1.5 * iqr, q3 + 1.5 * iqr);
    if !lf.is_finite() || !uf.is_finite() {
        return Err(StatsError::NumericalFailure);
    }
    let inliers: Vec<f64> = sorted
        .iter()
        .copied()
        .filter(|x| *x >= lf && *x <= uf)
        .collect();
    Ok(BoxPlot {
        min: inliers[0],
        q1,
        median: med,
        q3,
        max: *inliers.last().unwrap(),
        lower_fence: lf,
        upper_fence: uf,
        outliers: sorted.into_iter().filter(|x| *x < lf || *x > uf).collect(),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Distribution {
    Normal {
        mean: f64,
        std_dev: f64,
    },
    StudentT {
        degrees_freedom: f64,
        shift: f64,
        scale: f64,
    },
    ChiSquare {
        degrees_freedom: f64,
    },
    Binomial {
        trials: u64,
        probability: f64,
    },
    Poisson {
        lambda: f64,
    },
    Geometric {
        probability: f64,
    },
    Uniform {
        min: f64,
        max: f64,
    },
    Exponential {
        rate: f64,
    },
    Gamma {
        shape: f64,
        rate: f64,
    },
    Beta {
        alpha: f64,
        beta: f64,
    },
    F {
        numerator_df: f64,
        denominator_df: f64,
    },
    LogNormal {
        mean_log: f64,
        std_dev_log: f64,
    },

    NegativeBinomial {
        successes: u64,
        probability: f64,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiscreteDistribution {
    pub values: Vec<f64>,
    pub weights: Option<Vec<f64>>,
}
impl DiscreteDistribution {
    pub fn normalized_weights(&self) -> StatsResult<Vec<f64>> {
        if self.values.is_empty()
            || self.values.len() > 10_000
            || self.values.iter().any(|v| !v.is_finite())
        {
            return Err(StatsError::InvalidParameter(
                "discrete distribution needs between 1 and 10,000 finite values".into(),
            ));
        }
        let mut w = self
            .weights
            .clone()
            .unwrap_or_else(|| vec![1.0; self.values.len()]);
        if w.len() != self.values.len() || w.iter().any(|v| !v.is_finite() || *v < 0.0) {
            return Err(StatsError::InvalidParameter(
                "discrete weights must be finite, non-negative, and match the values".into(),
            ));
        }
        let total = w.iter().sum::<f64>();
        if !total.is_finite() || total <= 0.0 {
            return Err(StatsError::InvalidParameter(
                "discrete weights must have a positive finite sum".into(),
            ));
        }
        for value in &mut w {
            *value /= total;
        }
        Ok(w)
    }
    pub fn pdf(&self, x: f64) -> StatsResult<f64> {
        if !x.is_finite() {
            return Err(StatsError::NonFiniteInput);
        }
        let weights = self.normalized_weights()?;
        Ok(self
            .values
            .iter()
            .zip(weights)
            .filter(|(v, _)| **v == x)
            .map(|(_, w)| w)
            .sum())
    }
    pub fn cdf(&self, x: f64) -> StatsResult<f64> {
        if !x.is_finite() {
            return Err(StatsError::NonFiniteInput);
        }
        let weights = self.normalized_weights()?;
        Ok(self
            .values
            .iter()
            .zip(weights)
            .filter(|(v, _)| **v <= x)
            .map(|(_, w)| w)
            .sum::<f64>()
            .clamp(0.0, 1.0))
    }
    pub fn inverse_cdf(&self, p: f64) -> StatsResult<f64> {
        check_prob(p)?;
        let w = self.normalized_weights()?;
        let mut pairs: Vec<(f64, f64)> = self.values.iter().copied().zip(w).collect();
        pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut c = 0.0;
        let mut last = None;
        for (v, q) in pairs {
            if q <= 0.0 {
                continue;
            }
            c += q;
            last = Some(v);
            if c >= quantile_target(p) {
                return Ok(v);
            }
        }
        Ok(last.unwrap_or_else(|| *self.values.iter().max_by(|a, b| a.total_cmp(b)).unwrap()))
    }
    pub fn sample(&self, rng: &mut SeededRng) -> StatsResult<f64> {
        let weights = self.normalized_weights()?;
        let u = rng.uniform();
        let mut cumulative = 0.0;
        let mut last_positive = None;
        for (&value, weight) in self.values.iter().zip(weights) {
            if weight > 0.0 {
                last_positive = Some(value);
            }
            cumulative += weight;
            if u < cumulative {
                return Ok(value);
            }
        }
        Ok(last_positive
            .unwrap_or_else(|| *self.values.last().expect("validated nonempty distribution")))
    }
    pub fn sample_many(&self, rng: &mut SeededRng, count: usize) -> StatsResult<Vec<f64>> {
        if count > 10_000 {
            return Err(StatsError::InvalidParameter(
                "sample count exceeds 10,000".into(),
            ));
        }
        let weights = self.normalized_weights()?;
        let mut pairs: Vec<(f64, f64)> = self.values.iter().copied().zip(weights).collect();
        pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut cumulative = 0.0;
        let cdf: Vec<(f64, f64)> = pairs
            .into_iter()
            .filter(|(_, w)| *w > 0.0)
            .map(|(value, weight)| {
                cumulative += weight;
                (cumulative, value)
            })
            .collect();
        Ok((0..count)
            .map(|_| {
                let u = rng.uniform();
                let index = cdf
                    .partition_point(|(prob, _)| *prob <= u)
                    .min(cdf.len() - 1);
                cdf[index].1
            })
            .collect())
    }
}

/// A discrete distribution validated and normalised once, for evaluating `pdf` and `cdf` at many points.
#[derive(Debug, Clone)]
pub struct DiscreteTable {
    values: Vec<f64>,
    weights: Vec<f64>,
    /// `prefix[k]` is the sum of the first `k` weights, accumulated as `Iterator::sum` does.
    /// Empty unless the values are ascending.
    prefix: Vec<f64>,
}

impl DiscreteDistribution {
    pub fn table(&self) -> StatsResult<DiscreteTable> {
        let weights = self.normalized_weights()?;
        let ascending = self.values.windows(2).all(|pair| pair[0] <= pair[1]);
        let mut prefix = Vec::new();
        if ascending {
            prefix.reserve(weights.len() + 1);
            let mut running = std::iter::empty::<f64>().sum::<f64>();
            prefix.push(running);
            for weight in &weights {
                running += *weight;
                prefix.push(running);
            }
        }
        Ok(DiscreteTable {
            values: self.values.clone(),
            weights,
            prefix,
        })
    }
}

impl DiscreteTable {
    pub fn pdf(&self, x: f64) -> StatsResult<f64> {
        if !x.is_finite() {
            return Err(StatsError::NonFiniteInput);
        }
        if self.prefix.is_empty() {
            return Ok(self
                .values
                .iter()
                .zip(&self.weights)
                .filter(|(v, _)| **v == x)
                .map(|(_, w)| *w)
                .sum());
        }
        let lo = self.values.partition_point(|v| *v < x);
        let hi = self.values.partition_point(|v| *v <= x);
        Ok(self.weights[lo..hi.max(lo)].iter().copied().sum())
    }
    pub fn cdf(&self, x: f64) -> StatsResult<f64> {
        if !x.is_finite() {
            return Err(StatsError::NonFiniteInput);
        }
        if self.prefix.is_empty() {
            return Ok(self
                .values
                .iter()
                .zip(&self.weights)
                .filter(|(v, _)| **v <= x)
                .map(|(_, w)| *w)
                .sum::<f64>()
                .clamp(0.0, 1.0));
        }
        let count = self.values.partition_point(|v| *v <= x);
        Ok(self.prefix[count].clamp(0.0, 1.0))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DistributionSummary {
    pub mean: Option<f64>,
    pub median: Option<f64>,
    pub variance: Option<f64>,
    pub std_dev: Option<f64>,
}
pub fn distribution_summary(d: Distribution) -> StatsResult<DistributionSummary> {
    validate_distribution(d)?;
    let (mean, median, variance) = match d {
        Distribution::Normal { mean, std_dev } => (Some(mean), Some(mean), Some(std_dev * std_dev)),
        Distribution::StudentT {
            degrees_freedom: v,
            shift,
            scale,
        } => (
            if v > 1.0 { Some(shift) } else { None },
            Some(shift),
            if v > 2.0 {
                Some(scale * scale * v / (v - 2.0))
            } else {
                None
            },
        ),
        Distribution::ChiSquare { degrees_freedom: v } => {
            (Some(v), Some(inverse_cdf(d, 0.5)?), Some(2.0 * v))
        }
        Distribution::Binomial {
            trials,
            probability: p,
        } => (
            Some(trials as f64 * p),
            Some(inverse_cdf(d, 0.5)?),
            Some(trials as f64 * p * (1.0 - p)),
        ),
        Distribution::Poisson { lambda } => {
            (Some(lambda), Some(inverse_cdf(d, 0.5)?), Some(lambda))
        }
        Distribution::Geometric { probability: p } => {
            if p == 0.0 {
                (None, None, None)
            } else {
                (
                    Some(1.0 / p),
                    Some(inverse_cdf(d, 0.5)?),
                    Some((1.0 - p) / (p * p)),
                )
            }
        }
        Distribution::Uniform { min, max } => (
            Some(min / 2.0 + max / 2.0),
            Some(min / 2.0 + max / 2.0),
            Some((max / 2.0 - min / 2.0).powi(2) / 3.0),
        ),
        Distribution::Exponential { rate } => (
            Some(1.0 / rate),
            Some(std::f64::consts::LN_2 / rate),
            Some(1.0 / (rate * rate)),
        ),
        Distribution::Gamma { shape, rate } => {
            let mean = shape / rate;
            let variance = shape / (rate * rate);
            let median = inverse_cdf(d, 0.5)?;
            (Some(mean), Some(median), Some(variance))
        }
        Distribution::Beta { alpha, beta } => {
            let mean = alpha / (alpha + beta);
            let variance = alpha * beta / ((alpha + beta).powi(2) * (alpha + beta + 1.0));
            (Some(mean), Some(inverse_cdf(d, 0.5)?), Some(variance))
        }
        Distribution::F {
            numerator_df,
            denominator_df,
        } => {
            let mean = if denominator_df > 2.0 {
                Some(denominator_df / (denominator_df - 2.0))
            } else {
                None
            };
            let variance = if denominator_df > 4.0 {
                Some(
                    2.0 * denominator_df.powi(2) * (numerator_df + denominator_df - 2.0)
                        / (numerator_df * (denominator_df - 2.0).powi(2) * (denominator_df - 4.0)),
                )
            } else {
                None
            };
            (mean, Some(inverse_cdf(d, 0.5)?), variance)
        }
        Distribution::LogNormal {
            mean_log,
            std_dev_log,
        } => {
            let variance =
                (std_dev_log.powi(2)).exp_m1() * (2.0 * mean_log + std_dev_log.powi(2)).exp();
            (
                Some((mean_log + std_dev_log.powi(2) / 2.0).exp()),
                Some(mean_log.exp()),
                Some(variance),
            )
        }
        Distribution::NegativeBinomial {
            successes,
            probability,
        } => {
            let r = successes as f64;
            (
                Some(r * (1.0 - probability) / probability),
                Some(inverse_cdf(d, 0.5)?),
                Some(r * (1.0 - probability) / probability.powi(2)),
            )
        }
    };
    let std_dev = variance.map(f64::sqrt);
    if [mean, median, variance, std_dev]
        .into_iter()
        .flatten()
        .any(|v| !v.is_finite())
    {
        return Err(StatsError::NumericalFailure);
    }
    Ok(DistributionSummary {
        mean,
        median,
        variance,
        std_dev,
    })
}

pub fn distribution_mean(d: Distribution) -> StatsResult<Option<f64>> {
    validate_distribution(d)?;
    let value = match d {
        Distribution::Normal { mean, .. } => Some(mean),
        Distribution::StudentT {
            degrees_freedom,
            shift,
            ..
        } => (degrees_freedom > 1.0).then_some(shift),
        Distribution::ChiSquare { degrees_freedom } => Some(degrees_freedom),
        Distribution::Binomial {
            trials,
            probability,
        } => Some(trials as f64 * probability),
        Distribution::Poisson { lambda } => Some(lambda),
        Distribution::Geometric { probability } => (probability > 0.0).then(|| 1.0 / probability),
        Distribution::Uniform { min, max } => Some(min / 2.0 + max / 2.0),
        Distribution::Exponential { rate } => Some(1.0 / rate),
        Distribution::Gamma { shape, rate } => Some(shape / rate),
        Distribution::Beta { alpha, beta } => Some(alpha / (alpha + beta)),
        Distribution::F { denominator_df, .. } => {
            (denominator_df > 2.0).then(|| denominator_df / (denominator_df - 2.0))
        }
        Distribution::LogNormal {
            mean_log,
            std_dev_log,
        } => Some((mean_log + std_dev_log * std_dev_log / 2.0).exp()),
        Distribution::NegativeBinomial {
            successes,
            probability,
        } => Some(successes as f64 * (1.0 - probability) / probability),
    };
    if value.is_some_and(|v| !v.is_finite()) {
        Err(StatsError::NumericalFailure)
    } else {
        Ok(value)
    }
}

fn validate_distribution(d: Distribution) -> StatsResult<()> {
    match d {
        Distribution::Normal { mean, std_dev }
            if !mean.is_finite() || !std_dev.is_finite() || std_dev <= 0.0 =>
        {
            Err(StatsError::InvalidParameter(
                "normal standard deviation must be positive and parameters finite".into(),
            ))
        }
        Distribution::Binomial {
            trials,
            probability,
        } => {
            if trials > 1_000_000 {
                return Err(StatsError::InvalidParameter(
                    "binomial trials are limited to 1,000,000".into(),
                ));
            }
            check_prob(probability)
        }
        Distribution::StudentT {
            degrees_freedom,
            shift,
            scale,
        } if !degrees_freedom.is_finite()
            || degrees_freedom <= 0.0
            || !shift.is_finite()
            || !scale.is_finite()
            || scale <= 0.0 =>
        {
            Err(StatsError::InvalidParameter(
                "t degrees of freedom and scale must be positive and parameters finite".into(),
            ))
        }
        Distribution::ChiSquare { degrees_freedom }
            if !degrees_freedom.is_finite() || degrees_freedom <= 0.0 =>
        {
            Err(StatsError::InvalidParameter(
                "chi-square degrees of freedom must be positive".into(),
            ))
        }
        Distribution::Geometric { probability } => check_prob(probability),
        Distribution::Poisson { lambda }
            if !lambda.is_finite() || lambda <= 0.0 || lambda > 100_000.0 =>
        {
            Err(StatsError::InvalidParameter(
                "Poisson lambda must be positive".into(),
            ))
        }
        Distribution::Uniform { min, max }
            if !min.is_finite() || !max.is_finite() || max <= min =>
        {
            Err(StatsError::InvalidParameter(
                "uniform max must exceed min and parameters must be finite".into(),
            ))
        }
        Distribution::Exponential { rate } if !rate.is_finite() || rate <= 0.0 => Err(
            StatsError::InvalidParameter("exponential rate must be positive".into()),
        ),
        Distribution::Gamma { shape, rate }
            if !shape.is_finite()
                || shape <= 0.0
                || shape > 10_000.0
                || !rate.is_finite()
                || rate <= 0.0 =>
        {
            Err(StatsError::InvalidParameter(
                "gamma shape must be in (0,10000] and rate positive".into(),
            ))
        }
        Distribution::Beta { alpha, beta }
            if !alpha.is_finite()
                || alpha <= 0.0
                || alpha > 1_000_000.0
                || !beta.is_finite()
                || beta <= 0.0
                || beta > 1_000_000.0 =>
        {
            Err(StatsError::InvalidParameter(
                "beta parameters must be in (0,1000000]".into(),
            ))
        }
        Distribution::F {
            numerator_df,
            denominator_df,
        } if !numerator_df.is_finite()
            || numerator_df <= 0.0
            || numerator_df > 1_000_000.0
            || !denominator_df.is_finite()
            || denominator_df <= 0.0
            || denominator_df > 1_000_000.0 =>
        {
            Err(StatsError::InvalidParameter(
                "F degrees of freedom must be in (0,1000000]".into(),
            ))
        }
        Distribution::LogNormal {
            mean_log,
            std_dev_log,
        } if !mean_log.is_finite() || !std_dev_log.is_finite() || std_dev_log <= 0.0 => {
            Err(StatsError::InvalidParameter(
                "log-normal parameters must be finite with positive log-scale standard deviation"
                    .into(),
            ))
        }
        Distribution::NegativeBinomial {
            successes,
            probability,
        } => {
            if successes == 0 || successes > 1_000_000 {
                return Err(StatsError::InvalidParameter(
                    "negative-binomial successes must be from 1 to 1,000,000".into(),
                ));
            }
            if probability <= 0.0 {
                return Err(StatsError::InvalidParameter(
                    "negative-binomial probability must be in (0,1]".into(),
                ));
            }
            check_prob(probability)
        }
        _ => Ok(()),
    }
}

pub fn pdf(d: Distribution, x: f64) -> StatsResult<f64> {
    let value = log_pdf(d, x)?.exp();
    if value.is_finite() {
        Ok(value)
    } else {
        Err(StatsError::NumericalFailure)
    }
}

/// Natural logarithm of a density or mass, computed before exponentiation.
/// A point outside the support has zero density and log density of negative infinity.
pub(crate) fn log_pdf(d: Distribution, x: f64) -> StatsResult<f64> {
    if !x.is_finite() {
        return Err(StatsError::NonFiniteInput);
    }
    validate_distribution(d)?;
    let log_sqrt_tau = 0.5 * std::f64::consts::TAU.ln();
    let zero = f64::NEG_INFINITY;
    Ok(match d {
        Distribution::Normal { mean, std_dev } => {
            let delta = x - mean;
            let z = if delta.is_finite() {
                delta / std_dev
            } else {
                x / std_dev - mean / std_dev
            };
            -0.5 * z * z - std_dev.ln() - log_sqrt_tau
        }
        Distribution::StudentT {
            degrees_freedom: v,
            shift,
            scale,
        } => {
            let delta = x - shift;
            let log_delta = if delta.is_finite() {
                delta.abs().ln()
            } else {
                (x / 2.0 - shift / 2.0).abs().ln() + std::f64::consts::LN_2
            };
            let log_ratio = 2.0 * (log_delta - scale.ln()) - v.ln();
            ln_gamma((v + 1.0) / 2.0)
                - ln_gamma(v / 2.0)
                - 0.5 * (v * std::f64::consts::PI).ln()
                - scale.ln()
                - (v + 1.0) / 2.0 * log_one_plus_exp(log_ratio)
        }
        Distribution::ChiSquare { degrees_freedom: v } => {
            if x < 0.0 {
                zero
            } else if x == 0.0 {
                boundary_log_density(v / 2.0, -std::f64::consts::LN_2)?
            } else {
                (v / 2.0 - 1.0) * x.ln()
                    - x / 2.0
                    - (v / 2.0) * std::f64::consts::LN_2
                    - ln_gamma(v / 2.0)
            }
        }
        Distribution::Binomial {
            trials,
            probability,
        } => {
            let k = x.round();
            if k < 0.0 || k > trials as f64 {
                zero
            } else {
                binomial_log_mass(trials, k as u64, probability)
            }
        }
        Distribution::Poisson { lambda } => {
            let k = x.round();
            if !(0.0..=1_000_000.0).contains(&k) {
                zero
            } else {
                k * lambda.ln() - lambda - ln_gamma(k + 1.0)
            }
        }
        Distribution::Geometric { probability } => {
            let k = x.round();
            if k < 1.0 || probability == 0.0 {
                zero
            } else if probability == 1.0 {
                if k == 1.0 { 0.0 } else { zero }
            } else {
                probability.ln() + (k - 1.0) * (-probability).ln_1p()
            }
        }
        Distribution::Uniform { min, max } => {
            if x < min || x > max {
                zero
            } else {
                let span = max - min;
                if span.is_finite() {
                    -span.ln()
                } else {
                    -(max / 2.0 - min / 2.0).ln() - std::f64::consts::LN_2
                }
            }
        }
        Distribution::Exponential { rate } => {
            if x < 0.0 {
                zero
            } else {
                rate.ln() - rate * x
            }
        }
        Distribution::Gamma { shape, rate } => {
            if x < 0.0 {
                zero
            } else if x == 0.0 {
                boundary_log_density(shape, rate.ln())?
            } else {
                (shape - 1.0) * x.ln() + shape * rate.ln() - rate * x - ln_gamma(shape)
            }
        }
        Distribution::Beta { alpha, beta } => {
            let normalization = ln_gamma(alpha + beta) - ln_gamma(alpha) - ln_gamma(beta);
            if !(0.0..=1.0).contains(&x) {
                zero
            } else if x == 0.0 || x == 1.0 {
                boundary_log_density(if x == 0.0 { alpha } else { beta }, normalization)?
            } else {
                (alpha - 1.0) * x.ln() + (beta - 1.0) * (-x).ln_1p() + normalization
            }
        }
        Distribution::F {
            numerator_df,
            denominator_df,
        } => {
            if x < 0.0 {
                zero
            } else if x == 0.0 {
                boundary_log_density(numerator_df / 2.0, 0.0)?
            } else {
                let a = numerator_df / 2.0;
                let b = denominator_df / 2.0;
                let log_ratio = numerator_df.ln() + x.ln() - denominator_df.ln();
                a * (numerator_df.ln() - denominator_df.ln()) + (a - 1.0) * x.ln()
                    - (a + b) * log_one_plus_exp(log_ratio)
                    - (ln_gamma(a) + ln_gamma(b) - ln_gamma(a + b))
            }
        }
        Distribution::LogNormal {
            mean_log,
            std_dev_log,
        } => {
            if x <= 0.0 {
                zero
            } else {
                let z = (x.ln() - mean_log) / std_dev_log;
                -0.5 * z * z - x.ln() - std_dev_log.ln() - log_sqrt_tau
            }
        }
        Distribution::NegativeBinomial {
            successes,
            probability,
        } => {
            if x < 0.0 || x > 1_000_000.0 || x.fract() != 0.0 {
                zero
            } else {
                negative_binomial_log_mass(successes, x as u64, probability)
            }
        }
    })
}

fn boundary_log_density(shape: f64, at_one: f64) -> StatsResult<f64> {
    if shape < 1.0 {
        Err(StatsError::NumericalFailure)
    } else if shape == 1.0 {
        Ok(at_one)
    } else {
        Ok(f64::NEG_INFINITY)
    }
}

fn log_one_plus_exp(x: f64) -> f64 {
    x.max(0.0) + (-x.abs()).exp().ln_1p()
}

pub fn cdf(d: Distribution, x: f64) -> StatsResult<f64> {
    let value = cdf_unchecked(d, x)?;
    if value.is_finite() {
        Ok(value.clamp(0.0, 1.0))
    } else {
        Err(StatsError::NumericalFailure)
    }
}

fn cdf_unchecked(d: Distribution, x: f64) -> StatsResult<f64> {
    if !x.is_finite() {
        return Err(StatsError::NonFiniteInput);
    }
    validate_distribution(d)?;
    match d {
        Distribution::Normal { mean, std_dev } => {
            if !std_dev.is_finite() || std_dev <= 0.0 || !mean.is_finite() {
                return Err(StatsError::InvalidParameter(
                    "invalid normal parameters".into(),
                ));
            }
            let z = if (x - mean).is_finite() {
                (x - mean) / std_dev
            } else {
                x / std_dev - mean / std_dev
            };
            Ok(normal_survival(-z))
        }
        Distribution::StudentT {
            degrees_freedom: v,
            shift,
            scale,
        } => {
            let t = (x - shift) / scale;
            if v > NORMAL_T {
                return Ok(normal_survival(-t_as_normal(t, v)));
            }
            let ib = regularized_beta(v / (v + t * t), v / 2.0, 0.5);
            Ok(if t >= 0.0 { 1.0 - 0.5 * ib } else { 0.5 * ib })
        }
        Distribution::ChiSquare { degrees_freedom: v } => Ok(if x <= 0.0 {
            0.0
        } else {
            regularized_gamma_p(v / 2.0, x / 2.0)
        }),
        Distribution::Uniform { min, max } => {
            if max <= min {
                return Err(StatsError::InvalidParameter(
                    "uniform max must exceed min".into(),
                ));
            }
            Ok(((x / 2.0 - min / 2.0) / (max / 2.0 - min / 2.0)).clamp(0.0, 1.0))
        }
        Distribution::Exponential { rate } => {
            if rate <= 0.0 {
                return Err(StatsError::InvalidParameter(
                    "exponential rate must be positive".into(),
                ));
            }
            Ok(if x < 0.0 { 0.0 } else { -(-rate * x).exp_m1() })
        }
        Distribution::Binomial {
            trials,
            probability,
        } => {
            check_prob(probability)?;
            if x < 0.0 {
                return Ok(0.0);
            }
            let k = (x.floor() as u64).min(trials);
            if probability == 0.0 {
                return Ok(1.0);
            }
            if probability == 1.0 {
                return Ok(if k == trials { 1.0 } else { 0.0 });
            }
            if k >= trials {
                return Ok(1.0);
            }
            let mean = trials as f64 * probability;
            if trials > 100_000
                && (k as f64) < mean
                && let Some(tail) = binomial_tail_sum(trials, probability, k, true)
            {
                return Ok(tail);
            }
            Ok(regularized_beta(
                1.0 - probability,
                (trials - k) as f64,
                k as f64 + 1.0,
            ))
        }
        Distribution::Poisson { lambda } => {
            if lambda <= 0.0 || !lambda.is_finite() {
                return Err(StatsError::InvalidParameter(
                    "Poisson lambda must be positive".into(),
                ));
            }
            if x < 0.0 {
                return Ok(0.0);
            }
            let k = x.floor();
            if k >= 1_000_000.0 {
                return Ok(1.0);
            }
            if lambda > 1_000.0
                && k < lambda
                && let Some(tail) = poisson_tail_sum(lambda, k as u64, true)
            {
                return Ok(tail);
            }
            Ok(regularized_gamma_q(k + 1.0, lambda))
        }
        Distribution::Geometric { probability } => {
            if probability == 0.0 {
                return Ok(0.0);
            }
            if probability == 1.0 {
                return Ok(if x < 1.0 { 0.0 } else { 1.0 });
            }
            if x < 1.0 {
                Ok(0.0)
            } else {
                Ok((-(x.floor() * (-probability).ln_1p()).exp_m1()).clamp(0.0, 1.0))
            }
        }
        Distribution::Gamma { shape, rate } => Ok(if x <= 0.0 {
            0.0
        } else if rate * x == f64::INFINITY {
            1.0
        } else {
            regularized_gamma_p(shape, rate * x)
        }),
        Distribution::Beta { alpha, beta } => Ok(regularized_beta(x, alpha, beta)),
        Distribution::F {
            numerator_df,
            denominator_df,
        } => {
            if x <= 0.0 {
                Ok(0.0)
            } else {
                let log_ratio = numerator_df.ln() + x.ln() - denominator_df.ln();
                let z = if log_ratio >= 0.0 {
                    1.0 / (1.0 + (-log_ratio).exp())
                } else {
                    let ratio = log_ratio.exp();
                    ratio / (1.0 + ratio)
                };
                Ok(regularized_beta(
                    z,
                    numerator_df / 2.0,
                    denominator_df / 2.0,
                ))
            }
        }
        Distribution::LogNormal {
            mean_log,
            std_dev_log,
        } => Ok(if x <= 0.0 {
            0.0
        } else {
            normal_survival(-((x.ln() - mean_log) / std_dev_log))
        }),
        Distribution::NegativeBinomial {
            successes,
            probability,
        } => {
            if x < 0.0 {
                Ok(0.0)
            } else if probability == 1.0 {
                Ok(1.0)
            } else {
                Ok(regularized_beta(
                    probability,
                    successes as f64,
                    x.floor() + 1.0,
                ))
            }
        }
    }
}

pub fn survival_function(d: Distribution, x: f64) -> StatsResult<f64> {
    if !x.is_finite() {
        return Err(StatsError::NonFiniteInput);
    }
    validate_distribution(d)?;
    let out = match d {
        Distribution::Normal { mean, std_dev } => normal_survival((x - mean) / std_dev),
        Distribution::StudentT {
            degrees_freedom: v,
            shift,
            scale,
        } => {
            let t = (x - shift) / scale;
            if v > NORMAL_T {
                normal_survival(t_as_normal(t, v))
            } else {
                let tail = 0.5 * regularized_beta(v / (v + t.abs() * t.abs()), v / 2.0, 0.5);
                if t >= 0.0 { tail } else { 1.0 - tail }
            }
        }
        Distribution::ChiSquare { degrees_freedom: v } => {
            if x <= 0.0 {
                1.0
            } else {
                regularized_gamma_q(v / 2.0, x / 2.0)
            }
        }
        Distribution::Uniform { min, max } => {
            if x <= min {
                1.0
            } else if x >= max {
                0.0
            } else {
                (max / 2.0 - x / 2.0) / (max / 2.0 - min / 2.0)
            }
        }
        Distribution::Exponential { rate } => {
            if x <= 0.0 {
                1.0
            } else {
                (-rate * x).exp()
            }
        }
        Distribution::Gamma { shape, rate } => {
            if x <= 0.0 {
                1.0
            } else {
                regularized_gamma_q(shape, rate * x)
            }
        }
        Distribution::Beta { alpha, beta } => {
            if x <= 0.0 {
                1.0
            } else if x >= 1.0 {
                0.0
            } else {
                regularized_beta(1.0 - x, beta, alpha)
            }
        }
        Distribution::F {
            numerator_df,
            denominator_df,
        } => {
            if x <= 0.0 {
                1.0
            } else {
                let log_ratio = denominator_df.ln() - numerator_df.ln() - x.ln();
                let z = if log_ratio >= 0.0 {
                    1.0 / (1.0 + (-log_ratio).exp())
                } else {
                    let r = log_ratio.exp();
                    r / (1.0 + r)
                };
                regularized_beta(z, denominator_df / 2.0, numerator_df / 2.0)
            }
        }
        Distribution::LogNormal {
            mean_log,
            std_dev_log,
        } => {
            if x <= 0.0 {
                1.0
            } else {
                normal_survival((x.ln() - mean_log) / std_dev_log)
            }
        }
        Distribution::Binomial {
            trials,
            probability,
        } => {
            if x < 0.0 {
                1.0
            } else {
                let k = x.floor() as u64;
                if k >= trials || probability == 0.0 {
                    0.0
                } else if probability == 1.0 {
                    1.0
                } else {
                    if trials > 100_000
                        && (k as f64) >= trials as f64 * probability
                        && let Some(tail) = binomial_tail_sum(trials, probability, k, false)
                    {
                        tail
                    } else {
                        regularized_beta(probability, (k + 1) as f64, (trials - k) as f64)
                    }
                }
            }
        }
        Distribution::Poisson { lambda } => {
            if x < 0.0 {
                1.0
            } else {
                let k = x.floor();
                if k >= 1_000_000.0 {
                    0.0
                } else if lambda > 1_000.0
                    && k >= lambda
                    && let Some(tail) = poisson_tail_sum(lambda, k as u64, false)
                {
                    tail
                } else {
                    regularized_gamma_p(k + 1.0, lambda)
                }
            }
        }
        Distribution::Geometric { probability } => {
            if x < 1.0 {
                1.0
            } else if probability == 1.0 {
                0.0
            } else {
                (x.floor() * (-probability).ln_1p()).exp()
            }
        }
        Distribution::NegativeBinomial {
            successes,
            probability,
        } => {
            if x < 0.0 {
                1.0
            } else if probability == 1.0 {
                0.0
            } else {
                regularized_beta(1.0 - probability, x.floor() + 1.0, successes as f64)
            }
        }
    };
    if out.is_finite() {
        Ok(out.clamp(0.0, 1.0))
    } else {
        Err(StatsError::NumericalFailure)
    }
}

/// Above these degrees of freedom `v / (v + t^2)` loses the digits of `t`.
const NORMAL_T: f64 = 1e7;
/// The standard normal deviate with the same tail as Student's `t`, to order `v^-2`.
fn t_as_normal(t: f64, v: f64) -> f64 {
    t * (1.0 - 0.25 / v) / (1.0 + t * t / (2.0 * v)).sqrt()
}

fn normal_survival(z: f64) -> f64 {
    let x = z.abs() / std::f64::consts::SQRT_2;
    let tail = 0.5 * erfc_positive(x);
    if z >= 0.0 { tail } else { 1.0 - tail }
}

fn erfc_positive(x: f64) -> f64 {
    crate::special::erfc(x)
}
pub fn inverse_cdf(d: Distribution, p: f64) -> StatsResult<f64> {
    let value = inverse_cdf_unchecked(d, p)?;
    if value.is_finite() {
        Ok(value)
    } else {
        Err(StatsError::NumericalFailure)
    }
}

fn inverse_cdf_unchecked(d: Distribution, p: f64) -> StatsResult<f64> {
    check_prob(p)?;
    validate_distribution(d)?;
    if p == 0.0 {
        return Ok(match d {
            Distribution::Normal { .. } => return Err(StatsError::NumericalFailure),
            Distribution::StudentT { .. } => return Err(StatsError::NumericalFailure),
            Distribution::ChiSquare { .. } => 0.0,
            Distribution::Geometric { probability } => {
                if probability == 0.0 {
                    return Err(StatsError::NumericalFailure);
                } else {
                    1.0
                }
            }
            Distribution::Uniform { min, .. } => min,
            Distribution::Exponential { .. } => 0.0,
            _ => 0.0,
        });
    }
    if p == 1.0 {
        match d {
            Distribution::Geometric { probability: 1.0 } => return Ok(1.0),
            Distribution::Binomial {
                probability: 0.0, ..
            } => return Ok(0.0),
            Distribution::Binomial {
                trials,
                probability: 1.0,
            } => return Ok(trials as f64),
            _ => {}
        }
        return Ok(match d {
            Distribution::Normal { .. } => return Err(StatsError::NumericalFailure),
            Distribution::StudentT { .. }
            | Distribution::ChiSquare { .. }
            | Distribution::Geometric { .. } => return Err(StatsError::NumericalFailure),
            Distribution::Uniform { max, .. } => max,
            Distribution::Exponential { .. } => return Err(StatsError::NumericalFailure),
            Distribution::Binomial { trials, .. } => trials as f64,
            Distribution::Poisson { .. } => return Err(StatsError::NumericalFailure),
            Distribution::Gamma { .. }
            | Distribution::F { .. }
            | Distribution::LogNormal { .. }
            | Distribution::NegativeBinomial { .. } => return Err(StatsError::NumericalFailure),
            Distribution::Beta { .. } => 1.0,
        });
    }
    match d {
        Distribution::StudentT { shift, .. } if p == 0.5 => Ok(shift),
        Distribution::Normal { mean, std_dev } => {
            if !mean.is_finite() || !std_dev.is_finite() || std_dev <= 0.0 {
                return Err(StatsError::InvalidParameter(
                    "invalid normal parameters".into(),
                ));
            }
            Ok(mean + std_dev * inv_norm(p))
        }
        Distribution::StudentT {
            degrees_freedom,
            shift,
            scale,
        } => {
            let standard = |x| {
                cdf(
                    Distribution::StudentT {
                        degrees_freedom,
                        shift: 0.0,
                        scale: 1.0,
                    },
                    x,
                )
            };
            let mut lo = -1.0;
            let mut hi = 1.0;
            while standard(lo)? > p {
                lo *= 2.0;
                if !lo.is_finite() {
                    return Err(StatsError::NumericalFailure);
                }
            }
            while standard(hi)? < p {
                hi *= 2.0;
                if !hi.is_finite() {
                    return Err(StatsError::NumericalFailure);
                }
            }
            for _ in 0..100 {
                let mid = lo / 2.0 + hi / 2.0;
                if standard(mid)? < p {
                    lo = mid
                } else {
                    hi = mid
                }
            }
            Ok(shift + scale * (lo / 2.0 + hi / 2.0))
        }
        Distribution::ChiSquare { degrees_freedom } => {
            inverse_positive(d, p, degrees_freedom.max(1.0))
        }
        Distribution::Uniform { min, max } => {
            if !min.is_finite() || !max.is_finite() || max <= min {
                return Err(StatsError::InvalidParameter(
                    "uniform max must exceed min".into(),
                ));
            }
            Ok(min * (1.0 - p) + max * p)
        }
        Distribution::Exponential { rate } => {
            if rate <= 0.0 || !rate.is_finite() {
                return Err(StatsError::InvalidParameter(
                    "exponential rate must be positive".into(),
                ));
            }
            Ok(-(-p).ln_1p() / rate)
        }
        Distribution::Binomial {
            trials,
            probability,
        } => {
            check_prob(probability)?;
            let (mut lo, mut hi) = (0, trials);
            while lo < hi {
                let mid = lo + (hi - lo) / 2;
                if cdf(d, mid as f64)? >= quantile_target(p) {
                    hi = mid
                } else {
                    lo = mid + 1
                }
            }
            Ok(lo as f64)
        }
        Distribution::Poisson { lambda } => {
            if lambda <= 0.0 || !lambda.is_finite() {
                return Err(StatsError::InvalidParameter(
                    "Poisson lambda must be positive".into(),
                ));
            }
            let mut hi = (lambda.ceil() as u64).max(1);
            while cdf(d, hi as f64)? < quantile_target(p) {
                hi = hi
                    .checked_mul(2)
                    .filter(|v| *v <= 1_000_000)
                    .ok_or(StatsError::NumericalFailure)?;
            }
            let (mut lo, mut high) = (0_u64, hi);
            while lo < high {
                let mid = lo + (high - lo) / 2;
                if cdf(d, mid as f64)? >= quantile_target(p) {
                    high = mid;
                } else {
                    lo = mid + 1;
                }
            }
            Ok(lo as f64)
        }
        Distribution::Geometric { probability } => {
            if probability == 0.0 {
                return Err(StatsError::NumericalFailure);
            }
            if probability == 1.0 {
                Ok(1.0)
            } else {
                let trials = (-p).ln_1p() / (-probability).ln_1p();
                Ok((trials * (1.0 - 1e-12)).ceil().max(1.0))
            }
        }
        Distribution::Beta { .. } => {
            let (mut lo, mut hi) = (0.0, 1.0);
            for _ in 0..1100 {
                let mid = lo / 2.0 + hi / 2.0;
                if mid <= lo || mid >= hi {
                    break;
                }
                if cdf(d, mid)? < p { lo = mid } else { hi = mid }
            }
            Ok(lo / 2.0 + hi / 2.0)
        }
        Distribution::Gamma { shape, rate } => {
            inverse_positive(d, p, shape / rate + 10.0 * (shape.sqrt() / rate + 1.0))
        }
        Distribution::F { .. } => inverse_positive(d, p, 1.0),
        Distribution::LogNormal {
            mean_log,
            std_dev_log,
        } => Ok((mean_log + std_dev_log * inv_norm(p)).exp()),
        Distribution::NegativeBinomial { probability, .. } => {
            if probability == 1.0 {
                return Ok(0.0);
            }
            let mut hi = 1_u64;
            while cdf(d, hi as f64)? < quantile_target(p) && hi < 1_000_000 {
                hi = hi.saturating_mul(2).min(1_000_000);
            }
            if hi == 1_000_000 && cdf(d, hi as f64)? < quantile_target(p) {
                return Err(StatsError::NumericalFailure);
            }
            let (mut lo, mut high) = (0, hi);
            while lo < high {
                let mid = lo + (high - lo) / 2;
                if cdf(d, mid as f64)? >= quantile_target(p) {
                    high = mid
                } else {
                    lo = mid + 1
                }
            }
            Ok(lo as f64)
        }
    }
}
fn inverse_positive(d: Distribution, p: f64, initial_hi: f64) -> StatsResult<f64> {
    let (mut lo, mut hi) = (0.0, initial_hi.max(f64::MIN_POSITIVE));
    while cdf(d, hi)? < p {
        hi *= 2.0;
        if !hi.is_finite() {
            return Err(StatsError::NumericalFailure);
        }
    }
    for _ in 0..1100 {
        let mid = lo / 2.0 + hi / 2.0;
        if mid <= lo || mid >= hi {
            break;
        }
        if cdf(d, mid)? < p { lo = mid } else { hi = mid }
    }
    let answer = lo / 2.0 + hi / 2.0;
    if (cdf(d, answer)? - p).abs() > 1e-10 * p.max(1.0 - p).max(1e-300) {
        return Err(StatsError::NumericalFailure);
    }
    Ok(answer)
}
/// The cumulative probability a discrete quantile has to reach: `p` less the rounding error of a
/// computed CDF, so that an exact value such as P(X <= 2) = 1/2 counts.
fn quantile_target(p: f64) -> f64 {
    p - 1e-12 * p.min(1.0 - p)
}
fn check_prob(p: f64) -> StatsResult<()> {
    if p.is_finite() && (0.0..=1.0).contains(&p) {
        Ok(())
    } else {
        Err(StatsError::InvalidProbability)
    }
}
fn binomial_log_mass(n: u64, k: u64, p: f64) -> f64 {
    if p == 0.0 {
        return if k == 0 { 0.0 } else { f64::NEG_INFINITY };
    }
    if p == 1.0 {
        return if k == n { 0.0 } else { f64::NEG_INFINITY };
    }
    let mut logc = 0.0;
    for i in 0..k.min(n - k) {
        logc += ((n - i) as f64).ln() - ((i + 1) as f64).ln()
    }
    logc + k as f64 * p.ln() + (n - k) as f64 * (-p).ln_1p()
}
fn negative_binomial_log_mass(r: u64, k: u64, p: f64) -> f64 {
    if p == 1.0 {
        return if k == 0 { 0.0 } else { f64::NEG_INFINITY };
    }
    let mut log_choose = 0.0;
    let n = k + r - 1;
    for i in 0..k.min(n - k) {
        log_choose += ((n - i) as f64).ln() - ((i + 1) as f64).ln();
    }
    log_choose + k as f64 * (-p).ln_1p() + r as f64 * p.ln()
}
pub(crate) fn ln_gamma(z: f64) -> f64 {
    const C: [f64; 9] = [
        0.999_999_999_999_809_9,
        676.5203681218851,
        -1259.1392167224028,
        771.3234287776531,
        -176.6150291621406,
        12.507343278686905,
        -0.13857109526572012,
        9.984369578019572e-6,
        1.5056327351493116e-7,
    ];
    if z < 0.5 {
        return std::f64::consts::PI.ln()
            - (std::f64::consts::PI * z).sin().ln()
            - ln_gamma(1.0 - z);
    }
    let z = z - 1.0;
    let mut x = C[0];
    for (i, c) in C.iter().enumerate().skip(1) {
        x += c / (z + i as f64)
    }
    let t = z + 7.5;
    0.5 * (2.0 * std::f64::consts::PI).ln() + (z + 0.5) * t.ln() - t + x.ln()
}
/// Above this shape the series and continued fraction need more terms than their limits.
const ASYMPTOTIC_SHAPE: f64 = 1e5;
/// `P(a, x)`, or `Q(a, x)` when `upper`, by the leading term of Temme's uniform expansion; the
/// neglected terms are of order `a^-1.5`.
fn gamma_asymptotic(a: f64, x: f64, upper: bool) -> f64 {
    let mu = (x - a) / a;
    let phi = if mu.abs() < 0.01 {
        mu * mu * (0.5 - mu * (1.0 / 3.0 - mu * (0.25 - mu * (0.2 - mu / 6.0))))
    } else {
        mu - mu.ln_1p()
    };
    let eta = (2.0 * phi).sqrt().copysign(mu);
    let c0 = if mu.abs() < 1e-3 {
        -1.0 / 3.0 + eta / 12.0
    } else {
        1.0 / mu - 1.0 / eta
    };
    let sign = if upper { 1.0 } else { -1.0 };
    let correction = (-a * phi).exp() / (2.0 * std::f64::consts::PI * a).sqrt() * c0;
    (0.5 * crate::special::erfc(sign * eta * (a / 2.0).sqrt()) + sign * correction).clamp(0.0, 1.0)
}
fn regularized_gamma_p(a: f64, x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    if a > ASYMPTOTIC_SHAPE {
        return gamma_asymptotic(a, x, false);
    }
    if x < a + 1.0 {
        let mut ap = a;
        let mut term = 1.0 / a;
        let mut sum = term;
        for _ in 0..10000 {
            ap += 1.0;
            term *= x / ap;
            sum += term;
            if term.abs() < sum.abs() * 2e-15 {
                break;
            }
        }
        (sum * (-x + a * x.ln() - ln_gamma(a)).exp()).clamp(0.0, 1.0)
    } else {
        let tiny = 1e-300;
        let mut b = x + 1.0 - a;
        let mut c = 1.0 / tiny;
        let mut d = 1.0 / b;
        let mut h = d;
        for i in 1..10000 {
            let fi = i as f64;
            let an = -fi * (fi - a);
            b += 2.0;
            d = an * d + b;
            if d.abs() < tiny {
                d = tiny
            }
            c = b + an / c;
            if c.abs() < tiny {
                c = tiny
            }
            d = 1.0 / d;
            let delta = d * c;
            h *= delta;
            if (delta - 1.0).abs() < 2e-15 {
                break;
            }
        }
        1.0 - (-x + a * x.ln() - ln_gamma(a)).exp() * h
    }
}
fn regularized_gamma_q(a: f64, x: f64) -> f64 {
    if x <= 0.0 {
        return 1.0;
    }
    if a > ASYMPTOTIC_SHAPE {
        return gamma_asymptotic(a, x, true);
    }
    if x < a + 1.0 {
        return (1.0 - regularized_gamma_p(a, x)).clamp(0.0, 1.0);
    }
    let tiny = 1e-300;
    let mut b = x + 1.0 - a;
    let mut c = 1.0 / tiny;
    let mut d = 1.0 / b;
    let mut h = d;
    for i in 1..10000 {
        let fi = i as f64;
        let an = -fi * (fi - a);
        b += 2.0;
        d = an * d + b;
        if d.abs() < tiny {
            d = tiny;
        }
        c = b + an / c;
        if c.abs() < tiny {
            c = tiny;
        }
        d = 1.0 / d;
        let delta = d * c;
        h *= delta;
        if (delta - 1.0).abs() < 2e-15 {
            break;
        }
    }
    ((-x + a * x.ln() - ln_gamma(a)).exp() * h).clamp(0.0, 1.0)
}
fn beta_fraction(a: f64, b: f64, x: f64) -> f64 {
    let max = 10_000;
    let eps = 3e-14;
    let fpmin = 1e-300;
    let qab = a + b;
    let qap = a + 1.0;
    let qam = a - 1.0;
    let mut c = 1.0;
    let mut d = 1.0 - qab * x / qap;
    if d.abs() < fpmin {
        d = fpmin
    }
    d = 1.0 / d;
    let mut h = d;
    for m in 1..=max {
        let m2 = 2 * m;
        let mut aa = m as f64 * (b - m as f64) * x / ((qam + m2 as f64) * (a + m2 as f64));
        d = 1.0 + aa * d;
        if d.abs() < fpmin {
            d = fpmin
        }
        c = 1.0 + aa / c;
        if c.abs() < fpmin {
            c = fpmin
        }
        d = 1.0 / d;
        h *= d * c;
        aa = -(a + m as f64) * (qab + m as f64) * x / ((a + m2 as f64) * (qap + m2 as f64));
        d = 1.0 + aa * d;
        if d.abs() < fpmin {
            d = fpmin
        }
        c = 1.0 + aa / c;
        if c.abs() < fpmin {
            c = fpmin
        }
        d = 1.0 / d;
        let delta = d * c;
        h *= delta;
        if (delta - 1.0).abs() < eps {
            break;
        }
    }
    h
}
fn binomial_log_pmf(n: u64, p: f64, k: u64) -> f64 {
    if k == 0 {
        return n as f64 * (-p).ln_1p();
    }
    if k == n {
        return n as f64 * p.ln();
    }
    let nf = n as f64;
    let kf = k as f64;
    let rf = kf / nf;
    let qf = 1.0 - rf;
    let divergence = rf * ((rf - p) / p).ln_1p() + qf * ((p - rf) / (1.0 - p)).ln_1p();
    -nf * divergence - 0.5 * (2.0 * std::f64::consts::PI * nf * rf * qf).ln()
        + stirling_correction(nf)
        - stirling_correction(kf)
        - stirling_correction(nf - kf)
}

fn binomial_tail_sum(n: u64, p: f64, k: u64, lower: bool) -> Option<f64> {
    let first = if lower { k } else { k.checked_add(1)? };
    if first > n {
        return Some(0.0);
    }
    let mut term = binomial_log_pmf(n, p, first).exp();
    let mut sum = term;
    let mut index = first;
    for _ in 0..100_000 {
        if term <= sum * 2.0e-16 {
            return Some(sum.clamp(0.0, 1.0));
        }
        if lower {
            if index == 0 {
                return Some(sum.clamp(0.0, 1.0));
            }
            let ratio = index as f64 / (n - index + 1) as f64 * (1.0 - p) / p;
            if ratio >= 1.0 {
                return None;
            }
            term *= ratio;
            index -= 1;
        } else {
            if index >= n {
                return Some(sum.clamp(0.0, 1.0));
            }
            let ratio = (n - index) as f64 / (index + 1) as f64 * p / (1.0 - p);
            if ratio >= 1.0 {
                return None;
            }
            term *= ratio;
            index += 1;
        }
        sum += term;
        if !sum.is_finite() {
            return None;
        }
    }
    None
}

fn poisson_tail_sum(lambda: f64, k: u64, lower: bool) -> Option<f64> {
    let first = if lower { k } else { k.checked_add(1)? };
    let mut term = poisson_log_pmf(lambda, first).exp();
    let mut sum = term;
    let mut index = first;
    for _ in 0..100_000 {
        if term <= sum * 2.0e-16 {
            return Some(sum.clamp(0.0, 1.0));
        }
        if lower {
            if index == 0 {
                return Some(sum.clamp(0.0, 1.0));
            }
            let ratio = index as f64 / lambda;
            if ratio >= 1.0 {
                return None;
            }
            term *= ratio;
            index -= 1;
        } else {
            let ratio = lambda / (index + 1) as f64;
            if ratio >= 1.0 {
                return None;
            }
            term *= ratio;
            index += 1;
        }
        sum += term;
        if !sum.is_finite() {
            return None;
        }
    }
    None
}

fn poisson_log_pmf(lambda: f64, k: u64) -> f64 {
    if k == 0 {
        return -lambda;
    }
    let k = k as f64;
    let ratio = (k - lambda) / lambda;
    let divergence = if ratio.abs() < 0.01 {
        let mut sum = 0.0;
        let mut power = ratio * ratio;
        for order in 2..=18 {
            let signed = if order % 2 == 0 { power } else { -power };
            sum += signed / (order * (order - 1)) as f64;
            power *= ratio;
        }
        sum
    } else {
        (1.0 + ratio) * ratio.ln_1p() - ratio
    };
    -lambda * divergence - 0.5 * (2.0 * std::f64::consts::PI * k).ln() - stirling_correction(k)
}

fn stirling_correction(value: f64) -> f64 {
    let inv = 1.0 / value;
    let inv2 = inv * inv;
    inv * (1.0 / 12.0
        + inv2 * (-1.0 / 360.0 + inv2 * (1.0 / 1260.0 + inv2 * (-1.0 / 1680.0 + inv2 / 1188.0))))
}
fn beta_log_prefactor(x: f64, a: f64, b: f64) -> f64 {
    let total = a + b;
    if a >= 8.0 && b >= 8.0 {
        let a_fraction = a / total;
        let b_fraction = b / total;
        let log_shape = 0.5 * (a.ln() + b.ln() - total.ln() - (2.0 * std::f64::consts::PI).ln());
        let correction =
            stirling_correction(total) - stirling_correction(a) - stirling_correction(b);
        let displacement = a * ((x - a_fraction) / a_fraction).ln_1p()
            + b * (((1.0 - x) - b_fraction) / b_fraction).ln_1p();
        log_shape + correction + displacement
    } else {
        ln_gamma(total) - ln_gamma(a) - ln_gamma(b) + a * x.ln() + b * (-x).ln_1p()
    }
}
fn regularized_beta(x: f64, a: f64, b: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let bt = beta_log_prefactor(x, a, b).exp();
    if x < (a + 1.0) / (a + b + 2.0) {
        bt * beta_fraction(a, b, x) / a
    } else {
        1.0 - bt * beta_fraction(b, a, 1.0 - x) / b
    }
    .clamp(0.0, 1.0)
}

fn inv_norm(p: f64) -> f64 {
    let a = [
        -3.969683028665376e1,
        2.209460984245205e2,
        -2.759285104469687e2,
        1.38357751867269e2,
        -3.066479806614716e1,
        2.506628277459239,
    ];
    let b = [
        -5.447609879822406e1,
        1.615858368580409e2,
        -1.556989798598866e2,
        6.680131188771972e1,
        -1.328068155288572e1,
    ];
    let c = [
        -7.784894002430293e-3,
        -3.223964580411365e-1,
        -2.400758277161838,
        -2.549732539343734,
        4.374664141464968,
        2.938163982698783,
    ];
    let d = [
        7.784695709041462e-3,
        3.224671290700398e-1,
        2.445134137142996,
        3.754408661907416,
    ];
    let q;
    let r;
    if p < 0.02425 {
        q = (-2.0 * p.ln()).sqrt();
        (((((c[0] * q + c[1]) * q + c[2]) * q + c[3]) * q + c[4]) * q + c[5])
            / ((((d[0] * q + d[1]) * q + d[2]) * q + d[3]) * q + 1.0)
    } else if p > 1.0 - 0.02425 {
        q = (-2.0 * (1.0 - p).ln()).sqrt();
        -(((((c[0] * q + c[1]) * q + c[2]) * q + c[3]) * q + c[4]) * q + c[5])
            / ((((d[0] * q + d[1]) * q + d[2]) * q + d[3]) * q + 1.0)
    } else {
        q = p - 0.5;
        r = q * q;
        (((((a[0] * r + a[1]) * r + a[2]) * r + a[3]) * r + a[4]) * r + a[5]) * q
            / (((((b[0] * r + b[1]) * r + b[2]) * r + b[3]) * r + b[4]) * r + 1.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SeededRng {
    state: u64,
}
impl SeededRng {
    pub fn new(seed: u64) -> Self {
        Self { state: seed }
    }
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        z ^ (z >> 31)
    }
    pub fn uniform(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64) * (1.0 / 9007199254740992.0)
    }
    pub fn sample(&mut self, d: Distribution) -> StatsResult<f64> {
        validate_distribution(d)?;
        match d {
            Distribution::Normal { mean, std_dev } => Ok(mean
                + std_dev * inv_norm(self.uniform().clamp(f64::MIN_POSITIVE, 1.0 - f64::EPSILON))),
            _ => inverse_cdf(d, self.uniform()),
        }
    }
    pub fn random_values(&mut self, count: usize) -> StatsResult<Vec<f64>> {
        if count > 10_000 {
            return Err(StatsError::InvalidParameter(
                "sample count exceeds 10,000".into(),
            ));
        }
        Ok((0..count).map(|_| self.uniform()).collect())
    }
    pub fn sample_many(&mut self, d: Distribution, count: usize) -> StatsResult<Vec<f64>> {
        let cap = if matches!(
            d,
            Distribution::Gamma { .. }
                | Distribution::Beta { .. }
                | Distribution::F { .. }
                | Distribution::NegativeBinomial { .. }
        ) {
            100
        } else {
            10_000
        };
        if count > cap {
            return Err(StatsError::InvalidParameter(format!(
                "sample count exceeds {cap} for this distribution"
            )));
        }
        validate_distribution(d)?;
        (0..count).map(|_| self.sample(d)).collect()
    }
    pub fn sample_list(&mut self, values: &[f64], count: usize) -> StatsResult<Vec<f64>> {
        if values.is_empty() {
            return Err(StatsError::EmptyData);
        }
        if values.len() > 10_000 || count > 10_000 {
            return Err(StatsError::InvalidParameter(
                "list/sample size exceeds 10,000".into(),
            ));
        }
        if values.iter().any(|v| !v.is_finite()) {
            return Err(StatsError::NonFiniteInput);
        }
        Ok((0..count)
            .map(|_| values[(self.uniform() * values.len() as f64) as usize])
            .collect())
    }
    pub fn shuffle(&mut self, values: &mut [f64]) -> StatsResult<()> {
        if values.len() > 10_000 {
            return Err(StatsError::InvalidParameter(
                "shuffle size exceeds 10,000".into(),
            ));
        }
        if values.iter().any(|v| !v.is_finite()) {
            return Err(StatsError::NonFiniteInput);
        }
        for i in (1..values.len()).rev() {
            let j = (self.uniform() * (i + 1) as f64) as usize;
            values.swap(i, j)
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn discrete_sample_fallback_skips_zero_weight() {
        let d = DiscreteDistribution { values: vec![1.0, 2.0], weights: Some(vec![1.0, 0.0]) };
        let mut rng = SeededRng::new(1);
        for _ in 0..50 {
            assert_eq!(d.sample(&mut rng).unwrap(), 1.0);
        }
    }
    use std::collections::BTreeMap;

    #[test]
    fn discrete_inverse_cdf_skips_zero_weights() {
        let d = super::DiscreteDistribution {
            values: vec![1.0, 2.0],
            weights: Some(vec![0.0, 1.0]),
        };
        assert_eq!(d.inverse_cdf(0.0).unwrap(), 2.0);
        let d = super::DiscreteDistribution {
            values: vec![1.0, 2.0, 3.0, 4.0],
            weights: Some(vec![0.1, 0.2, 0.7, 0.0]),
        };
        assert_eq!(d.inverse_cdf(1.0).unwrap(), 3.0);
    }

    fn modes_by_map(data: &[f64]) -> Vec<f64> {
        let (mut modes, mut max_count) = (Vec::new(), 0usize);
        let mut frequencies = BTreeMap::<u64, (f64, usize)>::new();
        for &x in data {
            let entry = frequencies
                .entry(if x == 0.0 { 0 } else { x.to_bits() })
                .or_insert((x, 0));
            entry.1 += 1;
        }
        for (_, (x, count)) in frequencies {
            if count > max_count {
                max_count = count;
                modes.clear();
                modes.push(x);
            } else if count == max_count {
                modes.push(x);
            }
        }
        if max_count == 1 {
            modes.clear();
        }
        modes.sort_by(f64::total_cmp);
        modes
    }

    #[test]
    fn run_length_modes_match_the_map_implementation() {
        let mut state = 0x9e3779b97f4a7c15u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        let pool = [0.0, -0.0, 1.0, -1.0, 2.5, f64::INFINITY, f64::NEG_INFINITY, 1e300, 7.0];
        for _ in 0..4000 {
            let len = 1 + (next() % 12) as usize;
            let wide = next() % 3 == 0;
            let data: Vec<f64> = (0..len)
                .map(|_| {
                    if wide {
                        (next() % 1000) as f64 / 7.0
                    } else {
                        pool[(next() % pool.len() as u64) as usize]
                    }
                })
                .collect();
            let mut sorted = data.clone();
            sorted.sort_by(f64::total_cmp);
            let (a, b) = (modes_by_map(&data), modes_of_sorted(&data, &sorted));
            let bits = |v: &[f64]| v.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
            assert_eq!(bits(&a), bits(&b), "{data:?}");
        }
    }

    use super::*;
    #[test]
    fn descriptive_and_validation() {
        let s = summarize(&[1., 2., 2., 4., 5.]).unwrap();
        assert_eq!(s.mean, 2.8);
        assert_eq!(s.median, 2.);
        assert_eq!(s.modes, vec![2.]);
        assert!((s.variance_sample.unwrap() - 2.7).abs() < 1e-12);
        assert!(quantile(&[], 0.5).is_err());
        assert!(mean(&[f64::NAN]).is_err());
    }
    #[test]
    fn scaled_summaries_keep_finite_extreme_results() {
        assert_eq!(mean(&[1.0e308, 1.0e308]).unwrap(), 1.0e308);
        assert_eq!(mean(&[-1.0e308, 1.0e308]).unwrap(), 0.0);
        assert_eq!(
            mean_absolute_deviation(&[-1.0e308, 1.0e308]).unwrap(),
            1.0e308
        );
        assert!(
            (correlation(&[-1.0e308, 1.0e308], &[-1.0e308, 1.0e308]).unwrap() - 1.0).abs() < 1e-12
        );
        assert_eq!(summarize(&[0.0, 0.0]).unwrap().variance_population, 0.0);
    }
    #[test]
    fn paired_and_boxplot() {
        assert!((correlation(&[1., 2., 3.], &[2., 4., 6.]).unwrap() - 1.).abs() < 1e-12);
        assert_eq!(
            box_plot(&[1., 2., 3., 4., 5., 100.]).unwrap().outliers,
            vec![100.]
        );
        assert!(covariance(&[1.], &[], false).is_err());
    }
    #[test]
    fn distributions() {
        let n = Distribution::Normal {
            mean: 0.,
            std_dev: 1.,
        };
        assert!((cdf(n, 0.).unwrap() - 0.5).abs() < 1e-6);
        assert!((inverse_cdf(n, 0.975).unwrap() - 1.9599639).abs() < 1e-5);
        let e = Distribution::Exponential { rate: 2. };
        assert!((inverse_cdf(e, 0.5).unwrap() - std::f64::consts::LN_2 / 2.).abs() < 1e-12);
        assert!(
            (pdf(
                Distribution::Binomial {
                    trials: 4,
                    probability: 0.5
                },
                2.
            )
            .unwrap()
                - 0.375)
                .abs()
                < 1e-12
        );
        assert!((cdf(n, -8.0).unwrap() - 6.220_960_574_271_78e-16).abs() < 1e-21);
        assert!((survival_function(n, 8.0).unwrap() - 6.220_960_574_271_78e-16).abs() < 1e-21);
        assert!(
            (cdf(Distribution::Exponential { rate: 1.0 }, 1e-20).unwrap() - 1e-20).abs() < 1e-35
        );
        assert!(
            (cdf(Distribution::Geometric { probability: 1e-20 }, 1.0).unwrap() - 1e-20).abs()
                < 1e-35
        );
        let f = Distribution::F {
            numerator_df: 1_000_000.0,
            denominator_df: 1_000_000.0,
        };
        assert!((cdf(f, 1.0).unwrap() - 0.5).abs() < 1e-5);
        assert!(pdf(f, f64::MAX).unwrap().is_finite());
    }
    #[test]
    fn large_binomial_and_poisson_cdfs_use_incomplete_beta_gamma() {
        let binomial = Distribution::Binomial {
            trials: 1000,
            probability: 0.99,
        };
        assert!((cdf(binomial, 990.0).unwrap() - 0.542_699_407_825_110_3).abs() < 2e-12);
        assert!(
            (cdf(binomial, 990.0).unwrap() + survival_function(binomial, 990.0).unwrap() - 1.0)
                .abs()
                < 2e-12
        );

        let poisson = Distribution::Poisson { lambda: 1000.0 };
        assert!((cdf(poisson, 1000.0).unwrap() - 0.508_409_367_168_506).abs() < 2e-12);
        assert!(
            (survival_function(poisson, 1080.0).unwrap() - 0.005_904_864_107_094_204).abs() < 2e-12
        );

        let large_binomial = Distribution::Binomial {
            trials: 1_000_000,
            probability: 0.5,
        };
        assert!((cdf(large_binomial, 500_000.0).unwrap() - 0.500_398_942_180_665_8).abs() < 2e-8);
        let rare_binomial = Distribution::Binomial {
            trials: 1_000_000,
            probability: 0.01,
        };
        let rare_left = cdf(rare_binomial, 9_300.0).unwrap();
        assert!(
            (rare_left - 5.711_348_596_888_505e-13).abs() < 2e-25,
            "rare binomial left tail: {rare_left}"
        );
        assert!(
            (survival_function(rare_binomial, 10_700.0).unwrap() - 1.667_414_929_488_267e-12).abs()
                < 3e-25
        );
        let large_poisson = Distribution::Poisson { lambda: 100_000.0 };
        assert!((cdf(large_poisson, 100_000.0).unwrap() - 0.500_841_043_099_339_9).abs() < 2e-8);
        let poisson_left = cdf(large_poisson, 97_500.0).unwrap();
        assert!(
            (poisson_left - 1.036_830_243_519_817e-15).abs() < 2e-26,
            "large Poisson left tail: {poisson_left}"
        );
        let poisson_right = survival_function(large_poisson, 102_500.0).unwrap();
        assert!(
            (poisson_right - 1.701_191_763_026_484e-15).abs() < 2e-26,
            "large Poisson right tail: {poisson_right}"
        );
    }
    #[test]
    fn spread_survives_large_offsets() {
        let x = [1700000000001.0, 1700000000002.0, 1700000000003.0];
        assert_eq!(covariance(&x, &[1.0, 2.0, 3.0], true).unwrap(), 1.0);
        assert!((mean_absolute_deviation(&x).unwrap() - 2.0 / 3.0).abs() < 1e-12);
        assert!((summarize(&x).unwrap().std_dev_sample.unwrap() - 1.0).abs() < 1e-12);
    }
    #[test]
    fn chi_square_and_t_stay_accurate_at_extremes() {
        let chi = |degrees_freedom| Distribution::ChiSquare { degrees_freedom };
        let tail = inverse_cdf(chi(1.0), 1e-21).unwrap();
        let exact = 1e-42 * std::f64::consts::FRAC_PI_2;
        assert!((tail / exact - 1.0).abs() < 1e-9, "{tail}");
        let median = inverse_cdf(chi(0.005), 0.5).unwrap();
        assert!((cdf(chi(0.005), median).unwrap() - 0.5).abs() < 1e-9);
        for df in [2.1e5_f64, 1e8, 1e9] {
            // Wilson-Hilferty's mean-point value, with error O(1/df).
            let want = 0.5 + (2.0 / df).sqrt() / (3.0 * std::f64::consts::TAU.sqrt());
            let got = cdf(chi(df), df).unwrap();
            assert!((got - want).abs() < 1e-7, "{df}: {got}");
            assert!((survival_function(chi(df), df).unwrap() + got - 1.0).abs() < 1e-12);
        }
        // Both sides of the switch to the asymptotic form agree.
        let below = cdf(chi(2e5), 2.01e5).unwrap();
        let above = cdf(chi(2e5 + 1e-6), 2.01e5).unwrap();
        assert!((below - above).abs() < 1e-8, "{below} {above}");
        let t = Distribution::StudentT {
            degrees_freedom: 1e15,
            shift: 0.0,
            scale: 1.0,
        };
        assert!((cdf(t, 1.96).unwrap() - 0.975_002_104_851_779_5).abs() < 1e-12);
    }
    #[test]
    fn discrete_quantiles_reach_exact_cumulative_values() {
        let binomial = |trials| Distribution::Binomial {
            trials,
            probability: 0.5,
        };
        for (trials, median) in [(1, 0.0), (5, 2.0), (9, 4.0)] {
            assert_eq!(inverse_cdf(binomial(trials), 0.5).unwrap(), median);
        }
        let die = DiscreteDistribution {
            values: (1..=10).map(f64::from).collect(),
            weights: None,
        };
        assert_eq!(die.inverse_cdf(0.8).unwrap(), 8.0);
        assert_eq!(die.inverse_cdf(0.81).unwrap(), 9.0);
    }
    #[test]
    fn rng_repeats() {
        let (mut a, mut b) = (SeededRng::new(42), SeededRng::new(42));
        for _ in 0..10 {
            assert_eq!(a.next_u64(), b.next_u64())
        }
    }
    #[test]
    fn extended_distribution_functions() {
        let t = Distribution::StudentT {
            degrees_freedom: 10.0,
            shift: 0.0,
            scale: 1.0,
        };
        assert!((cdf(t, 0.0).unwrap() - 0.5).abs() < 1e-12);
        assert!((inverse_cdf(t, 0.975).unwrap() - 2.22813885).abs() < 1e-6);
        let c = Distribution::ChiSquare {
            degrees_freedom: 2.0,
        };
        assert!((cdf(c, 2.0).unwrap() - (1.0 - (-1.0_f64).exp())).abs() < 1e-10);
        let g = Distribution::Geometric { probability: 0.25 };
        assert!((pdf(g, 2.4).unwrap() - 0.1875).abs() < 1e-12);
        assert_eq!(inverse_cdf(g, 0.5).unwrap(), 3.0);
        let d = DiscreteDistribution {
            values: vec![2.0, 1.0, 3.0],
            weights: Some(vec![2.0, 1.0, 1.0]),
        };
        assert!((d.pdf(2.0).unwrap() - 0.5).abs() < 1e-12);
        assert_eq!(d.pdf(2.2).unwrap(), 0.0);
        assert_eq!(d.inverse_cdf(0.7).unwrap(), 2.0);
    }
    #[test]
    fn gamma_beta_f_lognormal_and_negative_binomial() {
        let gamma = Distribution::Gamma {
            shape: 2.0,
            rate: 1.0,
        };
        assert!((pdf(gamma, 1.0).unwrap() - (-1.0_f64).exp()).abs() < 1e-12);
        assert!((cdf(gamma, 2.0).unwrap() - (1.0 - 3.0 * (-2.0_f64).exp())).abs() < 1e-12);
        assert!((cdf(gamma, inverse_cdf(gamma, 0.7).unwrap()).unwrap() - 0.7).abs() < 1e-10);
        let beta = Distribution::Beta {
            alpha: 2.0,
            beta: 2.0,
        };
        assert!((pdf(beta, 0.5).unwrap() - 1.5).abs() < 1e-12);
        assert!((cdf(beta, 0.5).unwrap() - 0.5).abs() < 1e-12);
        let f = Distribution::F {
            numerator_df: 2.0,
            denominator_df: 2.0,
        };
        assert!((cdf(f, 1.0).unwrap() - 0.5).abs() < 1e-12);
        let ln = Distribution::LogNormal {
            mean_log: 0.0,
            std_dev_log: 1.0,
        };
        assert!((cdf(ln, 1.0).unwrap() - 0.5).abs() < 1e-7);
        let nb = Distribution::NegativeBinomial {
            successes: 2,
            probability: 0.5,
        };
        assert!((pdf(nb, 0.0).unwrap() - 0.25).abs() < 1e-12);
        assert_eq!(pdf(nb, 0.2).unwrap(), 0.0);
        assert!((cdf(nb, 1.0).unwrap() - 0.5).abs() < 1e-12);
    }

    #[test]
    fn discrete_table_matches_the_direct_methods_bit_for_bit() {
        let cases: Vec<(Vec<f64>, Option<Vec<f64>>)> = vec![
            (vec![1.0, 2.0, 3.0], None),
            (vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0], Some(vec![0.1, 0.2, 0.3, 0.05, 0.7, 0.013, 0.9])),
            (vec![3.0, 1.0, 2.0, 2.0], Some(vec![0.3, 0.1, 0.7, 0.2])),
            (vec![-0.0, 0.0, 1.0, 1.0, 1.0, 5.0], Some(vec![0.1, 0.2, 0.3, 0.4, 0.1, 0.0])),
            (vec![2.0], None),
            (vec![0.5, 0.5, 0.5], Some(vec![1e-17, 3.0, 0.1])),
            ((0..50).map(|i| f64::from(i) * 0.37 - 4.0).collect(), Some((0..50).map(|i| 1.0 + f64::from(i % 7)).collect())),
        ];
        for (values, weights) in cases {
            let d = DiscreteDistribution { values: values.clone(), weights };
            let table = d.table().unwrap();
            let mut probes = vec![-1e9, -5.0, -0.0, 0.0, 0.1, 0.5, 1.0, 2.0, 3.0, 5.0, 6.0, 7.0, 1e9, f64::INFINITY, f64::NAN];
            for v in &values {
                probes.extend([*v, v + 1e-12, v - 1e-12, v + 0.25]);
            }
            for x in probes {
                assert_eq!(d.pdf(x).map(f64::to_bits).ok(), table.pdf(x).map(f64::to_bits).ok(), "pdf {values:?} {x}");
                assert_eq!(d.cdf(x).map(f64::to_bits).ok(), table.cdf(x).map(f64::to_bits).ok(), "cdf {values:?} {x}");
            }
        }
        assert!(DiscreteDistribution { values: vec![], weights: None }.table().is_err());
    }
}
