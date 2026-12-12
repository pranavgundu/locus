use super::{
    HEIGHT_FIELD_GRID, MAX_TOTAL_POINTS, RestrictedExpression, SurfaceTriangle3d, Viewport,
    ColorField, eval_color, restricted_value, restricted_value_with,
};
use super::restrictions::FastRestricted;
use crate::expression::Context;
use crate::geometry::Sphere;
use crate::geometry::Vec3;
use crate::interaction::Color;
use std::collections::HashMap;

type Vertex = Option<(Vec3, Option<Vec3>)>;

/// A square lattice of `T` stored in 64x64 pages that exist only where something was written
/// (an unwritten page reads as `default`), so a lattice of 1800x1800 costs what it touches.
struct Paged<T: Copy> {
    default: T,
    pages_per_row: usize,
    pages: Vec<Vec<T>>,
}

impl<T: Copy> Paged<T> {
    const BITS: usize = 6;
    const SIDE: usize = 1 << Self::BITS;

    fn new(side: usize, default: T) -> Self {
        let pages_per_row = side.div_ceil(Self::SIDE).max(1);
        Self {
            default,
            pages_per_row,
            pages: vec![Vec::new(); pages_per_row * pages_per_row],
        }
    }

    fn get(&self, i: usize, j: usize) -> T {
        let page = &self.pages[(j >> Self::BITS) * self.pages_per_row + (i >> Self::BITS)];
        if page.is_empty() {
            self.default
        } else {
            page[((j & (Self::SIDE - 1)) << Self::BITS) | (i & (Self::SIDE - 1))]
        }
    }

    fn slot(&mut self, i: usize, j: usize) -> &mut T {
        let default = self.default;
        let page = &mut self.pages[(j >> Self::BITS) * self.pages_per_row + (i >> Self::BITS)];
        if page.is_empty() {
            *page = vec![default; Self::SIDE * Self::SIDE];
        }
        &mut page[((j & (Self::SIDE - 1)) << Self::BITS) | (i & (Self::SIDE - 1))]
    }

    fn set(&mut self, i: usize, j: usize, value: T) {
        *self.slot(i, j) = value;
    }

    /// Writes the `s` x `s` block at (i, j); `s` is a power of two and `i`, `j` multiples of it
    /// (at most one page), so the block lies in one page.
    fn fill_block(&mut self, i: usize, j: usize, s: usize, value: T) {
        debug_assert!(s <= Self::SIDE && i % s == 0 && j % s == 0);
        *self.slot(i, j) = value;
        let page = &mut self.pages[(j >> Self::BITS) * self.pages_per_row + (i >> Self::BITS)];
        let (pi, pj) = (i & (Self::SIDE - 1), j & (Self::SIDE - 1));
        for row in pj..pj + s {
            page[(row << Self::BITS) + pi..(row << Self::BITS) + pi + s].fill(value);
        }
    }
}

/// `fast` at many points at once. `columns[a][l]` is input `a` of point `l`; lane `l` is
/// `Some(value)` exactly when `FastRestricted::eval` of that point is `Ok(value)`: the
/// expression defined there and every restriction group satisfied.
pub(super) fn restricted_block(fast: &FastRestricted, columns: &[&[f64]]) -> Vec<Option<f64>> {
    let n = columns.first().map_or(0, |c| c.len());
    let mut value = vec![0.0; n];
    let mut defined = vec![false; n];
    let scalar = |l: usize| {
        let names = ["x", "y", "z"];
        let vars: Vec<(&str, f64)> = columns.iter().enumerate().map(|(a, c)| (names[a], c[l])).collect();
        fast.eval(&vars).ok()
    };
    if columns.len() > 3
        || fast.inferred_y
        || !fast.expression.eval_block(columns, &mut value, &mut defined)
    {
        return (0..n).map(scalar).collect();
    }
    let mut scratch = vec![0.0; n];
    let mut holds = vec![false; n];
    let mut any = vec![false; n];
    for group in &fast.restrictions {
        any.fill(false);
        for condition in group {
            if !condition.eval_block(columns, &mut scratch, &mut holds) {
                return (0..n).map(scalar).collect();
            }
            for l in 0..n {
                any[l] |= holds[l] && scratch[l] != 0.0;
            }
        }
        for l in 0..n {
            defined[l] &= any[l];
        }
    }
    (0..n).map(|l| (defined[l] && value[l].is_finite()).then_some(value[l])).collect()
}

