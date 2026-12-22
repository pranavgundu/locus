use super::{AngleMode, Context, Expr, TokenKind};
use std::collections::{HashMap, HashSet};

const MAX_ORDER: usize = 6;
const MAX_AST_NODES: usize = 16_384;
const MAX_FUNCTION_EXPANSIONS: usize = 16;
const MAX_AST_DEPTH: usize = 64;

pub(super) fn differentiate(
    ast: &Expr,
    variable: &str,
    context: &Context,
    order: usize,
) -> Result<Expr, String> {
    if variable.is_empty() {
        return Err("differentiation variable cannot be empty".into());
    }
    if order > MAX_ORDER {
        return Err(format!(
            "symbolic derivative order is limited to {MAX_ORDER}"
        ));
    }
    if ast_node_count(ast) > MAX_AST_NODES {
        return Err("expression is too large to differentiate".into());
    }
    let mut result = ast.clone();
    for _ in 0..order {
        let mut function_stack = HashSet::new();
        result = simplify(differentiate_once(
            &result,
            variable,
            context,
            &mut function_stack,
            0,
        )?);
        if ast_node_count(&result) > MAX_AST_NODES {
            return Err("symbolic derivative exceeded its expression-size limit".into());
        }
    }
    // Carry the source domain into the result.
    if order > 0 && ast_may_be_undefined(ast) {
        result = call(
            "restrict",
            vec![result, call("is_defined", vec![ast.clone()])],
        );
    }
    Ok(result)
}

fn ast_may_be_undefined(expr: &Expr) -> bool {
    match expr {
        Expr::Binary(TokenKind::Slash | TokenKind::Percent, _, _) => true,
        Expr::Binary(_, a, b) => ast_may_be_undefined(a) || ast_may_be_undefined(b),
        Expr::Call(name, args) => {
            matches!(
                name.as_str(),
                "sqrt"
                    | "ln"
                    | "log"
                    | "log2"
                    | "log10"
                    | "asin"
                    | "acos"
                    | "acosh"
                    | "atanh"
                    | "asech"
                    | "acsch"
                    | "acoth"
            ) || args.iter().any(ast_may_be_undefined)
        }
        Expr::Unary(_, x) | Expr::Factorial(x) => ast_may_be_undefined(x),
        Expr::List(items) => items.iter().any(ast_may_be_undefined),
        Expr::Point(x, y) => ast_may_be_undefined(x) || ast_may_be_undefined(y),
        Expr::Projection(x, _) => ast_may_be_undefined(x),
        Expr::MethodCall(x, _, args) => {
            ast_may_be_undefined(x) || args.iter().any(ast_may_be_undefined)
        }
        Expr::Comprehension(_, body) | Expr::Index(body, _) => ast_may_be_undefined(body),
        Expr::Sequence(a, b, c) => {
            ast_may_be_undefined(a)
                || b.as_deref().is_some_and(ast_may_be_undefined)
                || ast_may_be_undefined(c)
        }
        Expr::With(body, _) => ast_may_be_undefined(body),
        Expr::Slice(start, end) => {
            start.as_deref().is_some_and(ast_may_be_undefined)
                || end.as_deref().is_some_and(ast_may_be_undefined)
        }
        Expr::MatrixIndex(a, b, c) => {
            ast_may_be_undefined(a)
                || b.as_deref().is_some_and(ast_may_be_undefined)
                || c.as_deref().is_some_and(ast_may_be_undefined)
        }
        Expr::Piece(branches) => branches.iter().any(|(condition, value)| {
            condition.as_ref().is_some_and(ast_may_be_undefined) || ast_may_be_undefined(value)
        }),
        Expr::CompareChain(items, _) => items.iter().any(ast_may_be_undefined),
        Expr::Num(_) | Expr::Bool(_) | Expr::Var(_) => false,
    }
}

fn n(value: f64) -> Expr {
    Expr::Num(value)
}
fn unary(op: TokenKind, x: Expr) -> Expr {
    Expr::Unary(op, Box::new(x))
}
fn bin(op: TokenKind, a: Expr, b: Expr) -> Expr {
    Expr::Binary(op, Box::new(a), Box::new(b))
}
fn add(a: Expr, b: Expr) -> Expr {
    bin(TokenKind::Plus, a, b)
}
fn sub(a: Expr, b: Expr) -> Expr {
    bin(TokenKind::Minus, a, b)
}
fn mul(a: Expr, b: Expr) -> Expr {
    bin(TokenKind::Star, a, b)
}
fn div(a: Expr, b: Expr) -> Expr {
    bin(TokenKind::Slash, a, b)
}
fn pow(a: Expr, b: Expr) -> Expr {
    bin(TokenKind::Caret, a, b)
}
fn call(name: &str, args: Vec<Expr>) -> Expr {
    Expr::Call(name.to_string(), args)
}
fn is_zero(expr: &Expr) -> bool {
    matches!(expr, Expr::Num(value) if *value == 0.0)
}
fn is_one(expr: &Expr) -> bool {
    matches!(expr, Expr::Num(value) if *value == 1.0)
}

