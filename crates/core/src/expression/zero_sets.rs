//! Exact structural reductions for implicit equations with zero on one side.
use super::{CompiledExpression, Context, Expr, FastProgram, TokenKind};

impl CompiledExpression {
    /// For a level set only, remove operations whose only zero is at an
    /// operand's zero. Keep this out of inequalities, where signs matter.
    pub(crate) fn zero_set_residual(&self, context: &Context) -> Option<Self> {
        let reduced = residual(&self.ast, context);
        // Keep an existing sign-changing residual's structure, including
        // literal zero parameters. Dropping those would force a different
        // GPU program when a parameter crosses zero.
        (!std::ptr::eq(reduced, strip_zero_offsets(&self.ast))).then(|| Self {
            ast: reduced.clone(),
        })
    }

    /// Split a polynomial level set `P(x, y) = 0` into the zero sets whose union
    /// it is, by removing the monomial common to every term: `x^2 y^2 - x y`
    /// becomes `x`, `y` and `x y - 1`. Roots of different factors can sit closer
    /// together than a sampling cell, where the product shows no sign change
    /// (zoomed out, `x y (x y - 1)` is positive on both sides of each axis).
    /// Only exact polynomials qualify, so every factor is defined wherever the
    /// product is and the union is exactly the original zero set.
    pub(crate) fn zero_set_factors(&self, axes: [&str; 2]) -> Option<Vec<Self>> {
        let poly = polynomial(strip_zero_offsets(&self.ast))?;
        if poly.len() < 2 {
            return None;
        }
        let power = |monomial: &Monomial, axis: &str| {
            monomial
                .iter()
                .find(|(name, _)| name == axis)
                .map_or(0, |(_, n)| *n)
        };
        let common = axes.map(|axis| poly.keys().map(|m| power(m, axis)).min().unwrap_or(0));
        if common == [0, 0] {
            return None;
        }
        let mut factors = Vec::new();
        for (axis, n) in axes.iter().zip(common) {
            if n > 0 {
                factors.push(super::compile(axis).ok()?);
            }
        }
        let mut cofactor = Poly::new();
        for (monomial, coefficient) in &poly {
            let reduced: Monomial = monomial
                .iter()
                .filter_map(|(name, n)| {
                    let removed = axes
                        .iter()
                        .position(|axis| axis == name)
                        .map_or(0, |i| common[i]);
                    (*n > removed).then(|| (name.clone(), n - removed))
                })
                .collect();
            cofactor.insert(reduced, *coefficient);
        }
        // A lone constant cofactor adds no curve of its own.
        if cofactor.keys().any(|m| !m.is_empty()) {
            factors.push(super::compile(&polynomial_source(&cofactor)).ok()?);
        }
        (factors.len() >= 2).then_some(factors)
    }

    /// A sum of nonnegative terms vanishes exactly where each term vanishes.
    /// If those terms are powers of affine forms, two independent equations
    /// prove a single isolated 2D solution even between lattice samples.
    pub(crate) fn isolated_zero_2d(&self, context: &Context) -> Option<(f64, f64)> {
        // Squares are nonnegative only over the reals: in complex mode the whole
        // residual must be provably real-valued, as the real path requires.
        if context.complex_mode && FastProgram::compile(self, &["x", "y"], &[], context).is_none() {
            return None;
        }
        let mut terms = Vec::new();
        nonnegative_terms(residual(&self.ast, context), context, &mut terms)?;
        if terms.len() < 2 {
            return None;
        }
        let mut lines = Vec::with_capacity(terms.len());
        for term in terms {
            let expression = Self {
                ast: residual(term, context).clone(),
            };
            let program = FastProgram::compile(&expression, &["x", "y"], &[], context)?;
            // Use the IR's affine analysis, which also recognizes bound
            // constants and checks that the slope is independent of x.
            let (a, b, c) = if let Some(y) = program.solve_affine_input(1) {
                let (slope, intercept) = y.affine_coefficients(0)?;
                (-slope, 1.0, -intercept)
            } else {
                let (slope, intercept) = program.affine_coefficients(0)?;
                (slope, 0.0, intercept)
            };
            let norm = a.hypot(b);
            if norm == 0.0 {
                if c != 0.0 {
                    return None;
                }
                continue;
            }
            lines.push((a / norm, b / norm, c / norm));
        }
        let &(a, b, c) = lines.first()?;
        let (d, e, f) = lines.iter().copied().skip(1).max_by(|l, r| {
            (a * l.1 - b * l.0)
                .abs()
                .total_cmp(&(a * r.1 - b * r.0).abs())
        })?;
        let det = a * e - b * d;
        if det.abs() <= 16.0 * f64::EPSILON {
            return None;
        }
        let x = (b * f - c * e) / det;
        let y = (c * d - a * f) / det;
        let consistent = lines.iter().all(|&(a, b, c)| {
            let (ax, by) = (a * x, b * y);
            let scale = ax.abs().max(by.abs()).max(c.abs());
            (ax + by + c).abs() <= 16.0 * f64::EPSILON * scale
        });
        (x.is_finite() && y.is_finite() && consistent).then_some((x, y))
    }
}

fn literal_zero(expr: &Expr) -> bool {
    matches!(expr, Expr::Num(n) if *n == 0.0)
}

fn exponent(expr: &Expr) -> Option<f64> {
    match expr {
        Expr::Num(n) if n.is_finite() && *n > 0.0 && n.fract() == 0.0 => Some(*n),
        _ => None,
    }
}

