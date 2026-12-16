// Example graphs for the guide (site/, `<Examples />`): the gallery's, grouped by `group`, and smaller
// ones shown in the guide section named by `section`. The calculator opens any of them when
// its address ends in `?example=<id>`. Each row's `latex` is exactly what
// the editor holds; `show` is how the guide writes it (what you would type), when that
// differs from the LaTeX enough to matter.
import {
  DEFAULT_CAMERA, DEFAULT_SETTINGS, expression, newId,
  type Camera3D, type ExpressionRow, type GraphSettings, type Ink, type Row, type View2D,
} from "../state/model";

const L = String.raw;

export type ExampleRow =
  | (Partial<ExpressionRow> & { latex: string; color?: Ink; show?: string })
  | { table: { latex: string; values: number[] }[] }
  | { note: string }
  | { folderTitle: string; rows: ExampleRow[] };

export type Example = {
  id: string;
  title: string;
  /** One or two sentences for the guide: what it shows and what to try. */
  about: string;
  /** Where the guide shows it: a gallery group, or the id of a guide section. */
  group?: (typeof GROUPS)[number];
  section?: string;
  rows: ExampleRow[];
  view?: View2D;
  mode?: "2d" | "3d";
  camera?: Camera3D;
  settings?: Partial<GraphSettings>;
};

export const GROUPS = ["Series & calculus", "Curves", "Patterns", "Data", "3D"] as const;

const slider = (min: number, max: number, step = 0) => ({ slider: { min, max, step } });
const domain = (min: string, max: string) => ({ domain: { min, max } });
const square = (half: number, cx = 0, cy = 0): View2D => ({ xMin: cx - half, xMax: cx + half, yMin: cy - half * 0.7, yMax: cy + half * 0.7 });

