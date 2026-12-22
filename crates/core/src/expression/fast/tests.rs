use super::*;
use crate::expression::{AngleMode, Context, FunctionDef, Value, compile, evaluate};

const EXPRESSIONS: &[&str] = &[
    "x",
    "-x",
    "x+2",
    "x-3.5",
    "2x",
    "x/(x-1)",
    "x%3",
    "x^2",
    "x^3-x",
    "x^(1/3)",
    "x^0.5",
    "(-8)^(1/3)",
    "x^(2/3)",
    "2^x",
    "e^x",
    "pi x",
    "tau-x",
    "sqrt(x)",
    "cbrt(x)",
    "nthroot(x,3)",
    "nthroot(x,5)",
    "nthroot(x,-3)",
    "abs(x)",
    "sign(x)",
    "floor(x)",
    "ceil(x)",
    "round(x)",
    "round(x,2)",
    "trunc(x)",
    "exp(x)",
    "ln(x)",
    "log(x)",
    "log10(x)",
    "log2(x)",
    "log(x,3)",
    "logbase(x,2)",
    "mod(x,3)",
    "mod(-x,3)",
    "pow(x,3)",
    "min(x,1,-2)",
    "max(x,0)",
    "atan2(x,2)",
    "sin(x)",
    "cos(x)",
    "tan(x)",
    "csc(x)",
    "sec(x)",
    "cot(x)",
    "asin(x)",
    "acos(x)",
    "atan(x)",
    "arcsin(x/10)",
    "arccot(x)",
    "acsc(x)",
    "asec(x)",
    "sinh(x)",
    "cosh(x)",
    "tanh(x)",
    "asinh(x)",
    "acosh(x)",
    "atanh(x/10)",
    "csch(x)",
    "sech(x)",
    "coth(x)",
    "erf(x)",
    "erfc(x)",
    "erf(x/3)-erfc(2x)",
    "1/x",
    "x/0",
    "1/(x-x)",
    "{x>0:x,-x}",
    "{x>0:1}",
    "{x<0:-1,x>0:1,0}",
    "{x>1 and x<3:5,0}",
    "{x<1 or x>3:1,0}",
    "if(x>0,x,0)",
    "{1<x<3:1,0}",
    "{x=2:1,0}",
    "{x!=2:1,0}",
    "a x^2+b",
    "f(x)",
    "g(x,2)",
    "f(f(x))",
    "h(x)",
    "a*sin(b x)",
    "{x>0 and ln(x)>1:1,0}",
    "x^x",
    "(x-1)^(-2)",
    "10^(x*100)",
    "sin(x)^2+cos(x)^2",
    "y",
    "q",
    "([1,2,3]x)[2]",
    "(q x)[1]",
    "(w x+[1,5])[2]",
    "(f(w)+x)[3]",
    "(x^2)[1]",
    "([1,2]x)[3]",
    "(max(w)+x)[1]",
    "({x>w:1,0})[2]",
    "f'(x)",
    "f''(x)",
    "s'(x)",
    "s''(x)+x",
    "g'(x,3)",
    "integral(t^2,t,0,x)",
    "integral(sqrt(t),t,x,2)",
    // Sums and products, with every rule of the interpreter's aggregate: bounds rounded
    // inward, empty and reversed ranges, steps, undefined terms, nesting, calls.
    "sum(k,k,1,x)",
    "sum(sin(k x)/k,k,1,25)",
    "sum(a sin((2k-1)x)/(2k-1),k,1,40)",
    "prod(1+x/k,k,1,6)",
    "prod(k,k,1,x)",
    "sum(k x,k,x,3)",
    "sum(x/k,k,1.5,7.2)",
    "sum(x^k,k,10,1)",
    "prod(x,k,10,1)",
    "x sum(k,k,10,1,-1)",
    "sum(x,k,1,10,2)",
    "sum(x,k,1,4,0.5)",
    "sum(x,k,1,4,0)",
    "sum(1/(k-x),k,1,5)",
    "sum(f(x+k),k,0,3)",
    "sum(sum(j x,j,1,k),k,1,4)",
    "total(x^2,k,1,3)",
    "product(x+k,k,1,3)",
    // A list built by broadcasting over a whole-number range, folded by the list
    // functions (Neumaier sums, undefined terms skipped, `mean` rescaled on overflow).
    "total([1...50]*x)",
    "sum([1...10]x-3)",
    "mean(sin(x*[1...30]))",
    "mean(cos(2x*[3...9])^2)",
    "prod([1...6]+x)",
    "total(exp(x*[1...5])/2)",
    "mean(abs([1...8]-x)*[1...8])",
    "total(-[2...4]^2*x)",
];

