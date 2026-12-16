use super::{
    FillBoundary, ImplicitShader, InequalityRelation, RestrictedExpression, Viewport,
    region_boundary_constraints,
};
use crate::expression::{AngleMode, Context, FastProgram, FillRelation, compile};

/// Float32 coordinates must retain substantially subpixel resolution. The
/// phase compiler handles polynomial trig arguments separately in f64.
fn coordinates_resolve(viewport: Viewport) -> bool {
    let span = (viewport.x_max - viewport.x_min)
        .abs()
        .min((viewport.y_max - viewport.y_min).abs());
    let coord = viewport
        .x_min
        .abs()
        .max(viewport.x_max.abs())
        .max(viewport.y_min.abs())
        .max(viewport.y_max.abs());
    coord * f32::EPSILON as f64 <= span / 32768.0
}

fn view_box(viewport: Viewport) -> [(f64, f64); 2] {
    [
        (viewport.x_min, viewport.x_max),
        (viewport.y_min, viewport.y_max),
    ]
}

/// Why a graph is drawn on the CPU, as a clause that follows "drawn on the CPU because".
pub(super) type Declined = String;
fn decline<T>(value: Option<T>, reason: &str) -> Result<T, Declined> {
    value.ok_or_else(|| reason.to_string())
}
const TOO_FAR: &str = "the view is too far from the origin, or too zoomed in, for single-precision GPU math";
const NOT_COMPILABLE: &str = "it uses something the fast evaluator does not support";
const JUMPS: &str = "it has jumps (floor, mod, piecewise, sign...)";
const RANGE: &str = "its values may leave single-precision range in this view";

/// The restriction groups of `expr` as proven fast programs.
///
/// Every condition must be a boolean program with no jumps whose interval bounds prove it
/// defined and float32-safe over the view (the CPU reads an undefined condition as false,
/// which an `Or` of shader samples would not reproduce). Equality restrictions (`a=b`, a
/// measure-zero set the CPU draws as a boundary) stay on the CPU.
fn restriction_programs(
    expr: &RestrictedExpression,
    viewport: Viewport,
    context: &Context,
) -> Result<Vec<Vec<FastProgram>>, Declined> {
    if !expr.equalities.is_empty() {
        return Err("a restriction is an equality, which is drawn as a boundary".into());
    }
    let bounds = view_box(viewport);
    let proven = |condition: &crate::expression::CompiledExpression| -> Result<FastProgram, Declined> {
        let program = decline(
            FastProgram::compile(condition, &["x", "y"], &[], context),
            "a restriction uses something the fast evaluator does not support",
        )?;
        let ok = program.is_bool()
            && !program.has_jumps()
            && program.shader_safe(&bounds)
            && program.contour_bound_info(&bounds).is_some_and(|info| info.defined);
        if ok {
            Ok(program)
        } else {
            Err("a restriction ({...}) cannot be proven defined everywhere in view".into())
        }
    };
    expr.restrictions
        .iter()
        .map(|group| group.iter().map(&proven).collect::<Result<Vec<_>, _>>())
        .collect()
}

fn as_groups(programs: &[Vec<FastProgram>]) -> Vec<Vec<&FastProgram>> {
    programs.iter().map(|g| g.iter().collect()).collect()
}

/// The restriction groups as one mask program; `None` inside `Ok` when unrestricted.
fn restriction_mask(restrictions: &[Vec<FastProgram>]) -> Result<Option<locus_shader::Program>, Declined> {
    if restrictions.is_empty() {
        return Ok(None);
    }
    FastProgram::restriction_shader(&as_groups(restrictions), 256)
        .map(Some)
        .map_err(|e| format!("its restriction does not fit the shader ({e})"))
}

