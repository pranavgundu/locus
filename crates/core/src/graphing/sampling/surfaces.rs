use super::{
    Context, GraphExpression, GraphKind, GraphOutput, InequalityRelation, Point, SamplingOptions,
    SurfaceTriangle3d, Vec3, Viewport, clipped_inequality_mesh, compile, compile_restricted,
    empty_output, eval_color, eval_restricted, restricted_value, height_surface, implicit_surface, sphere_mesh,
    valid_interval,
};
use crate::expression::Value;
use crate::graphing::surfaces::restricted_block;
use crate::graphing::{ColorField, RestrictedExpression, clip_to_region};

pub(super) fn sample(
    g: &GraphExpression,
    viewport: Viewport,
    o: SamplingOptions,
    mut graph_context: Context,
    context: &Context,
) -> Result<GraphOutput, String> {
    let mut out = empty_output(&g.id);
    match &g.kind {
        GraphKind::HeightSurface3d { expression } => {
            let field = compile_restricted(expression)?;
            out.surface_triangles = height_surface(&field, viewport, &mut graph_context)?;
        }
        GraphKind::ImplicitSurface3d {
            expression,
            color_expression,
        } => {
            let z_range = cube_z_range(viewport, o)?;
            let field = compile_restricted(expression)?;
            let field = match field.expression.zero_set_residual(&graph_context) {
                Some(residual) => field.with_expression(residual),
                None => field,
            };
            let color = color_expression.as_ref().map(|s| compile(s).map(ColorField::from)).transpose()?;
            // A restriction cuts the surface; it does not make the field undefined
            // around it, which would leave a thin band of cells with no surface.
            let split = field.split_region();
            let (surface, region) = match &split {
                Some((free, region)) => (free, Some(region)),
                None => (&field, None),
            };
            // An equality restriction (f=0 {g=0}) is a space curve: the intersection of
            // two implicit surfaces. Point-sampling a surface against an equality region
            // keeps almost nothing, so solve the two zero-sets together instead.
            if let Some((eq_group, eq_source)) = field.equalities.first() {
                let eq = compile_restricted(eq_source)?;
                let eq = match eq.expression.zero_set_residual(&graph_context) {
                    Some(residual) => eq.with_expression(residual),
                    None => eq,
                };
                let other_region = field.region_without(Some(*eq_group));
                let curves = implicit_space_curve(
                    surface,
                    &eq,
                    viewport,
                    z_range,
                    o.implicit_surface_resolution,
                    &mut graph_context,
                )?;
                out.space_segments = match other_region {
                    Some(region) => clip_curves_to_region(curves, &region, &mut graph_context),
                    None => curves,
                };
                // Keep a faint surface? no: the request is for the curve.
                return Ok(out);
            }
            let triangles = implicit_surface(
                surface,
                color.as_ref(),
                viewport,
                z_range,
                o.implicit_surface_resolution,
                &mut graph_context,
            )?;
            out.surface_triangles = match region {
                Some(region) => clip_to_region(triangles, |p| holds(region, p, &mut graph_context)),
                None => triangles,
            };
        }
        GraphKind::Inequality3d {
            expression,
            relation,
        } => {
            let field = compile_restricted(expression)?;
            out.surface_triangles =
                inequality_solid(&field, *relation, viewport, o, &mut graph_context)?;
        }
        GraphKind::Sphere3d {
            sphere,
            color_expression,
        } => {
            let color = color_expression.as_ref().map(|s| compile(s).map(ColorField::from)).transpose()?;
            out.surface_triangles = sphere_mesh(
                *sphere,
                color.as_ref(),
                o.implicit_surface_resolution,
                context,
            )?;
        }
        GraphKind::Triangle3d {
            triangle,
            color_expression,
        } => {
            if triangle.vertices.iter().any(|vertex| !vertex.is_finite()) {
                return Err("triangle coordinates must be finite".into());
            }
            let color = color_expression.as_ref().map(|s| compile(s).map(ColorField::from)).transpose()?;
            let colors = color.as_ref().map(|color| {
                triangle.vertices.map(|point| {
                    eval_color(
                        color,
                        &[("x", point.x), ("y", point.y), ("z", point.z)],
                        &mut graph_context,
                    )
                    .ok()
                })
            });
            let colors = colors.and_then(|colors| match colors {
                [Some(a), Some(b), Some(c)] => Some([a, b, c]),
                _ => None,
            });
            out.surface_triangles.push(SurfaceTriangle3d {
                vertices: triangle.vertices,
                colors,
                normals: None,
            });
        }
        GraphKind::ParametricSurface3d {
            x_expression,
            y_expression,
            z_expression,
            u_parameter,
            v_parameter,
            u_start,
            u_end,
            v_start,
            v_end,
            color_expression,
        } => {
            let (ua, ub) = valid_interval(*u_start, *u_end)?;
            let (va, vb) = valid_interval(*v_start, *v_end)?;
            let n = o.contour_resolution;
            let ex = compile_restricted(x_expression)?;
            let ey = compile_restricted(y_expression)?;
            let ez = compile_restricted(z_expression)?;
            let ec = color_expression.as_ref().map(|e| compile(e).map(ColorField::from)).transpose()?;
            let mut color_context = context.clone();
            let side = n + 1;
            // The lattice's parameter columns, then each coordinate over the whole lattice (one
            // block evaluation where the field has a fast program), then the color channels.
            let mut us = Vec::with_capacity(side * side);
            let mut vs = Vec::with_capacity(side * side);
            for j in 0..side {
                let v = va + (vb - va) * j as f64 / n as f64;
                for i in 0..side {
                    us.push(ua + (ub - ua) * i as f64 / n as f64);
                    vs.push(v);
                }
            }
            let names = [u_parameter.as_str(), v_parameter.as_str()];
            let mut coordinate = |field: &RestrictedExpression| -> Vec<Option<f64>> {
                let probe = [(names[0], 0.0), (names[1], 0.0)];
                match field.fast_for(&probe, false, &graph_context) {
                    Some(fast) => restricted_block(fast, &[&us, &vs]),
                    None => (0..us.len())
                        .map(|l| {
                            eval_restricted(
                                field,
                                &[(names[0], us[l]), (names[1], vs[l])],
                                &mut graph_context,
                                false,
                            )
                            .ok()
                        })
                        .collect(),
                }
            };
            let (gx, gy, gz) = (coordinate(&ex), coordinate(&ey), coordinate(&ez));
            let grid: Vec<Option<Vec3>> = (0..side * side)
                .map(|l| match (gx[l], gy[l], gz[l]) {
                    (Some(x), Some(y), Some(z)) => Some(Vec3 { x, y, z }),
                    _ => None,
                })
                .collect();
            let mut colors = vec![None; side * side];
            if let Some(c) = &ec {
                let lanes: Vec<usize> = (0..side * side).filter(|&l| grid[l].is_some()).collect();
                let column = |f: &dyn Fn(usize) -> f64| -> Vec<f64> { lanes.iter().map(|&l| f(l)).collect() };
                let px = column(&|l| grid[l].unwrap().x);
                let py = column(&|l| grid[l].unwrap().y);
                let pz = column(&|l| grid[l].unwrap().z);
                let pu = column(&|l| us[l]);
                let pv = column(&|l| vs[l]);
                let values = c.evaluate_block(
                    &["x", "y", "z", names[0], names[1]],
                    &[&px, &py, &pz, &pu, &pv],
                    &mut color_context,
                );
                for (&l, value) in lanes.iter().zip(values) {
                    colors[l] = match value {
                        Ok(Value::Color(color)) => Some(*color),
                        _ => None,
                    };
                }
            }
            for j in 0..n {
                for i in 0..n {
                    let (a, b, c, d) = (
                        j * side + i,
                        j * side + i + 1,
                        (j + 1) * side + i + 1,
                        (j + 1) * side + i,
                    );
                    if let (Some(a), Some(b), Some(c), Some(d)) =
                        (grid[a], grid[b], grid[c], grid[d])
                    {
                        out.surface_triangles.push(SurfaceTriangle3d {
                            vertices: [a, b, c],
                            colors: match (
                                colors[j * side + i],
                                colors[j * side + i + 1],
                                colors[(j + 1) * side + i + 1],
                            ) {
                                (Some(a), Some(b), Some(c)) => Some([a, b, c]),
                                _ => None,
                            },
                            normals: None,
                        });
                        out.surface_triangles.push(SurfaceTriangle3d {
                            vertices: [a, c, d],
                            colors: match (
                                colors[j * side + i],
                                colors[(j + 1) * side + i + 1],
                                colors[(j + 1) * side + i],
                            ) {
                                (Some(a), Some(b), Some(c)) => Some([a, b, c]),
                                _ => None,
                            },
                            normals: None,
                        });
                    }
                }
            }
        }

        _ => return Err("graph routed to the wrong sampling family".into()),
    }
    Ok(out)
}