/// Mesh of z = f(x, y) as a height field. Like the 2D sampler it starts from a coarse uniform grid
/// and refines adaptively: a cell is split (quadtree, up to `HEIGHT_FIELD_DEPTH` times) wherever
/// the surface bends away from its bilinear interpolation, so oscillating surfaces such as
/// sin(xy) stay smooth without paying for fine cells on flat regions. The tree is balanced to a
/// 2:1 ratio and cells next to a finer neighbour include its edge midpoint, so the mesh has no
/// cracks. Every vertex lies exactly on the surface and carries the normal (-f_x, -f_y, 1).
pub(super) fn height_surface(
    field: &RestrictedExpression,
    viewport: Viewport,
    context: &mut Context,
) -> Result<Vec<SurfaceTriangle3d>, String> {
    // Five halvings below the base grid reach detail ~1/1800 of the cube, finer than a pixel.
    const DEPTH: u32 = 5;
    const MAX_LEAVES: usize = 60_000;
    // The 3D view is a cube, so a fixed fraction of its side is a fixed size on screen: about half a
    // pixel across a cube drawn 500 px wide. Cells flatter than that gain nothing visible by
    // splitting (shading uses the exact normals below, not the facets).
    let tolerance = 1e-3
        * (viewport.x_max - viewport.x_min)
            .abs()
            .max((viewport.y_max - viewport.y_min).abs());
    let domain = [
        (viewport.x_min, viewport.x_max),
        (viewport.y_min, viewport.y_max),
    ];
    let fast = field.fast_for(&[("x", 0.0), ("y", 0.0)], false, context);
    let mut sampling_domain = domain;
    if let Some(fast) = fast.filter(|fast| !fast.restrictions.is_empty()) {
        // Trim only slabs that the restriction programs prove are empty.
        // Bracketing independently along each axis keeps even a strip much
        // narrower than the finest grid cell inside the new sampling box.
        let possible = |bounds: &[(f64, f64); 2]| {
            fast.restrictions.iter().all(|group| {
                group.iter().any(|condition| {
                    condition.bound(bounds).is_none_or(|range| {
                        // Boolean bounds are widened slightly by the interval API.
                        // A true condition must still be able to reach 1.
                        !range.is_empty() && range.hi >= 1.0
                    })
                })
            })
        };
        if !possible(&sampling_domain) {
            return Ok(Vec::new());
        }
        for axis in 0..2 {
            for upper in [false, true] {
                let (mut lo, mut hi) = sampling_domain[axis];
                for _ in 0..f64::MANTISSA_DIGITS {
                    let mid = lo.midpoint(hi);
                    if mid <= lo || mid >= hi {
                        break;
                    }
                    let mut slab = sampling_domain;
                    if upper {
                        slab[axis].0 = mid;
                    } else {
                        slab[axis].1 = mid;
                    }
                    let inside = possible(&slab);
                    if inside == upper {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                if upper {
                    sampling_domain[axis].1 = hi;
                } else {
                    sampling_domain[axis].0 = lo;
                }
            }
        }
    }
    let [(x_min, x_max), (y_min, y_max)] = sampling_domain;
    // Smooth fields with a finite enclosure over the entire box do not need
    // a separate interval query for every cell.
    let unbounded = |bounds: &[(f64, f64)]| {
        fast.and_then(|fast| fast.expression.bound(bounds))
            .is_some_and(|range| {
                !range.is_empty() && (!range.lo.is_finite() || !range.hi.is_finite())
            })
    };
    let check_cells = unbounded(&sampling_domain);
    let base = HEIGHT_FIELD_GRID;
    let unit = 1usize << DEPTH;
    let fine = base * unit;
    let dx = (x_max - x_min) / fine as f64;
    let dy = (y_max - y_min) / fine as f64;
    let x_at = |i: usize| (x_min + i as f64 * dx).min(x_max);
    let y_at = |j: usize| (y_min + j as f64 * dy).min(y_max);
    let bridges_pole =
        |i, j, s| check_cells && unbounded(&[(x_at(i), x_at(i + s)), (y_at(j), y_at(j + s))]);
    let finite = |z: Option<f64>| z.filter(|z| z.is_finite() && z.abs() < 1e9);
    let mut evaluate = |x: f64, y: f64| {
        let vars = [("x", x), ("y", y)];
        finite(match fast {
            Some(fast) => fast.eval(&vars).ok(),
            None => restricted_value(field, &vars, context, false),
        })
    };
    let (hx, hy) = (dx.abs() * unit as f64 * 0.25, dy.abs() * unit as f64 * 0.25);
    // Vertex and normal at one grid point; the normal is a central difference.
    let make_vertex = |i: usize, j: usize, eval: &mut dyn FnMut(f64, f64) -> Option<f64>| -> Vertex {
        let x = x_at(i);
        let y = y_at(j);
        eval(x, y).map(|z| {
            let normal = (|| {
                let fx = (eval(x + hx, y)? - eval(x - hx, y)?) / (2.0 * hx);
                let fy = (eval(x, y + hy)? - eval(x, y - hy)?) / (2.0 * hy);
                let n = Vec3 {
                    x: -fx,
                    y: -fy,
                    z: 1.0,
                };
                let length = n.norm();
                (n.is_finite() && length > 0.0).then(|| n * (1.0 / length))
            })();
            (Vec3 { x, y, z }, normal)
        })
    };
    // Vertices live in per-level lattices (level L holds points whose coordinates are multiples
    // of 2^L), paged so only the touched part of each exists; a cell holds 0 until computed,
    // else 1 + an index into `store`.
    let mut grids: Vec<Paged<u32>> = (0..=DEPTH as usize)
        .map(|level| Paged::new((fine >> level) + 1, 0))
        .collect();
    let mut store: Vec<Vertex> = Vec::new();
    let slot = |i: usize, j: usize| -> (usize, usize, usize) {
        let level = ((i | j).trailing_zeros() as usize).min(DEPTH as usize);
        (level, i >> level, j >> level)
    };
    // The vertices of `coords` (centre and normal probes), with every probe of every vertex
    // evaluated in one block: columns of x and y for the centre, x +- hx and y +- hy.
    let block_vertices = |fast: &FastRestricted, coords: &[(usize, usize)]| -> Vec<Vertex> {
        let m = coords.len();
        let mut xs = Vec::with_capacity(5 * m);
        let mut ys = Vec::with_capacity(5 * m);
        for probe in 0..5 {
            for &(i, j) in coords {
                let (x, y) = (x_at(i), y_at(j));
                let (px, py) = match probe {
                    0 => (x, y),
                    1 => (x + hx, y),
                    2 => (x - hx, y),
                    3 => (x, y + hy),
                    _ => (x, y - hy),
                };
                xs.push(px);
                ys.push(py);
            }
        }
        let z = restricted_block(fast, &[&xs, &ys]);
        let at = |probe: usize, c: usize| finite(z[probe * m + c]);
        (0..m)
            .map(|c| {
                let (x, y) = (xs[c], ys[c]);
                at(0, c).map(|z| {
                    let normal = (|| {
                        let fx = (at(1, c)? - at(2, c)?) / (2.0 * hx);
                        let fy = (at(3, c)? - at(4, c)?) / (2.0 * hy);
                        let n = Vec3 {
                            x: -fx,
                            y: -fy,
                            z: 1.0,
                        };
                        let length = n.norm();
                        (n.is_finite() && length > 0.0).then(|| n * (1.0 / length))
                    })();
                    (Vec3 { x, y, z }, normal)
                })
            })
            .collect()
    };
    // Evaluates every listed vertex that is not known yet, together (in parallel on native
    // targets when the fast program needs no scratch context).
    let ensure = |coords: &mut Vec<(usize, usize)>,
                      grids: &mut Vec<Paged<u32>>,
                      store: &mut Vec<Vertex>,
                      evaluate: &mut dyn FnMut(f64, f64) -> Option<f64>| {
        coords.sort_unstable();
        coords.dedup();
        coords.retain(|&(i, j)| {
            let (level, a, b) = slot(i, j);
            grids[level].get(a, b) == 0
        });
        if coords.is_empty() {
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        let computed: Vec<Vertex> = if let Some(fast) = fast {
            if coords.len() >= 256 && rayon::current_num_threads() > 1 {
                use rayon::prelude::*;
                coords
                    .par_chunks(128)
                    .flat_map_iter(|chunk| block_vertices(fast, chunk))
                    .collect()
            } else {
                block_vertices(fast, coords)
            }
        } else {
            coords.iter().map(|&(i, j)| make_vertex(i, j, evaluate)).collect()
        };
        #[cfg(target_arch = "wasm32")]
        let computed: Vec<Vertex> = match fast {
            Some(fast) => block_vertices(fast, coords),
            None => coords.iter().map(|&(i, j)| make_vertex(i, j, evaluate)).collect(),
        };
        for (&(i, j), v) in coords.iter().zip(computed) {
            let (level, a, b) = slot(i, j);
            store.push(v);
            grids[level].set(a, b, store.len() as u32);
        }
        coords.clear();
    };
    let get = |grids: &[Paged<u32>], store: &[Vertex], i: usize, j: usize| -> Vertex {
        let (level, a, b) = slot(i, j);
        store[grids[level].get(a, b) as usize - 1]
    };
    let mut pending: Vec<(usize, usize)> = Vec::new();
    // Leaves are (origin i, origin j, size) in finest-grid units.
    let mut leaves: Vec<(usize, usize, usize)> = (0..base)
        .flat_map(|j| (0..base).map(move |i| (i * unit, j * unit, unit)))
        .collect();
    for level in 0..DEPTH {
        let s = unit >> level;
        let h = s / 2;
        // Corners first; the five probes of a cell are only needed where all four are defined.
        let candidates: Vec<(usize, usize)> = leaves
            .iter()
            .filter(|&&(_, _, size)| size == s)
            .map(|&(i, j, _)| (i, j))
            .filter(|&(i, j)| !bridges_pole(i, j, s))
            .collect();
        for &(i, j) in &candidates {
            pending.extend([(i, j), (i + s, j), (i + s, j + s), (i, j + s)]);
        }
        ensure(&mut pending, &mut grids, &mut store, &mut evaluate);
        for &(i, j) in &candidates {
            if [(i, j), (i + s, j), (i + s, j + s), (i, j + s)]
                .iter()
                .all(|&(a, b)| get(&grids, &store, a, b).is_some())
            {
                pending.extend([
                    (i + h, j + h),
                    (i + h, j),
                    (i + s, j + h),
                    (i + h, j + s),
                    (i, j + h),
                ]);
            }
        }
        ensure(&mut pending, &mut grids, &mut store, &mut evaluate);
        // A cell needs splitting when its centre or edge midpoints leave the bilinear
        // interpolation of its corners, or when it straddles the edge of the function's domain.
        let needs_split = |i: usize, j: usize| -> bool {
            if bridges_pole(i, j, s) {
                return true;
            }
            let corners = [
                get(&grids, &store, i, j),
                get(&grids, &store, i + s, j),
                get(&grids, &store, i + s, j + s),
                get(&grids, &store, i, j + s),
            ];
            let defined = corners.iter().filter(|c| c.is_some()).count();
            if defined == 0 {
                return false;
            }
            if defined < 4 {
                return true;
            }
            let z = corners.map(|c| c.unwrap().0.z);
            let probes = [
                (i + h, j + h, (z[0] + z[1] + z[2] + z[3]) / 4.0),
                (i + h, j, (z[0] + z[1]) / 2.0),
                (i + s, j + h, (z[1] + z[2]) / 2.0),
                (i + h, j + s, (z[2] + z[3]) / 2.0),
                (i, j + h, (z[3] + z[0]) / 2.0),
            ];
            probes
                .iter()
                .any(|&(pi, pj, expected)| match get(&grids, &store, pi, pj) {
                    Some((p, _)) => (p.z - expected).abs() > tolerance,
                    None => true,
                })
        };
        let mut next = Vec::with_capacity(leaves.len());
        for &(i, j, size) in &leaves {
            if size == s && next.len() + leaves.len() < MAX_LEAVES && needs_split(i, j) {
                next.extend([(i, j, h), (i + h, j, h), (i, j + h, h), (i + h, j + h, h)]);
            } else {
                next.push((i, j, size));
            }
        }
        leaves = next;
    }
    // Balance to 2:1 so a side meets at most one finer neighbour. `sizes` is filled once and
    // updated only for the cells split in a pass (each pass reads the sizes from its start).
    // A cell absent from `sizes` belongs to a leaf of the full base size.
    let mut sizes = Paged::new(fine, unit as u8);
    for &(i, j, s) in &leaves {
        if s != unit {
            sizes.fill_block(i, j, s, s as u8);
        }
    }
    loop {
        let size_at = |i: isize, j: isize| -> usize {
            if i < 0 || j < 0 || i >= fine as isize || j >= fine as isize {
                usize::MAX
            } else {
                sizes.get(i as usize, j as usize) as usize
            }
        };
        let mut next = Vec::with_capacity(leaves.len());
        let mut split: Vec<(usize, usize, usize)> = Vec::new();
        for &(i, j, s) in &leaves {
            let (i0, j0, s0) = (i as isize, j as isize, s as isize);
            let too_fine = s > 1
                && (0..s0).any(|t| {
                    [
                        size_at(i0 - 1, j0 + t),
                        size_at(i0 + s0, j0 + t),
                        size_at(i0 + t, j0 - 1),
                        size_at(i0 + t, j0 + s0),
                    ]
                    .iter()
                    .any(|&n| n < s / 2)
                });
            if too_fine {
                let h = s / 2;
                next.extend([(i, j, h), (i + h, j, h), (i, j + h, h), (i + h, j + h, h)]);
                split.push((i, j, s));
            } else {
                next.push((i, j, s));
            }
        }
        leaves = next;
        if split.is_empty() {
            break;
        }
        for (i, j, s) in split {
            sizes.fill_block(i, j, s, (s / 2) as u8);
        }
    }
    drop(sizes);
    // The vertices that exist on cell corners tell which cell sides are shared with finer cells.
    let mut corner_set = Paged::new(fine + 1, false);
    for &(i, j, s) in &leaves {
        for (a, b) in [(i, j), (i + s, j), (i + s, j + s), (i, j + s)] {
            corner_set.set(a, b, true);
        }
    }
    // Each leaf's outline (corners plus midpoints shared with finer neighbours); `None` for a
    // leaf over a pole. Every vertex the outline needs is evaluated together first.
    type Ring = ([(usize, usize); 8], usize);
    let rings: Vec<Option<Ring>> = leaves
        .iter()
        .map(|&(i, j, s)| {
            if bridges_pole(i, j, s) {
                return None;
            }
            let h = s / 2;
            let mut ring = [(0usize, 0usize); 8];
            let mut len = 0;
            let sides = [
                ((i, j), (i + s, j)),
                ((i + s, j), (i + s, j + s)),
                ((i + s, j + s), (i, j + s)),
                ((i, j + s), (i, j)),
            ];
            for (a, b) in sides {
                ring[len] = a;
                len += 1;
                let mid = ((a.0 + b.0) / 2, (a.1 + b.1) / 2);
                if h > 0 && corner_set.get(mid.0, mid.1) {
                    ring[len] = mid;
                    len += 1;
                }
            }
            Some((ring, len))
        })
        .collect();
    for (&(i, j, s), ring) in leaves.iter().zip(&rings) {
        if let Some((ring, len)) = ring {
            pending.extend_from_slice(&ring[..*len]);
            if *len > 4 {
                pending.push((i + s / 2, j + s / 2));
            }
        }
    }
    ensure(&mut pending, &mut grids, &mut store, &mut evaluate);
    let mut output = Vec::with_capacity(leaves.len() * 2);
    let mut emit = |p: Vertex, q: Vertex, r: Vertex| {
        let (Some(p), Some(q), Some(r)) = (p, q, r) else {
            return;
        };
        let normals = match (p.1, q.1, r.1) {
            (Some(np), Some(nq), Some(nr)) => Some([np, nq, nr]),
            _ => None,
        };
        output.push(SurfaceTriangle3d {
            vertices: [p.0, q.0, r.0],
            colors: None,
            normals,
        });
    };
    for (&(i, j, s), ring) in leaves.iter().zip(&rings) {
        let Some((ring, len)) = ring else {
            continue;
        };
        let h = s / 2;
        let vertex = |i: usize, j: usize| get(&grids, &store, i, j);
        if *len == 4 {
            let (a, b, c, d) = (
                vertex(i, j),
                vertex(i + s, j),
                vertex(i + s, j + s),
                vertex(i, j + s),
            );
            emit(a, b, c);
            emit(a, c, d);
        } else {
            let centre = vertex(i + h, j + h);
            for k in 0..*len {
                let (p, q) = (ring[k], ring[(k + 1) % len]);
                emit(centre, vertex(p.0, p.1), vertex(q.0, q.1));
            }
        }
    }
    if output.len() >= MAX_TOTAL_POINTS / 2 {
        return Err("surface mesh exceeds its triangle budget".into());
    }
    Ok(output)
}

pub(super) fn implicit_surface(
    field: &RestrictedExpression,
    color: Option<&ColorField>,
    viewport: Viewport,
    z_range: (f64, f64),
    resolution: usize,
    context: &mut Context,
) -> Result<Vec<SurfaceTriangle3d>, String> {
    implicit_surface_with(field, color, viewport, z_range, resolution, context, true)
}

/// `prune` off keeps every cell (the dense path the pruned one must reproduce).
fn implicit_surface_with(
    field: &RestrictedExpression,
    color: Option<&ColorField>,
    viewport: Viewport,
    z_range: (f64, f64),
    resolution: usize,
    context: &mut Context,
    prune: bool,
) -> Result<Vec<SurfaceTriangle3d>, String> {
    let n = resolution;
    let side = n + 1;
    let dx = (viewport.x_max - viewport.x_min) / n as f64;
    let dy = (viewport.y_max - viewport.y_min) / n as f64;
    let dz = (z_range.1 - z_range.0) / n as f64;
    let fast = field.fast_for(&[("x", 0.0), ("y", 0.0), ("z", 0.0)], false, context);
    let index = |i: usize, j: usize, k: usize| (k * side + j) * side + i;
    let point_at = |i: usize, j: usize, k: usize| Vec3 {
        x: viewport.x_min + i as f64 * dx,
        y: viewport.y_min + j as f64 * dy,
        z: z_range.0 + k as f64 * dz,
    };
    // A cell whose interval enclosure excludes zero has the same sign at all its corners, so it
    // can produce no crossing: drop it without evaluating anything. Where the enclosure is
    // missing, unbounded or empty, or the field jumps, every cell stays active (the dense path).
    let mut active = vec![true; n * n * n];
    if let Some(fast) = fast.filter(|fast| prune && !fast.has_jumps) {
        active.fill(false);
        let mut stack = vec![([0usize; 3], [n; 3])];
        while let Some((lo, hi)) = stack.pop() {
            let (a, b) = (point_at(lo[0], lo[1], lo[2]), point_at(hi[0], hi[1], hi[2]));
            let excluded = fast
                .expression
                .bound(&[(a.x, b.x), (a.y, b.y), (a.z, b.z)])
                .is_some_and(|r| !r.is_empty() && (r.lo > 0.0 || r.hi < 0.0));
            if excluded {
                continue;
            }
            let widest = (0..3).max_by_key(|&axis| hi[axis] - lo[axis]).unwrap();
            if hi[widest] - lo[widest] <= 1 {
                active[(lo[2] * n + lo[1]) * n + lo[0]] = true;
                continue;
            }
            let mid = (lo[widest] + hi[widest]) / 2;
            let (mut left, mut right) = ((lo, hi), (lo, hi));
            left.1[widest] = mid;
            right.0[widest] = mid;
            stack.push(right);
            stack.push(left);
        }
    }
    // Corner values, only where an active cell needs them.
    let mut needed = vec![false; side * side * side];
    for k in 0..n {
        for j in 0..n {
            for i in 0..n {
                if active[(k * n + j) * n + i] {
                    for dk in 0..2 {
                        for dj in 0..2 {
                            for di in 0..2 {
                                needed[index(i + di, j + dj, k + dk)] = true;
                            }
                        }
                    }
                }
            }
        }
    }
    let mut values: Vec<Option<f64>> = vec![None; side * side * side];
    let wanted: Vec<usize> = (0..needed.len()).filter(|&at| needed[at]).collect();
    drop(needed);
    let corner = |at: usize| point_at(at % side, (at / side) % side, at / (side * side));
    // The fast program over a run of lattice points (ascending, so a run is a few z-slabs):
    // one block evaluation per run instead of one scalar evaluation per point.
    let corner_block = |fast: &FastRestricted, run: &[usize]| -> Vec<Option<f64>> {
        let (mut xs, mut ys, mut zs) = (
            Vec::with_capacity(run.len()),
            Vec::with_capacity(run.len()),
            Vec::with_capacity(run.len()),
        );
        for &at in run {
            let p = corner(at);
            xs.push(p.x);
            ys.push(p.y);
            zs.push(p.z);
        }
        restricted_block(fast, &[&xs, &ys, &zs])
    };
    const RUN: usize = 1024;
    if let Some(fast) = fast {
        #[cfg(not(target_arch = "wasm32"))]
        let computed: Vec<Option<f64>> =
            if wanted.len() >= 2048 && rayon::current_num_threads() > 1 {
                use rayon::prelude::*;
                wanted
                    .par_chunks(RUN)
                    .flat_map_iter(|run| corner_block(fast, run))
                    .collect()
            } else {
                wanted.chunks(RUN).flat_map(|run| corner_block(fast, run)).collect()
            };
        #[cfg(target_arch = "wasm32")]
        let computed: Vec<Option<f64>> =
            wanted.chunks(RUN).flat_map(|run| corner_block(fast, run)).collect();
        for (&at, value) in wanted.iter().zip(computed) {
            values[at] = value;
        }
    } else {
        for &at in &wanted {
            let p = corner(at);
            values[at] = restricted_value_with(
                field,
                None,
                &[("x", p.x), ("y", p.y), ("z", p.z)],
                context,
                false,
            );
        }
    }
    drop(wanted);
    const CUBE: [[usize; 3]; 8] = [
        [0, 0, 0],
        [1, 0, 0],
        [1, 1, 0],
        [0, 1, 0],
        [0, 0, 1],
        [1, 0, 1],
        [1, 1, 1],
        [0, 1, 1],
    ];
    const TETRAHEDRA: [[usize; 4]; 6] = [
        [0, 5, 1, 6],
        [0, 1, 2, 6],
        [0, 2, 3, 6],
        [0, 3, 7, 6],
        [0, 7, 4, 6],
        [0, 4, 5, 6],
    ];
    const EDGES: [(usize, usize); 6] = [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)];
    type Crossings = HashMap<(usize, usize), (Vec3, Option<Vec3>)>;
    type ColorFn<'a> = &'a mut dyn FnMut([Vec3; 3]) -> Result<Option<[Color; 3]>, String>;
    // The surface is the zero set of the field, so its normal is the field's gradient.
    let h = dx.abs().min(dy.abs()).min(dz.abs()) * 0.25;
    // Meshes one layer of cells. Both tetrahedra on either side of an edge must produce the very
    // same vertex, so each crossing is solved once, keyed by its endpoints, and shared.
    let mesh_layer = |k: usize,
                      crossings: &mut Crossings,
                      output: &mut Vec<SurfaceTriangle3d>,
                      evaluate: &mut dyn FnMut(Vec3) -> Option<f64>,
                      mut color: Option<ColorFn>|
     -> Result<(), String> {
        let mut intersections: Vec<(Vec3, Option<Vec3>)> = Vec::with_capacity(4);
        for j in 0..n {
            for i in 0..n {
                if !active[(k * n + j) * n + i] {
                    continue;
                }
                let corner_indices =
                    CUBE.map(|offset| index(i + offset[0], j + offset[1], k + offset[2]));
                if corner_indices
                    .iter()
                    .any(|corner| values[*corner].is_none())
                {
                    continue;
                }
                for tetra in TETRAHEDRA {
                    intersections.clear();
                    for (a, b) in EDGES {
                        let (ia, ib) = (corner_indices[tetra[a]], corner_indices[tetra[b]]);
                        let (ia, ib) = if ia < ib { (ia, ib) } else { (ib, ia) };
                        let (va, vb) = (values[ia].unwrap(), values[ib].unwrap());
                        if (va < 0.0) == (vb < 0.0) {
                            continue;
                        }
                        let (point, normal) = *crossings.entry((ia, ib)).or_insert_with(|| {
                            let (mut pa, mut pb, mut fa, mut fb) = (corner(ia), corner(ib), va, vb);
                            let mut point = pa + (pb - pa) * (fa / (fa - fb));
                            // Linear interpolation leaves a vertex off a curved surface. Narrow
                            // the bracket with the Illinois variant of false position until the
                            // vertex sits on it.
                            let mut moved = 0i8;
                            for _ in 0..60 {
                                let Some(f) = evaluate(point) else {
                                    break;
                                };
                                if f == 0.0 {
                                    break;
                                }
                                if (f < 0.0) == (fa < 0.0) {
                                    pa = point;
                                    fa = f;
                                    if moved == -1 {
                                        fb *= 0.5;
                                    }
                                    moved = -1;
                                } else {
                                    pb = point;
                                    fb = f;
                                    if moved == 1 {
                                        fa *= 0.5;
                                    }
                                    moved = 1;
                                }
                                if (pb - pa).norm() < 1e-9 * h {
                                    break;
                                }
                                point = pa + (pb - pa) * (fa / (fa - fb));
                            }
                            let mut slope = |axis: Vec3| {
                                let hi = evaluate(point + axis * h)?;
                                let lo = evaluate(point - axis * h)?;
                                Some((hi - lo) / (2.0 * h))
                            };
                            let gradient = (|| {
                                let g = Vec3 {
                                    x: slope(Vec3 {
                                        x: 1.0,
                                        y: 0.0,
                                        z: 0.0,
                                    })?,
                                    y: slope(Vec3 {
                                        x: 0.0,
                                        y: 1.0,
                                        z: 0.0,
                                    })?,
                                    z: slope(Vec3 {
                                        x: 0.0,
                                        y: 0.0,
                                        z: 1.0,
                                    })?,
                                };
                                // At a cusp (the tip of a cone) the gradient vanishes and has no direction.
                                let length = g.norm();
                                (g.is_finite() && length > 1e-9).then(|| g * (1.0 / length))
                            })();
                            (point, gradient)
                        });
                        if point.is_finite()
                            && !intersections.iter().any(|p| p.0.distance(point) < 1e-12)
                        {
                            intersections.push((point, normal));
                        }
                    }
                    if intersections.len() < 3 {
                        continue;
                    }
                    sort_surface_polygon(&mut intersections);
                    for tri in 1..intersections.len() - 1 {
                        let corners =
                            [intersections[0], intersections[tri], intersections[tri + 1]];
                        let vertices = corners.map(|c| c.0);
                        let normals = match corners.map(|c| c.1) {
                            [Some(a), Some(b), Some(c)] => Some([a, b, c]),
                            _ => None,
                        };
                        let colors = match color.as_mut() {
                            Some(color) => color(vertices)?,
                            None => None,
                        };
                        if output.len() >= MAX_TOTAL_POINTS / 2 {
                            return Err("implicit surface mesh exceeds its triangle budget".into());
                        }
                        output.push(SurfaceTriangle3d {
                            vertices,
                            colors,
                            normals,
                        });
                    }
                }
            }
        }
        Ok(())
    };
    #[cfg(not(target_arch = "wasm32"))]
    if let (Some(fast), None, true) = (
        fast,
        color,
        n >= 8 && rayon::current_num_threads() > 1,
    ) {
        use rayon::prelude::*;
        // Layers are independent: a crossing on a shared plane is solved identically by both
        // neighbours, so per-layer caches give the very same mesh. Joined in layer order.
        let layers: Vec<Result<Vec<SurfaceTriangle3d>, String>> = (0..n)
            .into_par_iter()
            .map(|k| {
                let mut output = Vec::new();
                let mut evaluate = |p: Vec3| fast.eval(&[("x", p.x), ("y", p.y), ("z", p.z)]).ok();
                mesh_layer(k, &mut Crossings::new(), &mut output, &mut evaluate, None)?;
                Ok(output)
            })
            .collect();
        let mut output = Vec::new();
        for layer in layers {
            output.extend(layer?);
            if output.len() > MAX_TOTAL_POINTS / 2 {
                return Err("implicit surface mesh exceeds its triangle budget".into());
            }
        }
        return Ok(output);
    }
    let mut output = Vec::new();
    let mut crossings = Crossings::new();
    let mut color_evaluations = 0usize;
    let budget = 36 * n * n * n;
    for k in 0..n {
        // Context is shared between the field and the color field, so both closures borrow it
        // one after the other through this cell.
        let context = std::cell::RefCell::new(&mut *context);
        let mut evaluate = |p: Vec3| {
            restricted_value_with(
                field,
                fast,
                &[("x", p.x), ("y", p.y), ("z", p.z)],
                &mut context.borrow_mut(),
                false,
            )
        };
        let mut paint = |vertices: [Vec3; 3]| -> Result<Option<[Color; 3]>, String> {
            let Some(color) = color else {
                return Ok(None);
            };
            color_evaluations += 3;
            if color_evaluations > budget {
                return Err("implicit surface color evaluation budget exceeded".into());
            }
            let colors = vertices.map(|p| {
                eval_color(
                    color,
                    &[("x", p.x), ("y", p.y), ("z", p.z)],
                    &mut context.borrow_mut(),
                )
                .ok()
            });
            Ok(match colors {
                [Some(a), Some(b), Some(c)] => Some([a, b, c]),
                _ => None,
            })
        };
        mesh_layer(k, &mut crossings, &mut output, &mut evaluate, Some(&mut paint))?;
    }
    Ok(output)
}

pub(super) fn sphere_mesh(
    sphere: Sphere,
    color: Option<&ColorField>,
    resolution: usize,
    base_context: &Context,
) -> Result<Vec<SurfaceTriangle3d>, String> {
    if !sphere.center.is_finite() || !sphere.radius.is_finite() || sphere.radius < 0.0 {
        return Err("sphere must have finite center and nonnegative radius".into());
    }
    let longitude_count = resolution;
    let latitude_count = (resolution / 2).max(2);
    let side = longitude_count + 1;
    let mut grid = vec![Vec3::default(); (latitude_count + 1) * side];
    for j in 0..=latitude_count {
        let latitude =
            -std::f64::consts::FRAC_PI_2 + std::f64::consts::PI * j as f64 / latitude_count as f64;
        for i in 0..=longitude_count {
            let longitude = std::f64::consts::TAU * i as f64 / longitude_count as f64;
            let point = Vec3 {
                x: sphere.center.x + sphere.radius * latitude.cos() * longitude.cos(),
                y: sphere.center.y + sphere.radius * latitude.cos() * longitude.sin(),
                z: sphere.center.z + sphere.radius * latitude.sin(),
            };
            if !point.is_finite() {
                return Err("sphere mesh produced non-finite coordinates".into());
            }
            grid[j * side + i] = point;
        }
    }
    let mut output = Vec::new();
    let mut color_context = base_context.clone();
    for j in 0..latitude_count {
        for i in 0..longitude_count {
            let (a, b, c, d) = (
                grid[j * side + i],
                grid[j * side + i + 1],
                grid[(j + 1) * side + i + 1],
                grid[(j + 1) * side + i],
            );
            for vertices in [[a, b, c], [a, c, d]] {
                let normal = (vertices[1] - vertices[0]).cross(vertices[2] - vertices[0]);
                if !normal.is_finite() {
                    return Err("sphere mesh produced non-finite triangle geometry".into());
                }
                if normal.norm() <= f64::EPSILON {
                    continue;
                }
                let colors = color.map(|color| {
                    vertices.map(|point| {
                        eval_color(
                            color,
                            &[("x", point.x), ("y", point.y), ("z", point.z)],
                            &mut color_context,
                        )
                        .ok()
                    })
                });
                let colors = colors.and_then(|colors| match colors {
                    [Some(a), Some(b), Some(c)] => Some([a, b, c]),
                    _ => None,
                });
                if output.len() >= MAX_TOTAL_POINTS / 2 {
                    return Err("sphere mesh exceeds its triangle budget".into());
                }
                output.push(SurfaceTriangle3d {
                    vertices,
                    colors,
                    normals: None,
                });
            }
        }
    }
    Ok(output)
}

fn sort_surface_polygon(points: &mut [(Vec3, Option<Vec3>)]) {
    if points.len() < 4 {
        return;
    }
    let center = points
        .iter()
        .map(|p| p.0)
        .fold(Vec3::default(), |sum, point| Vec3 {
            x: sum.x + point.x,
            y: sum.y + point.y,
            z: sum.z + point.z,
        });
    let center = Vec3 {
        x: center.x / points.len() as f64,
        y: center.y / points.len() as f64,
        z: center.z / points.len() as f64,
    };
    let normal = (points[1].0 - points[0].0).cross(points[2].0 - points[0].0);
    let axis = points[0].0 - center;
    let other = normal.cross(axis);
    points.sort_by(|a, b| {
        let aa = (a.0 - center).dot(other).atan2((a.0 - center).dot(axis));
        let bb = (b.0 - center).dot(other).atan2((b.0 - center).dot(axis));
        aa.total_cmp(&bb)
    });
}

/// The parts of a mesh inside a region. A triangle that crosses the region's
/// edge is cut there: each crossing is found by bisection along the triangle's
/// edge, and colors and normals are interpolated to it.
pub(super) fn clip_to_region(
    triangles: Vec<SurfaceTriangle3d>,
    mut inside: impl FnMut(Vec3) -> bool,
) -> Vec<SurfaceTriangle3d> {
    type Corner = (Vec3, Option<crate::interaction::Color>, Option<Vec3>);
    let mix = |a: &Corner, b: &Corner, t: f64| -> Corner {
        let color = match (a.1, b.1) {
            (Some(p), Some(q)) => Some(crate::interaction::Color {
                r: p.r + (q.r - p.r) * t,
                g: p.g + (q.g - p.g) * t,
                b: p.b + (q.b - p.b) * t,
                a: p.a + (q.a - p.a) * t,
            }),
            _ => None,
        };
        let normal = match (a.2, b.2) {
            (Some(p), Some(q)) => {
                let n = p + (q - p) * t;
                let length = n.norm();
                (length > 0.0).then(|| n * (1.0 / length))
            }
            _ => None,
        };
        (a.0 + (b.0 - a.0) * t, color, normal)
    };
    let mut out = Vec::with_capacity(triangles.len());
    for triangle in triangles {
        let held = triangle.vertices.map(&mut inside);
        if held.iter().all(|h| *h) {
            out.push(triangle);
            continue;
        }
        if !held.iter().any(|h| *h) {
            continue;
        }
        let corners: [Corner; 3] = std::array::from_fn(|i| {
            (
                triangle.vertices[i],
                triangle.colors.map(|c| c[i]),
                triangle.normals.map(|n| n[i]),
            )
        });
        let mut polygon = [corners[0]; 6];
        let mut count = 0;
        for i in 0..3 {
            let (a, b) = (&corners[i], &corners[(i + 1) % 3]);
            let (in_a, in_b) = (held[i], held[(i + 1) % 3]);
            if in_a {
                polygon[count] = *a;
                count += 1;
            }
            if in_a != in_b {
                // Bisect for the edge of the region between the inside and outside ends.
                let (mut lo, mut hi) = if in_a { (0.0, 1.0) } else { (1.0, 0.0) };
                for _ in 0..40 {
                    let mid = 0.5 * (lo + hi);
                    if inside(a.0 + (b.0 - a.0) * mid) {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                polygon[count] = mix(a, b, lo);
                count += 1;
            }
        }
        for k in 1..count.saturating_sub(1) {
            let (p, q, r) = (&polygon[0], &polygon[k], &polygon[k + 1]);
            out.push(SurfaceTriangle3d {
                vertices: [p.0, q.0, r.0],
                colors: match (p.1, q.1, r.1) {
                    (Some(a), Some(b), Some(c)) => Some([a, b, c]),
                    _ => None,
                },
                normals: match (p.2, q.2, r.2) {
                    (Some(a), Some(b), Some(c)) => Some([a, b, c]),
                    _ => None,
                },
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graphing::compile_restricted;

    #[test]
    fn pruned_implicit_surface_matches_dense() {
        let view = Viewport {
            x_min: -5.0,
            x_max: 5.0,
            y_min: -5.0,
            y_max: 5.0,
        };
        for source in [
            "x^2+y^2+z^2-9",
            "x^2+y^2+z^2+sin(3x)*sin(3y)*sin(3z)-16",
            "z-sin(x)*cos(y)",
            "1/(x-0.3)-y*z",
            "x*y*z-1",
            "sqrt(x)+y-z^2",
            "ln(x^2+y^2-4)-z",
            "tan(x)-y+z",
            "x^2+y^2-z^2-1 {z>0.5}",
            "(x^2+y^2+z^2)^2-25*(x^2+y^2)",
            "abs(x)+abs(y)+abs(z)-3",
            "x^2+y^2+z^2-100",
            "2+x^2",
            "floor(x)+y-z",
        ] {
            for resolution in [6, 12, 20] {
                let field = compile_restricted(source).unwrap();
                let split = field.split_region();
                let surface = split.as_ref().map_or(&field, |(free, _)| free);
                let mut a = Context::default();
                let mut b = Context::default();
                let dense =
                    implicit_surface_with(surface, None, view, (-5.0, 5.0), resolution, &mut a, false);
                let pruned =
                    implicit_surface_with(surface, None, view, (-5.0, 5.0), resolution, &mut b, true);
                assert_eq!(dense, pruned, "{source} at {resolution}");
            }
        }
    }

    #[test]
    #[ignore = "timing probe: cargo test -p locus-core --release height_request_split -- --ignored --nocapture"]
    fn height_request_split() {
        use std::time::Instant;
        let src = "z=sin(x)*cos(y)+x*y/20";
        let view = Viewport { x_min: -10.0, x_max: 10.0, y_min: -10.0, y_max: 10.0 };
        let options = crate::graphing::SamplingOptions::default();
        let ctx = Context::default();
        let _ = crate::graphing::sample_source("g", src, view, options, &ctx).unwrap();
        let reps = 30;
        let (mut a, mut b, mut c, mut d) = (f64::MAX, f64::MAX, f64::MAX, f64::MAX);
        let field = compile_restricted("sin(x)*cos(y)+x*y/20").unwrap();
        let mut sizes = (0, 0);
        for _ in 0..reps {
            let t = Instant::now();
            let mut cx = Context::default();
            let tri = height_surface(&field, view, &mut cx).unwrap();
            d = d.min(t.elapsed().as_secs_f64());
            let t = Instant::now();
            let out = crate::graphing::sample_source("g", src, view, options, &ctx).unwrap();
            a = a.min(t.elapsed().as_secs_f64());
            let t = Instant::now();
            crate::finite::validate(&out).unwrap();
            b = b.min(t.elapsed().as_secs_f64());
            let t = Instant::now();
            let json = serde_json::to_string(&out).unwrap();
            c = c.min(t.elapsed().as_secs_f64());
            sizes = (tri.len(), json.len());
        }
        println!("triangles {} json bytes {}", sizes.0, sizes.1);
        println!("MIN ms: height_surface {:.2} | sample_source {:.2} | validate {:.2} | serde_json {:.2}", d * 1e3, a * 1e3, b * 1e3, c * 1e3);
    }

    /// Prints a fingerprint of the meshes (and color fields) of assorted 3D inputs, so a change
    /// to how they are evaluated can be checked for bit-identical output.
    #[test]
    #[ignore = "fingerprint probe: cargo test -p locus-core --release mesh_fingerprint -- --ignored --nocapture"]
    fn mesh_fingerprint() {
        use crate::graphing::{GraphExpression, GraphKind, SamplingOptions, apply_color_field, sample_graphs_with_context, sample_source};
        use std::hash::{Hash, Hasher};
        let view = Viewport { x_min: -10.0, x_max: 10.0, y_min: -10.0, y_max: 10.0 };
        let small = Viewport { x_min: -3.0, x_max: 3.0, y_min: -3.0, y_max: 3.0 };
        let options = SamplingOptions { implicit_surface_resolution: 20, contour_resolution: 30, ..SamplingOptions::default() };
        let ctx = Context::default();
        let fingerprint = |label: &str, text: String| {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            text.hash(&mut h);
            println!("FP {label}: {:016x} ({} bytes)", h.finish(), text.len());
        };
        for (src, v) in [
            ("z=sin(x)*cos(y)+x*y/20", view),
            ("z=1/(x*y)", small),
            ("z=sqrt(x)+ln(y)", small),
            ("z=sum(sin(n*x)/n,n,1,5)*y", small),
            ("z=x*y {x>0.5}", small),
            ("z=x*y {x>1}{y<2}", small),
            ("z=floor(x)+y", small),
            ("z=sin(x*y)", small),
            ("x^2+y^2+z^2=9", small),
            ("x^2+y^2+z^2+sin(3x)*sin(3y)*sin(3z)=16", view),
            ("x*y*z=1 {z>0.2}", small),
            ("z^2=x^2+y^2", small),
        ] {
            let out = sample_source("g", src, v, options, &ctx);
            fingerprint(src, serde_json::to_string(&out).unwrap_or_else(|e| format!("{e:?}")));
        }
        let kind = |color: Option<&str>, x: &str, z: &str| GraphKind::ParametricSurface3d {
            x_expression: x.into(),
            y_expression: "v".into(),
            z_expression: z.into(),
            u_parameter: "u".into(),
            v_parameter: "v".into(),
            u_start: 0.,
            u_end: 3.,
            v_start: 0.,
            v_end: 2.,
            color_expression: color.map(Into::into),
        };
        for (label, color, x, z) in [
            ("param plain", None, "u", "u+v"),
            ("param color", Some("hsv(240*z,1,1)"), "u", "sin(u)*v"),
            ("param color uv", Some("rgb(u/3,v/2,abs(sin(x*z)))"), "u*cos(v)", "u*sin(v)"),
            ("param restricted", Some("hsv(x*50,1,1)"), "u {u>1}", "u*v"),
            ("param undefined", None, "sqrt(u-1)", "1/(v-1)"),
            ("param bad color", Some("x+y"), "u", "v"),
        ] {
            let graph = GraphExpression { id: "g".into(), kind: kind(color, x, z), visible: true };
            let out = sample_graphs_with_context(&[graph], small, options, &ctx);
            fingerprint(label, serde_json::to_string(&out).unwrap_or_else(|e| format!("{e:?}")));
        }
        for field in ["rgb(abs(sin(x)),y/10,0.5)", "hsv(120*z,1,1)", "x+y", "rgb(x,y,z)", "rgb(1/x,0.2,0.2)"] {
            for src in ["x^2+y^2+z^2=9", "z=sin(x)*y", "y=sin(x)", "x^2+y^2=4", "(sin(t),cos(t),t/5)"] {
                let outputs = sample_source("g", src, small, options, &ctx);
                let Ok(mut outputs) = outputs else { continue };
                for out in &mut outputs {
                    let r = apply_color_field(out, field, &ctx);
                    fingerprint(&format!("{field} on {src}"), format!("{r:?}{}", serde_json::to_string(&*out).unwrap_or_default()));
                }
            }
        }
    }

    #[test]
    fn fast_and_tree_agree_that_an_infinite_value_is_undefined() {
        // ln(0) and 1/0 are +-inf in the fast IR; the tree path rejects non-finite results, so the
        // fast path must too, or one field meshes differently depending on which path compiled.
        let mut context = Context::default();
        for source in ["ln(x^2+y^2-4)-z", "1/(x-0.3)-y*z"] {
            let field = compile_restricted(source).unwrap();
            let fast = field
                .fast_for(&[("x", 0.0), ("y", 0.0), ("z", 0.0)], false, &context)
                .unwrap();
            let point = if source.starts_with("ln") { [0.0, -2.0, -5.0] } else { [0.3, 1.0, 1.0] };
            let vars = [("x", point[0]), ("y", point[1]), ("z", point[2])];
            assert!(fast.eval(&vars).is_err(), "{source} fast");
            assert!(crate::graphing::eval_restricted(&field, &vars, &mut Context::default(), false).is_err());
            let block = restricted_block(fast, &[&[point[0]], &[point[1]], &[point[2]]]);
            assert_eq!(block, vec![None], "{source} block");
        }
        let _ = &mut context;
    }

    #[test]
    fn restricted_block_matches_scalar_eval() {
        let context = Context::default();
        // Straight-line, piecewise, series (scalar fallback), restricted and partly undefined fields.
        for source in [
            "x*y+z",
            "sqrt(x)+ln(y)-z",
            "sin(x*y)/(z-0.5)",
            "x^2+y^2+z^2 {z>0.5}{x<y or y<-1}",
            "sum(n*x,n,1,4)+y*z",
            "floor(x)+abs(y)-z {x>y}",
            "1/(x-0.3)-y*z",
        ] {
            let field = compile_restricted(source).unwrap();
            let fast = field
                .fast_for(&[("x", 0.0), ("y", 0.0), ("z", 0.0)], false, &context)
                .unwrap_or_else(|| panic!("{source} has no fast program"));
            let mut columns = [Vec::new(), Vec::new(), Vec::new()];
            for l in 0..700usize {
                let t = l as f64;
                // Includes exact integers, zero, negatives and non-finite inputs.
                let pick = |k: f64| match l % 97 {
                    0 => f64::NAN,
                    1 => f64::INFINITY,
                    _ => ((t * k).sin() * 3.0 + (l % 5) as f64 - 2.0).round() / 2.0 + (t * k).cos() * 0.01,
                };
                columns[0].push(pick(0.7));
                columns[1].push(pick(1.3));
                columns[2].push(pick(2.1));
            }
            for lanes in [3usize, 255, 256, 257, 700] {
                let cols: Vec<&[f64]> = columns.iter().map(|c| &c[..lanes]).collect();
                let block = restricted_block(fast, &cols);
                for l in 0..lanes {
                    let vars = [("x", cols[0][l]), ("y", cols[1][l]), ("z", cols[2][l])];
                    let scalar = fast.eval(&vars).ok();
                    assert_eq!(
                        block[l].map(f64::to_bits),
                        scalar.map(f64::to_bits),
                        "{source} lane {l} at {vars:?}"
                    );
                }
            }
        }
    }
}