fn context(degrees: bool) -> Context {
    let mut c = Context::default();
    c.variables.insert("a".into(), Value::Number(2.0));
    c.variables.insert("b".into(), Value::Number(-0.5));
    c.variables
        .insert("q".into(), Value::List(vec![Value::Number(1.0)]));
    c.variables.insert(
        "w".into(),
        Value::List(vec![
            Value::Number(-1.0),
            Value::Number(0.5),
            Value::Number(2.0),
        ]),
    );
    let function = |params: &[&str], body: &str| FunctionDef {
        parameters: params.iter().map(|p| p.to_string()).collect(),
        body: body.into(),
    };
    c.functions.insert("f".into(), function(&["t"], "t^2-a"));
    c.functions
        .insert("g".into(), function(&["u", "v"], "u*v+f(u)"));
    c.functions
        .insert("h".into(), function(&["n"], "{n>0:h(n-1),0}"));
    // Not a tail call: the interpreter keeps it.
    c.functions
        .insert("k".into(), function(&["n"], "{n>0:k(n-1)+1,0}"));
    c.functions
        .insert("s".into(), function(&["t"], "sin(t)^2 e^(t/3)/(1+t^2)"));
    if degrees {
        c.angle_mode = AngleMode::Degrees;
    }
    c
}

#[test]
fn matches_the_interpreter_exactly() {
    let inputs: Vec<f64> = (-80..=80)
        .map(|i| i as f64 * 0.137)
        .chain([0.0, -0.0, 1.0, 2.0, 3.0, -1.0, 1e-300, 1e300, 0.5, 89.99])
        .collect();
    let mut lowered = 0;
    for degrees in [false, true] {
        let mut context = context(degrees);
        for source in EXPRESSIONS {
            let ast = compile(source).unwrap();
            let Some(program) = FastProgram::compile(&ast, &["x"], &[], &context) else {
                continue;
            };
            lowered += 1;
            for &x in &inputs {
                context.variables.insert("x".into(), Value::Number(x));
                let slow = match evaluate(source, &context) {
                    // ±∞ are values; NaN never leaves the interpreter.
                    Ok(Value::Number(n)) => Some(n),
                    Ok(Value::Bool(b)) => Some(f64::from(u8::from(b))),
                    _ => None,
                };
                let fast = program.eval(&[x]);
                assert!(
                    fast.map(f64::to_bits) == slow.map(f64::to_bits),
                    "{source} at x={x} (degrees: {degrees}): fast {fast:?}, interpreter {slow:?}"
                );
            }
        }
    }
    // `h(x)`, a tail-recursive function, now runs as a loop; the other six rejected ones are unchanged.
    assert_eq!(lowered, 2 * (EXPRESSIONS.len() - 5));
}

#[test]
fn a_defined_plot_name_is_a_constant_but_a_sampler_leftover_is_not() {
    // `t=1.2` as a row: an animated surface `z=x²+y²+t` must stay on the fast path.
    let mut context = context(false);
    context.variables.insert("t".into(), Value::Number(1.2));
    let ast = compile("x^2+y^2+t").unwrap();
    assert!(
        FastProgram::compile(&ast, &["x", "y"], &[], &context).is_none(),
        "a t left in the context by a sampler is not a constant"
    );
    context.definitions.insert("t".into(), "1.2".into());
    let program = FastProgram::compile(&ast, &["x", "y"], &[], &context).unwrap();
    context.variables.insert("x".into(), Value::Number(0.5));
    context.variables.insert("y".into(), Value::Number(-2.0));
    let Ok(Value::Number(slow)) = evaluate("x^2+y^2+t", &context) else {
        panic!("interpreter failed")
    };
    assert_eq!(
        program.eval(&[0.5, -2.0]).map(f64::to_bits),
        Some(slow.to_bits())
    );
}

