use super::{InequalityRelation, Point, Viewport};
use crate::expression::FastProgram;

/// Smallest block, in cells per side, that is worth a range query: a bound costs several
/// point evaluations, and a block of 4x4 cells shares only about 25 corners.
const MIN_PRUNE_BLOCK: usize = 4;

/// What a range query proved about a block of cells.
pub(super) enum Verdict {
    /// Nothing is emitted in the block.
    Dead,
    /// Every point of the block is provably inside the region.
    Inside,
    /// Undecided: split further, or keep whole once small enough.
    Open,
}

pub(super) const CELL_DEAD: u8 = 0;
pub(super) const CELL_LIVE: u8 = 1;
pub(super) const CELL_INSIDE: u8 = 2;

type Block = (usize, usize, usize, usize);

/// Classify every cell of a `resolution` x `resolution` grid by recursive range queries.
/// `decide(block, state, splits)` returns a verdict for the cells `ix0..ix1` x `iy0..iy1`
/// and optionally a replacement `state` handed to the sub-blocks (so a query can pass a
/// simplified program down); `splits` says whether an `Open` block will be queried again
/// in halves. A verdict must be a proof: blocks it cannot decide are split down to
/// `MIN_PRUNE_BLOCK` and then kept whole, so the dense path remains the fallback.
pub(super) fn classify_cells<S>(
    resolution: usize,
    root: S,
    decide: &mut impl FnMut(Block, &S, bool) -> (Verdict, Option<S>),
) -> Vec<u8> {
    let mut cells = vec![CELL_DEAD; resolution * resolution];
    fn visit<S>(
        block @ (ix0, ix1, iy0, iy1): Block,
        resolution: usize,
        state: &S,
        cells: &mut [u8],
        decide: &mut impl FnMut(Block, &S, bool) -> (Verdict, Option<S>),
    ) {
        let (w, h) = (ix1 - ix0, iy1 - iy0);
        let splits = w.max(h) > MIN_PRUNE_BLOCK;
        let (verdict, next) = decide(block, state, splits);
        let paint = |cells: &mut [u8], value: u8| {
            for iy in iy0..iy1 {
                cells[iy * resolution + ix0..iy * resolution + ix1].fill(value);
            }
        };
        match verdict {
            Verdict::Dead => return,
            Verdict::Inside => return paint(cells, CELL_INSIDE),
            Verdict::Open => {}
        }
        if !splits {
            return paint(cells, CELL_LIVE);
        }
        let state = next.as_ref().unwrap_or(state);
        if w >= h {
            let mid = ix0 + w / 2;
            visit((ix0, mid, iy0, iy1), resolution, state, cells, decide);
            visit((mid, ix1, iy0, iy1), resolution, state, cells, decide);
        } else {
            let mid = iy0 + h / 2;
            visit((ix0, ix1, iy0, mid), resolution, state, cells, decide);
            visit((ix0, ix1, mid, iy1), resolution, state, cells, decide);
        }
    }
    if resolution > 0 {
        visit((0, resolution, 0, resolution), resolution, &root, &mut cells, decide);
    }
    cells
}

/// The cells of a grid that a range query could not rule out.
/// `dead(ix0, ix1, iy0, iy1)` must return true only when it has proved that nothing is
/// emitted in the cells `ix0..ix1` x `iy0..iy1`.
pub(super) fn live_cells(
    resolution: usize,
    dead: &mut impl FnMut(usize, usize, usize, usize) -> bool,
) -> Vec<bool> {
    classify_cells(resolution, (), &mut |(a, b, c, d), _, _| {
        (if dead(a, b, c, d) { Verdict::Dead } else { Verdict::Open }, None)
    })
    .into_iter()
    .map(|c| c != CELL_DEAD)
    .collect()
}

