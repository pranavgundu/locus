//! Differential tests: the optimised register tape and the block evaluator must match
//! the unoptimised tree evaluator bit for bit, on random trees and awkward values.

use super::*;
use super::run::BLOCK;
use std::sync::Arc;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len())]
    }
}

const CONSTS: &[f64] = &[
    0.0,
    -0.0,
    1.0,
    -1.0,
    2.0,
    -2.0,
    3.0,
    0.5,
    -0.5,
    1.0 / 3.0,
    2.0 / 3.0,
    -1.0 / 3.0,
    10.0,
    100.0,
    1e-308,
    1e308,
    -1e308,
    f64::INFINITY,
    f64::NEG_INFINITY,
    f64::MIN_POSITIVE,
    std::f64::consts::PI,
    7.25,
    -7.25,
];

const INPUTS: &[f64] = &[
    0.0,
    -0.0,
    1.0,
    -1.0,
    0.5,
    -0.5,
    2.0,
    3.0,
    -2.0,
    -3.0,
    1e-308,
    1e308,
    -1e308,
    7.25,
    89.99,
    0.137,
    -2.5,
    4.0,
    f64::NAN,
    f64::INFINITY,
    f64::NEG_INFINITY,
];

const F1S: &[F1] = &[
    F1::Sin,
    F1::Cos,
    F1::Tan,
    F1::Csc,
    F1::Sec,
    F1::Cot,
    F1::Asin,
    F1::Acos,
    F1::Atan,
    F1::Acsc,
    F1::Asec,
    F1::Acot,
    F1::Sinh,
    F1::Cosh,
    F1::Tanh,
    F1::Asinh,
    F1::Acosh,
    F1::Atanh,
    F1::Csch,
    F1::Sech,
    F1::Coth,
    F1::Sqrt,
    F1::Cbrt,
    F1::IsDefined,
    F1::Sign,
    F1::Abs,
    F1::Floor,
    F1::Ceil,
    F1::Round,
    F1::Trunc,
    F1::Exp,
    F1::Ln,
    F1::Log10,
    F1::Log2,
    F1::Erf,
    F1::Erfc,
];
const F2S: &[F2] = &[
    F2::Atan2,
    F2::Atan2Degrees,
    F2::LogBase,
    F2::Mod,
    F2::Pow,
    F2::NthRoot,
    F2::Round,
];
const BINS: &[Bin] = &[Bin::Add, Bin::Sub, Bin::Mul, Bin::Div, Bin::Rem, Bin::Pow];
const CMPS: &[Cmp] = &[Cmp::Eq, Cmp::Ne, Cmp::Lt, Cmp::Le, Cmp::Gt, Cmp::Ge];

struct Gen {
    rng: Rng,
    slots: usize,
    loops: bool,
    integrals: bool,
}

impl Gen {
    fn leaf(&mut self, scope: &[usize]) -> Node {
        if self.rng.below(3) == 0 {
            Node::Const(self.rng.pick(CONSTS))
        } else {
            Node::Slot(self.rng.pick(scope))
        }
    }

    fn bound(&mut self, scope: &[usize], depth: usize) -> Node {
        if self.rng.below(5) == 0 {
            self.node(scope, depth)
        } else {
            Node::Const(self.rng.pick(&[-3.0, -1.0, 0.0, 1.0, 2.0, 4.5, 6.0, 8.0]))
        }
    }

