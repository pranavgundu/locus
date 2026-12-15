pub type Complex = (f64, f64);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Relation {
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
}

fn finite(z: Complex) -> Result<Complex, String> {
    if z.0.is_finite() && z.1.is_finite() {
        Ok(z)
    } else {
        Err("complex number-theory operation produced a non-finite value".into())
    }
}

pub fn complex_floor(z: Complex) -> Result<Complex, String> {
    finite(z)?;
    let (x, y) = (z.0.floor(), z.1.floor());
    let (fx, fy) = (z.0 - x, z.1 - y);
    if fx + fy < 1.0 {
        finite((x, y))
    } else if fx >= fy {
        finite((x + 1.0, y))
    } else {
        finite((x, y + 1.0))
    }
}

pub fn complex_ceil(z: Complex) -> Result<Complex, String> {
    finite(z)?;
    complex_floor((-z.0, -z.1)).map(|v| (-v.0, -v.1))
}

pub fn complex_round(z: Complex, places: i32) -> Result<Complex, String> {
    finite(z)?;
    if !(-308..=308).contains(&places) {
        return Err("round decimal places must be between -308 and 308".into());
    }
    let factor = 10.0_f64.powi(places);
    let round = |x: f64| {
        let scaled = x * factor;
        if !scaled.is_finite() {
            return Ok(x);
        }
        let value = scaled.round() / factor;
        if value.is_finite() {
            Ok(value)
        } else {
            Err("complex rounding overflow".to_string())
        }
    };
    finite((round(z.0)?, round(z.1)?))
}

pub fn complex_mod(a: Complex, b: Complex) -> Result<Complex, String> {
    finite(a)?;
    finite(b)?;
    if b == (0.0, 0.0) {
        return Err("complex modulo by zero".into());
    }
    let q = complex_floor(div(a, b)?)?;
    let product = mul(b, q);
    finite((a.0 - product.0, a.1 - product.1))
}

pub fn gaussian_gcd(a: Complex, b: Complex) -> Result<Complex, String> {
    validate_gaussian(a)?;
    validate_gaussian(b)?;
    if a == (0.0, 0.0) && b == (0.0, 0.0) {
        return Ok((0.0, 0.0));
    }
    let (mut x, mut y) = (a, b);
    for _ in 0..1024 {
        if y == (0.0, 0.0) {
            return normalize_first_quadrant(x);
        }
        let q = complex_round(div(x, y)?, 0)?;
        let r = finite((x.0 - mul(y, q).0, x.1 - mul(y, q).1))?;
        (x, y) = (y, r);
    }
    Err("Gaussian gcd exceeded its iteration limit".into())
}

pub fn gaussian_lcm(a: Complex, b: Complex) -> Result<Complex, String> {
    validate_gaussian(a)?;
    validate_gaussian(b)?;
    if a == (0.0, 0.0) || b == (0.0, 0.0) {
        return Ok((0.0, 0.0));
    }
    let g = gaussian_gcd(a, b)?;
    let product = mul(a, b);
    if product.0.abs().max(product.1.abs()) > 9_007_199_254_740_992.0 {
        return Err("Gaussian lcm is too large to compute exactly".into());
    }
    normalize_first_quadrant(complex_round(div(product, g)?, 0)?)
}

pub fn compare(a: Complex, b: Complex, relation: Relation) -> Result<bool, String> {
    finite(a)?;
    finite(b)?;
    let equal = a == b;
    if equal && matches!(relation, Relation::LessEqual | Relation::GreaterEqual) {
        return Ok(true);
    }
    if a.1 != 0.0 || b.1 != 0.0 {
        return Err("complex numbers with nonzero imaginary parts are unordered".into());
    }
    Ok(match relation {
        Relation::Less => a.0 < b.0,
        Relation::LessEqual => a.0 <= b.0,
        Relation::Greater => a.0 > b.0,
        Relation::GreaterEqual => a.0 >= b.0,
    })
}

pub fn sort_lex(values: &mut [Complex]) -> Result<(), String> {
    if values.iter().any(|z| !z.0.is_finite() || !z.1.is_finite()) {
        return Err("complex sorting requires finite values".into());
    }
    values.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)));
    Ok(())
}