/// GPU rendering is explicit: geometry consumers keep the f64 contour path.
pub(super) fn expression_shader_for(
    expr: &RestrictedExpression,
    viewport: Viewport,
    context: &Context,
) -> Result<ImplicitShader, Declined> {
    if !coordinates_resolve(viewport) {
        return Err(TOO_FAR.into());
    }
    let restrictions = restriction_programs(expr, viewport, context)?;
    let mask = restriction_mask(&restrictions)?;
    let fast = decline(FastProgram::compile(&expr.expression, &["x", "y"], &[], context), NOT_COMPILABLE)?;
    if fast.is_bool() {
        return Err("it is a condition, not an equation".into());
    }
    if fast.has_jumps() {
        return Err(JUMPS.into());
    }
    let bounds = view_box(viewport);
    if !fast.shader_safe(&bounds) {
        return Err(RANGE.into());
    }
    if fast.bound(&bounds).is_some_and(|b| !b.may_be_zero()) {
        return Err("it does not reach zero anywhere in this view".into());
    }
    let program = fast.zero_set_shader(256).map_err(|e| format!("it does not fit the shader ({e})"))?;
    Ok(ImplicitShader::Expression {
        program,
        mask,
        polar: false,
    })
}

/// The zero set of a numeric field as a boundary stroke. An error when the field is not
/// shader-eligible; `Ok(None)` when it provably never reaches zero in the view (nothing to stroke).
fn boundary_of(
    field: &FastProgram,
    viewport: Viewport,
    style: Option<super::BoundaryStyle>,
    mask: Option<&locus_shader::Program>,
) -> Result<Option<FillBoundary>, Declined> {
    let bounds = view_box(viewport);
    if field.is_bool() {
        return Err("its boundary is a condition, not an equation".into());
    }
    if field.has_jumps() {
        return Err(format!("its boundary field: {JUMPS}"));
    }
    if !field.shader_safe(&bounds) {
        return Err(format!("its boundary field: {RANGE}"));
    }
    if field.bound(&bounds).is_some_and(|b| !b.may_be_zero()) {
        return Ok(None);
    }
    let program = field.zero_set_shader(256).map_err(|e| format!("its boundary does not fit the shader ({e})"))?;
    Ok(Some(FillBoundary {
        program,
        style,
        mask: mask.cloned(),
    }))
}

/// `y < f(x)` style inequalities: a fill predicate plus the zero set of the field
/// (`lhs - rhs`) as its boundary. The field may be undefined over parts of the view
/// (undefined is outside, on the CPU and here). Jumps, unsafe float32 ranges and
/// restrictions that are not provably defined stay on the CPU.
///
/// With `lines_hidden` (the row's boundary is not drawn) no stroke is needed, so the two
/// reasons a boundary could not be drawn no longer apply: a strict relation (a dashed stroke)
/// and a field with jumps (a stroke cannot project onto a jump). The predicate itself is
/// evaluated pixel by pixel, so it only has to be float32-safe over the view.
pub(super) fn inequality_shader_for(
    expr: &RestrictedExpression,
    relation: InequalityRelation,
    viewport: Viewport,
    context: &Context,
    lines_hidden: bool,
) -> Result<ImplicitShader, Declined> {
    // The stroke pass cannot dash an arbitrary zero set: strict relations
    // (dashed boundaries) stay on the CPU.
    if !lines_hidden
        && !matches!(
            relation,
            InequalityRelation::LessOrEqual | InequalityRelation::GreaterOrEqual
        )
    {
        return Err("a strict inequality (< or >) has a dashed boundary, which the GPU cannot draw; use <= or >= for the fast path".into());
    }
    if !coordinates_resolve(viewport) {
        return Err(TOO_FAR.into());
    }
    let restrictions = restriction_programs(expr, viewport, context)?;
    let field = decline(FastProgram::compile(&expr.expression, &["x", "y"], &[], context), NOT_COMPILABLE)?;
    let mask = restriction_mask(&restrictions)?;
    let boundary = if lines_hidden {
        if field.is_bool() {
            return Err("its boundary is a condition, not an equation".into());
        }
        if !field.shader_safe(&view_box(viewport)) {
            return Err(RANGE.into());
        }
        None
    } else {
        boundary_of(&field, viewport, None, mask.as_ref())?
    };
    let relation = match relation {
        InequalityRelation::Less => FillRelation::Less,
        InequalityRelation::LessOrEqual => FillRelation::LessOrEqual,
        InequalityRelation::Greater => FillRelation::Greater,
        InequalityRelation::GreaterOrEqual => FillRelation::GreaterOrEqual,
    };
    let predicate = field
        .fill_shader(Some(relation), &as_groups(&restrictions), 256)
        .map_err(|e| format!("its fill does not fit the shader ({e})"))?;
    Ok(ImplicitShader::Fill {
        predicate,
        boundaries: boundary.into_iter().collect(),
    })
}