    fn node(&mut self, scope: &[usize], depth: usize) -> Node {
        if depth == 0 {
            return self.leaf(scope);
        }
        let d = depth - 1;
        let sub = |g: &mut Gen| Box::new(g.node(scope, d));
        match self.rng.below(24) {
            0 | 1 => self.leaf(scope),
            2 => Node::Neg(sub(self)),
            3..=5 => Node::Bin(self.rng.pick(BINS), sub(self), sub(self)),
            6 => Node::Cmp(self.rng.pick(CMPS), sub(self), sub(self)),
            7 => {
                let n = 2 + self.rng.below(2);
                let operands = (0..n).map(|_| self.node(scope, d)).collect();
                let ops = (0..n - 1).map(|_| self.rng.pick(CMPS)).collect();
                Node::Chain(operands, ops)
            }
            8 => Node::And(sub(self), sub(self)),
            9 => Node::Or(sub(self), sub(self)),
            10..=12 => Node::F1(self.rng.pick(F1S), self.rng.below(4) == 0, sub(self)),
            13 | 14 => Node::F2(self.rng.pick(F2S), sub(self), sub(self)),
            15 => {
                let n = 1 + self.rng.below(3);
                Node::MinMax(
                    self.rng.below(2) == 0,
                    (0..n).map(|_| self.node(scope, d)).collect(),
                )
            }
            16 | 17 => {
                let n = 1 + self.rng.below(3);
                let mut branches = Vec::new();
                for i in 0..n {
                    let default = i == n - 1 && self.rng.below(2) == 0;
                    let condition = (!default).then(|| self.node(scope, d));
                    branches.push((condition, self.node(scope, d)));
                }
                Node::Piece(branches)
            }
            18 | 19 => {
                let n = 1 + self.rng.below(2);
                let mut inner = scope.to_vec();
                let mut bindings = Vec::new();
                for _ in 0..n {
                    let value = self.node(&inner, d);
                    let slot = self.slots;
                    self.slots += 1;
                    inner.push(slot);
                    bindings.push((slot, value));
                }
                Node::Let(bindings, Box::new(self.node(&inner, d)))
            }
            20 if self.loops => {
                let slot = self.slots;
                self.slots += 1;
                let mut inner = scope.to_vec();
                inner.push(slot);
                let step = (self.rng.below(3) == 0)
                    .then(|| Box::new(Node::Const(self.rng.pick(&[1.0, 2.0, -1.0, 0.0, 0.5]))));
                Node::Series {
                    body: Box::new(self.node(&inner, d)),
                    slot,
                    lo: Box::new(self.bound(scope, d)),
                    hi: Box::new(self.bound(scope, d)),
                    step,
                    product: self.rng.below(3) == 0,
                    list_divisor: (self.rng.below(3) == 0).then(|| self.rng.pick(&[1.0, 4.0])),
                }
            }
            21 if self.integrals => {
                let slot = self.slots;
                self.slots += 1;
                let mut inner = scope.to_vec();
                inner.push(slot);
                Node::Integral {
                    body: Box::new(self.node(&inner, d.min(2))),
                    slot,
                    lo: Box::new(self.bound(scope, 1)),
                    hi: Box::new(self.bound(scope, 1)),
                    max_evaluations: 300,
                }
            }
            22 => {
                let values: Vec<f64> = (0..1 + self.rng.below(4))
                    .map(|_| self.rng.pick(CONSTS))
                    .collect();
                let (lo, hi) = values
                    .iter()
                    .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| {
                        (a.min(*v), b.max(*v))
                    });
                let values: Arc<[f64]> = values.into();
                Node::Lookup(values, Bound::new(lo, hi), sub(self))
            }
            // Repeating a subtree (as inlined functions do) exercises sharing.
            _ => {
                let shared = self.node(scope, d);
                Node::Bin(
                    self.rng.pick(BINS),
                    Box::new(shared.clone()),
                    Box::new(Node::F1(self.rng.pick(F1S), false, Box::new(shared))),
                )
            }
        }
    }
}

fn program(seed: u64, depth: usize, loops: bool, integrals: bool) -> FastProgram {
    let mut g = Gen {
        rng: Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1),
        slots: 2,
        loops,
        integrals,
    };
    let root = g.node(&[0, 1], depth);
    FastProgram::from_root(root, g.slots, 2, false)
}

fn bits(v: Option<f64>) -> Option<u64> {
    v.map(f64::to_bits)
}