/// The range query for a compiled `(x, y)` field, for [`clipped_inequality_mesh_pruned`]
/// with state `Option<FastProgram>`. `unrestricted` says the field has no restriction
/// conditions: the bound sees only the expression, so a restricted field never gets
/// the fully-inside proof. A block that decides some `min`/`max`/piecewise choices hands
/// its sub-blocks the simplified program, which is smaller and bounds them more tightly.
pub(super) fn fast_cell_bound(
    root: Option<&FastProgram>,
    unrestricted: bool,
) -> impl FnMut((f64, f64), (f64, f64), &Option<FastProgram>, bool) -> (Option<CellBound>, Option<Option<FastProgram>>)
{
    let root = root.cloned();
    move |x, y, inherited, splits| {
        let Some(program) = inherited.as_ref().or(root.as_ref()) else {
            return (None, None);
        };
        let bound = program.contour_bound_info(&[x, y]).map(|info| CellBound {
            lo: info.range.lo,
            hi: info.range.hi,
            defined: unrestricted && info.defined,
        });
        let simplified = (splits && bound.is_some())
            .then(|| program.simplify_over(&[x, y]))
            .flatten()
            .filter(|s| s.decided > 0)
            .map(|s| Some(s.program));
        (bound, simplified)
    }
}

pub(super) fn clipped_inequality_mesh<F>(
    viewport: Viewport,
    resolution: usize,
    relation: InequalityRelation,
    value_at: F,
) -> Vec<[Point; 3]>
where
    F: FnMut(f64, f64) -> Option<f64>,
{
    clipped_inequality_mesh_bounded(viewport, resolution, relation, value_at, |_, _| None)
}

/// An enclosure of a rectangle's values, with whether the function is provably
/// defined (and finite) at every point of it.
pub(super) struct CellBound {
    pub lo: f64,
    pub hi: f64,
    pub defined: bool,
}

/// [`clipped_inequality_mesh`] with a range query. `bound((x0, x1), (y0, y1))` returns
/// `(lo, hi)` enclosing every value `value_at` can return on that rectangle, or `None`
/// when it cannot say. A block whose enclosure proves no point satisfies the relation
/// (or that the function is nowhere defined) emits no triangles on the dense path, so
/// its corners are never evaluated and the mesh is unchanged.
pub(super) fn clipped_inequality_mesh_bounded<F, B>(
    viewport: Viewport,
    resolution: usize,
    relation: InequalityRelation,
    value_at: F,
    mut bound: B,
) -> Vec<[Point; 3]>
where
    F: FnMut(f64, f64) -> Option<f64>,
    B: FnMut((f64, f64), (f64, f64)) -> Option<(f64, f64)>,
{
    clipped_inequality_mesh_pruned(viewport, resolution, relation, value_at, (), |x, y, _, _| {
        (bound(x, y).map(|(lo, hi)| CellBound { lo, hi, defined: false }), None)
    })
}

