//! Compiles a lowered `Node` tree into a register tape (`run.rs`), optimising on the way:
//!
//! * constant folding, by calling the same scalar functions the interpreters call;
//! * common-subexpression elimination by hash-consing, scoped so that a value computed
//!   inside a conditional region is never reused outside it, and invalidated whenever a
//!   slot it reads is rewritten;
//! * loop-invariant code motion out of `Series`/`Integral` bodies, decided from the set
//!   of slots a loop writes (not by pattern);
//! * dead-branch elimination for conditions that fold to constants;
//! * copy propagation of `Let` bindings;
//! * `PowConst`: a constant exponent's negative-base behaviour classified once.
//!
//! Operations are pure and undefined is NaN, so hoisting or sharing a computation never
//! changes a result, only whether and where it is computed.

use super::run::{
    IntegralOp, IterateAction, IterateOp, MAX_ITERATE_PARAMETERS, NAN, Op, SeriesOp, SkipWhen, bin, chain, cmp, dist, f1, f2, lookup, minmax,
    pow_class,
};
use super::{Bin, Cmp, F1, F2, Node};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub(super) struct Tape {
    /// Constants, written into their registers before every evaluation.
    pub(super) consts: Vec<(u32, f64)>,
    pub(super) code: Vec<Op>,
    pub(super) out: u32,
    pub(super) nregs: usize,
    /// A local may be read before it is written, so locals must start at zero.
    pub(super) zero_locals: bool,
    /// No loops: the block interpreter can run it.
    pub(super) straight: bool,
}

type Deps = u128;
/// Slot `i` is bit `min(i, 95)`; bits 96..=127 mark values computed conditionally
/// inside a loop body, one bit per nesting level (levels past 31 share bit 127).
const POISON_BASE: u32 = 96;

fn slot_bit(slot: usize) -> Deps {
    1 << slot.min(OVERFLOW_SLOT)
}

/// Slots from here on share one bit, so that bit can never prove a value independent of a
/// loop's own slots: it is kept when a loop's written set is stripped from a dependency set.
const OVERFLOW_SLOT: usize = 95;

/// What a loop's own writes remove from the dependencies of its result.
fn strippable(written: Deps) -> Deps {
    written & !(1 << OVERFLOW_SLOT)
}

fn poison_bit(level: usize) -> Deps {
    1 << (POISON_BASE + level.min(31) as u32)
}

#[derive(Clone, PartialEq, Eq, Hash)]
enum Key {
    Neg(u32),
    Bin(Bin, u32, u32),
    PowConst(u32, u64),
    Cmp(Cmp, u32, u32),
    Chain(Vec<u32>, Vec<Cmp>),
    And(u32, u32),
    Or(u32, u32),
    Sel(u32, u32, u32),
    F1(F1, bool, u32),
    IsDefined(u32),
    F2(F2, u32, u32),
    MinMax(bool, Vec<u32>),
    Lookup(usize, u32),
    Dist(usize, u32),
    Guard(u32, Vec<u32>),
}

struct Ctx {
    ops: Vec<Op>,
    is_loop: bool,
    /// Slots (and the poison bit) this loop rewrites, so anything depending on them varies.
    written: Deps,
    /// Depth of conditional regions inside this context.
    depth: usize,
    /// The scope level of the enclosing context when this loop was entered.
    parent_scope: usize,
}

struct Builder {
    inputs: usize,
    slots: usize,
    next: u32,
    deps: Vec<Deps>,
    konst: HashMap<u32, f64>,
    consts: Vec<(u32, f64)>,
    const_map: HashMap<u64, u32>,
    ctxs: Vec<Ctx>,
    scopes: Vec<Vec<Key>>,
    table: HashMap<Key, (u32, Deps, usize)>,
    alias: HashMap<usize, u32>,
    allow_alias: bool,
    assigned: Vec<bool>,
    reads_unassigned: bool,
    straight: bool,
}