fn check(p: &FastProgram, label: &str) {
    let mut points = Vec::new();
    for &x in INPUTS {
        for &y in &[0.0, -1.0, 2.5, 1e308, f64::NAN] {
            points.push([x, y]);
        }
    }
    let mut scratch = vec![f64::NAN; p.scratch_len()];
    let xs: Vec<f64> = points.iter().map(|p| p[0]).collect();
    let ys: Vec<f64> = points.iter().map(|p| p[1]).collect();
    let mut out = vec![0.0; points.len()];
    let mut valid = vec![false; points.len()];
    assert!(p.eval_block(&[&xs, &ys], &mut out, &mut valid));
    for (i, pt) in points.iter().enumerate() {
        let reference = bits(p.eval_tree(pt));
        // Stale NaN in the scratch must not leak into a result.
        scratch.fill(f64::NAN);
        let tape = bits(p.eval_with_scratch(pt, &mut scratch));
        assert_eq!(tape, reference, "{label}: tape at {pt:?}\n{:?}", p.root);
        assert_eq!(bits(p.eval(pt)), reference, "{label}: eval at {pt:?}");
        let block = valid[i].then_some(out[i]).map(f64::to_bits);
        assert_eq!(block, reference, "{label}: block at {pt:?}\n{:?}", p.root);
        if !valid[i] {
            assert!(out[i].is_nan());
        }
    }
}

#[test]
fn random_straight_line_trees_match_the_tree_evaluator() {
    for seed in 1..=1500 {
        let depth = 1 + (seed as usize % 6);
        check(&program(seed, depth, false, false), &format!("seed {seed}"));
    }
}

#[test]
fn random_trees_with_sums_products_and_integrals_match_the_tree_evaluator() {
    for seed in 5000..5500 {
        let depth = 2 + (seed as usize % 4);
        check(&program(seed, depth, true, false), &format!("seed {seed}"));
    }
    for seed in 9000..9040 {
        check(&program(seed, 3, true, true), &format!("seed {seed}"));
    }
}

#[test]
fn block_evaluation_spans_blocks_and_ragged_tails() {
    let p = program(77, 4, false, false);
    for n in [0, 1, 7, BLOCK - 1, BLOCK, BLOCK + 1, 3 * BLOCK + 5] {
        let xs: Vec<f64> = (0..n).map(|i| (i as f64 - 40.0) * 0.173).collect();
        let ys: Vec<f64> = (0..n).map(|i| ((i * 7) % 13) as f64 - 6.0).collect();
        let mut out = vec![1.0; n];
        let mut valid = vec![true; n];
        assert!(p.eval_block(&[&xs, &ys], &mut out, &mut valid));
        for i in 0..n {
            let expected = bits(p.eval_tree(&[xs[i], ys[i]]));
            assert_eq!(valid[i].then_some(out[i]).map(f64::to_bits), expected, "n={n} i={i}");
        }
    }
    // Mismatched shapes fill every lane undefined.
    let mut out = [1.0; 3];
    let mut valid = [true; 3];
    assert!(!p.eval_block(&[&[1.0; 3], &[1.0; 2]], &mut out, &mut valid));
    assert!(valid.iter().all(|v| !v) && out.iter().all(|v| v.is_nan()));
}

#[test]
fn constant_exponent_matches_real_power_for_every_base_sign() {
    let exponents = [
        0.0, 1.0, 2.0, 3.0, -1.0, -2.0, 0.5, -0.5, 1.0 / 3.0, 2.0 / 3.0, -1.0 / 3.0, 0.2,
        1.5, 2.5, 1e-9, 123.456, 1e10, 1e300, f64::INFINITY, f64::NEG_INFINITY, -0.0,
    ];
    let bases = [
        0.0, -0.0, 1.0, -1.0, 2.0, -2.0, 0.5, -0.5, 8.0, -8.0, 1e-300, -1e-300, 1e300, -1e300,
        f64::INFINITY, f64::NEG_INFINITY,
    ];
    for &y in &exponents {
        let p = FastProgram::from_root(
            Node::Bin(Bin::Pow, Box::new(Node::Slot(0)), Box::new(Node::Const(y))),
            1,
            1,
            false,
        );
        assert!(matches!(p.tape().code[0], run::Op::PowConst { .. }) || y.is_nan());
        for &x in &bases {
            assert_eq!(bits(p.eval(&[x])), bits(p.eval_tree(&[x])), "{x} ^ {y}");
        }
    }
}