fn differentiate_once(
    expr: &Expr,
    variable: &str,
    context: &Context,
    function_stack: &mut HashSet<String>,
    depth: usize,
) -> Result<Expr, String> {
    if depth > MAX_AST_DEPTH {
        return Err("expression nesting is too deep to differentiate".into());
    }
    let d = |x: &Expr, stack: &mut HashSet<String>| {
        differentiate_once(x, variable, context, stack, depth + 1)
    };
    Ok(match expr {
        Expr::Num(_) => n(0.0),
        Expr::Bool(_) => return Err("boolean expressions are not differentiable".into()),
        Expr::Var(name) => n(if name == variable { 1.0 } else { 0.0 }),
        Expr::Unary(TokenKind::Plus, x) => d(x, function_stack)?,
        Expr::Unary(TokenKind::Minus, x) => unary(TokenKind::Minus, d(x, function_stack)?),
        Expr::Unary(_, _) => return Err("logical expressions are not differentiable".into()),
        Expr::Slice(_, _) | Expr::MatrixIndex(_, _, _) => {
            return Err("list and matrix indexing are not symbolically differentiable".into());
        }
        Expr::Binary(op, left, right) => {
            let dl = d(left, function_stack)?;
            let dr = d(right, function_stack)?;
            match op {
                TokenKind::Plus => add(dl, dr),
                TokenKind::Minus => sub(dl, dr),
                TokenKind::Star => add(mul(dl, (**right).clone()), mul((**left).clone(), dr)),
                TokenKind::Slash => div(
                    sub(mul(dl, (**right).clone()), mul((**left).clone(), dr)),
                    pow((**right).clone(), n(2.0)),
                ),
                TokenKind::Caret => power_derivative(left, right, dl, dr),
                TokenKind::Percent => {
                    return Err("the modulo operator is not symbolically differentiable".into());
                }
                TokenKind::And | TokenKind::Or => {
                    return Err("boolean expressions are not differentiable".into());
                }
                TokenKind::Eq
                | TokenKind::EqEq
                | TokenKind::Ne
                | TokenKind::Lt
                | TokenKind::Le
                | TokenKind::Gt
                | TokenKind::Ge => {
                    return Err("comparison expressions are not differentiable".into());
                }
                _ => return Err("unsupported expression in derivative".into()),
            }
        }
        Expr::Call(name, args) => {
            if name == "sqrt"
                && args.len() == 1
                && !context.complex_mode
                && let Expr::Binary(TokenKind::Caret, base, exponent) = &args[0]
                && let Expr::Num(power) = &**exponent
                && *power >= 4.0
                && *power % 4.0 == 0.0
            {
                // sqrt(g^(4k)) = g^(2k) over the reals.
                let dbase = d(base, function_stack)?;
                let half = *power / 2.0;
                return Ok(simplify(mul(
                    mul(n(half), pow((**base).clone(), n(half - 1.0))),
                    dbase,
                )));
            }
            if super::curves::is_operation(name) {
                return d(&super::curves::expand(name, args, context)?, function_stack);
            }
            if matches!(name.as_str(), "derivative" | "diff") && args.len() == 2 {
                let Expr::Var(inner_variable) = &args[1] else {
                    return Err("derivative variable must be an identifier".into());
                };
                let inner = differentiate_once(
                    &args[0],
                    inner_variable,
                    context,
                    function_stack,
                    depth + 1,
                )?;
                return d(&simplify(inner), function_stack);
            }
            if name == "derivative_at" && args.len() >= 3 {
                let Expr::Var(function_name) = &args[0] else {
                    return Err("prime notation requires a named function".into());
                };
                let function = context
                    .functions
                    .get(function_name)
                    .ok_or_else(|| format!("unknown function '{function_name}'"))?;
                let order = match args.last() {
                    Some(Expr::Num(n)) if n.fract() == 0.0 && (1.0..=6.0).contains(n) => {
                        *n as usize
                    }
                    _ => return Err("derivative order must be an integer from 1 to 6".into()),
                };
                if function.parameters.is_empty() || function.parameters.len() != args.len() - 2 {
                    return Err("primed function arguments must match its parameters".into());
                }
                if !function_stack.insert(function_name.clone()) {
                    return Err("recursive primed function cannot be symbolically expanded".into());
                }
                let result = (|| {
                    let mut body = super::compile(&function.body)?.ast;
                    for _ in 0..order {
                        body = simplify(differentiate_once(
                            &body,
                            &function.parameters[0],
                            context,
                            function_stack,
                            depth + 1,
                        )?);
                    }
                    let replacements = function
                        .parameters
                        .iter()
                        .cloned()
                        .zip(args[1..args.len() - 1].iter().cloned())
                        .collect();
                    let expanded = substitute(&body, &replacements, &HashSet::new())?;
                    d(&expanded, function_stack)
                })();
                function_stack.remove(function_name);
                return result;
            }
            if name == "restrict" {
                if args.len() != 2 {
                    return Err("domain restriction expects a value and a condition".into());
                }
                return Ok(call(
                    "restrict",
                    vec![
                        differentiate_once(&args[0], variable, context, function_stack, depth + 1)?,
                        args[1].clone(),
                    ],
                ));
            }
            if let Some(function) = context.functions.get(name) {
                if function.parameters.len() != args.len() {
                    return Err(format!(
                        "{name} expects {} arguments",
                        function.parameters.len()
                    ));
                }

                let argument_derivatives = args
                    .iter()
                    .map(|arg| d(arg, function_stack))
                    .collect::<Result<Vec<_>, _>>()?;
                if !function_stack.insert(name.clone()) {
                    return Err(format!(
                        "recursive function '{name}' cannot be symbolically expanded"
                    ));
                }
                if function_stack.len() > MAX_FUNCTION_EXPANSIONS {
                    function_stack.remove(name);
                    return Err("symbolic function expansion is too deep".into());
                }
                let body = super::compile(&function.body)?;
                let replacements = function
                    .parameters
                    .iter()
                    .cloned()
                    .zip(args.iter().cloned())
                    .collect::<HashMap<_, _>>();
                let derivative = (|| {
                    let mut total = n(0.0);
                    for (parameter, d_argument) in
                        function.parameters.iter().zip(argument_derivatives)
                    {
                        let partial = differentiate_once(
                            &body.ast,
                            parameter,
                            context,
                            function_stack,
                            depth + 1,
                        )?;
                        let partial = substitute(&partial, &replacements, &HashSet::new())?;
                        total = add(total, mul(partial, d_argument));
                    }
                    // A body may also read the variable itself (`f(t)=t*x`).
                    if !function.parameters.iter().any(|p| p == variable)
                        && crate::document::transitive_dependencies(&body, context)
                            .contains(variable)
                    {
                        let partial = differentiate_once(
                            &body.ast,
                            variable,
                            context,
                            function_stack,
                            depth + 1,
                        )?;
                        total = add(total, substitute(&partial, &replacements, &HashSet::new())?);
                    }
                    Ok::<Expr, String>(simplify(total))
                })();
                function_stack.remove(name);
                derivative?
            } else {
                builtin_derivative(name, args, variable, context, function_stack, depth)?
            }
        }
        Expr::Piece(branches) => {
            let mut output = Vec::with_capacity(branches.len());
            for (condition, value) in branches {
                output.push((condition.clone(), d(value, function_stack)?));
            }
            Expr::Piece(output)
        }
        Expr::Point(x, y) => Expr::Point(
            Box::new(d(x, function_stack)?),
            Box::new(d(y, function_stack)?),
        ),
        Expr::List(values) => Expr::List(
            values
                .iter()
                .map(|value| d(value, function_stack))
                .collect::<Result<Vec<_>, _>>()?,
        ),
        Expr::Projection(value, property) if matches!(property.as_str(), "x" | "y" | "z") => {
            let coordinates = super::curves::components(value, context, 0)
                .ok_or("coordinate derivative expects a point-valued expression")?;
            let axis = match property.as_str() {
                "x" => 0,
                "y" => 1,
                _ => 2,
            };
            coordinates
                .get(axis)
                .ok_or("point has no such coordinate")?;
            Expr::Projection(Box::new(d(value, function_stack)?), property.clone())
        }
        Expr::Projection(_, _)
        | Expr::MethodCall(_, _, _)
        | Expr::Comprehension(_, _)
        | Expr::Sequence(_, _, _)
        | Expr::With(_, _)
        | Expr::Index(_, _)
        | Expr::Factorial(_)
        | Expr::CompareChain(_, _) => {
            return Err("derivative is not defined for this expression type".into());
        }
    })
}

