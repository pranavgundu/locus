//! Golden JSON for every `Value` variant. The file pins the wire format so
//! that changes to the in-memory layout of `Value` cannot alter it.
//! Regenerate deliberately with `UPDATE_VALUE_GOLDEN=1`.

use locus_core::expression::{Context, Value, evaluate};

fn eval(source: &str) -> Value {
    evaluate(source, &Context::default()).unwrap_or_else(|e| panic!("{source}: {e}"))
}

fn samples() -> Vec<(&'static str, Value)> {
    let n = Value::Number;
    let mut out: Vec<(&'static str, Value)> = vec![
        ("number", n(1.5)),
        ("number_inf", n(f64::INFINITY)),
        ("number_neg_inf", n(f64::NEG_INFINITY)),
        ("bool", Value::Bool(true)),
        ("undefined", Value::Undefined),
        ("complex", Value::Complex(1.0, -2.0)),
        ("empty_list", Value::List(vec![])),
        (
            "list_with_infinities",
            Value::List(vec![n(1.0), n(f64::INFINITY), n(f64::NEG_INFINITY), n(-0.25)]),
        ),
        (
            "nested_list",
            Value::List(vec![
                Value::List(vec![n(1.0), n(2.0)]),
                Value::List(vec![]),
                Value::Point(1.0, 2.0),
                Value::Undefined,
            ]),
        ),
        ("point", Value::Point(1.0, 2.0)),
        ("point3", Value::Point3(1.0, 2.0, 3.0)),
        (
            "vector",
            Value::Vector {
                start: Box::new(Value::Point(0.0, 0.0)),
                end: Box::new(Value::Point(1.0, 2.0)),
            },
        ),
    ];
    let evaluated: &[(&'static str, &str)] = &[
        ("line", "line((0,0),(1,2))"),
        ("arc", "arc((1,0),(0,1),(-1,0))"),
        ("angle", "angle((1,0),(0,0),(0,1))"),
        ("matrix", "matrix([[1,2],[3,4]])"),
        ("circle", "circle((1,2),3)"),
        ("polygon", "polygon((0,0),(1,0),(0,1))"),
        ("sphere", "sphere((1,2,3),4)"),
        ("triangle", "triangle((0,0),(1,0),(0,1))"),
        ("color", "rgb(10,20,30)"),
        ("tone", "tone(440)"),
        ("distribution", "normaldist(0,1)"),
        ("mvn", "normaldist([0,0],matrix([[1,0],[0,1]]))"),
        ("discrete", "discretedist([1,3])"),
        ("inference", "ttest([1,2,3,5])"),
        ("stats", "stats([2,4,4,7,9])"),
        ("plot", "histogram([1,2,2,3,5],1)"),
        ("list_of_shapes", "[line((0,0),(1,2)),line((1,1),(2,5))]"),
    ];
    for (name, src) in evaluated {
        out.push((name, eval(src)));
    }
    out
}

const GOLDEN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/value_json.json");

fn render() -> String {
    let map: Vec<(String, serde_json::Value)> = samples()
        .into_iter()
        .map(|(k, v)| (k.to_string(), serde_json::to_value(&v).unwrap()))
        .collect();
    let mut obj = serde_json::Map::new();
    for (k, v) in map {
        obj.insert(k, v);
    }
    let mut s = serde_json::to_string_pretty(&serde_json::Value::Object(obj)).unwrap();
    s.push('\n');
    s
}

#[test]
fn value_json_matches_golden() {
    let actual = render();
    if std::env::var("UPDATE_VALUE_GOLDEN").is_ok() {
        std::fs::write(GOLDEN, &actual).unwrap();
    }
    let expected = std::fs::read_to_string(GOLDEN).expect("golden file");
    assert_eq!(actual, expected);
}

#[test]
fn value_json_round_trips() {
    for (name, value) in samples() {
        let text = serde_json::to_string(&value).unwrap();
        let back: Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(back, value, "{name}");
        assert_eq!(serde_json::to_string(&back).unwrap(), text, "{name}");
    }
}