#[test]
fn the_optimiser_folds_shares_and_hoists() {
    // 2*3+x folds its constant part; sin(x) twice is computed once.
    let x = || Box::new(Node::Slot(0));
    let sin = || Box::new(Node::F1(F1::Sin, false, x()));
    let root = Node::Bin(
        Bin::Add,
        Box::new(Node::Bin(Bin::Mul, sin(), sin())),
        Box::new(Node::Bin(
            Bin::Mul,
            Box::new(Node::Const(2.0)),
            Box::new(Node::Const(3.0)),
        )),
    );
    let p = FastProgram::from_root(root, 1, 1, false);
    assert_eq!(p.tape().code.len(), 3, "{:?}", p.tape().code);
    // The invariant cos(x) leaves the sum; only the k-dependent product stays inside.
    let body = Node::Bin(
        Bin::Mul,
        Box::new(Node::Slot(2)),
        Box::new(Node::F1(F1::Cos, false, x())),
    );
    let root = Node::Series {
        body: Box::new(body),
        slot: 2,
        lo: Box::new(Node::Const(1.0)),
        hi: Box::new(Node::Const(5.0)),
        step: None,
        product: false,
        list_divisor: None,
    };
    let p = FastProgram::from_root(root, 3, 2, false);
    assert!(matches!(p.tape().code[0], run::Op::F1 { .. }), "{:?}", p.tape().code);
    let run::Op::Series(series) = &p.tape().code[1] else {
        panic!("{:?}", p.tape().code)
    };
    assert_eq!(series.code.len(), 1);
    check(&p, "hoist");
}

/// Slots past the dependency bit budget share one bit; a loop rewriting one such slot must
/// not make a value reading another look loop-invariant.
#[test]
fn many_slots_do_not_confuse_loop_invariance() {
    let inner = Node::Series {
        body: Box::new(Node::Bin(
            Bin::Mul,
            Box::new(Node::Slot(99)),
            Box::new(Node::Slot(100)),
        )),
        slot: 99,
        lo: Box::new(Node::Const(1.0)),
        hi: Box::new(Node::Const(2.0)),
        step: None,
        product: false,
        list_divisor: None,
    };
    let root = Node::Series {
        body: Box::new(inner),
        slot: 100,
        lo: Box::new(Node::Const(1.0)),
        hi: Box::new(Node::Const(3.0)),
        step: None,
        product: false,
        list_divisor: None,
    };
    let p = FastProgram::from_root(root, 101, 2, false);
    // sum over k=1..3 of k * (1 + 2)
    assert_eq!(p.eval(&[0.0, 0.0]), Some(18.0), "{:?}", p.tape().code);
    assert_eq!(p.eval_tree(&[0.0, 0.0]), Some(18.0));
}

/// `cargo test -p locus-core --release tape_speed -- --ignored --nocapture`
#[test]
#[ignore]
fn tape_speed() {
    use crate::expression::{Context, compile};
    let cases = [
        "x^7-3x^5+2x^3-x+1+(x^2+1)^3",
        "sin(x)*exp(-x^2/20)+cos(3x)/(1+abs(sin(x)))+ln(x^2+1)",
        "{x<-5:x^2/10,x<0:sin(x),x<5:abs(x)-2,sqrt(x)}",
        "sum(sin(n*x)/n,n,1,30)",
        "x^2+y^2-(sin(x)+cos(y))^2",
        "sin(x)^2+cos(x)^2+x^(1/3)+x^2.5",
    ];
    for source in cases {
        let ast = compile(source).unwrap();
        let p = FastProgram::compile(&ast, &["x", "y"], &[], &Context::default())
            .expect("lowers");
        let n = 200_000;
        let xs: Vec<f64> = (0..n).map(|i| (i as f64 / n as f64 - 0.5) * 20.0).collect();
        let ys: Vec<f64> = xs.iter().map(|x| x * 0.37).collect();
        let time = |f: &mut dyn FnMut() -> f64| {
            let t = std::time::Instant::now();
            let mut acc = 0.0;
            for _ in 0..5 {
                acc += f();
            }
            std::hint::black_box(acc);
            t.elapsed().as_nanos() as f64 / (5 * n) as f64
        };
        let tree = time(&mut || xs.iter().zip(&ys).map(|(x, y)| p.eval_tree(&[*x, *y]).unwrap_or(0.0)).sum());
        let mut scratch = vec![0.0; p.scratch_len()];
        let tape = time(&mut || {
            xs.iter().zip(&ys).map(|(x, y)| p.eval_with_scratch(&[*x, *y], &mut scratch).unwrap_or(0.0)).sum()
        });
        let (mut out, mut valid) = (vec![0.0; n], vec![false; n]);
        let block = time(&mut || {
            p.eval_block(&[&xs, &ys], &mut out, &mut valid);
            out.iter().filter(|v| !v.is_nan()).sum()
        });
        println!("{source:60} tree {tree:7.1} ns  tape {tape:7.1} ns  block {block:7.1} ns");
    }
}

