use locus_core::document::{Document, ExpressionRow};
use locus_core::expression::{Context, Value, compile};
use locus_core::graphing::{SamplingOptions, Viewport};
use std::time::Instant;

fn time<T>(label: &str, runs: u32, mut f: impl FnMut() -> T) {
    f();
    let start = Instant::now();
    for _ in 0..runs {
        std::hint::black_box(f());
    }
    let each = start.elapsed() / runs;
    println!("{label:<44} {each:>12.2?}");
}

fn scene(sources: &[&str]) -> Document {
    Document {
        expressions: sources
            .iter()
            .enumerate()
            .map(|(i, s)| ExpressionRow {
                id: i.to_string(),
                source: s.to_string(),
                disabled: false,
            })
            .collect(),
        ..Document::default()
    }
}

fn main() {
    let viewport = Viewport {
        x_min: -10.,
        x_max: 10.,
        y_min: -10.,
        y_max: 10.,
    };
    let options = SamplingOptions::default();

    let ast = compile("sin(x)*x^2+3x-1").unwrap();
    let mut context = Context::default();
    time("eval sin(x)*x^2+3x-1 ×10k", 5, || {
        let mut sum = 0.0;
        for i in 0..10_000 {
            context
                .variables
                .insert("x".into(), Value::Number(i as f64 * 0.001));
            sum += ast.evaluate(&context).unwrap().as_number().unwrap();
        }
        sum
    });

    let list = scene(&["L=[1...1000]", "(L/100,sin(L/100))"]);
    time("  list: document.evaluate only", 3, || {
        list.evaluate().unwrap()
    });
    time("  list: evaluate (L/100,sin(L/100))", 3, || {
        let ctx = list.resolved_context().unwrap();
        locus_core::expression::evaluate("(L/100,sin(L/100))", &ctx).unwrap()
    });
    time("  list: resolved_context", 3, || {
        list.resolved_context().unwrap()
    });
    let ctx = list.resolved_context().unwrap();
    time("  list: graph_definitions", 3, || {
        list.graph_definitions(&ctx)
    });
    time("  list: classify_source", 3, || {
        locus_core::graphing::classify_source("1", "(L/100,sin(L/100))", &ctx).unwrap()
    });
    let graphs = list.graph_definitions(&ctx);
    println!(
        "  kind: {}",
        serde_json::to_string(&graphs[0].kind)
            .unwrap()
            .chars()
            .take(80)
            .collect::<String>()
    );
    time("  list: sample", 3, || {
        locus_core::graphing::sample_graphs_with_context(&graphs, viewport, options, &ctx).unwrap()
    });

    // Groups: cost per row as the family grows.
    for n in [1usize, 10, 100] {
        let waves: Vec<String> = (0..n)
            .map(|k| format!("y={}*sin({}x)+{}", 1 + k % 5, 1 + k % 9, k % 11))
            .collect();
        let refs: Vec<&str> = waves.iter().map(String::as_str).collect();
        let document = scene(&refs);
        time(&format!("group of {n} waves y=a sin(bx)+c"), 5, || {
            locus_core::scene::scene(&document, viewport, options, false).unwrap()
        });
    }

    for (label, sources) in [
        ("explicit y=sin(x)x^2", vec!["y=sin(x)x^2"]),
        (
            "explicit with slider y=a sin(bx)",
            vec!["a=2", "b=3", "y=a sin(b x)"],
        ),
        (
            "user function f(x)=x^3-x; y=f(x)",
            vec!["f(x)=x^3-x", "y=f(x)"],
        ),
        ("implicit circle x^2+y^2=25", vec!["x^2+y^2=25"]),
        ("implicit sin(x)=cos(y)", vec!["sin(x)=cos(y)"]),
        ("inequality y<sin(x)", vec!["y<sin(x)"]),
        ("polar r=1+cos(theta)", vec!["r=1+cos(theta)"]),
        ("parametric (cos t, sin 3t)", vec!["(cos(t),sin(3t))"]),
        (
            "list of 1000 points",
            vec!["L=[1...1000]", "(L/100,sin(L/100))"],
        ),
        (
            "8 implicit curves",
            vec![
                "x^2+y^2=25",
                "sin(x)=cos(y)",
                "x^3+y^3=3xy",
                "xy=1",
                "y^2=x^3-x",
                "sin(xy)=0.5",
                "x^2-y^2=4",
                "(x^2+y^2)^2=8(x^2-y^2)",
            ],
        ),
        (
            "10 curves",
            vec![
                "y=x",
                "y=x^2",
                "y=x^3",
                "y=sin(x)",
                "y=cos(x)",
                "y=tan(x)",
                "y=e^x",
                "y=ln(x)",
                "y=sqrt(x)",
                "y=1/x",
            ],
        ),
    ] {
        let document = scene(&sources);
        time(label, 5, || {
            locus_core::scene::scene(&document, viewport, options, false).unwrap()
        });
    }
}
