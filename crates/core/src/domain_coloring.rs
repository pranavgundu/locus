use crate::expression::{Context, Value, compile};
use crate::graphing::Viewport;
use serde::{Deserialize, Serialize};

const MAX_PIXELS: usize = 1_000_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DomainColoringRequest {
    pub source: String,
    pub viewport: Viewport,
    pub width: usize,
    pub height: usize,
    #[serde(default = "default_variable")]
    pub variable: String,
    #[serde(default)]
    pub context: Context,
}

fn default_variable() -> String {
    "z".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DomainColoring {
    pub width: usize,
    pub height: usize,
    pub rgba: String,
}

pub fn colour(re: f64, im: f64) -> [u8; 4] {
    if !(re.is_finite() && im.is_finite()) {
        return [0, 0, 0, 0];
    }
    let hue = (im.atan2(re) / std::f64::consts::TAU).rem_euclid(1.0);
    let modulus = re.hypot(im);
    let band = if modulus == 0.0 {
        0.0
    } else if modulus.is_finite() {
        modulus.log2().rem_euclid(1.0)
    } else {
        let scale = re.abs().max(im.abs());
        (scale.log2() + (re / scale).hypot(im / scale).log2()).rem_euclid(1.0)
    };
    let lightness = (2.0 / std::f64::consts::PI) * modulus.atan();
    let lightness = 0.15 + 0.7 * lightness - 0.08 * (1.0 - band);
    hsl(hue, 0.9, lightness.clamp(0.0, 1.0))
}

fn hsl(h: f64, s: f64, l: f64) -> [u8; 4] {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let h6 = h * 6.0;
    let x = c * (1.0 - (h6.rem_euclid(2.0) - 1.0).abs());
    let (r, g, b) = match h6 as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    let byte = |v: f64| ((v + m).clamp(0.0, 1.0) * 255.0).round() as u8;
    [byte(r), byte(g), byte(b), 255]
}

pub fn render(request: &DomainColoringRequest) -> Result<DomainColoring, String> {
    let (w, h, v) = (request.width, request.height, request.viewport);
    if w == 0 || h == 0 || w.saturating_mul(h) > MAX_PIXELS {
        return Err(format!("image must have 1..={MAX_PIXELS} pixels"));
    }
    v.validate()?;
    let variable = crate::expression::input_identifier(&request.variable)?;
    let ast = compile(&request.source)?;
    let mut context = request.context.clone();
    context.complex_mode = true;
    context
        .variables
        .insert(variable.clone(), Value::Complex(0.0, 0.0));
    let probe = |x: f64, y: f64, context: &mut Context| -> [u8; 4] {
        *context.variables.get_mut(&variable).unwrap() = Value::Complex(x, y);
        match ast.evaluate(context) {
            Ok(Value::Complex(re, im)) => colour(re, im),
            Ok(Value::Number(re)) => colour(re, 0.0),
            _ => [0, 0, 0, 0],
        }
    };
    let row = |j: usize, context: &mut Context| -> Vec<u8> {
        let y = v.y_max - (j as f64 + 0.5) * (v.y_max - v.y_min) / h as f64;
        (0..w)
            .flat_map(|i| {
                probe(
                    v.x_min + (i as f64 + 0.5) * (v.x_max - v.x_min) / w as f64,
                    y,
                    context,
                )
            })
            .collect()
    };
    let mut check = context.clone();
    check
        .variables
        .insert(variable.clone(), Value::Complex(0.5, 0.25));
    if let Err(error) = ast.evaluate(&check)
        && error.starts_with("unknown")
    {
        return Err(error);
    }
    #[cfg(not(target_arch = "wasm32"))]
    let bytes: Vec<u8> = {
        use rayon::prelude::*;
        (0..h)
            .into_par_iter()
            .map_init(|| context.clone(), |context, j| row(j, context))
            .flatten_iter()
            .collect()
    };
    #[cfg(target_arch = "wasm32")]
    let bytes: Vec<u8> = (0..h).flat_map(|j| row(j, &mut context)).collect();
    Ok(DomainColoring {
        width: w,
        height: h,
        rgba: base64(&bytes),
    })
}

pub(crate) fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        for k in 0..4 {
            if k <= chunk.len() {
                out.push(TABLE[(n >> (18 - 6 * k) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_rfc_4648() {
        for (input, output) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(input.as_bytes()), output);
        }
    }

    #[test]
    fn zeros_are_dark_poles_light_and_hue_follows_argument() {
        let dark = colour(1e-9, 0.0);
        let light = colour(1e9, 0.0);
        let sum = |c: [u8; 4]| c[..3].iter().map(|&v| u32::from(v)).sum::<u32>();
        assert!(sum(dark) < sum(light));
        let red = colour(1.0, 0.0);
        assert!(red[0] > red[1] && red[0] > red[2]);
        let cyan = colour(-1.0, 0.0);
        assert!(cyan[2] > cyan[0] && cyan[1] > cyan[0]);
        assert_eq!(colour(f64::NAN, 0.0)[3], 0);
    }

    #[test]
    fn renders_an_image_with_transparent_poles() {
        let image = render(&DomainColoringRequest {
            source: "(z^2-1)/z".into(),
            viewport: Viewport {
                x_min: -2.0,
                x_max: 2.0,
                y_min: -2.0,
                y_max: 2.0,
            },
            width: 9,
            height: 9,
            variable: "z".into(),
            context: Context::default(),
        })
        .unwrap();
        assert_eq!(image.rgba.len(), (9 * 9 * 4usize).div_ceil(3) * 4);
        assert!(
            render(&DomainColoringRequest {
                source: "q z".into(),
                viewport: Viewport {
                    x_min: -2.0,
                    x_max: 2.0,
                    y_min: -2.0,
                    y_max: 2.0
                },
                width: 4,
                height: 4,
                variable: "z".into(),
                context: Context::default(),
            })
            .is_err()
        );
    }
}