/// [`clipped_inequality_mesh_bounded`] whose query also reports definedness and can pass
/// a per-block `state` (such as a program simplified over the block) to its sub-blocks:
/// `bound(x_range, y_range, state, splits) -> (bound, state for sub-blocks)`.
///
/// A block that is provably defined with every value strictly inside the region is
/// emitted without evaluating a corner: on the dense path each of its cells has four
/// strictly inside corners, which makes it a full cell whose triangles depend only on
/// the cell's position.
pub(super) fn clipped_inequality_mesh_pruned<S, F, B>(
    viewport: Viewport,
    resolution: usize,
    relation: InequalityRelation,
    mut value_at: F,
    root: S,
    mut bound: B,
) -> Vec<[Point; 3]>
where
    F: FnMut(f64, f64) -> Option<f64>,
    B: FnMut((f64, f64), (f64, f64), &S, bool) -> (Option<CellBound>, Option<S>),
{
    let nx = resolution + 1;
    let dx = (viewport.x_max - viewport.x_min) / resolution as f64;
    let dy = (viewport.y_max - viewport.y_min) / resolution as f64;
    let below = matches!(
        relation,
        InequalityRelation::Less | InequalityRelation::LessOrEqual
    );
    // Negative inside the region, whichever way the relation points.
    let mut signed_at = move |x: f64, y: f64| {
        value_at(x, y)
            .filter(|v| v.is_finite())
            .map(|v| if below { v } else { -v })
    };
    let x_at = |ix: usize| viewport.x_min + ix as f64 * dx;
    let y_at = |iy: usize| viewport.y_min + iy as f64 * dy;
    // Corners are evaluated only where a live cell needs them.
    let state = classify_cells(resolution, root, &mut |(ix0, ix1, iy0, iy1), state, splits| {
        let (xa, xb) = (x_at(ix0), x_at(ix1));
        let (ya, yb) = (y_at(iy0), y_at(iy1));
        let (found, next) = bound((xa.min(xb), xa.max(xb)), (ya.min(yb), ya.max(yb)), state, splits);
        let Some(b) = found else {
            return (Verdict::Open, next);
        };
        if b.lo.is_nan() || b.hi.is_nan() {
            return (Verdict::Open, next);
        }
        // Empty: undefined everywhere. Otherwise every signed value is positive.
        if b.lo > b.hi || if below { b.lo > 0.0 } else { b.hi < 0.0 } {
            return (Verdict::Dead, None);
        }
        // Strictly negative signed values, all finite: every corner is inside.
        let inside = b.defined
            && if below {
                b.lo.is_finite() && b.hi < 0.0
            } else {
                b.hi.is_finite() && b.lo > 0.0
            };
        (if inside { Verdict::Inside } else { Verdict::Open }, next)
    });
    let live: Vec<bool> = state.iter().map(|&c| c == CELL_LIVE).collect();
    let mut needed = vec![false; nx * nx];
    for iy in 0..resolution {
        for ix in 0..resolution {
            if state[iy * resolution + ix] == CELL_LIVE {
                needed[iy * nx + ix] = true;
                needed[iy * nx + ix + 1] = true;
                needed[(iy + 1) * nx + ix] = true;
                needed[(iy + 1) * nx + ix + 1] = true;
            }
        }
    }
    let mut grid = Vec::with_capacity(nx * nx);
    for iy in 0..=resolution {
        for ix in 0..=resolution {
            grid.push(if needed[iy * nx + ix] {
                let p = Point { x: x_at(ix), y: y_at(iy) };
                signed_at(p.x, p.y).map(|v| (p, v))
            } else {
                None
            });
        }
    }
    // The fill's edge has to lie on the boundary the contour draws, which solves each
    // crossing as a root. Linear interpolation of the corner values would put it far
    // inside for flat functions: (x²+y²−1)³ is nearly zero across a whole cell next
    // to its root. Each grid edge (and cell diagonal) is solved once, so neighbouring
    // triangles share the exact same point and the fill has no cracks.
    let mut roots: std::collections::HashMap<(usize, usize), Point> = std::collections::HashMap::new();
    // A cell spans at most a few pixels (the refinement tiles size the grid to the screen),
    // so a hundredth of a cell puts the fill's edge well under a pixel from the root.
    let tolerance = 1e-2 * dx.abs().hypot(dy.abs());
    let mut crossing = |i: usize, j: usize, (a, va): (Point, f64), (b, vb): (Point, f64)| {
        *roots
            .entry((i.min(j), i.max(j)))
            .or_insert_with(|| edge_root(a, va, b, vb, tolerance, &mut signed_at))
    };
    let mut mesh = Vec::new();
    let corner = |ix: usize, iy: usize| Point {
        x: viewport.x_min + ix as f64 * dx,
        y: viewport.y_min + iy as f64 * dy,
    };
    let rectangle = |ix0: usize, ix1: usize, iy0: usize, iy1: usize, mesh: &mut Vec<[Point; 3]>| {
        let (a, b, c, d) = (
            corner(ix0, iy0),
            corner(ix1, iy0),
            corner(ix1, iy1),
            corner(ix0, iy1),
        );
        mesh.push([a, b, c]);
        mesh.push([a, c, d]);
    };
    let full = |ix: usize, iy: usize| {
        state[iy * resolution + ix] == CELL_INSIDE
            || live[iy * resolution + ix]
            && [(ix, iy), (ix + 1, iy), (ix + 1, iy + 1), (ix, iy + 1)]
            .iter()
            .all(|&(i, j)| grid[j * nx + i].is_some_and(|(_, v)| v < 0.0))
    };
    let mut open: Vec<(usize, usize, usize)> = Vec::new();
    for iy in 0..resolution {
        let mut runs = Vec::new();
        let mut ix = 0;
        while ix < resolution {
            if full(ix, iy) {
                let start = ix;
                while ix < resolution && full(ix, iy) {
                    ix += 1;
                }
                runs.push((start, ix));
            } else {
                ix += 1;
            }
        }
        let mut next_open = Vec::with_capacity(runs.len());
        for &(x0, x1) in &runs {
            match open.iter().position(|&(a, b, _)| a == x0 && b == x1) {
                Some(k) => next_open.push(open.swap_remove(k)),
                None => next_open.push((x0, x1, iy)),
            }
        }
        for (x0, x1, y0) in open.drain(..) {
            rectangle(x0, x1, y0, iy, &mut mesh);
        }
        open = next_open;
        for ix in 0..resolution {
            if full(ix, iy) || !live[iy * resolution + ix] {
                continue;
            }
            let (ia, ib, ic, id) = (
                iy * nx + ix,
                iy * nx + ix + 1,
                (iy + 1) * nx + ix + 1,
                (iy + 1) * nx + ix,
            );
            for triangle in [[ia, ib, ic], [ia, ic, id]] {
                let [Some(p), Some(q), Some(r)] = triangle.map(|k| grid[k]) else {
                    continue;
                };
                let polygon = clip_signed_triangle(
                    [(p, triangle[0]), (q, triangle[1]), (r, triangle[2])],
                    matches!(
                        relation,
                        InequalityRelation::Less | InequalityRelation::Greater
                    ),
                    &mut crossing,
                );
                for i in 1..polygon.len().saturating_sub(1) {
                    let [a, b, c] = [polygon[0], polygon[i], polygon[i + 1]];
                    if a.x == b.x && a.y == b.y
                        || a.x == c.x && a.y == c.y
                        || b.x == c.x && b.y == c.y
                    {
                        continue;
                    }
                    // Use cell units so the area test also works when the
                    // world coordinates are very large or very small.
                    let area = ((b.x - a.x) / dx) * ((c.y - a.y) / dy)
                        - ((b.y - a.y) / dy) * ((c.x - a.x) / dx);
                    if area.is_finite() && area != 0.0 {
                        mesh.push([a, b, c]);
                    }
                }
            }
        }
    }
    for (x0, x1, y0) in open {
        rectangle(x0, x1, y0, resolution, &mut mesh);
    }
    mesh
}

