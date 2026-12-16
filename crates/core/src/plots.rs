use crate::regression::{self, RegressionModel};
use crate::statistics::{
    BoxPlot, Distribution, HistogramBin, StatsError, StatsResult, box_plot, inverse_cdf,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BinAlignment {
    #[default]
    Centered,
    Left,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HistogramHeight {
    #[default]
    Count,
    Relative,
    Density,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HistogramSeries {
    pub bins: Vec<HistogramBin>,
    pub alignment: BinAlignment,
    pub height: HistogramHeight,
    pub bin_width: f64,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DotStack {
    pub x: f64,
    pub count: usize,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DotPosition {
    #[default]
    Exact,
    Binned,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DotPlot {
    pub stacks: Vec<DotStack>,
    pub bin_width: f64,
    pub position: DotPosition,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoxPlotVisualization {
    pub summary: BoxPlot,
    pub vertical_offset: f64,
    pub box_height: f64,
    pub displayed_outliers: Vec<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "data", rename_all = "snake_case")]
pub enum PlotValue {
    Histogram(HistogramSeries),
    DotPlot(DotPlot),
    BoxPlot(BoxPlotVisualization),
}

pub fn histogram_plot(
    data: &[f64],
    bin_width: f64,
    alignment: BinAlignment,
    height: HistogramHeight,
) -> StatsResult<PlotValue> {
    histogram(data, bin_width, alignment, height).map(PlotValue::Histogram)
}

pub fn dotplot_value(
    data: &[f64],
    bin_width: f64,
    position: DotPosition,
) -> StatsResult<PlotValue> {
    dotplot(data, bin_width, position).map(PlotValue::DotPlot)
}

pub fn boxplot_value(
    data: &[f64],
    vertical_offset: f64,
    box_height: f64,
    exclude_outliers: bool,
) -> StatsResult<PlotValue> {
    boxplot(data, vertical_offset, box_height, exclude_outliers).map(PlotValue::BoxPlot)
}

pub fn histogram(
    data: &[f64],
    bin_width: f64,
    alignment: BinAlignment,
    height: HistogramHeight,
) -> StatsResult<HistogramSeries> {
    validate(data)?;
    if !bin_width.is_finite() || bin_width <= 0.0 {
        return Err(invalid("bin width must be positive and finite"));
    }
    let index = |x: f64| -> StatsResult<i64> {
        let q = x / bin_width
            + if alignment == BinAlignment::Centered {
                0.5
            } else {
                0.0
            };
        if !q.is_finite() || q.abs() > 4.0e15 {
            return Err(StatsError::NumericalFailure);
        }
        let mut k = q.floor() as i64;
        // Division rounds; make lower(k) <= x < lower(k+1) hold exactly.
        let offset = if alignment == BinAlignment::Centered {
            0.5
        } else {
            0.0
        };
        while (k as f64 - offset) * bin_width > x {
            k -= 1;
        }
        while ((k + 1) as f64 - offset) * bin_width <= x {
            k += 1;
        }
        Ok(k)
    };
    let lo = data
        .iter()
        .map(|x| index(*x))
        .collect::<StatsResult<Vec<_>>>()?
        .into_iter()
        .min()
        .unwrap();
    let hi = data
        .iter()
        .map(|x| index(*x))
        .collect::<StatsResult<Vec<_>>>()?
        .into_iter()
        .max()
        .unwrap();
    let count = hi as i128 - lo as i128 + 1;
    if count > 10_000 {
        return Err(invalid("histogram exceeds 10,000 bins"));
    }
    let count = count as usize;
    let mut raw = vec![0usize; count];
    for x in data {
        raw[(index(*x)? - lo) as usize] += 1
    }
    let bins = (0..count)
        .map(|i| {
            let k = lo + i as i64;
            let offset = if alignment == BinAlignment::Centered {
                0.5
            } else {
                0.0
            };
            let lower = (k as f64 - offset) * bin_width;
            let upper = lower + bin_width;
            let c = raw[i];
            let value = match height {
                HistogramHeight::Count => c as f64,
                HistogramHeight::Relative => c as f64 / data.len() as f64,
                HistogramHeight::Density => c as f64 / (data.len() as f64 * bin_width),
            };
            HistogramBin {
                lower,
                upper,
                count: c,
                density: value,
            }
        })
        .collect::<Vec<_>>();
    if bins
        .iter()
        .any(|b| !b.lower.is_finite() || !b.upper.is_finite() || !b.density.is_finite())
    {
        return Err(StatsError::NumericalFailure);
    }
    Ok(HistogramSeries {
        bins,
        alignment,
        height,
        bin_width,
    })
}
pub fn dotplot(data: &[f64], bin_width: f64, position: DotPosition) -> StatsResult<DotPlot> {
    validate(data)?;
    if !bin_width.is_finite() || bin_width <= 0.0 {
        return Err(invalid("bin width must be positive and finite"));
    }
    let mut sorted = data.to_vec();
    if position == DotPosition::Binned {
        for x in &mut sorted {
            let q = (*x / bin_width).round();
            if !q.is_finite() || q.abs() > 4.0e15 {
                return Err(StatsError::NumericalFailure);
            }
            *x = q * bin_width
        }
    }
    sorted.sort_by(f64::total_cmp);
    let mut stacks: Vec<DotStack> = Vec::new();
    for x in sorted {
        if let Some(last) = stacks.last_mut()
            && last.x == x
        {
            last.count += 1;
            continue;
        }
        stacks.push(DotStack { x, count: 1 })
    }
    Ok(DotPlot {
        stacks,
        bin_width,
        position,
    })
}
pub fn boxplot(
    data: &[f64],
    vertical_offset: f64,
    box_height: f64,
    exclude_outliers: bool,
) -> StatsResult<BoxPlotVisualization> {
    if !vertical_offset.is_finite() || !box_height.is_finite() || box_height <= 0.0 {
        return Err(invalid(
            "vertical offset must be finite and box height positive",
        ));
    }
    let summary = box_plot(data)?;
    let displayed_outliers = if exclude_outliers {
        Vec::new()
    } else {
        summary.outliers.clone()
    };
    Ok(BoxPlotVisualization {
        summary,
        vertical_offset,
        box_height,
        displayed_outliers,
    })
}
pub fn five_number_summary(data: &[f64]) -> StatsResult<[f64; 5]> {
    let b = box_plot(data)?;
    let min = data.iter().copied().fold(f64::INFINITY, f64::min);
    let max = data.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    Ok([min, b.q1, b.median, b.q3, max])
}
/// Normal QQ plot: `(z_i, x_(i))` pairing each sorted observation with the standard normal
/// quantile of its plotting position `(i - 0.5) / n`.
pub fn qq_points(data: &[f64]) -> StatsResult<Vec<(f64, f64)>> {
    validate(data)?;
    let mut sorted = data.to_vec();
    sorted.sort_by(f64::total_cmp);
    let normal = Distribution::Normal {
        mean: 0.0,
        std_dev: 1.0,
    };
    let n = sorted.len() as f64;
    sorted
        .into_iter()
        .enumerate()
        .map(|(i, v)| Ok((inverse_cdf(normal, (i as f64 + 0.5) / n)?, v)))
        .collect()
}

/// Residuals of a least-squares polynomial fit (degree 1 = a line) against `x`.
pub fn residual_points(x: &[f64], y: &[f64], degree: usize) -> StatsResult<Vec<(f64, f64)>> {
    if degree == 0 || degree > 12 {
        return Err(invalid("residual plot degree must be from 1 to 12"));
    }
    let model = if degree == 1 {
        RegressionModel::Linear
    } else {
        RegressionModel::Polynomial { degree }
    };
    let fit = regression::fit(model, x, y)?;
    Ok(x.iter().copied().zip(fit.residuals).collect())
}

/// Outline of the confidence band (mean response) or prediction band (a new observation) of the
/// least-squares line, as a closed vertex list: the upper edge left to right, then the lower edge
/// right to left, ready for `polygon`.
pub fn regression_band(
    x: &[f64],
    y: &[f64],
    level: f64,
    prediction: bool,
    steps: usize,
) -> StatsResult<Vec<(f64, f64)>> {
    if level.is_nan() || level <= 0.0 || level >= 1.0 {
        return Err(invalid("confidence level must be between 0 and 1"));
    }
    if !(2..=1000).contains(&steps) {
        return Err(invalid("band needs 2 to 1000 steps"));
    }
    let fit = regression::fit(RegressionModel::Linear, x, y)?;
    let n = x.len();
    if n < 3 {
        return Err(invalid("a band needs at least three observations"));
    }
    let xbar = x.iter().sum::<f64>() / n as f64;
    let sxx = x.iter().map(|v| (v - xbar).powi(2)).sum::<f64>();
    if sxx <= 0.0 || !sxx.is_finite() {
        return Err(StatsError::ZeroVariance);
    }
    let dof = (n - 2) as f64;
    let s = (fit.sum_squared_residuals / dof).sqrt();
    let t = inverse_cdf(
        Distribution::StudentT {
            degrees_freedom: dof,
            shift: 0.0,
            scale: 1.0,
        },
        1.0 - (1.0 - level) / 2.0,
    )?;
    let (lo, hi) = x
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| (a.min(*v), b.max(*v)));
    let at = |i: usize| lo + (hi - lo) * i as f64 / steps as f64;
    let half = |x0: f64| {
        let lever = 1.0 / n as f64 + (x0 - xbar).powi(2) / sxx;
        t * s * (lever + if prediction { 1.0 } else { 0.0 }).sqrt()
    };
    let center = |x0: f64| fit.coefficients[0] + fit.coefficients[1] * x0;
    let mut out: Vec<(f64, f64)> = (0..=steps)
        .map(|i| (at(i), center(at(i)) + half(at(i))))
        .collect();
    out.extend((0..=steps).rev().map(|i| (at(i), center(at(i)) - half(at(i)))));
    if out.iter().any(|(a, b)| !a.is_finite() || !b.is_finite()) {
        return Err(StatsError::NumericalFailure);
    }
    Ok(out)
}
fn validate(data: &[f64]) -> StatsResult<()> {
    if data.is_empty() {
        return Err(StatsError::EmptyData);
    }
    if data.len() > 1_000_000 {
        return Err(invalid("data size exceeds 1,000,000"));
    }
    if data.iter().any(|v| !v.is_finite()) {
        return Err(StatsError::NonFiniteInput);
    }
    Ok(())
}
fn invalid(s: &str) -> StatsError {
    StatsError::InvalidParameter(s.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn histogram_bin_edges_are_exact() {
        let h = histogram(&[0.3], 0.1, BinAlignment::Left, HistogramHeight::Count).unwrap();
        let b = h.bins.iter().find(|b| b.count == 1).unwrap();
        assert!(b.lower <= 0.3 && 0.3 < b.upper, "{} {}", b.lower, b.upper);
    }
    #[test]
    fn huge_histogram_span_is_rejected() {
        assert!(
            histogram(
                &[0.0, 4294967306.0, 5000.0],
                1.0,
                BinAlignment::Left,
                HistogramHeight::Count
            )
            .is_err()
        );
    }
    #[test]
    fn histogram_alignment_and_heights() {
        let h = histogram(
            &[0.2, 0.8, 1.2],
            1.0,
            BinAlignment::Left,
            HistogramHeight::Relative,
        )
        .unwrap();
        assert_eq!(h.bins.len(), 2);
        assert!((h.bins.iter().map(|b| b.density).sum::<f64>() - 1.0).abs() < 1e-12);
        let centered = histogram(
            &[0.2, 0.8],
            1.0,
            BinAlignment::Centered,
            HistogramHeight::Count,
        )
        .unwrap();
        assert_eq!(centered.bins.len(), 2);
    }
    #[test]
    fn dot_and_box() {
        let d = dotplot(&[1.01, 1.04, 2.0], 0.1, DotPosition::Binned).unwrap();
        assert_eq!(d.stacks[0].count, 2);
        assert_eq!(
            five_number_summary(&[1., 2., 3., 4., 5.]).unwrap(),
            [1., 1.5, 3., 4.5, 5.]
        );
        let b = boxplot(&[1., 2., 3., 4., 5., 100.], 1., 1., true).unwrap();
        assert!(b.displayed_outliers.is_empty());
    }

    #[test]
    fn qq_points_pair_sorted_data_with_normal_quantiles() {
        let q = qq_points(&[3.0, 1.0, 2.0]).unwrap();
        // positions 1/6, 3/6, 5/6 -> z = -0.9674215661, 0, 0.9674215661
        assert!((q[0].0 + 0.967_421_566_1).abs() < 1e-6);
        assert!(q[1].0.abs() < 1e-9);
        assert!((q[2].0 - 0.967_421_566_1).abs() < 1e-6);
        assert_eq!(q.iter().map(|p| p.1).collect::<Vec<_>>(), [1.0, 2.0, 3.0]);
    }

    #[test]
    fn residual_points_match_hand_computed_line() {
        // y = 0.6x + 2.2 through (1,2)(2,4)(3,5)(4,4)(5,5): residuals -0.8 0.6 1.0 -0.6 -0.2
        let r = residual_points(&[1., 2., 3., 4., 5.], &[2., 4., 5., 4., 5.], 1).unwrap();
        let want = [-0.8, 0.6, 1.0, -0.6, -0.2];
        for (got, w) in r.iter().zip(want) {
            assert!((got.1 - w).abs() < 1e-9, "{got:?} vs {w}");
        }
        assert!(residual_points(&[1., 2.], &[1., 2.], 0).is_err());
    }

    #[test]
    fn regression_bands_match_hand_computed_values() {
        // n=5, xbar=3, Sxx=10, SSE=2.4, s=sqrt(0.8), t(0.975,3)=3.182446305
        let (x, y) = ([1., 2., 3., 4., 5.], [2., 4., 5., 4., 5.]);
        let conf = regression_band(&x, &y, 0.95, false, 4).unwrap();
        let pred = regression_band(&x, &y, 0.95, true, 4).unwrap();
        assert_eq!(conf.len(), 10);
        // At x = 3 (index 2): fit 4.0, half width = t*s*sqrt(1/5) = 1.2731, prediction adds 1.
        let half = 3.182_446_305 * 0.8_f64.sqrt() * 0.2_f64.sqrt();
        assert!((conf[2].1 - (4.0 + half)).abs() < 1e-5, "{:?}", conf[2]);
        assert!((conf[9 - 2].1 - (4.0 - half)).abs() < 1e-5);
        let phalf = 3.182_446_305 * 0.8_f64.sqrt() * 1.2_f64.sqrt();
        assert!((pred[2].1 - (4.0 + phalf)).abs() < 1e-5);
        // The edge x = 1: fit 2.8, leverage 1/5 + 4/10.
        let edge = 3.182_446_305 * 0.8_f64.sqrt() * 0.6_f64.sqrt();
        assert!((conf[0].1 - (2.8 + edge)).abs() < 1e-5);
        assert!(regression_band(&x, &y, 1.0, false, 4).is_err());
        assert!(regression_band(&[1., 2.], &[1., 2.], 0.9, false, 4).is_err());
    }
}
