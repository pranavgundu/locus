//! Shadowing and nested scopes: parameters, comprehension variables, `with`
//! bindings and sums hide outer names only inside their own body, and a function
//! called from inside any of them sees the globals plus the lexical loop and `with`
//! variables, never another function's parameters. These cases are worked out by hand
//! (a differential corpus for the evaluator's context handling).
use locus_core::expression::{Context, FunctionDef, Value, evaluate};

fn context() -> Context {
    let mut c = Context::default();
    for (name, parameters, body) in [
        ("f", &["x"][..], "x+1"),
        ("g", &["x"], "x*2"),
        ("h", &["x"], "g(x+1)"),
        ("useK", &["x"], "x*k"),
        ("twoArg", &["x", "y"], "x-y"),
        ("pick", &["i"], "L[i]"),
    ] {
        c.functions.insert(
            name.into(),
            FunctionDef {
                parameters: parameters.iter().map(|p| p.to_string()).collect(),
                body: body.into(),
            },
        );
    }
    c.variables.insert("x".into(), Value::Number(100.0));
    c.variables.insert("k".into(), Value::Number(3.0));
    c.variables.insert("y".into(), Value::Number(7.0));
    c.variables.insert(
        "L".into(),
        Value::List([5.0, 6.0, 7.0].map(Value::Number).to_vec()),
    );
    c
}

fn numbers(values: &[f64]) -> Value {
    Value::List(values.iter().copied().map(Value::Number).collect())
}

#[test]
fn scope_corpus() {
    let cases: Vec<(&str, Value)> = vec![
        // A parameter hides the global of its name only inside the body.
        ("f(2)", Value::Number(3.0)),
        ("f(2)+x", Value::Number(103.0)),
        ("f(x)", Value::Number(101.0)),
        // A callee's parameter is its own, not the caller's.
        ("h(1)", Value::Number(4.0)),
        ("h(x)", Value::Number(202.0)),
        ("twoArg(y,x)", Value::Number(-93.0)),
        ("twoArg(x,y)", Value::Number(93.0)),
        // A comprehension variable hides a global and a parameter-named global alike.
        ("[x for x=[1,2,3]]", numbers(&[1.0, 2.0, 3.0])),
        ("[x+y for x=[1,2], y=[10,20]]", numbers(&[11.0, 12.0, 21.0, 22.0])),
        ("[f(x) for x=[1,2]]", numbers(&[2.0, 3.0])),
        ("[h(x) for x=[1,2]]", numbers(&[4.0, 6.0])),
        // Nested comprehensions: the inner variable hides the outer one of its name.
        ("[[x for x=[1,2]] for x=[10,20]]", Value::List(vec![numbers(&[1.0, 2.0]), numbers(&[1.0, 2.0])])),
        ("[[x+z for z=[1,2]] for x=[10,20]]", Value::List(vec![numbers(&[11.0, 12.0]), numbers(&[21.0, 22.0])])),
        // A function called inside a comprehension sees the loop variable of a name
        // it reads freely (`k`), and the global where there is none.
        ("[useK(2) for k=[1,5]]", numbers(&[2.0, 10.0])),
        ("[useK(2) for z=[1,5]]", numbers(&[6.0, 6.0])),
        // After a comprehension the global is intact.
        ("[x for x=[1,2]]+x*0", numbers(&[1.0, 2.0])),
        // `with` hides for its body only, and nests.
        ("x with x=1", Value::Number(1.0)),
        ("(x with x=1)+x", Value::Number(101.0)),
        ("(x+y with x=1) with y=2", Value::Number(3.0)),
        ("(x+y with x=1, y=2)", Value::Number(3.0)),
        ("useK(2) with k=10", Value::Number(20.0)),
        ("(f(x) with x=4)", Value::Number(5.0)),
        ("[x with x=y for y=[1,2]]", numbers(&[1.0, 2.0])),
        // A list element read through a function parameter named like a loop variable.
        ("[pick(i) for i=[1,2,3]]", numbers(&[5.0, 6.0, 7.0])),
        ("[L[i] for i=[3,1]]", numbers(&[7.0, 5.0])),
        ("pick(2)+L[1]", Value::Number(11.0)),
        // Sums bind their variable for the body only.
        ("sum(x,x,1,3)+x", Value::Number(106.0)),
        ("sum(f(x),x,1,3)", Value::Number(9.0)),
        ("sum(useK(1),k,1,3)", Value::Number(6.0)),
        // Reducers of a stored list, with and without a shadowing binding.
        ("total(L)", Value::Number(18.0)),
        ("length(L)", Value::Number(3.0)),
        ("mean(L)", Value::Number(6.0)),
        ("total([1,2] with L=[1,2])", Value::Number(3.0)),
        ("(total(L) with L=[1,2,3,4])", Value::Number(10.0)),
        ("[total(L) for L=[[1,2],[3]]]", numbers(&[3.0, 3.0])),
    ];
    let context = context();
    let mut failures = Vec::new();
    for (source, expected) in cases {
        let actual = evaluate(source, &context);
        if actual != Ok(expected.clone()) {
            failures.push(format!("{source}: {actual:?}, expected {expected:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
