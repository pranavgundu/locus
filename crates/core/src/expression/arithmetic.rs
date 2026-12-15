use super::{
    MAX_LIST_ITEMS, TokenKind, Value, num, point_coordinates, point_from_coordinates, truth,
    vector_components, vector_from_components,
};

/// A real result: ±∞ is a value (`ln(0)` is −∞, `e^1000` overflows to ∞, and
/// lists keep ∞ for `max` and `sort`); only NaN (`∞−∞`, `0·∞`) is undefined.
pub(super) fn finite(n: f64) -> Result<Value, String> {
    Ok(if n.is_nan() {
        Value::Undefined
    } else {
        Value::Number(n)
    })
}
pub(super) fn complex_value(re: f64, im: f64) -> Result<Value, String> {
    if re.is_finite() && im.is_finite() {
        Ok(Value::Complex(
            if re == 0.0 { 0.0 } else { re },
            if im == 0.0 { 0.0 } else { im },
        ))
    } else {
        Err("complex operation produced a non-finite result".into())
    }
}
pub(super) fn as_complex(value: &Value) -> Result<(f64, f64), String> {
    match value {
        Value::Number(x) => Ok((*x, 0.0)),
        Value::Complex(re, im) => Ok((*re, *im)),
        _ => Err("expected a number or complex value".into()),
    }
}
pub(super) fn c_mul((a, b): (f64, f64), (c, d): (f64, f64)) -> (f64, f64) {
    (a * c - b * d, a * d + b * c)
}
pub(super) fn c_div((a, b): (f64, f64), (c, d): (f64, f64)) -> Result<(f64, f64), String> {
    let scale = c.abs().max(d.abs());
    if scale == 0.0 {
        return Err("division by zero".into());
    }
    let cr = c / scale;
    let dr = d / scale;
    let den = cr * cr + dr * dr;
    Ok((
        ((a / scale) * cr + (b / scale) * dr) / den,
        ((b / scale) * cr - (a / scale) * dr) / den,
    ))
}
pub(super) fn c_ln((a, b): (f64, f64)) -> Result<(f64, f64), String> {
    let r = a.hypot(b);
    if r == 0.0 {
        return Err("logarithm of zero".into());
    }
    Ok((r.ln(), b.atan2(a)))
}
pub(super) fn c_exp((a, b): (f64, f64)) -> Result<(f64, f64), String> {
    let r = a.exp();
    let z = (r * b.cos(), r * b.sin());
    if z.0.is_finite() && z.1.is_finite() {
        Ok(z)
    } else {
        Err("complex exponential overflow".into())
    }
}
fn c_pow(a: (f64, f64), b: (f64, f64)) -> Result<(f64, f64), String> {
    if a == (0.0, 0.0) {
        if b.1 == 0.0 && b.0 > 0.0 {
            return Ok((0.0, 0.0));
        }
        return Err("zero cannot be raised to this power".into());
    }
    // A whole real exponent is repeated multiplication, which keeps `i^2` and
    // `(3+4i)^2` exact where ln/exp would leave rounding noise.
    if b.1 == 0.0 && b.0.fract() == 0.0 && b.0.abs() <= 1024.0 {
        let mut count = b.0.abs() as u32;
        let (mut base, mut result) = (a, (1.0, 0.0));
        while count > 0 {
            if count & 1 == 1 {
                result = c_mul(result, base);
            }
            count >>= 1;
            if count > 0 {
                base = c_mul(base, base);
            }
        }
        if b.0 < 0.0 {
            result = c_div(
                (1.0, 0.0),
                result,
            )?;
        }
        if result.0.is_finite() && result.1.is_finite() {
            return Ok(result);
        }
    }
    // A negative real to a real power is |a|^b e^(iπb), exact at whole and half turns.
    if a.1 == 0.0 && a.0 < 0.0 && b.1 == 0.0 {
        let (sin, cos) = sin_cos_pi(b.0);
        let r = (-a.0).powf(b.0);
        return Ok((r * cos, r * sin));
    }
    let l = c_ln(a)?;
    c_exp(c_mul(b, l))
}
/// `(sin πy, cos πy)`, exact at multiples of a half turn.
fn sin_cos_pi(y: f64) -> (f64, f64) {
    let t = y.rem_euclid(2.0);
    let quarter = (t * 2.0).round();
    let (sin, cos) = ((t - quarter * 0.5) * std::f64::consts::PI).sin_cos();
    match quarter as i64 % 4 {
        0 => (sin, cos),
        1 => (cos, -sin),
        2 => (-sin, -cos),
        _ => (-cos, sin),
    }
}
pub(super) fn c_sqrt((a, b): (f64, f64)) -> (f64, f64) {
    let scale = a.abs().max(b.abs());
    if scale == 0.0 {
        return (0.0, b);
    }
    let x = a / scale;
    let y = b / scale;
    let large = scale.sqrt() * ((x.hypot(y) + x.abs()) * 0.5).sqrt();
    // The other component is b/(2*large). Computing it by subtraction
    // would cancel when the input is close to the real axis.
    if a >= 0.0 {
        (large, b / (2.0 * large))
    } else {
        (b.abs() / (2.0 * large), large.copysign(b))
    }
}
pub(super) fn c_sin((a, b): (f64, f64)) -> (f64, f64) {
    (a.sin() * b.cosh(), a.cos() * b.sinh())
}
pub(super) fn c_cos((a, b): (f64, f64)) -> (f64, f64) {
    (a.cos() * b.cosh(), -a.sin() * b.sinh())
}
pub(super) fn c_sinh((a, b): (f64, f64)) -> (f64, f64) {
    (a.sinh() * b.cos(), a.cosh() * b.sin())
}
pub(super) fn c_cosh((a, b): (f64, f64)) -> (f64, f64) {
    (a.cosh() * b.cos(), a.sinh() * b.sin())
}
fn element_binary(op: &TokenKind, a: Value, b: Value) -> Result<Value, String> {
    let scalars = matches!(a, Value::Number(_)) && matches!(b, Value::Number(_));
    match binary(op, a, b) {
        Err(_) if scalars => Ok(Value::Undefined),
        result => result,
    }
}