fn clip_signed_triangle(
    vertices: [((Point, f64), usize); 3],
    strict: bool,
    crossing: &mut impl FnMut(usize, usize, (Point, f64), (Point, f64)) -> Point,
) -> Vec<Point> {
    if strict && vertices.iter().all(|((_, value), _)| *value >= 0.0) {
        return Vec::new();
    }
    let mut output = Vec::with_capacity(4);
    for i in 0..3 {
        let (a, ia) = vertices[i];
        let (b, ib) = vertices[(i + 1) % 3];
        let a_inside = a.1 <= 0.0;
        let b_inside = b.1 <= 0.0;
        if a_inside {
            output.push(a.0);
        }
        if a_inside != b_inside {
            output.push(crossing(ia, ib, a, b));
        }
    }
    output
}

/// Where the signed value changes sign between `a` (value `va`) and `b`, to within
/// `tolerance`, in at most four evaluations. Illinois false position keeps the bracket
/// and converges quickly on smooth functions; the third step bisects, which also
/// handles step functions such as a region's ±1. A point where the function is undefined counts as outside,
/// so the fill stops at the edge of the domain.
fn edge_root(
    a: Point,
    va: f64,
    b: Point,
    vb: f64,
    tolerance: f64,
    value_at: &mut impl FnMut(f64, f64) -> Option<f64>,
) -> Point {
    let at = |t: f64| Point {
        x: a.x + t * (b.x - a.x),
        y: a.y + t * (b.y - a.y),
    };
    if va == 0.0 {
        return a;
    }
    if vb == 0.0 {
        return b;
    }
    let length = (b.x - a.x).hypot(b.y - a.y);
    let (mut lo, mut hi) = (0.0f64, 1.0f64);
    let (mut flo, mut fhi) = (va, vb);
    let (mut wlo, mut whi, mut side) = (va, vb, 0i8);
    // A few steps bring the bracket within a small part of the edge even where the
    // function is flat; interpolation inside it then lands on the boundary. Every
    // boundary edge pays for these, so they stay few.
    for iteration in 0..4 {
        if (hi - lo) * length <= tolerance {
            break;
        }
        let estimate = lo + (hi - lo) * (wlo / (wlo - whi));
        let t = if iteration == 2 || !estimate.is_finite() || estimate <= lo || estimate >= hi {
            0.5 * (lo + hi)
        } else {
            estimate
        };
        let p = at(t);
        let value = value_at(p.x, p.y).unwrap_or(f64::INFINITY);
        if value == 0.0 {
            return p;
        }
        if (value < 0.0) == (flo < 0.0) {
            lo = t;
            flo = value;
            wlo = value;
            whi = if side == 1 { whi * 0.5 } else { fhi };
            side = 1;
        } else {
            hi = t;
            fhi = value;
            whi = value;
            wlo = if side == -1 { wlo * 0.5 } else { flo };
            side = -1;
        }
    }
    // Within the final bracket, interpolate when both ends are finite.
    let t = if flo.is_finite() && fhi.is_finite() && flo != fhi {
        lo + (hi - lo) * (flo / (flo - fhi)).clamp(0.0, 1.0)
    } else {
        0.5 * (lo + hi)
    };
    at(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(mesh: &[[Point; 3]]) -> f64 {
        mesh.iter()
            .map(|[a, b, c]| ((b.x - a.x) * (c.y - a.y) - (c.x - a.x) * (b.y - a.y)).abs() / 2.0)
            .sum()
    }

    fn heart(x: f64, y: f64) -> Option<f64> {
        Some((x * x + y * y - 1.0).powi(3) - x * x * y.powi(3))
    }

    /// Area of the heart by a fine midpoint grid, independent of the mesher.
    fn heart_area() -> f64 {
        let (n, x0, x1, y0, y1) = (1500, -1.3, 1.3, -1.2, 1.4);
        let (hx, hy) = ((x1 - x0) / n as f64, (y1 - y0) / n as f64);
        let mut inside = 0usize;
        for i in 0..n {
            for j in 0..n {
                if heart(x0 + (i as f64 + 0.5) * hx, y0 + (j as f64 + 0.5) * hy).unwrap() < 0.0 {
                    inside += 1;
                }
            }
        }
        inside as f64 * hx * hy
    }

    #[test]
    fn a_coarse_fill_reaches_the_boundary_of_a_flat_function() {
        // (x²+y²−1)³ is nearly zero across whole cells next to its root, so a fill
        // interpolated linearly from the corners stops far inside. The fill must meet the
        // boundary the contour draws, whatever the grid.
        let truth = heart_area();
        for (resolution, half) in [(32, 5.0), (32, 2.6), (64, 5.0)] {
            let viewport = Viewport { x_min: -half, x_max: half, y_min: -half, y_max: half };
            let mesh = clipped_inequality_mesh(viewport, resolution, InequalityRelation::Less, heart);
            let error = (area(&mesh) - truth).abs() / truth;
            assert!(error < 0.02, "resolution {resolution} on ±{half}: area off by {:.1}%", error * 100.0);
            // `>` fills the complement, so the two meshes tile the viewport.
            let outside = clipped_inequality_mesh(viewport, resolution, InequalityRelation::Greater, heart);
            let total = area(&mesh) + area(&outside);
            assert!((total - 4.0 * half * half).abs() < 1e-9 * total, "fills overlap or leave gaps");
        }
    }

    #[test]
    fn a_step_function_region_fills_to_its_edge() {
        // ±1 values (a region's predicate) have no slope to interpolate: the edge is found
        // by bisection. Disc of radius 1.5 on a 20-cell grid.
        let viewport = Viewport { x_min: -2.0, x_max: 2.0, y_min: -2.0, y_max: 2.0 };
        let mesh = clipped_inequality_mesh(viewport, 20, InequalityRelation::Less, |x, y| {
            Some(if x * x + y * y < 2.25 { -1.0 } else { 1.0 })
        });
        let truth = std::f64::consts::PI * 2.25;
        assert!((area(&mesh) - truth).abs() / truth < 0.02, "area {}", area(&mesh));
    }
}
