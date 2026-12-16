use crate::expression::{CompiledExpression, Context, FastProgram, Value, compile};
use crate::graphing::{Point, Viewport};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const MAX_EQUATIONS: usize = 16;
const MAX_STEPS: usize = 100_000;
const MAX_FIELD: usize = 200;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Equation {
    pub variable: String,
    pub derivative: String,
    pub initial: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OdeRequest {
    pub equations: Vec<Equation>,
    #[serde(default = "default_independent")]
    pub independent: String,
    pub start: f64,
    pub end: f64,
    #[serde(default)]
    pub context: Context,
    #[serde(default = "default_tolerance")]
    pub tolerance: f64,
    #[serde(default)]
    pub max_step: Option<f64>,
}

fn default_independent() -> String {
    "t".into()
}
fn default_tolerance() -> f64 {
    1e-8
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct OdeSolution {
    pub times: Vec<f64>,
    pub states: BTreeMap<String, Vec<f64>>,
    pub stopped_at: Option<f64>,
}

struct Rhs {
    fast: Option<FastProgram>,
    slow: CompiledExpression,
    scratch: Vec<f64>,
}

struct System {
    names: Vec<String>,
    rhs: Vec<Rhs>,
    context: Context,
}

impl System {
    fn new(
        independent: &str,
        equations: &[(String, String)],
        context: &Context,
    ) -> Result<Self, String> {
        if equations.is_empty() || equations.len() > MAX_EQUATIONS {
            return Err(format!("a system needs 1..={MAX_EQUATIONS} equations"));
        }
        let mut names = vec![crate::expression::input_identifier(independent)?];
        for (variable, _) in equations {
            let variable = crate::expression::input_identifier(variable)?;
            if names.contains(&variable) {
                return Err(format!("'{variable}' is defined twice"));
            }
            names.push(variable);
        }
        let inputs: Vec<&str> = names.iter().map(String::as_str).collect();
        let rhs = equations
            .iter()
            .map(|(_, source)| {
                let slow = compile(source)?;
                let fast =
                    FastProgram::compile(&slow, &inputs, &[], context).filter(|p| !p.is_bool());
                let scratch = fast
                    .as_ref()
                    .map(|p| vec![0.0; p.scratch_len()])
                    .unwrap_or_default();
                Ok(Rhs {
                    fast,
                    slow,
                    scratch,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok(Self {
            names,
            rhs,
            context: context.clone(),
        })
    }

    fn eval(&mut self, t: f64, y: &[f64], out: &mut [f64]) -> Option<()> {
        let mut buffer = [0.0; MAX_EQUATIONS + 1];
        let inputs = &mut buffer[..y.len() + 1];
        inputs[0] = t;
        inputs[1..].copy_from_slice(y);
        for (k, rhs) in self.rhs.iter_mut().enumerate() {
            out[k] = match &rhs.fast {
                Some(fast) => fast.eval_with_scratch(inputs, &mut rhs.scratch)?,
                None => {
                    for (name, value) in self.names.iter().zip(inputs.iter()) {
                        // Update in place: the key's `String` is allocated once.
                        match self.context.variables.get_mut(name) {
                            Some(slot) => *slot = Value::Number(*value),
                            None => {
                                self.context
                                    .variables
                                    .insert(name.clone(), Value::Number(*value));
                            }
                        }
                    }
                    rhs.slow.evaluate(&self.context).ok()?.as_number().ok()?
                }
            };
            if !out[k].is_finite() {
                return None;
            }
        }
        Some(())
    }
}

const C: [f64; 7] = [0.0, 1.0 / 5.0, 3.0 / 10.0, 4.0 / 5.0, 8.0 / 9.0, 1.0, 1.0];
const A: [[f64; 6]; 7] = [
    [0.0; 6],
    [1.0 / 5.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    [3.0 / 40.0, 9.0 / 40.0, 0.0, 0.0, 0.0, 0.0],
    [44.0 / 45.0, -56.0 / 15.0, 32.0 / 9.0, 0.0, 0.0, 0.0],
    [
        19372.0 / 6561.0,
        -25360.0 / 2187.0,
        64448.0 / 6561.0,
        -212.0 / 729.0,
        0.0,
        0.0,
    ],
    [
        9017.0 / 3168.0,
        -355.0 / 33.0,
        46732.0 / 5247.0,
        49.0 / 176.0,
        -5103.0 / 18656.0,
        0.0,
    ],
    [
        35.0 / 384.0,
        0.0,
        500.0 / 1113.0,
        125.0 / 192.0,
        -2187.0 / 6784.0,
        11.0 / 84.0,
    ],
];
const B5: [f64; 7] = [
    35.0 / 384.0,
    0.0,
    500.0 / 1113.0,
    125.0 / 192.0,
    -2187.0 / 6784.0,
    11.0 / 84.0,
    0.0,
];
const B4: [f64; 7] = [
    5179.0 / 57600.0,
    0.0,
    7571.0 / 16695.0,
    393.0 / 640.0,
    -92097.0 / 339200.0,
    187.0 / 2100.0,
    1.0 / 40.0,
];

type Trajectory = (Vec<f64>, Vec<Vec<f64>>, Option<f64>);

fn integrate(
    system: &mut System,
    y0: Vec<f64>,
    start: f64,
    end: f64,
    tolerance: f64,
    max_step: f64,
) -> Result<Trajectory, String> {
    let n = y0.len();
    let direction = if end >= start { 1.0 } else { -1.0 };
    let span = (end - start).abs();
    let mut t = start;
    let mut y = y0;
    let mut times = vec![t];
    let mut states = vec![y.clone()];
    if span == 0.0 {
        return Ok((times, states, None));
    }
    let mut k = vec![vec![0.0; n]; 7];
    if system.eval(t, &y, &mut k[0]).is_none() {
        return Ok((times, states, Some(t)));
    }
    let mut h = (span / 100.0).min(max_step);
    let mut stage = vec![0.0; n];
    let mut next = vec![0.0; n];
    for _ in 0..MAX_STEPS {
        // A remainder of rounding size (the last step lands a hair short of `end`) is the end,
        // not a place the solution stopped.
        if (end - t) * direction <= span * 1e-13 {
            return Ok((times, states, None));
        }
        h = h.min((end - t).abs()).min(max_step);
        if h < span * 1e-14 || t + direction * h == t {
            return Ok((times, states, Some(t)));
        }
        let mut ok = true;
        for s in 1..7 {
            for i in 0..n {
                stage[i] = y[i] + direction * h * (0..s).map(|j| A[s][j] * k[j][i]).sum::<f64>();
            }
            if system
                .eval(t + direction * C[s] * h, &stage, &mut k[s])
                .is_none()
            {
                ok = false;
                break;
            }
        }
        if !ok {
            h *= 0.25;
            continue;
        }
        let mut error: f64 = 0.0;
        for i in 0..n {
            next[i] = y[i] + direction * h * (0..7).map(|j| B5[j] * k[j][i]).sum::<f64>();
            let low = y[i] + direction * h * (0..7).map(|j| B4[j] * k[j][i]).sum::<f64>();
            let scale = tolerance * (1.0 + y[i].abs().max(next[i].abs()));
            error = error.max(((next[i] - low) / scale).abs());
        }
        if !error.is_finite() {
            h *= 0.25;
            continue;
        }
        if error <= 1.0 {
            t += direction * h;
            y.copy_from_slice(&next);
            k.swap(0, 6);
            times.push(t);
            states.push(y.clone());
        }
        let factor = if error == 0.0 {
            5.0
        } else {
            (0.9 * error.powf(-0.2)).clamp(0.2, 5.0)
        };
        h *= factor;
    }
    Err("the solution needs too many steps; try a looser tolerance or a shorter span".into())
}

pub fn solve(request: &OdeRequest) -> Result<OdeSolution, String> {
    if !(request.start.is_finite() && request.end.is_finite()) {
        return Err("the interval must be finite".into());
    }
    if !(request.tolerance > 0.0 && request.tolerance < 1.0) {
        return Err("tolerance must lie in (0, 1)".into());
    }
    if !request.equations.iter().all(|e| e.initial.is_finite()) {
        return Err("initial values must be finite".into());
    }
    if request.max_step.is_some_and(|h| !h.is_finite() || h <= 0.0) {
        return Err("maximum step must be finite and positive".into());
    }
    if !(request.end - request.start).is_finite() {
        return Err("interval span must be finite".into());
    }
    let equations: Vec<(String, String)> = request
        .equations
        .iter()
        .map(|e| (e.variable.clone(), e.derivative.clone()))
        .collect();
    let mut system = System::new(&request.independent, &equations, &request.context)?;
    let span = (request.end - request.start).abs();
    let max_step = request.max_step.unwrap_or(span / 200.0);
    let initial = request.equations.iter().map(|e| e.initial).collect();
    let (times, states, stopped_at) = integrate(
        &mut system,
        initial,
        request.start,
        request.end,
        request.tolerance,
        max_step,
    )?;
    let mut by_name = BTreeMap::new();
    for (index, equation) in request.equations.iter().enumerate() {
        by_name.insert(
            equation.variable.clone(),
            states.iter().map(|s| s[index]).collect(),
        );
    }
    Ok(OdeSolution {
        times,
        states: by_name,
        stopped_at,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FieldRequest {
    pub dx: String,
    #[serde(default)]
    pub dy: Option<String>,
    pub viewport: Viewport,
    #[serde(default = "default_density")]
    pub density: usize,
    #[serde(default)]
    pub context: Context,
}

fn default_density() -> usize {
    20
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FieldSegment {
    pub start: Point,
    pub end: Point,
    pub magnitude: f64,
}

pub fn field(request: &FieldRequest) -> Result<Vec<FieldSegment>, String> {
    let v = request.viewport;
    v.validate()?;
    let n = request.density.clamp(2, MAX_FIELD);
    let (cell_x, cell_y) = (
        (v.x_max - v.x_min) / n as f64,
        (v.y_max - v.y_min) / n as f64,
    );
    if cell_x == 0.0 || cell_y == 0.0 {
        return Err("field cell size is too small".into());
    }
    let mut equations = vec![("__dx".to_string(), request.dx.clone())];
    if let Some(dy) = &request.dy {
        equations.push(("__dy".to_string(), dy.clone()));
    }
    let mut systems = equations
        .iter()
        .map(|(_, source)| {
            let slow = compile(source)?;
            let fast = FastProgram::compile(&slow, &["x", "y"], &[], &request.context)
                .filter(|p| !p.is_bool());
            let scratch = fast
                .as_ref()
                .map(|p| vec![0.0; p.scratch_len()])
                .unwrap_or_default();
            Ok(Rhs {
                fast,
                slow,
                scratch,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let mut context = request.context.clone();
    let mut eval = |rhs: &mut Rhs, x: f64, y: f64| -> Option<f64> {
        let value = match &rhs.fast {
            Some(fast) => fast.eval_with_scratch(&[x, y], &mut rhs.scratch)?,
            None => {
                context.variables.insert("x".into(), Value::Number(x));
                context.variables.insert("y".into(), Value::Number(y));
                rhs.slow.evaluate(&context).ok()?.as_number().ok()?
            }
        };
        value.is_finite().then_some(value)
    };
    let mut vectors = Vec::with_capacity(n * n);
    for j in 0..n {
        for i in 0..n {
            let x = v.x_min + (i as f64 + 0.5) * cell_x;
            let y = v.y_min + (j as f64 + 0.5) * cell_y;
            let Some(first) = eval(&mut systems[0], x, y) else {
                continue;
            };
            let (fx, fy) = match systems.get_mut(1) {
                Some(dy) => match eval(dy, x, y) {
                    Some(second) => (first, second),
                    None => continue,
                },
                None => (1.0, first),
            };
            if fx.hypot(fy).is_finite() {
                vectors.push((x, y, fx, fy));
            }
        }
    }
    let largest = vectors
        .iter()
        .map(|(_, _, fx, fy)| fx.hypot(*fy))
        .fold(0.0, f64::max);
    let slope_field = request.dy.is_none();
    Ok(vectors
        .into_iter()
        .map(|(x, y, fx, fy)| {
            let magnitude = fx.hypot(fy);
            let (sx, sy) = (fx / cell_x, fy / cell_y);
            let max = sx.abs().max(sy.abs());
            let (sx, sy) = if max.is_finite() && max > 0.0 {
                (sx / max, sy / max)
            } else if fx == 0.0 && fy == 0.0 {
                (0.0, 0.0)
            } else {
                // Rare extreme scales: normalize in log space before either
                // screen component can overflow or underflow to zero.
                let lx = fx.abs().ln() - cell_x.ln();
                let ly = fy.abs().ln() - cell_y.ln();
                let max = lx.max(ly);
                (
                    fx.signum() * (lx - max).exp(),
                    fy.signum() * (ly - max).exp(),
                )
            };
            let norm = sx.hypot(sy);
            let reach = if norm == 0.0 {
                0.0
            } else if slope_field || largest == 0.0 {
                0.4 / norm
            } else {
                0.8 / norm * (magnitude / largest)
            };
            let (dx, dy) = (sx * reach * cell_x, sy * reach * cell_y);
            let (start, end) = if slope_field {
                (
                    Point {
                        x: x - dx,
                        y: y - dy,
                    },
                    Point {
                        x: x + dx,
                        y: y + dy,
                    },
                )
            } else {
                (
                    Point { x, y },
                    Point {
                        x: x + dx,
                        y: y + dy,
                    },
                )
            };
            FieldSegment {
                start,
                end,
                magnitude,
            }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(equations: &[(&str, &str, f64)], start: f64, end: f64) -> OdeRequest {
        OdeRequest {
            equations: equations
                .iter()
                .map(|(v, d, i)| Equation {
                    variable: v.to_string(),
                    derivative: d.to_string(),
                    initial: *i,
                })
                .collect(),
            independent: "t".into(),
            start,
            end,
            context: Context::default(),
            tolerance: 1e-10,
            max_step: None,
        }
    }

    #[test]
    fn exponential_and_oscillator_match_closed_forms() {
        let growth = solve(&request(&[("y", "y", 1.0)], 0.0, 2.0)).unwrap();
        let last = *growth.states["y"].last().unwrap();
        assert!((last - 2f64.exp()).abs() < 1e-8, "{last}");
        let spring = solve(&request(&[("x", "v", 1.0), ("v", "-x", 0.0)], 0.0, 10.0)).unwrap();
        let x = *spring.states["x"].last().unwrap();
        assert!((x - 10f64.cos()).abs() < 1e-7, "{x}");
        let back = solve(&request(&[("y", "-2t y", 1.0)], 1.0, 0.0)).unwrap();
        assert!((back.states["y"].last().unwrap() - 1f64.exp()).abs() < 1e-8);
    }

    #[test]
    fn blow_up_stops_instead_of_looping() {
        let result = solve(&request(&[("y", "y^2", 1.0)], 0.0, 2.0)).unwrap();
        let stopped = result.stopped_at.expect("solution should stop near t = 1");
        assert!((stopped - 1.0).abs() < 1e-3, "{stopped}");
        let sqrt = solve(&request(&[("y", "-1/(2 sqrt(y))", 1.0)], 0.0, 5.0)).unwrap();
        assert!(sqrt.stopped_at.is_some());
    }

    #[test]
    fn slope_and_vector_fields() {
        let viewport = Viewport {
            x_min: -2.0,
            x_max: 2.0,
            y_min: -1.0,
            y_max: 1.0,
        };
        let slopes = field(&FieldRequest {
            dx: "x".into(),
            dy: None,
            viewport,
            density: 4,
            context: Context::default(),
        })
        .unwrap();
        assert_eq!(slopes.len(), 16);
        for s in &slopes {
            let centre = ((s.start.x + s.end.x) / 2.0, (s.start.y + s.end.y) / 2.0);
            let slope = (s.end.y - s.start.y) / (s.end.x - s.start.x);
            assert!((slope - centre.0).abs() < 1e-12);
        }
        let rotation = field(&FieldRequest {
            dx: "-y".into(),
            dy: Some("x".into()),
            viewport,
            density: 5,
            context: Context::default(),
        })
        .unwrap();
        for s in &rotation {
            let (dx, dy) = (s.end.x - s.start.x, s.end.y - s.start.y);
            assert!((dx * s.start.x + dy * s.start.y).abs() < 1e-12);
        }
    }
}
