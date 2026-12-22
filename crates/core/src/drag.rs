use crate::expression::{Context, Value, compile};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FreeVariable {
    pub name: String,
    pub min: f64,
    pub max: f64,
    pub initial: f64,
    pub step: Option<f64>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DragRequest {
    pub x_expression: String,
    pub y_expression: String,
    pub variables: Vec<FreeVariable>,
    pub target: [f64; 2],

    pub weights: Option<[f64; 2]>,
    #[serde(default)]
    pub snap: Option<DragSnap>,
    #[serde(default)]
    pub context: Context,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DragSnap {
    #[serde(default)]
    pub grid_spacing: Option<[f64; 2]>,
    #[serde(default = "default_grid_origin")]
    pub grid_origin: [f64; 2],
    #[serde(default)]
    pub intersections: Vec<[f64; 2]>,
    #[serde(default)]
    pub max_distance: Option<f64>,
}
fn default_grid_origin() -> [f64; 2] {
    [0.0, 0.0]
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DragResult {
    pub variables: HashMap<String, f64>,
    pub point: [f64; 2],
    pub distance: f64,
    pub evaluations: usize,
    pub snapped_target: [f64; 2],
}
pub fn solve_drag(request: &DragRequest) -> Result<DragResult, String> {
    if !(1..=2).contains(&request.variables.len()) || request.target.iter().any(|v| !v.is_finite())
    {
        return Err("Drag solving requires one or two variables and a finite target".into());
    }
    let weights = request.weights.unwrap_or([1., 1.]);
    if weights.iter().any(|v| !v.is_finite() || *v <= 0.) {
        return Err("Drag screen weights must be positive and finite".into());
    }
    let target = snap_target(request.target, request.snap.as_ref())?;
    let mut names = HashSet::new();
    for v in &request.variables {
        if v.name.is_empty()
            || !names.insert(&v.name)
            || ![v.min, v.max, v.initial].iter().all(|x| x.is_finite())
            || v.min >= v.max
            || !(v.max - v.min).is_finite()
            || v.step.is_some_and(|s| !s.is_finite() || s <= 0.)
        {
            return Err("Invalid drag parameter bounds or step".into());
        }
    }
    let x = compile(&request.x_expression)?;
    let y = compile(&request.y_expression)?;
    let mut context = request.context.clone();
    let mut evaluations = 0;
    let mut eval = |values: &[f64]| -> Result<(f64, [f64; 2]), String> {
        evaluations += 1;
        if evaluations > 10000 {
            return Err("Drag solve evaluation budget exceeded".into());
        }
        for (v, &value) in request.variables.iter().zip(values) {
            context
                .variables
                .insert(v.name.clone(), Value::Number(value));
        }
        let point = [
            x.evaluate(&context)?.as_number()?,
            y.evaluate(&context)?.as_number()?,
        ];
        let distance =
            ((point[0] - target[0]) * weights[0]).hypot((point[1] - target[1]) * weights[1]);
        if !distance.is_finite() {
            return Err("Drag point or distance is not finite".into());
        }
        Ok((distance, point))
    };
    let mut best: Vec<_> = request
        .variables
        .iter()
        .map(|v| v.initial.clamp(v.min, v.max))
        .collect();
    let mut best_score = eval(&best).map_or(f64::INFINITY, |r| r.0);

    let count = if best.len() == 1 { 128 } else { 20 };
    for i in 0..=count {
        let a = &request.variables[0];
        let av = a.min + (a.max - a.min) * i as f64 / count as f64;
        for j in 0..=if best.len() == 2 { count } else { 0 } {
            let values = if best.len() == 1 {
                vec![av]
            } else {
                let b = &request.variables[1];
                vec![av, b.min + (b.max - b.min) * j as f64 / count as f64]
            };
            if let Ok((score, _)) = eval(&values)
                && score < best_score
            {
                best_score = score;
                best = values;
            }
        }
    }
    if !best_score.is_finite() {
        return Err("Point is undefined throughout the drag range".into());
    }
    let mut radius: Vec<_> = request
        .variables
        .iter()
        .map(|v| (v.max - v.min) / count as f64)
        .collect();
    for _ in 0..100 {
        let mut changed = false;
        for axis in 0..best.len() {
            for direction in [-1., 1.] {
                let mut candidate = best.clone();
                let v = &request.variables[axis];
                candidate[axis] = (candidate[axis] + direction * radius[axis]).clamp(v.min, v.max);
                if let Ok((score, _)) = eval(&candidate)
                    && score < best_score
                {
                    best_score = score;
                    best = candidate;
                    changed = true;
                }
            }
        }
        if !changed {
            for r in &mut radius {
                *r *= 0.5;
            }
        }
        if radius
            .iter()
            .zip(&request.variables)
            .all(|(r, v)| *r <= 1e-10 * (1. + v.initial.abs()))
        {
            break;
        }
    }

    let mut candidates = vec![best.clone()];
    for (axis, v) in request.variables.iter().enumerate() {
        if let Some(step) = v.step {
            let index = (best[axis] - v.min) / step;
            if !index.is_finite() {
                return Err("Drag step resolution is too small".into());
            }
            let mut next = Vec::new();
            for values in candidates {
                for snapped in [index.floor(), index.ceil()] {
                    let mut c = values.clone();
                    // Only whole steps, as `Slider::set` keeps the value.
                    let snapped = snapped.min(((v.max - v.min) / step).floor()).max(0.);
                    c[axis] = (v.min + snapped * step).clamp(v.min, v.max);
                    next.push(c);
                }
            }
            candidates = next;
        }
    }
    let mut snapped = None;
    for candidate in candidates {
        if let Ok((score, point)) = eval(&candidate)
            && snapped.as_ref().is_none_or(|(_, d, _)| score < *d)
        {
            snapped = Some((candidate, score, point));
        }
    }
    let (values, distance, point) =
        snapped.ok_or("Point is undefined at all allowed slider steps")?;
    Ok(DragResult {
        variables: request
            .variables
            .iter()
            .zip(values)
            .map(|(v, value)| (v.name.clone(), value))
            .collect(),
        point,
        distance,
        evaluations,
        snapped_target: target,
    })
}

fn snap_target(target: [f64; 2], snap: Option<&DragSnap>) -> Result<[f64; 2], String> {
    let Some(snap) = snap else {
        return Ok(target);
    };
    if snap.grid_origin.iter().any(|value| !value.is_finite())
        || snap.intersections.len() > 10_000
        || snap
            .intersections
            .iter()
            .flatten()
            .any(|value| !value.is_finite())
        || snap
            .max_distance
            .is_some_and(|distance| !distance.is_finite() || distance < 0.0)
    {
        return Err(
            "Drag snap origin, intersections, and distance must be finite and bounded".into(),
        );
    }
    let mut snapped = target;
    if let Some(spacing) = snap.grid_spacing {
        if spacing
            .iter()
            .any(|value| !value.is_finite() || *value <= 0.0)
        {
            return Err("drag snap grid spacing must be positive and finite".into());
        }
        for axis in 0..2 {
            let units = (snapped[axis] - snap.grid_origin[axis]) / spacing[axis];
            if !units.is_finite() {
                return Err("drag snap grid resolution overflow".into());
            }
            snapped[axis] = snap.grid_origin[axis] + units.round() * spacing[axis];
            if !snapped[axis].is_finite() {
                return Err("snapped drag target is non-finite".into());
            }
        }
    }
    if !snap.intersections.is_empty()
        && let Some((candidate, distance)) = snap
            .intersections
            .iter()
            .map(|candidate| {
                (
                    *candidate,
                    (candidate[0] - snapped[0]).hypot(candidate[1] - snapped[1]),
                )
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
        && snap.max_distance.is_none_or(|maximum| distance <= maximum)
    {
        snapped = candidate;
    }
    Ok(snapped)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn solve_curve_and_step() {
        let mut r = DragRequest {
            x_expression: "a".into(),
            y_expression: "a^2".into(),
            variables: vec![FreeVariable {
                name: "a".into(),
                min: -5.,
                max: 5.,
                initial: 0.,
                step: None,
            }],
            target: [2., 4.],
            weights: None,
            snap: None,
            context: Default::default(),
        };
        assert!((solve_drag(&r).unwrap().variables["a"] - 2.).abs() < 1e-5);
        r.variables[0].step = Some(1.);
        r.target = [2.1, 4.4];
        assert_eq!(solve_drag(&r).unwrap().variables["a"], 2.);
    }
    #[test]
    fn step_snapping_stays_on_whole_steps() {
        let request: DragRequest = serde_json::from_value(serde_json::json!({
            "x_expression": "a", "y_expression": "0", "target": [10, 0],
            "variables": [{"name": "a", "min": 0, "max": 10, "initial": 0, "step": 3}]
        }))
        .unwrap();
        assert_eq!(solve_drag(&request).unwrap().variables["a"], 9.);
    }

    #[test]
    fn solve_two_parameters_and_reject_empty_domain() {
        let r = DragRequest {
            x_expression: "a+b".into(),
            y_expression: "a-b".into(),
            variables: ["a", "b"]
                .iter()
                .map(|n| FreeVariable {
                    name: (*n).into(),
                    min: -5.,
                    max: 5.,
                    initial: 0.,
                    step: None,
                })
                .collect(),
            target: [3., 1.],
            weights: None,
            snap: None,
            context: Default::default(),
        };
        let result = solve_drag(&r).unwrap();
        assert!(result.distance < 1e-6);
        let mut bad = r;
        bad.x_expression = "sqrt(-1)".into();
        assert!(solve_drag(&bad).is_err());
    }

    #[test]
    fn drag_targets_snap_to_grids_and_nearby_intersections() {
        let mut request = DragRequest {
            x_expression: "a".into(),
            y_expression: "a".into(),
            variables: vec![FreeVariable {
                name: "a".into(),
                min: -10.0,
                max: 10.0,
                initial: 0.0,
                step: None,
            }],
            target: [1.1, 1.1],
            weights: None,
            snap: Some(DragSnap {
                grid_spacing: Some([0.5, 0.5]),
                grid_origin: [0.0, 0.0],
                intersections: vec![[2.0, 2.0], [1.0, 1.0]],
                max_distance: Some(0.5),
            }),
            context: Default::default(),
        };
        let snapped = solve_drag(&request).unwrap();
        assert_eq!(snapped.snapped_target, [1.0, 1.0]);
        assert!((snapped.point[0] - 1.0).abs() < 1e-5);

        request.snap = Some(DragSnap {
            grid_spacing: Some([0.25, 0.5]),
            grid_origin: [0.0, 0.0],
            intersections: vec![],
            max_distance: None,
        });
        assert_eq!(solve_drag(&request).unwrap().snapped_target, [1.0, 1.0]);

        request.snap = Some(DragSnap {
            grid_spacing: None,
            grid_origin: [0.0, 0.0],
            intersections: vec![[4.0, 4.0]],
            max_distance: Some(0.1),
        });
        assert_eq!(solve_drag(&request).unwrap().snapped_target, [1.1, 1.1]);
    }
}