fn validate_gaussian(z: Complex) -> Result<(), String> {
    finite(z)?;
    const MAX_EXACT_INT: f64 = 9_007_199_254_740_991.0;
    if z.0.fract() != 0.0
        || z.1.fract() != 0.0
        || z.0.abs() > MAX_EXACT_INT
        || z.1.abs() > MAX_EXACT_INT
    {
        return Err("Gaussian gcd/lcm requires exactly representable integer components".into());
    }
    Ok(())
}

fn normalize_first_quadrant(z: Complex) -> Result<Complex, String> {
    finite(z)?;
    let associates = [z, (-z.1, z.0), (-z.0, -z.1), (z.1, -z.0)];
    associates
        .into_iter()
        .filter(|v| v.0 >= 0.0 && v.1 >= 0.0)
        .max_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)))
        .ok_or_else(|| "could not normalize Gaussian integer".into())
}

fn div(a: Complex, b: Complex) -> Result<Complex, String> {
    finite(a)?;
    finite(b)?;
    if b == (0.0, 0.0) {
        return Err("complex division by zero".into());
    }
    let numerator_scale = a.0.abs().max(a.1.abs());
    if numerator_scale == 0.0 {
        return Ok((0.0, 0.0));
    }
    let denominator_scale = b.0.abs().max(b.1.abs());
    let scale = numerator_scale / denominator_scale;
    if !scale.is_finite() {
        return Err("complex division overflow".into());
    }
    let (ar, ai) = (a.0 / numerator_scale, a.1 / numerator_scale);
    let (br, bi) = (b.0 / denominator_scale, b.1 / denominator_scale);
    let den = br * br + bi * bi;
    finite((
        scale * (ar * br + ai * bi) / den,
        scale * (ai * br - ar * bi) / den,
    ))
}
fn mul(a: Complex, b: Complex) -> Complex {
    (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0)
}

#[cfg(test)]
mod tests {
    #[test]
    fn gaussian_lcm_is_rounded() {
        assert_eq!(gaussian_lcm((13.0, 7.0), (26.0, 14.0)).unwrap(), (26.0, 14.0));
    }
    use super::*;

    fn close(a: Complex, b: Complex) {
        assert!((a.0 - b.0).abs() < 1e-12, "{a:?} != {b:?}");
        assert!((a.1 - b.1).abs() < 1e-12, "{a:?} != {b:?}");
    }

    #[test]
    fn mcdonnell_floor_ceil_round_and_mod_examples() {
        close(complex_floor((2.9, 3.7)).unwrap(), (3.0, 3.0));
        close(complex_ceil((2.9, 3.7)).unwrap(), (3.0, 4.0));
        close(complex_round((2.9, 3.7), 0).unwrap(), (3.0, 4.0));
        close(complex_mod((2.9, 3.7), (0.0, 3.0)).unwrap(), (-0.1, 0.7));
        close(complex_floor((-1.2, -1.7)).unwrap(), (-1.0, -2.0));
        close(complex_round((1.25, -1.25), 1).unwrap(), (1.3, -1.3));
        assert!(complex_mod((1.0, 1.0), (0.0, 0.0)).is_err());
    }

    #[test]
    fn gaussian_gcd_lcm_table_example() {
        let a = (4.0, 2.0);
        let b = (1.0, -3.0);
        close(gaussian_gcd(a, b).unwrap(), (1.0, 1.0));
        close(gaussian_lcm(a, b).unwrap(), (10.0, 0.0));
        close(gaussian_gcd(a, (0.0, 0.0)).unwrap(), (4.0, 2.0));
        assert!(gaussian_gcd((1.5, 0.0), b).is_err());
    }

    #[test]
    fn complex_ordering_and_sorting_rules() {
        assert!(compare((3.0, 0.0), (4.0, 0.0), Relation::Less).unwrap());
        assert!(compare((3.0, 2.0), (3.0, 2.0), Relation::LessEqual).unwrap());
        assert!(compare((3.0, 2.0), (3.0, 1.0), Relation::Less).is_err());
        let mut values = [(2.0, 0.0), (1.0, 5.0), (1.0, -1.0)];
        sort_lex(&mut values).unwrap();
        assert_eq!(values, [(1.0, -1.0), (1.0, 5.0), (2.0, 0.0)]);
    }

    #[test]
    fn scaled_division_avoids_intermediate_overflow() {
        close(div((1e308, 1e308), (1e308, -1e308)).unwrap(), (0.0, 1.0));
        assert!(div((1e308, 0.0), (1e-308, 0.0)).is_err());
    }
}
