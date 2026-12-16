//! Tail-recursive functions run as loops on the compiled path. Each case is a different shape of
//! iteration (escape time, a map, a fixed-point method, a data-dependent counter) and must agree
//! with the interpreter, bit for bit, wherever both give a value.
use locus_core::api::on_engine_stack;
use locus_core::expression::{Context, FastProgram, FunctionDef, Value, compile, evaluate};

fn context(functions: &[(&str, &[&str], &str)]) -> Context {
    let mut context = Context::default();
    for (name, params, body) in functions {
        context.functions.insert(
            (*name).into(),
            FunctionDef { parameters: params.iter().map(|p| p.to_string()).collect(), body: (*body).into() },
        );
    }
    context
}

/// The interpreter's answer: `Ok(None)` is undefined, `Err` is a failure (a depth or budget limit).
fn interpreted(source: &str, context: &mut Context, vars: &[(&str, f64)]) -> Result<Option<f64>, String> {
    for (name, value) in vars {
        context.variables.insert((*name).into(), Value::Number(*value));
    }
    // The interpreter recurses once per call, so it runs on the stack the engine gives it.
    on_engine_stack(|| match evaluate(source, context) {
        Ok(Value::Number(n)) => Ok(Some(n)),
        Ok(Value::Bool(b)) => Ok(Some(f64::from(u8::from(b)))),
        Ok(_) => Ok(None),
        Err(error) => Err(error),
    })
}

/// Compiled and interpreted values must match on every point of the grid; returns how many points
/// had a value, so a case that is undefined everywhere cannot pass by accident.
fn agree(functions: &[(&str, &[&str], &str)], source: &str, grid: &[(f64, f64)]) -> usize {
    let mut context = context(functions);
    let program = FastProgram::compile(&compile(source).unwrap(), &["x", "y"], &[], &context)
        .unwrap_or_else(|| panic!("{source} did not compile"));
    let (mut defined, mut limited) = (0, 0);
    for &(x, y) in grid {
        let fast = program.eval(&[x, y]);
        let slow = match interpreted(source, &mut context, &[("x", x), ("y", y)]) {
            Ok(slow) => slow,
            Err(_) => {
                // The interpreter ran out of depth or budget; a loop has neither, so only the loop has an answer.
                limited += 1;
                continue;
            }
        };
        assert!(
            fast.map(f64::to_bits) == slow.map(f64::to_bits),
            "{source} at ({x},{y}): compiled {fast:?}, interpreter {slow:?}"
        );
        defined += usize::from(fast.is_some());
    }
    assert!(limited * 4 <= grid.len(), "{source}: the interpreter failed at {limited} of {} points", grid.len());
    defined
}

fn plane(n: i32, lo: f64, hi: f64) -> Vec<(f64, f64)> {
    let at = |i: i32| lo + (hi - lo) * f64::from(i) / f64::from(n - 1);
    (0..n).flat_map(|i| (0..n).map(move |j| (at(i), at(j)))).collect()
}

const MANDELBROT: (&str, &[&str], &str) =
    ("g", &["n", "a", "b", "c", "d"], "{n=0:0,a^2+b^2>4:n,g(n-1,a^2-b^2+c,2*a*b+d,c,d)}");

#[test]
fn escape_time_matches_the_interpreter() {
    let defined = agree(&[MANDELBROT], "g(24,0,0,x,y)", &plane(25, -2.2, 0.8));
    assert_eq!(defined, 25 * 25, "an escape count is defined everywhere");
    // And it counts what it should: the origin never escapes, a far point escapes at once.
    let mut ctx = context(&[MANDELBROT]);
    assert_eq!(interpreted("g(24,0,0,0,0)", &mut ctx, &[]), Ok(Some(0.0)));
    assert_eq!(interpreted("g(24,0,0,3,3)", &mut ctx, &[]), Ok(Some(23.0)));
    let program = FastProgram::compile(&compile("g(24,0,0,x,y)").unwrap(), &["x", "y"], &[], &ctx).unwrap();
    assert_eq!(program.eval(&[0.0, 0.0]), Some(0.0));
    assert_eq!(program.eval(&[3.0, 3.0]), Some(23.0));
}

#[test]
fn a_map_iterated_a_fixed_number_of_times() {
    // The logistic map, a counter and one state variable.
    let logistic: (&str, &[&str], &str) = ("f", &["n", "v"], "{n=0:v,f(n-1,3.7*v*(1-v))}");
    let defined = agree(&[logistic], "f(40,x/20+0.5)", &plane(17, -9.0, 9.0));
    assert!(defined > 0);
    // Iterated cosine converges on the Dottie number whatever it starts from.
    let dottie: (&str, &[&str], &str) = ("c", &["n", "v"], "{n=0:v,c(n-1,cos(v))}");
    agree(&[dottie], "c(60,x)", &plane(17, -50.0, 50.0));
    let context = context(&[dottie]);
    let program = FastProgram::compile(&compile("c(100,x)").unwrap(), &["x", "y"], &[], &context).unwrap();
    let converged = program.eval(&[3.0, 0.0]).unwrap();
    assert!((converged - 0.7390851332151607).abs() < 1e-12);
}

