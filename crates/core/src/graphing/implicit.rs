use super::{
    MAX_CONTOUR_CELLS, MAX_CONTOUR_PHASE, Point, RestrictedExpression, Viewport,
    angle_from_cartesian, eval_boolean_restricted, restricted_value,
    restricted_value_with,
};
use crate::expression::Context;

pub(super) fn contour(
    expr: &RestrictedExpression,
    v: Viewport,
    n: usize,
    context: &mut Context,
) -> Result<(Vec<Vec<Point>>, bool), String> {
    const EXTRA: u32 = 2;
    let depth: u32 = if n >= 16 { 3 } else { 0 };
    let base = n.div_ceil(1 << depth).max(1) as u32;
    let fine = 1u32 << EXTRA;
    let leaf = (base << depth) * fine;
    let dx = (v.x_max - v.x_min) / leaf as f64;
    let dy = (v.y_max - v.y_min) / leaf as f64;
    let step = (1u32 << depth) * fine;
    let tiles: Vec<_> = (0..base)
        .rev()
        .flat_map(|j| (0..base).rev().map(move |i| (i * step, j * step, step)))
        .collect();
    let visited = std::sync::atomic::AtomicUsize::new(0);
    let unresolved = std::sync::atomic::AtomicBool::new(false);
    #[cfg(not(target_arch = "wasm32"))]
    let segments = {
        use rayon::prelude::*;
        // Each task owns its evaluator and cache. Work stealing also balances a
        // single difficult contour without creating nested OS thread pools.
        if n >= 96 && rayon::current_num_threads() > 1 {
            let expression = &expr.expression;
            let restrictions = &expr.restrictions;
            // Compile the fast program once, on a scratch copy so `expr`'s own
            // cell is untouched, and hand every chunk a copy of the result.
            let proto = RestrictedExpression::new(expression.clone(), restrictions.clone());
            let _ = proto.fast_for(&[("x", 0.0), ("y", 0.0)], false, context);
            let shared = proto.fast.get().cloned();
            let chunks = (rayon::current_num_threads() * 2).min(32);
            let chunk_size = tiles.len().div_ceil(chunks);
            let allowance = MAX_CONTOUR_CELLS / tiles.len().div_ceil(chunk_size);
            tiles
                .par_chunks(chunk_size)
                .map(|tiles| {
                    let local =
                        RestrictedExpression::new(expression.clone(), restrictions.clone());
                    if let Some(compiled) = &shared {
                        let _ = local.fast.set(compiled.clone());
                    }
                    // Reserve a share per spatial chunk: a fast CPU task must not
                    // spend the entire preview budget before other regions start.
                    let used = std::sync::atomic::AtomicUsize::new(0);
                    let result = contour_segments(
                        &local,
                        v,
                        n,
                        tiles,
                        &mut context.clone(),
                        &used,
                        &unresolved,
                        allowance,
                    );
                    let count = used.load(std::sync::atomic::Ordering::Relaxed);
                    visited.fetch_add(count.min(allowance), std::sync::atomic::Ordering::Relaxed);
                    if count >= allowance {
                        unresolved.store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                    result
                })
                .collect::<Result<Vec<_>, _>>()?
                .into_iter()
                .flatten()
                .collect()
        } else {
            contour_segments(
                expr,
                v,
                n,
                &tiles,
                context,
                &visited,
                &unresolved,
                MAX_CONTOUR_CELLS,
            )?
        }
    };
    #[cfg(target_arch = "wasm32")]
    let segments = contour_segments(
        expr,
        v,
        n,
        &tiles,
        context,
        &visited,
        &unresolved,
        MAX_CONTOUR_CELLS,
    )?;
    let limited = unresolved.load(std::sync::atomic::Ordering::Relaxed)
        || visited.load(std::sync::atomic::Ordering::Relaxed) >= MAX_CONTOUR_CELLS;
    let mut lines = stitch(segments, dx.abs().min(dy.abs()) * 1e-6);
    let joins = crossing_joins(&lines, expr, (dx.abs(), dy.abs()), context);
    lines.extend(joins);
    Ok((lines, limited))
}

/// Two branches that cross at a small angle run through one lattice edge next to the crossing, where no
/// corner changes sign. The traced path turns back there from one branch into the other, on both sides, and
/// leaves a gap of a few cells. Each such turn is joined to the crossing itself, once that is found and
/// proved to lie on the curve.
fn crossing_joins(
    lines: &[Vec<Point>],
    expr: &RestrictedExpression,
    (dx, dy): (f64, f64),
    context: &mut Context,
) -> Vec<Vec<Point>> {
    const MAX_TURNS: usize = 4096;
    /// How far, in cells, branches a cell apart can still be from where they meet.
    const REACH: f64 = 12.0;
    let mut turns = Vec::new();
    for line in lines {
        let closed = line.len() > 3 && line.first() == line.last();
        let n = if closed { line.len() - 1 } else { line.len() };
        if n < 5 {
            continue;
        }
        let (from, to) = if closed { (0, n) } else { (2, n - 2) };
        for i in from..to {
            let (a, p, b) = (line[(i + n - 2) % n], line[i], line[(i + 2) % n]);
            let back = (p.x - a.x) * (b.x - p.x) / (dx * dx) + (p.y - a.y) * (b.y - p.y) / (dy * dy);
            if back < 0.0 && turns.len() < MAX_TURNS {
                turns.push(p);
            }
        }
    }
    // Neighbouring vertices of one turn all find the same crossing; the nearest one joins it.
    let mut joins: Vec<(Point, Point, f64)> = Vec::new();
    for p in turns {
        let Some(crossing) = crossing_near(expr, p, (dx, dy), REACH, context) else {
            continue;
        };
        let cells = |a: Point, b: Point| ((a.x - b.x) / dx).hypot((a.y - b.y) / dy);
        let distance = cells(p, crossing);
        match joins.iter_mut().find(|(q, c, _)| cells(*c, crossing) < 0.5 && cells(*q, p) < 4.0 && cells(*q, p) <= distance.max(1.0)) {
            Some(known) if known.2 <= distance => {}
            Some(known) => *known = (p, crossing, distance),
            None => joins.push((p, crossing, distance)),
        }
    }
    joins.into_iter().filter(|join| join.2 > 1e-3).map(|(p, crossing, _)| vec![p, crossing]).collect()
}

/// The saddle of the field within `reach` cells of `start`, if the curve passes through it: a point where the
/// gradient vanishes, the field bends both ways, and its value is zero to within a thousandth of a cell.
fn crossing_near(
    expr: &RestrictedExpression,
    start: Point,
    (dx, dy): (f64, f64),
    reach: f64,
    context: &mut Context,
) -> Option<Point> {
    // Differences over a quarter of a cell find the saddle; over a fiftieth they place it.
    const WIDE: f64 = 0.25;
    const CLOSE: f64 = 0.02;
    let mut h = WIDE;
    // Offsets from `start` in cells.
    let (mut u, mut v) = (0.0f64, 0.0f64);
    for _ in 0..12 {
        let mut f = |i: f64, j: f64| {
            let (x, y) = (start.x + (u + i * h) * dx, start.y + (v + j * h) * dy);
            restricted_value(expr, &[("x", x), ("y", y)], context, false).filter(|f| f.is_finite())
        };
        let middle = f(0.0, 0.0)?;
        let (e, w, n, s) = (f(1.0, 0.0)?, f(-1.0, 0.0)?, f(0.0, 1.0)?, f(0.0, -1.0)?);
        let (gu, gv) = ((e - w) / (2.0 * h), (n - s) / (2.0 * h));
        let (fuu, fvv) = ((e - 2.0 * middle + w) / (h * h), (n - 2.0 * middle + s) / (h * h));
        let fuv = (f(1.0, 1.0)? - f(1.0, -1.0)? - f(-1.0, 1.0)? + f(-1.0, -1.0)?) / (4.0 * h * h);
        let determinant = fuu * fvv - fuv * fuv;
        if determinant >= 0.0 || !determinant.is_finite() {
            return None;
        }
        let (su, sv) = ((fuv * gv - fvv * gu) / determinant, (fuv * gu - fuu * gv) / determinant);
        u += su;
        v += sv;
        if u.hypot(v) > reach {
            return None;
        }
        if h == WIDE && su.hypot(sv) < 1e-2 {
            h = CLOSE;
        } else if h == CLOSE && su.hypot(sv) < 1e-3 {
            let size = fuu.abs().max(fvv.abs()).max(fuv.abs());
            return (middle.abs() <= 1e-6 * size).then_some(Point { x: start.x + u * dx, y: start.y + v * dy });
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn contour_segments(
    expr: &RestrictedExpression,
    v: Viewport,
    n: usize,
    tiles: &[(u32, u32, u32)],
    context: &mut Context,
    visited: &std::sync::atomic::AtomicUsize,
    unresolved: &std::sync::atomic::AtomicBool,
    cell_limit: usize,
) -> Result<Vec<[Point; 2]>, String> {
    const EXTRA: u32 = 2;
    let depth: u32 = if n >= 16 { 3 } else { 0 };
    let base = n.div_ceil(1 << depth).max(1) as u32;
    let fine = 1u32 << EXTRA;
    let leaf = (base << depth) * fine;
    let dx = (v.x_max - v.x_min) / leaf as f64;
    let dy = (v.y_max - v.y_min) / leaf as f64;
    let values: std::cell::RefCell<std::collections::HashMap<u64, Option<f64>, LatticeHash>> =
        std::cell::RefCell::new(std::collections::HashMap::with_capacity_and_hasher(
            (4 * n * n).min(16_384),
            LatticeHash,
        ));
    let fast = expr.fast_for(&[("x", 0.0), ("y", 0.0)], false, context);
    let sample = |i: u32, j: u32, context: &mut Context| -> Option<f64> {
        let key = (u64::from(j) << 32) | u64::from(i);
        if let Some(value) = values.borrow().get(&key) {
            return *value;
        }
        let (x, y) = (v.x_min + i as f64 * dx, v.y_min + j as f64 * dy);
        let value = restricted_value_with(expr, fast, &[("x", x), ("y", y)], context, false);
        values.borrow_mut().insert(key, value);
        value
    };
    // Fill the memo with many corners per call through the block evaluator (bit-identical to the scalar
    // path).
    let batchable = fast.filter(|f| f.inputs.iter().any(|name| name == "y") || !f.inferred_y);
    let prefetch = |keys: &[(u32, u32)]| {
        const MIN_LANES: usize = 256;
        const CHUNK: usize = 4096;
        let Some(fast) = batchable else { return };
        let mut pending: Vec<(u64, f64, f64)> = Vec::with_capacity(keys.len());
        {
            let memo = values.borrow();
            let mut seen: std::collections::HashSet<u64, LatticeHash> =
                std::collections::HashSet::with_hasher(LatticeHash);
            for &(i, j) in keys {
                let key = (u64::from(j) << 32) | u64::from(i);
                if !memo.contains_key(&key) && seen.insert(key) {
                    pending.push((key, v.x_min + i as f64 * dx, v.y_min + j as f64 * dy));
                }
            }
        }
        if pending.len() < MIN_LANES {
            return;
        }
        let mut xs = Vec::new();
        let mut ys = Vec::new();
        let mut out = Vec::new();
        let mut ok = Vec::new();
        for chunk in pending.chunks(CHUNK) {
            xs.clear();
            ys.clear();
            xs.extend(chunk.iter().map(|p| p.1));
            ys.extend(chunk.iter().map(|p| p.2));
            out.clear();
            out.resize(chunk.len(), 0.0);
            ok.clear();
            ok.resize(chunk.len(), false);
            let Some(values_block) = eval_grid_block(fast, &xs, &ys, &mut out, &mut ok) else {
                continue;
            };
            let mut memo = values.borrow_mut();
            for (&(key, _, _), value) in chunk.iter().zip(values_block) {
                memo.insert(key, value);
            }
        }
    };
    let program = fast.map(|fast| fast.expression.clone());
    let cell_bound = |i: u32, j: u32, size: u32| {
        let x0 = v.x_min + i as f64 * dx;
        let y0 = v.y_min + j as f64 * dy;
        // Match the exact coordinate arithmetic used by the corner sampler.
        // Adding a width to x0 can round just short of a zero-valued edge.
        let (x1, y1) = (
            v.x_min + (i + size) as f64 * dx,
            v.y_min + (j + size) as f64 * dy,
        );
        program
            .as_ref()
            .and_then(|p| p.contour_bound(&[(x0.min(x1), x0.max(x1)), (y0.min(y1), y0.max(y1))]))
    };
    // Adjacent cells share the exact same edge root. Solve it once, both to
    // reduce evaluations and to keep their endpoints bit-identical.
    let mut roots: std::collections::HashMap<(u64, u64), Option<Point>, PairHash> =
        std::collections::HashMap::with_hasher(PairHash);
    let lattice_keys =
        |corners: &[(u32, u32); 4]| corners.map(|(i, j)| (u64::from(j) << 32) | u64::from(i));
    let mut segments: Vec<[Point; 2]> = Vec::new();
    let point = |ci: u32, cj: u32| Point {
        x: v.x_min + ci as f64 * dx,
        y: v.y_min + cj as f64 * dy,
    };
    // Refine breadth-first, one level across the whole window at a time.
    let mut level: Vec<(u32, u32, u32)> = tiles.to_vec();
    while !level.is_empty() {
        let mut next = Vec::with_capacity(level.len() * 2);
        // Bound every cell once, then prefetch the corners and centres the loop below will ask for, applying
        // the same skip rules in the same order.
        let ranges: Vec<_> = level.iter().map(|&(i, j, s)| cell_bound(i, j, s)).collect();
        if batchable.is_some() {
            let mut wanted: Vec<(u32, u32)> = Vec::new();
            let mut spent = visited.load(std::sync::atomic::Ordering::Relaxed);
            for (&(i, j, size), range) in level.iter().zip(&ranges) {
                if range.is_some_and(|(b, _)| !b.may_be_zero()) {
                    continue;
                }
                let oscillatory = range.is_some_and(|(_, phase)| phase > MAX_CONTOUR_PHASE);
                let exhausted = spent >= cell_limit;
                spent += 1;
                if (size == 1 || exhausted) && oscillatory {
                    continue;
                }
                wanted.extend([(i, j), (i + size, j), (i + size, j + size), (i, j + size)]);
                if !exhausted && size > 1 {
                    wanted.push((i + size / 2, j + size / 2));
                }
            }
            prefetch(&wanted);
        }
        for ((i, j, size), range) in level.drain(..).zip(ranges) {
            if range.is_some_and(|(b, _)| !b.may_be_zero()) {
                continue;
            }
            // A phase-variation guard is an anti-aliasing criterion, not a topology proof.
            let oscillatory = range.is_some_and(|(_, phase)| phase > MAX_CONTOUR_PHASE);
            let exhausted =
                visited.fetch_add(1, std::sync::atomic::Ordering::Relaxed) >= cell_limit;
            if (size == 1 || exhausted) && oscillatory {
                unresolved.store(true, std::sync::atomic::Ordering::Relaxed);
                continue;
            }
            if exhausted {
                let corners = [(i, j), (i + size, j), (i + size, j + size), (i, j + size)];
                if let [Some(a), Some(b), Some(c), Some(d)] =
                    corners.map(|(ci, cj)| sample(ci, cj, context))
                    && [a, b, c, d].iter().any(|v| *v < 0.0)
                    && [a, b, c, d].iter().any(|v| *v >= 0.0)
                {
                    leaf_segments(
                        &[a, b, c, d],
                        &corners.map(|(ci, cj)| point(ci, cj)),
                        &lattice_keys(&corners),
                        &mut roots,
                        expr,
                        context,
                        &mut segments,
                    );
                }
                continue;
            }
            let corners = [(i, j), (i + size, j), (i + size, j + size), (i, j + size)];
            let vs = corners.map(|(ci, cj)| sample(ci, cj, context));
            let all = match vs {
                [Some(a), Some(b), Some(c), Some(d)] => Some([a, b, c, d]),
                _ => None,
            };
            // Use a common lattice for every crossing.
            if size == 1 {
                if let Some(vs) = all {
                    let ps = corners.map(|(ci, cj)| Point {
                        x: v.x_min + ci as f64 * dx,
                        y: v.y_min + cj as f64 * dy,
                    });
                    leaf_segments(
                        &vs,
                        &ps,
                        &lattice_keys(&corners),
                        &mut roots,
                        expr,
                        context,
                        &mut segments,
                    );
                } else {
                    let ps = corners.map(|(ci, cj)| point(ci, cj));
                    let mut hits = Vec::new();
                    for (a, b) in [(0, 1), (1, 2), (2, 3), (3, 0)] {
                        if let Some(hit) =
                            contour_edge_root(ps[a], vs[a], ps[b], vs[b], expr, context)
                            && !hits.contains(&hit)
                        {
                            hits.push(hit);
                        }
                    }
                    if hits.len() == 2 {
                        segments.push([hits[0], hits[1]]);
                    }
                }
                continue;
            }
            let half = size / 2;
            let centre = sample(i + half, j + half, context);
            let known_count = vs.iter().chain([&centre]).flatten().count();
            let refine = if known_count < 5 {
                known_count > 0
            } else {
                let values = vs.map(Option::unwrap);
                let centre = centre.unwrap();
                let (mut lo, mut hi, mut nearest) =
                    (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY);
                for value in values.iter().copied().chain([centre]) {
                    lo = lo.min(value);
                    hi = hi.max(value);
                    nearest = nearest.min(value.abs());
                }
                let dips = values.iter().all(|corner| centre.abs() < corner.abs());
                (lo < 0.0 && hi >= 0.0)
                    || (nearest < (hi - lo) && (size > fine || dips))
                    || range.is_some()
            };
            if refine {
                next.extend([
                    (i, j, half),
                    (i + half, j, half),
                    (i, j + half, half),
                    (i + half, j + half, half),
                ]);
            }
        }
        level = next;
    }
    Ok(segments)
}

#[derive(Default, Clone, Copy)]
struct LatticeHash;
impl std::hash::BuildHasher for LatticeHash {
    type Hasher = LatticeHasher;
    fn build_hasher(&self) -> LatticeHasher {
        LatticeHasher(0)
    }
}
struct LatticeHasher(u64);
impl std::hash::Hasher for LatticeHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0 ^ u64::from(b)).wrapping_mul(0x100_0000_01b3);
        }
    }
    fn write_u64(&mut self, n: u64) {
        self.0 = (n ^ (n >> 29)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        self.0 ^= self.0 >> 32;
    }
}

/// Hasher for lattice-key pairs: the plain integer mix of [`LatticeHasher`]
/// would drop the first element of a tuple, so fold each word into the state.
#[derive(Default, Clone, Copy)]
struct PairHash;
impl std::hash::BuildHasher for PairHash {
    type Hasher = PairHasher;
    fn build_hasher(&self) -> PairHasher {
        PairHasher(0)
    }
}
struct PairHasher(u64);
impl std::hash::Hasher for PairHasher {
    fn finish(&self) -> u64 {
        self.0 ^ (self.0 >> 32)
    }
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0 ^ u64::from(b)).wrapping_mul(0x100_0000_01b3);
        }
    }
    fn write_u64(&mut self, n: u64) {
        let n = (n ^ (n >> 29)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        self.0 = (self.0.rotate_left(27) ^ n).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }
}

