//! Shared name normalization, broadcasting, and complex promotion precede domain dispatch.
mod appearance;
mod catalog;
mod collections;
pub(in crate::expression) use collections::sum_divided_by;
mod geometry;
mod inference;
mod matrix;
mod plots;
mod probability;
mod scalar;
use catalog::is_elementwise_builtin;
pub(super) use scalar::{factorial, real_coth, real_csch, real_sech, round_decimal};

use super::{
    AngleMode, MAX_LIST_ITEMS, TokenKind, Value, as_complex, as_list, binary, c_cos, c_cosh, c_div, c_mul,
    c_exp, c_ln, c_sin, c_sinh, c_sqrt, complex_value, distribution_method, finite,
    is_builtin_function, magnitude, multivariate_cholesky, nested_matrix, num, numeric_values,
    point_coordinates, point_from_coordinates, positive_count, project, real_nth_root, real_power,
    to_geometry_vec2, to_geometry_vec3, vector_components,
};

/// Whether `name` is a function that can draw random numbers, the only kind that reads
/// the generator a call is given; no other needs its seed worked out.
pub(super) fn draws_random_numbers(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "normaldist"
            | "uniformdist"
            | "tdist"
            | "chisqdist"
            | "binomialdist"
            | "poissondist"
            | "geodist"
            | "discretedist"
            | "pdf"
            | "cdf"
            | "inversecdf"
            | "random"
            | "shuffle"
    )
}

pub(super) use collections::reduce_borrowed_list;

