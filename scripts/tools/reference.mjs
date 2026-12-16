// The function reference (site/src/content/docs/reference.mdx), generated from the engine's list of
// built-in functions (BUILTIN_NAMES in crates/core/src/expression/catalog.rs) and the notes below.
//
//   node scripts/tools/reference.mjs          write the page
//   node scripts/tools/reference.mjs --check  fail if the page is out of date
//
// A function added to the engine appears on the page, undescribed, the next time the page is
// generated; tests/wasm/reference.test.ts fails until it is generated and each entry below names a
// real function. An `example` with an `expect` is run through the engine by that test.
import { readFileSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const root = new URL('../../', import.meta.url);
export const catalogFile = new URL('crates/core/src/expression/catalog.rs', root);
export const pageFile = new URL('site/src/content/docs/reference.mdx', root);

// name | form | what it does | example | its value (a number, or JSON for lists), if the example has one
const N = [
  ['abs', 'abs(x)', 'Absolute value.', 'abs(-3)', '3'],
  ['acos', 'acos(x)', 'Inverse cosine, in the angle mode.', 'acos(1)', '0'],
  ['acosh', 'acosh(x)', 'Inverse hyperbolic cosine.', 'acosh(1)', '0'],
  ['acot', 'acot(x)', 'Inverse cotangent.'],
  ['acoth', 'acoth(x)', 'Inverse hyperbolic cotangent.'],
  ['acsc', 'acsc(x)', 'Inverse cosecant.'],
  ['acsch', 'acsch(x)', 'Inverse hyperbolic cosecant.'],
  ['adj', 'adj(M)', 'Same as adjugate.'],
  ['adjugate', 'adjugate(M)', 'The adjugate (transposed cofactor matrix) of a square matrix.'],
  ['angle', 'angle(A,B,C)', 'The angle at B between the rays to A and C, as a measured angle.', 'angle((1,0),(0,0),(0,1))'],
  ['anglebisector', 'anglebisector(angle)', 'The ray that splits a measured angle in two.', 'anglebisector(angle((1,0),(0,0),(0,1)))'],
  ['angles', 'angles(polygon)', 'The interior angle at every vertex of a polygon, as a list.', 'angles(polygon((0,0),(4,0),(0,3)))'],
  ['arc', 'arc(A,B,C)', 'The circular arc through three points.', 'arc((1,0),(0,0),(0,1))'],
  ['antiderivative', 'antiderivative(f,x)', 'Draws five members of the family of antiderivatives of f, with the slope field; a symbolic primitive when there is one, numeric integration otherwise.'],
  ['arccos', 'arccos(x)', 'Same as acos.'],
  ['arccosh', 'arccosh(x)', 'Same as acosh.'],
  ['arccot', 'arccot(x)', 'Same as acot.'],
  ['arccoth', 'arccoth(x)', 'Same as acoth.'],
  ['arccsc', 'arccsc(x)', 'Same as acsc.'],
  ['arccsch', 'arccsch(x)', 'Same as acsch.'],
  ['arclength', 'arclength(path,t,a,b)', 'The length of a parametric path (a point in terms of t) for t from a to b.', 'arclength((cos(t),sin(t)),t,0,2)', '2'],
  ['arcsec', 'arcsec(x)', 'Same as asec.'],
  ['arcsech', 'arcsech(x)', 'Same as asech.'],
  ['arcsin', 'arcsin(x)', 'Same as asin.'],
  ['arcsinh', 'arcsinh(x)', 'Same as asinh.'],
  ['arctan', 'arctan(x)', 'Same as atan.'],
  ['arctanh', 'arctanh(x)', 'Same as atanh.'],
  ['area', 'area(shape)', 'The area of a polygon, triangle or circle.', 'area(triangle((0,0),(4,0),(0,3)))', '6'],
  ['arg', 'arg(z)', 'The argument (angle) of a complex number; 0 for a positive real number.', 'arg(1)', '0'],
  ['arcosh', 'arcosh(x)', 'Same as acosh.'],
  ['arcoth', 'arcoth(x)', 'Same as acoth.'],
  ['arcsch', 'arcsch(x)', 'Same as acsch.'],
  ['arsech', 'arsech(x)', 'Same as asech.'],
  ['arsinh', 'arsinh(x)', 'Same as asinh.'],
  ['artanh', 'artanh(x)', 'Same as atanh.'],
  ['asec', 'asec(x)', 'Inverse secant.'],
  ['asech', 'asech(x)', 'Inverse hyperbolic secant.'],
  ['asin', 'asin(x)', 'Inverse sine, in the angle mode.', 'asin(1)*2', '3.14159265'],
  ['asinh', 'asinh(x)', 'Inverse hyperbolic sine.', 'asinh(0)', '0'],
  ['atan', 'atan(x)', 'Inverse tangent, in the angle mode.', 'atan(1)*4', '3.14159265'],
  ['atan2', 'atan2(y,x)', 'The angle of the point (x, y), from -π to π.', 'atan2(1,1)*4', '3.14159265'],
  ['atanh', 'atanh(x)', 'Inverse hyperbolic tangent.', 'atanh(0)', '0'],
  ['binomialdist', 'binomialdist(n,p)', 'The binomial distribution: n trials, success chance p. Has .pdf, .cdf, .inversecdf, .mean, .stdev and .random.', 'binomialdist(10,0.5).pdf(5)', '0.24609375'],
  ['boxplot', 'boxplot(L)', 'Draws a box plot of the list L.'],
  ['barplot', 'barplot(L,width)', 'Draws bars of relative frequency for the list L; the optional width sets the bin width (default 1).'],
  ['qqplot', 'qqplot(L)', 'The points of a normal QQ plot of the list L: a straight line means the data look normal.'],
  ['residplot', 'residplot(X,Y,degree)', 'The points (x, residual) of the least-squares fit of Y on X; the optional degree fits a polynomial.'],
  ['confband', 'confband(X,Y,level)', 'The closed outline of the confidence band of the least-squares line (default level 95%); draw it with polygon.'],
  ['predband', 'predband(X,Y,level)', 'The closed outline of the prediction band of the least-squares line (default level 95%); draw it with polygon.'],
  ['cbrt', 'cbrt(x)', 'Cube root, real for negative x.', 'cbrt(-8)', '-2'],
  ['ceil', 'ceil(x)', 'The smallest integer not below x.', 'ceil(2.1)', '3'],
  ['center', 'center(shape)', 'The center of a circle, arc or sphere.', 'center(circle((1,2),3))', '[1,2]'],
  ['chisqdist', 'chisqdist(k)', 'The chi-square distribution with k degrees of freedom.', 'chisqdist(4).mean', '4'],
  ['chisqgof', 'chisqgof(observed,expected)', 'Chi-square goodness-of-fit test of observed counts against expected counts (equal expected counts if the second list is left out). Read .p, .score, .dof.', 'chisqgof([30,20,25,25],[25,25,25,25]).p', '0.5724067'],
  ['chisqtest', 'chisqtest(col1,col2,...)', 'Chi-square test of independence for a table of counts, given one list per column.', 'chisqtest([10,30],[20,25]).p', '0.0611509'],
  ['circle', 'circle(center,r)', 'A circle with the given center point and radius.', 'circle((0,0),2)'],
  ['conj', 'conj(z)', 'Complex conjugate (in complex mode).'],
  ['corr', 'corr(X,Y)', 'Pearson correlation of two lists of the same length.', 'corr([1,2,3,4],[2,4,5,9])', '0.9647638'],
  ['cos', 'cos(x)', 'Cosine, in the angle mode.', 'cos(0)', '1'],
  ['cosh', 'cosh(x)', 'Hyperbolic cosine.', 'cosh(0)', '1'],
  ['cot', 'cot(x)', 'Cotangent.'],
  ['coth', 'coth(x)', 'Hyperbolic cotangent.'],
  ['coterminal', 'coterminal(angle)', 'The angle turned into the range of one turn, in the angle mode.'],
  ['count', 'count(L)', 'How many items are in the list.', 'count([5,6,7])', '3'],
  ['cov', 'cov(X,Y)', 'Sample covariance of two lists.', 'cov([1,2,3],[2,4,7])', '2.5'],
  ['covp', 'covp(X,Y)', 'Population covariance of two lists.', 'covp([1,2,3],[2,4,7])', '1.6666667'],
  ['cross', 'cross(u,v)', 'Cross product of two 3D vectors.', 'cross((1,0,0),(0,1,0))', '[0,0,1]'],
  ['csc', 'csc(x)', 'Cosecant.'],
  ['csch', 'csch(x)', 'Hyperbolic cosecant.'],
  ['cumsum', 'cumsum(L)', 'Running totals of a list.', 'cumsum([1,2,3,4])', '[1,3,6,10]'],
  ['derivative', 'derivative(f(x),x)', 'The derivative of an expression with respect to a variable, worked out symbolically; also written f\'(x).'],
  ['derivative_at', 'derivative_at(f,a,n)', 'The n-th derivative of the function f at the point a.'],
  ['det', 'det(M)', 'Determinant of a square matrix.', 'det(matrix([[1,2],[3,4]]))', '-2'],
  ['diag', 'diag(L)', 'A square matrix with the list on its diagonal.', 'diag([1,2])', '[[1,0],[0,2]]'],
  ['diff', 'diff(L)', 'Differences between neighbouring items of a list; with an expression and a variable, the same as derivative.', 'diff([1,4,9,16])', '[3,5,7]'],
  ['directedangle', 'directedangle(A,B,C)', 'Like angle, but signed: positive counterclockwise.', 'directedangle((1,0),(0,0),(0,1))'],
  ['directedangles', 'directedangles(polygon)', 'The signed interior angles of a polygon.'],
  ['discretedist', 'discretedist(values,weights)', 'A distribution over a list of values, with optional weights (equal if left out).', 'discretedist([1,2,3],[0.2,0.3,0.5]).mean', '2.3'],
  ['distance', 'distance(A,B)', 'The distance between two points.', 'distance((0,0),(3,4))', '5'],
  ['dilate', 'dilate(shape,center,k)', 'The shape scaled by k about a center point.', 'dilate((1,2),(0,0),2)', '[2,4]'],
  ['dot', 'dot(u,v)', 'Dot product of two vectors.', 'dot((1,2),(3,4))', '11'],
  ['dotplot', 'dotplot(L)', 'Draws a dot plot of the list L.'],
  ['eigenvalues', 'eigenvalues(M)', 'The eigenvalues of a square matrix.', 'eigenvalues(matrix([[2,1],[1,2]]))', '[1,3]'],
  ['eigenvectors', 'eigenvectors(M)', 'A matrix whose columns are unit eigenvectors, in the order of eigenvalues, for a matrix with real eigenvalues.', 'eigenvectors(matrix([[2,1],[1,2]]))', '[[0.7071068,0.7071068],[-0.7071068,0.7071068]]'],
  ['eigenvectors_general', 'eigenvectors_general(M)', 'Eigenvalues and eigenvectors of a matrix that may not be symmetric, as a list of pairs.'],
  ['erf', 'erf(x)', 'The error function.', 'erf(1)', '0.8427008'],
  ['erfc', 'erfc(x)', 'The complementary error function, 1 - erf(x).', 'erfc(1)', '0.1572992'],
  ['exp', 'exp(x)', 'e to the power x.', 'exp(0)', '1'],
  ['factorial', 'factorial(n)', 'n factorial, also written n!.', 'factorial(5)', '120'],
  ['first', 'first(L)', 'The first item of a list.', 'first([5,6,7])', '5'],
  ['flatten', 'flatten(M)', 'A list of lists as one list, at any depth.', 'flatten([[1,2],[3]])', '[1,2,3]'],
  ['floor', 'floor(x)', 'The largest integer not above x.', 'floor(-2.5)', '-3'],
  ['gamma', 'gamma(x)', 'The gamma function; gamma(n) is (n-1)!.', 'gamma(5)', '24'],
  ['gcd', 'gcd(a,b)', 'Greatest common divisor.', 'gcd(12,18)', '6'],
  ['geodist', 'geodist(p)', 'The geometric distribution: trials up to the first success, chance p each.', 'geodist(0.3).mean', '3.3333333'],
  ['glider', 'glider(shape,t)', 'The point at parameter t along a line, circle or arc.', 'glider(circle((0,0),1),0)', '[1,0]'],
  ['histogram', 'histogram(L,width)', 'Draws a histogram of the list L with bins of the given width.'],
  ['gradient', 'gradient(f)', 'Draws the gradient vector field of a scalar function of x and y.'],
  ['hsv', 'hsv(h,s,v)', 'A color from hue (0 to 360), saturation and value (0 to 1).', 'hsv(120,1,1)'],
  ['identity', 'identity(n)', 'The n by n identity matrix.', 'identity(2)', '[[1,0],[0,1]]'],
  ['if', 'if(condition,a,b)', 'a when the condition holds, otherwise b.', 'if(1<2,10,20)', '10'],
  ['imag', 'imag(z)', 'Imaginary part of a complex number (in complex mode).'],
  ['integral', 'integral(f,t,a,b)', 'The definite integral of f in t from a to b, also written ∫.', 'integral(t^2,t,0,2)', '2.6666667'],
  ['integrate', 'integrate(f,t,a,b)', 'Same as integral.', 'integrate(t^2,t,0,2)', '2.6666667'],
  ['intersection', 'intersection(a,b)', 'The point where two lines or curves meet.', 'intersection(line((0,0),(1,1)),line((0,1),(1,0)))', '[0.5,0.5]'],
  ['intersections', 'intersections(a,b)', 'Every point where two shapes meet, as a list.', 'intersections(line((0,0),(1,1)),line((0,1),(1,0)))', '[[0.5,0.5]]'],
  ['indefinite_integral', 'indefinite_integral(f,x)', 'Same as antiderivative.'],
  ['inv', 'inv(M)', 'Same as inverse.'],
  ['inverse', 'inverse(M)', 'The inverse of a square matrix.', 'inverse(matrix([[2,0],[0,4]]))', '[[0.5,0],[0,0.25]]'],
  ['inversecdf', 'inversecdf(dist,p)', 'The value whose cumulative probability is p; same as dist.inversecdf(p).', 'inversecdf(normaldist(0,1),0.975)', '1.959964'],
  ['iterate', 'iterate(F,x0,n)', 'The one-argument function F applied to x0, n times; works on points too.'],
  ['join', 'join(A,B,...)', 'The lists end to end.', 'join([1,2],[3])', '[1,2,3]'],
  ['last', 'last(L)', 'The last item of a list.', 'last([5,6,7])', '7'],
  ['lcm', 'lcm(a,b)', 'Least common multiple.', 'lcm(4,6)', '12'],
  ['length', 'length(L)', 'The number of items in a list.', 'length([4,5])', '2'],
  ['limit', 'limit(f,x,a)', 'The limit of f as x approaches a; a fourth number (1 or -1) comes from one side only.', 'limit(sin(x)/x,x,0)', '1'],
  ['line', 'line(A,B)', 'The infinite line through two points.', 'line((0,0),(1,1))'],
  ['ln', 'ln(x)', 'Natural logarithm.', 'ln(e)', '1'],
  ['log', 'log(x)', 'Base-10 logarithm; log(x,b) uses base b.', 'log(8,2)', '3'],
  ['log10', 'log10(x)', 'Base-10 logarithm.', 'log10(1000)', '3'],
  ['log2', 'log2(x)', 'Base-2 logarithm.', 'log2(8)', '3'],
  ['logbase', 'logbase(x,b)', 'Logarithm of x in base b.', 'logbase(8,2)', '3'],
  ['mad', 'mad(L)', 'Mean absolute deviation: the average distance of the items from their mean.', 'mad([2,4,4,7,9])', '2.24'],
  ['matrix', 'matrix([[a,b],[c,d]])', 'A matrix from a list of rows. Arithmetic, det, inverse and the rest work on it.', 'matrix([[1,2],[3,4]])', '[[1,2],[3,4]]'],
  ['max', 'max(L) or max(a,b,...)', 'The largest value.', 'max([1,5,2])', '5'],
  ['mean', 'mean(L)', 'The average of a list, or of several numbers.', 'mean([1,2,3])', '2'],
  ['median', 'median(L)', 'The middle value of a list.', 'median([1,2,3,4])', '2.5'],
  ['midpoint', 'midpoint(A,B)', 'The point halfway between two points, or the midpoint of a segment.', 'midpoint((0,0),(2,4))', '[1,2]'],
  ['min', 'min(L) or min(a,b,...)', 'The smallest value.', 'min(3,1,2)', '1'],
  ['maximize', 'maximize(f,x,a,b)', 'The x in [a,b] where f is greatest (ties go to the smaller x).', 'maximize(sin(x),x,0,3)', '1.5707963'],
  ['minimize', 'minimize(f,x,a,b)', 'The x in [a,b] where f is least (ties go to the smaller x).', 'minimize((x-1)^2,x,-3,3)', '1'],
  ['mod', 'mod(a,b)', 'The remainder of a divided by b, never negative for positive b.', 'mod(-1,5)', '4'],
  ['ncr', 'ncr(n,k)', 'Combinations: ways to choose k of n.', 'ncr(5,2)', '10'],
  ['normaldist', 'normaldist(mean,sd)', 'The normal distribution. Has .pdf, .cdf, .inversecdf, .mean, .stdev and .random; normaldist([0,0],cov) is multivariate.', 'normaldist(0,1).cdf(0)', '0.5'],
  ['npr', 'npr(n,k)', 'Permutations: ordered ways to choose k of n.', 'npr(5,2)', '20'],
  ['nsolve', 'nsolve(f,x,a,b)', 'The smallest root of f in [a,b]; nsolve(f,x,guess) runs Newton\'s method from a guess.', 'nsolve(x^2-2,x,0,2)', '1.4142136'],
  ['nthroot', 'nthroot(x,n)', 'The n-th root of x.', 'nthroot(27,3)', '3'],
  ['odepath', 'odepath(F,x0,y0,x1,n)', 'The solution of y\' = F(x,y) from (x0,y0) to x1, as n points. F is a function you have defined.'],
  ['odesolve', 'odesolve(F,x0,y0,x1)', 'The value at x1 of the solution of y\' = F(x,y), y(x0) = y0. F is a function you have defined.'],
  ['okhsv', 'okhsv(h,s,v)', 'A color from hue, saturation and value in the Oklab color space.'],
  ['oklab', 'oklab(l,a,b)', 'A color from Oklab lightness and two color-opponent axes.'],
  ['oklch', 'oklch(l,c,h)', 'A color from Oklab lightness, chroma and hue.'],
  ['parallel', 'parallel(line,P)', 'The line through the point P parallel to a line.', 'parallel(line((0,0),(1,1)),(0,2))'],
  ['parametricarea', 'parametricarea(path,t,a,b)', 'The signed area under a parametric path, the integral of y dx, for t from a to b.'],
  ['parametricslope', 'parametricslope(path,t)', 'The slope dy/dx of a parametric path, as an expression in t.'],
  ['pdf', 'pdf(dist,x)', 'The density (or probability) of a distribution at x; same as dist.pdf(x).', 'pdf(normaldist(0,1),0)', '0.3989423'],
  ['cdf', 'cdf(dist,x)', 'The cumulative probability up to x; same as dist.cdf(x).', 'cdf(normaldist(0,1),0)', '0.5'],
  ['perimeter', 'perimeter(shape)', 'The perimeter of a polygon, triangle or circle.', 'perimeter(triangle((0,0),(4,0),(0,3)))', '12'],
  ['perpendicular', 'perpendicular(line,P)', 'The line through the point P perpendicular to a line.', 'perpendicular(line((0,0),(1,1)),(0,2))'],
  ['point3', 'point3(x,y,z)', 'A point in 3D.', 'point3(1,2,3)', '[1,2,3]'],
  ['poissondist', 'poissondist(rate)', 'The Poisson distribution.', 'poissondist(2).cdf(1)', '0.4060058'],
  ['polar', 'polar(r,theta)', 'The point with those polar coordinates.', 'polar(2,0)', '[2,0]'],
  ['polarcoords', 'polarcoords(P)', 'The polar coordinates [r, theta] of a point.', 'polarcoords((0,2))', '[2,1.5707963]'],
  ['polygon', 'polygon(A,B,C,...)', 'A polygon through the points (or a list of points).', 'polygon((0,0),(4,0),(0,3))'],
  ['pow', 'pow(a,b)', 'a to the power b.', 'pow(2,10)', '1024'],
  ['prod', 'prod(L)', 'The product of a list. Also the name of the ∏ operator.', 'prod([1,2,3,4])', '24'],
  ['product', 'product(L)', 'Same as prod.', 'product([1,2,3,4])', '24'],
  ['quantile', 'quantile(L,p)', 'The p quantile of a list, p from 0 to 1.', 'quantile([1,2,3,4,5,6,7,8],0.5)', '4.5'],
  ['quartile', 'quartile(L,k)', 'The k-th quartile (1, 2 or 3) of a list, computed by the median-halves rule; quantile interpolates instead.', 'quartile([1,2,3,4,5,6,7,8],1)', '2.5'],
  ['radius', 'radius(circle)', 'The radius of a circle.', 'radius(circle((1,2),3))', '3'],
  ['random', 'random()', 'A uniform number from 0 up to 1; random(n) is n of them, random(L) one item of L and random(L,n) a sample of n items with replacement. The numbers differ each time the engine evaluates.'],
  ['range', 'range(a,b,step)', 'The numbers from a to b in steps (1 if the step is left out).', 'range(2,6)', '[2,3,4,5,6]'],
  ['rank', 'rank(M)', 'The rank of a matrix.', 'rank(matrix([[1,2],[2,4]]))', '1'],
  ['ray', 'ray(A,B)', 'The ray from A through B.', 'ray((0,0),(1,1))'],
  ['real', 'real(z)', 'Real part of a complex number (in complex mode).'],
  ['ref', 'ref(M)', 'Row echelon form of a matrix.'],
  ['reflect', 'reflect(shape,line)', 'The shape mirrored in a line.', 'reflect((1,2),line((0,0),(1,0)))', '[1,-2]'],
  ['repeat', 'repeat(x,n)', 'A list of n copies of x.', 'repeat(7,3)', '[7,7,7]'],
  ['restrict', 'restrict(f,condition)', 'f where the condition holds, undefined elsewhere; what {condition} after an expression means.', 'restrict(5,1<2)', '5'],
  ['reverse', 'reverse(L)', 'The list backwards.', 'reverse([1,2,3])', '[3,2,1]'],
  ['rgb', 'rgb(r,g,b)', 'A color from red, green and blue, each 0 to 255.', 'rgb(255,0,0)'],
  ['rgb255', 'rgb255(r,g,b)', 'Same as rgb.'],
  ['rotate', 'rotate(shape,center,angle)', 'The shape turned about a center point by an angle in the angle mode.', 'rotate((1,0),(0,0),pi/2)', '[0,1]'],
  ['round', 'round(x) or round(x,digits)', 'x rounded to the nearest integer, or to a number of decimal places.', 'round(3.14159,2)', '3.14'],
  ['rows', 'rows(M)', 'The rows of a matrix, as a list of one-row matrices.'],
  ['columns', 'columns(M)', 'The columns of a matrix, as a list of one-column matrices.'],
  ['rref', 'rref(M)', 'Reduced row echelon form of a matrix.', 'rref(matrix([[1,2],[3,4]]))', '[[1,0],[0,1]]'],
  ['sec', 'sec(x)', 'Secant.'],
  ['sech', 'sech(x)', 'Hyperbolic secant.'],
  ['segment', 'segment(A,B)', 'The line segment between two points.', 'segment((0,0),(1,1))'],
  ['segments', 'segments(polygon)', 'The sides of a polygon, as a list of segments.'],
  ['shuffle', 'shuffle(L)', 'The list in a random order.'],
  ['sign', 'sign(x)', '-1, 0 or 1 by the sign of x.', 'sign(-3)', '-1'],
  ['signum', 'signum(x)', 'Same as sign.', 'signum(-3)', '-1'],
  ['sin', 'sin(x)', 'Sine, in the angle mode.', 'sin(0)', '0'],
  ['sinh', 'sinh(x)', 'Hyperbolic sine.', 'sinh(0)', '0'],
  ['sort', 'sort(L)', 'The list from smallest to largest.', 'sort([3,1,2])', '[1,2,3]'],
  ['speed', 'speed(path,t,a)', 'The speed along a parametric path at t = a.', 'speed((cos(t),sin(t)),t,1)', '1'],
  ['speed_at', 'speed_at(path,t,a)', 'Same as speed.', 'speed_at((cos(t),sin(t)),t,1)', '1'],
  ['slopefield', 'slopefield(f)', 'Draws the slope field of y\' = f(x,y).'],
  ['spearman', 'spearman(X,Y)', 'Spearman rank correlation of two lists.', 'spearman([1,2,3,4],[2,4,5,9])', '1'],
  ['sphere', 'sphere(center,r)', 'A sphere with the given 3D center and radius.', 'sphere((0,0,0),2)'],
  ['sqrt', 'sqrt(x)', 'Square root.', 'sqrt(16)', '4'],
  ['stats', 'stats(L)', 'A summary of a list; read .n, .mean, .median, .min, .max, .q1, .q3, .stdev, .var and more.', 'stats([1,2,3]).mean', '2'],
  ['stddev', 'stddev(L)', 'Same as stdev.', 'stddev([2,4,4,7,9])', '2.7748874'],
  ['stdev', 'stdev(L)', 'Sample standard deviation.', 'stdev([2,4,4,7,9])', '2.7748874'],
  ['stdevp', 'stdevp(L)', 'Population standard deviation.', 'stdevp([1,2,3,4])', '1.118034'],
  ['sum', 'sum(L)', 'The total of a list. Also the name of the Σ operator.', 'sum([1,2,3])', '6'],
  ['supplement', 'supplement(angle)', 'The angle that makes a straight line with it, in the angle mode.'],
  ['tan', 'tan(x)', 'Tangent, in the angle mode.', 'tan(0)', '0'],
  ['tanh', 'tanh(x)', 'Hyperbolic tangent.', 'tanh(0)', '0'],
  ['tdist', 'tdist(k)', 'The Student t distribution with k degrees of freedom.', 'tdist(5).inversecdf(0.975)', '2.5705818'],
  ['tone', 'tone(frequency,gain)', 'An audio tone: a frequency in hertz and a gain from 0 to 1 (1 if left out).', 'tone(440,0.5)'],
  ['total', 'total(L)', 'The total of a list. Same as sum on a list.', 'total([1,2,3])', '6'],
  ['translate', 'translate(shape,vector)', 'The shape moved by a vector.', 'translate((1,0),(2,3))', '[3,3]'],
  ['transpose', 'transpose(M)', 'The transpose of a matrix.', 'transpose(matrix([[1,2],[3,4]]))', '[[1,3],[2,4]]'],
  ['trace', 'trace(M)', 'The sum of a square matrix\'s diagonal.', 'trace(matrix([[1,2],[3,4]]))', '5'],
  ['triangle', 'triangle(A,B,C)', 'The triangle with three vertices.', 'triangle((0,0),(4,0),(0,3))'],
  ['trunc', 'trunc(x)', 'x with its fractional part cut off.', 'trunc(-2.7)', '-2'],
  ['ttest', 'ttest(L) / ttest(A,B) / ttest(n,mean,sd) / ttest(na,ma,sa,nb,mb,sb)', 'Student t-test: one sample, Welch\'s two samples, or either from summaries. Read .p, .score, .dof, .estimate, .lower, .upper; .null(m) sets the null mean or difference.', 'ttest([1,2,3,4,5],[2,4,6,8,10]).p', '0.1075312'],
  ['uniformdist', 'uniformdist(a,b)', 'The uniform distribution between a and b.', 'uniformdist(0,2).stdev', '0.5773503'],
  ['unique', 'unique(L)', 'The list with repeats removed.', 'unique([1,1,2])', '[1,2]'],
  ['var', 'var(L)', 'Sample variance.', 'var([2,4,4,7,9])', '7.7'],
  ['variance', 'variance(L)', 'Same as var.', 'variance([2,4,4,7,9])', '7.7'],
  ['varp', 'varp(L)', 'Population variance.', 'varp([1,2,3,4])', '1.25'],
  ['vector', 'vector(P) or vector(A,B)', 'An arrow from the origin to P, or from A to B.', 'vector((1,2))'],
  ['vectorfield', 'vectorfield(fx,fy)', 'Draws the field of arrows with components fx and fy, which use x and y; the same as <fx,fy>.'],
  ['vertices', 'vertices(polygon)', 'The corner points of a polygon.', 'vertices(triangle((0,0),(4,0),(0,3)))', '[[0,0,0],[4,0,0],[0,3,0]]'],
  ['zip', 'zip(A,B)', 'Pairs the items of two lists.', 'zip([1,2],[3,4])', '[[1,3],[2,4]]'],
  ['zproptest', 'zproptest(x,n) / zproptest(xa,na,xb,nb)', 'z-test for one proportion (against 0.5, or .null(p)) or for the difference of two. Read .p, .score, .estimate, .lower, .upper.', 'zproptest(45,100,60,100).p', '0.0336721'],
  ['ztest', 'ztest(L,sd) / ztest(A,sa,B,sb) / ztest(n,mean,sd) / ztest(na,ma,sa,nb,mb,sb)', 'z-test for means when the population standard deviations are known: one sample, two samples, or either from summaries.', 'ztest([1,2,3],1,[4,5,6],2).p', '0.0201368'],
];

const FORMS = ['antiderivative', 'gradient', 'indefinite_integral', 'slopefield', 'vectorfield'];

/** The engine's built-in function names (BUILTIN_NAMES) and its drawing forms, without repeats. */
export function catalog() {
  const source = readFileSync(catalogFile, 'utf8');
  const body = source.match(/BUILTIN_NAMES: &\[&str\] = &\[([\s\S]*?)\];/)?.[1];
  if (!body) throw new Error('BUILTIN_NAMES not found in catalog.rs');
  const names = [...body.matchAll(/"([^"]+)"/g)].map((m) => m[1]);
  // Drawing forms the engine reserves by name but does not evaluate to a number.
  const reserved = source.match(/fn is_reserved_call[\s\S]*?\n}\n/)?.[0] ?? '';
  for (const name of FORMS) if (!reserved.includes(`"${name}"`)) throw new Error(`${name} is no longer a reserved call in catalog.rs`);
  return [...new Set([...names, ...FORMS])];
}