fn strip_zero_offsets(mut expr: &Expr) -> &Expr {
    loop {
        expr = match expr {
            Expr::Unary(TokenKind::Plus | TokenKind::Minus, value) => value,
            Expr::Binary(TokenKind::Minus, l, r) if literal_zero(l) => r,
            Expr::Binary(TokenKind::Minus | TokenKind::Plus, l, r) if literal_zero(r) => l,
            Expr::Binary(TokenKind::Plus, l, r) if literal_zero(l) => r,
            _ => return expr,
        };
    }
}

fn residual<'a>(mut expr: &'a Expr, context: &Context) -> &'a Expr {
    loop {
        expr = strip_zero_offsets(expr);
        expr = match expr {
            Expr::Binary(TokenKind::Caret, base, power) if exponent(power).is_some() => base,
            Expr::Call(name, args)
                if name == "abs" && args.len() == 1 && !context.functions.contains_key(name) =>
            {
                &args[0]
            }
            _ => return expr,
        }
    }
}

fn nonnegative_terms<'a>(expr: &'a Expr, context: &Context, out: &mut Vec<&'a Expr>) -> Option<()> {
    match expr {
        Expr::Binary(TokenKind::Plus, l, r) => {
            nonnegative_terms(l, context, out)?;
            nonnegative_terms(r, context, out)?;
        }
        Expr::Binary(TokenKind::Star, l, r) if matches!(&**l, Expr::Num(n) if *n > 0.0) => {
            nonnegative_terms(r, context, out)?
        }
        Expr::Binary(TokenKind::Star, l, r) if matches!(&**r, Expr::Num(n) if *n > 0.0) => {
            nonnegative_terms(l, context, out)?
        }
        Expr::Binary(TokenKind::Caret, base, power)
            if exponent(power).is_some_and(|n| n % 2.0 == 0.0) =>
        {
            out.push(base)
        }
        Expr::Call(name, args)
            if name == "abs" && args.len() == 1 && !context.functions.contains_key(name) =>
        {
            out.push(&args[0])
        }
        Expr::Num(n) if *n == 0.0 => {}
        _ => return None,
    }
    Some(())
}

type Monomial = Vec<(String, u32)>;
type Poly = std::collections::BTreeMap<Monomial, f64>;
const MAX_POLYNOMIAL_TERMS: usize = 64;
const MAX_POLYNOMIAL_DEGREE: u32 = 16;

fn degree(monomial: &Monomial) -> u32 {
    monomial.iter().map(|(_, n)| n).sum()
}

fn add_term(poly: &mut Poly, monomial: Monomial, coefficient: f64) {
    let entry = poly.entry(monomial.clone()).or_insert(0.0);
    *entry += coefficient;
    if *entry == 0.0 {
        poly.remove(&monomial);
    }
}

fn multiply(a: &Poly, b: &Poly) -> Option<Poly> {
    let mut out = Poly::new();
    for (ma, ca) in a {
        for (mb, cb) in b {
            let mut merged = ma.clone();
            for (name, n) in mb {
                match merged.iter_mut().find(|(other, _)| other == name) {
                    Some((_, m)) => *m += n,
                    None => merged.push((name.clone(), *n)),
                }
            }
            merged.sort();
            if degree(&merged) > MAX_POLYNOMIAL_DEGREE {
                return None;
            }
            add_term(&mut out, merged, ca * cb);
            if out.len() > MAX_POLYNOMIAL_TERMS {
                return None;
            }
        }
    }
    Some(out)
}

/// Expand `expr` when it is built only from numbers, names, `+ - *`, division
/// by a nonzero number and small whole powers.
fn polynomial(expr: &Expr) -> Option<Poly> {
    let constant = |c: f64| {
        let mut poly = Poly::new();
        if c != 0.0 {
            poly.insert(Vec::new(), c);
        }
        poly
    };
    match expr {
        Expr::Num(n) if n.is_finite() => Some(constant(*n)),
        Expr::Var(name) => Some(Poly::from([(vec![(name.clone(), 1)], 1.0)])),
        Expr::Unary(TokenKind::Plus, value) => polynomial(value),
        Expr::Unary(TokenKind::Minus, value) => {
            let mut poly = polynomial(value)?;
            poly.values_mut().for_each(|c| *c = -*c);
            Some(poly)
        }
        Expr::Binary(kind @ (TokenKind::Plus | TokenKind::Minus), l, r) => {
            let mut poly = polynomial(l)?;
            let sign = if matches!(kind, TokenKind::Minus) { -1.0 } else { 1.0 };
            for (monomial, c) in polynomial(r)? {
                add_term(&mut poly, monomial, sign * c);
            }
            (poly.len() <= MAX_POLYNOMIAL_TERMS).then_some(poly)
        }
        Expr::Binary(TokenKind::Star, l, r) => multiply(&polynomial(l)?, &polynomial(r)?),
        Expr::Binary(TokenKind::Slash, l, r) => {
            let Expr::Num(d) = strip_zero_offsets(r) else {
                return None;
            };
            if *d == 0.0 || !d.is_finite() {
                return None;
            }
            let mut poly = polynomial(l)?;
            poly.values_mut().for_each(|c| *c /= d);
            Some(poly)
        }
        Expr::Binary(TokenKind::Caret, base, power) => {
            let n = exponent(power).filter(|n| *n <= f64::from(MAX_POLYNOMIAL_DEGREE))? as u32;
            let base = polynomial(base)?;
            let mut out = constant(1.0);
            for _ in 0..n {
                out = multiply(&out, &base)?;
            }
            Some(out)
        }
        _ => None,
    }
}

fn polynomial_source(poly: &Poly) -> String {
    let terms: Vec<String> = poly
        .iter()
        .map(|(monomial, c)| {
            let mut term = format!("({c:?})");
            for (name, n) in monomial {
                term.push_str(&format!("*({name})^{n}"));
            }
            term
        })
        .collect();
    terms.join("+")
}
