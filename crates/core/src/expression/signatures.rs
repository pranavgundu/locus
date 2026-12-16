//! One line of help per engine function: the shape of its call and what it does.
//! The editor's function palette, suggestions and signature hint read this table
//! through the `catalog` operation, so a function exists in the UI only if it is
//! listed here; the tests fail when a builtin has no entry or an entry names nothing.

use serde::Serialize;

/// Names that are calls but not in `BUILTIN_NAMES`: operations the evaluator or the
/// graphing layer handles itself.
#[cfg(test)]
pub(super) const EXTRA_NAMES: &[&str] = &[
    "antiderivative",
    "indefinite_integral",
    "slopefield",
    "gradient",
    "vectorfield",
];

/// (name, signature, description). The signature's arguments are comma separated at
/// the top level; `...` marks a repeatable argument and `[x]` an optional one.
pub(super) const ENTRIES: &[(&str, &str, &str)] = &[
    ("sin", "sin(x)", "Sine of an angle."),
    ("cos", "cos(x)", "Cosine of an angle."),
    ("tan", "tan(x)", "Tangent of an angle."),
    ("csc", "csc(x)", "Cosecant, 1/sin(x)."),
    ("sec", "sec(x)", "Secant, 1/cos(x)."),
    ("cot", "cot(x)", "Cotangent, 1/tan(x)."),
    ("asin", "asin(x)", "Inverse sine; same as arcsin."),
    ("acos", "acos(x)", "Inverse cosine; same as arccos."),
    ("atan", "atan(x)", "Inverse tangent; same as arctan."),
    ("arcsin", "arcsin(x)", "Inverse sine."),
    ("arccos", "arccos(x)", "Inverse cosine."),
    ("arctan", "arctan(x)", "Inverse tangent."),
    ("acsc", "acsc(x)", "Inverse cosecant; same as arccsc."),
    ("asec", "asec(x)", "Inverse secant; same as arcsec."),
    ("acot", "acot(x)", "Inverse cotangent; same as arccot."),
    ("arccsc", "arccsc(x)", "Inverse cosecant."),
    ("arcsec", "arcsec(x)", "Inverse secant."),
    ("arccot", "arccot(x)", "Inverse cotangent."),
    ("sinh", "sinh(x)", "Hyperbolic sine."),
    ("cosh", "cosh(x)", "Hyperbolic cosine."),
    ("tanh", "tanh(x)", "Hyperbolic tangent."),
    ("asinh", "asinh(x)", "Inverse hyperbolic sine."),
    ("acosh", "acosh(x)", "Inverse hyperbolic cosine."),
    ("atanh", "atanh(x)", "Inverse hyperbolic tangent."),
    ("csch", "csch(x)", "Hyperbolic cosecant."),
    ("sech", "sech(x)", "Hyperbolic secant."),
    ("coth", "coth(x)", "Hyperbolic cotangent."),
    ("acsch", "acsch(x)", "Inverse hyperbolic cosecant."),
    ("asech", "asech(x)", "Inverse hyperbolic secant."),
    ("acoth", "acoth(x)", "Inverse hyperbolic cotangent."),
    ("arcsinh", "arcsinh(x)", "Inverse hyperbolic sine."),
    ("arccosh", "arccosh(x)", "Inverse hyperbolic cosine."),
    ("arctanh", "arctanh(x)", "Inverse hyperbolic tangent."),
    ("arccsch", "arccsch(x)", "Inverse hyperbolic cosecant."),
    ("arcsech", "arcsech(x)", "Inverse hyperbolic secant."),
    ("arccoth", "arccoth(x)", "Inverse hyperbolic cotangent."),
    ("arsinh", "arsinh(x)", "Inverse hyperbolic sine."),
    ("arcosh", "arcosh(x)", "Inverse hyperbolic cosine."),
    ("artanh", "artanh(x)", "Inverse hyperbolic tangent."),
    ("arcsch", "arcsch(x)", "Inverse hyperbolic cosecant."),
    ("arsech", "arsech(x)", "Inverse hyperbolic secant."),
    ("arcoth", "arcoth(x)", "Inverse hyperbolic cotangent."),
    ("erf", "erf(x)", "Error function."),
    ("erfc", "erfc(x)", "Complementary error function, 1 - erf(x)."),
    ("sqrt", "sqrt(x)", "Square root."),
    ("cbrt", "cbrt(x)", "Cube root."),
    ("sign", "sign(x)", "-1, 0 or 1 by the sign of x."),
    ("signum", "signum(x)", "-1, 0 or 1 by the sign of x."),
    ("abs", "abs(x)", "Absolute value; for a point or vector, its length."),
    ("floor", "floor(x)", "Largest integer not above x."),
    ("ceil", "ceil(x)", "Smallest integer not below x."),
    ("round", "round(x, [digits])", "Round to the nearest integer, or to a number of decimal places."),
    ("trunc", "trunc(x)", "x with its fractional part removed."),
    ("exp", "exp(x)", "e raised to x."),
    ("ln", "ln(x)", "Natural logarithm."),
    ("log", "log(x, [base])", "Base 10 logarithm, or the logarithm in a given base."),
    ("log10", "log10(x)", "Base 10 logarithm."),
    ("logbase", "logbase(base, x)", "Logarithm of x in the given base."),
    ("log2", "log2(x)", "Base 2 logarithm."),
    ("gamma", "gamma(x)", "Gamma function, a continuous factorial: gamma(n) = (n-1)!."),
    ("real", "real(z)", "Real part of a complex number."),
    ("imag", "imag(z)", "Imaginary part of a complex number."),
    ("conj", "conj(z)", "Complex conjugate."),
    ("arg", "arg(z)", "Angle of a complex number."),
    ("min", "min(list)", "Smallest value of a list, or of several numbers."),
    ("max", "max(list)", "Largest value of a list, or of several numbers."),
    ("atan2", "atan2(y, x)", "Angle of the point (x, y), in every quadrant."),
    ("factorial", "factorial(n)", "n! for a whole number n."),
    ("sum", "sum(list)", "Sum of a list's values."),
    ("total", "total(list)", "Sum of a list's values."),
    ("prod", "prod(list)", "Product of a list's values."),
    ("product", "product(list)", "Product of a list's values."),
    ("mean", "mean(list)", "Average of a list."),
    ("median", "median(list)", "Middle value of a list."),
    ("variance", "variance(list)", "Sample variance."),
    ("stddev", "stddev(list)", "Sample standard deviation."),
    ("stdev", "stdev(list)", "Sample standard deviation."),
    ("var", "var(list)", "Sample variance."),
    ("stdevp", "stdevp(list)", "Population standard deviation."),
    ("varp", "varp(list)", "Population variance."),
    ("length", "length(list)", "Number of items in a list."),
    ("sort", "sort(list, [key])", "A list in increasing order, or ordered by a second list."),
    ("unique", "unique(list)", "A list with repeated values removed."),
    ("first", "first(list)", "First item of a list."),
    ("last", "last(list)", "Last item of a list."),
    ("count", "count(list)", "Number of items in a list."),
    ("pow", "pow(base, exponent)", "base raised to exponent."),
    ("mod", "mod(a, b)", "Remainder of a divided by b, never negative for positive b."),
    ("quantile", "quantile(list, q)", "Value below which the fraction q of the list falls."),
    ("quartile", "quartile(list, n)", "The nth quartile of a list, n from 0 to 4."),
    ("cov", "cov(xs, ys)", "Sample covariance of two lists."),
    ("covp", "covp(xs, ys)", "Population covariance of two lists."),
    ("corr", "corr(xs, ys)", "Correlation coefficient of two lists."),
    ("spearman", "spearman(xs, ys)", "Spearman rank correlation of two lists."),
    ("mad", "mad(list)", "Mean absolute deviation."),
    ("stats", "stats(list)", "Summary of a list: count, mean, spread and quartiles."),
    ("join", "join(list, list, ...)", "Several lists as one."),
    ("flatten", "flatten(list)", "A list of lists as one list."),
    ("repeat", "repeat(value, n)", "A list holding value n times."),
    ("reverse", "reverse(list)", "A list back to front."),
    ("cumsum", "cumsum(list)", "Running totals of a list."),
    ("diff", "diff(f, x)", "Derivative of f in x; on a list, the differences between neighbours."),
    ("zip", "zip(list, list, ...)", "Lists paired up item by item into points."),
    ("matrix", "matrix(rows)", "A matrix from a list of row lists."),
    ("det", "det(matrix)", "Determinant of a square matrix."),
    ("trace", "trace(matrix)", "Sum of a square matrix's diagonal."),
    ("rank", "rank(matrix)", "Number of independent rows."),
    ("rref", "rref(matrix)", "Reduced row echelon form."),
    ("ref", "ref(matrix)", "Row echelon form."),
    ("rows", "rows(matrix)", "Number of rows."),
    ("columns", "columns(matrix)", "Number of columns."),
    ("transpose", "transpose(matrix)", "Rows and columns swapped."),
    ("inverse", "inverse(matrix)", "Inverse of a square matrix."),
    ("inv", "inv(matrix)", "Inverse of a square matrix."),
    ("adjugate", "adjugate(matrix)", "Adjugate (transposed cofactor) matrix."),
    ("adj", "adj(matrix)", "Adjugate (transposed cofactor) matrix."),
    ("eigenvalues", "eigenvalues(matrix)", "Eigenvalues of a square matrix."),
    ("eigenvectors", "eigenvectors(matrix)", "Eigenvectors of a symmetric matrix."),
    ("eigenvectors_general", "eigenvectors_general(matrix)", "Eigenvectors of any square matrix."),
    ("diag", "diag(list)", "A diagonal matrix from a list."),
    ("identity", "identity(n)", "The n by n identity matrix."),
    ("rgb", "rgb(r, g, b)", "A color from red, green and blue, each 0 to 255."),
    ("rgb255", "rgb255(r, g, b)", "A color from red, green and blue, each 0 to 255."),
    ("hsv", "hsv(h, s, v)", "A color from hue (degrees), saturation and value (0 to 1)."),
    ("okhsv", "okhsv(h, s, v)", "A color from hue, saturation and value in the Okhsv space."),
    ("oklab", "oklab(l, a, b)", "A color in the Oklab space."),
    ("oklch", "oklch(l, c, h)", "A color from lightness, chroma and hue in Oklch."),
    ("tone", "tone(frequency)", "A sound at a frequency in hertz."),
    ("midpoint", "midpoint(P, Q)", "The point halfway between two points."),
    ("distance", "distance(P, Q)", "Distance between two points."),
    ("dot", "dot(u, v)", "Dot product of two vectors."),
    ("cross", "cross(u, v)", "Cross product of two 3D vectors."),
    ("vector", "vector(P, Q)", "An arrow from point P to point Q."),
    ("line", "line(P, Q)", "The infinite line through two points."),
    ("ray", "ray(P, Q)", "The ray from P through Q."),
    ("segment", "segment(P, Q)", "The segment between two points."),
    ("arc", "arc(center, start, end)", "The circular arc around a center from one point to another."),
    ("angle", "angle(A, B, C)", "The angle at B between BA and BC."),
    ("directedangle", "directedangle(A, B, C)", "The signed angle at B from BA to BC."),
    ("anglebisector", "anglebisector(A, B, C)", "The line that halves the angle at B."),
    ("parallel", "parallel(line, P)", "The line through P parallel to a line."),
    ("perpendicular", "perpendicular(line, P)", "The line through P perpendicular to a line."),
    ("intersections", "intersections(a, b)", "Every point where two curves meet."),
    ("intersection", "intersection(a, b)", "The point where two curves or lines meet."),
    ("glider", "glider(curve, t)", "A point sliding along a curve at parameter t."),
    ("point3", "point3(x, y, z)", "A point in 3D."),
    ("circle", "circle(center, radius)", "A circle from its center and radius, or through three points."),
    ("sphere", "sphere(center, radius)", "A sphere from its center and radius."),
    ("triangle", "triangle(A, B, C)", "The triangle with three corners."),
    ("polygon", "polygon(P, Q, R, ...)", "A filled polygon through the points."),
    ("area", "area(shape)", "Area of a polygon, circle or triangle."),
    ("perimeter", "perimeter(shape)", "Perimeter of a polygon, circle or triangle."),
    ("vertices", "vertices(shape)", "The corners of a polygon as a list of points."),
    ("histogram", "histogram(data, [binwidth])", "A histogram of a list."),
    ("dotplot", "dotplot(data)", "A dot plot of a list."),
    ("boxplot", "boxplot(data)", "A box plot of a list."),
    ("barplot", "barplot(data, [width])", "A bar plot of a list: relative frequency of each value or bin."),
    ("qqplot", "qqplot(data)", "A normal quantile-quantile plot of a list."),
    ("residplot", "residplot(x, y, [degree])", "The residuals of a polynomial fit of y on x, plotted against x."),
    ("confband", "confband(x, y, [level])", "The confidence band of a fitted line, as a closed outline."),
    ("predband", "predband(x, y, [level])", "The prediction band of a fitted line, as a closed outline."),
    ("center", "center(shape)", "Center of a circle or polygon."),
    ("radius", "radius(circle)", "Radius of a circle."),
    ("rotate", "rotate(shape, angle, [center])", "A shape turned by an angle around a point."),
    ("translate", "translate(shape, vector)", "A shape moved by a vector."),
    ("reflect", "reflect(shape, line)", "A shape mirrored in a line."),
    ("dilate", "dilate(shape, factor, [center])", "A shape scaled about a point."),
    ("segments", "segments(shape)", "The sides of a polygon."),
    ("angles", "angles(shape)", "The interior angles of a polygon."),
    ("directedangles", "directedangles(shape)", "The signed angles of a polygon."),
    ("coterminal", "coterminal(angle)", "The angle brought into one turn."),
    ("supplement", "supplement(angle)", "The supplementary angle, a half turn minus the angle."),
    ("normaldist", "normaldist([mean], [stdev])", "A normal distribution; defaults to mean 0 and standard deviation 1."),
    ("uniformdist", "uniformdist(min, max)", "A uniform distribution between two values."),
    ("tdist", "tdist(df)", "Student's t distribution."),
    ("chisqdist", "chisqdist(df)", "A chi-squared distribution."),
    ("binomialdist", "binomialdist(n, p)", "A binomial distribution of n trials."),
    ("poissondist", "poissondist(mean)", "A Poisson distribution."),
    ("geodist", "geodist(p)", "A geometric distribution."),
    ("discretedist", "discretedist(values, weights)", "A distribution over listed values."),
    ("pdf", "pdf(dist, x)", "Probability density (or mass) of a distribution at x."),
    ("cdf", "cdf(dist, x)", "Probability that a value is at most x."),
    ("inversecdf", "inversecdf(dist, p)", "The value whose cumulative probability is p."),
    ("random", "random([n], [seed])", "A random number from 0 to 1, or a list of n of them."),
    ("shuffle", "shuffle(list, [seed])", "A list in random order."),
    ("ztest", "ztest(data, mean, stdev)", "z test of a sample mean."),
    ("ttest", "ttest(data, mean)", "t test of a sample mean."),
    ("zproptest", "zproptest(successes, n, p)", "z test of a proportion."),
    ("chisqgof", "chisqgof(observed, expected)", "Chi-squared goodness of fit."),
    ("chisqtest", "chisqtest(table)", "Chi-squared test of independence."),
    ("gcd", "gcd(a, b)", "Greatest common divisor."),
    ("lcm", "lcm(a, b)", "Least common multiple."),
    ("nthroot", "nthroot(n, x)", "The nth root of x."),
    ("npr", "npr(n, r)", "Ordered selections of r from n."),
    ("ncr", "ncr(n, r)", "Ways to choose r from n."),
    ("range", "range(a, b, [step])", "The numbers from a to b as a list."),
    ("if", "if(condition, then, [else])", "then when the condition holds, otherwise else."),
    ("restrict", "restrict(f, condition)", "f drawn only where the condition holds."),
    ("derivative", "derivative(f, x)", "Derivative of f with respect to x."),
    ("derivative_at", "derivative_at(f, x, a)", "Derivative of f at x = a."),
    ("speed", "speed(curve, t)", "Speed of a parametric curve."),
    ("speed_at", "speed_at(curve, t, a)", "Speed of a parametric curve at t = a."),
    ("polar", "polar(r, theta)", "The point at distance r and angle theta."),
    ("polarcoords", "polarcoords(P)", "A point as (r, theta)."),
    ("parametricslope", "parametricslope(x(t), y(t), t)", "Slope dy/dx of a parametric curve."),
    ("parametricarea", "parametricarea(x(t), y(t), t, a, b)", "Area swept under a parametric curve."),
    ("arclength", "arclength(curve, t, a, b)", "Length of a curve between two parameter values."),
    ("integral", "integral(f, t, a, b)", "Definite integral of f in t from a to b."),
    ("integrate", "integrate(f, t, a, b)", "Definite integral of f in t from a to b."),
    ("nsolve", "nsolve(f, x, a, [b])", "A root of f: the smallest in [a, b], or by Newton from a guess."),
    ("minimize", "minimize(f, x, a, b)", "Where f is least on [a, b]."),
    ("maximize", "maximize(f, x, a, b)", "Where f is greatest on [a, b]."),
    ("limit", "limit(f, x, a, [side])", "Limit of f as x approaches a; side 1 or -1 for one side."),
    ("iterate", "iterate(F, x0, n)", "Apply the function F to x0, n times."),
    ("odesolve", "odesolve(F, x0, y0, x1)", "y(x1) for y' = F(x, y) with y(x0) = y0."),
    ("odepath", "odepath(F, x0, y0, x1, n)", "The solution of y' = F(x, y) as n points."),
    ("antiderivative", "antiderivative(f, x)", "Curves of the indefinite integral of f."),
    ("indefinite_integral", "indefinite_integral(f, x)", "Curves of the indefinite integral of f."),
    ("slopefield", "slopefield(f(x, y))", "Direction field of y' = f(x, y)."),
    ("gradient", "gradient(f)", "Vector field of the gradient of f."),
    ("vectorfield", "vectorfield(fx, fy)", "A grid of arrows from two component formulas."),
];

