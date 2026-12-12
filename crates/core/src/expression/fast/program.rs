use super::super::Context;
use super::super::{CompiledExpression, Expr};
use super::run::{BLOCK, run, run_block};
use super::tape::Tape;
use super::{Kind, Lowering, Node, Scope, bindings_safe, eval, real_valued_in_complex_mode};

/// The register tape of a program, built on first use. A clone starts empty rather than
/// sharing: `..program.clone()` with a different `root` must never keep the old tape.
#[derive(Debug, Default)]
pub(super) struct LazyTape(std::sync::OnceLock<Tape>);

impl Clone for LazyTape {
    fn clone(&self) -> Self {
        Self::default()
    }
}

#[derive(Clone, Debug)]
pub struct FastProgram {
    pub(super) root: Node,
    pub(super) slots: usize,
    pub(super) inputs: usize,
    pub(super) is_bool: bool,
    pub(super) tape: LazyTape,
}

impl FastProgram {
    pub fn compile(
        expression: &CompiledExpression,
        inputs: &[&str],
        unavailable: &[&str],
        context: &Context,
    ) -> Option<Self> {
        let mut lowering = Lowering {
            context,
            inputs: inputs.iter().map(|s| s.to_string()).collect(),
            unavailable,
            slots: inputs.len(),
            nodes: 0,
            stack: Vec::new(),
            lane: None,
            used_lane: false,
            tables: std::collections::HashMap::new(),
            table_items: 0,
            overrides: Vec::new(),
            outer: Vec::new(),
        };
        let scope: Scope = Vec::new();
        let (root, kind) = lowering.lower(&expression.ast, &scope)?;
        if !bindings_safe(&root, inputs.len())
            || (context.complex_mode && !real_valued_in_complex_mode(&root, lowering.slots))
        {
            return None;
        }
        Some(Self::from_root(
            root,
            lowering.slots,
            inputs.len(),
            kind == Kind::Bool,
        ))
    }
}

pub(super) fn compile_ast(
    ast: &Expr,
    inputs: &[&str],
    unavailable: &[&str],
    context: &Context,
) -> Option<FastProgram> {
    let mut lowering = Lowering {
        context,
        inputs: inputs.iter().map(|s| s.to_string()).collect(),
        unavailable,
        slots: inputs.len(),
        nodes: 0,
        stack: Vec::new(),
        lane: None,
        used_lane: false,
        tables: std::collections::HashMap::new(),
        table_items: 0,
        overrides: Vec::new(),
        outer: Vec::new(),
    };
    let scope: Scope = Vec::new();
    let (root, kind) = lowering.lower(ast, &scope)?;
    if !bindings_safe(&root, inputs.len())
        || (context.complex_mode && !real_valued_in_complex_mode(&root, lowering.slots))
    {
        return None;
    }
    Some(FastProgram::from_root(
        root,
        lowering.slots,
        inputs.len(),
        kind == Kind::Bool,
    ))
}
impl FastProgram {
    pub fn is_bool(&self) -> bool {
        self.is_bool
    }
}
impl FastProgram {
    /// Scratch size for allocation-free repeated evaluations, including inlined locals.
    pub fn scratch_len(&self) -> usize {
        self.tape().nregs.max(self.slots)
    }
}
impl FastProgram {
    pub(super) fn from_root(root: Node, slots: usize, inputs: usize, is_bool: bool) -> Self {
        Self {
            root,
            slots,
            inputs,
            is_bool,
            tape: LazyTape::default(),
        }
    }

    /// The optimised register tape, built on first use.
    pub(super) fn tape(&self) -> &Tape {
        self.tape
            .0
            .get_or_init(|| Tape::build(&self.root, self.slots, self.inputs))
    }

    /// Reuses caller-owned storage (`scratch_len()` values; contents on entry do not matter).
    pub fn eval_with_scratch(&self, inputs: &[f64], scratch: &mut [f64]) -> Option<f64> {
        let tape = self.tape();
        if inputs.len() != self.inputs
            || scratch.len() < tape.nregs
            || inputs.iter().any(|v| !v.is_finite())
        {
            return None;
        }
        let r = &mut scratch[..tape.nregs];
        r[..inputs.len()].copy_from_slice(inputs);
        // Temporaries are always written before they are read; locals only need a
        // defined start when the program can read one before assigning it.
        if tape.zero_locals {
            r[inputs.len()..self.slots].fill(0.0);
        }
        for &(reg, v) in &tape.consts {
            r[reg as usize] = v;
        }
        run(&tape.code, r);
        let v = r[tape.out as usize];
        (!v.is_nan()).then_some(v)
    }

