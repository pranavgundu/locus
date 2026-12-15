//! Resolved scalar programs: IR, lowering, analysis, and evaluation.
//! Interval evaluation and shader generation consume the same resolved program.

mod interval;
mod shader;
pub use interval::{Bound, BoundInfo, Simplified};
mod analysis;
mod eval;
mod ir;
mod lower;
mod program;
mod run;
mod simd;
mod tape;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod instructions;

use analysis::{bindings_safe, real_valued_in_complex_mode};
use eval::eval;
use ir::{Bin, Cmp, DistCall, F1, F2, Kind, Node};
use lower::{Lowering, Scope};
pub use program::FastProgram;
pub use shader::FillRelation;
pub(super) fn compile_ast(
    ast: &super::Expr,
    inputs: &[&str],
    unavailable: &[&str],
    context: &super::Context,
) -> Option<FastProgram> {
    program::compile_ast(ast, inputs, unavailable, context)
}

use super::{MAX_EVAL_STEPS, curves, differentiation, real_nth_root, real_power};