pub(super) fn written_slots(n: &Node) -> Deps {
    let mut mask = 0;
    fn walk(n: &Node, mask: &mut Deps) {
        match n {
            Node::Const(_) | Node::Slot(_) => {}
            Node::Lookup(_, _, a) | Node::Dist(_, a) | Node::Neg(a) | Node::F1(_, _, a) => {
                walk(a, mask)
            }
            Node::Bin(_, a, b)
            | Node::Cmp(_, a, b)
            | Node::And(a, b)
            | Node::Or(a, b)
            | Node::F2(_, a, b) => {
                walk(a, mask);
                walk(b, mask);
            }
            Node::Chain(args, _) | Node::MinMax(_, args) => args.iter().for_each(|a| walk(a, mask)),
            Node::Piece(branches) => {
                for (c, v) in branches {
                    if let Some(c) = c {
                        walk(c, mask);
                    }
                    walk(v, mask);
                }
            }
            Node::Let(bindings, body) => {
                for (slot, value) in bindings {
                    *mask |= slot_bit(*slot);
                    walk(value, mask);
                }
                walk(body, mask);
            }
            Node::Series {
                body,
                slot,
                lo,
                hi,
                step,
                ..
            } => {
                *mask |= slot_bit(*slot);
                walk(body, mask);
                walk(lo, mask);
                walk(hi, mask);
                if let Some(step) = step {
                    walk(step, mask);
                }
            }
            Node::Integral {
                body, slot, lo, hi, ..
            } => {
                *mask |= slot_bit(*slot);
                walk(body, mask);
                walk(lo, mask);
                walk(hi, mask);
            }
            Node::Iterate {
                slots, init, body, ..
            } => {
                for slot in slots {
                    *mask |= slot_bit(*slot);
                }
                init.iter().for_each(|n| walk(n, mask));
                walk(body, mask);
            }
            Node::Next(args) => args.iter().for_each(|n| walk(n, mask)),
        }
    }
    walk(n, &mut mask);
    mask
}

fn has_integral(n: &Node) -> bool {
    match n {
        Node::Integral { .. } => true,
        Node::Const(_) | Node::Slot(_) => false,
        Node::Lookup(_, _, a) | Node::Dist(_, a) | Node::Neg(a) | Node::F1(_, _, a) => {
            has_integral(a)
        }
        Node::Bin(_, a, b)
        | Node::Cmp(_, a, b)
        | Node::And(a, b)
        | Node::Or(a, b)
        | Node::F2(_, a, b) => has_integral(a) || has_integral(b),
        Node::Chain(args, _) | Node::MinMax(_, args) => args.iter().any(has_integral),
        Node::Piece(branches) => branches
            .iter()
            .any(|(c, v)| c.as_ref().is_some_and(has_integral) || has_integral(v)),
        Node::Let(bindings, body) => {
            bindings.iter().any(|(_, v)| has_integral(v)) || has_integral(body)
        }
        Node::Series {
            body, lo, hi, step, ..
        } => {
            has_integral(body)
                || has_integral(lo)
                || has_integral(hi)
                || step.as_deref().is_some_and(has_integral)
        }
        Node::Iterate { init, body, .. } => init.iter().any(has_integral) || has_integral(body),
        Node::Next(args) => args.iter().any(has_integral),
    }
}

impl Tape {
    pub(super) fn build(root: &Node, slots: usize, inputs: usize) -> Tape {
        let integral = has_integral(root);
        let mut b = Builder {
            inputs,
            slots,
            next: slots as u32,
            deps: (0..slots).map(slot_bit).collect(),
            konst: HashMap::new(),
            consts: Vec::new(),
            const_map: HashMap::new(),
            ctxs: vec![Ctx {
                ops: Vec::new(),
                is_loop: false,
                written: 0,
                depth: 0,
                parent_scope: 0,
            }],
            scopes: vec![Vec::new()],
            table: HashMap::new(),
            // An integral's interval bounds read the slot registers directly.
            alias: HashMap::new(),
            allow_alias: !integral,
            assigned: (0..slots).map(|i| i < inputs).collect(),
            reads_unassigned: integral,
            straight: true,
        };
        let out = b.node(root);
        let code = b.ctxs.pop().expect("root context").ops;
        Tape {
            consts: b.consts,
            code,
            out,
            nregs: b.next as usize,
            zero_locals: b.reads_unassigned,
            straight: b.straight,
        }
    }
}

