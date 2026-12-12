use locus_core::{
    document::{Document, ExpressionRow},
    graphing::{SamplingOptions, Viewport},
    scene,
};
use std::time::Instant;
fn median(mut f: impl FnMut(), runs: usize) -> f64 {
    f();
    let mut samples: Vec<_> = (0..runs)
        .map(|_| {
            let t = Instant::now();
            f();
            t.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    samples.sort_by(f64::total_cmp);
    samples[samples.len() / 2]
}
fn main() {
    let cpus = std::thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1);
    let serial = rayon::ThreadPoolBuilder::new()
        .num_threads(1)
        .build()
        .unwrap();
    let parallel = rayon::ThreadPoolBuilder::new()
        .num_threads(cpus)
        .build()
        .unwrap();
    let v = Viewport {
        x_min: -10.0,
        x_max: 10.0,
        y_min: -10.0,
        y_max: 10.0,
    };
    println!("Native CPU threads: {cpus}");
    for (label, sources) in [
        ("single implicit", vec!["sin(x)=cos(y)"]),
        (
            "eight implicit",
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
        ("dense implicit", vec!["sin(4x)=cos(4y)"]),
    ] {
        let document = Document {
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
        };
        let prepared = scene::prepare(&document, false).unwrap();
        let mut samples = [0.0; 2];
        for (i, pool) in [&serial, &parallel].iter().enumerate() {
            samples[i] = median(
                || {
                    pool.install(|| {
                        std::hint::black_box(
                            scene::sample(&prepared, v, SamplingOptions::default()).unwrap(),
                        );
                    })
                },
                25,
            );
        }
        println!(
            "{label:<20} 1 thread {:>8.3} ms  {cpus} threads {:>8.3} ms  {:>5.2}x",
            samples[0],
            samples[1],
            samples[0] / samples[1]
        );
    }
    let n = 192;
    let a = locus_core::matrix::Matrix::new(
        (0..n)
            .map(|i| (0..n).map(|j| ((i + j) as f64).sin()).collect())
            .collect(),
    )
    .unwrap();
    let one = median(
        || {
            serial.install(|| {
                std::hint::black_box(a.multiply(&a).unwrap());
            })
        },
        15,
    );
    let many = median(
        || {
            parallel.install(|| {
                std::hint::black_box(a.multiply(&a).unwrap());
            })
        },
        15,
    );
    println!(
        "matrix 192 x 192     1 thread {one:>8.3} ms  {cpus} threads {many:>8.3} ms  {:>5.2}x",
        one / many
    );
}