#[test]
fn newtons_method_with_no_counter_in_the_arguments_of_the_exit() {
    // Newton on x^3-1, exiting by tolerance as well as by count.
    let newton: (&str, &[&str], &str) = ("N", &["n", "v"], "{n=0:v,abs(v^3-1)<1e-12:v,N(n-1,v-(v^3-1)/(3*v^2))}");
    let defined = agree(&[newton], "N(30,x+0.1*y)", &plane(17, -3.0, 3.0));
    assert!(defined > 0);
}

#[test]
fn a_data_dependent_loop_with_two_different_steps() {
    // Collatz steps: no counter, two recursive branches that step differently.
    let collatz: (&str, &[&str], &str) = ("k", &["n", "s"], "{n=1:s,mod(n,2)=0:k(n/2,s+1),k(3*n+1,s+1)}");
    let grid: Vec<(f64, f64)> = (1..=60).map(|i| (f64::from(i), 0.0)).collect();
    let defined = agree(&[collatz], "k(x,0)", &grid);
    // A few starts (27 takes 111 steps) need more nested calls than the interpreter allows; they are skipped.
    assert!(defined >= 45, "{defined}");
    let context = context(&[collatz]);
    let program = FastProgram::compile(&compile("k(x,0)").unwrap(), &["x", "y"], &[], &context).unwrap();
    assert_eq!(program.eval(&[27.0, 0.0]), Some(111.0));
}

#[test]
fn undefined_arguments_and_conditions_are_undefined_or_false_as_in_the_interpreter() {
    // ln(x) is undefined for x<=0: the call is undefined.
    agree(&[MANDELBROT], "g(24,0,0,ln(x),y)", &plane(13, -2.0, 2.0));
    // A condition that becomes undefined mid-loop is false: the next branch is taken.
    let odd: (&str, &[&str], &str) = ("h", &["n", "v"], "{n=0:v,ln(v)>0:h(n-1,v-3),h(n-1,v+1)}");
    agree(&[odd], "h(10,x)", &plane(13, -8.0, 8.0));
}

#[test]
fn what_is_not_a_tail_call_stays_on_the_interpreter() {
    let fib: (&str, &[&str], &str) = ("F", &["n"], "{n<2:n,F(n-1)+F(n-2)}");
    let context = context(&[fib]);
    assert!(FastProgram::compile(&compile("F(x)").unwrap(), &["x"], &[], &context).is_none());
    let nested: (&str, &[&str], &str) = ("G", &["n"], "{n=0:0,G(n-1)+1}");
    let context = context_of(nested);
    assert!(FastProgram::compile(&compile("G(x)").unwrap(), &["x"], &[], &context).is_none());
}

fn context_of(f: (&str, &[&str], &str)) -> Context {
    context(&[f])
}

#[test]
fn a_loop_may_run_longer_than_the_interpreters_call_depth() {
    // 300 passes: the interpreter stops at 128 nested calls, a loop has no stack to spend.
    let up: (&str, &[&str], &str) = ("u", &["n", "v"], "{n=0:v,u(n-1,v+1)}");
    let context = context(&[up]);
    let program = FastProgram::compile(&compile("u(300,x)").unwrap(), &["x"], &[], &context).unwrap();
    assert_eq!(program.eval(&[1.0]), Some(301.0));
    // A recursion that never reaches its exit is undefined, not a hang.
    let forever: (&str, &[&str], &str) = ("w", &["n"], "{n<0:0,w(n+1)}");
    let context = context_of(forever);
    let program = FastProgram::compile(&compile("w(x)").unwrap(), &["x"], &[], &context).unwrap();
    assert_eq!(program.eval(&[1.0]), None);
}

#[test]
fn the_iterate_form_compiles_to_a_loop_and_agrees_with_the_interpreter() {
    let cosine: (&str, &[&str], &str) = ("C", &["t"], "cos(t)");
    let logistic: (&str, &[&str], &str) = ("L", &["t"], "3.7*t*(1-t)");
    for (function, source) in [(cosine, "iterate(C,x,60)"), (cosine, "iterate(C,x,0)"), (logistic, "iterate(L,x/20+0.5,25)")] {
        let defined = agree(&[function], source, &plane(13, -9.0, 9.0));
        assert!(defined > 0, "{source}");
    }
}
