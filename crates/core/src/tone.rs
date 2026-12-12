use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "ToneInput")]
pub struct Tone {
    pub frequency: f64,
    pub gain: f64,
}
#[derive(Deserialize)]
struct ToneInput {
    frequency: f64,
    gain: f64,
}
impl TryFrom<ToneInput> for Tone {
    type Error = String;
    fn try_from(input: ToneInput) -> Result<Self, String> {
        Self::new(input.frequency, input.gain)
    }
}
impl Tone {
    pub fn new(frequency: f64, gain: f64) -> Result<Self, String> {
        if !frequency.is_finite() || !(20. ..=20_000.).contains(&frequency) {
            return Err("Tone frequency must be between 20 and 20000 Hz".into());
        }
        if !gain.is_finite() || gain < 0. {
            return Err("Tone gain must be finite and nonnegative".into());
        }
        Ok(Self {
            frequency,
            gain: gain.min(10.).min(660. / frequency),
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tone_caps_gain_at_all_frequencies() {
        assert_eq!(Tone::new(440., 5.).unwrap().gain, 1.5);
        assert_eq!(Tone::new(20., 50.).unwrap().gain, 10.);
        assert_eq!(Tone::new(6600., 1.).unwrap().gain, 0.1);
        assert!(Tone::new(19., 1.).is_err());
        assert!(Tone::new(440., -1.).is_err());
        let injected: Tone = serde_json::from_str(r#"{"frequency":6600,"gain":100}"#).unwrap();
        assert_eq!(injected.gain, 0.1);
        assert!(serde_json::from_str::<Tone>(r#"{"frequency":1,"gain":100}"#).is_err());
    }
}
