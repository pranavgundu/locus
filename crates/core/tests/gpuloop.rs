//! Loops (tail-recursive functions) and hidden-line fills on the GPU path: what the engine hands
//! the shader, and what it keeps on the CPU. The shader's values against the interpreter's are
//! compared in a real browser by `scripts/check/shaders.mjs`.
use locus_core::{
    expression::{Context, FastProgram, FunctionDef, compile},
    graphing::*,
};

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

const MANDELBROT: (&str, &[&str], &str) =
    ("g", &["n", "a", "b", "c", "d"], "{n=0:0,a^2+b^2>4:n,g(n-1,a^2-b^2+c,2*a*b+d,c,d)}");

fn view(x: (f64, f64), y: (f64, f64)) -> Viewport {
    Viewport { x_min: x.0, x_max: x.1, y_min: y.0, y_max: y.1 }
}

fn fill(
    functions: &[(&str, &[&str], &str)],
    expression: &str,
    relation: InequalityRelation,
    viewport: Viewport,
    hidden: bool,
) -> GraphOutput {
    sample_graphs_with_context(
        &[GraphExpression {
            id: "g".into(),
            visible: true,
            kind: GraphKind::Inequality { expression: expression.into(), relation },
        }],
        viewport,
        SamplingOptions {
            contour_resolution: 32,
            prefer_implicit_shader: true,
            hidden_line_ids: CpuImplicitIds::new(if hidden { vec!["g".into()] } else { vec![] }),
            ..SamplingOptions::default()
        },
        &context(functions),
    )
    .unwrap()
    .remove(0)
}

fn boundaries(out: &GraphOutput) -> Option<usize> {
    match &out.implicit_shader {
        Some(ImplicitShader::Fill { boundaries, .. }) => Some(boundaries.len()),
        _ => None,
    }
}

#[test]
fn the_mandelbrot_fill_takes_the_gpu_only_when_its_lines_are_hidden() {
    let v = view((-2.4, 1.0), (-1.2, 1.2));
    for relation in [InequalityRelation::Less, InequalityRelation::LessOrEqual] {
        let shown = fill(&[MANDELBROT], "g(24,0,0,x,y)-14", relation, v, false);
        assert!(shown.implicit_shader.is_none(), "{relation:?}: a stroke of a jump field is not drawable");
        assert!(shown.shader_note.is_some());
        let hidden = fill(&[MANDELBROT], "g(24,0,0,x,y)-14", relation, v, true);
        assert_eq!(boundaries(&hidden), Some(0), "{relation:?}: {:?}", hidden.shader_note);
        let Some(ImplicitShader::Fill { predicate, .. }) = &hidden.implicit_shader else { unreachable!() };
        assert!(predicate.function.contains("for(int it0=0;it0<1000;"), "{}", predicate.function);
        // One body however many passes: well inside the 256-node cap the builders use.
        assert!(predicate.nodes < 80, "{} nodes", predicate.nodes);
    }
}

#[test]
fn strict_and_jump_fills_follow_the_hidden_flag_and_smooth_ones_do_not_change() {
    let v = view((-4.0, 4.0), (-4.0, 4.0));
    let cases = [
        // y < x^2: strict, dashed boundary.
        ("y-x^2", InequalityRelation::Less),
        // floor(x) <= y: a jump field.
        ("y-floor(x)", InequalityRelation::GreaterOrEqual),
        ("y-floor(x)", InequalityRelation::Greater),
    ];
    for (expression, relation) in cases {
        let shown = fill(&[], expression, relation, v, false);
        assert!(shown.implicit_shader.is_none(), "{expression} {relation:?} must stay on the CPU with lines shown");
        let hidden = fill(&[], expression, relation, v, true);
        assert_eq!(boundaries(&hidden), Some(0), "{expression} {relation:?}: {:?}", hidden.shader_note);
    }
    // A smooth non-strict fill is unchanged by the flag, except that it has no stroke when hidden.
    let shown = fill(&[], "y-x^2", InequalityRelation::LessOrEqual, v, false);
    let hidden = fill(&[], "y-x^2", InequalityRelation::LessOrEqual, v, true);
    assert_eq!(boundaries(&shown), Some(1));
    assert_eq!(boundaries(&hidden), Some(0));
}

