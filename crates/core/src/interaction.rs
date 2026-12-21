use serde::{Deserialize, Serialize};
use std::collections::HashMap;
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Playback {
    Indefinite,
    Loop,
    Once,
    PingPong,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Slider {
    pub min: f64,
    pub max: f64,
    pub step: Option<f64>,
    pub value: f64,

    pub speed: f64,
    pub playing: bool,
    pub playback: Playback,

    #[serde(default)]
    pub animation_position: Option<f64>,
}
impl Slider {
    pub fn validate(&self) -> Result<(), String> {
        if ![self.min, self.max, self.value, self.speed]
            .iter()
            .all(|v| v.is_finite())
            || self.min >= self.max
            || !(self.max - self.min).is_finite()
            || (!matches!(self.playback, Playback::Indefinite)
                && (self.value < self.min || self.value > self.max))
        {
            return Err("Invalid slider range, value, or speed".into());
        }
        if self.animation_position.is_some_and(|p| {
            !p.is_finite()
                || (!matches!(self.playback, Playback::Indefinite)
                    && (p < self.min || p > self.max))
        }) {
            return Err("Invalid slider animation position".into());
        }
        if self.step.is_some_and(|s| !s.is_finite() || s <= 0.) {
            return Err("Slider step must be finite and positive".into());
        }
        Ok(())
    }
    pub fn advance(&mut self, seconds: f64) -> Result<f64, String> {
        let mut next = self.clone();
        let value = next.advance_inner(seconds)?;
        *self = next;
        Ok(value)
    }
    fn advance_inner(&mut self, seconds: f64) -> Result<f64, String> {
        self.validate()?;
        if !seconds.is_finite() || seconds < 0. {
            return Err("Elapsed time must be finite and nonnegative".into());
        }
        if !self.playing || seconds == 0. || self.speed == 0. {
            return Ok(self.value);
        }
        let delta = seconds * self.speed;
        if !delta.is_finite() {
            return Err("Animation time overflow".into());
        }
        let span = self.max - self.min;
        let position = self.animation_position.unwrap_or(self.value) - self.min + delta;
        if !position.is_finite() {
            return Err("Animation position overflow".into());
        }
        let next = match self.playback {
            Playback::Indefinite => self.min + position,
            Playback::Loop => self.min + position.rem_euclid(span),
            Playback::Once => {
                let v = (self.min + position).clamp(self.min, self.max);
                if v == self.min || v == self.max {
                    self.playing = false;
                }
                v
            }
            Playback::PingPong => {
                if !(2. * span).is_finite() {
                    return Err("Animation range overflow".into());
                }
                let phase = position.rem_euclid(2. * span);
                let positive = if phase == 0. {
                    true
                } else if phase == span {
                    false
                } else {
                    (phase < span) == (self.speed > 0.)
                };
                self.speed = self.speed.abs() * if positive { 1. } else { -1. };
                self.min
                    + if phase <= span {
                        phase
                    } else {
                        2. * span - phase
                    }
            }
        };

        if !next.is_finite() {
            return Err("Animation value overflow".into());
        }
        self.value = self.quantize(next, matches!(self.playback, Playback::Indefinite))?;
        self.animation_position = Some(next);
        Ok(self.value)
    }
    fn quantize(&self, value: f64, indefinite: bool) -> Result<f64, String> {
        let value = if indefinite {
            value
        } else {
            value.clamp(self.min, self.max)
        };
        let Some(step) = self.step else {
            return Ok(value);
        };
        let index = (value - self.min) / step;
        let max_index = (self.max - self.min) / step;
        if !index.is_finite() || !max_index.is_finite() {
            return Err("Slider step resolution is too small".into());
        }
        let index = if indefinite {
            index.round()
        } else {
            index.round().clamp(0., max_index.floor())
        };
        let value = self.min + index * step;
        if !value.is_finite() {
            return Err("Slider step overflow".into());
        }
        Ok(value)
    }

    pub fn set_expanding(&mut self, value: f64) -> Result<(), String> {
        self.validate()?;
        if !value.is_finite() {
            return Err("Slider value must be finite".into());
        }
        let min = self.min.min(value);
        let max = self.max.max(value);
        if !(max - min).is_finite() {
            return Err("Expanded slider range overflow".into());
        }
        let mut next = self.clone();
        next.min = min;
        next.max = max;
        next.set(value)?;
        *self = next;
        Ok(())
    }
    pub fn set(&mut self, value: f64) -> Result<(), String> {
        self.validate()?;
        if !value.is_finite() {
            return Err("Slider value must be finite".into());
        }
        self.value = self.quantize(value, false)?;
        self.animation_position = None;
        Ok(())
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DynamicBounds {
    pub min: String,
    pub max: String,
    pub step: Option<String>,
}
impl DynamicBounds {
    pub fn resolve(
        &self,
        slider: &Slider,
        context: &crate::expression::Context,
    ) -> Result<Slider, String> {
        let mut next = slider.clone();
        next.min = crate::expression::evaluate(&self.min, context)?.as_number()?;
        next.max = crate::expression::evaluate(&self.max, context)?.as_number()?;
        next.step = self
            .step
            .as_ref()
            .map(|s| crate::expression::evaluate(s, context).and_then(|v| v.as_number()))
            .transpose()?;
        if !next.min.is_finite() || !next.max.is_finite() || next.min >= next.max {
            return Err("Dynamic slider bounds must be finite and increasing".into());
        }
        next.value = next.value.clamp(next.min, next.max);
        next.animation_position = None;
        next.validate()?;
        let value = next.value;
        next.set(value)?;
        Ok(next)
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Assignment {
    pub variable: String,
    pub expression: String,
}

pub fn apply_actions(
    state: &mut HashMap<String, crate::expression::Value>,
    actions: &[Assignment],
) -> Result<(), String> {
    if actions.len() > 1000 {
        return Err("Too many simultaneous actions".into());
    }
    let context = crate::expression::Context {
        variables: state.clone().into(),
        ..Default::default()
    };
    state.extend(evaluate_actions(&context, actions)?);
    Ok(())
}

pub fn evaluate_actions(
    context: &crate::expression::Context,
    actions: &[Assignment],
) -> Result<HashMap<String, crate::expression::Value>, String> {
    if actions.len() > 1000 {
        return Err("Too many simultaneous actions".into());
    }
    let mut updates = HashMap::new();
    for (index, action) in actions.iter().enumerate() {
        let mut chars = action.variable.chars();
        if !chars
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
            || !chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
            || matches!(action.variable.as_str(), "pi" | "e" | "tau")
        {
            return Err("Invalid or reserved action variable".into());
        }
        if updates.contains_key(&action.variable) {
            return Err("An action cannot assign a variable twice".into());
        }
        let mut seeded_context = context.clone();
        seeded_context.random_seed = seeded_context.random_seed.wrapping_add(index as u64);
        updates.insert(
            action.variable.clone(),
            crate::expression::evaluate(&action.expression, &seeded_context)?,
        );
    }
    Ok(updates)
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(try_from = "ColorInput")]
pub struct Color {
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub a: f64,
}
#[derive(Deserialize)]
struct ColorInput {
    r: f64,
    g: f64,
    b: f64,
    a: f64,
}
impl TryFrom<ColorInput> for Color {
    type Error = String;
    fn try_from(input: ColorInput) -> Result<Self, String> {
        Self::rgb(input.r, input.g, input.b, input.a)
    }
}
thread_local! {
    static CLAMP_CHANNELS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `f` with out-of-range color channels clamped instead of rejected, as a
/// color field wants: a gradient keeps going past the ends of its range.
pub fn clamping_channels<T>(f: impl FnOnce() -> T) -> T {
    let previous = CLAMP_CHANNELS.with(|c| c.replace(true));
    let out = f();
    CLAMP_CHANNELS.with(|c| c.set(previous));
    out
}
fn clamping() -> bool {
    CLAMP_CHANNELS.with(|c| c.get())
}

impl Color {
    pub fn rgb(r: f64, g: f64, b: f64, a: f64) -> Result<Self, String> {
        if clamping() && [r, g, b, a].iter().all(|v| !v.is_nan()) {
            let c = |v: f64| v.clamp(0., 1.);
            return Ok(Self {
                r: c(r),
                g: c(g),
                b: c(b),
                a: c(a),
            });
        }
        if [r, g, b, a]
            .iter()
            .any(|v| !v.is_finite() || !(0. ..=1.).contains(v))
        {
            return Err("Color channels must be between zero and one".into());
        }
        Ok(Self { r, g, b, a })
    }

    pub fn rgb255(r: f64, g: f64, b: f64, a: f64) -> Result<Self, String> {
        if !clamping()
            && [r, g, b]
                .iter()
                .any(|v| !v.is_finite() || !(0. ..=255.).contains(v))
        {
            return Err("RGB channels must be between 0 and 255".into());
        }
        Self::rgb(r / 255., g / 255., b / 255., a)
    }
    /// A color from converted channels.
    fn from_srgb((r, g, b): (f64, f64, f64), a: f64) -> Result<Self, String> {
        let clip = |v: f64| if v.is_nan() { v } else { v.clamp(0., 1.) };
        Self::rgb(clip(r), clip(g), clip(b), a)
    }
    pub fn oklab(l: f64, a: f64, b: f64, alpha: f64) -> Result<Self, String> {
        let (l, a, b) = if clamping() {
            (l.clamp(0., 1.), a.clamp(-0.4, 0.4), b.clamp(-0.4, 0.4))
        } else {
            (l, a, b)
        };
        if !l.is_finite()
            || !(0. ..=1.).contains(&l)
            || !a.is_finite()
            || !b.is_finite()
            || a.abs() > 0.4
            || b.abs() > 0.4
        {
            return Err("Invalid OKLab channels".into());
        }
        Self::from_srgb(
            {
                use palette::IntoColor;
                let c: palette::Srgb<f64> = palette::Oklab::new(l, a, b).into_color();
                (c.red, c.green, c.blue)
            },
            alpha,
        )
    }
    pub fn oklch(l: f64, c: f64, h: f64, alpha: f64) -> Result<Self, String> {
        let (l, c) = if clamping() {
            (l.clamp(0., 1.), c.clamp(0., 0.4))
        } else {
            (l, c)
        };
        if !l.is_finite()
            || !(0. ..=1.).contains(&l)
            || !c.is_finite()
            || !(0. ..=0.4).contains(&c)
            || !h.is_finite()
        {
            return Err("Invalid OKLCH channels".into());
        }
        Self::from_srgb(
            {
                use palette::IntoColor;
                let x: palette::Srgb<f64> =
                    palette::Oklch::new(l, c, h.rem_euclid(360.)).into_color();
                (x.red, x.green, x.blue)
            },
            alpha,
        )
    }
    pub fn okhsv(h: f64, s: f64, v: f64, alpha: f64) -> Result<Self, String> {
        let (s, v) = if clamping() {
            (s.clamp(0., 1.), v.clamp(0., 1.))
        } else {
            (s, v)
        };
        if !h.is_finite()
            || [s, v]
                .iter()
                .any(|x| !x.is_finite() || !(0. ..=1.).contains(x))
        {
            return Err("Invalid OKHSV channels".into());
        }
        Self::from_srgb(
            {
                use palette::IntoColor;
                let x: palette::Srgb<f64> =
                    palette::Okhsv::new(h.rem_euclid(360.), s, v).into_color();
                (x.red, x.green, x.blue)
            },
            alpha,
        )
    }
    pub fn hsv(h: f64, s: f64, v: f64, a: f64) -> Result<Self, String> {
        if !h.is_finite()
            || [s, v, a]
                .iter()
                .any(|x| !x.is_finite() || !(0. ..=1.).contains(x))
        {
            return Err("Invalid HSV color".into());
        }
        let h = h.rem_euclid(360.) / 60.;
        let c = v * s;
        let x = c * (1. - (h % 2. - 1.).abs());
        let m = v - c;
        let (r, g, b) = match h as u32 {
            0 => (c, x, 0.),
            1 => (x, c, 0.),
            2 => (0., c, x),
            3 => (0., x, c),
            4 => (x, 0., c),
            _ => (c, 0., x),
        };
        Self::rgb(r + m, g + m, b + m, a)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn animation_bounces_and_stops() {
        let mut s = Slider {
            min: 0.,
            max: 10.,
            step: Some(1.),
            value: 9.,
            speed: 3.,
            playing: true,
            playback: Playback::PingPong,
            animation_position: None,
        };
        assert_eq!(s.advance(1.).unwrap(), 8.);
        assert_eq!(s.speed, -3.);
        assert_eq!(s.advance(1.).unwrap(), 5.);
        s.playback = Playback::Once;
        s.advance(5.).unwrap();
        assert_eq!(s.value, 0.);
        assert!(!s.playing);
    }
    #[test]
    fn stepped_animation_accumulates_substep_frames() {
        let mut s = Slider {
            min: 0.,
            max: 10.,
            step: Some(1.),
            value: 0.,
            speed: 1.,
            playing: true,
            playback: Playback::Loop,
            animation_position: None,
        };
        for _ in 0..10 {
            s.advance(0.1).unwrap();
        }
        assert_eq!(s.value, 1.);
        assert!(s.advance(f64::INFINITY).is_err());
        assert_eq!(s.value, 1.);
    }
    #[test]
    fn actions_are_atomic() {
        use crate::expression::Value::Number;
        let mut state = HashMap::from([("a".into(), Number(1.)), ("b".into(), Number(2.))]);
        apply_actions(
            &mut state,
            &[
                Assignment {
                    variable: "a".into(),
                    expression: "b".into(),
                },
                Assignment {
                    variable: "b".into(),
                    expression: "a".into(),
                },
            ],
        )
        .unwrap();
        assert_eq!(state["a"], Number(2.));
        let before = state.clone();
        assert!(
            apply_actions(
                &mut state,
                &[Assignment {
                    variable: "a".into(),
                    expression: "missing".into()
                }]
            )
            .is_err()
        );
        assert_eq!(state, before);
    }
}

#[cfg(test)]
mod perceptual_color_tests {
    use super::Color;

    #[test]
    fn colors_outside_the_srgb_gamut_are_clipped_not_rejected() {
        // Fully saturated OKLab/OKLCH colors reach past sRGB; they must still be a color.
        let lab = Color::oklab(0.5, 0.35, -0.35, 1.0).unwrap();
        let lch = Color::oklch(0.9, 0.4, 200.0, 1.0).unwrap();
        for c in [lab, lch] {
            assert!([c.r, c.g, c.b].iter().all(|v| (0.0..=1.0).contains(v)));
        }
        assert!(
            Color::oklab(0.5, 0.5, 0.0, 1.0).is_err(),
            "channel ranges are still enforced"
        );
    }
}
