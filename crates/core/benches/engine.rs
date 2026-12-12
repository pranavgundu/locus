//! Engine baseline for the performance programme. Every case drives the public
//! JSON API (`locus_core::api::execute_json`) with documents generated from
//! templates, so each group measures a class of input rather than one equation.
//!
//! `cargo bench -p locus-core --bench engine [-- <filter>]`
//! Recursion cases use two-argument functions: a one-argument definition such as
//! `r(n)={n=0:1,n*r(n-1)}` is also plotted over real x and currently overflows the
//! native stack in a scene (non-integer n never reaches the base case).
//! Quick run: `-- --quick`. Value size is printed once at start.

use criterion::{BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};
use locus_core::api::execute_json;
use locus_core::expression::Value;
use serde_json::{Value as Json, json};
use std::hint::black_box;

fn view() -> Json {
    json!({"x_min":-10.0,"x_max":10.0,"y_min":-10.0,"y_max":10.0})
}

/// Runs a request once and fails loudly on transport errors or row errors, so a
/// bench never silently measures a failing path.
fn checked(request: &str) -> String {
    let out = execute_json(request).unwrap_or_else(|e| panic!("{request}: {e}"));
    assert!(
        !out.contains("\"error\":\"") && !out.contains("\"error\":{"),
        "{request}: {}",
        &out[..out.len().min(400)]
    );
    out
}

fn scene_request(sources: &[String], options: Json) -> String {
    let expressions: Vec<Json> = sources
        .iter()
        .enumerate()
        .map(|(i, s)| json!({"id": format!("r{i}"), "source": s}))
        .collect();
    json!({"operation":"scene","document":{"expressions":expressions},
           "viewport":view(),"options":options}).to_string()
}

fn options(samples: usize, contour: usize, surface: usize) -> Json {
    json!({"samples":samples,"discontinuity_threshold":8,
           "contour_resolution":contour,"implicit_surface_resolution":surface})
}

fn bench_request(c: &mut Criterion, group: &str, id: impl std::fmt::Display, req: String) {
    checked(&req);
    let mut g = c.benchmark_group(group);
    g.bench_function(BenchmarkId::from_parameter(id), |b| {
        b.iter(|| black_box(execute_json(black_box(&req)).unwrap()))
    });
    g.finish();
}

fn graph_source(source: &str, opts: Json, three_d: bool) -> String {
    json!({"operation":"graph_source","id":"g","source":source,"viewport":view(),
           "options":opts,"context":{"three_d":three_d}}).to_string()
}

fn evaluate(source: &str) -> String {
    json!({"operation":"evaluate","source":source}).to_string()
}

/// Scalar expression shapes, evaluated through explicit sampling.
fn scalar_shapes(c: &mut Criterion) {
    let shapes = [
        ("polynomial", "y=x^7-3x^5+2x^3-x+1+(x^2+1)^3"),
        ("transcendental", "y=sin(x)*exp(-x^2/20)+cos(3x)/(1+abs(sin(x)))+ln(x^2+1)"),
        ("piecewise", "y={x<-5:x^2/10, x<0:sin(x), x<5:abs(x)-2, sqrt(x)}"),
        ("nested_calls", "f(t)=sin(t)+t^2/10\ng(t)=f(f(t))\ny=g(g(x))"),
        ("series_sum", "y=sum(sin(n*x)/n,n,1,30)"),
    ];
    for (name, body) in shapes {
        let sources: Vec<String> = body.split('\n').map(str::to_string).collect();
        bench_request(c, "scalar", name, scene_request(&sources, options(2000, 24, 24)));
    }
}

fn curves_2d(c: &mut Criterion) {
    let families = [
        ("explicit", "y=sin(x)*x/3+cos(2x)"),
        ("parametric", "(5cos(t)+cos(7t),5sin(t)+sin(5t))"),
        ("polar", "r=3+2sin(5theta)"),
    ];
    for samples in [200usize, 2000, 20000] {
        for (name, src) in families {
            bench_request(c, "curve2d", format!("{name}/{samples}"),
                graph_source(src, options(samples, 24, 24), false));
        }
    }
}

fn implicit_2d(c: &mut Criterion) {
    let families = [
        ("implicit_poly", "(x^2+y^2-25)^3-x^2*y^3=0"),
        ("implicit_trig", "sin(x)+sin(y)=sin(x*y)"),
        ("inequality", "sin(x)*cos(y)>0.3"),
        ("inequality_poly", "x^2+y^2<30 and y>x^2/5-4"),
    ];
    for res in [32usize, 128, 512] {
        for (name, src) in families {
            bench_request(c, "implicit2d", format!("{name}/{res}"),
                graph_source(src, options(500, res, 24), false));
        }
    }
}

fn surfaces_3d(c: &mut Criterion) {
    for res in [8usize, 16, 32] {
        for (name, src) in [
            ("heightfield", "z=sin(x)*cos(y)+x*y/20"),
            ("implicit_surface", "x^2+y^2+z^2+sin(3x)*sin(3y)*sin(3z)=16"),
        ] {
            bench_request(c, "surface3d", format!("{name}/{res}"),
                graph_source(src, options(res * 4, 24, res), true));
        }
    }
}

fn lists(c: &mut Criterion) {
    for n in [10usize, 1_000, 65_000] {
        let cases = [
            ("comprehension_index", format!("L=[1...{n}]\nM=[L[k]*2+1 for k=[1...{n}]]\ntotal(M)")),
            ("elementwise", format!("L=[1...{n}]\nM=sin(L/100)*L^2-L/3+abs(L-{})\ntotal(M)", n / 2)),
            ("sort_unique", format!("L=[1...{n}]\nM=mod(L*7919,{})\ncount(unique(sort(M)))", (n / 3).max(2))),
            ("stats", format!("L=sin([1...{n}])\nmean(L)+stdev(L)+median(L)+max(L)-min(L)")),
        ];
        for (name, doc) in cases {
            let sources: Vec<String> = doc.split('\n').map(str::to_string).collect();
            bench_request(c, "list", format!("{name}/{n}"), scene_request(&sources, options(200, 24, 24)));
        }
    }
}

