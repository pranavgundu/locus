# Expression shaders: design and evidence

The previous GPU renderer recognized the text of one equation. The new compiler
is structural: Locus resolves an expression with its existing frontend, then
lowers it to the parser-independent `locus-shader` DAG. The same compiler works
through native Rust, the JSON engine, or the WASM export `compile_shader`.

## Research that shaped the implementation

- [Loop and Blinn, Rendering Vector Art on the GPU](https://developer.nvidia.com/gpugems/gpugems3/part-iv-image-effects/chapter-25-rendering-vector-art-gpu):
  direct implicit evaluation and screen-distance estimates are useful for
  rasterization. Their spline-specific construction does not prove that a
  first-order estimate correctly renders an arbitrary transcendental curve.
- [Snyder, Interval Analysis for Computer Graphics](https://www.microsoft.com/en-us/research/wp-content/uploads/2017/01/snyder0_siggraph92.pdf):
  interval bounds support conservative exclusion and subdivision. Locus keeps
  that f64 path for geometry and expressions outside its GPU policy.
- [Keeter, Massively Parallel Rendering of Complex Closed-Form Implicit Surfaces](https://www.mattkeeter.com/research/mpr/):
  spatial hierarchies, expression pruning, and automatic differentiation are
  strong foundations for implicit rendering. This implementation uses a shared
  DAG and analytic derivatives; it does **not** implement that paper's GPU
  interval interpreter or per-region tape pruning.
- [Fidget](https://github.com/mkeeter/fidget) and the
  [Prospero challenge](https://www.mattkeeter.com/projects/prospero/):
  distinguish expression setup/compilation from evaluation throughput, and
  distinguish direct compilation from interpreted GPU tapes. A bounded direct
  compiler fits Locus's interactive scalar expressions; very large DAGs are
  deliberately declined instead of producing unbounded driver compile times.
- [GLSL ES 3.00 specification](https://registry.khronos.org/OpenGL/specs/es/3.0/GLSL_ES_Specification_3.00.pdf):
  domain-sensitive functions and derivative control-flow rules require care.
  Domain checks precede undefined operations. Derivatives are generated
  algebraically, rather than using `fwidth` inside divergent shader branches.
  WebGL's restrictions also require explicit branching for struct selection.
- [KHR_parallel_shader_compile](https://registry.khronos.org/webgl/extensions/KHR_parallel_shader_compile/):
  defer blocking link-status queries until the completion flag is ready when
  supported. Render a coarse preview while polling, then reuse cached programs.
- [V8's WebAssembly SIMD guidance](https://v8.dev/features/simd):
  SIMD is an execution backend for suitable batched CPU operations. Merely
  enabling a target feature does not turn scalar parsing or libm trigonometry
  into a GPU workload. Locus's existing release build already uses opt-level 3,
  LTO, one codegen unit, worker-based computation, and shared compiled WASM code.
  This change moves pixel evaluation onto the GPU without imposing new browser
  threading/isolation requirements or claiming an unmeasured SIMD speedup.

## Public interfaces

Rust: `FastProgram::to_shader(node_limit)` and the standalone builder in
`crates/shader`. Graph-specific code is not part of that crate.

JSON:

```json
{"operation":"compile_shader","source":"sin(x*y)+z^2","inputs":["x","y","z"],"context":{}}
```

WASM: `compile_shader(source, inputs, context_json)` returns the serialized
program, and throws a controlled error for unsupported expressions. The JSON
engine exposes the same behavior. There are at most three distinct inputs.

Graph requests default to contour geometry. Set
`options.prefer_implicit_shader=true` to opt into interactive raster rendering.
The app does so for solid implicit curves. Proven periodic-line families and
relations affine in y retain their cheaper existing representations.

## Rendering and fallback policy

For an eligible implicit field, the backend returns a compiled program and a
bounded 32-by-32 finest-lattice contour preview. The preview supplies coarse
picking and appears while the driver compiles. Once the shader is ready it
replaces the preview visually. Its `partial` quality describes approximate
raster/picking geometry; it does not trigger repeated contour-tile refinement.

The graph compiler removes outer positive powers, abs, sqrt, and cbrt when
they preserve the zero set, so repeated roots do not create arbitrarily thick
strokes. Standalone scalar compilation preserves the original expression.

The fragment shader uses analytic gradients, scales them before taking norms to
avoid squaring huge/tiny gradients, projects nearby samples toward roots, and
checks convergence. Domain-aware backtracking helps at sqrt/log boundaries.
Four fixed coverage samples reduce thin-stroke aliasing. Projection checks
reject common false roots near poles, but do not certify topology. Tiny loops,
singularities, and more waves per pixel than the sampling pattern can resolve
remain approximation limits. This is not a signed-distance-field sphere tracer:
an arbitrary implicit field is not a distance function.

Jump discontinuities, unsupported operations, grouped outputs, restrictions
that are not provably safe (see below), and views whose coordinate float32
spacing is too coarse retain numerical contours. Non-solid line styles retain that path as well. A driver compile/link
failure disables expression shaders for that app session and requests numerical
resampling. Programs are cached by source, active programs are retained, stale
programs are evicted, and shaders/programs are explicitly deleted. Very large
sets of expensive visible expressions can still saturate a GPU.

PNG includes GPU curves. SVG embeds each implicit shader layer as a transparent
PNG while keeping ordinary geometry as vector paths. For actual contour/vector
geometry, request numerical sampling explicitly. Coarse picking cannot promise
all intersections/extrema of the shader's full-resolution image.

## Infinities on the CPU and the GPU

The CPU treats an infinite value as a value (`ln(0)` is `-∞`, so `ln(x)<0` holds at `x=0`). A shader
computes in finite float32 and reports such a point as undefined, which a fill treats as outside.
The two therefore differ only at isolated points where a function is itself infinite, never over an
area, and `scripts/check/shaders.mjs` (which compares values point by point, so it samples some of
them) is the reason CI skips that check. `crates/core/tests/views.rs` pins the related guarantee
that matters at depth: a view float32 cannot resolve never takes the shader path.

## Float32 safety, restrictions, fills and polar fields

`FastProgram::shader_safe(inputs)` (interval `Track::f32_safe`) is false when any
node bound has a finite magnitude above 1e38, or a `%`/`mod` can have
`max|a| / min|b| > 2^22` (`floor(a/b)*b` stops being exact near 2^24). Infinite
bounds (poles) are not counted: they are infinite in float32 too. Every
shader-eligible field must pass it; unsafe programs stay on the CPU.

`x % inf` and `mod(x, inf)` mirror the CPU: `rem(x, +-inf) = x`;
`mod(x, inf)` is `x` for `x >= 0` and `x + inf = inf` for `x < 0` (a value, as
the CPU `finite()` only rejects NaN); an infinite dividend or a zero divisor is
undefined. (Programs with `%`/`mod` still have `has_jumps` and are not
shader-eligible as graphs; this only fixes the helper semantics.)

Additive protocol (`ImplicitShader`, serialized under `implicit_shader`, tag `kind`):

```json
{"kind":"expression","program":{...},"mask":{...}}
{"kind":"fill","predicate":{...},"boundaries":[{"program":{...},"style":"dashed"}]}
```

- `mask` (optional, omitted when absent): a non-centered program
  (`LsSample locus_eval(vec3 p)`, no phases; its numbers are uniforms like the field's, in `constants`, declared as `m_ls_constants` once the mask is spliced in; p.xy = graph x, y).
  Draw a fragment only where `mask.ok && mask.v != 0`; discard the rest. It is
  AND across restriction groups, OR within a group. Present only when every
  condition is a boolean program without jumps that interval analysis proves
  defined and float32-safe over the viewport; otherwise (and for equality
  restrictions) the graph stays on the CPU.
- `fill`: `predicate` is a non-centered 0/1 program; shade a fragment iff
  `ok && v != 0` (invalid is outside, as on the CPU). For inequalities it is
  `f <rel> 0` and `f` finite (and restrictions); for regions it is the boolean
  predicate (and restrictions). `boundaries` are centered zero-set programs
  (same host contract as `expression.program`) stroked over the fill; `style`
  (`solid`/`dashed`) is absent for inequalities (use the graph's
  `boundary_style`) and set per comparison for regions. A boundary that provably
  never reaches zero in the view is omitted. Inequality fields may be undefined
  in part of the view; regions require every comparison to have a boundary.
- Polar-implicit fields use `kind: "expression"` on `x, y` with `r = sqrt(x^2+y^2)`
  and `theta = atan2(y, x)` (times 180/pi in degrees mode), exactly what the CPU
  polar contour substitutes. The principal angle jumps across the negative x
  axis: a field that is not periodic in theta has a cut there, so a derivative
  based root test must not treat a sign flip across that axis as a root.
  Restrictions and jumps stay on the CPU.

Frontend (`shaders/implicit.ts`, `shaders/cache.ts`, `renderers/2d.ts`):

- `mask` is spliced into the stroke fragment with every global renamed
  (`Ls*`, `ls_*`, `locus_eval` get an `m_` prefix) and evaluated at the converged
  root point of each coverage sample; a root where `!(ok && v != 0)` contributes
  nothing. A graph without a mask gets the same shader text as before.
- `fill` becomes a fill-pass layer (a separate fragment shader that evaluates the
  predicate at four sub-pixel samples) followed by one ordinary stroke layer per
  boundary, in document order. The CPU preview mesh/contours are shown until all
  of a graph's passes are compiled. Dashed boundaries are drawn solid on the GPU.
- `polar: true` on an `expression` shader (optional, frontend-defined) makes the
  stroke pass reject a projection step that crosses the negative x axis.
- Driver programs are cached by `(pass, polar, program text, mask text)`. Numbers (a slider in the field,
  in a restriction `{x<a}` or in a fill predicate `y<=a sin(x)`) are uniforms, so moving a slider leaves the
  text, the key and the driver program alone: `scripts/bench/gpu.mjs` counts compiles over a sweep and
  expects zero.

### Loops, and fills whose lines are hidden

A tail-recursive function (`Node::Iterate` in the fast evaluator) is a `for` in the shader. The builder has
one loop construct (`begin_loop` / `end_loop` in `crates/shader`): the parameters are `LsSample` variables
carried from pass to pass (so each keeps its own validity, as the CPU's lazy arguments do), the body is
emitted once inside `for(int it=0;it<limit;it++)`, and its branches are `if/else if` on `ok && v!=0` (an
undefined condition is false, as in `ls_select`): a branch either leaves with a value or assigns every new
parameter at once (normalizing -0.0 to +0.0 as the evaluator does). No branch taken, or running out of the
1000 passes, leaves the value undefined. The body costs its nodes once, so the Mandelbrot example is 37 nodes
(the same chain unrolled is at least 18 nodes a pass, over 430 for 24, past the 256-node cap
and the inliner stops at 16 deep; `tests/gpuloop.rs` measures it). One loop at a time (no nesting); a tail that is a call or a piecewise
stays on the CPU.

It is used only where the interval analysis (`fast/interval/contract.rs`) proves float32 safety: the state
box after each pass is the hull of the previous one pushed through a pass, narrowed first by the negation of
every exit condition ahead of the branch taken (a general forward/backward pass over `+ - * ^n abs sqrt`
inside a comparison, not a pattern for `a^2+b^2`), for at most `limit` rounds. Every node of every branch
must stay below 1e38 over the whole box; each carried parameter must be finite and provably defined. Anything
else (a squaring loop with no bounding exit, a reciprocal state) is drawn on the CPU. A loop is a step
function, so it only ever draws as a fill whose lines are hidden. A loop that never exits costs 1000 passes
per pixel; there is no static bound on the trip count to cap it with.

`SamplingOptions.hidden_line_ids` (set by the frontend from `hideLines`, like `cpu_implicit_ids`) tells the
engine a row's boundary is not drawn. Its fill then needs no stroke, so the two reasons a fill stayed on
the CPU (a strict relation's dashed stroke, a field with jumps that a stroke cannot project onto) no longer
apply; the predicate is evaluated per pixel and need only be float32-safe over the view. With the lines
shown, `y<x^2`, `floor(x)<=y` and the Mandelbrot fill stay on the CPU.

### Why a graph is on the CPU

A graph the GPU was offered (`prefer_implicit_shader`) and declined carries `shader_note`, a clause that
follows "drawn on the CPU because" (a strict inequality's dashed boundary, jumps, a restriction that cannot
be proven defined, a view past single precision, an operation the shader does not have). The row shows it
as a small **CPU** tag whose tooltip is the reason. Across 399 published equations 43% draw on the GPU; the
declines are strict `<`/`>` (21), jumps (11), unsupported operations (6), dashed region boundaries (5),
unsupported powers (3), and nothing to draw in the view (4). None was the 256-node cap, the
far-from-origin gate, a restriction or a polar graph.

Engine entry points: `expression_shader_for`, `inequality_shader_for`,
`region_shader_for`, `polar_shader_for` in `graphing/shader.rs`. Programs that
need none of this generate byte-identical GLSL (golden hashes in
`fast/shader.rs` tests).

## Validation

- `cargo test -p locus-shader`: sharing, resource limits, power specialization.
- `cargo test -p locus-core --lib`: frontend lowering, lexical bindings,
  structural phase recognition, fallback behavior, and existing core tests.
- `bun run test`: camera-relative coefficient propagation and
  existing application checks.
- `bun run wasm` followed by `bun run test:shaders` with Vite running: actual
  WebGL2 transform-feedback values/validity and analytic gradients against the
  WASM evaluator, in radians and degrees; pixel checks for circles, poles and
  repeated roots; deliberate driver rejection; shader-path sampling timings.
- `bun run build`: TypeScript and production bundle.

The differential test uses a small representable coordinate grid and numerical
finite differences away from nondifferentiable points. Passing it is evidence
for these operations and cases, not a proof for all real inputs or GPU drivers.
Timings include compilation/serialization and coarse sampling on the WASM side;
they must not be presented as GPU frame times or universal speedups.

## Local preparation benchmark

A warm WASM run of `bun run bench:implicit` measured the median of three calls
at contour resolution 100. The intervals below are symmetric about zero; the
listed span is their positive endpoint. Both columns include the same JSON
request boundary. GPU preparation includes the small picking preview, not a
full contour. These are different output representations and accuracy budgets.

| Expression | Span | Contour preparation | Shader preparation |
| --- | ---: | ---: | ---: |
| `sin(x)+sin(y)=sin(x*y)` | 10 | 53.74 ms | 0.63 ms |
| same | 50 | 55.16 ms | 0.45 ms |
| same | 200 | 67.13 ms | 0.41 ms |
| `sin(1.3*x)+cos(.7*y)=sin(x*y+.2*x)` | 10 | 69.50 ms | 0.82 ms |
| same | 50 | 93.90 ms | 0.70 ms |
| same | 200 | 109.35 ms | 0.67 ms |

Contour results at spans 50 and 200 were partial, and would ordinarily require
additional frontend tile refinement. Shader results skip that tile queue.
The WebGL differential test reports renderer identity and a synchronized draw
measurement separately; software SwiftShader results are not hardware GPU FPS.