#[test]
fn a_sum_past_the_list_limit_is_undefined_in_both_evaluators() {
    let mut context = context(false);
    for (source, terms) in [
        ("sum(x,k,1,65536)", 65_536.0),
        ("sum(x,k,1,65537)", f64::NAN),
    ] {
        let program =
            FastProgram::compile(&compile(source).unwrap(), &["x"], &[], &context).unwrap();
        for x in [1.0, -0.5] {
            context.variables.insert("x".into(), Value::Number(x));
            let slow = match evaluate(source, &context) {
                Ok(Value::Number(n)) => Some(n),
                _ => None,
            };
            let expected = (!terms.is_nan()).then_some(terms * x);
            assert_eq!(program.eval(&[x]), expected, "{source} at {x}");
            assert_eq!(slow, expected, "interpreter: {source} at {x}");
        }
    }
}

#[test]
fn rejects_what_it_cannot_reproduce() {
    let context = context(false);
    for source in ["[1,2]", "(x,1)", "random()", "k(x)", "q", "y"] {
        let ast = compile(source).unwrap();
        assert!(
            FastProgram::compile(&ast, &["x"], &[], &context).is_none(),
            "{source}"
        );
    }
}

#[test]
fn complex_mode_compiles_exactly_what_stays_real() {
    let mut context = context(false);
    context.complex_mode = true;
    // Whatever compiles in complex mode must give the complex-mode interpreter's value.
    let mut compiled = 0;
    for source in EXPRESSIONS {
        if let Some(program) =
            FastProgram::compile(&compile(source).unwrap(), &["x"], &[], &context)
        {
            compiled += 1;
            assert_matches_interpreter(source, &program, &mut context);
        }
    }
    assert!(
        compiled * 2 > EXPRESSIONS.len(),
        "only {compiled} of {} compiled",
        EXPRESSIONS.len()
    );
    let fast = |source: &str, context: &Context| {
        FastProgram::compile(&compile(source).unwrap(), &["x"], &[], context)
    };
    // Real-closed, or with root, logarithm and fractional-power arguments that are
    // nonnegative everywhere.
    for source in [
        "x",
        "x^2+sin(x)",
        "x^-3",
        "abs(x)^(1/3)",
        "cbrt(x)",
        "log2(x)",
        "asin(x)",
        "sqrt(x^2+1)",
        "ln(abs(x)+1)",
        "log(exp(x))",
    ] {
        let program = fast(source, &context).unwrap_or_else(|| panic!("{source} should compile"));
        assert_matches_interpreter(source, &program, &mut context);
    }
    // A root or logarithm that can see a negative argument is complex there, and so is a
    // fractional power of one (the principal value); so is anything with i.
    for source in [
        "sqrt(x)",
        "ln(x)",
        "log(x)",
        "log10(x-1)",
        "sqrt(x)^2",
        "x^(1/3)",
        "x^0.5",
        "(-1)^x",
        "x+i",
        "i*x",
        "real(i*x)",
    ] {
        assert!(fast(source, &context).is_none(), "{source}");
    }
    assert!(FastProgram::compile(&compile("x+y").unwrap(), &["x"], &["y"], &context).is_none());
}

fn folding_context() -> Context {
    let mut context = context(false);
    let list = |items: &[f64]| Value::List(items.iter().map(|v| Value::Number(*v)).collect());
    context
        .variables
        .insert("L".into(), list(&[1.0, 4.0, 2.5, -3.0]));
    // A global `k`, to catch a fold that reads it where a sum's local `k` is meant.
    context.variables.insert("k".into(), Value::Number(10.0));
    let function = |params: &[&str], body: &str| FunctionDef {
        parameters: params.iter().map(|p| p.to_string()).collect(),
        body: body.into(),
    };
    context
        .functions
        .insert("m".into(), function(&["t"], "t+total(L)"));
    context
        .functions
        .insert("p".into(), function(&["t"], "t*total([x,1])"));
    context
        .functions
        .insert("r".into(), function(&["t"], "t+total([k])"));
    context
}

