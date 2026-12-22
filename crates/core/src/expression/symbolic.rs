use super::{AngleMode, Context, Expr, TokenKind, compile};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

const MAX_NODES: usize = 20_000;
const MAX_EXPAND_POWER: i128 = 12;

#[derive(Clone, Copy, Debug)]
pub enum Num {
    Rat(i128, i128),
    Float(f64),
}

impl PartialEq for Num {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Num::Rat(a, b), Num::Rat(c, d)) => a == c && b == d,
            _ => self.value() == other.value(),
        }
    }
}

fn gcd(a: i128, b: i128) -> i128 {
    let (mut a, mut b) = (a.abs(), b.abs());
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

impl Num {
    fn rat(n: i128, d: i128) -> Num {
        if d == 0 {
            return Num::Float(f64::NAN);
        }
        let g = gcd(n, d).max(1);
        let s = if d < 0 { -1 } else { 1 };
        Num::Rat(s * n / g, s * d / g)
    }

    fn int(n: i128) -> Num {
        Num::Rat(n, 1)
    }

    fn from_f64(x: f64) -> Num {
        if x.fract() == 0.0 && x.abs() < 1e18 {
            return Num::int(x as i128);
        }
        let text = format!("{x}");
        if let Some((whole, frac)) = text.split_once('.')
            && frac.len() <= 12
            && !text.contains('e')
            && let (Ok(w), Ok(f)) = (
                whole.trim_start_matches('-').parse::<i128>(),
                frac.parse::<i128>(),
            )
        {
            let d = 10i128.pow(frac.len() as u32);
            let n = w * d + f;
            return Num::rat(if x < 0.0 { -n } else { n }, d);
        }
        Num::Float(x)
    }

    fn value(self) -> f64 {
        match self {
            Num::Rat(n, d) => n as f64 / d as f64,
            Num::Float(x) => x,
        }
    }

    fn is_zero(self) -> bool {
        self.value() == 0.0
    }

    fn is_one(self) -> bool {
        matches!(self, Num::Rat(1, 1)) || matches!(self, Num::Float(x) if x == 1.0)
    }

    fn integer(self) -> Option<i128> {
        match self {
            Num::Rat(n, 1) => Some(n),
            _ => None,
        }
    }

    fn add(self, o: Num) -> Num {
        if let (Num::Rat(a, b), Num::Rat(c, d)) = (self, o)
            && let (Some(x), Some(y), Some(z)) =
                (a.checked_mul(d), c.checked_mul(b), b.checked_mul(d))
            && let Some(sum) = x.checked_add(y)
        {
            return Num::rat(sum, z);
        }
        Num::Float(self.value() + o.value())
    }

    fn mul(self, o: Num) -> Num {
        if let (Num::Rat(a, b), Num::Rat(c, d)) = (self, o) {
            let (g1, g2) = (gcd(a, d).max(1), gcd(c, b).max(1));
            if let (Some(n), Some(m)) = ((a / g1).checked_mul(c / g2), (b / g2).checked_mul(d / g1))
            {
                return Num::rat(n, m);
            }
        }
        Num::Float(self.value() * o.value())
    }

    fn neg(self) -> Num {
        match self {
            Num::Rat(n, d) => Num::Rat(-n, d),
            Num::Float(x) => Num::Float(-x),
        }
    }

    fn recip(self) -> Num {
        match self {
            Num::Rat(n, d) => Num::rat(d, n),
            Num::Float(x) => Num::Float(1.0 / x),
        }
    }

    fn powi(self, e: i128) -> Num {
        if e < 0 {
            return self.powi(-e).recip();
        }
        if let Num::Rat(n, d) = self
            && e <= 128
            && let (Some(a), Some(b)) = (n.checked_pow(e as u32), d.checked_pow(e as u32))
        {
            return Num::Rat(a, b);
        }
        Num::Float(self.value().powf(e as f64))
    }

    fn exact_root(self, n: i128) -> Option<Num> {
        let Num::Rat(p, q) = self else { return None };
        if p < 0 && n % 2 == 0 {
            return None;
        }
        let root = |v: i128| -> Option<i128> {
            let r = (v.abs() as f64).powf(1.0 / n as f64).round() as i128;
            (r.checked_pow(n as u32)? == v.abs()).then_some(if v < 0 { -r } else { r })
        };
        Some(Num::Rat(root(p)?, root(q)?))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Sym {
    Num(Num),
    Var(String),
    Add(Vec<Sym>),
    Mul(Vec<Sym>),
    Pow(Box<Sym>, Box<Sym>),
    Fn(String, Vec<Sym>),
}

use Sym::*;

fn num(n: i128) -> Sym {
    Num(Num::int(n))
}
fn rat(n: i128, d: i128) -> Sym {
    Num(Num::rat(n, d))
}
fn e() -> Sym {
    Var("e".into())
}
fn pow(b: Sym, x: Sym) -> Sym {
    Pow(Box::new(b), Box::new(x))
}
fn func(name: &str, x: Sym) -> Sym {
    Fn(name.into(), vec![x])
}
fn mul(items: Vec<Sym>) -> Sym {
    simplify(Mul(items))
}
fn add(items: Vec<Sym>) -> Sym {
    simplify(Add(items))
}
fn neg(x: Sym) -> Sym {
    mul(vec![num(-1), x])
}
fn div(a: Sym, b: Sym) -> Sym {
    mul(vec![a, pow(b, num(-1))])
}

impl Sym {
    fn as_num(&self) -> Option<Num> {
        match self {
            Num(n) => Some(*n),
            _ => None,
        }
    }

    pub fn contains(&self, variable: &str) -> bool {
        match self {
            Num(_) => false,
            Var(v) => v == variable,
            Add(xs) | Mul(xs) | Fn(_, xs) => xs.iter().any(|x| x.contains(variable)),
            Pow(b, x) => b.contains(variable) || x.contains(variable),
        }
    }

    fn size(&self) -> usize {
        1 + match self {
            Add(xs) | Mul(xs) | Fn(_, xs) => xs.iter().map(Sym::size).sum(),
            Pow(b, x) => b.size() + x.size(),
            _ => 0,
        }
    }

    pub fn substitute(&self, variable: &str, with: &Sym) -> Sym {
        let s = |x: &Sym| x.substitute(variable, with);
        simplify(match self {
            Var(v) if v == variable => with.clone(),
            Num(_) | Var(_) => self.clone(),
            Add(xs) => Add(xs.iter().map(s).collect()),
            Mul(xs) => Mul(xs.iter().map(s).collect()),
            Fn(f, xs) => Fn(f.clone(), xs.iter().map(s).collect()),
            Pow(b, x) => pow(s(b), s(x)),
        })
    }

    pub fn eval(&self, bindings: &[(&str, f64)]) -> Option<f64> {
        self.eval_mode(bindings, AngleMode::Radians)
    }

    fn eval_mode(&self, bindings: &[(&str, f64)], mode: AngleMode) -> Option<f64> {
        let v = match self {
            Num(n) => n.value(),
            Var(name) => match name.as_str() {
                "e" => std::f64::consts::E,
                "pi" => std::f64::consts::PI,
                _ => bindings.iter().find(|(n, _)| n == name)?.1,
            },
            Add(xs) => xs.iter().map(|x| x.eval_mode(bindings, mode)).sum::<Option<f64>>()?,
            Mul(xs) => xs
                .iter()
                .map(|x| x.eval_mode(bindings, mode))
                .product::<Option<f64>>()?,
            Pow(b, x) => {
                let (b, x) = (b.eval_mode(bindings, mode)?, x.eval_mode(bindings, mode)?);
                super::arithmetic::real_power(b, x).ok()?.as_number().ok()?
            }
            Fn(f, xs) => {
                let a: Vec<f64> = xs.iter().map(|x| x.eval_mode(bindings, mode)).collect::<Option<_>>()?;
                let x = *a.first()?;
                let angle = if mode == AngleMode::Degrees { x.to_radians() } else { x };
                let inverse = |v: f64| if mode == AngleMode::Degrees { v.to_degrees() } else { v };
                match (f.as_str(), a.len()) {
                    ("sin", 1) => angle.sin(),
                    ("cos", 1) => angle.cos(),
                    ("tan", 1) => angle.tan(),
                    ("sec", 1) => 1.0 / angle.cos(),
                    ("csc", 1) => 1.0 / angle.sin(),
                    ("cot", 1) => angle.cos() / angle.sin(),
                    ("asin", 1) => inverse(x.asin()),
                    ("acos", 1) => inverse(x.acos()),
                    ("atan", 1) => inverse(x.atan()),
                    ("sinh", 1) => x.sinh(),
                    ("cosh", 1) => x.cosh(),
                    ("tanh", 1) => x.tanh(),
                    ("ln", 1) => x.ln(),
                    ("log", 1) => x.log10(),
                    ("abs", 1) => x.abs(),
                    ("sign", 1) => x.signum(),
                    _ => return None,
                }
            }
        };
        v.is_finite().then_some(v)
    }
}

/// `active` names the user functions being expanded, to refuse recursion.
fn from_expr(
    node: &Expr,
    context: &Context,
    budget: &mut usize,
    active: &mut Vec<String>,
) -> Result<Sym, String> {
    *budget = budget
        .checked_sub(1)
        .ok_or("expression is too large for symbolic work")?;
    Ok(match node {
        Expr::Num(n) => Num(Num::from_f64(*n)),
        Expr::Var(v) => Var(match v.as_str() {
            "π" => "pi".into(),
            other => other.into(),
        }),
        Expr::Unary(TokenKind::Minus, x) => neg(from_expr(x, context, budget, active)?),
        Expr::Unary(TokenKind::Plus, x) => from_expr(x, context, budget, active)?,
        Expr::Binary(op, a, b) => {
            let (a, b) = (
                from_expr(a, context, budget, active)?,
                from_expr(b, context, budget, active)?,
            );
            match op {
                TokenKind::Plus => add(vec![a, b]),
                TokenKind::Minus => add(vec![a, neg(b)]),
                TokenKind::Star | TokenKind::DotProduct => mul(vec![a, b]),
                TokenKind::Slash => div(a, b),
                TokenKind::Caret => simplify(pow(a, b)),
                _ => return Err("only arithmetic can be manipulated symbolically".into()),
            }
        }
        Expr::Call(name, args) => {
            let args = args
                .iter()
                .map(|a| from_expr(a, context, budget, active))
                .collect::<Result<Vec<_>, _>>()?;
            if let Some(function) = context.functions.get(name) {
                if function.parameters.len() != args.len() {
                    return Err(format!(
                        "{name} expects {} arguments",
                        function.parameters.len()
                    ));
                }
                if active.contains(name) {
                    return Err(format!(
                        "recursive function '{name}' cannot be manipulated symbolically"
                    ));
                }
                let body = compile(&function.body)?;
                active.push(name.clone());
                let mut result = from_expr(&body.ast, context, budget, active)?;
                active.pop();
                let placeholders: Vec<String> =
                    (0..args.len()).map(|i| format!("__arg{i}")).collect();
                for (parameter, placeholder) in function.parameters.iter().zip(&placeholders) {
                    result = result.substitute(parameter, &Var(placeholder.clone()));
                }
                for (placeholder, arg) in placeholders.iter().zip(&args) {
                    result = result.substitute(placeholder, arg);
                }
                return Ok(result);
            }
            if args.len() == 1 && !super::is_builtin_function(name) {
                return Ok(mul(vec![Var(name.clone()), args[0].clone()]));
            }
            let name = match name.as_str() {
                "arcsin" => "asin",
                "arccos" => "acos",
                "arctan" => "atan",
                "log10" => "log",
                other => other,
            };
            match (name, args.as_slice()) {
                ("sqrt", [x]) => simplify(pow(x.clone(), rat(1, 2))),
                ("cbrt", [x]) => simplify(pow(x.clone(), rat(1, 3))),
                ("exp", [x]) => simplify(pow(e(), x.clone())),
                ("nthroot", [x, n]) => simplify(pow(x.clone(), pow(n.clone(), num(-1)))),
                ("logbase" | "log", [x, b]) => div(func("ln", x.clone()), func("ln", b.clone())),
                (
                    "sin" | "cos" | "tan" | "sec" | "csc" | "cot" | "asin" | "acos" | "atan"
                    | "sinh" | "cosh" | "tanh" | "ln" | "log" | "abs" | "sign",
                    [_],
                ) => simplify(Fn(name.into(), args)),
                _ => return Err(format!("'{name}' cannot be manipulated symbolically")),
            }
        }
        _ => {
            return Err(
                "only arithmetic and elementary functions can be manipulated symbolically".into(),
            );
        }
    })
}

pub fn parse(source: &str) -> Result<Sym, String> {
    parse_with(source, &Context::default())
}

pub fn parse_with(source: &str, context: &Context) -> Result<Sym, String> {
    let ast = compile(source)?;
    let mut budget = MAX_NODES;
    from_expr(&ast.ast, context, &mut budget, &mut Vec::new())
}

fn split_coefficient(term: &Sym) -> (Num, Sym) {
    match term {
        Num(n) => (*n, num(1)),
        Mul(xs) => {
            let mut c = Num::int(1);
            let mut rest = Vec::new();
            for x in xs {
                match x {
                    Num(n) => c = c.mul(*n),
                    other => rest.push(other.clone()),
                }
            }
            (
                c,
                if rest.len() == 1 {
                    rest.pop().unwrap()
                } else {
                    Mul(rest)
                },
            )
        }
        other => (Num::int(1), other.clone()),
    }
}

fn split_power(factor: &Sym) -> (Sym, Sym) {
    match factor {
        Pow(b, x) => ((**b).clone(), (**x).clone()),
        other => (other.clone(), num(1)),
    }
}

fn rank(s: &Sym) -> u8 {
    match s {
        Num(_) => 0,
        Var(v) if v == "pi" || v == "e" => 1,
        Var(_) => 2,
        Pow(b, _) if matches!(**b, Var(_)) => 2,
        Pow(..) => 3,
        Mul(_) => 4,
        Fn(..) => 5,
        Add(_) => 6,
    }
}

fn order(a: &Sym, b: &Sym) -> Ordering {
    rank(a).cmp(&rank(b)).then_with(|| {
        let (ba, _) = split_power(a);
        let (bb, _) = split_power(b);
        plain(&ba)
            .cmp(&plain(&bb))
            .then_with(|| plain(a).cmp(&plain(b)))
    })
}

fn exponents(term: &Sym) -> (f64, Vec<(String, f64)>, String) {
    let (_, rest) = split_coefficient(term);
    let factors = match &rest {
        Mul(fs) => fs.clone(),
        other => vec![other.clone()],
    };
    let mut vars = Vec::new();
    let mut other = Vec::new();
    for f in &factors {
        match split_power(f) {
            (Var(v), k) if v != "e" && v != "pi" && k.as_num().is_some() => {
                vars.push((v, k.as_num().unwrap().value()))
            }
            _ => other.push(plain(f)),
        }
    }
    vars.sort_by(|a, b| a.0.cmp(&b.0));
    (vars.iter().map(|(_, k)| k).sum(), vars, other.join("*"))
}

fn term_order(a: &Sym, b: &Sym) -> Ordering {
    let (da, va, ra) = exponents(a);
    let (db, vb, rb) = exponents(b);
    db.total_cmp(&da)
        .then_with(|| {
            let names: std::collections::BTreeSet<&String> =
                va.iter().chain(&vb).map(|(n, _)| n).collect();
            for name in names {
                let ka = va.iter().find(|(n, _)| n == name).map_or(0.0, |(_, k)| *k);
                let kb = vb.iter().find(|(n, _)| n == name).map_or(0.0, |(_, k)| *k);
                match kb.total_cmp(&ka) {
                    Ordering::Equal => continue,
                    unequal => return unequal,
                }
            }
            Ordering::Equal
        })
        .then_with(|| ra.cmp(&rb))
}

fn extract_root(n: Num, p: i128, q: i128) -> Option<Sym> {
    let Num::Rat(top, bottom) = n else {
        return None;
    };
    if top <= 0 || p != 1 || !(2..=6).contains(&q) {
        return None;
    }
    let split = |mut v: i128| -> (i128, i128) {
        let mut outside = 1i128;
        let mut f = 2i128;
        while f.checked_pow(q as u32).is_some_and(|fq| fq <= v) && f <= 100_000 {
            let fq = f.pow(q as u32);
            while v % fq == 0 {
                v /= fq;
                outside *= f;
            }
            f += 1;
        }
        (outside, v)
    };
    let (out_top, in_top) = split(top);
    let (out_bottom, in_bottom) = split(bottom);
    if out_top == 1 && out_bottom == 1 {
        return None;
    }
    let mut factors = vec![Num(Num::rat(out_top, out_bottom))];
    if in_top != 1 || in_bottom != 1 {
        factors.push(pow(Num(Num::rat(in_top, in_bottom)), rat(1, q)));
    }
    Some(simplify_mul(factors))
}

pub fn simplify(s: Sym) -> Sym {
    match s {
        Add(xs) => simplify_add(xs),
        Mul(xs) => simplify_mul(xs),
        Pow(b, x) => simplify_pow(simplify(*b), simplify(*x)),
        Fn(name, args) => simplify_fn(name, args.into_iter().map(simplify).collect()),
        other => other,
    }
}

fn simplify_add(xs: Vec<Sym>) -> Sym {
    let mut flat = Vec::new();
    for x in xs.into_iter().map(simplify) {
        match x {
            Add(inner) => flat.extend(inner),
            other => flat.push(other),
        }
    }
    let mut constant = Num::int(0);
    let mut terms: Vec<(Sym, Num)> = Vec::new();
    for x in flat {
        if let Num(n) = x {
            constant = constant.add(n);
            continue;
        }
        let (c, rest) = split_coefficient(&x);
        match terms.iter_mut().find(|(r, _)| *r == rest) {
            Some((_, total)) => *total = total.add(c),
            None => terms.push((rest, c)),
        }
    }
    let mut out: Vec<Sym> = terms
        .into_iter()
        .filter(|(_, c)| !c.is_zero())
        .map(|(rest, c)| {
            if c.is_one() {
                rest
            } else {
                simplify_mul(vec![Num(c), rest])
            }
        })
        .collect();
    out.sort_by(term_order);
    if !constant.is_zero() {
        out.push(Num(constant));
    }
    match out.len() {
        0 => num(0),
        1 => out.pop().unwrap(),
        _ => Add(out),
    }
}

fn simplify_mul(xs: Vec<Sym>) -> Sym {
    let mut flat = Vec::new();
    for x in xs.into_iter().map(simplify) {
        match x {
            Mul(inner) => flat.extend(inner),
            other => flat.push(other),
        }
    }
    let mut coefficient = Num::int(1);
    let mut bases: Vec<(Sym, Sym)> = Vec::new();
    for x in flat {
        if let Num(n) = x {
            coefficient = coefficient.mul(n);
            continue;
        }
        let (b, e) = split_power(&x);
        match bases.iter_mut().find(|(base, _)| *base == b) {
            Some((_, total)) => *total = simplify_add(vec![total.clone(), e]),
            None => bases.push((b, e)),
        }
    }
    if coefficient.is_zero() {
        return num(0);
    }
    let mut out = Vec::new();
    for (b, e) in bases {
        match simplify_pow(b, e) {
            Num(n) => coefficient = coefficient.mul(n),
            Mul(inner) => {
                for f in inner {
                    match f {
                        Num(n) => coefficient = coefficient.mul(n),
                        other => out.push(other),
                    }
                }
            }
            other => out.push(other),
        }
    }
    out.sort_by(order);
    if !coefficient.is_one() || out.is_empty() {
        out.insert(0, Num(coefficient));
    }
    if out.len() == 1 {
        out.pop().unwrap()
    } else {
        Mul(out)
    }
}

fn simplify_pow(b: Sym, x: Sym) -> Sym {
    if let Some(n) = x.as_num() {
        if n.is_zero() {
            return num(1);
        }
        if n.is_one() {
            return b;
        }
    }
    match (&b, &x) {
        (Num(n), _) if n.is_one() => return num(1),
        (Num(n), Num(k)) if n.is_zero() && k.value() > 0.0 => return num(0),
        (Num(n), Num(k)) => {
            if let Some(i) = k.integer() {
                return Num(n.powi(i));
            }
            if let Num::Rat(p, q) = k {
                if let Some(root) = n.exact_root(*q) {
                    return Num(root.powi(*p));
                }
                if let Some(extracted) = extract_root(*n, *p, *q) {
                    return extracted;
                }
            }
        }
        (Pow(inner, m), Num(k)) if k.integer().is_some() => {
            return simplify_pow((**inner).clone(), mul(vec![(**m).clone(), x.clone()]));
        }
        (Mul(factors), Num(k)) if k.integer().is_some() => {
            return mul(factors.iter().map(|f| pow(f.clone(), x.clone())).collect());
        }
        (Var(v), Fn(f, args)) if v == "e" && f == "ln" => return args[0].clone(),
        _ => {}
    }
    pow(b, x)
}

fn simplify_fn(name: String, args: Vec<Sym>) -> Sym {
    if let [x] = args.as_slice() {
        let zero = x.as_num().is_some_and(Num::is_zero);
        match name.as_str() {
            "ln" if x.as_num().is_some_and(Num::is_one) => return num(0),
            "ln" if *x == e() => return num(1),
            "ln" => {
                if let Pow(b, k) = x
                    && **b == e()
                {
                    return (**k).clone();
                }
            }
            "log" if x.as_num().is_some_and(Num::is_one) => return num(0),
            "sin" | "tan" | "asin" | "atan" | "sinh" | "tanh" if zero => return num(0),
            "cos" | "cosh" | "sec" if zero => return num(1),
            "abs" => {
                if let Some(n) = x.as_num() {
                    return Num(if n.value() < 0.0 { n.neg() } else { n });
                }
            }
            _ => {}
        }
    }
    Fn(name, args)
}

pub fn expand(s: &Sym) -> Sym {
    match s {
        Add(xs) => add(xs.iter().map(expand).collect()),
        Mul(xs) => {
            let mut product = vec![num(1)];
            for factor in xs.iter().map(expand) {
                let terms = match factor {
                    Add(ts) => ts,
                    other => vec![other],
                };
                let mut next = Vec::with_capacity(product.len() * terms.len());
                for p in &product {
                    for t in &terms {
                        next.push(mul(vec![p.clone(), t.clone()]));
                    }
                }
                if next.len() > 4096 {
                    return s.clone();
                }
                product = next;
            }
            add(product)
        }
        Pow(b, x) => {
            let base = expand(b);
            match (&base, x.as_num().and_then(Num::integer)) {
                (Add(_), Some(n)) if (2..=MAX_EXPAND_POWER).contains(&n) => {
                    expand(&Mul(vec![base.clone(); n as usize]))
                }
                _ => simplify(pow(base, (**x).clone())),
            }
        }
        Fn(f, args) => simplify(Fn(f.clone(), args.iter().map(expand).collect())),
        other => other.clone(),
    }
}

pub fn derivative(s: &Sym, x: &str, mode: AngleMode) -> Sym {
    if !s.contains(x) {
        return num(0);
    }
    let d = |s: &Sym| derivative(s, x, mode);
    let scale = if mode == AngleMode::Degrees {
        Var("pi".into())
    } else {
        num(1)
    };
    let scale = if mode == AngleMode::Degrees {
        div(scale, num(180))
    } else {
        scale
    };
    match s {
        Num(_) => num(0),
        Var(v) => num(if v == x { 1 } else { 0 }),
        Add(xs) => add(xs.iter().map(d).collect()),
        Mul(xs) => add((0..xs.len())
            .map(|i| {
                let mut factors = xs.clone();
                factors[i] = d(&xs[i]);
                mul(factors)
            })
            .collect()),
        Pow(b, k) => {
            if !k.contains(x) {
                mul(vec![
                    (**k).clone(),
                    pow((**b).clone(), add(vec![(**k).clone(), num(-1)])),
                    d(b),
                ])
            } else if !b.contains(x) {
                mul(vec![s.clone(), func("ln", (**b).clone()), d(k)])
            } else {
                mul(vec![
                    s.clone(),
                    add(vec![
                        mul(vec![d(k), func("ln", (**b).clone())]),
                        mul(vec![(**k).clone(), d(b), pow((**b).clone(), num(-1))]),
                    ]),
                ])
            }
        }
        Fn(f, args) => {
            let u = &args[0];
            let outer = match f.as_str() {
                "sin" => mul(vec![scale, func("cos", u.clone())]),
                "cos" => mul(vec![num(-1), scale, func("sin", u.clone())]),
                "tan" => mul(vec![scale, pow(func("sec", u.clone()), num(2))]),
                "sec" => mul(vec![scale, func("sec", u.clone()), func("tan", u.clone())]),
                "csc" => mul(vec![
                    num(-1),
                    scale,
                    func("csc", u.clone()),
                    func("cot", u.clone()),
                ]),
                "cot" => mul(vec![num(-1), scale, pow(func("csc", u.clone()), num(2))]),
                "asin" => div(
                    pow(add(vec![num(1), neg(pow(u.clone(), num(2)))]), rat(-1, 2)),
                    scale,
                ),
                "acos" => div(
                    neg(pow(
                        add(vec![num(1), neg(pow(u.clone(), num(2)))]),
                        rat(-1, 2),
                    )),
                    scale,
                ),
                "atan" => div(
                    pow(add(vec![num(1), pow(u.clone(), num(2))]), num(-1)),
                    scale,
                ),
                "sinh" => func("cosh", u.clone()),
                "cosh" => func("sinh", u.clone()),
                "tanh" => pow(func("cosh", u.clone()), num(-2)),
                "ln" => pow(u.clone(), num(-1)),
                "log" => div(pow(u.clone(), num(-1)), func("ln", num(10))),
                "abs" => func("sign", u.clone()),
                "sign" => num(0),
                _ => Fn(format!("{f}'"), args.clone()),
            };
            mul(vec![outer, d(u)])
        }
    }
}

fn linear(u: &Sym, x: &str) -> Option<(Sym, Sym)> {
    let a = derivative(u, x, AngleMode::Radians);
    if a.contains(x) || a.as_num().is_some_and(Num::is_zero) {
        return None;
    }
    Some((a, u.substitute(x, &num(0))))
}

pub fn antiderivative(s: &Sym, x: &str) -> Result<Sym, String> {
    integrate(s, x, 4).ok_or_else(|| "no elementary antiderivative was found".to_string())
}

fn integrate(s: &Sym, x: &str, depth: usize) -> Option<Sym> {
    if depth == 0 || s.size() > 2000 {
        return None;
    }
    if !s.contains(x) {
        return Some(mul(vec![s.clone(), Var(x.into())]));
    }
    match s {
        Var(_) => return Some(div(pow(Var(x.into()), num(2)), num(2))),
        Add(xs) => {
            return xs
                .iter()
                .map(|t| integrate(t, x, depth))
                .collect::<Option<Vec<_>>>()
                .map(add);
        }
        Mul(xs) => {
            let (constant, varying): (Vec<Sym>, Vec<Sym>) =
                xs.iter().cloned().partition(|f| !f.contains(x));
            if !constant.is_empty() {
                let rest = mul(varying);
                return integrate(&rest, x, depth)
                    .map(|r| mul(constant.into_iter().chain([r]).collect()));
            }
        }
        _ => {}
    }
    if let Some(r) = integrate_basic(s, x) {
        return Some(r);
    }
    let expanded = expand(s);
    if expanded != *s
        && matches!(expanded, Add(_))
        && let Some(r) = integrate(&expanded, x, depth - 1)
    {
        return Some(r);
    }
    integrate_substitution(s, x, depth).or_else(|| integrate_by_parts(s, x, depth))
}

fn integrate_basic(s: &Sym, x: &str) -> Option<Sym> {
    if let Some(r) = integrate_quadratic_reciprocal(s, x) {
        return Some(r);
    }
    if let Some(r) = integrate_trig_square(s, x) {
        return Some(r);
    }
    match s {
        Pow(b, k) if !k.contains(x) => {
            let (a, _) = linear(b, x)?;
            if k.as_num().is_some_and(|n| n.value() == -1.0) {
                return Some(div(func("ln", func("abs", (**b).clone())), a));
            }
            let k1 = add(vec![(**k).clone(), num(1)]);
            Some(div(pow((**b).clone(), k1.clone()), mul(vec![k1, a])))
        }
        Pow(b, k) if !b.contains(x) => {
            let (a, _) = linear(k, x)?;
            let ln_b = func("ln", (**b).clone());
            Some(div(s.clone(), mul(vec![a, ln_b])))
        }
        Fn(f, args) => {
            let u = args[0].clone();
            let (a, _) = linear(&u, x)?;
            let outer = match f.as_str() {
                "sin" => neg(func("cos", u.clone())),
                "cos" => func("sin", u.clone()),
                "tan" => neg(func("ln", func("abs", func("cos", u.clone())))),
                "cot" => func("ln", func("abs", func("sin", u.clone()))),
                "sec" => func(
                    "ln",
                    func(
                        "abs",
                        add(vec![func("sec", u.clone()), func("tan", u.clone())]),
                    ),
                ),
                "csc" => neg(func(
                    "ln",
                    func(
                        "abs",
                        add(vec![func("csc", u.clone()), func("cot", u.clone())]),
                    ),
                )),
                "sinh" => func("cosh", u.clone()),
                "cosh" => func("sinh", u.clone()),
                "ln" => add(vec![
                    mul(vec![u.clone(), func("ln", u.clone())]),
                    neg(u.clone()),
                ]),
                "atan" => add(vec![
                    mul(vec![u.clone(), func("atan", u.clone())]),
                    neg(div(
                        func("ln", add(vec![num(1), pow(u.clone(), num(2))])),
                        num(2),
                    )),
                ]),
                _ => return None,
            };
            Some(div(outer, a))
        }
        _ => None,
    }
}

fn integrate_trig_square(s: &Sym, x: &str) -> Option<Sym> {
    let Pow(b, k) = s else { return None };
    let k = k.as_num()?.integer()?;
    let Fn(name, args) = &**b else { return None };
    let u = args[0].clone();
    let (a, _) = linear(&u, x)?;
    let outer = match (name.as_str(), k) {
        ("sec", 2) | ("cos", -2) => func("tan", u),
        ("csc", 2) | ("sin", -2) => neg(func("cot", u)),
        ("sin", 2) => add(vec![
            div(u.clone(), num(2)),
            neg(div(func("sin", mul(vec![num(2), u])), num(4))),
        ]),
        ("cos", 2) => add(vec![
            div(u.clone(), num(2)),
            div(func("sin", mul(vec![num(2), u])), num(4)),
        ]),
        _ => return None,
    };
    Some(div(outer, a))
}

pub fn polynomial(s: &Sym, x: &str) -> Option<Vec<Sym>> {
    let expanded = expand(s);
    let terms = match &expanded {
        Add(ts) => ts.clone(),
        other => vec![other.clone()],
    };
    let mut coefficients: Vec<Sym> = Vec::new();
    for term in terms {
        let (degree, coefficient) = monomial(&term, x)?;
        if degree > 64 {
            return None;
        }
        if coefficients.len() <= degree {
            coefficients.resize(degree + 1, num(0));
        }
        coefficients[degree] = add(vec![coefficients[degree].clone(), coefficient]);
    }
    while coefficients.len() > 1
        && coefficients
            .last()
            .is_some_and(|c| c.as_num().is_some_and(Num::is_zero))
    {
        coefficients.pop();
    }
    Some(coefficients)
}

fn monomial(term: &Sym, x: &str) -> Option<(usize, Sym)> {
    if !term.contains(x) {
        return Some((0, term.clone()));
    }
    match term {
        Var(_) => Some((1, num(1))),
        Pow(b, k) if **b == Var(x.into()) => {
            let n = k.as_num()?.integer()?;
            (n >= 0).then_some((n as usize, num(1)))
        }
        Mul(fs) => {
            let mut degree = 0;
            let mut rest = Vec::new();
            for f in fs {
                if f.contains(x) {
                    let (d, c) = monomial(f, x)?;
                    if !c.as_num().is_some_and(Num::is_one) {
                        return None;
                    }
                    degree += d;
                } else {
                    rest.push(f.clone());
                }
            }
            Some((degree, mul(rest)))
        }
        _ => None,
    }
}

fn integrate_quadratic_reciprocal(s: &Sym, x: &str) -> Option<Sym> {
    let Pow(b, k) = s else { return None };
    let k = k.as_num()?.value();
    let p = polynomial(b, x)?;
    if p.len() != 3 || !p[1].as_num().is_some_and(Num::is_zero) {
        return None;
    }
    let (c, a) = (p[0].as_num()?.value(), p[2].as_num()?.value());
    let xv = Var(x.into());
    if k == -1.0 && a > 0.0 && c > 0.0 {
        let scale = pow(
            mul(vec![
                Num(Num::from_f64(a)),
                pow(Num(Num::from_f64(c)), num(-1)),
            ]),
            rat(1, 2),
        );
        let root = pow(mul(vec![p[2].clone(), p[0].clone()]), rat(-1, 2));
        return Some(mul(vec![root, func("atan", mul(vec![scale, xv]))]));
    }
    if k == -0.5 && a < 0.0 && c > 0.0 {
        let factor = pow(neg(p[2].clone()), rat(-1, 2));
        let inner = mul(vec![
            pow(neg(div(p[2].clone(), p[0].clone())), rat(1, 2)),
            xv,
        ]);
        return Some(mul(vec![factor, func("asin", inner)]));
    }
    None
}

fn integrate_substitution(s: &Sym, x: &str, depth: usize) -> Option<Sym> {
    let factors = match s {
        Mul(fs) => fs.clone(),
        other => vec![other.clone()],
    };
    let mut candidates: Vec<Sym> = Vec::new();
    for f in &factors {
        match f {
            Fn(_, args) => candidates.push(args[0].clone()),
            Pow(b, k) => {
                if b.contains(x) {
                    candidates.push((**b).clone());
                }
                if k.contains(x) {
                    candidates.push((**k).clone());
                }
            }
            _ => {}
        }
    }
    // A name per depth: a substitution inside another must not merge the two variables.
    let name = format!("__u{depth}");
    let u = Var(name.clone());
    for g in candidates {
        if linear(&g, x).is_some() || g == Var(x.into()) {
            continue;
        }
        let dg = derivative(&g, x, AngleMode::Radians);
        if dg.as_num().is_some_and(Num::is_zero) {
            continue;
        }
        let ratio = div(s.clone(), dg);
        let in_u = replace(&ratio, &g, &u);
        if in_u.contains(x) {
            continue;
        }
        if let Some(r) = integrate(&in_u, &name, depth - 1) {
            return Some(r.substitute(&name, &g));
        }
    }
    None
}

fn replace(s: &Sym, target: &Sym, with: &Sym) -> Sym {
    if s == target {
        return with.clone();
    }
    let r = |x: &Sym| replace(x, target, with);
    simplify(match s {
        Add(xs) => Add(xs.iter().map(r).collect()),
        Mul(xs) => Mul(xs.iter().map(r).collect()),
        Fn(f, xs) => Fn(f.clone(), xs.iter().map(r).collect()),
        Pow(b, k) => pow(r(b), r(k)),
        other => other.clone(),
    })
}

fn integrate_by_parts(s: &Sym, x: &str, depth: usize) -> Option<Sym> {
    let Mul(factors) = s else { return None };
    let (poly, other): (Vec<Sym>, Vec<Sym>) = factors
        .iter()
        .cloned()
        .partition(|f| polynomial(f, x).is_some());
    if poly.is_empty() || other.len() != 1 {
        return None;
    }
    let p = mul(poly);
    let v = &other[0];
    if let Fn(name, _) = v
        && (name == "ln" || name == "atan")
    {
        let big_p = integrate(&p, x, depth - 1)?;
        let rest = mul(vec![big_p.clone(), derivative(v, x, AngleMode::Radians)]);
        let inner = integrate(&rest, x, depth - 1)?;
        return Some(add(vec![mul(vec![big_p, v.clone()]), neg(inner)]));
    }
    let degree = polynomial(&p, x)?.len().saturating_sub(1);
    if degree > 8 {
        return None;
    }
    let mut terms = Vec::new();
    let mut derivative_of_p = p;
    let mut integral = v.clone();
    for i in 0..=degree {
        integral = integrate(&integral, x, depth - 1)?;
        let sign = if i % 2 == 0 { num(1) } else { num(-1) };
        terms.push(mul(vec![sign, derivative_of_p.clone(), integral.clone()]));
        derivative_of_p = derivative(&derivative_of_p, x, AngleMode::Radians);
    }
    Some(add(terms))
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Root {
    pub value: f64,
    pub exact: Option<String>,
    pub latex: Option<String>,
}

pub fn solve(lhs: &Sym, rhs: &Sym, x: &str, interval: (f64, f64)) -> Result<Vec<Root>, String> {
    solve_mode(lhs, rhs, x, interval, AngleMode::Radians)
}

fn solve_mode(lhs: &Sym, rhs: &Sym, x: &str, interval: (f64, f64), mode: AngleMode) -> Result<Vec<Root>, String> {
    let f = simplify(add(vec![lhs.clone(), neg(rhs.clone())]));
    if !f.contains(x) {
        return Err(if f.as_num().is_some_and(Num::is_zero) {
            "the equation holds for every value".into()
        } else {
            format!("the equation does not depend on {x}")
        });
    }
    let mut roots = match polynomial(&f, x) {
        Some(p) if p.iter().all(|c| c.as_num().is_some()) => {
            let c: Vec<Num> = p.iter().map(|c| c.as_num().unwrap()).collect();
            polynomial_roots(&c)
        }
        _ => numeric_roots(&f, x, interval, mode),
    };
    roots.sort_by(|a, b| a.value.total_cmp(&b.value));
    roots.dedup_by(|a, b| (a.value - b.value).abs() <= 1e-9 * a.value.abs().max(1.0));
    Ok(roots)
}

fn exact(s: Sym) -> Root {
    Root {
        value: s.eval(&[]).unwrap_or(f64::NAN),
        exact: Some(plain(&s)),
        latex: Some(latex(&s)),
    }
}

fn polynomial_roots(c: &[Num]) -> Vec<Root> {
    let mut c = c.to_vec();
    let mut roots = Vec::new();
    while c.len() > 1 && c[0].is_zero() {
        roots.push(exact(num(0)));
        c.remove(0);
    }
    // Repeated irrational roots are lost to rounding; each is simple in the square-free part.
    if c.len() > 3
        && let Some(reduced) = square_free(&c)
    {
        c = reduced;
    }
    while c.len() > 3 {
        let Some(r) = rational_root(&c) else { break };
        roots.push(exact(Num(r)));
        c = deflate(&c, r);
    }
    match c.len() {
        0 | 1 => {}
        2 => roots.push(exact(Num(c[0].neg().mul(c[1].recip())))),
        3 => {
            let (cc, b, a) = (c[0], c[1], c[2]);
            let disc = b.mul(b).add(Num::int(-4).mul(a).mul(cc));
            if disc.value() >= 0.0 {
                let two_a = Num::int(2).mul(a);
                let root = simplify(pow(Num(disc), rat(1, 2)));
                for sign in [-1, 1] {
                    let s = div(
                        add(vec![Num(b.neg()), mul(vec![num(sign), root.clone()])]),
                        Num(two_a),
                    );
                    roots.push(exact(s));
                }
                // The smaller root of a lopsided pair cancels to noise; take it from the product.
                if let [.., low, high] = roots.as_mut_slice() {
                    let (small, big) = if low.value.abs() < high.value.abs() {
                        (low, high)
                    } else {
                        (high, low)
                    };
                    if small.value.abs() < 1e-3 * big.value.abs() {
                        small.value = cc.value() / a.value() / big.value;
                    }
                }
            }
        }
        _ => {
            for value in real_roots(&c.iter().map(|n| n.value()).collect::<Vec<_>>()) {
                roots.push(Root {
                    value,
                    exact: None,
                    latex: None,
                });
            }
        }
    }
    roots
}

/// `p / gcd(p, p')`, in exact arithmetic; `None` when it overflows or `p` has no repeated factor.
fn square_free(c: &[Num]) -> Option<Vec<Num>> {
    let exact = |n: Num| matches!(n, Num::Rat(..)).then_some(n);
    let divide = |a: &[Num], b: &[Num]| -> Option<(Vec<Num>, Vec<Num>)> {
        let mut rest = a.to_vec();
        let mut quotient = vec![Num::int(0); (a.len() + 1).checked_sub(b.len())?];
        let lead = exact(b.last()?.recip())?;
        for i in (0..quotient.len()).rev() {
            let factor = exact(rest[i + b.len() - 1].mul(lead))?;
            quotient[i] = factor;
            for (j, k) in b.iter().enumerate() {
                rest[i + j] = exact(rest[i + j].add(factor.mul(*k).neg()))?;
            }
        }
        rest.truncate(b.len() - 1);
        while rest.last().is_some_and(|n| n.is_zero()) {
            rest.pop();
        }
        Some((quotient, rest))
    };
    let mut a: Vec<Num> = c.iter().map(|n| exact(*n)).collect::<Option<_>>()?;
    let mut b: Vec<Num> = (1..c.len())
        .map(|k| exact(c[k].mul(Num::int(k as i128))))
        .collect::<Option<_>>()?;
    while !b.is_empty() {
        let (_, rest) = divide(&a, &b)?;
        (a, b) = (b, rest);
    }
    if a.len() < 2 {
        return None;
    }
    Some(divide(c, &a)?.0)
}

/// The sum of the sizes of the terms of `s`: what rounding in evaluating it is relative to.
fn term_scale(s: &Sym, bindings: &[(&str, f64)], mode: AngleMode) -> Option<f64> {
    let each = |x: &Sym| term_scale(x, bindings, mode);
    match s {
        Add(xs) => xs.iter().map(each).sum(),
        Mul(xs) => xs.iter().map(each).product(),
        Pow(b, k) if k.as_num().is_some_and(|n| n.value() > 0.0) => {
            Some(each(b)?.powf(k.as_num()?.value()))
        }
        other => other.eval_mode(bindings, mode).map(f64::abs),
    }
}

fn horner(c: &[Num], x: Num) -> Num {
    c.iter()
        .rev()
        .fold(Num::int(0), |acc, k| acc.mul(x).add(*k))
}

fn deflate(c: &[Num], r: Num) -> Vec<Num> {
    let n = c.len() - 1;
    let mut quotient = vec![Num::int(0); n];
    let mut carry = Num::int(0);
    for i in (1..=n).rev() {
        carry = carry.mul(r).add(c[i]);
        quotient[i - 1] = carry;
    }
    quotient
}

fn rational_root(c: &[Num]) -> Option<Num> {
    let lcm = c.iter().try_fold(1i128, |l, n| match n {
        Num::Rat(_, d) => (l / gcd(l, *d)).checked_mul(*d),
        Num::Float(_) => None,
    })?;
    let ints: Vec<i128> = c
        .iter()
        .map(|n| n.mul(Num::int(lcm)).integer())
        .collect::<Option<_>>()?;
    let (a0, an) = (ints[0], *ints.last()?);
    if a0 == 0 || a0.abs() > 1_000_000 || an.abs() > 1_000_000 {
        return None;
    }
    let divisors = |n: i128| (1..=n.abs()).filter(move |d| n % d == 0);
    for p in divisors(a0) {
        for q in divisors(an) {
            for sign in [1, -1] {
                let candidate = Num::rat(sign * p, q);
                if horner(c, candidate).is_zero() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

fn real_roots(c: &[f64]) -> Vec<f64> {
    let n = c.len() - 1;
    let lead = c[n];
    let monic: Vec<f64> = c.iter().map(|v| v / lead).collect();
    let eval = |z: (f64, f64)| {
        let mut acc = (0.0, 0.0);
        for k in monic.iter().rev() {
            acc = (acc.0 * z.0 - acc.1 * z.1 + k, acc.0 * z.1 + acc.1 * z.0);
        }
        acc
    };
    let radius = 1.0 + monic[..n].iter().fold(0.0f64, |m, v| m.max(v.abs()));
    let mut z: Vec<(f64, f64)> = (0..n)
        .map(|k| {
            let t = std::f64::consts::TAU * k as f64 / n as f64 + 0.4;
            (radius * t.cos(), radius * t.sin())
        })
        .collect();
    for _ in 0..500 {
        let mut moved = 0.0f64;
        for i in 0..n {
            let mut denom = (1.0, 0.0);
            for j in 0..n {
                if i != j {
                    let d = (z[i].0 - z[j].0, z[i].1 - z[j].1);
                    denom = (denom.0 * d.0 - denom.1 * d.1, denom.0 * d.1 + denom.1 * d.0);
                }
            }
            let p = eval(z[i]);
            let m = denom.0 * denom.0 + denom.1 * denom.1;
            if m == 0.0 {
                continue;
            }
            let step = (
                (p.0 * denom.0 + p.1 * denom.1) / m,
                (p.1 * denom.0 - p.0 * denom.1) / m,
            );
            z[i] = (z[i].0 - step.0, z[i].1 - step.1);
            moved = moved.max(step.0.hypot(step.1));
        }
        if moved < 1e-14 {
            break;
        }
    }
    let derivative: Vec<f64> = (1..=n).map(|k| k as f64 * c[k]).collect();
    let real =
        |coefficients: &[f64], x: f64| coefficients.iter().rev().fold(0.0, |acc, k| acc * x + k);
    z.into_iter()
        .filter(|(re, im)| im.abs() <= 1e-7 * re.abs().max(1.0))
        .map(|(mut re, _)| {
            for _ in 0..4 {
                let d = real(&derivative, re);
                if d != 0.0 {
                    re -= real(c, re) / d;
                }
            }
            re
        })
        .collect()
}

fn numeric_roots(f: &Sym, x: &str, (lo, hi): (f64, f64), mode: AngleMode) -> Vec<Root> {
    const STEPS: usize = 4000;
    let at = |v: f64| f.eval_mode(&[(x, v)], mode);
    let mut roots = Vec::new();
    let h = (hi - lo) / STEPS as f64;
    let mut previous = at(lo);
    for i in 1..=STEPS {
        let (a, b) = (lo + (i - 1) as f64 * h, lo + i as f64 * h);
        let current = at(b);
        if let (Some(fa), Some(fb)) = (previous, current) {
            if fa == 0.0 {
                roots.push(a);
            } else if fa.signum() != fb.signum() && fb != 0.0 {
                let (mut l, mut r, mut fl) = (a, b, fa);
                for _ in 0..80 {
                    let m = 0.5 * (l + r);
                    let Some(fm) = at(m) else { break };
                    if fm.signum() == fl.signum() {
                        l = m;
                        fl = fm;
                    } else {
                        r = m;
                    }
                }
                let m = 0.5 * (l + r);
                if at(m).is_some_and(|v| v.abs() < 1e-6 * fa.abs().max(fb.abs()).max(1.0)) {
                    roots.push(m);
                }
            }
        }
        previous = current;
    }
    if let Some(Some(0.0)) = Some(at(hi)) {
        roots.push(hi);
    }
    roots
        .into_iter()
        .map(|value| Root {
            value,
            exact: None,
            latex: None,
        })
        .collect()
}

fn number_plain(n: Num) -> String {
    match n {
        Num::Rat(p, 1) => p.to_string(),
        Num::Rat(p, q) => format!("{p}/{q}"),
        Num::Float(x) => format!("{x}"),
    }
}

fn fraction(s: &Sym) -> (Num, Vec<Sym>, Vec<Sym>) {
    let (c, rest) = split_coefficient(s);
    let factors = match rest {
        Mul(fs) => fs,
        Num(n) if n.is_one() => vec![],
        other => vec![other],
    };
    let mut top = Vec::new();
    let mut bottom = Vec::new();
    for f in factors {
        match &f {
            Pow(b, k) if k.as_num().is_some_and(|n| n.value() < 0.0) => {
                // `8^(1/2)` is `2 sqrt(2)`: each factor must count towards the parentheses.
                match simplify_pow((**b).clone(), Num(k.as_num().unwrap().neg())) {
                    Mul(inner) => bottom.extend(inner),
                    other => bottom.push(other),
                }
            }
            _ => top.push(f),
        }
    }
    (c, top, bottom)
}

const P_ADD: u8 = 1;
const P_MUL: u8 = 2;
const P_POW: u8 = 3;

pub fn plain(s: &Sym) -> String {
    plain_at(s, 0)
}

fn plain_at(s: &Sym, parent: u8) -> String {
    let (text, own) = match s {
        Num(n) => {
            let t = number_plain(*n);
            let p = if t.starts_with('-') || t.contains('/') {
                P_ADD
            } else {
                9
            };
            (t, p)
        }
        Var(v) => (v.clone(), 9),
        Add(ts) => {
            let mut out = String::new();
            for (i, t) in ts.iter().enumerate() {
                let piece = plain_at(t, P_ADD);
                if i == 0 {
                    out.push_str(&piece);
                } else if let Some(rest) = piece.strip_prefix('-') {
                    out.push_str(" - ");
                    out.push_str(rest);
                } else {
                    out.push_str(" + ");
                    out.push_str(&piece);
                }
            }
            (out, P_ADD)
        }
        Mul(_) => {
            let (c, top, bottom) = fraction(s);
            let negative = c.value() < 0.0;
            let c = if negative { c.neg() } else { c };
            let (cn, cd) = match c {
                Num::Rat(p, q) => (Num::int(p), Num::int(q)),
                f => (f, Num::int(1)),
            };
            let join = |factors: &[Sym], coefficient: Num| {
                let mut parts: Vec<String> = Vec::new();
                if !coefficient.is_one() || factors.is_empty() {
                    parts.push(number_plain(coefficient));
                }
                parts.extend(factors.iter().map(|f| plain_at(f, P_MUL)));
                parts.join("*")
            };
            let numerator = join(&top, cn);
            let text = if bottom.is_empty() && cd.is_one() {
                numerator
            } else {
                let denominator = join(&bottom, cd);
                let wrap = |t: String, n: usize| if n > 1 { format!("({t})") } else { t };
                let count = bottom.len() + usize::from(!cd.is_one());
                let top_count = top.len() + usize::from(!cn.is_one());
                format!(
                    "{}/{}",
                    wrap(numerator, top_count),
                    wrap(denominator, count)
                )
            };
            (if negative { format!("-{text}") } else { text }, P_MUL)
        }
        Pow(b, k) => {
            if let Some(n) = k.as_num() {
                if n == Num::rat(1, 2) {
                    return format!("sqrt({})", plain_at(b, 0));
                }
                if n.value() < 0.0 {
                    return plain_at(&Mul(vec![num(1), s.clone()]), parent);
                }
            }
            if **b == e() {
                return format!("exp({})", plain_at(k, 0));
            }
            (
                format!("{}^{}", plain_at(b, P_POW + 1), plain_at(k, P_POW + 1)),
                P_POW,
            )
        }
        Fn(f, args) => (
            format!(
                "{f}({})",
                args.iter()
                    .map(|a| plain_at(a, 0))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            9,
        ),
    };
    if own < parent {
        format!("({text})")
    } else {
        text
    }
}

fn number_latex(n: Num) -> String {
    match n {
        Num::Rat(p, 1) => p.to_string(),
        Num::Rat(p, q) if p < 0 => format!("-\\frac{{{}}}{{{q}}}", -p),
        Num::Rat(p, q) => format!("\\frac{{{p}}}{{{q}}}"),
        Num::Float(x) => format!("{x}"),
    }
}

pub fn latex(s: &Sym) -> String {
    latex_at(s, 0)
}

fn latex_at(s: &Sym, parent: u8) -> String {
    let (text, own) = match s {
        Num(n) => {
            let t = number_latex(*n);
            let p = if t.starts_with('-') { P_ADD } else { 9 };
            (t, p)
        }
        Var(v) => (
            match v.as_str() {
                "pi" => "\\pi".into(),
                "theta" | "alpha" | "beta" | "phi" | "tau" => format!("\\{v}"),
                _ => v.clone(),
            },
            9,
        ),
        Add(ts) => {
            let mut out = String::new();
            for (i, t) in ts.iter().enumerate() {
                let piece = latex_at(t, P_ADD);
                if i == 0 {
                    out.push_str(&piece);
                } else if let Some(rest) = piece.strip_prefix('-') {
                    out.push('-');
                    out.push_str(rest);
                } else {
                    out.push('+');
                    out.push_str(&piece);
                }
            }
            (out, P_ADD)
        }
        Mul(_) => {
            let (c, top, bottom) = fraction(s);
            let negative = c.value() < 0.0;
            let c = if negative { c.neg() } else { c };
            let (cn, cd) = match c {
                Num::Rat(p, q) => (Num::int(p), Num::int(q)),
                f => (f, Num::int(1)),
            };
            let join = |factors: &[Sym], coefficient: Num| {
                let mut out = String::new();
                if !coefficient.is_one() || factors.is_empty() {
                    out.push_str(&number_latex(coefficient));
                }
                for f in factors {
                    let piece = latex_at(f, P_MUL);
                    if out.chars().last().is_some_and(|c| c.is_ascii_digit())
                        && piece.chars().next().is_some_and(|c| c.is_ascii_digit())
                    {
                        out.push_str("\\cdot ");
                    }
                    out.push_str(&piece);
                }
                out
            };
            let numerator = join(&top, cn);
            let text = if bottom.is_empty() && cd.is_one() {
                numerator
            } else {
                format!("\\frac{{{numerator}}}{{{}}}", join(&bottom, cd))
            };
            (if negative { format!("-{text}") } else { text }, P_MUL)
        }
        Pow(b, k) => {
            if let Some(n) = k.as_num() {
                if n == Num::rat(1, 2) {
                    return format!("\\sqrt{{{}}}", latex_at(b, 0));
                }
                if let Num::Rat(1, q) = n {
                    return format!("\\sqrt[{q}]{{{}}}", latex_at(b, 0));
                }
                if n.value() < 0.0 {
                    return latex_at(&Mul(vec![num(1), s.clone()]), parent);
                }
            }
            (
                format!("{}^{{{}}}", latex_at(b, P_POW + 1), latex_at(k, 0)),
                P_POW,
            )
        }
        Fn(f, args) => {
            let arg = args
                .iter()
                .map(|a| latex_at(a, 0))
                .collect::<Vec<_>>()
                .join(",");
            (
                match f.as_str() {
                    "abs" => format!("\\left|{arg}\\right|"),
                    "sin" | "cos" | "tan" | "sec" | "csc" | "cot" | "sinh" | "cosh" | "tanh"
                    | "ln" | "log" => {
                        format!("\\{f}\\left({arg}\\right)")
                    }
                    "asin" | "acos" | "atan" => format!("\\arc{}\\left({arg}\\right)", &f[1..]),
                    other => format!("\\operatorname{{{other}}}\\left({arg}\\right)"),
                },
                9,
            )
        }
    };
    if own < parent {
        format!("\\left({text}\\right)")
    } else {
        text
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Operation {
    Simplify,
    Expand,
    Derivative,
    Antiderivative,
    Solve,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Output {
    pub result: Option<String>,
    pub latex: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub roots: Vec<Root>,
}

fn split_equation(source: &str) -> Option<(&str, &str)> {
    let bytes = source.as_bytes();
    let mut depth = 0i32;
    for (i, &b) in bytes.iter().enumerate() {
        match b {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            b'=' if depth == 0
                && !matches!(
                    bytes.get(i.wrapping_sub(1)),
                    Some(b'<' | b'>' | b'!' | b'=')
                )
                && bytes.get(i + 1) != Some(&b'=') =>
            {
                return Some((&source[..i], &source[i + 1..]));
            }
            _ => {}
        }
    }
    None
}

pub fn run(
    operation: &Operation,
    source: &str,
    variable: &str,
    context: &Context,
    interval: (f64, f64),
) -> Result<Output, String> {
    let output = |s: Sym| Output {
        result: Some(plain(&s)),
        latex: Some(latex(&s)),
        roots: vec![],
    };
    match operation {
        Operation::Solve => {
            let (lhs, rhs) = split_equation(source).unwrap_or((source, "0"));
            let sides = [parse_with(lhs, context)?, parse_with(rhs, context)?];
            let mut roots = solve_mode(
                &sides[0],
                &sides[1],
                variable,
                interval,
                context.angle_mode,
            )?;
            // Simplification can remove restrictions such as sqrt(x)'s domain.
            // Verify candidates against both original sides before publishing.
            let (left, right) = (compile(lhs)?, compile(rhs)?);
            let mut check = context.clone();
            roots.retain(|root| {
                check.variables.insert(variable.to_owned(), super::Value::Number(root.value));
                let value = |expr: &super::CompiledExpression| expr.evaluate(&check).ok()?.as_number().ok();
                // Large terms that cancel leave a residual far above 1e-7 at a true root.
                let rounding = || {
                    let at = [(variable, root.value)];
                    let scales = sides.iter().map(|s| term_scale(s, &at, context.angle_mode));
                    scales.sum::<Option<f64>>().map_or(0.0, |scale| 1e-12 * scale)
                };
                match (value(&left), value(&right)) {
                    (Some(a), Some(b)) => a.is_finite() && b.is_finite()
                        && ((a - b).abs() <= 1e-7 * a.abs().max(b.abs()).max(1.0)
                            || (a - b).abs() <= rounding()),
                    _ => false,
                }
            });
            Ok(Output {
                result: None,
                latex: None,
                roots,
            })
        }
        _ => {
            let expression = parse_with(
                split_equation(source).map_or(source, |(_, rhs)| rhs),
                context,
            )?;
            Ok(output(match operation {
                Operation::Simplify => expression,
                Operation::Expand => expand(&expression),
                Operation::Derivative => derivative(&expression, variable, context.angle_mode),
                Operation::Antiderivative => {
                    if context.angle_mode == AngleMode::Degrees && contains_trig(&expression) {
                        return Err("antiderivatives of trig functions need radian mode".into());
                    }
                    antiderivative(&expression, variable)?
                }
                Operation::Solve => unreachable!(),
            }))
        }
    }
}

fn contains_trig(s: &Sym) -> bool {
    match s {
        Fn(f, args) => {
            matches!(
                f.as_str(),
                "sin" | "cos" | "tan" | "sec" | "csc" | "cot" | "asin" | "acos" | "atan"
            ) || args.iter().any(contains_trig)
        }
        Add(xs) | Mul(xs) => xs.iter().any(contains_trig),
        Pow(b, k) => contains_trig(b) || contains_trig(k),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn simplified(source: &str) -> String {
        plain(&parse(source).unwrap())
    }

    #[test]
    fn simplifies_to_canonical_form() {
        assert_eq!(simplified("x+x"), "2*x");
        assert_eq!(simplified("2x*3x"), "6*x^2");
        assert_eq!(simplified("x/x"), "1");
        assert_eq!(simplified("(x+1)-x"), "1");
        assert_eq!(simplified("0.5x+x/2"), "x");
        assert_eq!(simplified("2*ln(e)"), "2");
        assert_eq!(simplified("x^2*x^3"), "x^5");
        assert_eq!(simplified("sqrt(16)"), "4");
        assert_eq!(simplified("(x^2)^3"), "x^6");
        assert_eq!(simplified("1/3+1/6"), "1/2");
        assert_eq!(simplified("3x^2+2x+1-x^2"), "2*x^2 + 2*x + 1");
        assert_eq!(simplified("e^(ln(x))"), "x");
        assert_eq!(simplified("x-3"), "x - 3");
        assert_eq!(simplified("1/(2x)"), "1/(2*x)");
    }

    #[test]
    fn expands_products_and_powers() {
        assert_eq!(plain(&expand(&parse("(x+1)^2").unwrap())), "x^2 + 2*x + 1");
        assert_eq!(plain(&expand(&parse("(x-1)(x+1)").unwrap())), "x^2 - 1");
        assert_eq!(
            plain(&expand(&parse("(a+b)^3").unwrap())),
            "a^3 + 3*a^2*b + 3*a*b^2 + b^3"
        );
    }

    #[test]
    fn differentiates_cleanly() {
        let d = |s: &str| plain(&derivative(&parse(s).unwrap(), "x", AngleMode::Radians));
        assert_eq!(d("3x^2+2x+1"), "6*x + 2");
        assert_eq!(d("e^(2x)"), "2*exp(2*x)");
        assert_eq!(d("x^3"), "3*x^2");
        assert_eq!(d("sqrt(x)"), "1/(2*sqrt(x))");
        assert_eq!(d("ln(x)"), "1/x");
        assert_eq!(d("a x^2"), "2*a*x");
        assert_eq!(d("sin(x)"), "cos(x)");
    }

    fn check_antiderivative(source: &str) {
        let f = parse(source).unwrap();
        let big = antiderivative(&f, "x").unwrap_or_else(|e| panic!("{source}: {e}"));
        let mut checked = 0;
        for i in 1..200 {
            let x = -3.7 + i as f64 * 0.037;
            let h = 1e-5;
            let (Some(a), Some(b), Some(v)) = (
                big.eval(&[("x", x + h)]),
                big.eval(&[("x", x - h)]),
                f.eval(&[("x", x)]),
            ) else {
                continue;
            };
            if v.abs() > 1e4 {
                continue;
            }
            let slope = (a - b) / (2.0 * h);
            assert!(
                (slope - v).abs() <= 1e-4 * v.abs().max(1.0),
                "{source}: F = {}, F'({x}) = {slope}, f = {v}",
                plain(&big)
            );
            checked += 1;
        }
        assert!(checked > 10, "{source}: too few defined points");
    }

    #[test]
    fn antiderivatives_differentiate_back() {
        for source in [
            "x^2",
            "3x^2+2x+1",
            "1/x",
            "x^(-2)",
            "sqrt(x)",
            "e^x",
            "e^(3x+1)",
            "2^x",
            "sin(x)",
            "cos(2x)",
            "sin(3x-1)",
            "tan(x)",
            "1/(1+x^2)",
            "1/(4+x^2)",
            "1/sqrt(1-x^2)",
            "x e^x",
            "x^2 sin(x)",
            "x cos(x)",
            "ln(x)",
            "x ln(x)",
            "2x e^(x^2)",
            "cos(x) sin(x)^2",
            "2x/(x^2+1)",
            "(2x+1)^5",
            "sec(x)^2",
            "sinh(x)",
            "atan(x)",
            "sin(x)^2",
            "cos(3x)^2",
            "1/cos(x)^2",
            "csc(x)^2",
            "(x+1)^2",
            "x(x+1)",
            "1/(2x+3)",
        ] {
            check_antiderivative(source);
        }
        assert!(antiderivative(&parse("e^(x^2)").unwrap(), "x").is_err());
    }

    #[test]
    fn printed_denominators_keep_their_value() {
        assert_eq!(simplified("8^(-1/2)"), "1/(2*sqrt(2))");
        for source in ["8^(-1/2)", "1/(x^2+8)", "(x+56)^(-1/2)*12^(-1/2)"] {
            let parsed = parse(source).unwrap();
            let reparsed = parse(&plain(&parsed)).unwrap();
            let (a, b) = (parsed.eval(&[("x", 1.3)]), reparsed.eval(&[("x", 1.3)]));
            assert!((a.unwrap() - b.unwrap()).abs() < 1e-12, "{source}: {}", plain(&parsed));
        }
        check_antiderivative("1/(x^2+8)");
    }

    #[test]
    fn nested_substitutions_keep_their_variables_apart() {
        for source in ["atan(sqrt(x))", "ln(x)^2/(ln(x)^2+1)/x", "sin(x)^2/(sin(x)^2+1)*cos(x)"] {
            let f = parse(source).unwrap();
            // No answer is acceptable; a wrong one is not.
            if antiderivative(&f, "x").is_ok() {
                check_antiderivative(source);
            }
        }
    }

    #[test]
    fn solve_keeps_roots_with_large_terms_or_multiplicity() {
        let roots = |source: &str| {
            let context = Context::default();
            let out = run(&Operation::Solve, source, "x", &context, (-100.0, 100.0)).unwrap();
            out.roots.iter().map(|r| r.value).collect::<Vec<_>>()
        };
        let two = 2f64.sqrt();
        for (source, expected) in [
            ("x^2-2e10=0", vec![-two * 1e5, two * 1e5]),
            ("x^2-3e8*x+1=0", vec![1.0 / 3e8, 3e8]),
            ("x^3-1000000000001=0", vec![10000.000000003334]),
            ("e^x-1e12=0", vec![1e12f64.ln()]),
            ("(x^2-2)^2=0", vec![-two, two]),
            ("(x^2-2)^3=0", vec![-two, two]),
            // Still spurious: outside the original domain, or a pole.
            ("sqrt(x)=-1", vec![]),
            ("1/(x-1.003)=0", vec![]),
            ("1e12*sqrt(x)^2+1e12=0", vec![]),
        ] {
            let found = roots(source);
            assert_eq!(found.len(), expected.len(), "{source}: {found:?}");
            for (a, b) in found.iter().zip(&expected) {
                assert!((a - b).abs() <= 1e-9 * b.abs(), "{source}: {found:?}");
            }
        }
    }

    #[test]
    fn recursive_functions_are_refused() {
        let mut context = Context::default();
        for (name, body) in [("g", "g(t-1)+1"), ("p", "q(t)"), ("q", "p(t)"), ("s", "t^2")] {
            context.functions.insert(
                name.into(),
                crate::expression::FunctionDef {
                    parameters: vec!["t".into()],
                    body: body.into(),
                },
            );
        }
        let simplify = |source| run(&Operation::Simplify, source, "x", &context, (-1.0, 1.0));
        assert!(simplify("g(x)").unwrap_err().contains("recursive"));
        assert!(simplify("p(x)").unwrap_err().contains("recursive"));
        assert_eq!(simplify("s(s(x))").unwrap().result.as_deref(), Some("x^4"));
    }

    #[test]
    fn solves_equations() {
        let roots = |lhs: &str, rhs: &str| {
            solve(
                &parse(lhs).unwrap(),
                &parse(rhs).unwrap(),
                "x",
                (-10.0, 10.0),
            )
            .unwrap()
        };
        let r = roots("x^2", "4");
        assert_eq!(
            r.iter().map(|r| r.value).collect::<Vec<_>>(),
            vec![-2.0, 2.0]
        );
        assert_eq!(r[1].exact.as_deref(), Some("2"));
        let r = roots("x^2-2", "0");
        assert_eq!(r[1].exact.as_deref(), Some("sqrt(2)"));
        let r = roots("2x+1", "4");
        assert_eq!(r[0].exact.as_deref(), Some("3/2"));
        let r = roots("x^3-6x^2+11x-6", "0");
        assert_eq!(
            r.iter().map(|r| r.value).collect::<Vec<_>>(),
            vec![1.0, 2.0, 3.0]
        );
        let r = roots("x^5-x-1", "0");
        assert_eq!(r.len(), 1);
        assert!((r[0].value - 1.1673039782614187).abs() < 1e-12);
        let r = roots("cos(x)", "x");
        assert_eq!(r.len(), 1);
        assert!((r[0].value - 0.7390851332151607).abs() < 1e-12);
        let r = roots("tan(x)", "0");
        assert_eq!(r.len(), 7);
        assert!(roots("x^2", "-1").is_empty());
    }

    #[test]
    fn inlines_user_functions() {
        let mut context = Context::default();
        context.functions.insert(
            "f".into(),
            crate::expression::FunctionDef {
                parameters: vec!["t".into()],
                body: "t^3-t".into(),
            },
        );
        let d = run(&Operation::Derivative, "f(x)", "x", &context, (-10.0, 10.0)).unwrap();
        assert_eq!(d.result.as_deref(), Some("3*x^2 - 1"));
        let r = run(&Operation::Solve, "f(x)=0", "x", &context, (-10.0, 10.0)).unwrap();
        assert_eq!(
            r.roots.iter().map(|r| r.value).collect::<Vec<_>>(),
            vec![-1.0, 0.0, 1.0]
        );
    }

    #[test]
    fn prints_latex() {
        assert_eq!(
            latex(&parse("x/2+1/(3x)").unwrap()),
            "\\frac{x}{2}+\\frac{1}{3x}"
        );
        assert_eq!(latex(&parse("sqrt(x+1)").unwrap()), "\\sqrt{x+1}");
        assert_eq!(latex(&parse("-3x^2").unwrap()), "-3x^{2}");
    }
}
