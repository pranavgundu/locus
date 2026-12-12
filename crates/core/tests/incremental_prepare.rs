//! Differential test: preparing an edited document incrementally must give exactly
//! what preparing it from scratch gives, over random sequences of edits.

use locus_core::document::{Document, ExpressionRow};
use locus_core::expression::{AngleMode, RandomMode, Value};
use locus_core::scene::{PrepareState, prepare, prepare_incremental};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }
}

/// Rows of every kind that matters to reuse: sliders, chains of dependencies, functions
/// and uses of them, curves, implicit products across a number and a name, lists,
/// randomness, forward references, cycles, unknown names, colors and regressions.
const TEMPLATES: &[&str] = &[
    "a=1",
    "a=2.5",
    "b=0.5",
    "b=-3",
    "n=4",
    "n=7",
    "c=a+b",
    "d=2a",
    "e=c*d",
    "L=[1...n]",
    "s=sum(L)",
    "m=mean(L)",
    "u=sort(L)",
    "f(x)=ax+b",
    "f(x)=x^2+n",
    "g(x)=f(x)^2",
    "h(x)=sin(x)+n",
    "y=f(x)",
    "y=g(x)+c",
    "y=2a x",
    "y=h(x)",
    "y=0.5a x",
    "y=x^2",
    "x=a",
    "r=1+a cos(theta)",
    "0.5a",
    "3x2",
    "2+3",
    "t^2",
    "w=mod(12t,1)",
    "p=(a,b)",
    "q=(L,L^2)",
    "k=random()",
    "k2=random(5)",
    "z1=z2+1",
    "z2=z1",
    "v1=qq+1",
    "qq=a",
    "a1=1/0",
    "x1=[1,2,3,4]",
    "y1=[2.1,3.9,6.2,7.8]",
    "y1~mx1+k0",
    "f(a)=a+1",
    "cplx=(1+2i)^a",
    "F(z)=z^2",
    "y=n",
    "L=[1...a]",
    "x^2+y^2=a",
    "garbage((",
];

fn row(id: String, source: &str) -> ExpressionRow {
    ExpressionRow { id, source: source.into(), disabled: false }
}

fn random_document(rng: &mut Rng, next_id: &mut usize) -> Document {
    let mut document = Document::default();
    for _ in 0..3 + rng.below(9) {
        *next_id += 1;
        let source = TEMPLATES[rng.below(TEMPLATES.len())];
        document.expressions.push(row(format!("r{next_id}"), source));
    }
    document
}

fn edit(rng: &mut Rng, document: &mut Document, next_id: &mut usize) {
    let rows = document.expressions.len();
    match rng.below(14) {
        // A slider tick: the common edit.
        0..=3 => {
            let sliders: Vec<usize> = (0..rows)
                .filter(|&i| {
                    let source = &document.expressions[i].source;
                    ["a=", "b=", "n="].iter().any(|p| source.starts_with(p))
                        && source[2..].parse::<f64>().is_ok()
                })
                .collect();
            if let Some(&i) = sliders.get(rng.below(sliders.len().max(1))) {
                let name = &document.expressions[i].source[..2].to_string();
                let value = ["0", "-0", "1", "2.5", "-1", "3", "0.25", "7"][rng.below(8)];
                document.expressions[i].source = format!("{name}{value}");
            }
        }
        4 | 5 if rows > 0 => {
            let i = rng.below(rows);
            document.expressions[i].source = TEMPLATES[rng.below(TEMPLATES.len())].into();
        }
        6 => {
            *next_id += 1;
            let at = rng.below(rows + 1);
            document
                .expressions
                .insert(at, row(format!("r{next_id}"), TEMPLATES[rng.below(TEMPLATES.len())]));
        }
        7 if rows > 1 => {
            document.expressions.remove(rng.below(rows));
        }
        8 if rows > 1 => {
            let (i, j) = (rng.below(rows), rng.below(rows));
            document.expressions.swap(i, j);
        }
        9 if rows > 0 => {
            let i = rng.below(rows);
            document.expressions[i].disabled = !document.expressions[i].disabled;
        }
        10 => match rng.below(6) {
            0 => document.random_seed = rng.next() % 4,
            1 => {
                document.angle_mode =
                    if rng.chance(50) { AngleMode::Degrees } else { AngleMode::Radians }
            }
            2 => document.complex_mode = !document.complex_mode,
            3 => document.three_d = !document.three_d,
            4 => {
                document.random_mode =
                    if rng.chance(50) { RandomMode::LegacyStream } else { RandomMode::Desmos }
            }
            _ => {
                let name = ["a", "n", "k0", "qq"][rng.below(4)];
                if rng.chance(70) {
                    document.variables.insert(name.into(), Value::Number(rng.below(5) as f64));
                } else {
                    document.overrides.insert(name.into(), Value::Number(rng.below(5) as f64));
                }
            }
        },
        // Folders only hide graphs.
        11 if rows > 0 => {
            let id = document.expressions[rng.below(rows)].id.clone();
            if let Some(at) = document.hidden_graphs.iter().position(|h| *h == id) {
                document.hidden_graphs.remove(at);
            } else {
                document.hidden_graphs.push(id);
            }
        }
        12 if rows > 0 => {
            let id = document.expressions[rng.below(rows)].id.clone();
            if rng.chance(50) {
                document.colors.insert(id, "hsv(360a,1,1)".into());
            } else {
                document.colors.remove(&id);
            }
        }
        // Reuse an id for a different row.
        13 if rows > 0 => {
            let id = document.expressions[rng.below(rows)].id.clone();
            document.expressions.push(row(id, TEMPLATES[rng.below(TEMPLATES.len())]));
        }
        _ => {}
    }
}

