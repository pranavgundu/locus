use super::{Value, num};

pub(super) fn call(name: &str, a: Vec<Value>) -> Result<Value, String> {
    match name {
        "rgb" | "rgb255" | "hsv" | "okhsv" | "oklab" | "oklch" => {
            let mut v = match a.as_slice() {
                [Value::Point3(x, y, z)] => vec![*x, *y, *z],
                [_, _, _] | [_, _, _, _] => a.into_iter().map(num).collect::<Result<Vec<_>, _>>()?,
                _ => return Err(format!("{name} expects a three-coordinate point or three or four numeric channels")),
            };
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