fn contour_edge_root(
    a: Point,
    fa: Option<f64>,
    b: Point,
    fb: Option<f64>,
    expr: &RestrictedExpression,
    context: &mut Context,
) -> Option<Point> {
    contour_edge_root_with_depth(a, fa, b, fb, expr, context, 8)
}

fn contour_edge_root_with_depth(
    a: Point,
    fa: Option<f64>,
    b: Point,
    fb: Option<f64>,
    expr: &RestrictedExpression,
    context: &mut Context,
    depth: usize,
) -> Option<Point> {
    let (mut lo, mut hi, mut flo, mut fhi) = if (a.x, a.y) < (b.x, b.y) {
        (a, b, fa, fb)
    } else {
        (b, a, fb, fa)
    };
    if flo == Some(0.0) {
        return Some(lo);
    }
    if fhi == Some(0.0) {
        return Some(hi);
    }
    // An undefined corner can hide a root between the domain edge and the
    // first finite grid point. Approach it from the finite side to bracket it.
    for _ in 0..48 {
        match (flo, fhi) {
            (Some(_), Some(_)) => break,
            (None, None) => return None,
            _ => {}
        }
        let mid = Point {
            x: lo.x + (hi.x - lo.x) * 0.5,
            y: lo.y + (hi.y - lo.y) * 0.5,
        };
        if mid == lo || mid == hi {
            return None;
        }
        let value = restricted_value(expr, &[("x", mid.x), ("y", mid.y)], context, false);
        match (flo, fhi, value) {
            (None, Some(f), Some(m)) if (f < 0.0) != (m < 0.0) || m == 0.0 => {
                lo = mid;
                flo = value;
            }
            (Some(f), None, Some(m)) if (f < 0.0) != (m < 0.0) || m == 0.0 => {
                hi = mid;
                fhi = value;
            }
            (None, Some(_), Some(_)) | (Some(_), None, None) => {
                hi = mid;
                fhi = value;
            }
            _ => {
                lo = mid;
                flo = value;
            }
        }
    }
    let (mut flo, mut fhi) = (flo?, fhi?);
    if flo == 0.0 {
        return Some(lo);
    }
    if fhi == 0.0 {
        return Some(hi);
    }
    if (flo < 0.0) == (fhi < 0.0) {
        return None;
    }
    // An infinite residual has a sign but no scale: measure from finite ones.
    let initial = [flo, fhi]
        .into_iter()
        .filter(|f| f.is_finite())
        .map(f64::abs)
        .fold(0.0, f64::max);
    // A lattice point that lands almost on a pole inflates `initial` by many
    // orders of magnitude; the nearer corner says how large the residual is here.
    let smaller = [flo, fhi]
        .into_iter()
        .filter(|f| f.is_finite())
        .map(f64::abs)
        .fold(f64::INFINITY, f64::min);
    let mut precision_limited = false;
    // Illinois interpolation retains a bracket without forcing a nearly converged secant estimate back to 10%
    // of its width on every step.
    let (mut wlo, mut whi, mut side) = (flo, fhi, 0i8);
    for iteration in 0..32 {
        let estimate = wlo / (wlo - whi);
        let fraction =
            if iteration % 8 == 7 || !estimate.is_finite() || estimate <= 0.0 || estimate >= 1.0 {
                0.5
            } else {
                estimate
            };
        let mid = Point {
            x: lo.x + (hi.x - lo.x) * fraction,
            y: lo.y + (hi.y - lo.y) * fraction,
        };
        if mid == lo || mid == hi {
            precision_limited = true;
            break;
        }
        let Some(value) = restricted_value(expr, &[("x", mid.x), ("y", mid.y)], context, false)
        else {
            if depth == 0 {
                return None;
            }
            // Both endpoints can be finite even when there is a hole between them.
            return contour_edge_root_with_depth(
                lo,
                Some(flo),
                mid,
                None,
                expr,
                context,
                depth - 1,
            )
            .or_else(|| {
                contour_edge_root_with_depth(mid, None, hi, Some(fhi), expr, context, depth - 1)
            });
        };
        if value.abs() <= 1e-12 * initial.min(smaller * 1e6).max(1.0) {
            return Some(mid);
        }
        if (value < 0.0) == (flo < 0.0) {
            lo = mid;
            flo = value;
            wlo = value;
            whi = if side == 1 { whi * 0.5 } else { fhi };
            side = 1;
        } else {
            hi = mid;
            fhi = value;
            whi = value;
            wlo = if side == -1 { wlo * 0.5 } else { flo };
            side = -1;
        }
    }
    // A bracket end that is (numerically) zero is the root, however small `smaller` is relative to `initial`;
    // rounding noise at a lattice corner must not be mistaken for a pole.
    if flo.is_finite() && fhi.is_finite() && flo.abs().min(fhi.abs()) <= 1e-12 {
        return Some(if flo.abs() < fhi.abs() { lo } else { hi });
    }
    // A sign change across a pole, or a jump to infinity, is not a curve.
    if !flo.is_finite()
        || !fhi.is_finite()
        || flo.abs().min(fhi.abs()) > initial * if precision_limited { 4.0 } else { 0.01 }
        // A bracket whose far corner is astronomically larger than its near one and that never improved on
        // the near corner is closing on a pole or jump that sits (almost) on the lattice.
        || (initial > smaller * 1e6 && flo.abs().min(fhi.abs()) >= smaller * 0.5)
        // A root shrinks the residual on both sides of a narrowing bracket.
        || flo.abs().max(fhi.abs()) > initial * 4.0
    {
        return None;
    }
    Some(if flo.abs() < fhi.abs() { lo } else { hi })
}