fn json(scene: &impl serde::Serialize) -> serde_json::Value {
    serde_json::to_value(scene).unwrap()
}

#[test]
fn incremental_preparation_equals_full_preparation() {
    let (mut steps, mut reused, mut rows_reused) = (0, 0, 0);
    for seed in 0..120u64 {
        let mut rng = Rng(seed * 7919 + 1);
        let mut next_id = 0;
        let mut document = random_document(&mut rng, &mut next_id);
        let mut state: Option<PrepareState> = None;
        for step in 0..30 {
            let full = prepare(&document, false);
            let incremental = prepare_incremental(state.as_ref(), &document, false);
            match (full, incremental) {
                (Ok(full), Ok((scene, next))) => {
                    assert_eq!(
                        json(&scene),
                        json(&full),
                        "seed {seed} step {step}: {:#?}",
                        document.expressions
                    );
                    steps += 1;
                    if next.reused_rows() > 0 {
                        reused += 1;
                        rows_reused += next.reused_rows();
                    }
                    state = Some(next);
                }
                (Err(full), Err(incremental)) => assert_eq!(full, incremental),
                (full, incremental) => panic!(
                    "seed {seed} step {step}: {:?} vs {:?}",
                    full.map(|_| ()),
                    incremental.map(|_| ())
                ),
            }
            for _ in 0..1 + rng.below(3) {
                edit(&mut rng, &mut document, &mut next_id);
            }
        }
    }
    assert!(reused > steps / 10, "reuse happened in {reused} of {steps} steps");
    eprintln!("{reused} of {steps} steps reused {rows_reused} rows");
}

/// A slider tick re-evaluates the rows that read the slider and nothing else.
#[test]
fn a_slider_tick_reuses_unrelated_rows() {
    let document = |a: &str| Document {
        expressions: [
            ("s", format!("a={a}")),
            ("c", "c=2a".into()),
            ("g", "y=c x".into()),
            ("o", "o=[1...50]".into()),
            ("p", "y=sin(x)".into()),
            ("q", "q=sum(o)".into()),
        ]
        .into_iter()
        .map(|(id, source)| row(id.into(), &source))
        .collect(),
        ..Document::default()
    };
    let (_, state) = prepare_incremental(None, &document("1"), false).unwrap();
    let next = document("2");
    let (scene, state) = prepare_incremental(Some(&state), &next, false).unwrap();
    assert_eq!(state.reused_rows(), 3);
    assert_eq!(json(&scene), json(&prepare(&next, false).unwrap()));
}

/// A variable moving 0.0 -> -0.0 changes what `1/a` is (+inf vs -inf), so rows reading
/// it must not be reused from the earlier preparation (`0.0 == -0.0` must not count
/// as "unchanged"). Covers both the variable and the override maps.
#[test]
fn signed_zero_variable_change_is_not_reused() {
    for use_override in [false, true] {
        let build = |zero: f64| {
            let mut document = Document::default();
            document.expressions.push(row("r1".into(), "p=1/a"));
            document.expressions.push(row("r2".into(), "q=p+1"));
            document.expressions.push(row("r3".into(), "(a, p)"));
            let map = if use_override { &mut document.overrides } else { &mut document.variables };
            map.insert("a".into(), Value::Number(zero));
            document
        };
        let first = build(0.0);
        let second = build(-0.0);
        let (_, state) = prepare_incremental(None, &first, false).unwrap();
        let (scene, next) = prepare_incremental(Some(&state), &second, false).unwrap();
        assert_eq!(next.reused_rows(), 0, "override={use_override}: stale rows reused");
        let full = prepare(&second, false).unwrap();
        assert_eq!(json(&scene), json(&full), "override={use_override}");
    }
}