impl Builder {
    fn new_reg(&mut self, deps: Deps) -> u32 {
        let r = self.next;
        self.next += 1;
        self.deps.push(deps);
        r
    }

    fn k(&self, r: u32) -> Option<f64> {
        self.konst.get(&r).copied()
    }

    fn constant(&mut self, v: f64) -> u32 {
        if let Some(&r) = self.const_map.get(&v.to_bits()) {
            return r;
        }
        let r = self.new_reg(0);
        self.konst.insert(r, v);
        self.const_map.insert(v.to_bits(), r);
        self.consts.push((r, v));
        r
    }

    /// Where an operation with these dependencies is emitted: the innermost context it
    /// cannot leave. It leaves a loop body when it is evaluated unconditionally there and
    /// reads nothing the loop writes.
    fn target(&self, deps: Deps) -> (usize, usize) {
        let mut ci = self.ctxs.len() - 1;
        while ci > 0
            && self.ctxs[ci].is_loop
            && self.ctxs[ci].depth == 0
            && deps & self.ctxs[ci].written == 0
        {
            ci -= 1;
        }
        let level = if ci == self.ctxs.len() - 1 {
            self.scopes.len() - 1
        } else {
            self.ctxs[ci + 1].parent_scope
        };
        (ci, level)
    }

    fn push(&mut self, key: Option<Key>, deps: Deps, make: impl FnOnce(u32) -> Op) -> u32 {
        if let Some(&(r, _, _)) = key.as_ref().and_then(|k| self.table.get(k)) {
            return r;
        }
        let (ci, level) = self.target(deps);
        let mut deps = deps;
        if ci > 0 && self.ctxs[ci].depth > 0 {
            deps |= poison_bit(ci);
        }
        let d = self.new_reg(deps);
        self.ctxs[ci].ops.push(make(d));
        if let Some(key) = key {
            self.table.insert(key.clone(), (d, deps, level));
            self.scopes[level].push(key);
        }
        d
    }

    fn dep_of(&self, regs: &[u32]) -> Deps {
        regs.iter().fold(0, |acc, &r| acc | self.deps[r as usize])
    }

    fn push_scope(&mut self) {
        self.scopes.push(Vec::new());
    }

    fn pop_scope(&mut self) {
        for key in self.scopes.pop().expect("scope") {
            if self.table.get(&key).is_some_and(|e| e.2 == self.scopes.len()) {
                self.table.remove(&key);
            }
        }
    }

    fn invalidate(&mut self, written: Deps) {
        self.table.retain(|_, entry| entry.1 & written == 0);
    }

    fn begin_conditional(&mut self) {
        self.push_scope();
        self.ctxs.last_mut().expect("ctx").depth += 1;
    }

    fn end_conditional(&mut self) {
        self.pop_scope();
        self.ctxs.last_mut().expect("ctx").depth -= 1;
    }

    fn here(&self) -> usize {
        self.ctxs.last().expect("ctx").ops.len()
    }

    fn emit_skip(&mut self, c: u32, when: SkipWhen) -> usize {
        let at = self.here();
        self.ctxs
            .last_mut()
            .expect("ctx")
            .ops
            .push(Op::Skip { c, when, n: 0 });
        at
    }

    fn patch_skip(&mut self, at: usize) {
        let end = self.here();
        let ops = &mut self.ctxs.last_mut().expect("ctx").ops;
        if let Op::Skip { n, .. } = &mut ops[at] {
            *n = (end - at - 1) as u32;
        }
    }