fn leaf_segments(
    vs: &[f64],
    ps: &[Point; 4],
    keys: &[u64; 4],
    roots: &mut std::collections::HashMap<(u64, u64), Option<Point>, PairHash>,
    expr: &RestrictedExpression,
    context: &mut Context,
    out: &mut Vec<[Point; 2]>,
) {
    let mut hits = Vec::with_capacity(4);
    for (a, b) in [(0, 1), (1, 2), (2, 3), (3, 0)] {
        if (vs[a] < 0.0 && vs[b] >= 0.0) || (vs[b] < 0.0 && vs[a] >= 0.0) {
            let key = (keys[a].min(keys[b]), keys[a].max(keys[b]));
            let hit = *roots.entry(key).or_insert_with(|| {
                contour_edge_root(ps[a], Some(vs[a]), ps[b], Some(vs[b]), expr, context)
            });
            if let Some(hit) = hit {
                hits.push(hit);
            }
        }
    }
    if hits.len() < 2 {
        return;
    }
    let centre = Point {
        x: (ps[0].x + ps[2].x) * 0.5,
        y: (ps[0].y + ps[2].y) * 0.5,
    };
    let middle = restricted_value(expr, &[("x", centre.x), ("y", centre.y)], context, false);
    let largest = vs
        .iter()
        .filter(|v| v.is_finite())
        .fold(0.0f64, |m, v| m.max(v.abs()));
    if middle.is_some_and(|m| m.abs() > 4.0 * largest) {
        return;
    }
    hits.dedup_by(|a, b| a.x == b.x && a.y == b.y);
    if hits.len() > 1 && hits[0].x == hits[hits.len() - 1].x && hits[0].y == hits[hits.len() - 1].y
    {
        hits.pop();
    }
    match hits.len() {
        2 => out.push([hits[0], hits[1]]),
        4 => {
            let joins_first = middle.is_some_and(|m| (m < 0.0) == (vs[0] < 0.0));
            if joins_first {
                out.push([hits[0], hits[3]]);
                out.push([hits[1], hits[2]]);
            } else {
                out.push([hits[0], hits[1]]);
                out.push([hits[2], hits[3]]);
            }
        }
        _ => {}
    }
}