fn assert_matches_interpreter(source: &str, program: &FastProgram, context: &mut Context) {
    for x in [-2.5, -1.0, 0.0, 0.3, 1.0, 2.0, 7.25] {
        context.variables.insert("x".into(), Value::Number(x));
        let slow = match evaluate(source, context) {
            Ok(Value::Number(n)) => Some(n),
            Ok(Value::Bool(b)) => Some(f64::from(u8::from(b))),
            _ => None,
        };
        let fast = program.eval(&[x]);
        assert!(
            fast.map(f64::to_bits) == slow.map(f64::to_bits),
            "{source} at x={x}: fast {fast:?}, interpreter {slow:?}"
        );
    }
    context.variables.remove("x");
}

#[test]
fn folds_sample_invariant_subexpressions_to_their_interpreted_value() {
    let mut context = folding_context();
    for source in [
        "x*total(L)",
        "x+mean(L)-median(L)",
        "length(L)^x",
        "normaldist(0,1).pdf(2)+x",
        "x*gamma(3)",
        "x+3!",
        "{x>mean(L):1,0}",
        "x>max(L) or x<min(L)",
        "m(x)",
        "sin(x)*sort(L)[2]",
        "sum(k*total(L)+x,k,1,3)",
        // The whole sum is constant even though its body reads its own index.
        "sum(total([k,1]),k,1,3)+x",
        "sum(r(1),k,1,3)+x",
    ] {
        let ast = compile(source).unwrap();
        let program = FastProgram::compile(&ast, &["x"], &[], &context)
            .unwrap_or_else(|| panic!("{source} should lower with its constants folded"));
        assert_matches_interpreter(source, &program, &mut context);
    }
}

#[test]
fn distribution_densities_take_the_fast_path_with_the_interpreters_values() {
    let mut context = folding_context();
    let normal = evaluate("normaldist(0.5,2)", &context).unwrap();
    context.variables.insert("N".into(), normal);
    let binomial = evaluate("binomialdist(10,0.3)", &context).unwrap();
    context.variables.insert("B".into(), binomial);
    for source in [
        "N.pdf(x)",
        "N.cdf(x)-N.cdf(-x)",
        "0<=y<=N.pdf(x)",
        "normaldist(1,2).pdf(x)*x",
        "uniformdist(-1,2).pdf(x)",
        "tdist(4).cdf(x)",
        "chisqdist(3).pdf(x)",
        "poissondist(3).cdf(x)",
        "B.pdf(x)",
        "B.pdf(round(x))+B.cdf(x)",
        "normaldist(total(L),2).pdf(x)",
    ] {
        let ast = compile(source).unwrap();
        let inputs: &[&str] = if source.contains('y') {
            &["x", "y"]
        } else {
            &["x"]
        };
        let program = FastProgram::compile(&ast, inputs, &[], &context)
            .unwrap_or_else(|| panic!("{source} should lower"));
        if inputs.len() == 2 {
            for y in [-0.1, 0.05, 0.2] {
                for x in [-2.5, -1.0, 0.0, 0.3, 1.0, 2.0, 7.25] {
                    context.variables.insert("x".into(), Value::Number(x));
                    context.variables.insert("y".into(), Value::Number(y));
                    let slow = match evaluate(source, &context) {
                        Ok(Value::Bool(b)) => Some(f64::from(u8::from(b))),
                        _ => None,
                    };
                    assert_eq!(program.eval(&[x, y]), slow, "{source} at ({x}, {y})");
                }
            }
            context.variables.remove("x");
            context.variables.remove("y");
        } else {
            assert_matches_interpreter(source, &program, &mut context);
        }
    }
    // A distribution that varies between samples stays on the interpreter.
    for source in ["normaldist(x,1).pdf(1)", "normaldist(0,1).random()+x"] {
        let ast = compile(source).unwrap();
        assert!(
            FastProgram::compile(&ast, &["x"], &[], &context).is_none(),
            "{source} must not lower"
        );
    }
}