fn power_derivative(base: &Expr, exponent: &Expr, db: Expr, de: Expr) -> Expr {
    if is_zero(&simplify(de.clone())) {
        return mul(
            mul(
                exponent.clone(),
                pow(base.clone(), sub(exponent.clone(), n(1.0))),
            ),
            db,
        );
    }
    mul(
        pow(base.clone(), exponent.clone()),
        add(
            mul(de, call("ln", vec![base.clone()])),
            div(mul(exponent.clone(), db), base.clone()),
        ),
    )
}

fn builtin_derivative(
    name: &str,
    args: &[Expr],
    variable: &str,
    context: &Context,
    function_stack: &mut HashSet<String>,
    depth: usize,
) -> Result<Expr, String> {
    let unary_arg = || {
        if args.len() == 1 {
            Ok(args[0].clone())
        } else {
            Err(format!(
                "symbolic derivative for {name} expects one argument"
            ))
        }
    };
    if name == "if" {
        if args.len() != 3 {
            return Err("symbolic derivative for if expects three arguments".into());
        }
        return Ok(Expr::Piece(vec![
            (
                Some(args[0].clone()),
                differentiate_once(&args[1], variable, context, function_stack, depth + 1)?,
            ),
            (
                None,
                differentiate_once(&args[2], variable, context, function_stack, depth + 1)?,
            ),
        ]));
    }
    if matches!(name, "max" | "min") && args.len() == 2 {
        // The derivative of the larger (smaller) branch; a tie takes the first.
        let comparison = if name == "max" { TokenKind::Ge } else { TokenKind::Le };
        return Ok(Expr::Piece(vec![
            (
                Some(bin(comparison, args[0].clone(), args[1].clone())),
                differentiate_once(&args[0], variable, context, function_stack, depth + 1)?,
            ),
            (
                None,
                differentiate_once(&args[1], variable, context, function_stack, depth + 1)?,
            ),
        ]));
    }
    if name == "matrix" && args.len() == 1 {
        return Ok(call(
            "matrix",
            vec![differentiate_once(
                &args[0],
                variable,
                context,
                function_stack,
                depth + 1,
            )?],
        ));
    }
    if name == "point3" && args.len() == 3 {
        return Ok(call(
            "point3",
            args.iter()
                .map(|arg| differentiate_once(arg, variable, context, function_stack, depth + 1))
                .collect::<Result<_, _>>()?,
        ));
    }
    if name == "nthroot" && args.len() == 2 {
        let u = args[0].clone();
        let degree = args[1].clone();
        let du = differentiate_once(&u, variable, context, function_stack, depth + 1)?;
        let dn = differentiate_once(&degree, variable, context, function_stack, depth + 1)?;
        let root = call("nthroot", vec![u.clone(), degree.clone()]);
        if is_zero(&dn) {
            // r/(n*u) has a removable singularity at zero when n=1.
            if is_one(&degree) {
                return Ok(du);
            }
            return Ok(div(mul(du, root), mul(degree, u)));
        }
        return Ok(mul(
            root,
            sub(
                div(du, mul(degree.clone(), u.clone())),
                div(mul(dn, call("ln", vec![u])), pow(degree, n(2.0))),
            ),
        ));
    }
    if matches!(name, "pow") && args.len() == 2 {
        let left = args[0].clone();
        let right = args[1].clone();
        let dl = differentiate_once(&left, variable, context, function_stack, depth + 1)?;
        let dr = differentiate_once(&right, variable, context, function_stack, depth + 1)?;
        return Ok(power_derivative(&left, &right, dl, dr));
    }
    if matches!(name, "log" | "logbase") && args.len() == 2 {
        let x = args[0].clone();
        let base = args[1].clone();
        let dx = differentiate_once(&x, variable, context, function_stack, depth + 1)?;
        let db = differentiate_once(&base, variable, context, function_stack, depth + 1)?;
        let ln_base = call("ln", vec![base.clone()]);
        let ln_x = call("ln", vec![x.clone()]);
        return Ok(sub(
            div(dx, mul(x, ln_base.clone())),
            div(mul(ln_x, db), mul(base, pow(ln_base, n(2.0)))),
        ));
    }
    if name == "atan2" && args.len() == 2 {
        let y = args[0].clone();
        let x = args[1].clone();
        let dy = differentiate_once(&y, variable, context, function_stack, depth + 1)?;
        let dx = differentiate_once(&x, variable, context, function_stack, depth + 1)?;
        let result = div(
            sub(mul(x.clone(), dy), mul(y.clone(), dx)),
            add(pow(x, n(2.0)), pow(y, n(2.0))),
        );
        return Ok(angle_output_scale(result, context.angle_mode));
    }
    if name == "mod" && args.len() == 2 {
        // mod(a, b) = a - b floor(a/b), and the floor is constant between wraps.
        let a = args[0].clone();
        let b = args[1].clone();
        let da = differentiate_once(&a, variable, context, function_stack, depth + 1)?;
        let db = differentiate_once(&b, variable, context, function_stack, depth + 1)?;
        let quotient = div(a, b.clone());
        let wraps = call("floor", vec![quotient.clone()]);
        let derivative = if is_zero(&db) {
            da
        } else {
            sub(da, mul(db, wraps.clone()))
        };
        return Ok(call(
            "restrict",
            vec![derivative, bin(TokenKind::Ne, quotient, wraps)],
        ));
    }
    if context.complex_mode && args.len() == 1 && matches!(name, "abs" | "real" | "imag" | "conj") {
        let u = args[0].clone();
        let du = differentiate_once(&u, variable, context, function_stack, depth + 1)?;
        let result = match name {
            "abs" => {
                let magnitude = call("abs", vec![u.clone()]);
                let derivative = div(
                    mul(call("conj", vec![u]), du),
                    mul(n(2.0), magnitude.clone()),
                );
                call(
                    "restrict",
                    vec![derivative, bin(TokenKind::Gt, magnitude, n(0.0))],
                )
            }
            "real" => div(du, n(2.0)),
            "imag" => div(
                mul(unary(TokenKind::Minus, Expr::Var("i".into())), du),
                n(2.0),
            ),
            "conj" => n(0.0),
            _ => unreachable!(),
        };
        return Ok(result);
    }
    let u = unary_arg()?;
    let du = differentiate_once(&u, variable, context, function_stack, depth + 1)?;
    if is_zero(&du) {
        return Ok(n(0.0));
    }
    let factor = match name {
        "sin" => mul(call("cos", vec![u]), angle_input_scale(context.angle_mode)),
        "cos" => unary(
            TokenKind::Minus,
            mul(call("sin", vec![u]), angle_input_scale(context.angle_mode)),
        ),
        "tan" => mul(
            div(n(1.0), pow(call("cos", vec![u]), n(2.0))),
            angle_input_scale(context.angle_mode),
        ),
        "sec" => mul(
            mul(call("sec", vec![u.clone()]), call("tan", vec![u])),
            angle_input_scale(context.angle_mode),
        ),
        "csc" => unary(
            TokenKind::Minus,
            mul(
                mul(call("csc", vec![u.clone()]), call("cot", vec![u])),
                angle_input_scale(context.angle_mode),
            ),
        ),
        "cot" => unary(
            TokenKind::Minus,
            mul(
                div(n(1.0), pow(call("sin", vec![u]), n(2.0))),
                angle_input_scale(context.angle_mode),
            ),
        ),
        "asin" | "arcsin" => angle_output_scale(
            div(n(1.0), call("sqrt", vec![sub(n(1.0), pow(u, n(2.0)))])),
            context.angle_mode,
        ),
        "acos" | "arccos" => angle_output_scale(
            unary(
                TokenKind::Minus,
                div(n(1.0), call("sqrt", vec![sub(n(1.0), pow(u, n(2.0)))])),
            ),
            context.angle_mode,
        ),
        "atan" | "arctan" => {
            angle_output_scale(div(n(1.0), add(n(1.0), pow(u, n(2.0)))), context.angle_mode)
        }
        "acsc" | "arccsc" => angle_output_scale(
            unary(
                TokenKind::Minus,
                div(
                    n(1.0),
                    mul(
                        call("abs", vec![u.clone()]),
                        call("sqrt", vec![sub(pow(u.clone(), n(2.0)), n(1.0))]),
                    ),
                ),
            ),
            context.angle_mode,
        ),
        "asec" | "arcsec" => angle_output_scale(
            div(
                n(1.0),
                mul(
                    call("abs", vec![u.clone()]),
                    call("sqrt", vec![sub(pow(u.clone(), n(2.0)), n(1.0))]),
                ),
            ),
            context.angle_mode,
        ),
        "acot" | "arccot" => angle_output_scale(
            unary(TokenKind::Minus, div(n(1.0), add(n(1.0), pow(u, n(2.0))))),
            context.angle_mode,
        ),
        "sinh" => call("cosh", vec![u]),
        "cosh" => call("sinh", vec![u]),
        "tanh" => div(n(1.0), pow(call("cosh", vec![u]), n(2.0))),
        "csch" => unary(
            TokenKind::Minus,
            mul(
                mul(call("csch", vec![u.clone()]), call("coth", vec![u])),
                n(1.0),
            ),
        ),
        "sech" => unary(
            TokenKind::Minus,
            mul(
                mul(call("sech", vec![u.clone()]), call("tanh", vec![u])),
                n(1.0),
            ),
        ),
        "coth" => unary(
            TokenKind::Minus,
            div(n(1.0), pow(call("sinh", vec![u]), n(2.0))),
        ),
        "asinh" => div(n(1.0), call("sqrt", vec![add(pow(u, n(2.0)), n(1.0))])),
        "acosh" => div(
            n(1.0),
            call("sqrt", vec![mul(sub(u.clone(), n(1.0)), add(u, n(1.0)))]),
        ),
        "atanh" => div(n(1.0), sub(n(1.0), pow(u, n(2.0)))),
        "acsch" => unary(
            TokenKind::Minus,
            div(
                n(1.0),
                mul(
                    call("abs", vec![u.clone()]),
                    call("sqrt", vec![add(pow(u, n(2.0)), n(1.0))]),
                ),
            ),
        ),
        "asech" => unary(
            TokenKind::Minus,
            div(
                n(1.0),
                mul(u.clone(), call("sqrt", vec![sub(n(1.0), pow(u, n(2.0)))])),
            ),
        ),
        "acoth" => div(n(1.0), sub(n(1.0), pow(u, n(2.0)))),
        "sqrt" => call(
            "restrict",
            vec![
                div(n(1.0), mul(n(2.0), call("sqrt", vec![u]))),
                bin(TokenKind::Gt, args[0].clone(), n(0.0)),
            ],
        ),
        "cbrt" => div(n(1.0), mul(n(3.0), pow(call("cbrt", vec![u]), n(2.0)))),
        "exp" => call("exp", vec![u]),
        "ln" => div(n(1.0), u),
        "log" | "log10" => div(n(1.0), mul(u, n(10.0f64.ln()))),
        "log2" => div(n(1.0), mul(u, n(2.0f64.ln()))),
        "abs" => {
            let magnitude = call("abs", vec![u.clone()]);
            let inner_derivative = du.clone();
            call(
                "restrict",
                vec![
                    call("sign", vec![u]),
                    bin(
                        TokenKind::Or,
                        bin(TokenKind::Gt, magnitude, n(0.0)),
                        bin(TokenKind::EqEq, inner_derivative, n(0.0)),
                    ),
                ],
            )
        }
        "floor" => call(
            "restrict",
            vec![
                n(0.0),
                bin(TokenKind::Ne, u.clone(), call("floor", vec![u])),
            ],
        ),
        "ceil" => call(
            "restrict",
            vec![n(0.0), bin(TokenKind::Ne, u.clone(), call("ceil", vec![u]))],
        ),
        "round" => call(
            "restrict",
            vec![
                n(0.0),
                bin(
                    TokenKind::Ne,
                    mul(u.clone(), n(2.0)),
                    add(mul(call("floor", vec![u]), n(2.0)), n(1.0)),
                ),
            ],
        ),
        "trunc" => call(
            "if",
            vec![
                bin(TokenKind::EqEq, u.clone(), n(0.0)),
                n(1.0),
                call(
                    "restrict",
                    vec![
                        n(0.0),
                        bin(TokenKind::Ne, u.clone(), call("trunc", vec![u])),
                    ],
                ),
            ],
        ),
        "sign" => call("restrict", vec![n(0.0), bin(TokenKind::Ne, u, n(0.0))]),
        _ => {
            return Err(format!(
                "symbolic derivative for function '{name}' is unsupported"
            ));
        }
    };
    Ok(mul(factor, du))
}

