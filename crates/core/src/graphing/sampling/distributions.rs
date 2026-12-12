use super::sample_graphs_with_context;
use super::{
    Context, GraphExpression, GraphKind, GraphOutput, MAX_POINTS_PER_ROW, Point, SamplingOptions,
    SamplingQuality, Value, Viewport, convert_plot_geometry, empty_output, evaluate,
};

pub(super) fn sample(
    g: &GraphExpression,
    viewport: Viewport,
    o: SamplingOptions,
    graph_context: Context,
) -> Result<GraphOutput, String> {
    let mut out = empty_output(&g.id);
    match &g.kind {
        GraphKind::Distribution { expression } => {
            let value = evaluate(expression, &graph_context)?;
            match value {
                Value::Distribution(distribution) => {
                    let distribution = *distribution;
                    use crate::statistics::Distribution::*;
                    if matches!(
                        distribution,
                        Binomial { .. }
                            | Poisson { .. }
                            | Geometric { .. }
                            | NegativeBinomial { .. }
                    ) {
                        let low = viewport.x_min.ceil().max(0.0);
                        let mut high = viewport.x_max.floor();
                        if let Binomial { trials, .. } = distribution {
                            high = high.min(trials as f64);
                        }
                        let count = (high - low + 1.0).max(0.0);
                        if count > MAX_POINTS_PER_ROW as f64 {
                            out.quality = SamplingQuality::Partial;
                        }
                        for i in 0..(count as usize).min(MAX_POINTS_PER_ROW) {
                            let x = low + i as f64;
                            let y = crate::statistics::pdf(distribution, x)
                                .map_err(|e| e.to_string())?;
                            out.points.push(Point { x, y });
                        }
                    } else {
                        let density = GraphExpression {
                            id: g.id.clone(),
                            visible: true,
                            kind: GraphKind::Function {
                                expression: format!("({expression}).pdf(x)"),
                            },
                        };
                        return sample_graphs_with_context(&[density], viewport, o, &graph_context)
                            .map(|mut outputs| outputs.remove(0));
                    }
                }
                Value::DiscreteDistribution(distribution) => {
                    let weights = distribution
                        .normalized_weights()
                        .map_err(|e| e.to_string())?;
                    let mut masses = std::collections::BTreeMap::new();
                    for (x, weight) in distribution.values.iter().zip(weights) {
                        if *x >= viewport.x_min && *x <= viewport.x_max {
                            // Discrete supports may be nonintegral and repeat.
                            *masses
                                .entry(if *x == 0.0 { 0 } else { x.to_bits() })
                                .or_insert(0.0) += weight;
                        }
                    }
                    out.points = masses
                        .into_iter()
                        .map(|(key, y)| Point {
                            x: f64::from_bits(key),
                            y,
                        })
                        .collect();
                }
                _ => return Err("distribution graph requires a distribution".into()),
            }
        }
        GraphKind::DataPlot { plot } => {
            out.data_plot = Some(convert_plot_geometry(plot)?);
        }
        _ => return Err("graph routed to the wrong sampling family".into()),
    }
    Ok(out)
}
