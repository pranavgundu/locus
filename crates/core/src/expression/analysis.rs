use super::Expr;

pub(super) fn collect_dependencies(
    e: &Expr,
    bound: &mut Vec<String>,
    out: &mut std::collections::HashSet<String>,
) {
    match e {
        Expr::Var(name) => {
            if !bound.iter().any(|x| x == name)
                && !matches!(
                    name.as_str(),
                    "pi" | "e" | "tau" | "infinity" | "infty" | "true" | "false" | "__degree"
                )
            {
                out.insert(name.clone());
            }
        }
        Expr::Num(_) | Expr::Bool(_) => {}
        Expr::Unary(_, x) | Expr::Factorial(x) => collect_dependencies(x, bound, out),
        Expr::Binary(_, a, b) | Expr::Point(a, b) | Expr::Index(a, b) => {
            collect_dependencies(a, bound, out);
            collect_dependencies(b, bound, out);
        }
        Expr::Slice(start, end) => {
            if let Some(value) = start {
                collect_dependencies(value, bound, out);
            }
            if let Some(value) = end {
                collect_dependencies(value, bound, out);
            }
        }
        Expr::MatrixIndex(base, rows, cols) => {
            collect_dependencies(base, bound, out);
            if let Some(value) = rows {
                collect_dependencies(value, bound, out);
            }
            if let Some(value) = cols {
                collect_dependencies(value, bound, out);
            }
        }
        Expr::Projection(x, _) => collect_dependencies(x, bound, out),
        Expr::MethodCall(x, _, args) => {
            collect_dependencies(x, bound, out);
            for a in args {
                collect_dependencies(a, bound, out);
            }
        }
        // The first argument of `derivative_at` (and of `iterate`, `odesolve`, `odepath`) names a
        // function, not a variable.
        Expr::Call(name, args)
            if matches!(name.as_str(), "derivative_at" | "iterate" | "odesolve" | "odepath") =>
        {
            for arg in args.iter().skip(1) {
                collect_dependencies(arg, bound, out);
            }
        }
        Expr::Call(name, args) => {
            for (i, arg) in args.iter().enumerate() {
                let local_binder = matches!(
                    name.as_str(),
                    "sum"
                        | "total"
                        | "prod"
                        | "product"
                        | "nsolve"
                        | "minimize"
                        | "maximize"
                        | "limit"
                        | "integral"
                        | "integrate"
                        | "antiderivative"
                        | "indefinite_integral"
                        | "speed"
                        | "speed_at"
                        | "parametricarea"
                        | "arclength"
                ) && i == 0
                    && args.get(1).is_some_and(|x| matches!(x, Expr::Var(_)));
                if local_binder {
                    if let Expr::Var(v) = &args[1] {
                        bound.push(v.clone());
                    }
                    collect_dependencies(arg, bound, out);
                    if local_binder {
                        bound.pop();
                    }
                } else if matches!(
                    name.as_str(),
                    "sum"
                        | "total"
                        | "prod"
                        | "product"
                        | "nsolve"
                        | "minimize"
                        | "maximize"
                        | "limit"
                        | "integral"
                        | "integrate"
                        | "antiderivative"
                        | "indefinite_integral"
                        | "speed"
                        | "speed_at"
                        | "parametricarea"
                        | "arclength"
                ) && i == 1
                {
                } else {
                    collect_dependencies(arg, bound, out);
                }
            }
        }
        Expr::List(xs) => {
            for x in xs {
                collect_dependencies(x, bound, out);
            }
        }
        Expr::Comprehension(bindings, body) => {
            let initial = bound.len();
            for (name, source) in bindings {
                collect_dependencies(source, bound, out);
                bound.push(name.clone());
            }
            collect_dependencies(body, bound, out);
            bound.truncate(initial);
        }
        Expr::With(body, bindings) => {
            for (_, value) in bindings {
                collect_dependencies(value, bound, out);
            }
            let initial = bound.len();
            for (name, _) in bindings {
                bound.push(name.clone());
            }
            collect_dependencies(body, bound, out);
            bound.truncate(initial);
        }
        Expr::Sequence(start, step, end) => {
            collect_dependencies(start, bound, out);
            if let Some(x) = step {
                collect_dependencies(x, bound, out);
            }
            collect_dependencies(end, bound, out);
        }
        Expr::Piece(branches) => {
            for (condition, value) in branches {
                if let Some(c) = condition {
                    collect_dependencies(c, bound, out);
                }
                collect_dependencies(value, bound, out);
            }
        }
        Expr::CompareChain(xs, _) => {
            for x in xs {
                collect_dependencies(x, bound, out);
            }
        }
    }
}
pub(super) fn collect_function_calls(e: &Expr, out: &mut std::collections::HashSet<String>) {
    match e {
        Expr::Call(name, args) => {
            out.insert(name.clone());
            // `f'(x)` becomes `derivative_at(f, x, 1)`: it calls `f`, so it needs
            // everything `f` reads.
            if name == "derivative_at"
                && let Some(Expr::Var(function)) = args.first()
            {
                out.insert(function.clone());
            }
            for x in args {
                collect_function_calls(x, out);
            }
        }
        Expr::MethodCall(x, _, args) => {
            collect_function_calls(x, out);
            for x in args {
                collect_function_calls(x, out);
            }
        }
        Expr::Unary(_, x) | Expr::Factorial(x) | Expr::Projection(x, _) => {
            collect_function_calls(x, out)
        }
        Expr::Binary(_, a, b) | Expr::Point(a, b) | Expr::Index(a, b) => {
            collect_function_calls(a, out);
            collect_function_calls(b, out);
        }
        Expr::Slice(start, end) => {
            if let Some(value) = start {
                collect_function_calls(value, out);
            }
            if let Some(value) = end {
                collect_function_calls(value, out);
            }
        }
        Expr::MatrixIndex(base, rows, cols) => {
            collect_function_calls(base, out);
            if let Some(value) = rows {
                collect_function_calls(value, out);
            }
            if let Some(value) = cols {
                collect_function_calls(value, out);
            }
        }
        Expr::List(xs) => {
            for x in xs {
                collect_function_calls(x, out);
            }
        }
        Expr::Comprehension(bindings, body) => {
            for (_, x) in bindings {
                collect_function_calls(x, out);
            }
            collect_function_calls(body, out);
        }
        Expr::With(body, bindings) => {
            collect_function_calls(body, out);
            for (_, x) in bindings {
                collect_function_calls(x, out);
            }
        }
        Expr::Sequence(a, b, c) => {
            collect_function_calls(a, out);
            if let Some(x) = b {
                collect_function_calls(x, out);
            }
            collect_function_calls(c, out);
        }
        Expr::Piece(branches) => {
            for (a, b) in branches {
                if let Some(x) = a {
                    collect_function_calls(x, out);
                }
                collect_function_calls(b, out);
            }
        }
        Expr::CompareChain(xs, _) => {
            for x in xs {
                collect_function_calls(x, out);
            }
        }
        Expr::Var(_) | Expr::Num(_) | Expr::Bool(_) => {}
    }
}
pub(super) fn collect_call_names(ast: &Expr) -> std::collections::HashSet<String> {
    let mut names = std::collections::HashSet::new();
    collect_function_calls(ast, &mut names);
    names
}
