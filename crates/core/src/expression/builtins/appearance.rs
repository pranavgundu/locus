use super::{Value, num};

pub(super) fn call(name: &str, a: Vec<Value>) -> Result<Value, String> {
    match name {
        "rgb" | "rgb255" | "hsv" | "okhsv" | "oklab" | "oklch" => {
            if !(3..=4).contains(&a.len()) {
                return Err(format!("{name} expects three or four numeric channels"));
            }
            let mut v = a.into_iter().map(num).collect::<Result<Vec<_>, _>>()?;
            if v.len() == 3 {
                v.push(1.0)
            }
            let color = match name {
                "rgb" | "rgb255" => crate::interaction::Color::rgb255(v[0], v[1], v[2], v[3]),
                "hsv" => crate::interaction::Color::hsv(v[0], v[1], v[2], v[3]),
                "okhsv" => crate::interaction::Color::okhsv(v[0], v[1], v[2], v[3]),
                "oklab" => crate::interaction::Color::oklab(v[0], v[1], v[2], v[3]),
                _ => crate::interaction::Color::oklch(v[0], v[1], v[2], v[3]),
            }?;
            Ok(Value::color(color))
        }
        "tone" => {
            if !(1..=2).contains(&a.len()) {
                return Err("tone expects frequency and optional gain".into());
            }
            let frequency = num(a[0].clone())?;
            let gain = if a.len() == 2 {
                num(a[1].clone())?
            } else {
                1.0
            };
            Ok(Value::Tone(crate::tone::Tone::new(frequency, gain)?))
        }
        _ => Err(format!("unknown function '{name}'")),
    }
}
