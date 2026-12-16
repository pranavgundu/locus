# Desmos parity: Math Tools guides

What Locus does against the Desmos help center's [Math Tools](https://help.desmos.com/hc/en-us/categories/4406369954701-Math-Tools) guides, checked on 2026-11-25. Each item was checked by running the guides' own examples through the engine, or by driving the app in a browser. This is not a claim of complete parity: rerun the tests below for current results.

## Graphing Calculator (User Guide, Graph Settings, Log Scale)

| Area | State |
| --- | --- |
| Expressions, sliders and playback modes, movable points, folders, notes, images, tickers and actions | Supported |
| Inequalities, restrictions with `and`/`or`, shading between curves (`x^2≤y≤x`) | Supported |
| Tables with math cells, Zoom Fit, regressions with `~`, export to the expression list | Supported. **Add regression** inserts `y₁~` for a hand-written model; the preset model menu appears only on rows made from a preset (for example in imported graphs). |
| Lists: ranges, element-wise arithmetic, indexing and filters | Supported. Fractional indices round down and out-of-range ones are undefined, as in Desmos |
| `for` generalization into matrices (`f(r,c) for r=R; c=C`), including in definitions and function bodies, and a 1×1 matrix acting as a number | Supported |
| One-argument functions drawn as `y=f(x)`, except those that take a list or a matrix (`F(L)=L[1]+L[2]`, `T(M)=tanh(M[r;c]) for …`), which Desmos does not graph either | Supported |
| Recursion: `f(n)=f(n-1)+2` with a base case, piecewise `g(n)={n=1:1,…}` | Supported, including the **Add base case** button |
| Complex mode: `real`, `imag`, `conj`, `arg`, `|z|` | Supported |
| Matrices: `det`, `trace`, `rref`, `rank`, `rows`, `columns`, `A^T`, `A^{-1}`, `A[i;j]`, the `#ab` dimension shortcut, matrix × point | Supported |
| Settings: grid on/off, polar grid, minor gridlines, axis numbers, each axis, axis labels, π tick steps, bounds, Lock Viewport, radians/degrees, projector mode | Supported |
| **Logarithmic axes** | **Supported**, on either axis or both (Graph settings → Log x-axis / Log y-axis). The view and the engine's geometry are in log₁₀ coordinates along a log axis, so rendering, shaders, picking and panning stay linear; rows given by an expression are sampled in those coordinates, and the rest is mapped (`crates/core/src/graphing/sampling/axes.rs`, `src/graph/axes.ts`). Intercepts are not marked, data plots use a linear y-axis, and images keep linear positions. |
| Create Table from a function or point ("Edit List") | Supported as **Make table** under a function definition (asks for from, to and count, samples through the engine with the document's other definitions, up to 200 points), a point, or a list of numbers or points. It inserts a new x/y table after the row in one undo step and leaves the source row alone; Desmos replaces the list row with a one-column table. Undefined values become empty cells. (`src/engine/sample.ts`, `src/lib/table.ts`, `tests/wasm/tables.test.ts`) |
| Keyboard trace and spoken curve summary | **Supported.** With the graph focused and one expression selected, **T** starts a trace along its curve (left and right step along it, shift for bigger steps, up and down jump to the next or previous key point, Home and End go to the ends, Escape or T stops) and **S** describes the curve: visible x and y extent, x- and y-intercepts, local minima and maxima from the engine's key points. Both speak through an `aria-live` region. Curves drawn by shader (some implicit curves) have no polyline and say they cannot be traced. (`src/graph/access.ts`, `tests/wasm/access.test.ts`) Not browser-tested with a real screen reader. |
| Audio trace, Braille mode, Enlarge Display | Missing (the light and dark themes stand in for reverse contrast). Audio trace was left out: sound output cannot be tested here. Braille and Enlarge Display are out of scope. |

## 3D Calculator (User Guide, 3D Graph Settings, Extending 2D to 3D, Cylindrical and Spherical)

| Area | State |
| --- | --- |
| Surfaces `z=f(x,y)`, implicit surfaces, 3D inequalities and restrictions, slices such as `x^2+y^2=1{z=3}` | Supported |
| Curves and inequalities in x and y alone, drawn in the xy-plane | Supported, including inequality shading |
| Parametric curves in `t` and surfaces in `u`, `v` (default ranges `[0,1]`) | Supported |
| `segment`, `triangle`, `sphere`, `vector`, `distance`, `midpoint`, `.x/.y/.z`, `|a|`, `a·b`, `a×b` | Supported |
| Cylindrical `r=…` and spherical `rho=…` (φ measured from +z) | Supported. In 3D, Locus draws `r=2` as the cylinder; Desmos draws a circle unless Extend to 3D is ticked. |
| **Extend to 3D** checkbox, and `+0z` | Supported (the engine used to miss a `z` written right after a coefficient, as in `0z`) |
| Translating and scaling spheres, triangles, segments and vectors | Supported |
| Settings: Axes & Grid, XY plane, Numbers, Labels, Perspective (orthographic to full), Translucent surfaces, Disable lighting / rotation / zoom, radians/degrees, complex mode | Supported |
| View: Default Orientation, XY Orientation, spin after a released drag, click to stop, arrow-key rotation, Alt+±zoom | Supported |
| **Separate x, y, z bounds** (Zoom Square, Center Origin) | **Engine half only.** The engine samples a box: x and y are the viewport (already independent and off-center), z comes from the new `z_min`/`z_max` sampling options (absent means z spans x, the cube, so old requests are unchanged). `src/graph/box.ts` holds the per-axis representation with Zoom Square and Center Origin as tested functions. **Not wired to the 3D view**, which still assumes a cube centered on the origin in: `cubeHalf` and the sampled-tier logic (`engine/scene.ts`, `engine/viewport.ts`), the single `u_half` uniform and `v_p/u_half` clipping in `graph/shaders/3d.ts`, `clipSegment3D(half)` in `graph/clip.ts`, `half` through `graph/Space.tsx` (guides, ticks, axes, camera fit, `project`) and `graph/renderers/3d.ts`, and the saved `camera.zoom` (one number). Wiring it means a vec3 half plus center in the shaders, a saved box in the graph file and two toolbar actions. (`tests/wasm/box.test.ts`, `crates/core/src/graphing/tests.rs`) |
| Importing from a `desmos.com/3d/…` link (opens in 3D with the camera direction and range) | Supported |
| Saving the spin with the graph | Supported: a released drag leaves `camera.spin` (radians per millisecond about z), saved in files, autosave and versions, and resumed on open; older saves have none. |
| Importing the other Desmos 3D view settings (perspective, translucency, axes) | Missing. The repo holds no captured 3D `getState()` fixture beyond `worldRotation3D`, `viewport`, `threeDMode` and `product`, which are already read, and the names and units of Desmos's other 3D fields could not be verified here, so none were guessed. |

## Geometry and transformations (also usable in the graphing calculator)

| Area | State |
| --- | --- |
| `point`, `segment`, `line`, `ray`, `vector`, `circle`, `arc`, `polygon`, `angle`, `directedangle`, `parallel`, `perpendicular`, `anglebisector`, `midpoint`, `intersection`, `glider` | Supported |
| `circle(center, point)` and `circle(center, segment)` | Supported |
| `length`, `distance`, `area`, `perimeter`, `vertices`, `angles`, `directedangles`, `segments`, `radius`, `center`, `coterminal`, `supplement`, `.start`, `.end` and other properties | Supported |
| `translate`, `rotate`, `reflect`, `dilate`, and transformation functions such as `R(x)=rotate(x,(0,0),pi/2)` | Supported. `rotate` uses the calculator's angle unit. |
| Shape arithmetic: shape ± point or vector, k·shape, matrix·shape | Supported |
| Importing from a `desmos.com/geometry/…` link: degrees, hidden grid and axes, every constructed object (named segments and lines draw, as in Desmos) in a **Construction** folder | Supported. Objects keep Desmos's internal names (`T_{oken3}`); their labels carry the names shown in Desmos. |
| The Geometry Tool app itself (toolbar construction, Shift-click tokens, dragging gliders) | Not in scope: it is a separate product |

## Other tools

The Notebook, Scientific, Four Function and Matrix calculators are separate Desmos products. Their expression features (fractions, `ans`-free evaluation, lists, complex numbers and matrix operations) are covered above, but their own interfaces are not reproduced.

## Checks

```sh
cargo test -p locus-core              # includes transform, classification and geometry tests
bun run wasm && bun test tests/wasm/tools.test.ts
```