pub(super) fn builtin(
    name: &str,
    a: Vec<Value>,
    angle_mode: AngleMode,
    complex_mode: bool,
    rng: &mut crate::statistics::SeededRng,
) -> Result<Value, String> {
    let canonical_name = name.to_ascii_lowercase();
    let name = match canonical_name.as_str() {
        "arcsinh" | "arsinh" => "asinh",
        "arccosh" | "arcosh" => "acosh",
        "arctanh" | "artanh" => "atanh",
        "arccsch" | "arcsch" => "acsch",
        "arcsech" | "arsech" => "asech",
        "arccoth" | "arcoth" => "acoth",
        // Desmos spellings.
        "signum" => "sign",
        "inv" => "inverse",
        other => other,
    };
    if name == "intersection" {
        return match builtin("intersections", a, angle_mode, complex_mode, rng)? {
            Value::List(mut points) if points.len() == 1 => Ok(points.remove(0)),
            other => Ok(other),
        };
    }
    let mut a = a;
    // A 1×1 matrix is a number to every function that does not take a matrix, as in
    // Desmos: `sin(O)`, `max(O,2)` and `sqrt(O)` see the entry of `O=[[k]]`.
    let takes_matrix = matches!(
        name,
        "matrix"
            | "det"
            | "trace"
            | "rank"
            | "rref"
            | "ref"
            | "rows"
            | "columns"
            | "transpose"
            | "inverse"
            | "adj"
            | "adjugate"
            | "eigenvalues"
            | "eigenvectors"
            | "eigenvectors_general"
            | "diag"
            | "identity"
            | "normaldist"
    );
    if !takes_matrix {
        for arg in &mut a {
            if let Value::Matrix(m) = arg
                && m.rows() == 1
                && m.cols() == 1
            {
                *arg = Value::Number(m.data()[0][0]);
            }
        }
    }
    // A list of lists reduces column by column, as several lists do (below):
    // `total([[1,2],[3,4]])` is `[4,6]`, the same as `total([1,2],[3,4])`. Lists of
    // matrices and deeper nesting reduce the same way, one level at a time; the result is
    // as long as the shortest inner list.
    if matches!(
        name,
        "mean" | "median" | "stdev" | "stddev" | "stdevp" | "var" | "variance" | "varp" | "mad"
            | "total" | "sum" | "prod" | "product" | "min" | "max"
    ) && a.len() == 1
        && matches!(&a[0], Value::List(items) if !items.is_empty() && items.iter().all(|v| matches!(v, Value::List(_))))
    {
        let Some(Value::List(rows)) = a.pop() else { unreachable!() };
        let rows: Vec<Vec<Value>> = rows.into_iter().map(|v| match v { Value::List(items) => items, _ => unreachable!() }).collect();
        let len = rows.iter().map(Vec::len).min().unwrap_or(0);
        let mut out = Vec::with_capacity(len);
        for i in 0..len {
            let column = Value::List(rows.iter().map(|row| row[i].clone()).collect());
            out.push(builtin(name, vec![column], angle_mode, complex_mode, rng)?);
        }
        return Ok(Value::List(out));
    }
    // Shapes made from a list of points take a list of such lists and make one each.
    if matches!(name, "polygon")
        && a.len() == 1
        && matches!(&a[0], Value::List(items) if !items.is_empty() && items.iter().all(|v| matches!(v, Value::List(_))))
    {
        let Some(Value::List(lists)) = a.pop() else { unreachable!() };
        return lists
            .into_iter()
            .map(|list| builtin(name, vec![list], angle_mode, complex_mode, rng))
            .collect::<Result<Vec<_>, _>>()
            .map(Value::List);
    }
    // Given several arguments, a reducer pairs them up index by index when any is a list,
    // as in Desmos: `mean([1,2],[3,10])` is `[2,6]` and `max([1,7],5)` is `[5,7]`. Scalars
    // repeat and the result is as long as the shortest list.
    if matches!(
        name,
        "mean"
            | "median"
            | "stdev"
            | "stddev"
            | "stdevp"
            | "var"
            | "variance"
            | "varp"
            | "mad"
            | "total"
            | "min"
            | "max"
    ) && a.len() > 1
        && a.iter().any(|v| matches!(v, Value::List(_)))
    {
        let len = a
            .iter()
            .filter_map(|v| match v {
                Value::List(items) => Some(items.len()),
                _ => None,
            })
            .min()
            .unwrap_or(0);
        let mut out = Vec::with_capacity(len);
        for i in 0..len {
            let args = a
                .iter()
                .map(|v| match v {
                    Value::List(items) => items[i].clone(),
                    scalar => scalar.clone(),
                })
                .collect();
            out.push(builtin(name, args, angle_mode, complex_mode, rng)?);
        }
        return Ok(Value::List(out));
    }
    if matches!(
        name,
        "mean"
            | "median"
            | "stdev"
            | "stddev"
            | "stdevp"
            | "var"
            | "variance"
            | "varp"
            | "mad"
            | "total"
            | "count"
    ) && a.len() > 1
        && a.iter().all(|v| !matches!(v, Value::List(_)))
    {
        a = vec![Value::List(a)];
    }
    if matches!(
        name,
        "det"
            | "trace"
            | "rank"
            | "rref"
            | "ref"
            | "rows"
            | "columns"
            | "transpose"
            | "inverse"
            | "adj"
            | "adjugate"
            | "eigenvalues"
            | "eigenvectors"
            | "eigenvectors_general"
            | "diag"
    ) && let Some(matrix) = a.first().and_then(nested_matrix)
    {
        a[0] = Value::Matrix(matrix);
    }
    if name == "identity" {
        if a.len() != 1 {
            return Err("identity expects 1 argument(s)".into());
        }
        return Ok(Value::Matrix(crate::matrix::Matrix::identity(
            positive_count(&a[0], 256)?,
        )?));
    }
    if name == "join" {
        let mut joined = Vec::new();
        for value in a {
            match value {
                Value::List(values) => joined.extend(values),
                scalar => joined.push(scalar),
            }
            if joined.len() > MAX_LIST_ITEMS {
                return Err("list is too large".into());
            }
        }
        return Ok(Value::List(joined));
    }
    if a.iter().any(|v| matches!(v, Value::Undefined)) {
        return Ok(Value::Undefined);
    }
    if !is_builtin_function(name) {
        return Err(format!("unknown function '{name}'"));
    }
    if is_elementwise_builtin(name) {
        if let Some((rows, cols)) = a.iter().find_map(|arg| match arg {
            Value::Matrix(m) => Some((m.rows(), m.cols())),
            _ => None,
        }) {
            if a.iter()
                .any(|arg| matches!(arg, Value::Matrix(m) if (m.rows(), m.cols()) != (rows, cols)))
            {
                return Err("elementwise matrix arguments must have matching dimensions".into());
            }
            let mut output = Vec::with_capacity(rows);
            for i in 0..rows {
                let mut row = Vec::with_capacity(cols);
                for j in 0..cols {
                    let args = a
                        .iter()
                        .map(|arg| match arg {
                            Value::Matrix(m) => Value::Number(m.data()[i][j]),
                            scalar => scalar.clone(),
                        })
                        .collect();
                    row.push(num(builtin(name, args, angle_mode, complex_mode, rng)?)?);
                }
                output.push(row);
            }
            return Ok(Value::Matrix(crate::matrix::Matrix::new(output)?));
        }
        let list_len = a
            .iter()
            .filter_map(|arg| match arg {
                Value::List(values) => Some(values.len()),
                _ => None,
            })
            .min();
        if let Some(list_len) = list_len {
            if a.iter()
                .any(|arg| matches!(arg, Value::List(values) if values.len() > MAX_LIST_ITEMS))
            {
                return Err("list is too large".into());
            }
            let mut output = Vec::with_capacity(list_len);
            for index in 0..list_len {
                let args: Vec<Value> = a
                    .iter()
                    .map(|arg| match arg {
                        Value::List(values) => values[index].clone(),
                        scalar => scalar.clone(),
                    })
                    .collect();
                let scalars = args
                    .iter()
                    .all(|arg: &Value| matches!(arg, Value::Number(_)));
                match builtin(name, args, angle_mode, complex_mode, rng) {
                    Ok(value) => output.push(value),
                    Err(_) if scalars => output.push(Value::Undefined),
                    Err(error) => return Err(error),
                }
            }
            return Ok(Value::List(output));
        }
    }

    if complex_mode {
        match name {
            "pow" if a.len() == 2 => {
                return super::power_in_mode(a[0].clone(), a[1].clone(), true);
            }
            "floor" | "ceil" if a.len() == 1 => {
                if let Value::Complex(re, im) = a[0] {
                    let z = if name == "floor" {
                        crate::complex::complex_floor((re, im))?
                    } else {
                        crate::complex::complex_ceil((re, im))?
                    };
                    return complex_value(z.0, z.1);
                }
            }
            "round"
                if matches!(a.first(), Some(Value::Complex(..))) && (1..=2).contains(&a.len()) =>
            {
                let Value::Complex(re, im) = a[0] else {
                    unreachable!()
                };
                let places = if a.len() == 2 {
                    let places = num(a[1].clone())?;
                    if places.fract() != 0.0 || places.abs() > 308.0 {
                        return Err("round places must be an integer between -308 and 308".into());
                    }
                    places as i32
                } else {
                    0
                };
                let z = crate::complex::complex_round((re, im), places)?;
                return complex_value(z.0, z.1);
            }
            "mod" if a.len() == 2 && a.iter().any(|v| matches!(v, Value::Complex(..))) => {
                let z =
                    crate::complex::complex_mod(as_complex(&a[0])?, as_complex(&a[1])?)?;
                return complex_value(z.0, z.1);
            }
            "gcd" | "lcm" if a.len() == 2 && a.iter().any(|v| matches!(v, Value::Complex(..))) => {
                let x = as_complex(&a[0])?;
                let y = as_complex(&a[1])?;
                let z = if name == "gcd" {
                    crate::complex::gaussian_gcd(x, y)?
                } else {
                    crate::complex::gaussian_lcm(x, y)?
                };
                return complex_value(z.0, z.1);
            }
            "sort" if a.len() == 1 => match &a[0] {
                Value::List(values) if values.iter().any(|v| matches!(v, Value::Complex(..))) => {
                    let mut complex = values
                        .iter()
                        .map(as_complex)
                        .collect::<Result<Vec<_>, _>>()?;
                    crate::complex::sort_lex(&mut complex)?;
                    return Ok(Value::List(
                        complex
                            .into_iter()
                            .map(|(re, im)| Value::Complex(re, im))
                            .collect(),
                    ));
                }
                _ => {}
            },
            _ => {}
        }
    }

    if a.len() == 1 {
        if let Value::Complex(re, im) = &a[0] {
            let (re, im) = (*re, *im);
            let z = (re, im);
            return match name {
                "real" => finite(re),
                "imag" => finite(im),
                "conj" => complex_value(re, -im),
                "abs" => finite(re.hypot(im)),
                "arg" => {
                    let mut t = im.atan2(re);
                    if t <= -std::f64::consts::PI {
                        t = std::f64::consts::PI
                    }
                    finite(if angle_mode == AngleMode::Degrees {
                        t.to_degrees()
                    } else {
                        t
                    })
                }
                "sqrt" => {
                    let r = c_sqrt(z);
                    complex_value(r.0, r.1)
                }
                "exp" => {
                    let r = c_exp(z)?;
                    complex_value(r.0, r.1)
                }
                "ln" => {
                    let r = c_ln(z)?;
                    complex_value(r.0, r.1)
                }
                "log" | "log10" => {
                    let r = c_ln(z)?;
                    complex_value(r.0 / 10.0f64.ln(), r.1 / 10.0f64.ln())
                }
                "sin" => {
                    let r = c_sin(z);
                    complex_value(r.0, r.1)
                }
                "cos" => {
                    let r = c_cos(z);
                    complex_value(r.0, r.1)
                }
                "tan" => {
                    let r = c_div(c_sin(z), c_cos(z))?;
                    complex_value(r.0, r.1)
                }
                "sinh" => {
                    let r = c_sinh(z);
                    complex_value(r.0, r.1)
                }
                "cosh" => {
                    let r = c_cosh(z);
                    complex_value(r.0, r.1)
                }
                "tanh" => {
                    let r = c_div(c_sinh(z), c_cosh(z))?;
                    complex_value(r.0, r.1)
                }
                "asin" | "arcsin" => {
                    let iz = (-im, re);
                    let one_minus = (1.0 - z.0 * z.0 + z.1 * z.1, -2.0 * z.0 * z.1);
                    let sq = c_sqrt(one_minus);
                    let q = (iz.0 + sq.0, iz.1 + sq.1);
                    let l = c_ln(q)?;
                    let (a, b) = degrees_if(angle_mode, l.1, -l.0);
                    complex_value(a, b)
                }
                "acos" | "arccos" => {
                    let v = builtin(
                        "asin",
                        vec![Value::Complex(re, im)],
                        angle_mode,
                        true,
                        rng,
                    )?;
                    let (a, b) = as_complex(&v)?;
                    let quarter = if angle_mode == AngleMode::Degrees { 90.0 } else { std::f64::consts::FRAC_PI_2 };
                    complex_value(quarter - a, -b)
                }
                "atanh" => {
                    let p = c_ln((1.0 + re, im))?;
                    let q = c_ln((1.0 - re, -im))?;
                    complex_value((p.0 - q.0) / 2.0, (p.1 - q.1) / 2.0)
                }
                "acosh" => {
                    if im == 0.0 && re.abs() <= 1.0 {
                        return complex_value(0.0, re.acos());
                    }
                    let s1 = c_sqrt((re + 1.0, im));
                    let s2 = c_sqrt((re - 1.0, im));
                    let p = c_mul(s1, s2);
                    let l = c_ln((re + p.0, im + p.1))?;
                    complex_value(l.0, l.1)
                }
                "atan" | "arctan" => {
                    let iz = (-im, re);
                    let p = c_ln((1.0 - iz.0, -iz.1))?;
                    let q = c_ln((1.0 + iz.0, iz.1))?;
                    complex_value((q.1 - p.1) / 2.0, (p.0 - q.0) / 2.0)
                }
                "csc" => {
                    let r = c_div((1., 0.), c_sin(z))?;
                    complex_value(r.0, r.1)
                }
                "sec" => {
                    let r = c_div((1., 0.), c_cos(z))?;
                    complex_value(r.0, r.1)
                }
                "cot" => {
                    let r = c_div(c_cos(z), c_sin(z))?;
                    complex_value(r.0, r.1)
                }
                "csch" => {
                    let r = c_div((1., 0.), c_sinh(z))?;
                    complex_value(r.0, r.1)
                }
                "sech" => {
                    let r = c_div((1., 0.), c_cosh(z))?;
                    complex_value(r.0, r.1)
                }
                "coth" => {
                    let r = c_div(c_cosh(z), c_sinh(z))?;
                    complex_value(r.0, r.1)
                }
                _ => Err(format!("function '{name}' does not accept complex values")),
            };
        }
        // Inverse functions of a real argument outside their real domain
        // continue into the complex plane, like sqrt and ln.
        if let (true, Some(Value::Number(x))) = (complex_mode, a.first()) {
            let outside = match name {
                "asin" | "arcsin" | "acos" | "arccos" | "atanh" => x.abs() > 1.0,
                "acosh" => *x < 1.0,
                _ => false,
            };
            if outside {
                return builtin(
                    name,
                    vec![Value::Complex(*x, 0.0)],
                    angle_mode,
                    true,
                    rng,
                );
            }
        }
        if let (true, Some(Value::Number(x))) = (
            complex_mode && matches!(name, "sqrt" | "ln" | "log" | "log10"),
            a.first(),
        ) {
            let x = *x;
            if x < 0.0 {
                let z = match name {
                    "sqrt" => (0.0, (-x).sqrt()),
                    _ => ((x.abs()).ln(), std::f64::consts::PI),
                };
                let z = if name == "sqrt" {
                    z
                } else if name == "log" || name == "log10" {
                    (z.0 / 10.0f64.ln(), z.1 / 10.0f64.ln())
                } else {
                    z
                };
                return complex_value(z.0, z.1);
            }
        }
    }
    match name {
        "matrix"
        | "det"
        | "trace"
        | "rank"
        | "rref"
        | "ref"
        | "rows"
        | "columns"
        | "transpose"
        | "inverse"
        | "adjugate"
        | "adj"
        | "eigenvalues"
        | "eigenvectors"
        | "eigenvectors_general"
        | "diag" => matrix::call(name, a),
        "point3" | "vector" | "line" | "ray" | "segment" | "arc" | "angle" | "directedangle"
        | "anglebisector" | "parallel" | "perpendicular" | "intersections" | "glider"
        | "circle" | "sphere" | "triangle" | "polygon" | "cross" | "dot" | "midpoint"
        | "distance" | "center" | "rotate" | "translate" | "dilate" | "reflect" | "segments"
        | "angles" | "directedangles" | "coterminal" | "supplement" | "radius" | "area"
        | "perimeter" | "vertices" => geometry::call(name, a, angle_mode),
        "rgb" | "rgb255" | "hsv" | "okhsv" | "oklab" | "oklch" | "tone" => {
            appearance::call(name, a)
        }
        "histogram" | "dotplot" | "boxplot" | "barplot" | "qqplot" | "residplot" | "confband"
        | "predband" => plots::call(name, a),
        "normaldist" | "uniformdist" | "tdist" | "chisqdist" | "binomialdist" | "poissondist"
        | "geodist" | "discretedist" | "pdf" | "cdf" | "inversecdf" | "random" | "shuffle" => {
            probability::call(name, a, rng)
        }
        "ztest" | "ttest" | "zproptest" | "chisqgof" | "chisqtest" => inference::call(name, a),
        "sort" | "length" | "mean" | "total" | "sum" | "prod" | "product" | "median"
        | "variance" | "stddev" | "unique" | "first" | "last" | "count" | "stdev" | "var"
        | "stdevp" | "varp" | "stats" | "quartile" | "quantile" | "cov" | "covp" | "corr"
        | "spearman" | "mad" | "join" | "repeat" | "reverse" | "cumsum" | "diff" | "zip"
        | "range" | "flatten" => collections::call(name, a),
        "sin" | "cos" | "tan" | "csc" | "sec" | "cot" | "asin" | "acos" | "atan" | "arcsin"
        | "arccos" | "arctan" | "acsc" | "asec" | "acot" | "arccsc" | "arcsec" | "arccot"
        | "csch" | "sech" | "coth" | "acsch" | "asech" | "acoth" | "sinh" | "cosh" | "tanh"
        | "asinh" | "erf" | "erfc" | "arg" | "real" | "conj" | "imag" | "acosh" | "atanh"
        | "sqrt" | "cbrt" | "sign" | "abs" | "floor" | "ceil" | "round" | "trunc" | "exp"
        | "ln" | "log" | "log10" | "logbase" | "log2" | "min" | "max" | "atan2" | "gamma"
        | "factorial" | "pow" | "mod" | "gcd" | "lcm" | "nthroot" | "npr" | "ncr" => {
            scalar::call(name, a, angle_mode)
        }
        _ => Err(format!("unknown function '{name}'")),
    }
}

/// Inverse trig on the complex plane is computed in radians; scale to degrees on request.
fn degrees_if(mode: AngleMode, re: f64, im: f64) -> (f64, f64) {
    if mode == AngleMode::Degrees {
        (re.to_degrees(), im.to_degrees())
    } else {
        (re, im)
    }
}
