use crate::statistics::{BoxPlot, HistogramBin, StatsError, StatsResult, box_plot};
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
}