/// Desmos moves whole shapes with point arithmetic: adding a point or vector
/// translates (`P+(1,2)`), a number scales about the origin (`2P`, `P/2`), and
/// a matrix transforms points, vectors and shapes (`M*P`). `None` leaves the
/// operation to the ordinary rules.
fn shape_arithmetic(op: &TokenKind, a: &Value, b: &Value) -> Option<Result<Value, String>> {
    use crate::geometry::Vec3;
    use crate::transform::Similarity;
    let shape = |v: &Value| {
        matches!(
            v,
            Value::Line(_)
                | Value::Circle(_)
                | Value::Arc(_)
                | Value::Polygon(_)
                | Value::Sphere(_)
                | Value::Triangle(_)
        )
    };
    let offset = |v: &Value| -> Option<Result<Vec3, String>> {
        let components = match v {
            Value::Point(..) | Value::Point3(..) => point_coordinates(v),
            Value::Vector { .. } => vector_components(v),
            _ => return None,
        };
        Some(components.map(|(x, y, z, _)| Vec3 { x, y, z }))
    };
    let times = matches!(op, TokenKind::Star | TokenKind::DotProduct);
    if let (Value::Matrix(matrix), target) = (a, b)
        && times
        && (shape(target) || offset(target).is_some())
    {
        return Some(Similarity::linear(matrix).and_then(|map| map.apply(target)));
    }
    let (object, other, object_left) = match (shape(a), shape(b)) {
        (true, false) => (a, b, true),
        (false, true) => (b, a, false),
        _ => return None,
    };
    let origin = Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    let map = match (op, other) {
        (_, Value::Number(k)) if times => Similarity::dilation(origin, *k),
        (TokenKind::Slash, Value::Number(k)) if object_left => {
            if *k == 0.0 {
                return Some(Err("division by zero".into()));
            }
            Similarity::dilation(origin, 1.0 / k)
        }
        (TokenKind::Plus, other) | (TokenKind::Minus, other)
            if (object_left || *op == TokenKind::Plus) && offset(other).is_some() =>
        {
            let t = match offset(other)? {
                Ok(t) => t,
                Err(error) => return Some(Err(error)),
            };
            let sign = if *op == TokenKind::Minus { -1.0 } else { 1.0 };
            Similarity::translation(Vec3 {
                x: sign * t.x,
                y: sign * t.y,
                z: sign * t.z,
            })
        }
        _ => return None,
    };
    Some(map.apply(object))
}