export const notes = new Map(N.map(([name, form, about, example, expect]) => [name, { form, about, example, expect }]));

const cell = (text) => text.replace(/\|/g, '\\|').replace(/[{}]/g, '\\$&').replace(/</g, '&lt;');
const code = (text) => '`' + text.replace(/\|/g, '\\|') + '`';

/** The page, from the engine's names and the notes. */
export function page() {
  const names = catalog().sort((a, b) => a.localeCompare(b));
  const rows = names.map((name) => {
    const n = notes.get(name);
    if (!n) return `| ${code(name)} | ${code(name + '(…)')} | (not yet described) |`;
    const example = n.example ? ` Example: ${code(n.example)}${n.expect ? ` is ${code(n.expect.replace(/(\d\.\d{6})\d+/g, '$1'))}` : ''}.` : '';
    return `| ${code(name)} | ${code(n.form)} | ${cell(n.about)}${example} |`;
  });
  return `---
title: Function reference
description: Every built-in function, alphabetically.
---
{/* Generated by scripts/tools/reference.mjs from the engine's function list. Do not edit by hand. */}

Every function the engine has built in, from A to Z (${names.length} names). Names are not case-sensitive. Aliases say which function they repeat. Statistical tests, distributions and plots are described in [Lists & statistics](../statistics/), calculus forms in [Calculus](../calculus/), and the matrix and geometry functions in [Matrices & vectors](../matrices/) and [Geometry](../geometry/).

| Function | Form | What it does |
| --- | --- | --- |
${rows.join('\n')}
`;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const text = page();
  if (process.argv.includes('--check')) {
    let current = '';
    try { current = readFileSync(pageFile, 'utf8'); } catch {}
    if (current !== text) { console.error('reference.mdx is out of date: run node scripts/tools/reference.mjs'); process.exit(1); }
  } else {
    writeFileSync(pageFile, text);
    console.log(`wrote ${fileURLToPath(pageFile)}`);
  }
}