// ---------------------------------------------------------------------------
// The two-lane block interpreter (`simd.rs`, run here through its portable emulation)
// against the scalar block interpreter.
// ---------------------------------------------------------------------------

use super::run::{Op, run_block_scalar};
use super::simd::{Emu, run_block as run_block_simd};

const AWKWARD: &[f64] = &[
    0.0,
    -0.0,
    1.0,
    -1.0,
    0.5,
    -2.5,
    1e-310,
    -1e-310,
    5e-324,
    1e308,
    -1e308,
    f64::MAX,
    f64::MIN_POSITIVE,
    f64::INFINITY,
    f64::NEG_INFINITY,
    f64::NAN,
    -f64::NAN,
    2.5,
    -3.0,
    7.0,
];

/// Equal as `eval_block` sees them: identical bits, with every NaN meaning "undefined".
fn same(a: f64, b: f64) -> bool {
    (a.is_nan() && b.is_nan()) || a.to_bits() == b.to_bits()
}

fn run_emu(code: &[Op], r: &mut [f64], n: usize) {
    run_block_simd::<Emu>(code, r, n, run_block_scalar);
}

#[test]
fn two_lane_interpreter_matches_scalar_on_every_vectorised_operation() {
    use super::{Bin, Cmp, F1};
    let reg = |i: usize| i as u32;
    // Inputs in registers 0..=2 (a, b, c); results from 3 up.
    let mut code = Vec::new();
    let mut next = 3;
    let mut push = |mk: &dyn Fn(u32) -> Op| {
        code.push(mk(reg(next)));
        next += 1;
    };
    push(&|d| Op::Neg { d, a: 0 });
    for op in [Bin::Add, Bin::Sub, Bin::Mul, Bin::Div, Bin::Rem, Bin::Pow] {
        push(&|d| Op::Bin { d, op, a: 0, b: 1 });
    }
    for c in [Cmp::Eq, Cmp::Ne, Cmp::Lt, Cmp::Le, Cmp::Gt, Cmp::Ge] {
        push(&|d| Op::Cmp { d, c, a: 0, b: 1 });
    }
    push(&|d| Op::And { d, a: 0, b: 1 });
    push(&|d| Op::Or { d, a: 0, b: 1 });
    push(&|d| Op::Sel { d, c: 2, t: 0, e: 1 });
    push(&|d| Op::IsDefined { d, a: 0 });
    for f in [F1::Sqrt, F1::Abs, F1::Floor, F1::Ceil, F1::Trunc, F1::Sin, F1::Exp] {
        push(&|d| Op::F1 { d, f, degrees: false, a: 0 });
        push(&|d| Op::F1 { d, f, degrees: true, a: 0 });
    }
    for max in [false, true] {
        push(&|d| Op::MinMax { d, max, args: Box::new([0, 1]) });
        push(&|d| Op::MinMax { d, max, args: Box::new([0, 1, 2]) });
        push(&|d| Op::MinMax { d, max, args: Box::new([]) });
    }
    push(&|d| Op::Mov { d, s: 1 });
    push(&|d| Op::Guard { d, v: 0, checks: Box::new([1, 2]) });
    // Chained use of earlier results, including a destination that reuses a source.
    code.push(Op::Bin { d: 0, op: Bin::Add, a: 0, b: 1 });
    code.push(Op::Neg { d: 1, a: 1 });
    let nregs = next as usize + 1;

    let m = AWKWARD.len();
    for n in [1, 2, 3, 5, 7, m * m % BLOCK, 255, BLOCK] {
        let mut a = vec![0.0; nregs * BLOCK];
        for l in 0..n {
            a[l] = AWKWARD[l % m];
            a[BLOCK + l] = AWKWARD[(l / m + l * 7) % m];
            a[2 * BLOCK + l] = AWKWARD[(l * 3 + 1) % m];
        }
        let mut b = a.clone();
        run_block_scalar(&code, &mut a, n);
        run_emu(&code, &mut b, n);
        for reg in 0..nregs {
            for l in 0..n {
                let (x, y) = (a[reg * BLOCK + l], b[reg * BLOCK + l]);
                assert!(same(x, y), "n={n} reg={reg} lane={l}: scalar {x:?} vs two-lane {y:?}");
            }
        }
    }
}