export const EXAMPLES: Example[] = [
  // ---- Series & calculus ----
  {
    id: "fourier-square",
    title: "Fourier square wave",
    group: "Series & calculus",
    about: "Add up odd sine harmonics and a square wave appears. Drag n to add terms and watch the overshoot at each jump (the Gibbs phenomenon) refuse to shrink.",
    rows: [
      { latex: "n=5", ...slider(1, 50, 1) },
      { latex: L`y=\frac{4}{\pi}\sum_{k=1}^{n}\frac{\sin\left(\left(2k-1\right)x\right)}{2k-1}`, color: "oxblood", show: "y=4/pi sum_(k=1)^n sin((2k-1)x)/(2k-1)" },
      { latex: L`y=\operatorname{sign}\left(\sin\left(x\right)\right)`, color: "ink", lineStyle: "dashed", lineWidth: 1.5, opacity: 0.6, show: "y=sign(sin(x))" },
    ],
    view: square(7),
  },
  {
    id: "epicycles",
    title: "Epicycle heart",
    group: "Series & calculus",
    about: "Eight spinning circles, each riding the tip of the last, trace a heart. K sets how fast each circle turns and B how big it is; the heart is nothing but their sum. Play p to watch it draw itself, then change a number in B and see the shape tear.",
    rows: [
      { latex: "p=5.2", ...slider(0, 2 * Math.PI) },
      { latex: L`K=\left[-1,-3,2,-2,3,1,4,-4\right]`, show: "K=[-1,-3,2,-2,3,1,4,-4]" },
      { latex: L`B=\left[12.5,-3,-2.5,-2.5,1,0.5,-0.5,-0.5\right]`, show: "B=[12.5,-3,-2.5,-2.5,1,0.5,-0.5,-0.5]" },
      { latex: L`T=\left[\left(\operatorname{total}\left(-B\left[1...m\right]\sin\left(K\left[1...m\right]p\right)\right),\operatorname{total}\left(B\left[1...m\right]\cos\left(K\left[1...m\right]p\right)\right)\right)\operatorname{for}m=\left[1...8\right]\right]`, hidden: true, show: "T=[(total(-B[1...m]sin(K[1...m]p)),total(B[1...m]cos(K[1...m]p))) for m=[1...8]]" },
      { latex: L`\operatorname{circle}\left(\left(0,0\right),12.5\right)`, color: "ink", opacity: 0.25, lineWidth: 1.5, show: "circle((0,0),12.5)" },
      { latex: L`\left[\operatorname{circle}\left(T\left[m-1\right],\operatorname{abs}\left(B\left[m\right]\right)\right)\operatorname{for}m=\left[2...8\right]\right]`, color: "ink", opacity: 0.35, lineWidth: 1.5, show: "[circle(T[m-1],abs(B[m])) for m=[2...8]]" },
      { latex: L`\left[\operatorname{segment}\left(T\left[m-1\right],T\left[m\right]\right)\operatorname{for}m=\left[2...8\right]\right]`, color: "ink", lineWidth: 2, show: "[segment(T[m-1],T[m]) for m=[2...8]]" },
      { latex: L`\left(\operatorname{total}\left(-B\sin\left(Kt\right)\right),\operatorname{total}\left(B\cos\left(Kt\right)\right)\right)`, color: "oxblood", lineWidth: 5, ...domain("0", "p"), show: "(total(-B sin(Kt)),total(B cos(Kt)))" },
      { latex: L`T\left[8\right]`, color: "oxblood", pointSize: 12, show: "T[8]" },
    ],
    view: { xMin: -26, xMax: 26, yMin: -21, yMax: 21 },
  },
  {
    id: "taylor-sine",
    title: "Taylor polynomials",
    group: "Series & calculus",
    about: "The degree-(2n+1) Taylor polynomial of sin x hugs the curve for longer as n grows, then shoots off to infinity.",
    rows: [
      { latex: L`y=\sin\left(x\right)`, color: "ink", lineWidth: 4, opacity: 0.35, show: "y=sin(x)" },
      { latex: "n=3", ...slider(0, 12, 1) },
      { latex: L`y=\sum_{k=0}^{n}\frac{\left(-1\right)^{k}x^{2k+1}}{\left(2k+1\right)!}`, color: "prussian", show: "y=sum_(k=0)^n (-1)^k x^(2k+1)/(2k+1)!" },
    ],
    view: square(10),
  },
  {
    id: "riemann-sum",
    title: "Riemann sums",
    group: "Series & calculus",
    about: "Left-endpoint rectangles under a curve. Increase n and the total area closes in on the integral.",
    rows: [
      { latex: L`f\left(x\right)=2+\sin\left(2x\right)+\frac{x}{2}`, color: "oxblood", show: "f(x)=2+sin(2x)+x/2" },
      { latex: "n=8", ...slider(1, 100, 1) },
      { latex: "a=0", ...slider(-5, 5) },
      { latex: "b=6", ...slider(-5, 10) },
      { latex: L`w=\frac{b-a}{n}`, show: "w=(b-a)/n" },
      { latex: L`X=a+\left[0...n-1\right]w`, show: "X=a+[0...n-1]w" },
      { latex: L`\left[\operatorname{polygon}\left(\left(c,0\right),\left(c+w,0\right),\left(c+w,f\left(c\right)\right),\left(c,f\left(c\right)\right)\right)\operatorname{for}c=X\right]`, color: "prussian", show: "[polygon((c,0),(c+w,0),(c+w,f(c)),(c,f(c))) for c=X]" },
      { latex: L`\sum_{k=1}^{n}wf\left(X\left[k\right]\right)`, show: "sum_(k=1)^n w f(X[k])" },
      { latex: L`\int_{a}^{b}f\left(x\right)dx`, show: "int_a^b f(x) dx" },
    ],
    view: { xMin: -1.5, xMax: 7.5, yMin: -1, yMax: 6 },
  },
  {
    id: "tangent-line",
    title: "Tangent line",
    group: "Series & calculus",
    about: "Slide a to move the point of tangency along the curve. The line's slope is f′(a), worked out symbolically.",
    rows: [
      { latex: L`f\left(x\right)=\frac{x^{3}}{6}-x`, color: "oxblood", show: "f(x)=x^3/6-x" },
      { latex: "a=1.2", ...slider(-4, 4) },
      { latex: L`\left(a,f\left(a\right)\right)`, color: "prussian", show: "(a,f(a))" },
      { latex: L`y=f'\left(a\right)\left(x-a\right)+f\left(a\right)`, color: "prussian", show: "y=f'(a)(x-a)+f(a)" },
      { latex: L`f'\left(a\right)`, show: "f'(a)" },
    ],
    view: square(6),
  },
  {
    id: "slope-field",
    title: "Pendulum phase portrait",
    group: "Series & calculus",
    about: "The vector field ⟨y, −sin x⟩ of a swinging pendulum. Closed loops are swings back and forth; the waves above and below are a pendulum spinning over the top.",
    rows: [
      { latex: L`<y,-\sin\left(x\right)>`, color: "ink", opacity: 0.55, show: "<y,-sin(x)>" },
      { latex: L`\frac{y^{2}}{2}-\cos\left(x\right)=\left[-0.6,-0.2,0.3,0.7,0.98,1.4,2\right]`, color: "oxblood", show: "y^2/2-cos(x)=[-0.6,-0.2,0.3,0.7,0.98,1.4,2]" },
    ],
    view: square(8),
  },

  // ---- Curves ----
  {
    id: "lissajous",
    title: "Lissajous figures",
    group: "Curves",
    about: "Two perpendicular oscillations at different frequencies. Whole-number ratios close into knots; play δ to spin the figure.",
    rows: [
      { latex: "a=3", ...slider(1, 10, 1) },
      { latex: "b=4", ...slider(1, 10, 1) },
      { latex: L`\delta=0.5`, ...slider(0, 2 * Math.PI), show: "delta=0.5" },
      { latex: L`\left(\sin\left(at+\delta\right),\sin\left(bt\right)\right)`, color: "plum", lineWidth: 3, ...domain("0", L`2\pi`), show: "(sin(at+delta),sin(bt))" },
    ],
    view: square(1.8),
  },
  {
    id: "roses",
    title: "Rose curves",
    group: "Curves",
    about: "r = cos(kθ) has k petals when k is odd and 2k when it is even. With k = p/q a fraction, the petals overlap and weave; try p = 1 for a limaçon-like loop.",
    rows: [
      { latex: "p=7", ...slider(1, 12, 1) },
      { latex: "q=4", ...slider(1, 12, 1) },
      { latex: L`r=\cos\left(\frac{p}{q}\theta\right)\operatorname{for}0\le\theta\le2\pi q`, color: "oxblood", show: "r=cos(p/q theta) for 0<=theta<=2pi q" },
    ],
    view: square(1.8),
    settings: { polarGrid: true },
  },
  {
    id: "butterfly",
    title: "Butterfly curve",
    group: "Curves",
    about: "Temple Fay's transcendental butterfly. It takes six full turns, 0 ≤ t ≤ 12π, for the wings to fill in.",
    rows: [
      { latex: L`R\left(t\right)=e^{\cos\left(t\right)}-2\cos\left(4t\right)-\sin^{5}\left(\frac{t}{12}\right)`, show: "R(t)=e^cos(t)-2cos(4t)-sin^5(t/12)" },
      { latex: L`\left(\sin\left(t\right)R\left(t\right),\cos\left(t\right)R\left(t\right)\right)`, color: "plum", lineWidth: 2, ...domain("0", L`12\pi`), show: "(sin(t)R(t),cos(t)R(t))" },
    ],
    view: square(4.6, 0, 0.6),
  },
  {
    id: "spirograph",
    title: "Spirograph",
    group: "Curves",
    about: "A hypotrochoid: the path of a pen held at distance d from the center of a wheel of radius b rolling inside a ring of radius a.",
    rows: [
      { latex: "a=7", ...slider(1, 12, 1) },
      { latex: "b=3", ...slider(1, 12, 1) },
      { latex: "d=5", ...slider(0, 10) },
      { latex: L`\left(\left(a-b\right)\cos\left(t\right)+d\cos\left(\frac{a-b}{b}t\right),\left(a-b\right)\sin\left(t\right)-d\sin\left(\frac{a-b}{b}t\right)\right)`, color: "prussian", lineWidth: 2, ...domain("0", L`2\pi b`), show: "((a-b)cos(t)+d cos((a-b)/b t),(a-b)sin(t)-d sin((a-b)/b t))" },
    ],
    view: square(11),
  },
  {
    id: "bezier",
    title: "Bézier curve",
    group: "Curves",
    about: "Drag the four control points. The cubic Bézier curve starts and ends at the outer two and is pulled toward the inner two.",
    rows: [
      { latex: L`A=\left(-4,-2\right)`, color: "ink", show: "A=(-4,-2)" },
      { latex: L`B=\left(-2,3\right)`, color: "ink", show: "B=(-2,3)" },
      { latex: L`C=\left(3,4\right)`, color: "ink", show: "C=(3,4)" },
      { latex: L`D=\left(4,-1\right)`, color: "ink", show: "D=(4,-1)" },
      { latex: L`\operatorname{polygon}\left(A,B,C,D\right)`, color: "ink", lineStyle: "dashed", lineWidth: 1, fillOpacity: 0, show: "polygon(A,B,C,D)" },
      { latex: L`f\left(t,p,q,r,s\right)=\left(1-t\right)^{3}p+3t\left(1-t\right)^{2}q+3t^{2}\left(1-t\right)r+t^{3}s`, show: "f(t,p,q,r,s)=(1-t)^3p+3t(1-t)^2q+3t^2(1-t)r+t^3s" },
      { latex: L`\left(f\left(t,A.x,B.x,C.x,D.x\right),f\left(t,A.y,B.y,C.y,D.y\right)\right)`, color: "oxblood", lineWidth: 3.5, show: "(f(t,A.x,B.x,C.x,D.x),f(t,A.y,B.y,C.y,D.y))" },
    ],
    view: square(6, 0, 1),
  },
  {
    id: "projectiles",
    title: "Projectile envelope",
    group: "Curves",
    about: "Thrown at the same speed v at five angles at once (a list), every path stays under one dashed parabola, the envelope of all possible throws.",
    rows: [
      { latex: "v=10", ...slider(1, 20) },
      { latex: "g=9.8", noSlider: true },
      { latex: L`A=\left[1...5\right]\frac{\pi}{12}`, show: "A=[1...5]pi/12" },
      { latex: L`y=x\tan\left(A\right)-\frac{gx^{2}}{2v^{2}\cos^{2}\left(A\right)}\left\{y\ge0\right\}`, color: "prussian", show: "y=x tan(A)-gx^2/(2v^2 cos^2(A)){y>=0}" },
      { latex: L`y=\frac{v^{2}}{2g}-\frac{gx^{2}}{2v^{2}}\left\{x\ge0\right\}\left\{y\ge0\right\}`, color: "oxblood", lineStyle: "dashed", show: "y=v^2/(2g)-gx^2/(2v^2){x>=0}{y>=0}" },
    ],
    view: { xMin: -1, xMax: 12, yMin: -1, yMax: 7 },
  },
  {
    id: "unit-circle",
    title: "Sine from the unit circle",
    group: "Curves",
    about: "Press play on t. A point goes round the unit circle, and its height traces out the sine wave to the right.",
    rows: [
      { latex: "t=1", ...slider(0, 2 * Math.PI), playMode: "loop" },
      { latex: L`x^{2}+y^{2}=1`, color: "ink", lineWidth: 1.5, show: "x^2+y^2=1" },
      { latex: L`P=\left(\cos\left(t\right),\sin\left(t\right)\right)`, color: "oxblood", show: "P=(cos(t),sin(t))" },
      { latex: L`Q=\left(t+2,\sin\left(t\right)\right)`, color: "oxblood", show: "Q=(t+2,sin(t))" },
      { latex: L`\operatorname{segment}\left(P,Q\right)`, color: "ink", lineStyle: "dotted", lineWidth: 1.5, show: "segment(P,Q)" },
      { latex: L`\operatorname{segment}\left(\left(0,0\right),P\right)`, color: "oxblood", lineWidth: 2, show: "segment((0,0),P)" },
      { latex: L`y=\sin\left(x-2\right)\left\{2\le x\le t+2\right\}`, color: "prussian", show: "y=sin(x-2){2<=x<=t+2}" },
    ],
    view: { xMin: -1.6, xMax: 8.8, yMin: -1.8, yMax: 1.8 },
  },

  // ---- Patterns ----
  {
    id: "sunflower",
    title: "Sunflower spiral",
    group: "Patterns",
    about: "Seed n sits at angle nα, at a distance from the center that grows like the square root of n. With α the golden angle the seeds pack perfectly; nudge α and they collapse into spokes.",
    rows: [
      { latex: L`\alpha=\left(3-\sqrt{5}\right)\pi`, show: "alpha=(3-sqrt(5))pi" },
      { latex: L`n=\left[1...1000\right]`, show: "n=[1...1000]" },
      { latex: L`\left(\sqrt{n}\cos\left(n\alpha\right),\sqrt{n}\sin\left(n\alpha\right)\right)`, color: "ochre", pointSize: 4, show: "(sqrt(n)cos(n alpha),sqrt(n)sin(n alpha))" },
    ],
    view: square(46),
  },
  {
    id: "sierpinski",
    title: "Sierpiński from Pascal",
    group: "Patterns",
    about: "Mark the odd entries of Pascal's triangle and a fractal appears. C(m+n, n) is odd exactly when m and n share no binary digit; K lists the place values, so the total counts shared 1s.",
    rows: [
      { latex: L`K=2^{\left[0...5\right]}`, show: "K=2^[0...5]" },
      { latex: L`\left[\left(m-n,-\sqrt{3}\left(m+n\right)\right)\left\{\operatorname{total}\left(\operatorname{mod}\left(\operatorname{floor}\left(\frac{m}{K}\right),2\right)\operatorname{mod}\left(\operatorname{floor}\left(\frac{n}{K}\right),2\right)\right)=0\right\}\operatorname{for}m=\left[0...63\right],n=\left[0...63-m\right]\right]`, color: "forest", pointSize: 2.5, show: "[(m-n,-sqrt(3)(m+n)){total(mod(floor(m/K),2)mod(floor(n/K),2))=0} for m=[0...63],n=[0...63-m]]" },
    ],
    view: { xMin: -80, xMax: 80, yMin: -118, yMax: 8 },
  },
  {
    id: "implicit-art",
    title: "Implicit tiles",
    group: "Patterns",
    about: "One equation, no y = in sight. Locus finds every point where sin(x² + y²) equals cos(xy), rings and tiles alike.",
    rows: [
      { latex: L`\sin\left(x^{2}+y^{2}\right)=\cos\left(xy\right)`, color: "prussian", lineWidth: 2, show: "sin(x^2+y^2)=cos(xy)" },
    ],
    view: square(6),
  },
  {
    id: "mandelbrot",
    title: "Mandelbrot in two rows",
    group: "Patterns",
    about: "The most famous fractal, from one recursive function and one line. g counts how many of 24 steps of z → z² + c are left when the point escapes, and the line shades every region where g falls below each value in the list, so the bands pile up into a glow. Zoom into the edge; for a deeper dive raise the 24 in both rows.",
    rows: [
      { latex: L`g\left(n,a,b,c,d\right)=\left\{n=0:0,a^{2}+b^{2}>4:n,g\left(n-1,a^{2}-b^{2}+c,2ab+d,c,d\right)\right\}`, show: "g(n,a,b,c,d)={n=0:0,a^2+b^2>4:n,g(n-1,a^2-b^2+c,2ab+d,c,d)}" },
      { latex: L`g\left(24,0,0,x,y\right)<\left[21,18,14,8,1\right]`, color: "plum", fillOpacity: 0.3, hideLines: true, show: "g(24,0,0,x,y)<[21,18,14,8,1]" },
    ],
    view: { xMin: -2.4, xMax: 1, yMin: -1.2, yMax: 1.2 },
    settings: { lockAspect: true },
  },
  {
    id: "heart",
    title: "Heart",
    group: "Patterns",
    about: "A sextic curve shaped like a heart, shaded where the left side is negative. Change < to = for just the outline.",
    rows: [
      { latex: L`\left(x^{2}+y^{2}-1\right)^{3}-x^{2}y^{3}<0`, color: "oxblood", fillOpacity: 0.35, show: "(x^2+y^2-1)^3-x^2y^3<0" },
    ],
    view: square(1.8, 0, 0.1),
  },

  // ---- Data ----
  {
    id: "normal-area",
    title: "Area under a bell curve",
    group: "Data",
    about: "The shaded area is the probability that a normal variable lands between a and b. Change the mean and spread and the curve follows.",
    rows: [
      { latex: L`\mu=0`, ...slider(-3, 3), show: "mu=0" },
      { latex: L`\sigma=1`, ...slider(0.3, 3), show: "sigma=1" },
      { latex: L`N=\operatorname{normaldist}\left(\mu,\sigma\right)`, show: "N=normaldist(mu,sigma)" },
      { latex: L`y=N.\operatorname{pdf}\left(x\right)`, color: "prussian", show: "y=N.pdf(x)" },
      { latex: "a=-1", ...slider(-5, 5) },
      { latex: "b=1.5", ...slider(-5, 5) },
      { latex: L`0\le y\le N.\operatorname{pdf}\left(x\right)\left\{a\le x\le b\right\}`, color: "prussian", hideLines: true, show: "0<=y<=N.pdf(x){a<=x<=b}" },
      { latex: L`N.\operatorname{cdf}\left(b\right)-N.\operatorname{cdf}\left(a\right)`, show: "N.cdf(b)-N.cdf(a)" },
    ],
    view: { xMin: -4.5, xMax: 4.5, yMin: -0.15, yMax: 0.6 },
    settings: { lockAspect: false },
  },
  {
    id: "regression",
    title: "Cooling coffee",
    group: "Data",
    about: "Temperatures of a cooling cup, fitted with Newton's law of cooling using ~; the restriction {0<b<1} tells the solver the cup is cooling. The fitted c is the room's temperature, and like every fitted parameter it is a variable: the dashed line is just y = c. Turn on Drag points under the table to see the fit follow.",
    rows: [
      { table: [
        { latex: "x_{1}", values: [0, 2, 4, 6, 8, 10, 12, 14, 16, 18, 20] },
        { latex: "y_{1}", values: [92.1, 79.5, 68.7, 60.6, 53.4, 47.9, 43, 39.5, 36, 33.7, 31.4] },
      ] },
      { latex: L`y_{1}\sim ae^{-bx_{1}}+c\left\{0<b<1\right\}`, color: "oxblood", show: "y1~ae^(-bx1)+c{0<b<1}" },
      { latex: "y=c", color: "ink", lineStyle: "dashed", lineWidth: 1.5 },
    ],
    view: { xMin: -3, xMax: 32, yMin: -8, yMax: 100 },
    settings: { lockAspect: false },
  },

  // ---- Statistics, dynamics and number patterns ----
  {
    id: "histogram-normal",
    title: "Histogram with a normal fit",
    group: "Data",
    about: "Four hundred heights, drawn as a histogram with a normal curve of the same mean and spread laid over them. Slide w to change the bin width: the curve rescales to stay on the bars. U is a fixed hash that stands in for random numbers, so the data are the same every time.",
    rows: [
      { note: "U(k) is a repeatable stand-in for random numbers: a fixed value between 0 and 1 for each k. Feed it to inversecdf and you get a sample from any distribution." },
      { latex: L`U\left(k\right)=\operatorname{mod}\left(\sin\left(12.9898k\right)\cdot43758.5453,1\right)`, hidden: true, show: "U(k)=mod(sin(12.9898k)*43758.5453,1)" },
      { latex: L`H=\operatorname{normaldist}\left(170,8\right).inversecdf\left(U\left(\left[1...400\right]\right)\right)`, hidden: true, show: "H=normaldist(170,8).inversecdf(U([1...400]))" },
      { latex: L`w=4`, ...slider(1, 10, 1), show: "w=4" },
      { latex: L`\operatorname{histogram}\left(H,w\right)`, color: "prussian", show: "histogram(H,w)" },
      { latex: L`y=\operatorname{length}\left(H\right)w\ \operatorname{normaldist}\left(\operatorname{mean}\left(H\right),\operatorname{stdev}\left(H\right)\right).pdf\left(x\right)`, color: "oxblood", lineWidth: 4, show: "y=length(H)w normaldist(mean(H),stdev(H)).pdf(x)" },
      { latex: L`\operatorname{stats}\left(H\right)`, show: "stats(H)" },
    ],
    view: { xMin: 135, xMax: 205, yMin: -12, yMax: 110 },
    settings: { lockAspect: false },
  },
  {
    id: "t-test-picture",
    title: "A t-test, pictured",
    group: "Data",
    about: "Two groups of 25, the second shifted by d. The curve is the t distribution the test compares them against, the dashed line is the test statistic, and the shaded tails together are the p-value. Drag d: the tails thin as the groups pull apart and fall below 0.05 near d = 8.3.",
    rows: [
      { note: "U(k) is a repeatable stand-in for random numbers (see Histogram with a normal fit)." },
      { latex: L`U\left(k\right)=\operatorname{mod}\left(\sin\left(12.9898k\right)\cdot43758.5453,1\right)`, hidden: true, show: "U(k)=mod(sin(12.9898k)*43758.5453,1)" },
      { latex: L`d=9`, ...slider(-15, 15, 0.5), show: "d=9" },
      { latex: L`A=\operatorname{normaldist}\left(50,10\right).inversecdf\left(U\left(\left[1...25\right]\right)\right)`, hidden: true, show: "A=normaldist(50,10).inversecdf(U([1...25]))" },
      { latex: L`B=\operatorname{normaldist}\left(50+d,10\right).inversecdf\left(U\left(\left[101...125\right]\right)\right)`, hidden: true, show: "B=normaldist(50+d,10).inversecdf(U([101...125]))" },
      { latex: L`T=\operatorname{ttest}\left(A,B\right)`, show: "T=ttest(A,B)" },
      { latex: L`y=\operatorname{tdist}\left(T.dof\right).pdf\left(x\right)`, color: "ink", lineWidth: 3, show: "y=tdist(T.dof).pdf(x)" },
      { latex: L`0\le y\le\operatorname{tdist}\left(T.dof\right).pdf\left(x\right)\left\{x\le-\operatorname{abs}\left(T.score\right)\right\}`, color: "oxblood", hideLines: true, fillOpacity: 0.85, show: "0<=y<=tdist(T.dof).pdf(x){x<=-abs(T.score)}" },
      { latex: L`0\le y\le\operatorname{tdist}\left(T.dof\right).pdf\left(x\right)\left\{x\ge\operatorname{abs}\left(T.score\right)\right\}`, color: "oxblood", hideLines: true, fillOpacity: 0.85, show: "0<=y<=tdist(T.dof).pdf(x){x>=abs(T.score)}" },
      { latex: L`x=T.score`, color: "oxblood", lineStyle: "dashed", show: "x=T.score" },
      { latex: L`x=-T.score`, color: "oxblood", lineStyle: "dashed", opacity: 0.5, show: "x=-T.score" },
      { latex: L`T.p`, show: "T.p" },
      { latex: L`T.conf\left(0.95\right)`, show: "T.conf(0.95)" },
    ],
    view: { xMin: -5, xMax: 5, yMin: -0.04, yMax: 0.46 },
    settings: { lockAspect: false },
  },
  {
    id: "sampling-mean",
    title: "Sampling distribution of the mean",
    group: "Data",
    about: "Each of 600 samples is n draws from a lopsided exponential population; the histogram is their means. At n = 1 you see the population itself. Raise n and the means pile into the bell the central limit theorem predicts, narrowing like 1/sqrt(n).",
    rows: [
      { note: "U(k) is a repeatable stand-in for random numbers (see Histogram with a normal fit). Here -ln(1-U) turns it into draws from an exponential population with mean 1." },
      { latex: L`U\left(k\right)=\operatorname{mod}\left(\sin\left(12.9898k\right)\cdot43758.5453,1\right)`, hidden: true, show: "U(k)=mod(sin(12.9898k)*43758.5453,1)" },
      { latex: L`n=12`, ...slider(1, 40, 1), show: "n=12" },
      { latex: L`M=\left[\operatorname{mean}\left(-\ln\left(1-U\left(n\ j+\left[1...n\right]\right)\right)\right)\ \operatorname{for}\ j=\left[1...600\right]\right]`, hidden: true, show: "M=[mean(-ln(1-U(n j+[1...n]))) for j=[1...600]]" },
      { latex: L`\operatorname{histogram}\left(M,0.05\right)`, color: "prussian", show: "histogram(M,0.05)" },
      { latex: L`y=30\ \operatorname{normaldist}\left(1,\frac{1}{\sqrt{n}}\right).pdf\left(x\right)`, color: "oxblood", lineWidth: 4, show: "y=30 normaldist(1,1/sqrt(n)).pdf(x)" },
      { latex: L`\operatorname{stdev}\left(M\right)`, show: "stdev(M)" },
      { latex: L`\frac{1}{\sqrt{n}}`, show: "1/sqrt(n)" },
    ],
    view: { xMin: -0.1, xMax: 3, yMin: -4, yMax: 52 },
    settings: { lockAspect: false },
  },
  {
    id: "monte-carlo-pi",
    title: "Estimating pi with dots",
    group: "Data",
    about: "Scatter N points over the unit square and count how many land inside the quarter circle: four times that share estimates pi. The dots come from a fixed hash, so the picture is the same every time; add points and the estimate settles.",
    rows: [
      { note: "U(k) is a repeatable stand-in for random numbers (see Histogram with a normal fit)." },
      { latex: L`U\left(k\right)=\operatorname{mod}\left(\sin\left(12.9898k\right)\cdot43758.5453,1\right)`, hidden: true, show: "U(k)=mod(sin(12.9898k)*43758.5453,1)" },
      { latex: L`N=1500`, ...slider(100, 4000, 100), show: "N=1500" },
      { latex: L`X=U\left(2\cdot\left[1...N\right]\right)`, hidden: true, show: "X=U(2*[1...N])" },
      { latex: L`Y=U\left(2\cdot\left[1...N\right]+1\right)`, hidden: true, show: "Y=U(2*[1...N]+1)" },
      { latex: L`\left(X,Y\right)\left[X^{2}+Y^{2}\le1\right]`, color: "prussian", pointSize: 3, show: "(X,Y)[X^2+Y^2<=1]" },
      { latex: L`\left(X,Y\right)\left[X^{2}+Y^{2}>1\right]`, color: "oxblood", pointSize: 3, show: "(X,Y)[X^2+Y^2>1]" },
      { latex: L`y=\sqrt{1-x^{2}}\left\{0\le x\le1\right\}`, color: "ink", lineWidth: 3, show: "y=sqrt(1-x^2){0<=x<=1}" },
      { latex: L`4\ \frac{\operatorname{length}\left(X\left[X^{2}+Y^{2}\le1\right]\right)}{N}`, show: "4 length(X[X^2+Y^2<=1])/N" },
    ],
    view: { xMin: -0.15, xMax: 1.15, yMin: -0.1, yMax: 1.1 },
  },
  {
    id: "skydiver",
    title: "Skydiver with a parachute",
    group: "Series & calculus",
    about: "Speed against time for a fall with air drag, from dv/dt = g - k(t)v^2, solved with odepath. Without a parachute the speed levels off at its terminal value (dashed) instead of climbing like g t; open the chute at time T and it drops to a gentle landing speed.",
    rows: [
      { latex: L`g=9.8`, noSlider: true, show: "g=9.8" },
      { latex: L`T=22`, ...slider(5, 60, 1), show: "T=22" },
      { latex: L`k\left(t\right)=0.0032+\frac{0.27}{\left(1+e^{\left(-1.5\left(t-T\right)\right)}\right)}`, hidden: true, show: "k(t)=0.0032+0.27/(1+e^(-1.5(t-T)))" },
      { latex: L`F\left(t,v\right)=g-k\left(t\right)v^{2}`, hidden: true, show: "F(t,v)=g-k(t)v^2" },
      { latex: L`F2\left(t,v\right)=g-0.0032v^{2}`, hidden: true, show: "F2(t,v)=g-0.0032v^2" },
      { latex: L`\operatorname{odepath}\left(F,0,0,80,81\right)`, color: "prussian", hidePoints: true, connectPoints: true, lineWidth: 4, show: "odepath(F,0,0,80,81)" },
      { latex: L`\operatorname{odepath}\left(F2,0,0,80,81\right)`, color: "ink", hidePoints: true, connectPoints: true, lineStyle: "dashed", lineWidth: 2.5, opacity: 0.6, show: "odepath(F2,0,0,80,81)" },
      { latex: L`y=g\ x`, color: "ochre", lineStyle: "dotted", lineWidth: 2.5, show: "y=g x" },
      { latex: L`y=\sqrt{\frac{g}{0.0032}}`, color: "ink", lineStyle: "dotted", lineWidth: 1.5, opacity: 0.6, show: "y=sqrt(g/0.0032)" },
      { latex: L`\operatorname{odesolve}\left(F,0,0,80\right)`, show: "odesolve(F,0,0,80)" },
    ],
    view: { xMin: -4, xMax: 84, yMin: -8, yMax: 90 },
    settings: { lockAspect: false },
  },
  {
    id: "harvest-portrait",
    title: "Harvested population",
    group: "Series & calculus",
    about: "A population that grows logistically while a constant amount h is harvested each year: dy/dt = y(1-y) - h. The arrows are the slope field, each curve is an odepath solution from a different starting size, and nsolve finds the two equilibria (dashed). Above the lower one a population recovers; below it, it collapses. Push h toward 0.25 and they merge.",
    rows: [
      { latex: L`h=0.15`, ...slider(0.02, 0.24, 0.01), show: "h=0.15" },
      { latex: L`F\left(t,y\right)=y\left(1-y\right)-h`, hidden: true, show: "F(t,y)=y(1-y)-h" },
      { latex: L`\operatorname{slopefield}\left(F\left(x,y\right)\right)`, color: "ink", opacity: 0.45, show: "slopefield(F(x,y))" },
      { latex: L`\operatorname{odepath}\left(F,0,0.1,8,33\right)`, color: "prussian", hidePoints: true, connectPoints: true, lineWidth: 3, show: "odepath(F,0,0.1,8,33)" },
      { latex: L`\operatorname{odepath}\left(F,0,0.25,8,33\right)`, color: "prussian", hidePoints: true, connectPoints: true, lineWidth: 3, show: "odepath(F,0,0.25,8,33)" },
      { latex: L`\operatorname{odepath}\left(F,0,0.4,8,33\right)`, color: "prussian", hidePoints: true, connectPoints: true, lineWidth: 3, show: "odepath(F,0,0.4,8,33)" },
      { latex: L`\operatorname{odepath}\left(F,0,0.6,8,33\right)`, color: "prussian", hidePoints: true, connectPoints: true, lineWidth: 3, show: "odepath(F,0,0.6,8,33)" },
      { latex: L`\operatorname{odepath}\left(F,0,0.8,8,33\right)`, color: "prussian", hidePoints: true, connectPoints: true, lineWidth: 3, show: "odepath(F,0,0.8,8,33)" },
      { latex: L`\operatorname{odepath}\left(F,0,1,8,33\right)`, color: "prussian", hidePoints: true, connectPoints: true, lineWidth: 3, show: "odepath(F,0,1,8,33)" },
      { latex: L`\operatorname{odepath}\left(F,0,1.3,8,33\right)`, color: "prussian", hidePoints: true, connectPoints: true, lineWidth: 3, show: "odepath(F,0,1.3,8,33)" },
      { latex: L`y=\operatorname{nsolve}\left(F\left(0,y\right),y,0.5,1\right)`, color: "forest", lineStyle: "dashed", lineWidth: 2.5, show: "y=nsolve(F(0,y),y,0.5,1)" },
      { latex: L`y=\operatorname{nsolve}\left(F\left(0,y\right),y,0,0.5\right)`, color: "oxblood", lineStyle: "dashed", lineWidth: 2.5, show: "y=nsolve(F(0,y),y,0,0.5)" },
    ],
    view: { xMin: -0.4, xMax: 8.4, yMin: -0.35, yMax: 1.55 },
    settings: { lockAspect: false },
  },
  {
    id: "henon-attractor",
    title: "Henon attractor",
    group: "Patterns",
    about: "Apply the map (x, y) -> (1 - a x^2 + y, b x) thirty times from 1000 starting points along the x axis, with iterate, and they spread over a fractal ribbon. Nudge a or b and the ribbon thins, folds or collapses to a cycle.",
    rows: [
      { latex: L`a=1.4`, ...slider(0.9, 1.5, 0.01), show: "a=1.4" },
      { latex: L`b=0.3`, ...slider(0.1, 0.4, 0.01), show: "b=0.3" },
      { latex: L`H\left(p\right)=\left(1-a\ p.x^{2}+p.y,b\ p.x\right)`, hidden: true, show: "H(p)=(1-a p.x^2+p.y,b p.x)" },
      { latex: L`\left[\operatorname{iterate}\left(H,\left(0.00075c,0\right),30\right)\ \operatorname{for}\ c=\left[1...1000\right]\right]`, color: "plum", pointSize: 2.5, show: "[iterate(H,(0.00075c,0),30) for c=[1...1000]]" },
    ],
    view: { xMin: -1.8, xMax: 1.8, yMin: -0.6, yMax: 0.6 },
    settings: { lockAspect: false },
  },
  {
    id: "ulam-spiral",
    title: "Ulam spiral of primes",
    group: "Patterns",
    about: "Write the whole numbers in a square spiral and mark the primes. They line up along diagonals far more than chance suggests, an observation Stanislaw Ulam made while doodling in a meeting.",
    rows: [
      { latex: L`Z=\left[1...3600\right]`, hidden: true, show: "Z=[1...3600]" },
      { latex: L`Q\left(n\right)=\left\{n<4:\left\{n>1:1,0\right\},\min\left(\operatorname{mod}\left(n,\left[2...floor\left(\sqrt{n}\right)\right]\right)\right)>0:1,0\right\}`, hidden: true, show: "Q(n)={n<4:{n>1:1,0},min(mod(n,[2...floor(sqrt(n))]))>0:1,0}" },
      { latex: L`K\left(n\right)=\operatorname{ceil}\left(\frac{\left(\sqrt{n}-1\right)}{2}\right)`, hidden: true, show: "K(n)=ceil((sqrt(n)-1)/2)" },
      { latex: L`D\left(n\right)=n-\left(2\cdot K\left(n\right)-1\right)^{2}`, hidden: true, show: "D(n)=n-(2*K(n)-1)^2" },
      { latex: L`S\left(n\right)=\left\{n=1:\left(0,0\right),D\left(n\right)\le2\cdot K\left(n\right):\left(K\left(n\right),D\left(n\right)-K\left(n\right)\right),D\left(n\right)\le4\cdot K\left(n\right):\left(3\cdot K\left(n\right)-D\left(n\right),K\left(n\right)\right),D\left(n\right)\le6\cdot K\left(n\right):\left(-K\left(n\right),5\cdot K\left(n\right)-D\left(n\right)\right),\left(D\left(n\right)-7\cdot K\left(n\right),-K\left(n\right)\right)\right\}`, hidden: true, show: "S(n)={n=1:(0,0),D(n)<=2*K(n):(K(n),D(n)-K(n)),D(n)<=4*K(n):(3*K(n)-D(n),K(n)),D(n)<=6*K(n):(-K(n),5*K(n)-D(n)),(D(n)-7*K(n),-K(n))}" },
      { latex: L`L=Z\left[\left[Q\left(n\right)\ \operatorname{for}\ n=Z\right]=1\right]`, hidden: true, show: "L=Z[[Q(n) for n=Z]=1]" },
      { latex: L`S\left(L\right)`, color: "oxblood", pointSize: 3.5, show: "S(L)" },
      { latex: L`\operatorname{length}\left(L\right)`, show: "length(L)" },
    ],
    view: { xMin: -30, xMax: 30, yMin: -21, yMax: 21 },
  },
  {
    id: "times-tables",
    title: "Times tables on a circle",
    group: "Patterns",
    about: "Put 150 points around a circle and join each point k to point m k. With m = 2 the chords wrap a cardioid, m = 3 a nephroid; drag m (or play it) and the envelope sweeps through shapes with m - 1 cusps.",
    rows: [
      { latex: L`m=2`, ...slider(2, 60, 0.01), playSpeed: 0.5, show: "m=2" },
      { latex: L`N=150`, noSlider: true, show: "N=150" },
      { latex: L`P\left(j\right)=\left(\cos\left(2\pi\ \frac{j}{N}\right),\sin\left(2\pi\ \frac{j}{N}\right)\right)`, hidden: true, show: "P(j)=(cos(2pi j/N),sin(2pi j/N))" },
      { latex: L`\operatorname{circle}\left(\left(0,0\right),1\right)`, color: "ink", lineWidth: 2, opacity: 0.5, show: "circle((0,0),1)" },
      { latex: L`\left[\operatorname{segment}\left(P\left(k\right),P\left(m\ k\right)\right)\ \operatorname{for}\ k=\left[1...N-1\right]\right]`, color: "oxblood", lineWidth: 1, opacity: 0.7, show: "[segment(P(k),P(m k)) for k=[1...N-1]]" },
    ],
    view: { xMin: -1.6, xMax: 1.6, yMin: -1.12, yMax: 1.12 },
  },
  {
    id: "matrix-shapes",
    title: "A matrix acting on a shape",
    group: "Patterns",
    about: "The letter F, and its image under the matrix with entries a, b, c, d (the grey copy is the original). The area is multiplied by det A, and a negative determinant flips the F over. The dashed lines are the eigenvector directions, which the matrix only stretches; they vanish when the eigenvalues are complex (a turn) or b is 0.",
    rows: [
      { latex: L`a=1.5`, ...slider(-3, 3, 0.1), show: "a=1.5" },
      { latex: L`b=0.5`, ...slider(-3, 3, 0.1), show: "b=0.5" },
      { latex: L`c=0.5`, ...slider(-3, 3, 0.1), show: "c=0.5" },
      { latex: L`d=1.5`, ...slider(-3, 3, 0.1), show: "d=1.5" },
      { latex: L`A=\operatorname{matrix}\left(\left[\left[a,b\right],\left[c,d\right]\right]\right)`, hidden: true, show: "A=matrix([[a,b],[c,d]])" },
      { latex: L`T\left(p\right)=\left(a\ p.x+b\ p.y,c\ p.x+d\ p.y\right)`, hidden: true, show: "T(p)=(a p.x+b p.y,c p.x+d p.y)" },
      { latex: L`F=\left[\left(0,0\right),\left(1,0\right),\left(1,1.2\right),\left(2,1.2\right),\left(2,2\right),\left(1,2\right),\left(1,2.5\right),\left(2.5,2.5\right),\left(2.5,3.5\right),\left(0,3.5\right)\right]`, hidden: true, show: "F=[(0,0),(1,0),(1,1.2),(2,1.2),(2,2),(1,2),(1,2.5),(2.5,2.5),(2.5,3.5),(0,3.5)]" },
      { latex: L`\operatorname{polygon}\left(F\right)`, color: "ink", opacity: 0.5, show: "polygon(F)" },
      { latex: L`\operatorname{polygon}\left(T\left(F\right)\right)`, color: "oxblood", show: "polygon(T(F))" },
      { latex: L`y=\left(\operatorname{eigenvalues}\left(A\right)-a\right)\cdot\frac{x}{b}`, color: "prussian", lineStyle: "dashed", lineWidth: 2, show: "y=(eigenvalues(A)-a)*x/b" },
      { latex: L`\det\left(A\right)`, show: "det(A)" },
    ],
    view: { xMin: -8, xMax: 10, yMin: -5, yMax: 11 },
  },

  // ---- 3D ----
  {
    id: "aurora",
    title: "Aurora torus",
    group: "3D",
    mode: "3d",
    about: "A living torus: its tube swells and pinches in five waves that travel around the ring, shaded by a color field and threaded by a space curve, all live as one equation per piece. Press play on p and drag to orbit; try changing the 5 or the 0.35.",
    rows: [
      { latex: "p=0", ...slider(0, 2 * Math.PI) },
      { latex: L`r\left(u\right)=0.85+0.35\sin\left(5u-p\right)`, hidden: true, show: "r(u)=0.85+0.35sin(5u-p)" },
      { latex: L`C=\operatorname{hsv}\left(200+75z+40\sin\left(2\operatorname{arctan}\left(y,x\right)-p\right),0.7,1\right)`, show: "C=hsv(200+75z+40sin(2arctan(y,x)-p),0.7,1)" },
      { latex: L`\left(\left(3+r\left(u\right)\cos\left(v\right)\right)\cos\left(u\right),\left(3+r\left(u\right)\cos\left(v\right)\right)\sin\left(u\right),r\left(u\right)\sin\left(v\right)\right)`, color: "prussian", colorField: "C", show: "((3+r(u)cos(v))cos(u),(3+r(u)cos(v))sin(u),r(u)sin(v))", surfaceDomain: { u: { min: "0", max: L`2\pi` }, v: { min: "0", max: L`2\pi` } } },
      { latex: L`\left(\left(3+1.4\cos\left(8t-p\right)\right)\cos\left(t\right),\left(3+1.4\cos\left(8t-p\right)\right)\sin\left(t\right),1.4\sin\left(8t-p\right)\right)`, color: "ochre", lineWidth: 4, ...domain("0", L`2\pi`), show: "((3+1.4cos(8t-p))cos(t),(3+1.4cos(8t-p))sin(t),1.4sin(8t-p))" },
    ],
    camera: { azimuth: -0.6, elevation: 0.75, zoom: 1.1 },
  },
  {
    id: "ripple",
    title: "Ripple",
    group: "3D",
    mode: "3d",
    about: "A wave spreading out in circles and fading with distance, colored by height with a color field. Play t to send the ripples outward.",
    rows: [
      { latex: "t=0", ...slider(0, 2 * Math.PI) },
      { latex: L`C=\operatorname{hsv}\left(200-90z,0.7,0.95\right)`, show: "C=hsv(200-90z,0.7,0.95)" },
      { latex: L`z=\frac{\cos\left(\sqrt{x^{2}+y^{2}}\cdot2-t\right)}{1+\frac{x^{2}+y^{2}}{10}}`, color: "prussian", colorField: "C", show: "z=cos(sqrt(x^2+y^2)*2-t)/(1+(x^2+y^2)/10)" },
    ],
  },
  {
    id: "saddle",
    title: "Monkey saddle",
    group: "3D",
    mode: "3d",
    about: "z = x³ − 3xy² dips three times, with room for a monkey's tail. Contour lines (from the style menu) show its level curves.",
    rows: [
      { latex: L`z=\frac{x^{3}-3xy^{2}}{50}`, color: "ochre", contours: 14, show: "z=(x^3-3xy^2)/50" },
    ],
  },
  {
    id: "torus",
    title: "Torus",
    group: "3D",
    mode: "3d",
    about: "A parametric surface in u and v. a is the distance to the center of the tube and b is the tube's radius; make b bigger than a and it turns inside out.",
    rows: [
      { latex: "a=3", ...slider(0, 5) },
      { latex: "b=1.2", ...slider(0, 5) },
      { latex: L`\left(\left(a+b\cos\left(v\right)\right)\cos\left(u\right),\left(a+b\cos\left(v\right)\right)\sin\left(u\right),b\sin\left(v\right)\right)`, color: "plum", show: "((a+b cos(v))cos(u),(a+b cos(v))sin(u),b sin(v))", surfaceDomain: { u: { min: "0", max: L`2\pi` }, v: { min: "0", max: L`2\pi` } } },
    ],
  },
  {
    id: "mobius",
    title: "Möbius strip",
    group: "3D",
    mode: "3d",
    about: "A strip with only one side: follow the edge around once and you come back upside down.",
    rows: [
      { latex: L`\left(\left(3+v\cos\left(\frac{u}{2}\right)\right)\cos\left(u\right),\left(3+v\cos\left(\frac{u}{2}\right)\right)\sin\left(u\right),v\sin\left(\frac{u}{2}\right)\right)`, color: "forest", show: "((3+v cos(u/2))cos(u),(3+v cos(u/2))sin(u),v sin(u/2))", surfaceDomain: { u: { min: "0", max: L`2\pi` }, v: { min: "-1.2", max: "1.2" } } },
    ],
    camera: { azimuth: -0.75, elevation: 0.6, zoom: 1.2 },
  },
  {
    id: "trefoil",
    title: "Trefoil knot",
    group: "3D",
    mode: "3d",
    about: "The simplest knot that cannot be untied, as a space curve. Drag to turn it and see the three crossings.",
    rows: [
      { latex: L`\left(\sin\left(t\right)+2\sin\left(2t\right),\cos\left(t\right)-2\cos\left(2t\right),-\sin\left(3t\right)\right)`, color: "oxblood", lineWidth: 5, ...domain("0", L`2\pi`), show: "(sin(t)+2sin(2t),cos(t)-2cos(2t),-sin(3t))" },
    ],
    camera: { azimuth: -0.75, elevation: 0.7, zoom: 1.5 },
  },
  {
    id: "gyroid",
    title: "Gyroid",
    group: "3D",
    mode: "3d",
    about: "A triply periodic minimal surface, written as one implicit equation in x, y and z. It splits space into two interlocking labyrinths.",
    rows: [
      { latex: L`\sin\left(x\right)\cos\left(y\right)+\sin\left(y\right)\cos\left(z\right)+\sin\left(z\right)\cos\left(x\right)=0`, color: "prussian", show: "sin(x)cos(y)+sin(y)cos(z)+sin(z)cos(x)=0" },
    ],
  },
  {
    id: "spherical",
    title: "Bumpy sphere",
    group: "3D",
    mode: "3d",
    about: "In spherical coordinates ρ is the distance from the origin, θ the angle around and φ the angle down from the top. Here ρ wobbles with both.",
    rows: [
      { latex: L`\rho=3+\frac{1}{2}\sin\left(6\theta\right)\sin\left(5\phi\right)`, color: "ochre", show: "rho=3+1/2 sin(6theta)sin(5phi)" },
    ],
  },

  // ==== Examples shown inside the guide's sections ====
  // ---- Getting started ----
  {
    id: "first-graphs",
    title: "Your first graphs",
    section: "start",
    about: "A parabola, a circle of radius 4, and a row that is simply worked out.",
    rows: [
      { latex: L`y=x^{2}`, show: "y=x^2" },
      { latex: L`x^{2}+y^{2}=16`, show: "x^2+y^2=16" },
      { latex: L`2+3\cdot4`, show: "2+3*4" },
    ],
    view: square(9),
  },
  {
    id: "first-line",
    title: "A line through two points",
    section: "start",
    about: "Two points and the line through them. Drag either point and the slope, worked out in the last row, follows.",
    rows: [
      { latex: L`A=\left(-3,-1\right)`, show: "A=(-3,-1)" },
      { latex: L`B=\left(2,3\right)`, show: "B=(2,3)" },
      { latex: L`m=\frac{B.y-A.y}{B.x-A.x}`, show: "m=(B.y-A.y)/(B.x-A.x)" },
      { latex: L`y=m\left(x-A.x\right)+A.y`, show: "y=m(x-A.x)+A.y" },
    ],
    view: square(7),
  },

  // ---- Typing math ----
  {
    id: "typing-roots",
    title: "Roots and fractions",
    section: "typing",
    about: "Type sqrt, cbrt and / and Locus writes them as math. Each of these curves is one short row.",
    rows: [
      { latex: L`y=\sqrt{x}`, show: "y=sqrt(x)" },
      { latex: L`y=\sqrt[3]{x}`, show: "y=cbrt(x)" },
      { latex: L`y=\frac{1}{x}`, show: "y=1/x" },
    ],
    view: square(5),
  },
  {
    id: "typing-greek",
    title: "Greek letters and subscripts",
    section: "typing",
    about: "omega becomes ω and a1 becomes a₁. Both are ordinary names, so here they are sliders for a wave's height and frequency.",
    rows: [
      { latex: L`a_{1}=2`, ...slider(0, 4), show: "a1=2" },
      { latex: L`\omega=3`, ...slider(0, 6), show: "omega=3" },
      { latex: L`y=a_{1}\sin\left(\omega x\right)`, show: "y=a1 sin(omega x)" },
      { latex: L`y\le-a_{1}`, color: "ink", fillOpacity: 0.12, show: "y<=-a1" },
    ],
    view: square(5),
  },

  // ---- Graphing ----
  {
    id: "graphs-regions",
    title: "Regions between curves",
    section: "graphs",
    about: "Two shaded inequalities. Where they overlap the colors mix, marking the points that satisfy both.",
    rows: [
      { latex: L`y\ge x^{2}-4`, show: "y>=x^2-4" },
      { latex: L`y\le4-\frac{x^{2}}{2}`, show: "y<=4-x^2/2" },
      { latex: L`y>2x+6`, color: "forest", show: "y>2x+6" },
    ],
    view: square(7),
  },
  {
    id: "graphs-piecewise",
    title: "Pieces and points",
    section: "graphs",
    about: "A piecewise function, a line restricted to 0 < x < 2, a sideways parabola x = y², and a list of points on it.",
    rows: [
      { latex: L`y=\left\{x<0:-\frac{x}{2},\sqrt{x}\right\}`, show: "y={x<0:-x/2,sqrt(x)}" },
      { latex: L`y=2x\left\{0<x<2\right\}`, show: "y=2x{0<x<2}" },
      { latex: L`x=y^{2}`, color: "ink", lineStyle: "dashed", show: "x=y^2" },
      { latex: L`\left[\left(1,1\right),\left(4,2\right),\left(9,3\right),\left(4,-2\right)\right]`, show: "[(1,1),(4,2),(9,3),(4,-2)]" },
    ],
    view: { xMin: -4, xMax: 10, yMin: -4, yMax: 5 },
  },

  // ---- Variables, functions & sliders ----
  {
    id: "sliders-vertex",
    title: "Moving a parabola",
    section: "sliders",
    about: "Sliders a, h and k stretch and shift the parabola. The vertex (h, k) is a point made of slider names, so you can also drag it.",
    rows: [
      { latex: "a=1", ...slider(-3, 3) },
      { latex: "h=2", ...slider(-6, 6) },
      { latex: "k=-1", ...slider(-5, 5) },
      { latex: L`y=a\left(x-h\right)^{2}+k`, show: "y=a(x-h)^2+k" },
      { latex: L`\left(h,k\right)`, show: "(h,k)" },
    ],
    view: square(7),
  },
  {
    id: "sliders-functions",
    title: "Defining a function",
    section: "sliders",
    about: "Define f once and use it anywhere: plotted, evaluated at 2, differentiated, and shifted by a slider.",
    rows: [
      { latex: L`f\left(x\right)=x^{3}-x`, show: "f(x)=x^3-x" },
      { latex: L`f\left(2\right)`, show: "f(2)" },
      { latex: L`f'\left(2\right)`, show: "f'(2)" },
      { latex: "c=2", ...slider(-3, 3) },
      { latex: L`y=f\left(x-c\right)`, lineStyle: "dashed", show: "y=f(x-c)" },
    ],
    view: square(5),
  },
  {
    id: "sliders-actions",
    title: "A clickable point",
    section: "sliders",
    about: "Click the point: its On click action I adds 1 to n, so it hops along the square-root curve. The R row's Run button sends it back to the start.",
    rows: [
      { latex: "n=3", ...slider(0, 30, 1) },
      { latex: L`I=n\to n+1`, show: "I=n->n+1" },
      { latex: L`R=n\to0`, show: "R=n->0" },
      { latex: L`y=\sqrt{x}`, color: "ink", opacity: 0.5, show: "y=sqrt(x)" },
      { latex: L`\left(n,\sqrt{n}\right)`, color: "oxblood", click: "I", pointSize: 8, show: "(n,sqrt(n))" },
    ],
    view: { xMin: -1, xMax: 12, yMin: -1.5, yMax: 4.5 },
  },

  // ---- Parametric & polar ----
  {
    id: "curves-cycloid",
    title: "Cycloid",
    section: "curves",
    about: "A point on a rolling wheel traces a cycloid. The curve's upper bound is the slider s, so playing s rolls the wheel and draws the curve as it goes.",
    rows: [
      { latex: "s=7", ...slider(0, 4 * Math.PI) },
      { latex: L`\left(t-\sin\left(t\right),1-\cos\left(t\right)\right)`, ...domain("0", "s"), lineWidth: 3, show: "(t-sin(t),1-cos(t))" },
      { latex: L`\left(x-s\right)^{2}+\left(y-1\right)^{2}=1`, color: "ink", lineWidth: 1.5, show: "(x-s)^2+(y-1)^2=1" },
      { latex: L`P=\left(s-\sin\left(s\right),1-\cos\left(s\right)\right)`, color: "oxblood", show: "P=(s-sin(s),1-cos(s))" },
      { latex: L`\operatorname{segment}\left(\left(s,1\right),P\right)`, color: "oxblood", lineWidth: 1.5, show: "segment((s,1),P)" },
    ],
    view: { xMin: -1, xMax: 14, yMin: -2.5, yMax: 4.5 },
  },
  {
    id: "curves-cardioid",
    title: "Cardioid and its area",
    section: "curves",
    about: "polar(R(θ)) draws the cardioid and names it R, so the polar area formula can use it. The area is 3π/2.",
    rows: [
      { latex: L`\operatorname{polar}\left(R\left(\theta\right)\right)=1+\cos\left(\theta\right)`, lineWidth: 3, show: "polar(R(theta))=1+cos(theta)" },
      { latex: L`\frac{1}{2}\int_{0}^{2\pi}R\left(\theta\right)^{2}d\theta`, show: "polararea, with bounds 0 and 2pi and r = R(theta)" },
      { latex: L`R'\left(\frac{\pi}{2}\right)`, show: "R'(pi/2)" },
    ],
    view: square(2.4, 0.6),
    settings: { polarGrid: true },
  },

  // ---- Calculus ----
  {
    id: "calculus-derivatives",
    title: "Derivatives",
    section: "calculus",
    about: "f, its derivative and its second derivative. f′ crosses zero where f turns, and f″ crosses zero where f changes from bending one way to the other.",
    rows: [
      { latex: L`f\left(x\right)=x^{3}-3x`, lineWidth: 3, show: "f(x)=x^3-3x" },
      { latex: L`y=f'\left(x\right)`, lineStyle: "dashed", show: "y=f'(x)" },
      { latex: L`y=f''\left(x\right)`, lineStyle: "dotted", show: "y=f''(x)" },
    ],
    view: square(5),
  },
  {
    id: "calculus-slope-field",
    title: "A slope field and its solutions",
    section: "calculus",
    about: "The slope field of y′ = x − y, with the solution y = x − 1 + Ce⁻ˣ. Drag C and the curve always follows the arrows.",
    rows: [
      { latex: L`\operatorname{slopefield}\left(x-y\right)`, color: "ink", opacity: 0.6, show: "slopefield(x-y)" },
      { latex: "C=2", ...slider(-5, 5) },
      { latex: L`y=x-1+Ce^{-x}`, color: "oxblood", lineWidth: 3, show: "y=x-1+Ce^(-x)" },
    ],
    view: square(5),
  },
  {
    id: "calculus-integral",
    title: "Area under a curve",
    section: "calculus",
    about: "The shaded region is the integral from a to b, worked out in the last row. Drag a and b, or swap them to see the sign flip.",
    rows: [
      { latex: L`f\left(x\right)=\frac{x^{2}}{4}+\sin\left(x\right)`, show: "f(x)=x^2/4+sin(x)" },
      { latex: "a=-1", ...slider(-5, 5) },
      { latex: "b=3", ...slider(-5, 5) },
      { latex: L`\min\left(0,f\left(x\right)\right)\le y\le\max\left(0,f\left(x\right)\right)\left\{a\le x\le b\right\}`, color: "prussian", hideLines: true, show: "min(0,f(x))<=y<=max(0,f(x)){a<=x<=b}" },
      { latex: L`\int_{a}^{b}f\left(x\right)dx`, show: "int_a^b f(x) dx" },
    ],
    view: square(5, 1, 1),
  },

  // ---- Lists & statistics ----
  {
    id: "stats-histogram",
    title: "Histogram and mean",
    section: "stats",
    about: "Thirty exam scores as a list, drawn as a histogram with bins of width 5, with the mean as a dashed line and the standard deviation worked out.",
    rows: [
      { latex: L`L=\left[52,58,61,63,64,66,67,68,70,71,71,72,73,74,75,75,76,77,78,79,80,81,82,83,85,86,88,90,93,97\right]`, show: "L=[52,58,61,63,64,66,...,93,97]" },
      { latex: L`\operatorname{histogram}\left(L,5\right)`, show: "histogram(L,5)" },
      { latex: L`x=\operatorname{mean}\left(L\right)`, color: "oxblood", lineStyle: "dashed", show: "x=mean(L)" },
      { latex: L`\operatorname{stdev}\left(L\right)`, show: "stdev(L)" },
    ],
    view: { xMin: 40, xMax: 105, yMin: -2, yMax: 10 },
    settings: { lockAspect: false },
  },
  {
    id: "stats-boxplot",
    title: "Box plot and quartiles",
    section: "stats",
    about: "The same scores as a box plot: the box runs from the first to the third quartile, with the median inside, and the whiskers reach the extremes. The dotted line is the 90th percentile.",
    rows: [
      { latex: L`L=\left[52,58,61,63,64,66,67,68,70,71,71,72,73,74,75,75,76,77,78,79,80,81,82,83,85,86,88,90,93,97\right]`, show: "L=[52,58,61,63,64,66,...,93,97]" },
      { latex: L`\operatorname{boxplot}\left(L\right)`, show: "boxplot(L)" },
      { latex: L`x=\operatorname{median}\left(L\right)`, color: "oxblood", lineStyle: "dashed", show: "x=median(L)" },
      { latex: L`x=\operatorname{quantile}\left(L,0.9\right)`, color: "forest", lineStyle: "dotted", show: "x=quantile(L,0.9)" },
    ],
    view: { xMin: 40, xMax: 105, yMin: -3, yMax: 4 },
    settings: { lockAspect: false },
  },
  {
    id: "stats-t-distribution",
    title: "Normal versus t",
    section: "stats",
    about: "The t distribution has heavier tails than the normal. As its degrees of freedom n grow, it closes in on the normal curve.",
    rows: [
      { latex: L`\operatorname{normaldist}\left(0,1\right)`, color: "ink", lineWidth: 3, opacity: 0.5, show: "normaldist(0,1)" },
      { latex: "n=2", ...slider(1, 30, 1) },
      { latex: L`\operatorname{tdist}\left(n\right)`, color: "oxblood", show: "tdist(n)" },
      { latex: L`\operatorname{tdist}\left(n\right).\operatorname{cdf}\left(-2\right)`, show: "tdist(n).cdf(-2)" },
    ],
    view: { xMin: -5, xMax: 5, yMin: -0.06, yMax: 0.48 },
    settings: { lockAspect: false },
  },

  // ---- Tables & regression ----
  {
    id: "tables-line-fit",
    title: "Line of best fit",
    section: "tables",
    about: "Height against arm span for twelve people, with a line fitted by ~. The fit reports r; turn on Drag points to move a point and watch it change.",
    rows: [
      { table: [
        { latex: "x_{1}", values: [152, 158, 160, 163, 165, 168, 170, 172, 175, 178, 182, 188] },
        { latex: "y_{1}", values: [150, 160, 157, 165, 163, 170, 168, 175, 174, 180, 181, 190] },
      ] },
      { latex: L`y_{1}\sim mx_{1}+b`, color: "oxblood", show: "y1~mx1+b" },
    ],
    view: { xMin: 145, xMax: 195, yMin: 143, yMax: 197 },
  },
  {
    id: "tables-daylight",
    title: "Daylight through the year",
    section: "tables",
    about: "Hours of daylight in each month, fitted with a sine wave of period 12. The fitted d is the average day length and a how far it swings.",
    rows: [
      { table: [
        { latex: "x_{1}", values: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12] },
        { latex: "y_{1}", values: [9.3, 10.5, 11.9, 13.4, 14.6, 15.2, 14.9, 13.8, 12.4, 10.9, 9.6, 9] },
      ] },
      { latex: L`y_{1}\sim a\sin\left(\frac{\pi}{6}\left(x_{1}-c\right)\right)+d`, color: "oxblood", show: "y1~a sin(pi/6 (x1-c))+d" },
    ],
    view: { xMin: -0.5, xMax: 13.5, yMin: -1, yMax: 17 },
    settings: { lockAspect: false },
  },

  // ---- Matrices & vectors ----
  {
    id: "matrices-determinant",
    title: "Determinant as area",
    section: "matrices",
    about: "The columns of M are the vectors ⟨a, b⟩ and ⟨c, d⟩. det(M) is the signed area of the parallelogram they span; drag the tips to change it.",
    rows: [
      { latex: "a=3", ...slider(-5, 5) },
      { latex: "b=1", ...slider(-5, 5) },
      { latex: "c=1", ...slider(-5, 5) },
      { latex: "d=2", ...slider(-5, 5) },
      { latex: "M=", matrix: { rows: 2, cols: 2, cells: [["a", "c"], ["b", "d"]] }, show: "M=matrix" },
      { latex: L`\det\left(M\right)`, show: "det(M)" },
      { latex: L`\operatorname{polygon}\left(\left(0,0\right),\left(a,b\right),\left(a+c,b+d\right),\left(c,d\right)\right)`, color: "ochre", show: "polygon((0,0),(a,b),(a+c,b+d),(c,d))" },
      { latex: "<a,b>", color: "oxblood", lineWidth: 3 },
      { latex: "<c,d>", color: "prussian", lineWidth: 3 },
      { latex: L`\left(a,b\right)`, color: "oxblood", show: "(a,b)" },
      { latex: L`\left(c,d\right)`, color: "prussian", show: "(c,d)" },
    ],
    view: square(5, 1.5, 1.5),
  },
  {
    id: "vectors-field",
    title: "A swirling vector field",
    section: "matrices",
    about: "⟨−y, x⟩ written with x and y is a field of arrows, each at right angles to the line from the origin, so the flow runs round the circles.",
    rows: [
      { latex: L`<-y,x>`, color: "ink", show: "<-y,x>" },
      { latex: L`x^{2}+y^{2}=\left[4,16,36\right]`, color: "prussian", lineStyle: "dashed", show: "x^2+y^2=[4,16,36]" },
    ],
    view: square(8),
  },

  // ---- Geometry ----
  {
    id: "geometry-centroid",
    title: "A triangle's centroid",
    section: "geometry",
    about: "Drag the corners. The three medians, from each corner to the middle of the opposite side, always meet at one point, the centroid G.",
    rows: [
      { latex: L`A=\left(-4,-2\right)`, color: "ink", show: "A=(-4,-2)" },
      { latex: L`B=\left(4,-3\right)`, color: "ink", show: "B=(4,-3)" },
      { latex: L`C=\left(1,4\right)`, color: "ink", show: "C=(1,4)" },
      { latex: L`\operatorname{polygon}\left(A,B,C\right)`, color: "prussian", show: "polygon(A,B,C)" },
      { latex: L`\operatorname{segment}\left(A,\operatorname{midpoint}\left(B,C\right)\right)`, color: "ochre", lineStyle: "dashed", show: "segment(A,midpoint(B,C))" },
      { latex: L`\operatorname{segment}\left(B,\operatorname{midpoint}\left(A,C\right)\right)`, color: "ochre", lineStyle: "dashed", show: "segment(B,midpoint(A,C))" },
      { latex: L`\operatorname{segment}\left(C,\operatorname{midpoint}\left(A,B\right)\right)`, color: "ochre", lineStyle: "dashed", show: "segment(C,midpoint(A,B))" },
      { latex: L`G=\frac{A+B+C}{3}`, color: "oxblood", show: "G=(A+B+C)/3" },
      { latex: L`\operatorname{area}\left(\operatorname{polygon}\left(A,B,C\right)\right)`, show: "area(polygon(A,B,C))" },
    ],
    view: square(6, 0, 0.5),
  },
  {
    id: "geometry-tangent",
    title: "Tangent to a circle",
    section: "geometry",
    about: "Drag P. The circle about O passes through P, and the tangent at P is the line perpendicular to the radius OP.",
    rows: [
      { latex: L`O=\left(0,0\right)`, color: "ink", show: "O=(0,0)" },
      { latex: L`P=\left(3,2\right)`, color: "oxblood", show: "P=(3,2)" },
      { latex: L`\operatorname{circle}\left(O,\operatorname{distance}\left(O,P\right)\right)`, color: "prussian", show: "circle(O,distance(O,P))" },
      { latex: L`\operatorname{segment}\left(O,P\right)`, color: "ink", show: "segment(O,P)" },
      { latex: L`\operatorname{perpendicular}\left(\operatorname{line}\left(O,P\right),P\right)`, color: "oxblood", show: "perpendicular(line(O,P),P)" },
    ],
    view: square(6),
  },

  // ---- 3D ----
  {
    id: "threed-contours",
    title: "Contours and cross-sections",
    section: "threed",
    about: "z = sin x cos y with 12 contour lines (level curves) and 8 vertical cross-sections from its style menu.",
    mode: "3d",
    rows: [
      { latex: L`z=2\sin\left(x\right)\cos\left(y\right)`, color: "prussian", contours: 12, verticalContours: 8, show: "z=2sin(x)cos(y)" },
    ],
  },
  {
    id: "threed-sphere-plane",
    title: "Sphere meets plane",
    section: "threed",
    about: "An implicit sphere and a tilted plane. Drag the graph to turn it and see the circle where they cross.",
    mode: "3d",
    rows: [
      { latex: L`x^{2}+y^{2}+z^{2}=9`, color: "ochre", show: "x^2+y^2+z^2=9" },
      { latex: L`z=\frac{x}{2}+1`, color: "prussian", opacity: 0.7, show: "z=x/2+1" },
    ],
  },

  // ---- Complex plane ----
  {
    id: "complex-saddle",
    title: "A saddle over the complex plane",
    section: "complex",
    about: "The input 2+i has height 3. Drag the 3D view to see the point above its position on the complex plane.",
    mode: "3d",
    camera: { azimuth: -0.45, elevation: 0.72, zoom: 1.4 },
    rows: [
      { latex: L`f\left(a+bi\right)=a^{2}-b^{2}`, color: "prussian", show: "f(a+bi)=a^2-b^2" },
      { latex: L`\left(2,1,f\left(2+i\right)\right)`, color: "ochre", show: "(2,1,f(2+i))" },
      { latex: L`\operatorname{segment}\left(\left(2,1,0\right),\left(2,1,f\left(2+i\right)\right)\right)`, color: "ochre", show: "segment((2,1,0),(2,1,f(2+i)))" },
    ],
  },
  {
    id: "complex-magnitude",
    title: "Magnitude of a complex output",
    section: "complex",
    about: "The height is the distance from each input to 1 on the complex plane. Turn on either hidden row to compare it with the real or imaginary part.",
    mode: "3d",
    rows: [
      { latex: L`f\left(a+bi\right)=a+bi-1`, show: "f(a+bi)=a+bi-1" },
      { latex: L`z=\operatorname{abs}\left(f\left(x+yi\right)\right)`, color: "prussian", show: "z=abs(f(x+yi))" },
      { latex: L`z=\operatorname{real}\left(f\left(x+yi\right)\right)`, color: "ochre", hidden: true, show: "z=real(f(x+yi))" },
      { latex: L`z=\operatorname{imag}\left(f\left(x+yi\right)\right)`, color: "oxblood", hidden: true, show: "z=imag(f(x+yi))" },
    ],
  },

  // ---- Styling & organizing ----
  {
    id: "organize-labels",
    title: "Labels and line styles",
    section: "organize",
    about: "Points labelled with their coordinates by the template ({x}, {y:.2f}), a thick dashed curve and a dotted one.",
    rows: [
      { latex: L`X=\left[-3...3\right]`, show: "X=[-3...3]" },
      { latex: L`\left(X,\frac{X^{2}}{4}\right)`, color: "oxblood", label: "({x}, {y:.2f})", show: "(X,X^2/4)" },
      { latex: L`y=\frac{x^{2}}{4}`, color: "oxblood", lineStyle: "dashed", lineWidth: 4, opacity: 0.6, show: "y=x^2/4" },
      { latex: L`y=\frac{x^{2}}{4}-2`, color: "prussian", lineStyle: "dotted", lineWidth: 3, show: "y=x^2/4-2" },
    ],
    view: square(5, 0, 1),
  },
  {
    id: "organize-folders",
    title: "Notes, folders and color",
    section: "organize",
    about: "A note explains the graph, and a folder holds the spiral and its color. Its Color field C shades it by distance from the origin.",
    rows: [
      { note: "A spiral colored by its distance from the origin." },
      { folderTitle: "Spiral", rows: [
        { latex: L`C=\operatorname{hsv}\left(45\sqrt{x^{2}+y^{2}},0.8,0.9\right)`, show: "C=hsv(45sqrt(x^2+y^2),0.8,0.9)" },
        { latex: L`\left(t\cos\left(t\right),t\sin\left(t\right)\right)`, color: "plum", lineWidth: 5, colorField: "C", ...domain("0", L`6\pi`), show: "(t cos(t),t sin(t))" },
      ] },
    ],
    view: square(22),
  },

  // ---- Exploring the graph ----
  {
    id: "navigate-key-points",
    title: "Intercepts and intersections",
    section: "navigate",
    about: "Click either curve to show its intercepts, turning points and where it meets the other, then hover a grey dot to read it.",
    rows: [
      { latex: L`y=x^{3}-3x`, show: "y=x^3-3x" },
      { latex: L`y=\frac{x}{2}+1`, show: "y=x/2+1" },
    ],
    view: square(4.5),
  },

  // ---- Settings ----
  {
    id: "settings-degrees",
    title: "Degrees and axis labels",
    section: "settings",
    about: "Angles in degrees, x ticks every 90 and labelled axes, all from the settings. Square axes are off so a whole turn fits.",
    rows: [
      { latex: L`y=\sin\left(x\right)`, show: "y=sin(x)" },
      { latex: L`y=\cos\left(x\right)`, lineStyle: "dashed", show: "y=cos(x)" },
    ],
    view: { xMin: -400, xMax: 400, yMin: -1.8, yMax: 1.8 },
    settings: { angleMode: "degrees", lockAspect: false, xTickStep: "90", xLabel: "angle (degrees)", yLabel: "value" },
  },
  {
    id: "settings-polar-grid",
    title: "A polar grid",
    section: "settings",
    about: "With the polar grid on, circles and rays replace the squares, which suits a spiral r = θ/2.",
    rows: [
      { latex: L`r=\frac{\theta}{2}\operatorname{for}0\le\theta\le6\pi`, lineWidth: 3, show: "r=theta/2 for 0<=theta<=6pi" },
    ],
    view: square(13),
    settings: { polarGrid: true },
  },

  // ---- When something looks wrong ----
  {
    id: "trouble-bounds",
    title: "A half-finished circle",
    section: "trouble",
    about: "A parametric curve starts with 0 ≤ t ≤ 1, so this circle is only a short arc. Change the upper bound in the row to 2π to close it.",
    rows: [
      { latex: L`\left(4\cos\left(t\right),4\sin\left(t\right)\right)`, lineWidth: 3, show: "(4cos(t),4sin(t))" },
    ],
    view: square(7),
  },

  // ---- Intro stats tutorial ----
  {
    id: "introstats-fit",
    title: "Study hours and scores",
    section: "introstats",
    about: "Ten students' study hours against their scores, with the least-squares line fitted by y1 ~ m x1 + b. The row m*6+b reads the prediction for six hours off the fitted line, and corr(x1,y1) is the correlation.",
    rows: [
      { table: [
        { latex: "x_{1}", values: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10] },
        { latex: "y_{1}", values: [52, 55, 61, 60, 68, 71, 70, 78, 82, 85] },
      ] },
      { latex: L`y_{1}\sim mx_{1}+b`, color: "oxblood", show: "y1~m x1+b" },
      { latex: L`m\cdot6+b`, show: "m*6+b" },
      { latex: L`\operatorname{corr}\left(x_{1},y_{1}\right)`, show: "corr(x1,y1)" },
      { latex: "x=6", color: "ink", lineStyle: "dashed", lineWidth: 1.5, opacity: 0.6 },
    ],
    view: { xMin: -0.5, xMax: 11.5, yMin: 40, yMax: 95 },
    settings: { lockAspect: false },
  },
];