pub(super) fn stitch(segments: Vec<[Point; 2]>, tolerance: f64) -> Vec<Vec<Point>> {
    let origin = segments
        .first()
        .map_or(Point { x: 0.0, y: 0.0 }, |segment| segment[0]);
    let key = |p: Point| {
        (
            ((p.x - origin.x) / tolerance).round() as i64,
            ((p.y - origin.y) / tolerance).round() as i64,
        )
    };
    let segments: Vec<[Point; 2]> = segments
        .into_iter()
        .filter(|[a, b]| key(*a) != key(*b))
        .collect();
    let mut ends: std::collections::HashMap<(i64, i64), Vec<usize>> =
        std::collections::HashMap::new();
    for (index, [a, b]) in segments.iter().enumerate() {
        ends.entry(key(*a)).or_default().push(index);
        ends.entry(key(*b)).or_default().push(index);
    }
    let mut used = vec![false; segments.len()];
    let mut lines = Vec::new();
    let next = |from: Point, used: &mut Vec<bool>| -> Option<Point> {
        let candidates = ends.get(&key(from))?;
        let &index = candidates.iter().find(|&&index| !used[index])?;
        used[index] = true;
        let [a, b] = segments[index];
        Some(if key(a) == key(from) { b } else { a })
    };
    for start in 0..segments.len() {
        if used[start] {
            continue;
        }
        used[start] = true;
        let [a, b] = segments[start];
        let mut forward = vec![a, b];
        while let Some(p) = next(*forward.last().unwrap(), &mut used) {
            forward.push(p);
        }
        let mut backward = Vec::new();
        while let Some(p) = next(*backward.last().unwrap_or(&a), &mut used) {
            backward.push(p);
        }
        backward.reverse();
        backward.extend(forward);
        lines.push(backward);
    }
    lines
}