#[test]
fn two_lane_min_max_order_signed_zeros_like_the_scalar_interpreter() {
    for (x, y) in [(0.0, -0.0), (-0.0, 0.0), (-0.0, -0.0), (0.0, 0.0)] {
        for max in [false, true] {
            let code = [Op::MinMax { d: 2, max, args: Box::new([0, 1]) }];
            let mut a = vec![0.0; 3 * BLOCK];
            a[0] = x;
            a[BLOCK] = y;
            a[1] = y;
            a[BLOCK + 1] = x;
            let mut b = a.clone();
            run_block_scalar(&code, &mut a, 2);
            run_emu(&code, &mut b, 2);
            for l in 0..2 {
                assert_eq!(
                    a[2 * BLOCK + l].to_bits(),
                    b[2 * BLOCK + l].to_bits(),
                    "max={max} ({x:?}, {y:?}) lane {l}"
                );
            }
        }
    }
}

#[test]
fn two_lane_interpreter_matches_scalar_and_the_tree_on_random_programs() {
    let mut points = Vec::new();
    for &x in INPUTS {
        for &y in &[0.0, -1.0, 2.5, 1e308, f64::NAN, -0.0, 5e-324] {
            points.push([x, y]);
        }
    }
    for seed in 1..=1500 {
        let p = program(seed, 2 + (seed as usize % 4), false, false);
        let tape = p.tape();
        if !tape.straight {
            continue;
        }
        for n in [1, 2, 3, points.len().min(BLOCK), 129] {
            let n = n.min(points.len());
            let mut run = |runner: fn(&[Op], &mut [f64], usize)| {
                let mut regs = vec![0.0; tape.nregs * BLOCK];
                for l in 0..n {
                    regs[l] = points[l][0];
                    regs[BLOCK + l] = points[l][1];
                }
                if tape.zero_locals {
                    regs[p.inputs * BLOCK..p.slots * BLOCK].fill(0.0);
                }
                for &(reg, v) in &tape.consts {
                    regs[reg as usize * BLOCK..reg as usize * BLOCK + n].fill(v);
                }
                runner(&tape.code, &mut regs, n);
                regs[tape.out as usize * BLOCK..tape.out as usize * BLOCK + n].to_vec()
            };
            let (scalar, emu) = (run(run_block_scalar), run(run_emu));
            let mut scratch = vec![f64::NAN; p.scratch_len()];
            for l in 0..n {
                assert!(
                    same(scalar[l], emu[l]),
                    "seed {seed} n={n} lane {l} at {:?}: {:?} vs {:?}\n{:?}",
                    points[l],
                    scalar[l],
                    emu[l],
                    p.root
                );
                // Against the scalar-per-sample tape (undefined = NaN, as eval_block).
                let one = p.eval_with_scratch(&points[l], &mut scratch);
                assert!(
                    same(one.unwrap_or(f64::NAN), emu[l]) || points[l].iter().any(|v| !v.is_finite()),
                    "seed {seed} lane {l} at {:?}: tape {one:?} vs two-lane {:?}",
                    points[l],
                    emu[l]
                );
            }
        }
    }
}