/// The 3D view sends its box as the x and y bounds and the z bounds in the options. Without
/// z bounds z spans the same interval as x (the cube), so a surface fills the cube at every
/// zoom instead of stopping at a fixed height.
fn cube_z_range(viewport: Viewport, o: SamplingOptions) -> Result<(f64, f64), String> {
    match (o.z_min, o.z_max) {
        (Some(lo), Some(hi)) => valid_interval(lo, hi),
        (None, None) => valid_interval(viewport.x_min, viewport.x_max),
        _ => Err("z_min and z_max must be given together".into()),
    }
}

/// A 3D inequality as a solid clipped to the view cube: the boundary surface inside the cube,
/// plus each cube face where the inequality holds.
fn inequality_solid(
    field: &crate::graphing::RestrictedExpression,
    relation: InequalityRelation,
    viewport: Viewport,
    o: SamplingOptions,
    context: &mut Context,
) -> Result<Vec<SurfaceTriangle3d>, String> {
    let z_range = cube_z_range(viewport, o)?;
    let resolution = o.implicit_surface_resolution;
    let mut triangles = match field.split_region() {
        None => implicit_surface(field, None, viewport, z_range, resolution, context)?,
        // A restricted solid is the inequality's solid cut by the restriction: its
        // boundary surface where the restriction holds, closed by a cap on each
        // restriction boundary where the inequality holds.
        Some((free, region)) => {
            let surface = implicit_surface(&free, None, viewport, z_range, resolution, context)?;
            let mut solid = clip_to_region(surface, |p| holds(&region, p, context));
            let within = |value: f64| match relation {
                InequalityRelation::Less | InequalityRelation::LessOrEqual => value <= 0.0,
                InequalityRelation::Greater | InequalityRelation::GreaterOrEqual => value >= 0.0,
            };
            for (group, boundary) in &field.boundaries {
                let Ok(plane) = compile_restricted(boundary) else {
                    continue;
                };
                // The cap lies on this group's boundary, so only the other groups clip it.
                let Some(others) = field.region_without(Some(*group)) else {
                    continue;
                };
                let cap = implicit_surface(&plane, None, viewport, z_range, resolution, context)?;
                solid.extend(clip_to_region(cap, |p| {
                    holds(&others, p, context)
                        && eval_restricted(&free, &[("x", p.x), ("y", p.y), ("z", p.z)], context, false)
                            .is_ok_and(within)
                }));
            }
            solid
        }
    };
    // The renderer clips surfaces at the cube; caps sit a hair inside it so they survive.
    let inset = 1e-4
        * (viewport.x_max - viewport.x_min)
            .abs()
            .min((viewport.y_max - viewport.y_min).abs())
            .min((z_range.1 - z_range.0).abs())
            .max(f64::MIN_POSITIVE);
    let (x, y, z) = (
        (viewport.x_min, viewport.x_max),
        (viewport.y_min, viewport.y_max),
        z_range,
    );
    // Each face fixes one axis; the other two span a 2D viewport in (a, b).
    for axis in 0..3 {
        let (a, b, fixed) = match axis {
            0 => (y, z, x),
            1 => (x, z, y),
            _ => (x, y, z),
        };
        let plane = Viewport {
            x_min: a.0,
            x_max: a.1,
            y_min: b.0,
            y_max: b.1,
        };
        for value in [fixed.0 + inset, fixed.1 - inset] {
            let at = |p: Point| match axis {
                0 => Vec3 {
                    x: value,
                    y: p.x,
                    z: p.y,
                },
                1 => Vec3 {
                    x: p.x,
                    y: value,
                    z: p.y,
                },
                _ => Vec3 {
                    x: p.x,
                    y: p.y,
                    z: value,
                },
            };
            let cap = clipped_inequality_mesh(plane, o.contour_resolution, relation, |p, q| {
                let point = at(Point { x: p, y: q });
                restricted_value(
                    field,
                    &[("x", point.x), ("y", point.y), ("z", point.z)],
                    context,
                    false,
                )
            });
            triangles.extend(cap.into_iter().map(|[p, q, r]| SurfaceTriangle3d {
                vertices: [at(p), at(q), at(r)],
                colors: None,
                normals: None,
            }));
        }
    }
    Ok(triangles)
}