#[test]
fn a_loop_that_cannot_be_proven_float32_safe_stays_on_the_cpu_even_hidden() {
    let v = view((1.5, 2.0), (0.0, 1.0));
    // Squaring forty times: no exit condition bounds the state.
    let square: (&str, &[&str], &str) = ("s", &["n", "a"], "{n=0:a,s(n-1,a^2)}");
    let out = fill(&[square], "s(40,x)-3", InequalityRelation::Less, v, true);
    assert!(out.implicit_shader.is_none());
    assert!(out.shader_note.as_deref().is_some_and(|n| n.contains("single-precision")), "{:?}", out.shader_note);
    // The same shape with an exit that bounds it is taken.
    let bounded: (&str, &[&str], &str) = ("s", &["n", "a"], "{n=0:a,abs(a)>2:n,s(n-1,a^2-1)}");
    let out = fill(&[bounded], "s(40,x)-3", InequalityRelation::Less, view((-1.0, 1.0), (0.0, 1.0)), true);
    assert_eq!(boundaries(&out), Some(0), "{:?}", out.shader_note);
    // A state that may be undefined (a reciprocal through zero) is not carried.
    let reciprocal: (&str, &[&str], &str) = ("r", &["n", "a"], "{n=0:a,r(n-1,1/a)}");
    let out = fill(&[reciprocal], "r(5,x)-3", InequalityRelation::Less, view((-1.0, 1.0), (0.0, 1.0)), true);
    assert!(out.implicit_shader.is_none());
}

#[test]
fn the_hidden_flag_has_a_default_and_round_trips() {
    let options: SamplingOptions = serde_json::from_str("{}").unwrap();
    assert!(!options.hidden_line_ids.contains("g"));
    let options: SamplingOptions = serde_json::from_str(r#"{"hidden_line_ids":["g"]}"#).unwrap();
    assert!(options.hidden_line_ids.contains("g") && !options.cpu_implicit_ids.contains("g"));
    assert_eq!(serde_json::to_value(options).unwrap()["hidden_line_ids"], serde_json::json!(["g"]));
}

/// Behind the choice of a loop over unrolling: one pass of the escape chain costs a fixed number of
/// nodes, so writing out the example's 24 passes (each with its own counter and constants, which the
/// builder keeps apart because numbers are uniforms) is far past the 256-node cap, while the loop
/// pays for one body.
#[test]
fn an_unrolled_escape_chain_outgrows_the_node_cap_where_the_loop_does_not() {
    let nodes = |functions: &[(&str, &[&str], &str)], source: &str| {
        FastProgram::compile(&compile(source).unwrap(), &["x", "y"], &[], &context(functions))
            .unwrap()
            .to_centered_shader(4096)
            .unwrap()
            .nodes
    };
    // The loop body with its exit, but no further pass: what one unrolled pass contains.
    let pass: (&str, &[&str], &str) = ("p", &["n", "a", "b", "c", "d"], "{n=0:0,a^2+b^2>4:n,n-1}");
    let one = nodes(&[pass], "p(24,0,0,x,y)");
    let none = nodes(&[("p", &["n", "a", "b", "c", "d"], "n")], "p(24,0,0,x,y)");
    // Each further pass adds the exit test, the counter and the next (a, b), minus the shared inputs.
    let per_pass = one - none;
    eprintln!("one pass = {per_pass} nodes beyond the call itself; unrolled x24 = {}", per_pass * 24);
    let looped = nodes(&[MANDELBROT], "g(24,0,0,x,y)");
    eprintln!("looped (24 passes): {looped} nodes");
    assert!(per_pass * 24 > 256, "per pass {per_pass}");
    assert!(looped < 80, "{looped}");
}