#[test]
fn never_folds_what_varies_between_samples() {
    let mut context = folding_context();
    // Each must stay on the interpreter: a draw seeded by its call site, a list built from the input, a
    // function body that reads the plot variable, a substitution.
    for source in [
        "x+random()",
        "x+total(random(3))",
        "x+total(shuffle(L))",
        "x+normaldist(0,1).random()",
        "total([x,1])",
        "x+p(2)",
        "x+(total(L) with L=[1,2])",
        "sum(r(k)*x,k,1,3)",
    ] {
        let ast = compile(source).unwrap();
        if let Some(program) = FastProgram::compile(&ast, &["x"], &[], &context) {
            assert!(
                !source.contains("random") && !source.contains("shuffle"),
                "{source} must not fold a random draw"
            );
            assert_matches_interpreter(source, &program, &mut context);
        }
    }
    for source in [
        "x+random()",
        "x+total(random(3))",
        "x+total(shuffle(L))",
        "total([x,1])",
        "x+p(2)",
    ] {
        let ast = compile(source).unwrap();
        assert!(
            FastProgram::compile(&ast, &["x"], &[], &context).is_none(),
            "{source}"
        );
    }
    // A plot coordinate left in the context by a sampler is not a constant either.
    context.variables.insert("y".into(), Value::Number(3.0));
    let ast = compile("x+total([y,1])").unwrap();
    assert!(FastProgram::compile(&ast, &["x"], &[], &context).is_none());
}

/// `total`/`mean`/`prod` over a comprehension or a list broadcast, lowered onto a series only where no
/// element can be undefined (a list function skips an undefined element, a series does not).
#[test]
fn list_reductions_lower_only_where_every_term_is_defined() {
    let cases: &[(&str, bool)] = &[
        ("total([sin(j*x)/j for j=[1...40]])", true),
        ("mean([cos(j*x)/j^2 for j=[1...25]])", true),
        ("prod([1+x/j^2 for j=[1...12]])", true),
        ("total(sin(x*[1...30])/[1...30])", true),
        ("total([x^j/(j+1) for j=[0...6]])", false),
        ("total([sqrt(j)*x for j=[0...9]])", true),
        ("total([ln(j)*x for j=[1...9]])", true),
        ("total([x/(j^2+1) for j=[-3...3]])", true),
        ("total([1/(2j-1) for j=[1...30]])", true),
        ("total([x*j^-2 for j=[1...5]])", true),
        // Some element is undefined: the interpreter skips it, so these must not lower.
        ("total([x/(j-3) for j=[1...5]])", false),
        ("total([1/(j-3) for j=[4...9]])", true),
        ("total([x/j for j=[-3...3]])", false),
        ("total([x*sqrt(j-2) for j=[1...5]])", false),
        ("total([x*ln(j) for j=[0...5]])", false),
        ("total([x*j^-2 for j=[0...5]])", false),
        // Not a scalar in the bound name, or a bound that is not a whole-number range.
        ("total([j*[1...3] for j=[1...3]])", false),
        ("total([sort([j,x]) for j=[1...3]])", false),
        ("total([j*x for j=[1...x]])", false),
        ("total([j*x for j=[1...4], m=[1...2]])", false),
    ];
    let mut context = context(false);
    let inputs: Vec<f64> = (-20..=20).map(|i| i as f64 * 0.31).chain([0.0, 1.0, 3.0]).collect();
    for degrees in [false, true] {
        context.angle_mode = if degrees { AngleMode::Degrees } else { AngleMode::Radians };
        for (source, covered) in cases {
            let program = FastProgram::compile(&compile(source).unwrap(), &["x"], &[], &context);
            if !covered {
                assert!(program.is_none(), "{source} must stay on the interpreter");
                continue;
            }
            let program = program.unwrap_or_else(|| panic!("{source} should lower"));
            for &x in &inputs {
                context.variables.insert("x".into(), Value::Number(x));
                let slow = match evaluate(source, &context) {
                    Ok(Value::Number(n)) => Some(n),
                    _ => None,
                };
                assert_eq!(
                    program.eval(&[x]).map(f64::to_bits),
                    slow.map(f64::to_bits),
                    "{source} at x={x} (degrees: {degrees})"
                );
            }
        }
    }
}