/// Range of a polar expression's value over the rectangle `x` x `y`, from interval bounds on its inputs `x,
/// y, r, theta, parameter`.
pub(super) fn polar_cell_bound(
    program: &crate::expression::FastProgram,
    x: (f64, f64),
    y: (f64, f64),
    angle_context: &Context,
) -> Option<(f64, f64)> {
    if x.0 <= 0.0 && 0.0 <= x.1 && y.0 <= 0.0 && 0.0 <= y.1 {
        return None;
    }
    if x.0 < 0.0 && y.0 <= 0.0 && 0.0 <= y.1 {
        return None;
    }
    let mut r_hi = 0.0f64;
    let mut t_lo = f64::INFINITY;
    let mut t_hi = f64::NEG_INFINITY;
    for cx in [x.0, x.1] {
        for cy in [y.0, y.1] {
            let r = cx.hypot(cy);
            r_hi = r_hi.max(r);
            let theta = angle_from_cartesian(cx, cy, angle_context);
            t_lo = t_lo.min(theta);
            t_hi = t_hi.max(theta);
        }
    }
    // The point of the rectangle nearest the origin bounds r from below.
    let r_lo = 0.0f64.clamp(x.0, x.1).hypot(0.0f64.clamp(y.0, y.1));
    if !(r_hi.is_finite() && t_lo.is_finite() && t_hi.is_finite()) {
        return None;
    }
    // Pad far beyond rounding error so the enclosure holds at every corner.
    let pad = |v: f64| 1e-9 * (1.0 + v.abs());
    let ranges = [
        x,
        y,
        (r_lo - pad(r_lo), r_hi + pad(r_hi)),
        (t_lo - pad(t_lo), t_hi + pad(t_hi)),
        (t_lo - pad(t_lo), t_hi + pad(t_hi)),
    ];
    program
        .contour_bound(&ranges)
        .map(|(range, _)| (range.lo, range.hi))
}