/// A boolean region predicate (`x>0 and y<1`): a fill predicate plus one boundary
/// stroke per comparison, styled as `region_boundary_constraints` does for the
/// CPU. Requires every comparison of the predicate to have a boundary (so nothing
/// the CPU strokes is lost), and each comparison field to be eligible.
pub(super) fn region_shader_for(
    expr: &RestrictedExpression,
    source: &str,
    viewport: Viewport,
    context: &Context,
) -> Result<ImplicitShader, Declined> {
    if !coordinates_resolve(viewport) {
        return Err(TOO_FAR.into());
    }
    let restrictions = restriction_programs(expr, viewport, context)?;
    let predicate_program = decline(FastProgram::compile(&expr.expression, &["x", "y"], &[], context), NOT_COMPILABLE)?;
    if !predicate_program.is_bool() {
        return Err("it is not a condition".into());
    }
    if predicate_program.has_jumps() {
        return Err(JUMPS.into());
    }
    if !predicate_program.shader_safe(&view_box(viewport)) {
        return Err(RANGE.into());
    }
    let constraints = region_boundary_constraints(source);
    if constraints.is_empty() || constraints.len() != predicate_program.comparison_count() {
        return Err("one of its comparisons has no boundary the GPU can stroke".into());
    }
    if constraints.iter().any(|(_, style)| *style != super::BoundaryStyle::Solid) {
        return Err("it has a dashed boundary, which the GPU cannot draw".into());
    }
    let mask = restriction_mask(&restrictions)?;
    let mut boundaries = Vec::new();
    for (field, style) in constraints {
        let field = decline(
            compile(&field).ok().and_then(|c| FastProgram::compile(&c, &["x", "y"], &[], context)),
            "one of its boundaries uses something the fast evaluator does not support",
        )?;
        if let Some(boundary) = boundary_of(&field, viewport, Some(style), mask.as_ref())? {
            boundaries.push(boundary);
        }
    }
    let predicate = predicate_program
        .fill_shader(None, &as_groups(&restrictions), 256)
        .map_err(|e| format!("its fill does not fit the shader ({e})"))?;
    Ok(ImplicitShader::Fill {
        predicate,
        boundaries,
    })
}