pub(super) fn binary(op: &TokenKind, a: Value, b: Value) -> Result<Value, String> {
    let a = match a {
        Value::Angle(angle) => Value::Number(angle.measure()),
        value => value,
    };
    let b = match b {
        Value::Angle(angle) => Value::Number(angle.measure()),
        value => value,
    };
    if matches!(&a, Value::Undefined) || matches!(&b, Value::Undefined) {
        return Ok(Value::Undefined);
    }
    let (a, b) = match (a, b) {
        (Value::List(xs), Value::List(ys)) => {
            let count = xs.len().min(ys.len());
            if count > MAX_LIST_ITEMS {
                return Err("list is too large".into());
            }
            // Items are moved, not cloned; each pair goes through the same scalar
            // code as before.
            return Ok(Value::List(
                xs.into_iter()
                    .zip(ys)
                    .take(count)
                    .map(|(x, y)| element_binary(op, x, y))
                    .collect::<Result<_, _>>()?,
            ));
        }
        pair => pair,
    };
    if let Value::List(xs) = a {
        if xs.len() > MAX_LIST_ITEMS {
            return Err("list is too large".into());
        }
        return Ok(Value::List(
            xs.into_iter()
                .map(|x| element_binary(op, x, b.clone()))
                .collect::<Result<_, _>>()?,
        ));
    }
    if let Value::List(ys) = b {
        if ys.len() > MAX_LIST_ITEMS {
            return Err("list is too large".into());
        }
        return Ok(Value::List(
            ys.into_iter()
                .map(|y| element_binary(op, a.clone(), y))
                .collect::<Result<_, _>>()?,
        ));
    }
    // One is the identity for every value, which is what lets a restriction
    // (1 or undefined) apply to a shape or a color: `polygon(…){a>0}`.
    if *op == TokenKind::Star {
        let scalar = |v: &Value| {
            matches!(
                v,
                Value::Number(_) | Value::Bool(_) | Value::Complex(..) | Value::Point(..)
                    | Value::Point3(..) | Value::Vector { .. }
            )
        };
        match (&a, &b) {
            (Value::Number(one), other) | (other, Value::Number(one))
                if *one == 1.0 && !scalar(other) =>
            {
                return Ok(other.clone());
            }
            _ => {}
        }
    }
    if matches!(op, TokenKind::And | TokenKind::Or) {
        return Ok(Value::Bool(if *op == TokenKind::And {
            truth(&a)? && truth(&b)?
        } else {
            truth(&a)? || truth(&b)?
        }));
    }
    if let Some(result) = shape_arithmetic(op, &a, &b) {
        return result;
    }
    if matches!(&a, Value::Vector { .. }) || matches!(&b, Value::Vector { .. }) {
        if matches!(&a, Value::Vector { .. }) && matches!(&b, Value::Vector { .. }) {
            let (ax, ay, az, a3) = vector_components(&a)?;
            let (bx, by, bz, b3) = vector_components(&b)?;
            let is_3d = a3 || b3;
            return match op {
                TokenKind::Plus | TokenKind::Minus => {
                    let sign = if *op == TokenKind::Plus { 1.0 } else { -1.0 };
                    vector_from_components(ax + sign * bx, ay + sign * by, az + sign * bz, is_3d)
                }
                TokenKind::Star | TokenKind::DotProduct => {
                    finite(scaled_dot(&[ax, ay, az], &[bx, by, bz]))
                }
                TokenKind::Cross if is_3d => {
                    let (x, y, z) = scaled_cross([ax, ay, az], [bx, by, bz]);
                    point_from_coordinates(x, y, z, true)
                }
                TokenKind::Cross => Err("cross product requires 3D vectors".into()),
                _ => Err("unsupported vector operation".into()),
            };
        }
        if let (Value::Vector { .. }, Value::Number(scale))
        | (Value::Number(scale), Value::Vector { .. }) = (&a, &b)
        {
            let vector = if matches!(&a, Value::Vector { .. }) {
                &a
            } else {
                &b
            };
            let (x, y, z, is_3d) = vector_components(vector)?;
            return match op {
                TokenKind::Star | TokenKind::DotProduct => {
                    vector_from_components(x * scale, y * scale, z * scale, is_3d)
                }
                TokenKind::Slash if matches!(&a, Value::Vector { .. }) => {
                    if *scale == 0.0 {
                        Err("division by zero".into())
                    } else {
                        vector_from_components(x / scale, y / scale, z / scale, is_3d)
                    }
                }
                _ => Err("unsupported vector and scalar operation".into()),
            };
        }
        let (vector, point, vector_is_left) = match (&a, &b) {
            (Value::Vector { .. }, Value::Point(..) | Value::Point3(..)) => (&a, &b, true),
            (Value::Point(..) | Value::Point3(..), Value::Vector { .. }) => (&b, &a, false),
            _ => return Err("unsupported operation involving a vector".into()),
        };
        let (vx, vy, vz, vector_3d) = vector_components(vector)?;
        let (px, py, pz, point_3d) = point_coordinates(point)?;
        if *op == TokenKind::Plus || (*op == TokenKind::Minus && !vector_is_left) {
            let sign = if *op == TokenKind::Plus { 1.0 } else { -1.0 };
            return point_from_coordinates(
                px + sign * vx,
                py + sign * vy,
                pz + sign * vz,
                point_3d || vector_3d,
            );
        }
        return Err("unsupported point and vector operation".into());
    }
    if let (Value::Point(ax, ay), Value::Point(bx, by)) = (&a, &b) {
        return match op {
            TokenKind::Plus => Ok(Value::Point(ax + bx, ay + by)),
            TokenKind::Minus => Ok(Value::Point(ax - bx, ay - by)),
            TokenKind::Star | TokenKind::DotProduct => finite(scaled_dot(&[*ax, *ay], &[*bx, *by])),
            TokenKind::Cross => Err("cross product requires 3D points or vectors".into()),
            _ => Err("unsupported operation on points".into()),
        };
    }
    if let (Value::Point3(ax, ay, az), Value::Point3(bx, by, bz)) = (&a, &b) {
        return match op {
            TokenKind::Plus => Ok(Value::Point3(ax + bx, ay + by, az + bz)),
            TokenKind::Minus => Ok(Value::Point3(ax - bx, ay - by, az - bz)),
            TokenKind::Star | TokenKind::DotProduct => {
                finite(scaled_dot(&[*ax, *ay, *az], &[*bx, *by, *bz]))
            }
            TokenKind::Cross => {
                let (x, y, z) = scaled_cross([*ax, *ay, *az], [*bx, *by, *bz]);
                point_from_coordinates(x, y, z, true)
            }
            _ => Err("unsupported operation on points".into()),
        };
    }
    if let (Value::Point(x, y), Value::Number(s)) | (Value::Number(s), Value::Point(x, y)) =
        (&a, &b)
    {
        return match op {
            TokenKind::Star => Ok(Value::Point(x * s, y * s)),
            TokenKind::Slash if matches!(&a, Value::Point(..)) => {
                if *s == 0.0 {
                    Err("division by zero".into())
                } else {
                    Ok(Value::Point(x / s, y / s))
                }
            }
            _ => Err("unsupported point and scalar operation".into()),
        };
    }
    if let (Value::Point3(x, y, z), Value::Number(s)) | (Value::Number(s), Value::Point3(x, y, z)) =
        (&a, &b)
    {
        return match op {
            TokenKind::Star | TokenKind::DotProduct => Ok(Value::Point3(x * s, y * s, z * s)),
            TokenKind::Slash if matches!(&a, Value::Point3(..)) => {
                if *s == 0.0 {
                    Err("division by zero".into())
                } else {
                    Ok(Value::Point3(x / s, y / s, z / s))
                }
            }
            _ => Err("unsupported point and scalar operation".into()),
        };
    }
    if matches!(&a, Value::Point(..) | Value::Point3(..))
        || matches!(&b, Value::Point(..) | Value::Point3(..))
    {
        return Err("unsupported operation on points".into());
    }
    // A 1×1 matrix is also a number wherever a matrix operation does not apply,
    // as in Desmos: `O+5`, `2/O` and `O·M` (scaling) treat `O=[[k]]` as `k`, while
    // `5O`, `O/2`, `O^2` and `OO` stay matrices.
    let single =
        |m: &crate::matrix::Matrix| (m.rows() == 1 && m.cols() == 1).then(|| m.data()[0][0]);
    if let (Value::Matrix(x), Value::Matrix(y)) = (&a, &b) {
        if *op == TokenKind::Star && x.cols() != y.rows() {
            if let Some(s) = single(x) {
                return Ok(Value::Matrix(y.scale(s)?));
            }
            if let Some(s) = single(y) {
                return Ok(Value::Matrix(x.scale(s)?));
            }
        }
        return match op {
            TokenKind::Plus => Ok(Value::Matrix(x.add(y)?)),
            TokenKind::Minus => Ok(Value::Matrix(x.subtract(y)?)),
            TokenKind::Star => Ok(Value::Matrix(x.multiply(y)?)),
            _ => Err("unsupported matrix operation".into()),
        };
    }
    if let (Value::Matrix(m), Value::Number(s)) | (Value::Number(s), Value::Matrix(m)) = (&a, &b) {
        return match op {
            TokenKind::Star => Ok(Value::Matrix(m.scale(*s)?)),
            TokenKind::Slash if matches!(&a, Value::Matrix(_)) => {
                if *s == 0.0 {
                    Err("division by zero".into())
                } else {
                    Ok(Value::Matrix(m.scale(1.0 / s)?))
                }
            }
            TokenKind::Caret
                if s.fract() == 0.0
                    && *s >= i32::MIN as f64
                    && *s <= i32::MAX as f64
                    && matches!(&a, Value::Matrix(_)) =>
            {
                Ok(Value::Matrix(m.power(*s as i32)?))
            }
            _ => match single(m) {
                Some(entry) if matches!(&a, Value::Matrix(_)) => {
                    binary(op, Value::Number(entry), b.clone())
                }
                Some(entry) => binary(op, a.clone(), Value::Number(entry)),
                None => Err("unsupported matrix and scalar operation".into()),
            },
        };
    }
    match (&a, &b) {
        (Value::Matrix(m), _) if let Some(entry) = single(m) => {
            return binary(op, Value::Number(entry), b);
        }
        (_, Value::Matrix(m)) if let Some(entry) = single(m) => {
            return binary(op, a, Value::Number(entry));
        }
        (Value::Matrix(_), _) | (_, Value::Matrix(_)) => {
            return Err("unsupported matrix operation".into());
        }
        _ => {}
    }
    if matches!(&a, Value::Complex(..)) || matches!(&b, Value::Complex(..)) {
        let x = as_complex(&a)?;
        let y = as_complex(&b)?;
        return match op {
            TokenKind::Plus => complex_value(x.0 + y.0, x.1 + y.1),
            TokenKind::Minus => complex_value(x.0 - y.0, x.1 - y.1),
            TokenKind::Star => {
                let z = c_mul(x, y);
                complex_value(z.0, z.1)
            }
            TokenKind::Slash => {
                let z = c_div(x, y)?;
                complex_value(z.0, z.1)
            }
            TokenKind::Caret => {
                let z = c_pow(x, y)?;
                complex_value(z.0, z.1)
            }
            TokenKind::Eq | TokenKind::EqEq => Ok(Value::Bool(x == y)),
            TokenKind::Ne => Ok(Value::Bool(x != y)),
            TokenKind::Lt | TokenKind::Le | TokenKind::Gt | TokenKind::Ge => {
                let relation = match op {
                    TokenKind::Lt => crate::complex_numtheory::Relation::Less,
                    TokenKind::Le => crate::complex_numtheory::Relation::LessEqual,
                    TokenKind::Gt => crate::complex_numtheory::Relation::Greater,
                    _ => crate::complex_numtheory::Relation::GreaterEqual,
                };
                Ok(Value::Bool(crate::complex_numtheory::compare(
                    x, y, relation,
                )?))
            }
            TokenKind::Percent => {
                let z = crate::complex_numtheory::complex_mod(x, y)?;
                complex_value(z.0, z.1)
            }
            _ => Err("unsupported complex operator".into()),
        };
    }
    if let (Value::Bool(x), Value::Bool(y)) = (&a, &b) {
        return match op {
            TokenKind::Eq | TokenKind::EqEq => Ok(Value::Bool(x == y)),
            TokenKind::Ne => Ok(Value::Bool(x != y)),
            _ => Err("booleans only support equality comparisons".into()),
        };
    }
    let (x, y) = (num(a)?, num(b)?);
    match op {
        TokenKind::Plus => finite(x + y),
        TokenKind::Minus => finite(x - y),
        TokenKind::Star | TokenKind::DotProduct => finite(x * y),
        TokenKind::Cross => finite(x * y),
        // x/0 has no value: the one-sided limits are +∞ and −∞ (or anything at
        // all for 0/0), so it is undefined rather than IEEE's signed infinity.
        TokenKind::Slash if y == 0.0 => Ok(Value::Undefined),
        TokenKind::Slash => finite(x / y),
        TokenKind::Percent => {
            if y == 0.0 {
                Err("modulo by zero".into())
            } else {
                finite(x % y)
            }
        }
        TokenKind::Caret => real_power(x, y),
        TokenKind::Eq | TokenKind::EqEq => Ok(Value::Bool(x == y)),
        TokenKind::Ne => Ok(Value::Bool(x != y)),
        TokenKind::Lt => Ok(Value::Bool(x < y)),
        TokenKind::Le => Ok(Value::Bool(x <= y)),
        TokenKind::Gt => Ok(Value::Bool(x > y)),
        TokenKind::Ge => Ok(Value::Bool(x >= y)),
        _ => Err("unsupported operator".into()),
    }
}