    /// The unoptimised tree evaluator: the reference every other path must match bit for bit.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) fn eval_tree(&self, inputs: &[f64]) -> Option<f64> {
        if inputs.len() != self.inputs || inputs.iter().any(|v| !v.is_finite()) {
            return None;
        }
        let mut slots = vec![0.0; self.slots];
        slots[..inputs.len()].copy_from_slice(inputs);
        eval(&self.root, &mut slots)
    }

    pub fn eval(&self, inputs: &[f64]) -> Option<f64> {
        macro_rules! on_stack {
            ($n:literal) => {
                self.eval_with_scratch(inputs, &mut [0.0; $n])
            };
        }
        match self.tape().nregs {
            0..=16 => on_stack!(16),
            17..=32 => on_stack!(32),
            33..=64 => on_stack!(64),
            _ => {
                // Large programs reuse one buffer per thread instead of allocating per
                // sample. Evaluation never re-enters `eval`, but a nested borrow falls
                // back to a fresh buffer regardless.
                thread_local! {
                    static SCRATCH: std::cell::RefCell<Vec<f64>> = const { std::cell::RefCell::new(Vec::new()) };
                }
                SCRATCH.with(|scratch| match scratch.try_borrow_mut() {
                    Ok(mut scratch) => {
                        if scratch.len() < self.tape().nregs {
                            scratch.resize(self.tape().nregs, 0.0);
                        }
                        self.eval_with_scratch(inputs, &mut scratch)
                    }
                    Err(_) => self.eval_with_scratch(inputs, &mut vec![0.0; self.tape().nregs]),
                })
            }
        }
    }

    /// Evaluates many samples at once. `inputs[i][l]` is input `i` of sample `l`
    /// (structure of arrays); `out[l]` receives the value and `valid[l]` says whether it is
    /// defined (an undefined sample has `out[l]` NaN). Every lane equals `eval` on that
    /// sample bit for bit, including non-finite inputs, which are undefined.
    ///
    /// Straight-line programs run each operation over a block of samples, computing both
    /// sides of a piecewise or logical operation and selecting; programs with sums,
    /// products or integrals evaluate sample by sample. Returns `false`, filling every
    /// lane undefined, if the slice lengths do not match the program and `out`.
    pub fn eval_block(&self, inputs: &[&[f64]], out: &mut [f64], valid: &mut [bool]) -> bool {
        let n = out.len();
        if inputs.len() != self.inputs || valid.len() != n || inputs.iter().any(|i| i.len() != n) {
            out.fill(f64::NAN);
            valid.fill(false);
            return false;
        }
        let tape = self.tape();
        if !tape.straight {
            let mut scratch = vec![0.0; tape.nregs];
            let mut point = vec![0.0; self.inputs];
            for l in 0..n {
                for (p, column) in point.iter_mut().zip(inputs) {
                    *p = column[l];
                }
                let v = self.eval_with_scratch(&point, &mut scratch);
                out[l] = v.unwrap_or(f64::NAN);
                valid[l] = v.is_some();
            }
            return true;
        }
        let mut regs = vec![0.0; tape.nregs * BLOCK];
        let mut start = 0;
        while start < n {
            let m = (n - start).min(BLOCK);
            for (i, column) in inputs.iter().enumerate() {
                regs[i * BLOCK..i * BLOCK + m].copy_from_slice(&column[start..start + m]);
            }
            if tape.zero_locals {
                regs[self.inputs * BLOCK..self.slots * BLOCK].fill(0.0);
            }
            for &(reg, v) in &tape.consts {
                regs[reg as usize * BLOCK..reg as usize * BLOCK + m].fill(v);
            }
            run_block(&tape.code, &mut regs, m);
            let result = &regs[tape.out as usize * BLOCK..tape.out as usize * BLOCK + m];
            for l in 0..m {
                let finite_inputs = inputs.iter().all(|c| c[start + l].is_finite());
                let v = result[l];
                let ok = finite_inputs && !v.is_nan();
                out[start + l] = if ok { v } else { f64::NAN };
                valid[start + l] = ok;
            }
            start += m;
        }
        true
    }
}