    fn node(&mut self, n: &Node) -> u32 {
        match n {
            Node::Const(c) => self.constant(*c),
            Node::Slot(i) => {
                if let Some(&r) = self.alias.get(i) {
                    return r;
                }
                if !self.assigned[*i] {
                    self.reads_unassigned = true;
                }
                *i as u32
            }
            Node::Lookup(values, _, index) => {
                let a = self.node(index);
                if let Some(x) = self.k(a) {
                    return self.constant(lookup(values, x));
                }
                let ptr = Arc::as_ptr(values) as *const f64 as usize;
                let deps = self.dep_of(&[a]);
                self.push(Some(Key::Lookup(ptr, a)), deps, |d| Op::Lookup {
                    d,
                    values: values.clone(),
                    a,
                })
            }
            Node::Dist(call, arg) => {
                let a = self.node(arg);
                if let Some(x) = self.k(a) {
                    return self.constant(dist(call, x));
                }
                let ptr = Arc::as_ptr(call) as usize;
                let deps = self.dep_of(&[a]);
                self.push(Some(Key::Dist(ptr, a)), deps, |d| Op::Dist {
                    d,
                    call: call.clone(),
                    a,
                })
            }
            Node::Neg(x) => {
                let a = self.node(x);
                if let Some(v) = self.k(a) {
                    return self.constant(-v);
                }
                let deps = self.dep_of(&[a]);
                self.push(Some(Key::Neg(a)), deps, |d| Op::Neg { d, a })
            }
            Node::Bin(op, x, y) => {
                let (a, b) = (self.node(x), self.node(y));
                if let (Some(p), Some(q)) = (self.k(a), self.k(b)) {
                    return self.constant(bin(*op, p, q));
                }
                let deps = self.dep_of(&[a, b]);
                if let (Bin::Pow, Some(y)) = (op, self.k(b).filter(|y| !y.is_nan())) {
                    // Whether a negative base is defined depends on the exponent alone.
                    let class = pow_class(y);
                    return self.push(Some(Key::PowConst(a, y.to_bits())), deps, |d| {
                        Op::PowConst { d, a, y, class }
                    });
                }
                let (ka, kb) = if matches!(op, Bin::Add | Bin::Mul) && a > b {
                    (b, a)
                } else {
                    (a, b)
                };
                self.push(Some(Key::Bin(*op, ka, kb)), deps, |d| Op::Bin {
                    d,
                    op: *op,
                    a,
                    b,
                })
            }
            Node::Cmp(c, x, y) => {
                let (a, b) = (self.node(x), self.node(y));
                if let (Some(p), Some(q)) = (self.k(a), self.k(b)) {
                    return self.constant(cmp(*c, p, q));
                }
                let deps = self.dep_of(&[a, b]);
                self.push(Some(Key::Cmp(*c, a, b)), deps, |d| Op::Cmp {
                    d,
                    c: *c,
                    a,
                    b,
                })
            }
            Node::Chain(operands, cmps) => {
                let regs: Vec<u32> = operands.iter().map(|o| self.node(o)).collect();
                if regs.iter().all(|r| self.k(*r).is_some()) {
                    let v = chain(regs.iter().map(|r| self.k(*r).unwrap_or(NAN)), cmps);
                    return self.constant(v);
                }
                let deps = self.dep_of(&regs);
                self.push(Some(Key::Chain(regs.clone(), cmps.clone())), deps, |d| {
                    Op::Chain {
                        d,
                        args: regs.into(),
                        cmps: cmps.clone().into(),
                    }
                })
            }
            Node::And(x, y) | Node::Or(x, y) => {
                let is_and = matches!(n, Node::And(..));
                let a = self.node(x);
                if let Some(v) = self.k(a) {
                    // The right side is only reached when the left does not decide.
                    if !v.is_nan() && (v == 0.0) == is_and {
                        return self.constant(if is_and { 0.0 } else { 1.0 });
                    }
                    if !v.is_nan() {
                        let b = self.node(y);
                        let zero = self.constant(0.0);
                        return self.cmp_ne(b, zero);
                    }
                }
                self.begin_conditional();
                let skip = self.emit_skip(
                    a,
                    if is_and {
                        SkipWhen::Zero
                    } else {
                        SkipWhen::Decided
                    },
                );
                let b = self.node(y);
                self.patch_skip(skip);
                self.end_conditional();
                let deps = self.dep_of(&[a, b]);
                if is_and {
                    self.push(Some(Key::And(a, b)), deps, |d| Op::And { d, a, b })
                } else {
                    self.push(Some(Key::Or(a, b)), deps, |d| Op::Or { d, a, b })
                }
            }
            Node::Piece(branches) => self.piece(branches),
            Node::MinMax(max, args) => {
                let regs: Vec<u32> = args.iter().map(|a| self.node(a)).collect();
                if regs.iter().all(|r| self.k(*r).is_some()) {
                    let v = minmax(*max, regs.iter().map(|r| self.k(*r).unwrap_or(NAN)));
                    return self.constant(v);
                }
                let deps = self.dep_of(&regs);
                self.push(Some(Key::MinMax(*max, regs.clone())), deps, |d| Op::MinMax {
                    d,
                    max: *max,
                    args: regs.into(),
                })
            }
            Node::Let(bindings, body) => self.let_node(bindings, body),
            Node::F1(F1::IsDefined, _, x) => {
                let a = self.node(x);
                if let Some(v) = self.k(a) {
                    return self.constant(f64::from(u8::from(!v.is_nan())));
                }
                let deps = self.dep_of(&[a]);
                self.push(Some(Key::IsDefined(a)), deps, |d| Op::IsDefined { d, a })
            }
            Node::F1(f, degrees, x) => {
                let a = self.node(x);
                if let Some(v) = self.k(a) {
                    return self.constant(f1(*f, *degrees, v));
                }
                let deps = self.dep_of(&[a]);
                self.push(Some(Key::F1(*f, *degrees, a)), deps, |d| Op::F1 {
                    d,
                    f: *f,
                    degrees: *degrees,
                    a,
                })
            }
            Node::F2(f, x, y) => {
                let (a, b) = (self.node(x), self.node(y));
                if let (Some(p), Some(q)) = (self.k(a), self.k(b)) {
                    return self.constant(f2(*f, p, q));
                }
                let deps = self.dep_of(&[a, b]);
                if let (F2::Pow, Some(y)) = (f, self.k(b).filter(|y| !y.is_nan())) {
                    let class = pow_class(y);
                    return self.push(Some(Key::PowConst(a, y.to_bits())), deps, |d| {
                        Op::PowConst { d, a, y, class }
                    });
                }
                self.push(Some(Key::F2(*f, a, b)), deps, |d| Op::F2 {
                    d,
                    f: *f,
                    a,
                    b,
                })
            }
            Node::Series {
                body,
                slot,
                lo,
                hi,
                step,
                product,
                list_divisor,
            } => {
                let rlo = self.node(lo);
                let rhi = self.node(hi);
                let rstep = step.as_ref().map(|s| self.node(s));
                let (code, out, inner_deps, written) = self.loop_body(body, *slot);
                let mut deps = self.dep_of(&[rlo, rhi]) | inner_deps;
                if let Some(s) = rstep {
                    deps |= self.deps[s as usize];
                }
                deps &= !strippable(written);
                self.straight = false;
                self.push(None, deps, |d| {
                    Op::Series(Box::new(SeriesOp {
                        d,
                        code,
                        out,
                        slot: *slot as u32,
                        lo: rlo,
                        hi: rhi,
                        step: rstep,
                        product: *product,
                        list_divisor: *list_divisor,
                    }))
                })
            }
            Node::Next(_) => self.constant(NAN),
            Node::Iterate {
                slots,
                init,
                body,
                limit,
            } => {
                let init_regs: Vec<u32> = init.iter().map(|n| self.node(n)).collect();
                let Node::Piece(branches) = &**body else {
                    return self.constant(NAN);
                };
                // Every branch's condition, result and next parameters are computed each pass;
                // the executor then takes the first whose condition holds.
                let mut outputs: Vec<&Node> = Vec::new();
                for (condition, value) in branches {
                    outputs.extend(condition.iter());
                    match value {
                        Node::Next(args) => outputs.extend(args.iter()),
                        other => outputs.push(other),
                    }
                }
                let (code, regs, inner_deps, written) = self.loop_body_multi(slots, &outputs);
                let mut next_reg = regs.iter().copied();
                let mut arms = Vec::with_capacity(branches.len());
                for (condition, value) in branches {
                    let condition = condition.as_ref().map(|_| next_reg.next().unwrap());
                    let action = match value {
                        Node::Next(args) => {
                            IterateAction::Step(args.iter().map(|_| next_reg.next().unwrap()).collect())
                        }
                        _ => IterateAction::Exit(next_reg.next().unwrap()),
                    };
                    arms.push((condition, action));
                }
                let mut deps = inner_deps;
                for r in &init_regs {
                    deps |= self.deps[*r as usize];
                }
                deps &= !strippable(written);
                self.straight = false;
                let slot_regs: Vec<u32> = slots.iter().map(|s| *s as u32).collect();
                self.push(None, deps, |d| {
                    Op::Iterate(Box::new(IterateOp {
                        d,
                        code,
                        slots: slot_regs,
                        init: init_regs,
                        arms,
                        limit: *limit,
                    }))
                })
            }
            Node::Integral {
                body,
                slot,
                lo,
                hi,
                max_evaluations,
            } => {
                let rlo = self.node(lo);
                let rhi = self.node(hi);
                let (code, out, inner_deps, written) = self.loop_body(body, *slot);
                let deps = (self.dep_of(&[rlo, rhi]) | inner_deps) & !strippable(written);
                self.straight = false;
                let slots = self.slots;
                self.push(None, deps, |d| {
                    Op::Integral(Box::new(IntegralOp {
                        d,
                        code,
                        out,
                        slot: *slot as u32,
                        lo: rlo,
                        hi: rhi,
                        max_evaluations: *max_evaluations,
                        body: (**body).clone(),
                        slots,
                    }))
                })
            }
        }
    }