/// A binary64 significand with a separate exponent, which can hold products
/// across the full combined exponent range of the two inputs.
#[derive(Clone, Copy)]
struct WideProduct {
    significand: f64,
    exponent: i32,
}

impl WideProduct {
    fn from(value: f64) -> Self {
        if value == 0.0 || !value.is_finite() {
            return Self {
                significand: value,
                exponent: 0,
            };
        }
        let (normal, offset) = if value.abs() < f64::MIN_POSITIVE {
            (value * 2.0_f64.powi(54), -54)
        } else {
            (value, 0)
        };
        let exponent_mask = 0x7ff_u64 << 52;
        let bits = normal.to_bits();
        Self {
            significand: f64::from_bits((bits & !exponent_mask) | (1023_u64 << 52)),
            exponent: ((bits & exponent_mask) >> 52) as i32 - 1023 + offset,
        }
    }

    fn product(x: f64, y: f64) -> Self {
        let (x, y) = (Self::from(x), Self::from(y));
        let mut product = Self::from(x.significand * y.significand);
        product.exponent += x.exponent + y.exponent;
        if product.significand == 0.0 {
            product.exponent = i32::MIN;
        }
        product
    }

    fn add(self, other: Self) -> Self {
        if self.significand == 0.0 {
            return other;
        }
        if other.significand == 0.0 {
            return self;
        }
        let exponent = self.exponent.max(other.exponent);
        let at_exponent = |term: Self| term.significand * 2.0_f64.powi(term.exponent - exponent);
        let mut sum = Self::from(at_exponent(self) + at_exponent(other));
        sum.exponent += exponent;
        sum
    }