fn angle_input_scale(mode: AngleMode) -> Expr {
    if mode == AngleMode::Degrees {
        div(n(std::f64::consts::PI), n(180.0))
    } else {
        n(1.0)
    }
}
fn angle_output_scale(expr: Expr, mode: AngleMode) -> Expr {
    if mode == AngleMode::Degrees {
        mul(expr, div(n(180.0), n(std::f64::consts::PI)))
    } else {
        expr
    }
}

fn substitute(
    ast: &Expr,
    replacements: &HashMap<String, Expr>,
    bound: &HashSet<String>,
) -> Result<Expr, String> {
    Ok(match ast {
        Expr::Var(name) if !bound.contains(name) => replacements
            .get(name)
            .cloned()
            .unwrap_or_else(|| ast.clone()),
        Expr::Unary(op, x) => {
            Expr::Unary(op.clone(), Box::new(substitute(x, replacements, bound)?))
        }
        Expr::Binary(op, a, b) => Expr::Binary(
            op.clone(),
            Box::new(substitute(a, replacements, bound)?),
            Box::new(substitute(b, replacements, bound)?),
        ),
        Expr::Call(name, args) => Expr::Call(
            name.clone(),
            args.iter()
                .map(|x| substitute(x, replacements, bound))
                .collect::<Result<_, _>>()?,
        ),
        Expr::List(xs) => Expr::List(
            xs.iter()
                .map(|x| substitute(x, replacements, bound))
                .collect::<Result<_, _>>()?,
        ),
        Expr::Point(x, y) => Expr::Point(
            Box::new(substitute(x, replacements, bound)?),
            Box::new(substitute(y, replacements, bound)?),
        ),
        Expr::Projection(x, property) => Expr::Projection(
            Box::new(substitute(x, replacements, bound)?),
            property.clone(),
        ),
        Expr::Slice(start, end) => Expr::Slice(
            start
                .as_ref()
                .map(|x| substitute(x, replacements, bound).map(Box::new))
                .transpose()?,
            end.as_ref()
                .map(|x| substitute(x, replacements, bound).map(Box::new))
                .transpose()?,
        ),
        Expr::MatrixIndex(base, rows, cols) => Expr::MatrixIndex(
            Box::new(substitute(base, replacements, bound)?),
            rows.as_ref()
                .map(|x| substitute(x, replacements, bound).map(Box::new))
                .transpose()?,
            cols.as_ref()
                .map(|x| substitute(x, replacements, bound).map(Box::new))
                .transpose()?,
        ),
        Expr::MethodCall(x, method, args) => Expr::MethodCall(
            Box::new(substitute(x, replacements, bound)?),
            method.clone(),
            args.iter()
                .map(|x| substitute(x, replacements, bound))
                .collect::<Result<_, _>>()?,
        ),
        Expr::Comprehension(bindings, body) => {
            let mut local = bound.clone();
            let mut new_bindings = Vec::with_capacity(bindings.len());
            for (name, source) in bindings {
                new_bindings.push((name.clone(), substitute(source, replacements, &local)?));
                local.insert(name.clone());
            }
            Expr::Comprehension(
                new_bindings,
                Box::new(substitute(body, replacements, &local)?),
            )
        }
        Expr::Sequence(start, step, end) => Expr::Sequence(
            Box::new(substitute(start, replacements, bound)?),
            step.as_ref()
                .map(|x| substitute(x, replacements, bound).map(Box::new))
                .transpose()?,
            Box::new(substitute(end, replacements, bound)?),
        ),
        Expr::With(body, bindings) => {
            let mut local = bound.clone();
            let mut new_bindings = Vec::with_capacity(bindings.len());
            for (name, value) in bindings {
                new_bindings.push((name.clone(), substitute(value, replacements, &local)?));
                local.insert(name.clone());
            }
            Expr::With(
                Box::new(substitute(body, replacements, &local)?),
                new_bindings,
            )
        }
        Expr::Factorial(x) => Expr::Factorial(Box::new(substitute(x, replacements, bound)?)),
        Expr::Index(a, b) => Expr::Index(
            Box::new(substitute(a, replacements, bound)?),
            Box::new(substitute(b, replacements, bound)?),
        ),
        Expr::Piece(branches) => Expr::Piece(
            branches
                .iter()
                .map(|(condition, value)| {
                    Ok((
                        condition
                            .as_ref()
                            .map(|x| substitute(x, replacements, bound))
                            .transpose()?,
                        substitute(value, replacements, bound)?,
                    ))
                })
                .collect::<Result<_, String>>()?,
        ),
        Expr::CompareChain(values, ops) => Expr::CompareChain(
            values
                .iter()
                .map(|x| substitute(x, replacements, bound))
                .collect::<Result<_, _>>()?,
            ops.clone(),
        ),
        Expr::Num(_) | Expr::Bool(_) | Expr::Var(_) => ast.clone(),
    })
}