/// `cargo test -p locus-core --release --lib -- --ignored --nocapture series_speed`
/// prints the time of 800 samples of a 2000-term sum on the interpreter and on the series loop.
#[test]
#[ignore]
fn series_speed() {
    let source = "total([sin(j*x)/j for j=[1...2000]])";
    let context = context(false);
    let program = FastProgram::compile(&compile(source).unwrap(), &["x"], &[], &context)
        .expect("the sum lowers");
    let xs: Vec<f64> = (0..800).map(|i| -10.0 + 20.0 * i as f64 / 799.0).collect();
    let start = std::time::Instant::now();
    let fast: Vec<_> = xs.iter().map(|&x| program.eval(&[x])).collect();
    let fast_ms = start.elapsed().as_secs_f64() * 1e3;
    let mut context = context;
    let start = std::time::Instant::now();
    let mut agree = 0;
    for (&x, f) in xs.iter().zip(&fast) {
        context.variables.insert("x".into(), Value::Number(x));
        let slow = match evaluate(source, &context) {
            Ok(Value::Number(n)) => Some(n),
            _ => None,
        };
        agree += usize::from(slow.map(f64::to_bits) == f.map(f64::to_bits));
    }
    eprintln!(
        "series: {fast_ms:.1} ms, interpreter: {:.0} ms for 800 samples; {agree}/800 bit-identical",
        start.elapsed().as_secs_f64() * 1e3
    );
    assert_eq!(agree, 800);
}

#[test]
fn a_with_binding_that_is_always_defined_lowers_under_a_piecewise_body() {
    let mut context = Context::default();
    for source in [
        "{x<1:1,2} with x=2x",
        "{x<1:1,2} with x=10^x",
        "{x<1:x,10} with x=x*x-3",
    ] {
        let ast = compile(source).unwrap();
        let program = FastProgram::compile(&ast, &["x"], &[], &context)
            .unwrap_or_else(|| panic!("{source} should lower"));
        assert_matches_interpreter(source, &program, &mut context);
    }
}

/// A power's bound over a box holds every value the evaluator gives in it, and is empty exactly where no
/// number of the box has a real power.
#[test]
fn power_bounds_hold_every_value() {
    let context = Context::default();
    let exponents = [
        "0.5", "(1/3)", "(2/3)", "(5/3)", "2.5", "(1/4)", "(-1/2)", "(-1/3)", "(-2/3)", "pi", "0.123456789", "(7/5)", "3", "(-2)",
    ];
    for p in exponents {
        for source in [format!("x^{p}"), format!("nthroot(x,{p})")] {
            let program = FastProgram::compile(&compile(&source).unwrap(), &["x"], &[], &context).unwrap();
            for (lo, hi) in [(-4.0, -1.0), (-2.0, 0.0), (-1.5, 2.0), (0.0, 3.0), (0.5, 4.0), (-1e-3, 1e-3)] {
                let bound = program.bound(&[(lo, hi)]).unwrap();
                let mut any = false;
                for i in 0..=200 {
                    let x = (lo + (hi - lo) * f64::from(i) / 200.0).clamp(lo, hi);
                    if let Some(y) = program.eval(&[x]).filter(|y| y.is_finite()) {
                        any = true;
                        assert!(bound.lo <= y && y <= bound.hi, "{source} at {x}: {y} outside {bound:?}");
                    }
                }
                if !any {
                    assert!(bound.is_empty() || bound.hi - bound.lo == 0.0 || bound.lo == f64::INFINITY, "{source} on [{lo}, {hi}]: {bound:?}");
                }
            }
        }
    }
}