    fn to_float(self) -> f64 {
        if self.significand == 0.0 || !self.significand.is_finite() {
            return self.significand;
        }
        // Two normal factors avoid a premature subnormal or infinite scale.
        let exponent = self.exponent.clamp(-1022, 1023);
        (self.significand * 2.0_f64.powi(exponent)) * 2.0_f64.powi(self.exponent - exponent)
    }
}

fn scaled_dot(a: &[f64], b: &[f64]) -> f64 {
    debug_assert_eq!(a.len(), b.len());
    debug_assert!(a.len() <= 3);
    let mut products = [WideProduct::product(0.0, 0.0); 3];
    for (term, (&x, &y)) in products.iter_mut().zip(a.iter().zip(b)) {
        *term = WideProduct::product(x, y);
    }
    // Combine terms of similar size first. If two large terms cancel, a
    // much smaller third term can still be represented in the final answer.
    products.sort_unstable_by_key(|term| std::cmp::Reverse(term.exponent));
    products[0].add(products[1]).add(products[2]).to_float()
}

fn scaled_cross(a: [f64; 3], b: [f64; 3]) -> (f64, f64, f64) {
    let determinant = |i: usize, j: usize| {
        WideProduct::product(a[i], b[j])
            .add(WideProduct::product(-a[j], b[i]))
            .to_float()
    };
    (determinant(1, 2), determinant(2, 0), determinant(0, 1))
}

