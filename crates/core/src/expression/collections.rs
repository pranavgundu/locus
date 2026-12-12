use super::{
    Context, EvaluationState, Expr, MAX_LIST_ITEMS, MAX_VALUE_ITEMS, TokenKind, Value,
    append_value_seed, binary, eval, truth, value_size,
};
use std::collections::HashMap;

pub(super) fn eval_list_piecewise(
    mask: Vec<Value>,
    value: &Expr,
    rest: &[(Option<Expr>, Expr)],
    c: &Context,
    d: usize,
    budget: &mut EvaluationState,
) -> Result<Value, String> {
    let mut branches = vec![(Some(Value::List(mask)), eval(value, c, d + 1, budget)?)];
    for (cond, val) in rest {
        let cond = cond
            .as_ref()
            .map(|x| eval(x, c, d + 1, budget))
            .transpose()?;
        branches.push((cond, eval(val, c, d + 1, budget)?));
    }
    let len = branches
        .iter()
        .flat_map(|(cond, val)| [cond.as_ref(), Some(val)])
        .filter_map(|v| match v {
            Some(Value::List(xs)) => Some(xs.len()),
            _ => None,
        })
        .min()
        .unwrap_or(0);
    let pick = |value: &Value, i: usize| match value {
        Value::List(xs) => xs[i].clone(),
        scalar => scalar.clone(),
    };
    let mut output = Vec::with_capacity(len);
    for i in 0..len {
        let mut chosen = Value::Undefined;
        for (cond, val) in &branches {
            let matched = match cond.as_ref().map(|cond| pick(cond, i)) {
                None => true,
                Some(Value::Undefined) => false,
                Some(cond) => truth(&cond)?,
            };
            if matched {
                chosen = pick(val, i);
                break;
            }
        }
        output.push(chosen);
    }
    Ok(Value::List(output))
}

pub(super) fn nested_matrix(value: &Value) -> Option<crate::matrix::Matrix> {
    let Value::List(rows) = value else {
        return None;
    };
    let rows = rows
        .iter()
        .map(|row| match row {
            Value::List(items) => items.iter().map(|v| v.as_number().ok()).collect(),
            _ => None,
        })
        .collect::<Option<Vec<Vec<f64>>>>()?;
    crate::matrix::Matrix::new(rows).ok()
}

pub(super) fn compare_lists(values: &[Value], operators: &[TokenKind]) -> Result<Value, String> {
    let len = values
        .iter()
        .filter_map(|v| match v {
            Value::List(xs) => Some(xs.len()),
            _ => None,
        })
        .min()
        .unwrap_or(0);
    if len > MAX_LIST_ITEMS {
        return Err("list is too large".into());
    }
    let pick = |value: &Value, i: usize| match value {
        Value::List(xs) => xs[i].clone(),
        scalar => scalar.clone(),
    };
    (0..len)
        .map(|i| {
            let row: Vec<Value> = values.iter().map(|v| pick(v, i)).collect();
            if row.iter().any(|v| matches!(v, Value::List(_))) {
                return compare_lists(&row, operators);
            }
            for (operator, pair) in operators.iter().zip(row.windows(2)) {
                match binary(operator, pair[0].clone(), pair[1].clone())? {
                    Value::Undefined => return Ok(Value::Bool(false)),
                    result if !truth(&result)? => return Ok(Value::Bool(false)),
                    _ => {}
                }
            }
            Ok(Value::Bool(true))
        })
        .collect::<Result<Vec<_>, String>>()
        .map(Value::List)
}
pub(super) fn eval_for(
    bindings: &[(String, Expr)],
    body: &Expr,
    index: usize,
    context: &Context,
    depth: usize,
    budget: &mut EvaluationState,
) -> Result<Value, String> {
    if index == bindings.len() {
        return eval(body, context, depth, budget);
    }
    let (name, source) = &bindings[index];
    let values = match eval(source, context, depth, budget)? {
        Value::List(xs) => xs,
        _ => return Err(format!("comprehension source for '{name}' must be a list")),
    };
    if values.len() > MAX_LIST_ITEMS {
        return Err("comprehension source is too large".into());
    }
    let mut output = Vec::with_capacity(values.len());
    let mut size = 0usize;
    // One child for every item: its overlay holds just this loop's variable, which
    // each item rebinds, so no item copies the names of the enclosing scopes.
    let mut child = context.clone();
    for (position, value) in values.into_iter().enumerate() {
        child.variables.bind(name.clone(), value.clone());
        let path_value =
            crate::random::derive_seed(0, name, position as u64, &budget.call_path, &{
                let mut parts = Vec::new();
                append_value_seed(&value, &mut parts);
                parts
            });
        budget.call_path.push(path_value);
        budget
            .explicit_local_scopes
            .push(HashMap::from([(name.clone(), value)]));
        // Popped on every path: a failing item must not leave its binding visible to the
        // next item or to a caller that recovers from the error.
        let result = eval_for(bindings, body, index + 1, &child, depth + 1, budget);
        budget.explicit_local_scopes.pop();
        budget.call_path.pop();
        let result = result?;
        size = size.saturating_add(value_size(&result));
        if size > MAX_VALUE_ITEMS {
            return Err("comprehension result is too large".into());
        }
        // Several bindings give one flat list over every combination, as in
        // Desmos: `[(a,b) for a=[1...5], b=[1...5]]` is 25 points, not 5 lists.
        match result {
            Value::List(items) if index + 1 < bindings.len() => output.extend(items),
            result => output.push(result),
        }
    }
    Ok(Value::List(output))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::expression::compile;

    #[test]
    fn a_failing_comprehension_item_leaves_no_scope_behind() {
        let ast = compile("[nosuchfunction(k) for k=[1,2,3]]").unwrap();
        let Expr::Comprehension(bindings, body) = &ast.ast else {
            panic!("not a comprehension")
        };
        let context = Context::default();
        let mut budget = EvaluationState::new(0);
        let result = eval_for(bindings, body, 0, &context, 0, &mut budget);
        assert!(result.is_err());
        assert!(budget.explicit_local_scopes.is_empty());
        assert!(budget.call_path.is_empty());
    }
}