const INK_CYCLE: Ink[] = ["oxblood", "prussian", "forest", "ochre", "plum", "ink"];

/** The rows of an example as a fresh document. */
function buildRows(example: Example): Row[] {
  let inks = 0;
  const build = (item: ExampleRow, folder?: string): Row[] => {
    const at = folder ? { folder } : {};
    if ("note" in item) return [{ id: newId(), kind: "note", text: item.note, ...at }];
    if ("rows" in item) {
      const id = newId();
      return [{ id, kind: "folder", title: item.folderTitle, collapsed: false, hidden: false, ...at }, ...item.rows.flatMap((r) => build(r, id))];
    }
    if ("table" in item) return [{
      id: newId(), kind: "table", ...at,
      columns: item.table.map((c) => ({ id: newId("c"), latex: c.latex, values: c.values.map(String), color: INK_CYCLE[inks++ % INK_CYCLE.length], hidden: false })),
    }];
    const { show: _show, color, ...rest } = item;
    return [expression(item.latex, color ?? INK_CYCLE[inks++ % INK_CYCLE.length], { ...rest, ...at })];
  };
  return example.rows.flatMap((item) => build(item));
}

export function exampleById(id: string) {
  return EXAMPLES.find((e) => e.id === id) ?? null;
}

/** A document for the calculator's `load`, so opening an example is one undo step. */
export function exampleDocument(example: Example) {
  return {
    title: example.title,
    rows: buildRows(example),
    settings: { ...DEFAULT_SETTINGS, ...example.settings },
    view: example.view,
    mode: example.mode ?? "2d",
    camera: example.camera ?? DEFAULT_CAMERA,
  };
}