    fn cmp_ne(&mut self, a: u32, b: u32) -> u32 {
        if let (Some(p), Some(q)) = (self.k(a), self.k(b)) {
            return self.constant(cmp(Cmp::Ne, p, q));
        }
        let deps = self.dep_of(&[a, b]);
        self.push(Some(Key::Cmp(Cmp::Ne, a, b)), deps, |d| Op::Cmp {
            d,
            c: Cmp::Ne,
            a,
            b,
        })
    }

    /// Compiles a loop body into its own code. Loop-invariant operations are emitted into
    /// the enclosing context instead (see `target`). Returns the body code, its result
    /// register, what the result depends on, and the slots the loop writes.
    fn loop_body(&mut self, body: &Node, slot: usize) -> (Vec<Op>, u32, Deps, Deps) {
        let level = self.ctxs.len();
        let written = written_slots(body) | slot_bit(slot) | poison_bit(level);
        // Values computed before the loop that read a slot the loop rewrites are stale from
        // the second iteration on.
        self.invalidate(written);
        let saved_dep = self.deps[slot];
        let saved_assigned = self.assigned[slot];
        self.deps[slot] = slot_bit(slot);
        self.assigned[slot] = true;
        self.alias.remove(&slot);
        let parent_scope = self.scopes.len() - 1;
        self.ctxs.push(Ctx {
            ops: Vec::new(),
            is_loop: true,
            written,
            depth: 0,
            parent_scope,
        });
        self.push_scope();
        let out = self.node(body);
        let inner_deps = self.deps[out as usize];
        self.pop_scope();
        let ctx = self.ctxs.pop().expect("loop context");
        self.deps[slot] = saved_dep;
        self.assigned[slot] = saved_assigned;
        // The loop's own slots no longer mean anything to what follows.
        self.invalidate(written);
        // Poison bits of deeper loops were stripped by their own loops.
        (ctx.ops, out, inner_deps, written & !(1 << 127))
    }