/// `a^b` in the document's mode. In complex mode a negative base with a non-integer
/// exponent is a complex number, so it takes the principal value as any complex base
/// does: `(-1)^x` is `e^(iπx)`. Integer exponents stay real.
pub(super) fn power_in_mode(a: Value, b: Value, complex_mode: bool) -> Result<Value, String> {
    let complex = |x: Value, y: &Value| match (x, y) {
        (Value::Number(x), Value::Number(y)) if x < 0.0 && y.is_finite() && y.fract() != 0.0 => {
            Value::Complex(x, 0.0)
        }
        (x, _) => x,
    };
    let a = match (a, &b) {
        (a, _) if !complex_mode => a,
        (Value::List(xs), Value::List(ys)) => {
            Value::List(xs.into_iter().zip(ys).map(|(x, y)| complex(x, y)).collect())
        }
        (Value::List(xs), y) => Value::List(xs.into_iter().map(|x| complex(x, y)).collect()),
        (Value::Number(x), Value::List(ys)) if x < 0.0 => {
            Value::List(ys.iter().map(|y| complex(Value::Number(x), y)).collect())
        }
        (x, y) => complex(x, y),
    };
    binary(&TokenKind::Caret, a, b)
}

pub(super) fn real_power(base: f64, exponent: f64) -> Result<Value, String> {
    // 0^-n is 1/0^n: a division by zero.
    if base == 0.0 && exponent < 0.0 {
        return Ok(Value::Undefined);
    }
    if base >= 0.0 {
        return finite(base.powf(exponent));
    }
    if !exponent.is_finite() {
        return Err("power exponent must be finite".into());
    }

    if let Some((numerator, denominator)) = approximate_rational(exponent) {
        if denominator % 2 == 0 {
            return Err("negative base requires an exponent with odd denominator".into());
        }
        let magnitude = negative_base_magnitude(-base, exponent);
        return finite(if numerator % 2 != 0 {
            -magnitude
        } else {
            magnitude
        });
    }
    Err("negative base requires a real integer or rational exponent".into())
}