/// Polar-implicit `F(r, theta) = 0` (as the CPU polar contour evaluates it, with
/// `r = hypot(x, y)` and `theta` the principal angle in `[-pi, pi]`, in degrees
/// for `AngleMode::Degrees`) as a Cartesian zero set. Restrictions, jumps and
/// anything not proven float32-safe over the view and the angle range stay on the CPU.
pub(super) fn polar_shader_for(
    expr: &RestrictedExpression,
    parameter: &str,
    viewport: Viewport,
    context: &Context,
) -> Result<ImplicitShader, Declined> {
    if !coordinates_resolve(viewport) {
        return Err(TOO_FAR.into());
    }
    if !expr.restrictions.is_empty() {
        return Err("a polar graph with a restriction ({...}) is drawn on the CPU".into());
    }
    let mut names = vec!["x", "y", "r", "theta"];
    if !names.contains(&parameter) {
        names.push(parameter);
    }
    let fast = decline(FastProgram::compile(&expr.expression, &names, &[], context), NOT_COMPILABLE)?;
    if fast.is_bool() {
        return Err("it is a condition, not an equation".into());
    }
    if fast.has_jumps() {
        return Err(JUMPS.into());
    }
    let degrees = context.angle_mode == AngleMode::Degrees;
    let pi = if degrees { 180.0 } else { std::f64::consts::PI };
    // The farthest and nearest points of the view from the origin bound r.
    let near = |lo: f64, hi: f64| if lo <= 0.0 && hi >= 0.0 { 0.0 } else { lo.abs().min(hi.abs()) };
    let far = |lo: f64, hi: f64| lo.abs().max(hi.abs());
    let r_lo = near(viewport.x_min, viewport.x_max).hypot(near(viewport.y_min, viewport.y_max));
    let r_hi = far(viewport.x_min, viewport.x_max).hypot(far(viewport.y_min, viewport.y_max));
    // The principal angle of f32 rounding may land a hair outside [-pi, pi].
    let theta = (-pi * 1.001, pi * 1.001);
    let boxes: Vec<(f64, f64)> = names
        .iter()
        .map(|name| match *name {
            "x" => (viewport.x_min, viewport.x_max),
            "y" => (viewport.y_min, viewport.y_max),
            "r" => (r_lo, r_hi),
            _ => theta,
        })
        .collect();
    if !fast.shader_safe(&boxes) {
        return Err(RANGE.into());
    }
    let program = fast
        .polar_zero_set_shader(&names, parameter, degrees, 256)
        .map_err(|e| format!("it does not fit the shader ({e})"))?;
    Ok(ImplicitShader::Expression {
        program,
        mask: None,
        polar: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graphing::compile_restricted;

    // The older tests below ask only whether the GPU took a graph; these keep that shape.
    fn inequality_shader_for(
        expr: &RestrictedExpression,
        relation: InequalityRelation,
        viewport: Viewport,
        context: &Context,
    ) -> Option<ImplicitShader> {
        super::inequality_shader_for(expr, relation, viewport, context, false).ok()
    }
    fn region_shader_for(expr: &RestrictedExpression, source: &str, viewport: Viewport, context: &Context) -> Option<ImplicitShader> {
        super::region_shader_for(expr, source, viewport, context).ok()
    }
    fn polar_shader_for(expr: &RestrictedExpression, parameter: &str, viewport: Viewport, context: &Context) -> Option<ImplicitShader> {
        super::polar_shader_for(expr, parameter, viewport, context).ok()
    }

    fn view() -> Viewport {
        Viewport {
            x_min: -4.0,
            x_max: 4.0,
            y_min: -3.0,
            y_max: 3.0,
        }
    }
    fn expression(source: &str) -> Option<ImplicitShader> {
        expression_shader_for(&compile_restricted(source).unwrap(), view(), &Context::default()).ok()
    }

    #[test]
    fn unrestricted_programs_are_unchanged_and_restrictions_become_a_mask() {
        let Some(ImplicitShader::Expression { program, mask: None, .. }) = expression("x^2+y^2-1")
        else {
            panic!("expected an unmasked shader")
        };
        let direct = FastProgram::compile(
            &compile("x^2+y^2-1").unwrap(),
            &["x", "y"],
            &[],
            &Context::default(),
        )
        .unwrap()
        .zero_set_shader(256)
        .unwrap();
        assert_eq!(program, direct);
        let Some(ImplicitShader::Expression {
            program: masked,
            mask: Some(mask),
            ..
        }) = expression("x^2+y^2-1 {y>0}")
        else {
            panic!("expected a mask")
        };
        assert_eq!(masked, direct);
        assert!(mask.function.contains("ls_gt"));
        assert_eq!(mask.inputs, 2);
        // AND across groups, OR within a group.
        let Some(ImplicitShader::Expression { mask: Some(mask), .. }) =
            expression("x^2+y^2-1 {y>0} {x<1 or x>2}")
        else {
            panic!("expected a mask")
        };
        // (comparison chains contribute their own ANDs)
        assert!(mask.function.contains("ls_and("), "{}", mask.function);
        assert_eq!(mask.function.matches("ls_or(").count(), 1, "{}", mask.function);
    }

    #[test]
    fn unproven_restrictions_stay_on_the_cpu() {
        // Possibly undefined, jump-valued, remainder, or equality restrictions.
        for source in [
            "x^2+y^2-1 {sqrt(y)>0}",
            "x^2+y^2-1 {floor(x)>0}",
            "x^2+y^2-1 {x % 3 > 0}",
            "x^2+y^2-1 {y=1}",
            "x^2+y^2-1 {1/y>0}",
        ] {
            assert!(expression(source).is_none(), "{source}");
        }
    }

    #[test]
    fn inequalities_fill_with_a_zero_set_boundary() {
        let context = Context::default();
        for (source, relation, op) in [
            ("y-x^2", InequalityRelation::LessOrEqual, "ls_le("),
            ("y-x^2", InequalityRelation::GreaterOrEqual, "ls_ge("),
            ("y-sqrt(x)", InequalityRelation::GreaterOrEqual, "ls_ge("),
        ] {
            let expr = compile_restricted(source).unwrap();
            let Some(ImplicitShader::Fill {
                predicate,
                boundaries,
            }) = inequality_shader_for(&expr, relation, view(), &context)
            else {
                panic!("{source}")
            };
            assert!(predicate.function.contains(op), "{source}");
            assert!(predicate.phases.is_empty(), "a fill predicate carries no phases (its numbers are uniforms)");
            assert_eq!(boundaries.len(), 1);
            assert!(boundaries[0].style.is_none());
        }
        let restricted = compile_restricted("y-x^2 {x>0}").unwrap();
        let Some(ImplicitShader::Fill { predicate, .. }) =
            inequality_shader_for(
                &restricted,
                InequalityRelation::LessOrEqual,
                view(),
                &context,
            )
        else {
            panic!("restricted inequality")
        };
        assert!(predicate.function.contains("ls_gt("));
        // Strict relations draw a dashed boundary, which the stroke pass cannot.
        let strict = compile_restricted("y-x^2").unwrap();
        for relation in [InequalityRelation::Less, InequalityRelation::Greater] {
            assert!(inequality_shader_for(&strict, relation, view(), &context).is_none());
        }
        // Jumps in the field and unproven restrictions fall back.
        for source in ["y-floor(x)", "y-(x % 2)", "y-x^2 {sqrt(x)>0}"] {
            let expr = compile_restricted(source).unwrap();
            assert!(
                inequality_shader_for(&expr, InequalityRelation::LessOrEqual, view(), &context)
                    .is_none(),
                "{source}"
            );
        }
    }

    #[test]
    fn regions_need_a_styled_boundary_for_every_comparison() {
        let context = Context::default();
        let shader = |source: &str| {
            let expr = compile_restricted(source).unwrap();
            region_shader_for(&expr, source, view(), &context)
        };
        let Some(ImplicitShader::Fill {
            predicate,
            boundaries,
        }) = shader("x>=0 and y<=1")
        else {
            panic!("region")
        };
        assert!(predicate.function.contains("ls_and("));
        assert_eq!(boundaries.len(), 2);
        assert_eq!(
            boundaries.iter().map(|b| b.style).collect::<Vec<_>>(),
            [
                Some(crate::graphing::BoundaryStyle::Solid),
                Some(crate::graphing::BoundaryStyle::Solid)
            ]
        );
        // A dashed comparison cannot be stroked by the shader pass.
        assert!(shader("x>0 and y<=1").is_none());
        // A comparison nested under parentheses has no CPU boundary constraint.
        assert!(shader("(x>0 or y>0) and y<1").is_none());
        assert!(shader("floor(x)>0 and y<1").is_none());
    }

    #[test]
    fn polar_implicit_fields_lower_through_the_principal_angle() {
        let polar = |source: &str, parameter: &str, context: &Context| {
            let expr = compile_restricted(source).unwrap();
            polar_shader_for(&expr, parameter, view(), context)
        };
        let radians = Context::default();
        let Some(ImplicitShader::Expression { program, mask: None, .. }) =
            polar("r-sin(3*theta)", "theta", &radians)
        else {
            panic!("polar")
        };
        assert_eq!(program.inputs, 2);
        assert!(program.function.contains("ls_atan2("));
        let Some(ImplicitShader::Expression { program: t, .. }) = polar("r-2*t", "t", &radians)
        else {
            panic!("named parameter")
        };
        assert!(t.function.contains("ls_atan2("));
        // Degrees convert the angle by 180/pi rather than scaling the argument.
        let degrees = Context {
            angle_mode: AngleMode::Degrees,
            ..Context::default()
        };
        let Some(ImplicitShader::Expression { program: d, .. }) =
            polar("r-sin(3*theta)", "theta", &degrees)
        else {
            panic!("degrees")
        };
        assert_ne!(d.function, program.function);
        // Jumps, restrictions and a parameter that shadows x, y or r stay on the CPU.
        assert!(polar("r-floor(theta)", "theta", &radians).is_none());
        assert!(polar("r-2 {theta>0}", "theta", &radians).is_none());
        assert!(polar("r-x", "r", &radians).is_none());
    }

    #[test]
    fn shader_protocol_is_additive() {
        let program = FastProgram::compile(
            &compile("x-y").unwrap(),
            &["x", "y"],
            &[],
            &Context::default(),
        )
        .unwrap()
        .zero_set_shader(64)
        .unwrap();
        let plain = ImplicitShader::Expression {
            program: program.clone(),
            mask: None,
            polar: false,
        };
        let json = serde_json::to_value(&plain).unwrap();
        assert!(json.get("mask").is_none() && json.get("polar").is_none());
        let polar = ImplicitShader::Expression {
            program: program.clone(),
            mask: None,
            polar: true,
        };
        let polar_json = serde_json::to_value(&polar).unwrap();
        assert_eq!(polar_json["polar"], true);
        assert_eq!(serde_json::from_value::<ImplicitShader>(polar_json).unwrap(), polar);
        assert_eq!(json["kind"], "expression");
        // A payload from an older engine (no mask) still deserializes.
        let back: ImplicitShader = serde_json::from_value(json).unwrap();
        assert_eq!(back, plain);
        let fill = ImplicitShader::Fill {
            predicate: program,
            boundaries: Vec::new(),
        };
        let json = serde_json::to_value(&fill).unwrap();
        assert_eq!(json["kind"], "fill");
        assert!(json.get("boundaries").is_none());
        assert_eq!(serde_json::from_value::<ImplicitShader>(json).unwrap(), fill);
    }

    fn with_slider(a: f64) -> Context {
        let mut context = Context::default();
        context.variables.insert("a".into(), crate::expression::Value::Number(a));
        context
    }

    /// Moving a slider that appears in a restriction or in a fill changes the numbers handed to the
    /// shader, never its text, so the driver program is compiled once.
    #[test]
    fn a_slider_in_a_restriction_or_fill_is_a_uniform_not_a_recompile() {
        let masked = |a: f64| {
            let source = "sin(x)+sin(y)-sin(x*y) {x<a}";
            let Ok(ImplicitShader::Expression { program, mask: Some(mask), .. }) =
                expression_shader_for(&compile_restricted(source).unwrap(), view(), &with_slider(a))
            else {
                panic!("expected a masked shader")
            };
            (program, mask)
        };
        let ((field1, mask1), (field2, mask2)) = (masked(1.0), masked(2.5));
        assert_eq!((&field1.prelude, &field1.function), (&field2.prelude, &field2.function));
        assert_eq!((&mask1.prelude, &mask1.function), (&mask2.prelude, &mask2.function), "mask text moved with the slider");
        assert_ne!(mask1.constants, mask2.constants, "the slider's value must reach the mask");
        assert!(mask1.constants.contains(&1.0) && mask2.constants.contains(&2.5));

        let filled = |a: f64| {
            let source = "y-a*sin(x)";
            let Ok(ImplicitShader::Fill { predicate, .. }) = super::inequality_shader_for(
                &compile_restricted(source).unwrap(),
                InequalityRelation::LessOrEqual,
                view(),
                &with_slider(a),
                false,
            ) else {
                panic!("expected a fill shader")
            };
            predicate
        };
        let (fill1, fill2) = (filled(1.0), filled(2.5));
        assert_eq!((&fill1.prelude, &fill1.function), (&fill2.prelude, &fill2.function), "fill text moved with the slider");
        assert_ne!(fill1.constants, fill2.constants);
    }

    fn why(result: Result<ImplicitShader, Declined>) -> String {
        result.err().expect("expected the GPU to decline")
    }

    #[test]
    fn a_declined_graph_says_why() {
        let context = Context::default();
        let explicit = |source: &str, view: Viewport| why(expression_shader_for(&compile_restricted(source).unwrap(), view, &context));
        assert!(explicit("floor(x)-y", view()).contains("jumps"));
        assert!(explicit("x^2+y^2-1 {floor(x)>0}", view()).contains("restriction"));
        let far = Viewport { x_min: 1e8, x_max: 1e8 + 1.0, y_min: 0.0, y_max: 1.0 };
        assert!(explicit("x^2+y^2-1", far).contains("too far"));
        assert!(explicit("x^2+y^2+1", view()).contains("does not reach zero"));
        assert!(explicit("sum(k*x,k,1,10)-y", view()).contains("sums"), "{}", explicit("sum(k*x,k,1,10)-y", view()));
        let strict = why(super::inequality_shader_for(&compile_restricted("y-x^2").unwrap(), InequalityRelation::Less, view(), &context, false));
        assert!(strict.contains("strict inequality"), "{strict}");
        assert!(strict.contains("<="), "it should say what to type instead: {strict}");
    }
}