    /// `loop_body` for a loop that rewrites several slots and wants several results: each of
    /// `outputs` is computed in the loop's context, and their registers come back in order.
    fn loop_body_multi(&mut self, slots: &[usize], outputs: &[&Node]) -> (Vec<Op>, Vec<u32>, Deps, Deps) {
        debug_assert!(slots.len() <= MAX_ITERATE_PARAMETERS);
        let level = self.ctxs.len();
        let mut written = poison_bit(level);
        for slot in slots {
            written |= slot_bit(*slot);
        }
        for node in outputs {
            written |= written_slots(node);
        }
        self.invalidate(written);
        let saved: Vec<(Deps, bool)> = slots.iter().map(|s| (self.deps[*s], self.assigned[*s])).collect();
        for slot in slots {
            self.deps[*slot] = slot_bit(*slot);
            self.assigned[*slot] = true;
            self.alias.remove(slot);
        }
        let parent_scope = self.scopes.len() - 1;
        self.ctxs.push(Ctx {
            ops: Vec::new(),
            is_loop: true,
            written,
            depth: 0,
            parent_scope,
        });
        self.push_scope();
        let regs: Vec<u32> = outputs.iter().map(|n| self.node(n)).collect();
        let inner_deps = regs.iter().fold(0, |d, r| d | self.deps[*r as usize]);
        self.pop_scope();
        let ctx = self.ctxs.pop().expect("loop context");
        for (slot, (deps, assigned)) in slots.iter().zip(saved) {
            self.deps[*slot] = deps;
            self.assigned[*slot] = assigned;
        }
        self.invalidate(written);
        (ctx.ops, regs, inner_deps, written & !(1 << 127))
    }

