# Locus engine reference

This is the detailed reference for the calculation engine: syntax, the JSON API and numerical behavior. For a friendlier introduction to using the calculator, read the [user guide](../site/src/content/docs/) (the **?** button in the toolbar). The examples work in the expression editor and through the JSON API.

## Requests and definitions

The JSON entry point is `locus_core::api::execute_json`; WASM exposes `engine(JSON.stringify(request))`. JavaScript adapters can call `engine(request)` from `src/engine/backend/index.ts`. Source expressions and supported calculator LaTeX are accepted through their respective API paths.

```json
{"operation":"evaluate","source":"integral(t^2,t,0,2)"}
```

```json
{"operation":"graph_source","id":"curve","source":"(cos(t),sin(t)) for 0<=t<=2pi","viewport":{"x_min":-2,"x_max":2,"y_min":-2,"y_max":2}}
```

`scene` requests evaluate a document's definitions and return per-expression values, errors, and sampled graph geometry. Definitions may reference later definitions; cyclic and unresolved references return errors. Set `latex: true` on scene requests when supplying calculator LaTeX. Set `context.complex_mode: true` on evaluation requests for complex arithmetic.

The Rust session model supports serialization, undo/redo, and slider state. The calculator saves its document to browser storage half a second after the last change, and at least every two seconds while something keeps changing (`src/io/autosave.ts`); a graph too big for session storage goes to IndexedDB (`src/io/drafts.ts`); API consumers persist state themselves.

## Math input

The expression editor is `crates/mathfield`. Fractions, roots, scripts, Greek symbols, spaces, upright operator names, selection, clipboard, and editing history belong to that editor. It emits calculator LaTeX, which scene requests accept with `latex: true`. Typing shortcuts (`sqrt`, `pi`, `sum`, `int`, digits after a letter becoming a subscript) are listed in the user guide and defined in `src/lib/words.ts`.

The function palette (Cmd/Ctrl+K), the suggestions under the editor and the signature hint read the engine's function list: the `catalog` operation returns `{name, signature, description}` for every callable name, from `crates/core/src/expression/signatures.rs`. A Rust test fails when a builtin has no entry there or an entry names nothing. Misspelled names in a row get a did-you-mean from `src/lib/suggest.ts` and `src/lib/explain.ts`; a graph that takes over 1.5 s shows a Stop notice (`src/engine/slow.ts`).

## Actions and clickable points