#[derive(Serialize)]
pub struct FunctionInfo {
    pub name: &'static str,
    pub signature: &'static str,
    pub description: &'static str,
}

/// Every callable name with its help line, in table order.
pub fn function_catalog() -> Vec<FunctionInfo> {
    ENTRIES
        .iter()
        .map(|&(name, signature, description)| FunctionInfo {
            name,
            signature,
            description,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::expression::catalog::BUILTIN_NAMES;
    use std::collections::HashSet;

    #[test]
    fn every_builtin_has_an_entry_and_every_entry_a_builtin() {
        let listed: HashSet<_> = ENTRIES.iter().map(|e| e.0).collect();
        assert_eq!(listed.len(), ENTRIES.len(), "duplicate entry");
        let known: HashSet<_> = BUILTIN_NAMES.iter().chain(EXTRA_NAMES).copied().collect();
        let missing: Vec<_> = known.difference(&listed).collect();
        let unknown: Vec<_> = listed.difference(&known).collect();
        assert!(missing.is_empty(), "no signature for {missing:?}");
        assert!(unknown.is_empty(), "signature for unknown functions {unknown:?}");
    }

    #[test]
    fn every_entry_is_a_name_the_engine_resolves_itself() {
        for &(name, _, _) in ENTRIES {
            assert!(
                crate::expression::is_reserved_call(name),
                "{name} is not a reserved call"
            );
        }
    }

    #[test]
    fn signatures_are_well_formed() {
        for &(name, signature, description) in ENTRIES {
            assert!(signature.starts_with(&format!("{name}(")) && signature.ends_with(')'), "{signature}");
            assert!(description.ends_with('.') && description.len() > 8, "{name}");
            let depth = signature.chars().fold(0i32, |d, c| match c {
                '(' | '[' => d + 1,
                ')' | ']' => d - 1,
                _ => d,
            });
            assert_eq!(depth, 0, "{signature}");
        }
    }
}