    fn let_node(&mut self, bindings: &[(usize, Node)], body: &Node) -> u32 {
        let mut checks: Vec<u32> = Vec::new();
        let mut bound: Vec<usize> = Vec::new();
        for (slot, value) in bindings {
            let r = self.node(value);
            let stable = r < self.inputs as u32
                || r >= self.slots as u32
                || self.konst.contains_key(&r);
            if !self.konst.get(&r).is_some_and(|v| !v.is_nan()) {
                checks.push(r);
            }
            if self.allow_alias && stable {
                self.alias.insert(*slot, r);
            } else {
                self.alias.remove(slot);
                let deps = self.deps[r as usize] | slot_bit(*slot);
                self.invalidate(slot_bit(*slot));
                self.deps[*slot] = deps;
                self.assigned[*slot] = true;
                let d = *slot as u32;
                self.ctxs
                    .last_mut()
                    .expect("ctx")
                    .ops
                    .push(Op::Mov { d, s: r });
            }
            bound.push(*slot);
        }
        let out = self.node(body);
        for slot in bound {
            self.alias.remove(&slot);
        }
        checks.sort_unstable();
        checks.dedup();
        if checks.is_empty() {
            return out;
        }
        let deps = self.dep_of(&checks) | self.deps[out as usize];
        self.push(Some(Key::Guard(out, checks.clone())), deps, |d| Op::Guard {
            d,
            v: out,
            checks: checks.into(),
        })
    }

    fn piece(&mut self, branches: &[(Option<Node>, Node)]) -> u32 {
        let mut arms: Vec<(u32, u32)> = Vec::new();
        let mut default: Option<u32> = None;
        let mut rest_skips: Vec<usize> = Vec::new();
        let mut open = 0;
        for (condition, value) in branches {
            let c = match condition {
                Some(c) => Some(self.node(c)),
                None => None,
            };
            match c.and_then(|c| self.k(c)) {
                // Never taken, or undefined (which the interpreter reads as false): the branch
                // and its value are dead.
                Some(v) if v == 0.0 || v.is_nan() => continue,
                // Always taken: nothing after it matters.
                Some(_) => {
                    default = Some(self.node(value));
                    break;
                }
                None => {}
            }
            let Some(c) = c else {
                default = Some(self.node(value));
                break;
            };
            self.begin_conditional();
            let skip = self.emit_skip(c, SkipWhen::Falsy);
            let v = self.node(value);
            self.patch_skip(skip);
            self.end_conditional();
            arms.push((c, v));
            // Everything after is reached only when this condition is false.
            self.begin_conditional();
            open += 1;
            rest_skips.push(self.emit_skip(c, SkipWhen::Decided));
        }
        for at in rest_skips {
            self.patch_skip(at);
        }
        for _ in 0..open {
            self.end_conditional();
        }
        let mut result = match default {
            Some(d) => d,
            None => self.constant(NAN),
        };
        for (c, v) in arms.into_iter().rev() {
            let deps = self.dep_of(&[c, v, result]);
            let (t, e) = (v, result);
            result = self.push(Some(Key::Sel(c, t, e)), deps, |d| Op::Sel { d, c, t, e });
        }
        result
    }
}