pub(super) fn real_nth_root(x: f64, degree: f64) -> Result<Value, String> {
    if degree == 0.0 {
        return Err("nthroot degree cannot be zero".into());
    }
    if x < 0.0 && degree.fract() == 0.0 && degree.rem_euclid(2.0) == 1.0 {
        finite(-(-x).powf(1.0 / degree))
    } else {
        real_power(x, 1.0 / degree)
    }
}

/// `target^exponent` for a positive `target` that stands for a negative base. A
/// rational exponent whose root is a whole number uses the recovered numerator and
/// denominator exactly: `(-8)^(2/3)` is 4, not 3.9999999999999996.
pub(super) fn negative_base_magnitude(target: f64, exponent: f64) -> f64 {
    negative_base_magnitude_with(target, exponent, negative_base_rational(exponent))
}

/// The `(numerator, denominator)` that `negative_base_magnitude` recovers from a
/// fractional exponent, computed once so a constant exponent can reuse it.
pub(super) fn negative_base_rational(exponent: f64) -> Option<(i32, i32)> {
    if exponent.fract() == 0.0 || !exponent.is_finite() {
        return None;
    }
    let (numerator, denominator) = approximate_rational(exponent)?;
    Some((i32::try_from(numerator).ok()?, i32::try_from(denominator).ok()?))
}

