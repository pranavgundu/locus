use super::{AngleMode, Value, finite, magnitude, num, real_nth_root, real_power};

pub(super) fn call(name: &str, a: Vec<Value>, angle_mode: AngleMode) -> Result<Value, String> {
    let arity = |n: usize| {
        if a.len() == n {
            Ok(())
        } else {
            Err(format!("{name} expects {n} argument(s)"))
        }
    };
    let one = || {
        arity(1)?;
        num(a[0].clone())
    };
    let unary = |f: fn(f64) -> f64| -> Result<Value, String> { finite(f(one()?)) };
    match name {
        "sin" | "cos" | "tan" => {
            let mut x = one()?;
            if angle_mode == AngleMode::Degrees {
                x = x.to_radians();
            }
            finite(match name {
                "sin" => x.sin(),
                "cos" => x.cos(),
                _ => x.tan(),
            })
        }
        "csc" | "sec" | "cot" => {
            let mut x = one()?;
            if angle_mode == AngleMode::Degrees {
                x = x.to_radians();
            }
            let (s, c) = (x.sin(), x.cos());
            // At a pole the two one-sided limits are +∞ and −∞: no value.
            if (if name == "sec" { c } else { s }) == 0.0 {
                return Ok(Value::Undefined);
            }
            finite(match name {
                "csc" => 1.0 / s,
                "sec" => 1.0 / c,
                _ => c / s,
            })
        }
        "asin" | "acos" | "atan" => {
            let x = one()?;
            let r = match name {
                "asin" => x.asin(),
                "acos" => x.acos(),
                _ => x.atan(),
            };
            finite(if angle_mode == AngleMode::Degrees {
                r.to_degrees()
            } else {
                r
            })
        }
        "arcsin" | "arccos" | "arctan" => {
            let x = one()?;
            let r = match name {
                "arcsin" => x.asin(),
                "arccos" => x.acos(),
                _ => x.atan(),
            };
            finite(if angle_mode == AngleMode::Degrees {
                r.to_degrees()
            } else {
                r
            })
        }
        "acsc" | "asec" | "acot" | "arccsc" | "arcsec" | "arccot" => {
            let x = one()?;
            let r = match name {
                "acsc" | "arccsc" => (1.0 / x).asin(),
                "asec" | "arcsec" => (1.0 / x).acos(),
                _ => 1.0f64.atan2(x),
            };
            finite(if angle_mode == AngleMode::Degrees {
                r.to_degrees()
            } else {
                r
            })
        }
        // csch, coth and acsch have a sign-changing pole at 0: no value there.
        "csch" => unary(|x| if x == 0.0 { f64::NAN } else { real_csch(x) }),
        "sech" => unary(real_sech),
        "coth" => unary(|x| if x == 0.0 { f64::NAN } else { real_coth(x) }),
        "acsch" => unary(|x| {
            if x == 0.0 {
                f64::NAN
            } else if x.abs() < 1.0e-150 {
                x.signum() * (2.0f64.ln() - x.abs().ln())
            } else {
                (1.0 / x).asinh()
            }
        }),
        "asech" => unary(|x| {
            if x > 0.0 && x < 1.0e-150 {
                2.0f64.ln() - x.ln()
            } else if x > 0.0 && x <= 1.0 {
                (1.0 / x).acosh()
            } else {
                f64::NAN
            }
        }),
        "acoth" => unary(|x| crate::special::atanh(1.0 / x)),
        "sinh" => unary(f64::sinh),
        "cosh" => unary(f64::cosh),
        "tanh" => unary(f64::tanh),
        "asinh" => unary(f64::asinh),
        "erf" => unary(crate::special::erf),
        "erfc" => unary(crate::special::erfc),
        "arg" if matches!(a.as_slice(), [Value::Number(_)]) => finite(if one()? >= 0.0 {
            0.0
        } else if angle_mode == AngleMode::Degrees {
            180.0
        } else {
            std::f64::consts::PI
        }),
        "real" | "conj" if matches!(a.as_slice(), [Value::Number(_)]) => finite(one()?),
        "imag" if matches!(a.as_slice(), [Value::Number(_)]) => finite(0.0),
        "acosh" => unary(f64::acosh),
        "atanh" => unary(crate::special::atanh),
        "sqrt" => unary(f64::sqrt),
        "cbrt" => unary(f64::cbrt),
        "sign" => {
            let x = one()?;
            finite(if x == 0.0 { 0.0 } else { x.signum() })
        }
        "abs"
            if a.len() == 1
                && matches!(
                    a[0],
                    Value::Point(..) | Value::Point3(..) | Value::Vector { .. }
                ) =>
        {
            finite(magnitude(&a[0])?)
        }
        "abs" => unary(f64::abs),
        "floor" => unary(f64::floor),
        "ceil" => unary(f64::ceil),
        "round" if a.len() == 1 => unary(f64::round),
        "round" if a.len() == 2 => {
            let x = num(a[0].clone())?;
            let places = num(a[1].clone())?;
            if places.fract() != 0.0 || places.abs() > 308.0 {
                return Err("round places must be an integer between -308 and 308".into());
            }
            finite(round_decimal(x, places))
        }
        "trunc" => unary(f64::trunc),
        "exp" => unary(f64::exp),
        "ln" => unary(f64::ln),
        "log" | "log10" if a.len() == 1 => unary(f64::log10),
        "log" | "logbase" if a.len() == 2 => {
            let x = num(a[0].clone())?;
            let base = num(a[1].clone())?;
            if x <= 0.0 && base > 0.0 && base != 1.0 {
                return Ok(Value::Undefined);
            }
            if x <= 0.0 || base <= 0.0 || base == 1.0 {
                return Err(
                    "logarithm requires a positive value and a positive base other than one".into(),
                );
            }
            finite(x.log(base))
        }
        "log2" => unary(f64::log2),
        "min" | "max" => {
            if a.is_empty() {
                return Err(format!("{name} expects at least one argument"));
            }
            let mut vals = Vec::new();
            for item in a {
                match item {
                    Value::Number(n) => vals.push(n),
                    Value::List(items) => {
                        for item in items {
                            if !matches!(item, Value::Undefined) {
                                vals.push(num(item)?);
                            }
                        }
                    }
                    _ => return Err(format!("{name} expects numbers")),
                }
            }
            if vals.is_empty() {
                return Ok(Value::Undefined);
            }
            finite(if name == "min" {
                vals.into_iter().fold(f64::INFINITY, f64::min)
            } else {
                vals.into_iter().fold(f64::NEG_INFINITY, f64::max)
            })
        }
        "atan2" => {
            arity(2)?;
            let r = num(a[0].clone())?.atan2(num(a[1].clone())?);
            finite(if angle_mode == AngleMode::Degrees {
                r.to_degrees()
            } else {
                r
            })
        }
        "gamma" => {
            let x = one()?;
            // At 0, -1, -2, … the limits from either side are +∞ and -∞.
            if x <= 0.0 && x.fract() == 0.0 {
                return Ok(Value::Undefined);
            }
            if x.fract() == 0.0 && x <= 171.0 {
                // gamma(n) = (n-1)! exactly for whole numbers.
                return factorial(x - 1.0);
            }
            finite(gamma_lanczos(x))
        }
        "factorial" => {
            let n = one()?;
            factorial(n)
        }
        "pow" | "mod" => {
            arity(2)?;
            let x = num(a[0].clone())?;
            let y = num(a[1].clone())?;
            match name {
                "pow" => real_power(x, y),
                _ => {
                    if y == 0.0 {
                        Err("modulo by zero".into())
                    } else {
                        let remainder = x % y;
                        finite(if remainder != 0.0 && remainder.signum() != y.signum() {
                            remainder + y
                        } else {
                            remainder
                        })
                    }
                }
            }
        }
        "gcd" | "lcm" => {
            let mut xs = Vec::new();
            for v in a {
                match v {
                    Value::Number(n) => xs.push(n),
                    Value::List(v) => {
                        xs.extend(v.into_iter().map(num).collect::<Result<Vec<_>, _>>()?)
                    }
                    _ => return Err(format!("{name} expects integers")),
                }
            }
            if xs.is_empty() || xs.iter().any(|x| x.fract() != 0.0) {
                return Err(format!("{name} expects integers"));
            }
            fn gcd(mut a: u64, mut b: u64) -> u64 {
                while b != 0 {
                    let r = a % b;
                    a = b;
                    b = r;
                }
                a
            }
            if xs.iter().any(|x| x.abs() >= 18_446_744_073_709_551_616.0) {
                return Err(format!("{name} integer is outside the supported range"));
            }
            let mut n = xs[0].abs() as u64;
            for x in xs.iter().skip(1).map(|x| x.abs() as u64) {
                let g = gcd(n, x);
                n = if name == "gcd" {
                    g
                } else {
                    if n == 0 || x == 0 {
                        0
                    } else {
                        n.checked_div(g)
                            .and_then(|v| v.checked_mul(x))
                            .ok_or("lcm overflow")?
                    }
                };
            }
            finite(n as f64)
        }
        "nthroot" => {
            arity(2)?;
            let x = num(a[0].clone())?;
            let n = num(a[1].clone())?;
            real_nth_root(x, n)
        }
        "npr" | "ncr" => {
            arity(2)?;
            let n = num(a[0].clone())?;
            let r = num(a[1].clone())?;
            if !n.is_finite()
                || !r.is_finite()
                || n.fract() != 0.0
                || r.fract() != 0.0
                || r < 0.0
                || r > n
            {
                return Err("nPr/nCr require integers with 0 <= r <= n".into());
            }
            let work = if name == "ncr" { r.min(n - r) } else { r };
            // For nCr, every factor after symmetry is at least two. For nPr,
            // the product is at least r!. No larger loop can have a finite result.
            if work >= 1024.0 {
                return finite(f64::INFINITY);
            }
            let mut result = 1.0;
            for i in 1..=work as usize {
                let i = i as f64;
                let numerator = n - (work - i);
                result *= if name == "ncr" {
                    numerator / i
                } else {
                    numerator
                };
                if !result.is_finite() {
                    break;
                }
            }
            finite(result)
        }
        _ => Err(format!("unknown function '{name}'")),
    }
}
pub(in crate::expression) fn round_decimal(x: f64, places: f64) -> f64 {
    let factor = 10.0f64.powf(places);
    let scaled = x * factor;
    // If scaling overflows, a unit at that scale is far smaller than the
    // spacing between neighboring values of x.
    if places > 0.0 && scaled.is_infinite() {
        x
    } else {
        scaled.round() / factor
    }
}