A row containing `->` (`\to` in calculator LaTeX) is an action, for example `a->a+1`; several assignments are comma-separated and assigning a variable twice in one action is an error. Writing it as a definition names it: `I=a->a+2`. Running an action (the row's Run button, or a click) evaluates every right side against the current values, then writes each result back into the defining row as one undo step. The frontend lives in `src/engine/actions.ts` and the engine in `crates/core/src/action.rs`; named action rows are passed to the engine as `definitions`, so actions can call each other by name.

A point row has an optional `click` field, set under "On click" in its style menu. It holds plain text: an action name (`I`) or an action (`a->a+2`). A click that does not move on such a point runs it (`runClick`) in place of selecting the row; failures are shown at the bottom of the graph. In 2D a drag still moves the point. In 3D a point behind a solid surface cannot be clicked, and a click that stops a spin does only that. The field is saved with the row.

The graph can also have one **ticker** (add it from the **+** menu at the bottom of the list), as in Desmos: an action such as `a->a+1` that runs over and over while its play button is on, at most once per display frame and no sooner than its interval (in milliseconds) after the previous run started. A run never starts while the previous one is still going. Ticker steps are playback, like a playing slider, so they are not undo steps. As with a playing slider, the graph shows a quicker preview while the ticker keeps changing values (numbers, lists or points), lets each calculation finish rather than restarting it at every step, and draws at full detail once the values stop changing. Ticker steps run beside the graph's calculation rather than waiting for it, so a costly graph, such as a network's output curve, does not slow its own training down. The ticker and its interval are saved with the graph; it always opens paused. If a run fails, the ticker stops and shows the error.

## Color fields

A row's style menu has a **Color field**: an expression in `x`, `y` and `z` that returns a color. Every vertex of the row's graph takes the color the field gives at its position, and the color blends along curves and across surfaces. It works for 2D curves and points and for 3D surfaces, space curves and points.

Name a color with a definition and put the name in the field, or write the color there directly:

```
C=rgb(255*(z+3)/6, 100, 255-255*(z+3)/6)     field: C
rgb(255*abs(sin(x)), 40, 200)                 field: written inline
```

`rgb` takes 0 to 255, and `hsv`, `okhsv`, `oklab` and `oklch` work too. Channels that leave their range are clamped, so a gradient keeps going past its ends. In 2D, `z` is 0. In the engine, the `colors` map of a document (row id to field source) does the same. The sampled geometry then carries `vertex_colors`, one `[r, g, b]` per vertex (`-1` where the field gave none), and surface triangles carry `colors`.

## Matrices and vectors

In the editor, typing the word `matrix` (for example `A=matrix`) turns it into a 2×2 grid of cells. Dragging the grip at its bottom-right corner (or the arrow keys on the grip) adds or removes rows and columns, up to 12 each, keeping filled cells. Cells are shaded math fields that take expressions, and blank cells are 0, so `det(A)`, `rref(A)` and `adj(A)` work on it. The grid is stored on the row and read by the engine as `A=matrix([[...],[...]])`. Matrices can also be written as text: `matrix([[1,2],[3,4]])`. Common operations include `det(M)`, `inverse(M)`, `transpose(M)`, `rref(M)`, `ref(M)`, `rank(M)`, `adj(M)`, `trace(M)`, `diag(v)`, and elementwise functions such as `tanh(M)`. `f(r,c) for r=R; c=C` builds a matrix from a formula (see the table below), and `count(rows(M))` is its number of rows. `eigenvalues(M)` returns values in solver order (real or complex) for matrices up to 256×256 using bounded Schur iterations; nonconvergence returns an explicit error. `eigenvectors(M)` returns real eigenvectors as columns of a matrix when possible, or a list of column vectors when complex entries are needed; the general eigenvector solver is limited to dimension 45. The symmetric Jacobi path has a separate work budget. Lists and matrices store up to 65,536 elements (matrices at most 256×256); oversized inputs return an error.

A 2×2 or 3×3 matrix times a point, vector or shape transforms it, as in Desmos: with `M=matrix([[0,-1],[1,0]])`, `M*(1,2)` is `(-2,1)` and `M*polygon(...)` turns the polygon. Circles, arcs and spheres stay round only under a similarity (a rotation or reflection times a uniform scale); any other matrix applied to them is an error rather than a silent ellipse. In the editor, `#` and two digits (`A=#24`) make an empty grid of that many rows and columns.

A vector is entered with angle brackets: `<3,4>` draws an arrow from the origin to (3,4), and `<1,2,3>` is the 3D version. Components can be expressions or sliders, as in `<a,b+1>`. Use `vector(P,Q)` for an arrow between two points. Write comparisons inside a component in parentheses, since `>` closes the vector. When the components use `x` and `y`, as in `<y,-x>` or `<sin(y),cos(x)>`, the row is a vector field: a grid of arrows scaled by magnitude (the same field `vectorfield(y,-x)` draws). In 3D mode the arrows lie on the floor plane `z=0`.

A vector-valued path can be entered as `(t^2,3t) for 0<=t<=2`. `speed_at((t^2,3t),t,2)` returns 5. Definite integrals of vector-valued expressions integrate each component, so `integral((t,t^2),t,0,1)` returns the point `(0.5,1/3)`.

## Statistics and data

Enter numeric data as a list, for example `d=[2,4,4,7,9]`. Then use `mean(d)`, `median(d)`, `stdev(d)`, `stdevp(d)`, `var(d)`, `varp(d)`, `min(d)`, `max(d)`, `sum(d)`, `prod(d)`, `count(d)`, `first(d)`, `last(d)`, `sort(d)`, or `unique(d)`. `stats(d)` returns a summary value; named fields include `.mean`, `.median`, `.min`, `.max`, `.q1`, `.q3`, `.stdev`, and `.var`.

`total`, `mean` and `prod` of a list built over a whole-number range, such as `total([sin(k x)/k for k=[1...2000]])` or `mean(cos(x*[1...30])/[1...30])`, run as a single fast sum whenever every term is defined for the whole range (a division by `k` needs the range to avoid 0, a `sqrt` or `ln` needs it to stay in its domain). Otherwise the list is built and the undefined elements are skipped, as always.

For paired data, use `corr(x_1,y_1)`, `spearman(x_1,y_1)`, `cov(x_1,y_1)`, or `covp(x_1,y_1)`. Regression rows use Desmos-style forms such as `y_1 ~ m x_1+b`; data lists must have matching lengths. Any model in free parameters works, e.g. `y_1 ~ a sin(b x_1+c)+d`, and `{1<b<5}` after the model restricts a parameter. Fitted parameters become variables you can use elsewhere, along with a residual list (`e_1`, ...) you can plot or use in table columns. Results show r for simple linear fits and R² otherwise, plus RMSE. Under a table, **Add regression** inserts `y_1 ~` below it, focused, for you to write the model; **Export to expression list** inserts the fitted function. Table and matrix cells are math fields, so `1/2` types as a fraction and cells may hold expressions or slider names. Turn on **Drag points** for a table to move its points on the graph and watch the fit update, and use **Zoom fit** to frame your data. Models that are not linear in their parameters are solved numerically and can land in a poor fit: restrict parameters, rescale your data, or rewrite the model in linear form. Cyclic or unresolved references report an error.

Distribution constructors include `normaldist(0,1)`, `uniformdist(0,1)`, `tdist(5)`, `chisqdist(4)`, `binomialdist(10,0.3)`, `poissondist(2)`, and `geodist(0.3)`. Distribution methods include `.pdf(x)`, `.cdf(x)`, `.inversecdf(p)`, `.mean`, `.stdev`, and `.random()`. For example, `normaldist(0,1).cdf(1.96)` gives the standard normal cumulative probability at 1.96; `.sample()` draws a random value. Multivariate normal distributions can be written `normaldist([0,0],matrix([[1,0],[0,1]]))`; use `.pdf([x,y])`, `.mean`, `.covariance`, and `.sample()` (or `.sample(10)` for ten draws). The covariance matrix must be symmetric positive definite; multivariate CDF is not supported. Discrete distributions use their supported methods and parameters; inspect the returned error if an argument is outside its domain.

Definite integrals use `integral(f,t,a,b)` or calculator LaTeX such as `\int_0^2 t^2 dt`. For example, `integral(t^2,t,0,2)` evaluates ∫₀²t²dt. A partial derivative can be written `derivative(x^2*y,x)`. A cumulative-integral solution family can be written `integral(t^2,t,0,x)+C`; add a separate `C=0` slider definition to vary the integration constant. A slope field for a first-order equation `y'=f(x,y)` is available as `slopefield(f(x,y))`, for example `slopefield(x-y)`. `antiderivative(x^2,x)` (or `indefinite_integral(x^2,x)`) draws five representative curves for the corresponding indefinite-integral family together with its slope field, using a symbolic primitive when available and numeric integration otherwise. Use `slopefield(f(x,y))` when you want only a direction field.

To enter an indefinite integral with the keyboard, type `int`, press **Tab twice** to leave both limits empty, type the integrand, then its differential (for example, `x^2`, **Tab** to leave the exponent, then ` dx`). Alternatively, choose **functions → Calculus → ∫ f dx**, which places the caret directly after the integral sign, or type `antiderivative(x^2,x)`. Both blank limits mean indefinite; one filled limit requires the other. The five plotted curves represent different constants of integration, not a single numeric answer. Their reference stays fixed when you pan or zoom. Non-elementary integrands such as `antiderivative(e^(-x^2),x)` are sampled numerically.

`histogram(d,1)`, `dotplot(d,1)`, and `boxplot(d)` draw statistical plots. A histogram's optional width controls bin size; a dot plot's optional width controls grouping. `quantile(d,p)` uses a probability `p` from 0 to 1 and interpolates. Quartiles (`quartile(d,k)`, `stats(d).q1` and `.q3`, and a box plot's box) are the medians of the lower and upper halves of the data. These calculations follow the engine's definitions for sample versus population variance and quartiles, which can differ from other calculators' conventions.

More statistical plots: `barplot(d)` draws bars of relative frequency (each value's share of the data; an optional second argument sets the bin width, default 1). `qqplot(d)` returns the points of a normal QQ plot (standard normal quantile of `(i-0.5)/n` against the i-th sorted value); a straight line means the data look normal. `residplot(x,y)` returns `(x, residual)` points for the least-squares line (a third argument fits a polynomial of that degree). `confband(x,y)` and `predband(x,y)` return the outline of the 95% confidence band (the mean response) or prediction band (a new observation) of the least-squares line, upper edge left to right then lower edge back, and a third argument sets the level: draw one filled with `polygon(confband(x_1,y_1))`. Lists of points plot as points, so `qqplot` and `residplot` need no other wrapper.

Probability patterns need no new functions. With `N=normaldist(0,1)`, `P(a<X<b)` is `N.cdf(b)-N.cdf(a)`; shade it with `0<=y<=N.pdf(x){a<=x<=b}` and a tail with `{x<=a}` or `{x>=b}`. A sampling-distribution (central limit) demo: `m=[mean(random(30)) for k=[1...2000]]`, then `histogram(m,0.01)`; `mean(m)` and `stdev(m)` approach the population mean and the population standard deviation divided by the square root of 30. Use `N.sample(30)` in place of `random(30)` to sample a distribution.

Regression rows show a **Diagnostics** section: adjusted R², the residual standard error with its degrees of freedom, and for each parameter its standard error, a two-sided p-value against 0 and a 95% interval, from `s²(JᵀJ)⁻¹` with the model's derivative at the fit (exact for models linear in their parameters, a linear approximation otherwise). For a straight line these equal the textbook values and the slope row matches `regression_slope_t_test` in `inference.rs`. Nothing is shown for an exact fit or when the parameters cannot be told apart. Tick **Plot** beside the residuals to plot them against the input.

A bare expression in plot variables graphs as the function it would be after `f(…)=`, so no `y=` or `f(x,y)=` is needed. One of a single variable is a curve in 2D and 3D: `sin(t)` draws `y=sin(x)`, and `y^2` draws `x=y^2`. One of two variables is a surface in 3D: `sin(x)+sin(y)` draws `z=sin(x)+sin(y)`. Like `f(x,y)=…`, it draws nothing in 2D. Variables named `x` and `y` keep their axes, and any others fill the remaining axes in the order `z, t, u, v, r, theta`, so `u*v` draws `z=x*y`. An undefined name such as the `a` in `sin(a)` still offers a slider.

Scalar equations such as `x^2+y^2=1` render as level sets. `gradient(x^2+y^2)` draws the two-dimensional gradient vector field of a scalar potential; use `slopefield(f(x,y))` for a first-order equation field.

## Polar, parametric, and differential geometry

Polar coordinates use `polar(radius,angle)`, which returns a Cartesian point. For example, `polar(2,pi/2)` is `(0,2)` in radians. Negative radii are allowed. `polarcoords((3,4))` returns `(5,atan2(4,3))`: a nonnegative radius and the principal angle in `[-pi,pi]` (or `[-180,180]` in degrees). The origin uses angle zero.

| Feature | Example |
| --- | --- |
| Polar function | `r=1+cos(theta)` |
| Polar function on a domain | `r=1+cos(theta) for 0<=theta<=pi` |
| Named polar function | `polar(R(theta))=1+cos(theta)` graphs `r=R(theta)` and defines `R` |
| Polar-parametric curve | `polar(1+t,2t) for 0<=t<=pi` |
| Parametric function | Define `P(t)=(t^2,t^3)`, then plot `P(t)` |
| Domained parametric function | `P(t) for -2<=t<=3` |
| Open or mixed domain | `P(t) for 0<t<=2` (also accepts `2>=t>0`) |
| Derivative vector | `P'(2)`, `P''(2)`, or `derivative(P(t),t) with t=2` |
| Component derivative | `derivative(P(t).x,t) with t=2` |
| Parametric tangent slope | `parametricslope(P(t),t) with t=2` gives `3` |
| Componentwise integral | `integral(P(t),t,0,1)` gives `(1/3,1/4)` |
| Parametric area | `parametricarea(P(t),t,0,1)` gives `2/5` |
| Arc length | `arclength((3t,4t),t,0,2)` gives `10` |
| Polar radial derivative | After `polar(R(theta))=1+cos(theta)`, use `R'(pi/2)` |

A named polar function is declared with `polar(...)` around its left side: `polar(R(theta))=sin(theta)` draws the circle `r=sin(theta)`, and `R` can be called, differentiated and integrated like any function. The same body without `polar`, `R(theta)=sin(theta)`, is an ordinary function definition: like any definition of a function of something other than `x`, it is not drawn. The parameter name is free (`polar(S(t))=2` is a circle of radius 2); the curve's angle is always θ.

### Polar area, slope and arc length

These are formulas, not functions. Typing `polararea`, `polarslope` or `polararclength` in the editor (or pressing those keys under **functions → Polar & parametric**) replaces the word with the formula and leaves the caret in its first blank; **Tab** moves through the remaining blanks in reading order.

| Typed | Inserted (radians) | Example |
| --- | --- | --- |
| `polararea` | `½∫ₐᵇ (r)² dθ` | bounds `0`, `2π`, r `1+cos θ` gives `3π/2` |
| `polararclength` | `∫ₐᵇ √((r)² + (d/dθ (r))²) dθ` | bounds `0`, `2π`, both r `2` gives `4π` |
| `polarslope` | `d/dθ((r) sin θ) ⁄ d/dθ((r) cos θ) with θ=( )` | both r `2`, θ `π/4` gives `-1` |

All angles follow the calculator's radians/degrees setting. In degrees mode θ is in degrees, so the area and arc-length formulas are inserted with the conversion factor written out: `½·(π/180)∫(r)² dθ` and `∫√((π/180)²(r)² + (d/dθ (r))²) dθ`; with bounds `0` and `360`, r `2` gives `4π` for both. The slope is a ratio of two θ-derivatives, so its formula is the same in both modes.

The area formula is the oriented swept area: reversing its bounds changes its sign, and multiple traversals count multiple times. `parametricarea` computes the signed integral `∫ y(t) x'(t) dt`. It is not an automatic union-area calculation for loops or self-intersections. Arc lengths are nonnegative in either direction and accept 2D or 3D point-valued paths. Vertical or singular tangents return an undefined slope rather than a finite number.

Domain bounds can reference definitions or sliders and are recomputed when they change. Domain restrictions on a function, such as `P(t)=(t,t^2){2<t<=3}`, remain in force when plotting, differentiating, and integrating it. An unqualified 2D or 3D parametric curve uses the default `0<=t<=1`; add `for` to set a different interval. Named functions, their derivatives, and `polar(...)` can all be used directly as the body of a continuous `for` expression. Undefined intervals remain disconnected. These operations use the engine's existing symbolic derivative rules and bounded numerical integrator; unsupported symbolic derivatives and divergent or unresolved integrals report errors.

## Additional examples

`cbrt(-8)` returns −2; `nthroot(32,5)` returns 2. Complex mode supports `real(z)`, `imag(z)`, `conj(z)`, `abs(z)`, and `arg(z)`. It turns on by itself when any row uses `i` or takes `real`, `imag` or `conj` of something. The degrees setting still applies to real angles in complex mode (`sin(90)` is 1 and `arg(i)` is 90 in degrees); trigonometric functions of complex arguments, such as `sin(i)`, are always evaluated in radians. A graph whose value is real at every real point is drawn in complex mode exactly as with complex mode off, on the same fast and GPU paths: anything built from real constants and functions, except `sqrt`, `ln` and `log` of an argument that could be negative, and a non-integer power of a base that could be negative, which have imaginary values there (`sin(x)+sin(y)=sin(xy)` and `sqrt(x^2+y^2)=2` qualify; `y=sqrt(x)` does not). In complex mode a negative base to a non-integer power takes the principal value, as for complex bases: `(-1)^x` is `e^(iπx)`, so `imag((-1)^x)` draws `sin(πx)`, and `(-8)^(1/3)` is `1+1.732i`. Integer powers stay real, and `cbrt(x)` and `nthroot(x,n)` keep their real roots, so use `cbrt(x)` for the real cube root of a negative number.

### Functions over the complex plane

Define a function directly through the real part `a` and imaginary part `b` of its input. For example, `f(a+bi)=a^2-b^2` enables complex mode and gives `f(3+4i)=-7`. The head also accepts `a+ib`, `bi+a`, and explicit multiplication such as `a+b*i`. An enabled definition of `i` as a variable takes precedence over this notation.

In 2D the row is a function definition. Choose **View in 3D** to draw its real-valued output as the height over the complex plane. While a complex definition is visible, the grid is at `z=0` and its axes are labeled **Re** and **Im**. Once `f(a+bi)` is defined, a separate row `f(x+yi)=1` draws its level curve on the plane. Use explicit multiplication in plain engine source, for example `f(x+y*i)=1`.

For complex-valued output, put the quantity to show on the vertical axis in its own row. With `f(w)=w^2`, use `z=abs(f(x+yi))` for magnitude or use `real`, `imag`, or `arg` in place of `abs` for the real part, imaginary part, or angle. In 2D, `real(f(x+yi))=0` draws a contour of the real part. You can also name a component with `u(a,b)=real(f(a+bi))` and draw the equivalent level curve with `u(x,y)=0`.

`z=x^2+y^2`, `z=x+y`, and supported implicit surfaces return 3D mesh geometry. Geometry constructors include `arc((1,0),(0,1),(-1,0))`, `segment((0,0),(1,1))`, `polygon(...)`, and point tuples. Surfaces are drawn in the calculator's 3D mode.

`circle(center, r)` takes a number, a point on the circle, or a segment whose length is the radius. Shapes (segments, lines, rays, circles, arcs, polygons, triangles, spheres) move with point arithmetic: adding or subtracting a point or vector translates them (`P+(2,3)`), a number scales them about the origin (`2P`, `P/2`), and a matrix transforms them. `rotate(object, center, angle)` measures the angle in the calculator's angle unit (radians by default); a measured `angle(...)` value turns by its own size.

For statistics, define a list in a document and evaluate functions against it. The second scalar argument of `normaldist(mean,stdev)` is standard deviation, while the second multivariate argument is a covariance matrix. `normaldist().inversecdf(0.975)` finds a quantile; `normaldist().cdf(2)-normaldist().cdf(-2)` gives the probability between −2 and 2. Distribution constructors accept either case, including `NORMALDIST`; user-defined names retain their case. Supported Desmos-style syntax does not imply complete Desmos compatibility.

## Desmos spellings

These forms follow Desmos and give the same results:

| Feature | Example | Result |
| --- | --- | --- |
| Ranges, with or without commas and a step | `[1...5]`, `[1,...,5]`, `[1,3...9]`, `[0,0.5,1,...,3]` | Values given beyond the first two must continue the same step |
| Ranges count toward their end | `[5...1]` | `[5,4,3,2,1]` |
| Two-variable list comprehensions | `[10a+b for a=[1,2], b=[1,2,3]]` | `[11,21,12,22,13,23]`: the first variable changes fastest, unless a later list refers to an earlier variable (`j=[1...i]`) |
| Matrix comprehensions | `M=r+10c for r=[1,2]; c=[1,2,3]` | A 2×3 matrix, one row per `r` and one column per `c`, in definitions and function bodies too (`A(p)=p[r] for r=[1...3]; c=[1]`). Each cell draws its own `random()`. In brackets, `[… for r=R; c=C]` is a list of rows instead |
| Indices round down | `L[2.6]`, `M[1.9999999999999996;1]` | `L[2]`, `M[1;1]`; an index below 1 or past the end is undefined, so a computed index that floating point leaves just short of an integer still works |
| A 1×1 matrix is a number | `O=matrix([[3]])`: `O+1`, `sqrt(O)`, `[O,2]` | `4`, `1.732…`, `[3,2]`. Scaling, powers and matrix products keep it a matrix (`2O`, `O^2`, `OM`) |
| Parameters shadow `i` | `f(i)=i+1`, `[i^2 for i=[1,2]]` | `f(2)=3`, `[1,4]`: a parameter or loop variable named `i` is not the imaginary unit |
| `with` substitutions | `a+b with a=1, b=2` | `3`; `for` and `with` rows are never read as equations |
| Two-argument arctangent | `arctan(y,x)` | Same as `atan2(y,x)` |
| Percent of | `20% of 50` | `10` |
| Reducers pair list arguments | `mean([1,2],[3,10])`, `max([1,7],[3,2])` | `[2,6]`, `[3,7]`; a number pairs with every element |
| Polygon from coordinate lists | `polygon([0,1,0],[0,0,1])` | Same as listing the three vertices |
| Graph paper size | `width`, `height` | The graph's size in CSS pixels, updated as it resizes |
| `for` over a substitution | `[P.x+s with s=10, P=L[k] for k=[1...3]]` | `for` ranges over the whole `… with …`; a `with` value never swallows it |
| A condition on a whole list | `L[length(L)=2]` | All of `L` when it holds, `[]` when it does not |
| Restrictions on any value | `polygon(A,B,C){a>0}`, `rgb(255,0,0){a>0}` | The shape or color while the condition holds, undefined otherwise |
| Several conditions in one restriction | `x^2 {x<-1, x>1}` | Defined where any of them holds, as the branches of a piecewise would be |
| Several points traced in `t` | `f(t)+[(0,0),(3,0)]` | One curve per point, over `0≤t≤1` or a `for` interval |

## Beyond Desmos

Where Desmos's behavior is an accident of its implementation, Locus does the mathematically sound thing instead:

| Feature | Example | Result |
| --- | --- | --- |
| Tables from `;` | `[p+10q for p=[1,2]; q=[1,2,3]]` | `[[11,21,31],[12,22,32]]`: one row per `p`, one column per `q` |
| Base cases with `with` | `h(n)=h(n-1)+1 with h(0)=0` | A recursion and its base case in one definition |
| Recursion on lists | `r(n)={n=0:1, n r(n-1)}`, then `r([1...5])` | `[1,2,6,24,120]`: item by item, as with any function |
| Recursion of any shape | `h(m,k)={m=0:k, h(m-1,k+1)}` | Accumulators and list arguments recurse directly; depth reaches 100+ |
| Tail recursion as a loop | `g(n,a,b,c,d)={n=0:0, a^2+b^2>4:n, g(n-1,a^2-b^2+c,2ab+d,c,d)}` | A function whose only calls to itself are the whole value of a branch runs as a loop of up to 1000 passes in a graph, with no call stack: the Mandelbrot escape count draws in a tenth of a second |
| Undefined condition | `{ln(x)>0:1,2}` at `x=-1` | `2`: a condition that is undefined counts as false, in every part of the engine |
| Infinity is a value | `ln(0)`, `max([1,∞])`, `1/∞` | `-∞`, `∞`, `0` |
| Division by zero is not | `1/0`, `0^(-1)`, `csc(0)` | Undefined: the one-sided limits disagree, so no value is right |
| Improper integrals | `∫_0^∞ e^(-t) dt`, `∫_1^∞ sin(t)/t dt`, `∫_1^∞ 1/t dt` | `1`; the oscillating tail is summed; "integral diverges" |

Expressions nest up to about 300 levels and functions call up to 128 deep, within the stack every host gives the engine (`api::STACK_BYTES`); deeper input reports an error.

In 3D mode, rows in other coordinate systems draw as surfaces, as in Desmos 3D. `theta` and `phi` are the azimuth and the angle from the +z axis.

| Feature | Example |
| --- | --- |
| Spherical | `rho=2+sin(3theta)sin(phi)` |
| Cylindrical radius | `r=2+cos(z)` |
| Height over polar coordinates | `z=r^2/4`, `z=sin(3theta)` |
| `y` as a function of `x` and `z` | `y=sin(x)+z` |
| Surface over the unit square | `(u, v, u^2-v^2)` with `u` and `v` in `[0,1]` |
| Solid inequality | `x^2+y^2+z^2<4` is filled and clipped to the view cube |

A relation in `x` and `y` alone stays a curve or region in 3D, drawn on the floor plane `z=0` (an inequality's shading too), and so do polygons, vectors, slope fields and statistics plots. A relation that also mentions `z` is a surface or solid, even through a zero coefficient: `y=x^2-2+0z` is the parabolic cylinder, which is how Desmos documents extending a curve. The style menu's **Extend to 3D** box adds that term for you in 3D mode only (`extend3d` on the row), so the same row is still a curve in 2D.

In 2D these spellings keep their 2D meaning (`r=2` is a circle and `rho`, `phi` are ordinary names). Documents sent to the engine opt in with `"three_d": true`, which the calculator sets in 3D mode.

### Numerical search and iteration

`nsolve(f,x,a,b)` is the smallest root of `f` in `[a,b]` (a sign change along a fine grid, refined by bisection; a sign change across a pole is skipped, and a root the function only touches is not found). `nsolve(f,x,guess)` runs Newton's method from `guess` with the symbolic derivative. `minimize(f,x,a,b)` and `maximize(f,x,a,b)` give the place where `f` is least or greatest in `[a,b]` (the best of a fine grid, then golden-section search; ties go to the smaller `x`). `limit(f,x,a)` is the two-sided limit, sampled at closing distances and Richardson-extrapolated; `limit(f,x,a,1)` and `limit(f,x,a,-1)` come from one side, `a` may be `∞`, and a limit that grows without bound is `±∞`. Where the two sides disagree there is no value. `iterate(F,x0,n)` applies the one-argument function `F` to `x0` (a number or a point), `n` times; with a constant `n` it also runs as a loop in a graph. `odesolve(F,x0,y0,x1)` is `y(x1)` for `y' = F(x,y)`, `y(x0) = y0`, with the adaptive solver of the `ode` operation, and `odepath(F,x0,y0,x1,n)` is the solution as `n` points. A function you define with one of these names takes precedence.

## Keyboard trace and tables from functions

With the graph focused and one expression selected, **T** traces its curve (left and right arrows step along it, up and down jump between key points, Escape stops) and **S** reads out its visible extent, intercepts and turning points; both are announced to screen readers. Under a function definition, a point or a list, **Make table** samples it into a new x/y table (functions ask for from, to and count, at most 200 points).

## Point, label and playback styles

Beyond color and line options, a row's style menu has the following options, all saved with the row and read from imported Desmos graphs:

- **Points**: eight marks (point, open, cross, square, plus, triangle, diamond, star), a size, an outline in the paper color, hiding the marks, and joining a point list in order with a line that breaks at undefined points. These work the same in 2D and 3D.
- **Fill**: opacity of shaded inequalities and polygons.
- **Labels**: position (eight sides or centered), size, angle, text outline, and showing a label only while the pointer is on its point. Label text can include values as in Desmos: `${a}` shows the current value of any expression (typed as math, such as `${\frac{a}{2}}`), and `${a:.2f}` fixes the decimals. On a list of points, a list value pairs with the points by index, so points `(L, L^2)` labelled `L=${L}` each show their own `L`. Inside `${…}`, `x`, `y` and `n` are the point's coordinates and its 1-based index, unless the graph defines those names. `{x}`, `{y}` and `{n}` work without the `$`.
- **Playback** (sliders; a link can start it with `?play=1`, see the guide's Saving page): speed from 0.05× to 20× (a sweep takes 6 s at 1×), and what happens at the maximum: loop to the minimum, turn back, stop, or keep counting past it. Imported Desmos sliders play back and forth unless the graph says otherwise.

**Images** (from the **+** menu) place a picture on the 2D graph, as in Desmos. Its center, width, height, angle and opacity are expressions, so they can follow sliders: the center is a point, width and height are in graph units (a negative size mirrors the picture), the angle turns it counterclockwise in the graph's angle mode, and opacity runs from 0 to 1. A new image is 10 units wide at the origin and keeps the picture's proportions. An image is drawn under the graphs unless it is switched to the front. It hides while any of its fields is undefined. Pictures are saved inside the graph, so very large ones are scaled down to 2048 pixels on their longest side (SVG pictures are kept as they are). PNG and SVG export include images. The Export menu also has **Export 2x image** and **Export 4x image** (a larger PNG, painted once at that size), **Export animation…** (a slider as WebM or GIF) and **Export Desmos JSON** (the shared subset, with a list of what was left out; checked only by importing it back into Locus). Under a table, **Copy** gives tab-separated text and **CSV** downloads a CSV file. Images from imported Desmos graphs keep their web address. A web picture appears in PNG export only if its server allows cross-origin reads.

Graph settings add a polar grid, separate x- and y-axis switches, a first-quadrant-only grid, a viewport lock (panning and zooming stop working, but bounds can still be typed), and projector mode (thicker lines and larger text).

In 3D, following Desmos 3D's graph settings: **Axes & grid** (`noAxes3d`), **Axis labels** (`noAxisNames`), **XY plane** (the floor grid, `grid`), a **Perspective** slider from orthographic (0) to strong perspective (1, default 0.5), **Translucent surfaces**, **Enhanced lighting** (`richLighting`: a denser edge where a surface turns away from the viewer and a lighter far side, off by default), and **Disable lighting / rotation / zoom**. A row's opacity (its style menu) applies to its surface: surfaces with opacity under 1, and every surface under *Translucent surfaces*, are drawn after the solid ones, far to near by the middle of their bounding box, so the picture does not depend on the order of the rows (a surface with its own opacity shows only its nearest layer; *Translucent surfaces* shows every layer). The view also has default-orientation and look-down-z buttons, a released drag keeps the cube spinning until a click, and the focused graph turns with the arrow keys (`Alt`+`+`/`−` zoom). A system set to reduce motion does not spin it. Contour lines are spread over the part of the surface the box shows. Axis numbers, axis names and point labels hide with their place on the graph when a solid surface is in front of it. These settings are saved with the graph.

## Backend numerical behavior

The direct derivative API uses the same symbolic rules as notebook expressions, so adding a large constant does not erase a small derivative through numerical cancellation. `derivative(nthroot(x,3),x)` works on negative inputs; derivatives of matrix constructors act on each entry. Unsupported symbolic rules return an explicit error. At a cusp such as `abs(x)` at zero, the derivative is undefined.

Plain-source API requests and LaTeX requests support the Greek alphabet, uppercase Greek, and variant glyphs. Adjacent symbols such as `αβ` multiply; Greek notebook definitions resolve through the same dependency engine as Latin definitions. Unicode powers form one exponent: `2¹⁰` is 1024 and `2⁻³` is 0.125. ASCII `^` remains right associative: `2^3^2` is 512.

Matrix systems use pivoted elimination directly, including multiple right-hand sides. Determinants keep their power-of-two scale separately so alternating very large and small diagonal entries do not overflow merely because of pivot order. The final answer must still be representable as a finite floating-point number.

Distribution `.pdf`, `.cdf`, and `.inversecdf` methods accept lists for scalar distributions. For example, `normaldist().cdf([-1,0,1])` returns three probabilities. Use `.logpdf(x)` for log density when ordinary density would underflow; multivariate normal distributions also support `.logpdf([x,y,...])`. A multivariate PDF accepts one coordinate vector, while `.sample(n)` returns `n` vectors. Multivariate CDF is currently unavailable and returns an explicit error.

Backend labels accept `${expression:.2f}` for fixed decimals or `${expression:.3e}` for scientific notation. Point-label templates also accept `{x:.2f}`, `{y:.2f}`, `{z:.2f}` (in 3D), and `{n}`; precision must be from 0 to 12.

Implicit contours refine crossing cells to a shared lattice, solve their edge roots, and join identical endpoints. This avoids disconnected strokes caused by inconsistent neighboring cells. Sampling remains finite: the engine reports partial quality if a contour exceeds its work budget. Exact periodic line families remain independent of zoom; arbitrary oscillatory equations cannot promise every mathematical detail at every scale.

Polar and parametric sampling refines curved intervals between seed points and breaks undefined intervals, asymptotes and jumps in step or piecewise functions. Parameter domains remain part of the expression; refinement does not extend them. Like implicit sampling, refinement has a bounded work budget and reports partial quality when that budget is exhausted.

## Inference, sampling and the function reference

The tests return one inference value; `.p` (alias `.pvalue`), `.pleft`, `.pright`, `.ptwo`, `.score`, `.stderr`, `.estimate`, `.dof`, `.n`, `.lower` and `.upper` read it, `.conf(level)` gives the interval at another level as a list, and `.null(v)` replaces the null value (a mean, a proportion or a difference). In expressions the t, z and proportion tests are two-sided at 95% (`.pleft` and `.pright` give the one-sided p-values); the chi-square tests report the upper tail as `.p`.

| Form | Test |
| --- | --- |
| `ttest(L)` | One-sample t against a mean of 0 (use `.null(m)`) |
| `ttest(A,B)` | Welch's two-sample t, unequal variances; `.estimate` is the difference of means and `.dof` Welch's fractional degrees of freedom |
| `ttest(n,mean,sd)`, `ttest(na,ma,sa,nb,mb,sb)` | The same from summaries |
| `ztest(L,sd)`, `ztest(A,sa,B,sb)`, `ztest(n,mean,sd)`, `ztest(na,ma,sa,nb,mb,sb)` | z-tests with known population standard deviations |
| `zproptest(x,n)`, `zproptest(xa,na,xb,nb)` | One proportion against 0.5 (`.null(p)` to change it), or two proportions |
| `chisqgof(observed)`, `chisqgof(observed,expected)` | Goodness of fit |
| `chisqtest(col1,col2,...)` | Independence in a table of counts, one list per column: `chisqtest([10,30],[20,25]).p` is 0.0612 |

`ttest([1,2,3,4,5],[2,4,6,8,10])` has `.p` 0.1075, `.score` -1.897, `.dof` 5.88 and `.estimate` -3; `ttest(25,5,2,30,6,3).p` is 0.1465; `zproptest(45,100,60,100).p` is 0.0337; `ztest([1,2,3],1,[4,5,6],2).p` is 0.0201.

The engine's `statistics` operation (the JSON API, not a typed expression) has more: each test above also takes `level` and `tail` (`"Left"`, `"Both"` or `"Right"`), and two tests have no expression form. `regression_slope_t_test` takes `x`, `y`, `null_slope`, `level` and `tail` and tests the slope of the least-squares line (for the points (1,2.1) to (6,12.2) in the engine's own test it returns slope 2.02 with standard error 0.0428 and 4 degrees of freedom); `chi_square_independence` takes the counts row by row in `observed` with `rows` and `columns`. `shuffle`, `random_list`, `random_sample` and `random_uniform` take a `seed` and are repeatable. In the calculator, a prediction from a regression is the fitted function itself: after `y_1 ~ m x_1+b`, `m*6+b` is the predicted value at 6.

`random(n)` is `n` uniform numbers, `random(L)` one item of `L`, `random(L,n)` `n` items with replacement, `shuffle(L)` a random order and `D.random(n)` (or `D.sample()`) draws from a distribution; the values change from one evaluation to the next, so a fixed data set is better built from a formula. `mad(L)` is the mean absolute deviation about the mean (`mad([2,4,4,7,9])` is 2.24). `quartile(L,k)` takes the median of each half (the first quartile of 1 to 8 is 2.5) where `quantile(L,p)` interpolates (the 0.25 quantile is 2.75).

`nsolve`, `minimize`, `maximize`, `limit`, `iterate`, `odesolve` and `odepath` (above): the first argument of `iterate`, `odesolve` and `odepath` must be the name of a function you have defined (`F(x,y)=x-y`, then `odesolve(F,0,1,2)`), `F` for `iterate` takes one argument and `F` for the ODE forms two. `odepath` returns the points computed so far if the solution stops existing, so a path can be shorter than the `n` you asked for.

The function reference (`site/src/content/docs/reference.mdx`) lists every built-in function. It is generated by `node scripts/tools/reference.mjs` from `BUILTIN_NAMES` in `crates/core/src/expression/catalog.rs` and the notes in that script; `tests/wasm/reference.test.ts` fails when a function is missing from the page or the page lists one the engine lacks, and runs every example on it.
