//! The engine's scalar functions against a reference: `tests/data/oracle.tsv` holds, for each
//! function and input, the true value rounded once to a double, computed by mpmath at 60 digits
//! (`scripts/tools/oracle.py` writes it). Inputs are chosen to hurt: zero, subnormals, domain
//! edges, overflow points, huge arguments such as sin(1e22).
//!
//! A row passes when the engine is within `ULPS` units in the last place of the reference, or
//! agrees that the value is infinite or not a real number. Rows it misses are listed in
//! `tests/data/oracle-known.txt`: a ratchet, as in `corpus.rs`. A new miss is a regression; a
//! listed row that now passes must be removed (run with `UPDATE_ORACLE=1` to rewrite the file
//! after reviewing the report this test prints). The point of listing a miss rather than loosening
//! the tolerance is that each one stays visible until it is fixed or explained.
use locus_core::api::on_engine_stack;
use locus_core::expression::{AngleMode, Context, Value, evaluate};
use std::collections::BTreeSet;

const ORACLE: &str = include_str!("data/oracle.tsv");
const KNOWN: &str = include_str!("data/oracle-known.txt");
/// Allowed distance from the reference, in units in the last place.
const ULPS: u64 = 4;

/// What the engine says: a real value (infinities included), or nothing.
fn engine(source: &str, x: f64, y: f64) -> Option<f64> {
    let mut context = Context { angle_mode: AngleMode::Radians, ..Context::default() };
    context.variables.insert("x".into(), Value::Number(x));
    context.variables.insert("y".into(), Value::Number(y));
    match evaluate(source, &context) {
        Ok(Value::Number(n)) if !n.is_nan() => Some(n),
        _ => None,
    }
}

/// How many doubles apart two finite values are (0 for the two zeros).
fn ulps(a: f64, b: f64) -> u64 {
    let order = |v: f64| {
        let bits = v.to_bits() as i64;
        if bits < 0 { i64::MIN - bits } else { bits }
    };
    order(a).abs_diff(order(b))
}

fn verdict(expected: &str, actual: Option<f64>) -> Result<(), String> {
    match (expected, actual) {
        ("undefined", None) => Ok(()),
        ("undefined", Some(v)) => Err(format!("should be undefined, engine gives {v:?}")),
        (_, None) => Err(format!("should be {expected}, engine gives undefined")),
        ("inf", Some(v)) if v == f64::INFINITY => Ok(()),
        ("-inf", Some(v)) if v == f64::NEG_INFINITY => Ok(()),
        ("inf" | "-inf", Some(v)) => Err(format!("should be {expected}, engine gives {v:?}")),
        (text, Some(v)) => {
            let want: f64 = text.parse().unwrap();
            if v.is_infinite() {
                return Err(format!("should be {want:e}, engine gives {v:?}"));
            }
            match ulps(want, v) {
                n if n <= ULPS => Ok(()),
                n => Err(format!("{n} ulps off: should be {want:e}, engine gives {v:e}")),
            }
        }
    }
}

#[test]
fn scalar_functions_match_the_reference() {
    let known: BTreeSet<&str> = KNOWN.lines().filter(|l| !l.starts_with('#') && !l.is_empty()).map(|l| l.split('\t').next().unwrap()).collect();
    let (mut misses, mut rows): (Vec<(String, String)>, usize) = (vec![], 0);
    on_engine_stack(|| {
        for line in ORACLE.lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
            let [expression, x, y, expected] = line.split('\t').collect::<Vec<_>>()[..] else { panic!("bad row: {line}") };
            let (xv, yv): (f64, f64) = (x.parse().unwrap(), y.parse().unwrap());
            rows += 1;
            if let Err(why) = verdict(expected, engine(expression, xv, yv)) {
                misses.push((format!("{expression} at x={x} y={y}"), why));
            }
        }
    });
    let current: BTreeSet<&str> = misses.iter().map(|(k, _)| k.as_str()).collect();
    if std::env::var_os("UPDATE_ORACLE").is_some() {
        let body: String = misses.iter().map(|(k, why)| format!("{k}\t{why}\n")).collect();
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/oracle-known.txt");
        std::fs::write(path, format!("# Rows the engine misses (see oracle.rs). Regenerate with UPDATE_ORACLE=1.\n{body}")).unwrap();
        println!("{rows} rows, {} misses written", misses.len());
        return;
    }
    let new: Vec<_> = misses.iter().filter(|(k, _)| !known.contains(k.as_str())).collect();
    let fixed: Vec<_> = known.iter().filter(|k| !current.contains(**k)).collect();
    assert!(new.is_empty(), "{} new misses against the reference ({rows} rows):\n{}", new.len(),
        new.iter().map(|(k, why)| format!("  {k}: {why}")).collect::<Vec<_>>().join("\n"));
    assert!(fixed.is_empty(), "{} listed misses now pass; remove them from oracle-known.txt (UPDATE_ORACLE=1):\n  {}",
        fixed.len(), fixed.iter().map(|k| k.to_string()).collect::<Vec<_>>().join("\n  "));
}
