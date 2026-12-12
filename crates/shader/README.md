# locus-shader

A parser-independent Rust compiler for real scalar expressions, with a GLSL ES
3.00 backend. It builds natively and under `wasm32-unknown-unknown`. Its only
runtime dependency is serde; it does not depend on Locus, React, a browser, a
particular expression syntax, or a graph renderer.

## Rust API

```rust
use locus_shader::{Builder, Op};

fn compile_example() -> Result<locus_shader::Program, locus_shader::Error> {
    let mut dag = Builder::new(2, 512)?;
    let x = dag.input(0)?;
    let y = dag.input(1)?;
    let xy = dag.apply(Op::Mul, &[x, y])?;
    let sine = dag.apply(Op::Sin, &[xy])?;
    dag.finish(sine)
}
// Concatenate program.prelude + program.function into a GLSL ES 3.00 shader.
// LsSample s = locus_eval(vec3(x, y, 0.0));
```

`LsSample` contains `float v`, `vec3 d` (analytic partial derivatives with
respect to the three inputs), and `bool ok`. Values and derivatives use the
GPU's `highp float`, not f64. Invalid domains or nonfinite results return
`ok=false`, with harmless zero payloads. Consumers must check `ok`.

Builder IDs belong to their originating builder. Arguments must precede their
uses. Inputs are numbered 0–2. Repeated nodes share an ID. Code generation drops
dead nodes and emits only reachable helpers. The caller chooses a node budget,
capped at 4096; Locus uses 256 nodes for interactive graphs and 512 for its
standalone source API. Source formatting is deterministic for a given DAG.

Operations include arithmetic, real constant powers, trigonometric and inverse
functions, hyperbolic and inverse functions, exp/log, roots, min/max, rounding,
remainder/modulo, comparisons, logical operations, and piecewise selection.
Definitions, degrees, reciprocal functions, nthroot, logarithm bases, and lexical
bindings are lowered by the host expression frontend.

Invalid arithmetic in an unselected branch does not invalidate the selected
branch. Operands are evaluated eagerly, but guarded helpers avoid operations
such as dividing by zero or taking logarithms of negative numbers. Select and
logical operations reproduce the frontend's selected-branch validity rules.
There is no raw expression-text interpolation into GLSL identifiers or source.

## Centered trig arguments

`finish_centered` adds `locus_eval_local(vec3 delta)`, a `ls_center` uniform, and
phase-anchor metadata. Input coordinates are `ls_center + delta`. For sin/cos/tan
arguments that are structurally polynomial of degree at most two, the host
propagates camera-local Taylor coefficients through a postorder tape **in f64**.
The tape preserves the original arithmetic order, so `(x-c)^2` does not expand
into three large, cancelling coefficients. The constant phase is reduced using
`atan2(sin(phase),cos(phase))` before float32 upload.

Upload three vec4s per phase to `ls_phases`, in this order:

```
[constant, dx, dy, dz]
[dxx/2, dyy/2, dzz/2, dxy]
[dxz, dyz, 0, 0]
```

The full polynomial reconstructs the local argument; derivatives are exact for
that polynomial up to floating-point arithmetic. At most 48 phase anchors are
emitted, leaving uniform capacity for renderer uniforms on baseline WebGL2.
The reference implementation is `src/graph/shaders/phases.ts:PhaseAnchors`.
The ordinary `finish` API has no uniforms by default and does not need this host runtime.

Call `parameterize_constants()` before building the DAG to keep numeric values
out of GLSL source. The resulting `Program.constants` are packed in order into
`ls_constants` (vec4s, with trailing zero padding). Upload them for each drawn
instance. Constants that currently share a value retain distinct identities,
so slider values crossing zero, one, or another constant do not change the DAG.
Real-power domain flags are also runtime values. Phase tapes belong to each
instance and must be refreshed when parameters change, even at a fixed camera.
The graph compiler enables this mode for its centered shaders.

## Explicit limits

This is a scalar real-expression compiler, not an implementation of arbitrary
programs. It has no adaptive integration, complex numbers, recursion, dynamic
lists, matrices, or unbounded loops. These remain host operations. Negative-base
powers with constant rational exponents follow a bounded rational convention;
variable exponents on nonconstant bases return `UnsupportedPower` because the
host accepts real rational powers beyond GLSL's built-in pow semantics.

Gradients at nondifferentiable points use finite conventions (zero at abs/sign
cusps and capped denominators for root/inverse-trig boundary derivatives).
They are useful rendering approximations, not mathematical derivatives there.
Float overflow, underflow, large-argument transcendental accuracy, and extremely
ill-conditioned expressions still require a host precision policy. No shader
backend can promise faithful evaluation of every real expression in float32.

See `docs/expression-shaders.md` for research, renderer policy, and validation.