fn simplify(expr: Expr) -> Expr {
    let expr = match expr {
        Expr::Unary(op, x) => Expr::Unary(op, Box::new(simplify(*x))),
        Expr::Binary(op, a, b) => {
            Expr::Binary(op.clone(), Box::new(simplify(*a)), Box::new(simplify(*b)))
        }
        Expr::Call(name, args) => Expr::Call(name, args.into_iter().map(simplify).collect()),
        Expr::Piece(branches) => Expr::Piece(
            branches
                .into_iter()
                .map(|(c, v)| (c.map(simplify), simplify(v)))
                .collect(),
        ),
        other => other,
    };
    match expr {
        Expr::Unary(TokenKind::Plus, x) => *x,
        Expr::Unary(TokenKind::Minus, x) => match *x {
            Expr::Num(x) => n(-x),
            other => unary(TokenKind::Minus, other),
        },
        Expr::Binary(op, a, b) => {
            let (left, right) = (*a, *b);
            if let (Expr::Num(x), Expr::Num(y)) = (&left, &right) {
                let value = match op {
                    TokenKind::Plus => Some(x + y),
                    TokenKind::Minus => Some(x - y),
                    TokenKind::Star => Some(x * y),
                    TokenKind::Slash if *y != 0.0 => Some(x / y),
                    TokenKind::Caret => Some(x.powf(*y)),
                    _ => None,
                };
                if let Some(value) = value.filter(|v| v.is_finite()) {
                    return n(value);
                }
            }
            match op {
                TokenKind::Plus if is_zero(&left) => right,
                TokenKind::Plus if is_zero(&right) => left,
                TokenKind::Minus if is_zero(&right) => left,
                TokenKind::Star if is_zero(&left) || is_zero(&right) => n(0.0),
                TokenKind::Star if is_one(&left) => right,
                TokenKind::Star if is_one(&right) => left,
                TokenKind::Slash if is_zero(&left) => n(0.0),
                TokenKind::Slash if is_one(&right) => left,
                TokenKind::Caret if is_zero(&right) => n(1.0),
                TokenKind::Caret if is_one(&right) => left,
                _ => bin(op, left, right),
            }
        }
        other => other,
    }
}