/// Whether a point lies in a restriction region (see `RestrictedExpression::split_region`).
fn holds(region: &RestrictedExpression, p: Vec3, context: &mut Context) -> bool {
    eval_restricted(region, &[("x", p.x), ("y", p.y), ("z", p.z)], context, false).is_ok()
}

fn clip_curves_to_region(
    curves: Vec<Vec<Vec3>>,
    region: &RestrictedExpression,
    context: &mut Context,
) -> Vec<Vec<Vec3>> {
    let mut out = Vec::new();
    for curve in curves {
        let mut run = Vec::new();
        for p in curve {
            if holds(region, p, context) {
                run.push(p);
            } else if run.len() > 1 {
                out.push(std::mem::take(&mut run));
            } else {
                run.clear();
            }
        }
        if run.len() > 1 { out.push(run); }
    }
    out
}

fn implicit_space_curve(
    f: &RestrictedExpression,
    g: &RestrictedExpression,
    viewport: Viewport,
    z_range: (f64, f64),
    resolution: usize,
    context: &mut Context,
) -> Result<Vec<Vec<Vec3>>, String> {
    let n = resolution.max(8);
    let side = n + 1;
    let dx = (viewport.x_max - viewport.x_min) / n as f64;
    let dy = (viewport.y_max - viewport.y_min) / n as f64;
    let dz = (z_range.1 - z_range.0) / n as f64;
    let mut fv = vec![None; side * side * side];
    let mut gv = vec![None; side * side * side];
    let mut points = vec![Vec3::default(); side * side * side];
    let index = |i: usize, j: usize, k: usize| (k * side + j) * side + i;
    for k in 0..side {
        let z = z_range.0 + k as f64 * dz;
        for j in 0..side {
            let y = viewport.y_min + j as f64 * dy;
            for i in 0..side {
                let x = viewport.x_min + i as f64 * dx;
                let at = index(i, j, k);
                points[at] = Vec3 { x, y, z };
                let vars = [("x", x), ("y", y), ("z", z)];
                fv[at] = restricted_value(f, &vars, context, false);
                gv[at] = restricted_value(g, &vars, context, false);
            }
        }
    }
    const CUBE: [[usize; 3]; 8] = [
        [0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0],
        [0, 0, 1], [1, 0, 1], [1, 1, 1], [0, 1, 1],
    ];
    const TETRAHEDRA: [[usize; 4]; 6] = [
        [0, 5, 1, 6], [0, 1, 2, 6], [0, 2, 3, 6],
        [0, 3, 7, 6], [0, 7, 4, 6], [0, 4, 5, 6],
    ];
    let mut segments: Vec<[Vec3; 2]> = Vec::new();
    let eval_f = |p: Vec3, context: &mut Context| restricted_value(f, &[("x", p.x), ("y", p.y), ("z", p.z)], context, false);
    let eval_g = |p: Vec3, context: &mut Context| restricted_value(g, &[("x", p.x), ("y", p.y), ("z", p.z)], context, false);

    for k in 0..n {
        for j in 0..n {
            for i in 0..n {
                let corner = CUBE.map(|o| index(i + o[0], j + o[1], k + o[2]));
                if corner.iter().any(|idx| fv[*idx].is_none() || gv[*idx].is_none()) { continue; }
                for tetra in TETRAHEDRA {
                    let idx = tetra.map(|t| corner[t]);
                    let p = idx.map(|id| points[id]);
                    let vf = idx.map(|id| fv[id].unwrap());
                    let vg = idx.map(|id| gv[id].unwrap());
                    let fmin = vf.iter().copied().fold(f64::INFINITY, f64::min);
                    let fmax = vf.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                    let gmin = vg.iter().copied().fold(f64::INFINITY, f64::min);
                    let gmax = vg.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                    if fmin > 0.0 || fmax < 0.0 || gmin > 0.0 || gmax < 0.0 { continue; }
                    // Linear approximation: solve f=0 and g=0 as planes over tetra.
                    // Find two intersection points on tetra faces/edges.
                    let mut hits: Vec<Vec3> = Vec::new();
                    // Check edges of tetra for points where linear f,g imply crossing.
                    // Use face intersections: for each face (3 verts) solve linear system.
                    const FACES: [[usize; 3]; 4] = [[0,1,2],[0,1,3],[0,2,3],[1,2,3]];
                    for face in FACES {
                        let a=face[0]; let b=face[1]; let c=face[2];
                        // barycentric-like solve for w_a,w_b,w_c >=0 sum 1 with f=0,g=0
                        // param by u,v: p = pa + u*(pb-pa) + v*(pc-pa), u>=0,v>=0,u+v<=1
                        let fa0=vf[a]; let fb0=vf[b]; let fc0=vf[c];
                        let ga0=vg[a]; let gb0=vg[b]; let gc0=vg[c];
                        let dfu = fb0-fa0; let dfv = fc0-fa0;
                        let dgu = gb0-ga0; let dgv = gc0-ga0;
                        let det = dfu*dgv - dfv*dgu;
                        if det.abs() < 1e-12 { continue; }
                        let u = (-fa0*dgv + dfv*ga0) / det;
                        let v = (dfu*(-ga0) - (-fa0)*dgu) / det;
                        if u >= -1e-6 && v >= -1e-6 && u+v <= 1.0+1e-6 {
                            let u=u.clamp(0.0,1.0); let v=v.clamp(0.0,1.0-u);
                            let mut pt = Vec3 {
                                x: p[a].x + u*(p[b].x-p[a].x) + v*(p[c].x-p[a].x),
                                y: p[a].y + u*(p[b].y-p[a].y) + v*(p[c].y-p[a].y),
                                z: p[a].z + u*(p[b].z-p[a].z) + v*(p[c].z-p[a].z),
                            };
                            // refine a bit toward both zero sets
                            for _ in 0..8 {
                                let Some(fv0) = eval_f(pt, context) else { break; };
                                let Some(gv0) = eval_g(pt, context) else { break; };
                                if fv0.abs() < 1e-7 && gv0.abs() < 1e-7 { break; }
                                // gradient step in face plane
                                let h = dx.abs().min(dy.abs()).min(dz.abs()) * 0.25;
                                let grad = |eval: &dyn Fn(Vec3,&mut Context)->Option<f64>, context: &mut Context, pt: Vec3| -> Option<Vec3> {
                                    let ex = (eval(Vec3{x:pt.x+h,..pt}, context)? - eval(Vec3{x:pt.x-h,..pt}, context)?) / (2.0*h);
                                    let ey = (eval(Vec3{y:pt.y+h,..pt}, context)? - eval(Vec3{y:pt.y-h,..pt}, context)?) / (2.0*h);
                                    let ez = (eval(Vec3{z:pt.z+h,..pt}, context)? - eval(Vec3{z:pt.z-h,..pt}, context)?) / (2.0*h);
                                    Some(Vec3{x:ex,y:ey,z:ez})
                                };
                                // Need to satisfy two equations; use least-squares/newton-ish step.
                                let gf = match grad(&eval_f, context, pt) { Some(v)=>v, None=>break };
                                let gg = match grad(&eval_g, context, pt) { Some(v)=>v, None=>break };
                                // Solve for delta in span of gf,gg: J*delta = -[fv0,gv0]
                                let a11 = gf.x*gf.x+gf.y*gf.y+gf.z*gf.z;
                                let a12 = gf.x*gg.x+gf.y*gg.y+gf.z*gg.z;
                                let a22 = gg.x*gg.x+gg.y*gg.y+gg.z*gg.z;
                                let det2 = a11*a22-a12*a12;
                                if det2.abs() < 1e-18 { break; }
                                let b1 = -(gf.x*0.0+fv0); // wrong; fix below
                                let _ = b1;
                                let rhs1 = -fv0; let rhs2 = -gv0;
                                // delta = alpha*gf + beta*gg
                                let alpha = (rhs1*a22 - rhs2*a12)/det2;
                                let beta = (a11*rhs2 - a12*rhs1)/det2;
                                let delta = Vec3 { x: alpha*gf.x + beta*gg.x, y: alpha*gf.y + beta*gg.y, z: alpha*gf.z + beta*gg.z };
                                let dn = (delta.x*delta.x+delta.y*delta.y+delta.z*delta.z).sqrt();
                                if dn < 1e-9 { break; }
                                let step = if dn > h*2.0 { h*2.0/dn } else { 1.0 };
                                pt = Vec3 { x: pt.x + delta.x*step, y: pt.y + delta.y*step, z: pt.z + delta.z*step };
                            }
                            let tol = dx.abs().min(dy.abs()).min(dz.abs()) * 0.25;
                            if pt.is_finite() && !hits.iter().any(|q: &Vec3| (*q - pt).norm() < 1e-6 * tol) {
                                hits.push(pt);
                            }
                        }
                    }
                    if hits.len() == 2 {
                        segments.push([hits[0], hits[1]]);
                    } else if hits.len() > 2 {
                        // pick farthest pair
                        let mut best = ([hits[0], hits[1]], 0.0f64);
                        for a in 0..hits.len() { for b in (a+1)..hits.len() {
                            let d = (hits[a]-hits[b]).norm();
                            if d > best.1 { best = ([hits[a], hits[b]], d); }
                        }}
                        segments.push(best.0);
                    }
                }
            }
        }
    }
    // stitch segments into polylines
    let eps = (dx.abs()+dy.abs()+dz.abs()) * 1e-4;
    let mut used = vec![false; segments.len()];
    let mut curves: Vec<Vec<Vec3>> = Vec::new();
    for i in 0..segments.len() {
        if used[i] { continue; }
        used[i] = true;
        let mut curve = vec![segments[i][0], segments[i][1]];
        loop {
            let mut extended = false;
            let end = *curve.last().unwrap();
            for j in 0..segments.len() {
                if used[j] { continue; }
                let [a,b] = segments[j];
                if (a-end).norm() <= eps { curve.push(b); used[j]=true; extended=true; break; }
                if (b-end).norm() <= eps { curve.push(a); used[j]=true; extended=true; break; }
            }
            if !extended { break; }
        }
        // also extend front
        loop {
            let mut extended = false;
            let start = curve[0];
            for j in 0..segments.len() {
                if used[j] { continue; }
                let [a,b] = segments[j];
                if (b-start).norm() <= eps { curve.insert(0,a); used[j]=true; extended=true; break; }
                if (a-start).norm() <= eps { curve.insert(0,b); used[j]=true; extended=true; break; }
            }
            if !extended { break; }
        }
        if curve.len() > 1 { curves.push(curve); }
    }
    Ok(curves)
}