pub(super) fn negative_base_magnitude_with(
    target: f64,
    exponent: f64,
    rational: Option<(i32, i32)>,
) -> f64 {
    let plain = target.powf(exponent);
    let Some((power, d)) = rational else {
        return plain;
    };
    let root = if d == 3 {
        target.cbrt()
    } else {
        target.powf(1.0 / f64::from(d))
    };
    let snapped = root.round();
    if d > 1 && snapped.powi(d) == target {
        let magnitude = snapped.powi(power);
        return if exponent < 0.0 { 1.0 / magnitude } else { magnitude };
    }
    plain
}
fn approximate_rational(value: f64) -> Option<(i64, i64)> {
    const MAX_DENOMINATOR: i128 = 10_000;
    const MAX_STEPS: usize = 64;
    if value.fract() == 0.0 {
        if value.abs() > 1.0e9 {
            // Too large to keep; only the parity matters.
            return Some(((1_i64 << 40) + i64::from(value.rem_euclid(2.0) == 1.0), 1));
        }
        return Some((value.abs() as i64, 1));
    }
    let target = value.abs();
    // An absolute tolerance turns tiny nonzero powers into the integer zero.
    // Match rational candidates within floating-point rounding error instead.
    let tolerance = 8.0 * f64::EPSILON * target;
    let (mut h_prev, mut h) = (0_i128, 1_i128);
    let (mut k_prev, mut k) = (1_i128, 0_i128);
    let mut remainder = target;

    for _ in 0..MAX_STEPS {
        let coefficient = remainder.floor();
        if !coefficient.is_finite() || coefficient > i128::MAX as f64 {
            return None;
        }
        let coefficient = coefficient as i128;
        let h_next = coefficient.checked_mul(h)?.checked_add(h_prev)?;
        let k_next = coefficient.checked_mul(k)?.checked_add(k_prev)?;
        if k_next > MAX_DENOMINATOR {
            if k > 0 {
                let multiplier = (MAX_DENOMINATOR - k_prev) / k;
                if multiplier > 0 {
                    let numerator = multiplier.checked_mul(h)?.checked_add(h_prev)?;
                    let denominator = multiplier.checked_mul(k)?.checked_add(k_prev)?;
                    if (target - numerator as f64 / denominator as f64).abs() <= tolerance {
                        return Some((numerator as i64, denominator as i64));
                    }
                }
            }
            return None;
        }
        if (target - h_next as f64 / k_next as f64).abs() <= tolerance {
            return Some((h_next as i64, k_next as i64));
        }
        let fraction = remainder - coefficient as f64;
        if fraction == 0.0 {
            return None;
        }
        remainder = 1.0 / fraction;
        h_prev = h;
        h = h_next;
        k_prev = k;
        k = k_next;
    }
    None
}
