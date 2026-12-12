//! Coordinate-aware curve operations, shared by graphing and calculus.
use super::{Context, Expr, TokenKind, compile, differentiation};

fn call(name: &str, args: Vec<Expr>) -> Expr {
    Expr::Call(name.into(), args)
}
fn binary(op: TokenKind, a: Expr, b: Expr) -> Expr {
    Expr::Binary(op, Box::new(a), Box::new(b))
}
fn mul(a: Expr, b: Expr) -> Expr {
    binary(TokenKind::Star, a, b)
}
fn square(a: Expr) -> Expr {
    binary(TokenKind::Caret, a, Expr::Num(2.0))
}
fn projections(expr: &Expr, count: usize) -> Vec<Expr> {
    ["x", "y", "z"][..count]
        .iter()
        .map(|axis| Expr::Projection(Box::new(expr.clone()), (*axis).into()))
        .collect()
}

pub(super) fn is_operation(name: &str) -> bool {
    matches!(
        name,
        "polar" | "polarcoords" | "parametricslope" | "parametricarea" | "arclength"
    )
}

/// Extract coordinates structurally, including functions whose domains exclude
/// all the usual numerical probe points. Never infer a return type by sampling.
pub(super) fn components(expr: &Expr, context: &Context, depth: usize) -> Option<Vec<Expr>> {
    if depth > 16 {
        return None;
    }
    let recurse = |e| components(e, context, depth + 1);
    match expr {
        Expr::Point(x, y) => Some(vec![(**x).clone(), (**y).clone()]),
        Expr::Call(name, args) if name == "point3" && args.len() == 3 => Some(args.clone()),
        Expr::Call(name, args) if name == "polar" && args.len() == 2 => Some(vec![
            mul(args[0].clone(), call("cos", vec![args[1].clone()])),
            mul(args[0].clone(), call("sin", vec![args[1].clone()])),
        ]),
        Expr::Call(name, args) if name == "restrict" && args.len() == 2 => Some(
            recurse(&args[0])?
                .into_iter()
                .map(|c| call("restrict", vec![c, args[1].clone()]))
                .collect(),
        ),
        Expr::Call(name, args)
            if matches!(name.as_str(), "derivative" | "diff") && args.len() == 2 =>
        {
            Some(
                recurse(&args[0])?
                    .into_iter()
                    .map(|c| call(name, vec![c, args[1].clone()]))
                    .collect(),
            )
        }
        Expr::Call(name, args)
            if matches!(name.as_str(), "integral" | "integrate") && args.len() == 4 =>
        {
            Some(
                recurse(&args[0])?
                    .into_iter()
                    .map(|c| {
                        call(
                            name,
                            vec![c, args[1].clone(), args[2].clone(), args[3].clone()],
                        )
                    })
                    .collect(),
            )
        }
        Expr::Call(name, args) if name == "derivative_at" && args.len() >= 3 => {
            let Expr::Var(function_name) = &args[0] else {
                return None;
            };
            let function = context.functions.get(function_name)?;
            let Expr::Num(order) = args.last()? else {
                return None;
            };
            if function.parameters.len() != args.len() - 2
                || function.parameters.is_empty()
                || order.fract() != 0.0
                || !(1.0..=6.0).contains(order)
            {
                return None;
            }
            let body = compile(&function.body).ok()?;
            let coordinates = recurse(&body.ast)?;
            Some(projections(expr, coordinates.len()))
        }
        Expr::Call(name, args) => {
            let function = context.functions.get(name)?;
            if function.parameters.len() != args.len() {
                return None;
            }
            let body = compile(&function.body).ok()?;
            let coordinates = recurse(&body.ast)?;
            // Keep function calls intact: textual substitution would capture
            // parameters inside integrals, comprehensions and local bindings.
            Some(projections(expr, coordinates.len()))
        }
        Expr::Unary(op @ (TokenKind::Plus | TokenKind::Minus), body) => Some(
            recurse(body)?
                .into_iter()
                .map(|c| Expr::Unary(op.clone(), Box::new(c)))
                .collect(),
        ),
        Expr::Binary(
            op @ (TokenKind::Plus | TokenKind::Minus | TokenKind::Star | TokenKind::Slash),
            a,
            b,
        ) => match (recurse(a), recurse(b)) {
            (Some(a), Some(b))
                if a.len() == b.len() && matches!(op, TokenKind::Plus | TokenKind::Minus) =>
            {
                Some(
                    a.into_iter()
                        .zip(b)
                        .map(|(a, b)| binary(op.clone(), a, b))
                        .collect(),
                )
            }
            (Some(a), None) if matches!(op, TokenKind::Star | TokenKind::Slash) => Some(
                a.into_iter()
                    .map(|a| binary(op.clone(), a, (**b).clone()))
                    .collect(),
            ),
            (None, Some(b)) if matches!(op, TokenKind::Star) => Some(
                b.into_iter()
                    .map(|b| binary(op.clone(), (**a).clone(), b))
                    .collect(),
            ),
            _ => None,
        },
        Expr::With(body, bindings) => Some(
            recurse(body)?
                .into_iter()
                .map(|c| Expr::With(Box::new(c), bindings.clone()))
                .collect(),
        ),
        Expr::Piece(branches) => {
            let values: Vec<_> = branches
                .iter()
                .map(|(_, value)| recurse(value))
                .collect::<Option<_>>()?;
            let count = values.first()?.len();
            if values.iter().any(|v| v.len() != count) {
                return None;
            }
            Some(
                (0..count)
                    .map(|i| {
                        Expr::Piece(
                            branches
                                .iter()
                                .zip(&values)
                                .map(|((condition, _), values)| {
                                    (condition.clone(), values[i].clone())
                                })
                                .collect(),
                        )
                    })
                    .collect(),
            )
        }
        _ => None,
    }
}