fn ast_node_count(expr: &Expr) -> usize {
    1 + match expr {
        Expr::Unary(_, x) | Expr::Factorial(x) | Expr::Projection(x, _) => ast_node_count(x),
        Expr::Binary(_, a, b) | Expr::Point(a, b) | Expr::Index(a, b) => {
            ast_node_count(a) + ast_node_count(b)
        }
        Expr::Slice(start, end) => {
            start.as_ref().map_or(0, |x| ast_node_count(x))
                + end.as_ref().map_or(0, |x| ast_node_count(x))
        }
        Expr::MatrixIndex(base, rows, cols) => {
            ast_node_count(base)
                + rows.as_ref().map_or(0, |x| ast_node_count(x))
                + cols.as_ref().map_or(0, |x| ast_node_count(x))
        }
        Expr::Call(_, args) | Expr::List(args) => args.iter().map(ast_node_count).sum(),
        Expr::MethodCall(x, _, args) => {
            ast_node_count(x) + args.iter().map(ast_node_count).sum::<usize>()
        }
        Expr::Comprehension(bindings, body) | Expr::With(body, bindings) => {
            ast_node_count(body)
                + bindings
                    .iter()
                    .map(|(_, x)| ast_node_count(x))
                    .sum::<usize>()
        }
        Expr::Sequence(a, b, c) => {
            ast_node_count(a) + b.as_ref().map_or(0, |x| ast_node_count(x)) + ast_node_count(c)
        }
        Expr::Piece(branches) => branches
            .iter()
            .map(|(condition, value)| {
                condition.as_ref().map_or(0, ast_node_count) + ast_node_count(value)
            })
            .sum(),
        Expr::CompareChain(values, _) => values.iter().map(ast_node_count).sum(),
        Expr::Num(_) | Expr::Bool(_) | Expr::Var(_) => 0,
    }
}

pub(super) fn format_expression(expr: &Expr) -> Result<String, String> {
    Ok(match expr {
        // A negative number is parenthesized so `(-2)^y` is not read as `-(2^y)`.
        Expr::Num(value) if value.is_finite() && value.is_sign_negative() => {
            format!("({value:?})")
        }
        Expr::Num(value) if value.is_finite() => format!("{value:?}"),
        Expr::Num(_) => return Err("cannot format a non-finite number".into()),
        Expr::Bool(value) => value.to_string(),
        Expr::Var(name) => name.clone(),
        Expr::Unary(TokenKind::Plus, x) => format!("(+{})", format_expression(x)?),
        Expr::Unary(TokenKind::Minus, x) => format!("(-{})", format_expression(x)?),
        Expr::Unary(TokenKind::Bang, x) => format!("(!{})", format_expression(x)?),
        Expr::Unary(_, _) => return Err("cannot format unsupported unary operator".into()),
        Expr::Binary(op, a, b) => format!(
            "({}{}{})",
            format_expression(a)?,
            format_operator(op)?,
            format_expression(b)?
        ),
        Expr::Call(name, args) => format!(
            "{}({})",
            name,
            args.iter()
                .map(format_expression)
                .collect::<Result<Vec<_>, _>>()?
                .join(",")
        ),
        Expr::List(xs) => format!(
            "[{}]",
            xs.iter()
                .map(format_expression)
                .collect::<Result<Vec<_>, _>>()?
                .join(",")
        ),
        Expr::Point(x, y) => format!("({},{})", format_expression(x)?, format_expression(y)?),
        Expr::Projection(x, p) => format!("({}).{}", format_expression(x)?, p),
        Expr::MethodCall(x, p, args) => format!(
            "({}).{}({})",
            format_expression(x)?,
            p,
            args.iter()
                .map(format_expression)
                .collect::<Result<Vec<_>, _>>()?
                .join(",")
        ),
        Expr::Comprehension(_, _) => return Err("cannot format comprehension expressions".into()),
        Expr::Sequence(start, step, end) => {
            if let Some(step) = step {
                format!(
                    "[{},{}...{}]",
                    format_expression(start)?,
                    format_expression(step)?,
                    format_expression(end)?
                )
            } else {
                format!(
                    "[{}...{}]",
                    format_expression(start)?,
                    format_expression(end)?
                )
            }
        }
        Expr::With(body, bindings) => format!(
            "{} with {}",
            format_expression(body)?,
            bindings
                .iter()
                .map(|(n, v)| Ok(format!("{}={}", n, format_expression(v)?)))
                .collect::<Result<Vec<_>, String>>()?
                .join(",")
        ),
        Expr::Factorial(x) => format!("({})!", format_expression(x)?),
        Expr::Index(a, b) => format!("{}[{}]", format_expression(a)?, format_expression(b)?),
        Expr::Slice(start, end) => format!(
            "{}:{}",
            start
                .as_ref()
                .map_or(Ok(String::new()), |x| format_expression(x))?,
            end.as_ref()
                .map_or(Ok(String::new()), |x| format_expression(x))?
        ),
        Expr::MatrixIndex(base, rows, cols) => format!(
            "{}[{},{}]",
            format_expression(base)?,
            rows.as_ref()
                .map_or(Ok(String::new()), |x| format_expression(x))?,
            cols.as_ref()
                .map_or(Ok(String::new()), |x| format_expression(x))?
        ),
        Expr::Piece(branches) => format!(
            "{{{}}}",
            branches
                .iter()
                .map(|(condition, value)| if let Some(condition) = condition {
                    Ok(format!(
                        "{}:{}",
                        format_expression(condition)?,
                        format_expression(value)?
                    ))
                } else {
                    format_expression(value)
                })
                .collect::<Result<Vec<_>, String>>()?
                .join(",")
        ),
        Expr::CompareChain(values, ops) => {
            if values.len() != ops.len() + 1 {
                return Err("malformed comparison chain".into());
            }
            let mut parts = Vec::with_capacity(values.len());
            parts.push(format_expression(&values[0])?);
            for (op, value) in ops.iter().zip(&values[1..]) {
                parts.push(format!(
                    "{}{}",
                    format_operator(op)?,
                    format_expression(value)?
                ));
            }
            parts.join("")
        }
    })
}