pub(in crate::expression) fn real_csch(x: f64) -> f64 {
    if x.abs() < 20.0 {
        1.0 / x.sinh()
    } else {
        (std::f64::consts::LN_2 - x.abs()).exp().copysign(x)
    }
}

pub(in crate::expression) fn real_sech(x: f64) -> f64 {
    if x.abs() < 20.0 {
        1.0 / x.cosh()
    } else {
        (std::f64::consts::LN_2 - x.abs()).exp()
    }
}

pub(in crate::expression) fn real_coth(x: f64) -> f64 {
    1.0 / x.tanh()
}

pub(in crate::expression) fn factorial(n: f64) -> Result<Value, String> {
    if n >= 171.0 || n < -10_000.0 {
        return Err("factorial is outside the supported real domain".into());
    }
    if n.fract() == 0.0 && n >= 0.0 {
        return finite((1..=n as u64).fold(1.0, |a, b| a * b as f64));
    }
    if n.fract() == 0.0 {
        return Err("factorial is undefined at negative integers".into());
    }
    finite(gamma_lanczos(n + 1.0))
}
fn gamma_lanczos(z: f64) -> f64 {
    const P: [f64; 9] = [
        0.999_999_999_999_809_9,
        676.5203681218851,
        -1259.1392167224028,
        771.323_428_777_653_1,
        -176.615_029_162_140_6,
        12.507343278686905,
        -0.13857109526572012,
        9.984_369_578_019_572e-6,
        1.5056327351493116e-7,
    ];
    if z <= 0.0 && z == z.floor() {
        return f64::INFINITY;
    }
    if z < 0.5 {
        return std::f64::consts::PI / ((std::f64::consts::PI * z).sin() * gamma_lanczos(1.0 - z));
    }
    let zz = z - 1.0;
    let mut x = P[0];
    for (i, p) in P.iter().enumerate().skip(1) {
        x += p / (zz + i as f64);
    }
    let t = zz + 7.5;
    ((2.0 * std::f64::consts::PI).sqrt().ln() + (zz + 0.5) * t.ln() - t + x.ln()).exp()
}