pub(super) fn polar_contour(
    expr: &RestrictedExpression,
    parameter: &str,
    viewport: Viewport,
    n: usize,
    angle_context: &Context,
    context: &mut Context,
) -> Result<Vec<Vec<Point>>, String> {
    polar_contour_with(expr, parameter, viewport, n, angle_context, context, true)
}

/// [`polar_contour`]; `prune` off evaluates every cell, as the reference for tests.
pub(super) fn polar_contour_with(
    expr: &RestrictedExpression,
    parameter: &str,
    viewport: Viewport,
    n: usize,
    angle_context: &Context,
    context: &mut Context,
    prune: bool,
) -> Result<Vec<Vec<Point>>, String> {
    let dx = (viewport.x_max - viewport.x_min) / n as f64;
    let dy = (viewport.y_max - viewport.y_min) / n as f64;
    let side = n + 1;
    let x_at = |i: usize| viewport.x_min + i as f64 * dx;
    let y_at = |j: usize| viewport.y_min + j as f64 * dy;
    let value_at = |p: Point, context: &mut Context| {
        let angle = angle_from_cartesian(p.x, p.y, angle_context);
        let vars = [
            ("x", p.x),
            ("y", p.y),
            ("r", p.x.hypot(p.y)),
            ("theta", angle),
            (parameter, angle),
        ];
        restricted_value(expr, &vars, context, false)
    };
    // A cell whose range excludes zero has no crossing; one whose range is empty has
    // an undefined corner. Either way the dense path emits nothing for it.
    let probe = [
        ("x", 0.0),
        ("y", 0.0),
        ("r", 0.0),
        ("theta", 0.0),
        (parameter, 0.0),
    ];
    let program = expr
        .fast_for(&probe, false, context)
        .map(|fast| fast.expression.clone())
        .filter(|_| prune);
    let live = super::meshes::live_cells(n, &mut |i0, i1, j0, j1| {
        let Some(program) = &program else {
            return false;
        };
        let (xa, xb) = (x_at(i0), x_at(i1));
        let (ya, yb) = (y_at(j0), y_at(j1));
        let Some((lo, hi)) = polar_cell_bound(
            program,
            (xa.min(xb), xa.max(xb)),
            (ya.min(yb), ya.max(yb)),
            angle_context,
        ) else {
            return false;
        };
        !lo.is_nan() && !hi.is_nan() && (lo > hi || lo > 0.0 || hi < 0.0)
    });
    // Corner values and edge roots are shared by the cells around them.
    let mut corners: Vec<Option<Option<f64>>> = vec![None; side * side];
    let mut roots: std::collections::HashMap<(usize, usize), Option<Point>> =
        std::collections::HashMap::new();
    let mut lines = Vec::new();
    for j in 0..n {
        for i in 0..n {
            if !live[j * n + i] {
                continue;
            }
            let keys = [
                j * side + i,
                j * side + i + 1,
                (j + 1) * side + i + 1,
                (j + 1) * side + i,
            ];
            let mut values = [0.0; 4];
            let mut valid = true;
            for (index, &key) in keys.iter().enumerate() {
                let value = *corners[key].get_or_insert_with(|| {
                    value_at(
                        Point {
                            x: x_at(key % side),
                            y: y_at(key / side),
                        },
                        context,
                    )
                });
                match value {
                    Some(value) => values[index] = value,
                    None => valid = false,
                }
            }
            if !valid {
                continue;
            }
            let mut hits = Vec::new();
            let mut jump = false;
            for (a, b) in [(0, 1), (1, 2), (2, 3), (3, 0)] {
                if (values[a] < 0.0 && values[b] >= 0.0) || (values[b] < 0.0 && values[a] >= 0.0) {
                    // Solve each edge once, from its lower-numbered end, so both
                    // cells that share it get the bit-identical root.
                    let (a, b) = if keys[a] <= keys[b] { (a, b) } else { (b, a) };
                    let hit = *roots.entry((keys[a], keys[b])).or_insert_with(|| {
                        let pa = Point {
                            x: x_at(keys[a] % side),
                            y: y_at(keys[a] / side),
                        };
                        let pb = Point {
                            x: x_at(keys[b] % side),
                            y: y_at(keys[b] / side),
                        };
                        let (mut lo, mut hi, mut f_lo) = (0.0, 1.0, values[a]);
                        let mut hit = None;
                        for _ in 0..24 {
                            let mid = 0.5 * (lo + hi);
                            let p = Point {
                                x: pa.x + mid * (pb.x - pa.x),
                                y: pa.y + mid * (pb.y - pa.y),
                            };
                            let Some(value) = value_at(p, context) else {
                                break;
                            };
                            hit = Some((p, value));
                            if (value < 0.0) == (f_lo < 0.0) {
                                lo = mid;
                                f_lo = value;
                            } else {
                                hi = mid;
                            }
                        }
                        let spread = (values[a] - values[b]).abs();
                        match hit {
                            Some((p, value)) if value.abs() <= 0.01 * spread => Some(p),
                            _ => None,
                        }
                    });
                    match hit {
                        Some(p) => hits.push(p),
                        None => jump = true,
                    }
                }
            }
            if jump {
                continue;
            }
            if hits.len() == 2 {
                lines.push(hits);
            } else if hits.len() == 4 {
                lines.push(vec![hits[0], hits[1]]);
                lines.push(vec![hits[2], hits[3]]);
            }
        }
    }
    Ok(lines)
}