fn format_operator(op: &TokenKind) -> Result<&'static str, String> {
    Ok(match op {
        TokenKind::Plus => "+",
        TokenKind::Minus => "-",
        TokenKind::Star => "*",
        TokenKind::Slash => "/",
        TokenKind::Percent => "%",
        TokenKind::Caret => "^",
        TokenKind::Eq => "=",
        TokenKind::EqEq => "==",
        TokenKind::Ne => "!=",
        TokenKind::Lt => "<",
        TokenKind::Le => "<=",
        TokenKind::Gt => ">",
        TokenKind::Ge => ">=",
        TokenKind::And => " and ",
        TokenKind::Or => " or ",
        _ => return Err("cannot format unsupported operator".into()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::expression::{Context, FunctionDef, Value, compile};

    fn differentiated(source: &str, variable: &str, order: usize) -> (String, Expr) {
        let ast = compile(source).unwrap();
        let result = differentiate(&ast.ast, variable, &Context::default(), order).unwrap();
        (format_expression(&result).unwrap(), result)
    }

    #[test]
    fn max_and_min_differentiate_as_piecewise() {
        for (source, x, expected) in [
            ("max(x,1)", 2.0, 1.0),
            ("max(x,1)", 0.0, 0.0),
            ("min(x,1)", 0.0, 1.0),
            ("min(x,1)", 2.0, 0.0),
        ] {
            let (derivative, _) = differentiated(source, "x", 1);
            let compiled = compile(&derivative).unwrap();
            let mut context = Context::default();
            context.variables.insert("x".into(), Value::Number(x));
            assert_eq!(
                compiled.evaluate(&context).unwrap().as_number().unwrap(),
                expected,
                "{source} at {x}"
            );
        }
    }

    #[test]
    fn cubic_third_derivative_simplifies_to_six() {
        let (source, ast) = differentiated("x^3", "x", 3);
        assert_eq!(source, "6.0");
        let compiled = compile(&source).unwrap();
        assert_eq!(
            compiled
                .evaluate(&Context::default())
                .unwrap()
                .as_number()
                .unwrap(),
            6.0
        );
        assert!(matches!(&ast, Expr::Num(value) if *value == 6.0));
    }

    #[test]
    fn product_chain_and_piecewise_rules_evaluate() {
        let samples: [(&str, f64, f64); 4] = [
            ("x*sin(x)", 0.7, 0.7 * 0.7f64.cos() + 0.7f64.sin()),
            ("sin(x^2)", 0.7, 2.0 * 0.7 * (0.7f64 * 0.7).cos()),
            (
                "sqrt(x^2+1)",
                0.7f64,
                0.7f64 / (0.7f64 * 0.7f64 + 1.0f64).sqrt(),
            ),
            (
                "cbrt(x^2+1)",
                0.7f64,
                2.0f64 * 0.7f64 / (3.0f64 * (0.7f64 * 0.7f64 + 1.0f64).cbrt().powi(2)),
            ),
        ];
        for (source, x, expected) in samples {
            let (derivative, _) = differentiated(source, "x", 1);
            let compiled = compile(&derivative).unwrap();
            let mut context = Context::default();
            context.variables.insert("x".into(), Value::Number(x));
            let actual = compiled.evaluate(&context).unwrap().as_number().unwrap();
            assert!(
                (actual - expected).abs() < 1e-10,
                "{derivative}: {actual} != {expected}"
            );
        }
        let (piecewise, _) = differentiated("{x<0:-x,x^2}", "x", 1);
        assert!(piecewise.starts_with('{'));
        let compiled = compile(&piecewise).unwrap();
        for (x, expected) in [(-1.0, -1.0), (1.0, 2.0)] {
            let context = Context {
                variables: crate::expression::Variables::from([("x".into(), Value::Number(x))]),
                ..Context::default()
            };
            assert_eq!(
                compiled.evaluate(&context).unwrap().as_number().unwrap(),
                expected
            );
        }
    }

    #[test]
    fn derivative_rules_preserve_jumps_source_domains_and_removable_limits() {
        for source in [
            "floor(x)", "ceil(x)", "round(x)", "trunc(x)", "sign(x)", "mod(x,2)",
        ] {
            let derivative =
                super::super::differentiate(source, "x", 1, &Context::default()).unwrap();
            let x = match source {
                "round(x)" => 0.5,
                "sign(x)" => 0.0,
                "mod(x,2)" => 4.0,
                _ => 1.0,
            };
            let at = Context {
                variables: crate::expression::Variables::from([("x".into(), Value::Number(x))]),
                ..Context::default()
            };
            assert!(
                matches!(
                    super::super::evaluate(&derivative, &at),
                    Ok(Value::Undefined) | Err(_)
                ),
                "{source}"
            );
        }
        for source in ["0/x", "ln(x)-ln(x)"] {
            let derivative =
                super::super::differentiate(source, "x", 1, &Context::default()).unwrap();
            let at = Context {
                variables: crate::expression::Variables::from([(
                    "x".into(),
                    Value::Number(if source == "0/x" { 0.0 } else { -1.0 }),
                )]),
                ..Context::default()
            };
            assert_eq!(
                super::super::evaluate(&derivative, &at).unwrap(),
                Value::Undefined,
                "{source}"
            );
        }
        let zero = Context {
            variables: crate::expression::Variables::from([("x".into(), Value::Number(0.0))]),
            ..Context::default()
        };
        let trunc_at_zero =
            super::super::differentiate("trunc(x)", "x", 1, &Context::default()).unwrap();
        assert_eq!(
            super::super::evaluate(&trunc_at_zero, &zero).unwrap(),
            Value::Number(1.0)
        );
        let abs_square =
            super::super::differentiate("abs(x^2)", "x", 1, &Context::default()).unwrap();
        assert_eq!(
            super::super::evaluate(&abs_square, &zero).unwrap(),
            Value::Number(0.0)
        );
        let sqrt_fourth =
            super::super::differentiate("sqrt(x^4)", "x", 1, &Context::default()).unwrap();
        assert_eq!(
            super::super::evaluate(&sqrt_fourth, &zero).unwrap(),
            Value::Number(0.0)
        );
        let sqrt_square =
            super::super::differentiate("sqrt(x^2)", "x", 1, &Context::default()).unwrap();
        assert_eq!(
            super::super::evaluate(&sqrt_square, &zero).unwrap(),
            Value::Undefined
        );
        let sqrt_cube =
            super::super::differentiate("sqrt(x^3)", "x", 1, &Context::default()).unwrap();
        assert_eq!(
            super::super::evaluate(&sqrt_cube, &zero).unwrap(),
            Value::Undefined
        );
        // Between wraps, mod(a, b) has a's slope less floor(a/b) times b's.
        for (source, x, slope) in [
            ("mod(x^2,3)", 1.2, 2.4),
            ("mod(5,x)", 2.2, -2.0),
            ("floor(mod(2x,2))", 0.7, 0.0),
        ] {
            let derivative =
                super::super::differentiate(source, "x", 1, &Context::default()).unwrap();
            let at = Context {
                variables: crate::expression::Variables::from([("x".into(), Value::Number(x))]),
                ..Context::default()
            };
            let value = super::super::evaluate(&derivative, &at).unwrap();
            assert!(
                matches!(value, Value::Number(v) if (v - slope).abs() < 1e-12),
                "{source}: {value:?}"
            );
        }
    }

    #[test]
    fn angle_mode_is_reflected_in_trig_derivatives() {
        let source = super::super::differentiate(
            "sin(x)",
            "x",
            1,
            &Context {
                angle_mode: AngleMode::Degrees,
                ..Context::default()
            },
        )
        .unwrap();
        let context = Context {
            angle_mode: AngleMode::Degrees,
            variables: crate::expression::Variables::from([("x".into(), Value::Number(30.0))]),
            ..Context::default()
        };
        let actual = super::super::evaluate(&source, &context)
            .unwrap()
            .as_number()
            .unwrap();
        let expected = std::f64::consts::PI / 180.0 * (std::f64::consts::PI / 6.0).cos();
        assert!((actual - expected).abs() < 1e-12);
    }

    #[test]
    fn complex_derivatives_follow_wirtinger_rules() {
        let context = Context {
            complex_mode: true,
            variables: crate::expression::Variables::from([("z".into(), Value::Complex(3.0, 4.0))]),
            ..Context::default()
        };
        let derivative = super::super::differentiate("abs(z)", "z", 1, &context).unwrap();
        let Value::Complex(real, imaginary) =
            super::super::evaluate(&derivative, &context).unwrap()
        else {
            panic!("expected a complex Wirtinger derivative")
        };
        assert!((real - 0.3).abs() < 1e-12);
        assert!((imaginary + 0.4).abs() < 1e-12);

        let conjugate = super::super::differentiate("conj(z)", "z", 1, &context).unwrap();
        assert_eq!(
            super::super::evaluate(&conjugate, &context).unwrap(),
            Value::Number(0.0)
        );
        let real_part = super::super::differentiate("real(z)", "z", 1, &context).unwrap();
        assert_eq!(
            super::super::evaluate(&real_part, &context).unwrap(),
            Value::Number(0.5)
        );
        let imaginary_part = super::super::differentiate("imag(z)", "z", 1, &context).unwrap();
        assert_eq!(
            super::super::evaluate(&imaginary_part, &context).unwrap(),
            Value::Complex(0.0, -0.5)
        );

        let at_zero = Context {
            variables: crate::expression::Variables::from([("z".into(), Value::Complex(0.0, 0.0))]),
            ..context
        };
        assert_eq!(
            super::super::evaluate(&derivative, &at_zero).unwrap(),
            Value::Undefined
        );
    }

    #[test]
    fn user_function_substitution_handles_multiple_parameters() {
        let mut context = Context::default();
        context.functions.insert(
            "f".into(),
            FunctionDef {
                parameters: vec!["a".into(), "b".into()],
                body: "a*b".into(),
            },
        );
        let ast = compile("f(x^2,sin(x))").unwrap();
        let derivative = differentiate(&ast.ast, "x", &context, 1).unwrap();
        let source = format_expression(&derivative).unwrap();
        let compiled = compile(&source).unwrap();
        let mut vars = HashMap::new();
        vars.insert("x".into(), super::super::Value::Number(0.5));
        let actual = compiled
            .evaluate(&Context {
                variables: vars.into(),
                ..context.clone()
            })
            .unwrap()
            .as_number()
            .unwrap();
        let expected = 2.0 * 0.5 * 0.5f64.sin() + 0.5f64.powi(2) * 0.5f64.cos();
        assert!((actual - expected).abs() < 1e-10);

        let nested = compile("f(f(x,1),x)").unwrap();
        let nested_derivative = differentiate(&nested.ast, "x", &context, 1).unwrap();
        let nested_source = format_expression(&nested_derivative).unwrap();
        let nested_context = Context {
            variables: crate::expression::Variables::from([("x".into(), Value::Number(0.5))]),
            ..context.clone()
        };
        let value = super::super::evaluate(&nested_source, &nested_context)
            .unwrap()
            .as_number()
            .unwrap();
        assert!((value - 1.0).abs() < 1e-10, "{nested_source}: {value}");
    }

    #[test]
    fn order_and_recursive_expansion_are_bounded() {
        let ast = compile("x").unwrap();
        assert!(differentiate(&ast.ast, "x", &Context::default(), 7).is_err());
        let mut context = Context::default();
        context.functions.insert(
            "f".into(),
            FunctionDef {
                parameters: vec!["x".into()],
                body: "f(x)".into(),
            },
        );
        let ast = compile("f(x)").unwrap();
        assert!(
            differentiate(&ast.ast, "x", &context, 1)
                .unwrap_err()
                .contains("recursive function")
        );
    }
}