fn recursion(c: &mut Criterion) {
    for depth in [10usize, 50, 100] {
        let doc = vec!["g(m,k)={m=0:0,g(m-1,k)+k}".to_string(), format!("g({depth},2)")];
        bench_request(c, "recursion", format!("linear/{depth}"), scene_request(&doc, options(200, 24, 24)));
        let doc = vec![
            "r(m,k)={m=0:1,r(m-1,k)/k+1}".to_string(),
            format!("r({depth},2)"),
        ];
        bench_request(c, "recursion", format!("piecewise_fn/{depth}"), scene_request(&doc, options(200, 24, 24)));
        let doc = vec![
            "h(m,k)={m=0:k,h(m-1,k+1)}".to_string(),
            format!("h({depth},0)"),
        ];
        bench_request(c, "recursion", format!("accumulator/{depth}"), scene_request(&doc, options(200, 24, 24)));
    }
}

/// Mixed-family documents: families cycle so no single curve dominates.
fn generated_document(n: usize) -> Vec<String> {
    (0..n)
        .map(|k| {
            let (a, b, c) = ((k % 5) + 1, (k % 7) + 1, k as f64 / 10.0);
            match k % 8 {
                0 => format!("y=sin(x+{c})+{b}/4"),
                1 => format!("y={a}x^2-{c}"),
                2 => format!("x^2+y^2={}", 1 + k % 11),
                3 => format!("({a}cos(t),{b}sin({}t))", 2 + k % 3),
                4 => format!("r={a}+cos({b}theta)"),
                5 => format!("y={a}/(x+{c})"),
                6 => format!("y<cos(x)+{c}"),
                _ => format!("y=abs(x-{c})"),
            }
        })
        .collect()
}

fn documents(c: &mut Criterion) {
    for n in [50usize, 200] {
        bench_request(c, "document", format!("graphs/{n}"),
            scene_request(&generated_document(n), options(800, 128, 24)));
    }
    // Several sliders, each driving a different family; re-evaluated with each slider moved.
    let sliders = |a: f64| vec![
        format!("a={a}"), "b=2".into(), "c=1".into(), "d=3".into(),
        "y=a*sin(x)".into(), "y=cos(b*x)".into(), "x^2+y^2=d".into(),
        "(c+cos(t),sin(b*t))".into(), "y=sum(sin(n*x)/n,n,1,5)+c".into(),
        "r=a+cos(d*theta)".into(), "y<sin(x)+c".into(),
    ];
    bench_request(c, "document", "multi_slider", scene_request(&sliders(1.0), options(800, 128, 24)));
    // Slider drag: a sequence of requests differing in one value.
    let reqs: Vec<String> = (0..20).map(|i| scene_request(&sliders(i as f64 / 4.0), options(800, 128, 24))).collect();
    checked(&reqs[0]);
    let mut g = c.benchmark_group("document");
    g.throughput(Throughput::Elements(reqs.len() as u64));
    g.bench_function("multi_slider_drag_20_frames", |b| {
        b.iter(|| for r in &reqs { black_box(execute_json(r).unwrap()); })
    });
    g.finish();
}

/// Preparing the document a slider tick produces: in full, and from the previous
/// preparation (`prepare_incremental`), over a document where one slider drives a few
/// rows among many that do not read it.
fn prepare_slider_ticks(c: &mut Criterion) {
    use locus_core::document::{Document, ExpressionRow};
    use locus_core::scene::{prepare, prepare_incremental};
    let document = |a: usize| {
        let mut sources = vec![format!("a={}", a as f64 / 4.0), "d=2a".to_string(), "y=d*x".to_string()];
        sources.extend(generated_document(200));
        sources.extend((0..40).map(|k| format!("L{k}=sum([1...{}]^2)", 200 + k)));
        Document {
            expressions: sources
                .into_iter()
                .enumerate()
                .map(|(i, source)| ExpressionRow { id: format!("r{i}"), source, disabled: false })
                .collect(),
            ..Document::default()
        }
    };
    let ticks: Vec<Document> = (0..20).map(document).collect();
    let mut g = c.benchmark_group("document");
    g.throughput(Throughput::Elements(ticks.len() as u64));
    g.bench_function("prepare_slider_20_ticks_full", |b| {
        b.iter(|| for d in &ticks { black_box(prepare(d, false).unwrap()); })
    });
    g.bench_function("prepare_slider_20_ticks_incremental", |b| {
        b.iter(|| {
            let mut state = None;
            for d in &ticks {
                let (scene, next) = prepare_incremental(state.as_ref(), d, false).unwrap();
                black_box(scene);
                state = Some(next);
            }
        })
    });
    g.finish();
}

fn value_size(_: &mut Criterion) {
    println!("size_of::<Value>() = {} bytes", std::mem::size_of::<Value>());
}

fn config() -> Criterion {
    Criterion::default()
        .sample_size(10)
        .warm_up_time(std::time::Duration::from_millis(300))
        .measurement_time(std::time::Duration::from_secs(2))
}

criterion_group! { name = benches; config = config();
    targets = value_size, scalar_shapes, curves_2d, implicit_2d, surfaces_3d, lists, recursion, documents, prepare_slider_ticks }
criterion_main!(benches);