pub(super) fn boolean_contours(
    expr: &RestrictedExpression,
    v: Viewport,
    n: usize,
    context: &mut Context,
) -> Vec<Vec<Point>> {
    let side = n + 1;
    let mut values = vec![false; side * side];
    for j in 0..side {
        for i in 0..side {
            let p = Point {
                x: v.x_min + i as f64 * (v.x_max - v.x_min) / n as f64,
                y: v.y_min + j as f64 * (v.y_max - v.y_min) / n as f64,
            };
            values[j * side + i] =
                eval_boolean_restricted(expr, &[("x", p.x), ("y", p.y)], context).unwrap_or(false)
        }
    }
    let mut lines = Vec::new();
    let dx = (v.x_max - v.x_min) / n as f64;
    let dy = (v.y_max - v.y_min) / n as f64;
    for j in 0..n {
        for i in 0..n {
            let corners = [
                Point {
                    x: v.x_min + i as f64 * dx,
                    y: v.y_min + j as f64 * dy,
                },
                Point {
                    x: v.x_min + (i + 1) as f64 * dx,
                    y: v.y_min + j as f64 * dy,
                },
                Point {
                    x: v.x_min + (i + 1) as f64 * dx,
                    y: v.y_min + (j + 1) as f64 * dy,
                },
                Point {
                    x: v.x_min + i as f64 * dx,
                    y: v.y_min + (j + 1) as f64 * dy,
                },
            ];
            let flags = [
                values[j * side + i],
                values[j * side + i + 1],
                values[(j + 1) * side + i + 1],
                values[(j + 1) * side + i],
            ];
            let mut hits = Vec::new();
            for (a, b) in [(0, 1), (1, 2), (2, 3), (3, 0)] {
                if flags[a] != flags[b] {
                    hits.push(Point {
                        x: (corners[a].x + corners[b].x) / 2.0,
                        y: (corners[a].y + corners[b].y) / 2.0,
                    })
                }
            }
            if hits.len() == 2 {
                lines.push(hits)
            } else if hits.len() == 4 {
                lines.push(vec![hits[0], hits[1]]);
                lines.push(vec![hits[2], hits[3]])
            }
        }
    }
    lines
}