pub(crate) fn coordinate_sources(source: &str, context: &Context) -> Option<Vec<String>> {
    let expression = compile(source).ok()?;
    components(&expression.ast, context, 0)?
        .iter()
        .map(|c| differentiation::format_expression(c).ok())
        .collect()
}

/// Lower convenience operations to the existing derivative/integral engine so
/// angle modes, restrictions, integration budgets and errors stay consistent.
pub(super) fn expand(name: &str, args: &[Expr], context: &Context) -> Result<Expr, String> {
    let arity = match name {
        "polarcoords" => 1,
        "polar" | "parametricslope" => 2,
        _ => 4,
    };
    if args.len() != arity {
        return Err(format!("{name} expects {arity} arguments"));
    }
    if name == "polar" {
        let coords = components(&call(name, args.to_vec()), context, 0).unwrap();
        return Ok(Expr::Point(
            Box::new(coords[0].clone()),
            Box::new(coords[1].clone()),
        ));
    }
    if name == "polarcoords" {
        let coords = components(&args[0], context, 0).ok_or("polarcoords expects a 2D point")?;
        if coords.len() != 2 {
            return Err("polarcoords expects a 2D point".into());
        }
        return Ok(Expr::Point(
            Box::new(call(
                "sqrt",
                vec![binary(
                    TokenKind::Plus,
                    square(coords[0].clone()),
                    square(coords[1].clone()),
                )],
            )),
            Box::new(call("atan2", vec![coords[1].clone(), coords[0].clone()])),
        ));
    }
    let Expr::Var(_) = &args[1] else {
        return Err(format!("{name} parameter must be an identifier"));
    };
    let derivative = |c| call("derivative", vec![c, args[1].clone()]);
    let integral = |body| {
        call(
            "integral",
            vec![body, args[1].clone(), args[2].clone(), args[3].clone()],
        )
    };
    let coords = components(&args[0], context, 0)
        .ok_or_else(|| format!("{name} expects a point-valued path"))?;
    if name == "arclength" {
        let speed_squared = coords
            .into_iter()
            .map(|c| square(derivative(c)))
            .reduce(|a, b| binary(TokenKind::Plus, a, b))
            .unwrap();
        // Length is independent of the direction of traversal.
        return Ok(call(
            "abs",
            vec![integral(call("sqrt", vec![speed_squared]))],
        ));
    }
    if coords.len() != 2 {
        return Err(format!("{name} expects a 2D path"));
    }
    let dx = derivative(coords[0].clone());
    let dy = derivative(coords[1].clone());
    Ok(if name == "parametricarea" {
        // Signed area under the path: integral y dx, not enclosed area.
        integral(mul(coords[1].clone(), dx))
    } else {
        binary(TokenKind::Slash, dy, dx)
    })
}