/// `fast.eval(&[("x", x), ("y", y)]).ok()` for every point at once, bit for bit, or `None` when the program
/// cannot run as a block.
pub(super) fn eval_grid_block(
    fast: &crate::graphing::restrictions::FastRestricted,
    xs: &[f64],
    ys: &[f64],
    out: &mut Vec<f64>,
    ok: &mut Vec<bool>,
) -> Option<Vec<Option<f64>>> {
    out.clear();
    out.resize(xs.len(), 0.0);
    ok.clear();
    ok.resize(xs.len(), false);
    if !fast.expression.eval_block(&[xs, ys], out, ok) {
        return None;
    }
    Some(
        (0..xs.len())
            .map(|lane| {
                // Restrictions mirror `FastRestricted::eval`: a final +-infinity is undefined, and every
                // group needs a satisfied condition.
                (ok[lane] && out[lane].is_finite()).then_some(())?;
                fast.restrictions
                    .iter()
                    .all(|group| {
                        group.iter().any(|c| {
                            c.eval(&[xs[lane], ys[lane]]).is_some_and(|r| r != 0.0)
                        })
                    })
                    .then_some(out[lane])
            })
            .collect(),
    )
}

#[cfg(test)]
mod circle_tests {
    use crate::expression::Context;
    use crate::graphing::*;

    fn paths(source: &str, half: f64, resolution: usize) -> Vec<Vec<Point>> {
        let context = Context::default();
        let viewport = Viewport { x_min: -half, x_max: half, y_min: -half, y_max: half };
        let options = SamplingOptions { contour_resolution: resolution, ..SamplingOptions::default() };
        let graph = classify_source("c", source, &context).unwrap();
        let out = sample_graphs_with_context(&[graph], viewport, options, &context).unwrap();
        out[0].contours.clone()
    }

    #[test]
    fn circle_is_one_path_when_a_corner_has_rounding_noise() {
        for (source, radius) in [("x^2+y^2=25", 5.0), ("x^2+y^2=1", 1.0)] {
            for half in [10.0, 5.0, 6.0, 2.0, 1.0, 7.5] {
                if half < radius {
                    continue;
                }
                for resolution in [50, 99, 100, 101, 200] {
                    let found = paths(source, half, resolution);
                    assert_eq!(found.len(), 1, "{source} half={half} res={resolution}");
                    for p in &found[0] {
                        assert!((p.x.hypot(p.y) - radius).abs() < 1e-6);
                    }
                }
            }
        }
    }

    #[test]
    fn poles_are_still_not_roots() {
        for source in ["y=1/x", "x*y=1", "y=tan(x)"] {
            for p in paths(source, 10.0, 100).iter().flatten() {
                // No point may sit on the pole itself or bridge across it.
                let residual = match source {
                    "y=1/x" | "x*y=1" => (p.x * p.y - 1.0).abs(),
                    _ => (p.y - p.x.tan()).abs(),
                };
                assert!(residual < 1e-3, "{source} false root at ({}, {})", p.x, p.y);
            }
        }
    }
}

#[cfg(test)]
mod block_tests {
    use super::*;
    use crate::graphing::compile_restricted;

    /// Grid blocks must equal the scalar corner sampler bit for bit, including
    /// the lanes where the program yields +-infinity or NaN.
    #[test]
    fn grid_block_matches_scalar_with_infinities() {
        let sources = [
            "1/x-y", "ln(x)-y", "x^-1-y", "tan(x)-y", "exp(x*40)-y", "ln(x*y)",
            "y-1/(x*y)", "ln(x)-y {x<3}", "{y<0:1/y, ln(x)}-x",
        ];
        let context = Context::default();
        let mut pts: Vec<(f64, f64)> = Vec::new();
        for i in -12..=12 {
            for j in -12..=12 {
                pts.push((i as f64 * 0.5, j as f64 * 0.5));
            }
        }
        pts.push((std::f64::consts::FRAC_PI_2, 0.0));
        pts.push((-0.0, 0.0));
        let (xs, ys): (Vec<f64>, Vec<f64>) = pts.iter().copied().unzip();
        let (mut out, mut ok) = (Vec::new(), Vec::new());
        for source in sources {
            let expr = compile_restricted(source).unwrap();
            let Some(fast) = expr.fast_for(&[("x", 0.0), ("y", 0.0)], false, &context) else {
                continue;
            };
            if fast.inputs.len() != 2 {
                continue;
            }
            let block = eval_grid_block(fast, &xs, &ys, &mut out, &mut ok).unwrap();
            for ((x, y), got) in pts.iter().zip(block) {
                let scalar = fast.eval(&[("x", *x), ("y", *y)]).ok();
                assert_eq!(
                    scalar.map(f64::to_bits),
                    got.map(f64::to_bits),
                    "{source} at ({x}, {y})"
                );
            }
        }
    }
}
