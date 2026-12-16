use super::{Bin, F1, F2, FastProgram, Node};

impl FastProgram {
    /// Prove an expression is a finite affine function. Never infer linearity
    /// from a few samples (which would alias oscillations or miss restrictions).
    pub fn affine_coefficients(&self, axis: usize) -> Option<(f64, f64)> {
        fn visit(n: &Node, axis: usize) -> Option<(f64, f64)> {
            let (a, b) = match n {
                Node::Const(c) => (0.0, *c),
                Node::Slot(i) if *i == axis => (1.0, 0.0),
                Node::Neg(n) => {
                    let (a, b) = visit(n, axis)?;
                    (-a, -b)
                }
                Node::Bin(op, l, r) => {
                    let (a, b) = visit(l, axis)?;
                    let (c, d) = visit(r, axis)?;
                    match op {
                        Bin::Add => (a + c, b + d),
                        Bin::Sub => (a - c, b - d),
                        Bin::Mul if a == 0.0 => (b * c, b * d),
                        Bin::Mul if c == 0.0 => (a * d, b * d),
                        Bin::Div if c == 0.0 && d != 0.0 => (a / d, b / d),
                        Bin::Pow if c == 0.0 && d == 1.0 => (a, b),
                        _ => return None,
                    }
                }
                _ => return None,
            };
            (a.is_finite() && b.is_finite()).then_some((a, b))
        }
        if self.is_bool {
            None
        } else {
            visit(&self.root, axis)
        }
    }
}
impl FastProgram {
    /// Solve an equation affine in one input without a contour grid. The slope
    /// must be constant and nonzero; nonlinear input dependence stays implicit.
    pub fn solve_affine_input(&self, axis: usize) -> Option<Self> {
        fn independent(n: &Node, axis: usize) -> bool {
            match n {
                Node::Const(_) => true,
                Node::Slot(i) => *i != axis,
                Node::Neg(a) | Node::F1(_, _, a) => independent(a, axis),
                Node::Bin(_, a, b) | Node::F2(_, a, b) => {
                    independent(a, axis) && independent(b, axis)
                }
                _ => false,
            }
        }
        fn affine(n: &Node, axis: usize) -> Option<(f64, Node)> {
            if independent(n, axis) {
                return Some((0.0, n.clone()));
            }
            match n {
                Node::Slot(i) if *i == axis => Some((1.0, Node::Const(0.0))),
                Node::Neg(a) => {
                    let (s, b) = affine(a, axis)?;
                    Some((-s, Node::Neg(Box::new(b))))
                }
                Node::Bin(Bin::Pow, a, b) if matches!(**b, Node::Const(1.0)) => affine(a, axis),
                Node::Bin(Bin::Add | Bin::Sub, a, b) => {
                    let (sa, ba) = affine(a, axis)?;
                    let (sb, bb) = affine(b, axis)?;
                    let Node::Bin(op, _, _) = n else {
                        return None;
                    };
                    let slope = if matches!(op, Bin::Add) {
                        sa + sb
                    } else {
                        sa - sb
                    };
                    Some((slope, Node::Bin(*op, Box::new(ba), Box::new(bb))))
                }
                Node::Bin(Bin::Mul, a, b) => {
                    let (factor, term) = match (&**a, &**b) {
                        (Node::Const(c), term) | (term, Node::Const(c)) => (*c, term),
                        _ => return None,
                    };
                    let (slope, offset) = affine(term, axis)?;
                    Some((
                        factor * slope,
                        Node::Bin(Bin::Mul, Box::new(Node::Const(factor)), Box::new(offset)),
                    ))
                }
                Node::Bin(Bin::Div, a, b) => {
                    let Node::Const(divisor) = **b else {
                        return None;
                    };
                    if divisor == 0.0 {
                        return None;
                    }
                    let (slope, offset) = affine(a, axis)?;
                    Some((
                        slope / divisor,
                        Node::Bin(Bin::Div, Box::new(offset), b.clone()),
                    ))
                }
                _ => None,
            }
        }
        let (slope, offset) = affine(&self.root, axis)?;
        if slope == 0.0 || !slope.is_finite() || self.is_bool {
            return None;
        }
        Some(Self {
            root: Node::Bin(
                Bin::Div,
                Box::new(Node::Neg(Box::new(offset))),
                Box::new(Node::Const(slope)),
            ),
            ..self.clone()
        })
    }
}
impl FastProgram {
    /// Number of comparison operators (`a<b` counts one, `a<b<c` two) in the program.
    pub fn comparison_count(&self) -> usize {
        fn visit(n: &Node) -> usize {
            match n {
                Node::Cmp(_, a, b) => 1 + visit(a) + visit(b),
                Node::Chain(nodes, ops) => ops.len() + nodes.iter().map(visit).sum::<usize>(),
                Node::Neg(a) | Node::F1(_, _, a) => visit(a),
                Node::Bin(_, a, b) | Node::F2(_, a, b) | Node::And(a, b) | Node::Or(a, b) => {
                    visit(a) + visit(b)
                }
                Node::MinMax(_, nodes) => nodes.iter().map(visit).sum(),
                Node::Piece(branches) => branches
                    .iter()
                    .map(|(c, v)| c.as_ref().map_or(0, visit) + visit(v))
                    .sum(),
                Node::Let(bindings, body) => {
                    bindings.iter().map(|(_, n)| visit(n)).sum::<usize>() + visit(body)
                }
                Node::Iterate { init, body, .. } => {
                    init.iter().map(visit).sum::<usize>() + visit(body)
                }
                Node::Next(args) => args.iter().map(visit).sum(),
                _ => 0,
            }
        }
        visit(&self.root)
    }
    /// Numeric programs containing discrete jumps need more than a midpoint
    /// probe: sign(x) has an exactly linear midpoint across its discontinuity.
    pub fn has_jumps(&self) -> bool {
        fn visit(n: &Node) -> bool {
            match n {
                // A discrete distribution, or a density with a corner (uniform), can jump.
                Node::Lookup(..) | Node::Dist(..) => true,
                Node::F1(F1::Floor | F1::Ceil | F1::Round | F1::Trunc | F1::Sign, _, _)
                | Node::Bin(Bin::Rem, _, _)
                | Node::F2(F2::Mod | F2::Round, _, _)
                | Node::Piece(_) => true,
                // What a loop returns is a step function of its start in general.
                Node::Iterate { .. } | Node::Next(_) => true,
                Node::Neg(a) | Node::F1(_, _, a) => visit(a),
                Node::Bin(_, a, b)
                | Node::F2(_, a, b)
                | Node::Cmp(_, a, b)
                | Node::And(a, b)
                | Node::Or(a, b) => visit(a) || visit(b),
                Node::MinMax(_, nodes) | Node::Chain(nodes, _) => nodes.iter().any(visit),
                Node::Let(bindings, body) => bindings.iter().any(|(_, n)| visit(n)) || visit(body),
                // The range is rounded to integers: a bound that varies steps the term count.
                Node::Series { body, lo, hi, step, .. } => {
                    visit(body)
                        || !matches!(**lo, Node::Const(_))
                        || !matches!(**hi, Node::Const(_))
                        || step.as_ref().is_some_and(|s| !matches!(**s, Node::Const(_)))
                }
                _ => false,
            }
        }
        visit(&self.root)
    }
}
impl FastProgram {
    /// Cartesian interval programs for a polar radius, sharing its lowered
    /// expression and angle mode rather than reparsing or estimating a disk.
    pub fn polar_coordinates(&self, axis: usize, degrees: bool) -> Option<(Self, Self)> {
        if self.is_bool || axis >= self.inputs {
            return None;
        }
        let coordinate = |function| Self {
            root: Node::Bin(
                Bin::Mul,
                Box::new(self.root.clone()),
                Box::new(Node::F1(function, degrees, Box::new(Node::Slot(axis)))),
            ),
            ..self.clone()
        };
        Some((coordinate(F1::Cos), coordinate(F1::Sin)))
    }
}
impl FastProgram {
    /// Exact periodic zero sets for a trigonometric function of an affine input.
    /// Returning the family avoids enumerating millions of subpixel roots.
    pub fn periodic_zeros(&self, axis: usize) -> Option<Vec<(f64, f64)>> {
        fn constant(n: &Node) -> Option<f64> {
            let (a, b) = affine(n, usize::MAX)?;
            (a == 0.0).then_some(b)
        }
        fn affine(n: &Node, axis: usize) -> Option<(f64, f64)> {
            let (a, b) = match n {
                Node::Const(c) => (0.0, *c),
                Node::Slot(i) if *i == axis => (1.0, 0.0),
                Node::Neg(n) => {
                    let (a, b) = affine(n, axis)?;
                    (-a, -b)
                }
                Node::Bin(op, l, r) => {
                    let (a, b) = affine(l, axis)?;
                    let (c, d) = affine(r, axis)?;
                    match op {
                        Bin::Add => (a + c, b + d),
                        Bin::Sub => (a - c, b - d),
                        Bin::Mul if a == 0.0 => (b * c, b * d),
                        Bin::Mul if c == 0.0 => (a * d, b * d),
                        Bin::Div if c == 0.0 && d != 0.0 => (a / d, b / d),
                        _ => return None,
                    }
                }
                _ => return None,
            };
            (a.is_finite() && b.is_finite()).then_some((a, b))
        }
        fn isolate(n: &Node, target: f64) -> Option<(&Node, f64)> {
            match n {
                Node::F1(F1::Sin | F1::Cos | F1::Tan, _, _) => Some((n, target)),
                Node::Neg(n) => isolate(n, -target),
                Node::Bin(op, a, b) => {
                    if let Some(c) = constant(b) {
                        let t = match op {
                            Bin::Add => target - c,
                            Bin::Sub => target + c,
                            Bin::Mul if c != 0.0 => target / c,
                            Bin::Div if c != 0.0 => target * c,
                            _ => return None,
                        };
                        isolate(a, t)
                    } else if let Some(c) = constant(a) {
                        let t = match op {
                            Bin::Add => target - c,
                            Bin::Sub => c - target,
                            Bin::Mul if c != 0.0 => target / c,
                            _ => return None,
                        };
                        isolate(b, t)
                    } else {
                        None
                    }
                }
                _ => None,
            }
        }
        use std::f64::consts::{PI, TAU};
        let (node, target) = isolate(&self.root, 0.0)?;
        let Node::F1(f, degrees, input) = node else {
            return None;
        };
        let (mut a, mut b) = affine(input, axis)?;
        if *degrees {
            a = a.to_radians();
            b = b.to_radians();
        }
        if a == 0.0 || !target.is_finite() {
            return None;
        }
        let (phases, period) = match f {
            F1::Tan => (vec![target.atan()], PI),
            F1::Sin if target.abs() <= 1.0 => {
                let t = target.asin();
                (
                    if target.abs() == 1.0 {
                        vec![t]
                    } else {
                        vec![t, PI - t]
                    },
                    TAU,
                )
            }
            F1::Cos if target.abs() <= 1.0 => {
                let t = target.acos();
                (
                    if target.abs() == 1.0 {
                        vec![t]
                    } else {
                        vec![t, -t]
                    },
                    TAU,
                )
            }
            F1::Sin | F1::Cos => return Some(vec![]),
            _ => return None,
        };
        let spacing = (period / a).abs();
        if !spacing.is_finite() || spacing == 0.0 {
            return None;
        }
        phases
            .into_iter()
            .map(|phase| {
                let offset = ((phase - b) / a).rem_euclid(spacing);
                offset.is_finite().then_some((offset, spacing))
            })
            .collect()
    }
}
pub(super) fn bindings_safe(n: &Node, inputs: usize) -> bool {
    fn known(n: &Node, inputs: usize) -> bool {
        match n {
            Node::Const(v) => v.is_finite(),
            Node::Slot(i) => *i < inputs,
            Node::Neg(a) => known(a, inputs),
            _ => false,
        }
    }
    match n {
        Node::Let(bindings, body) => {
            let need = required_slots(body);
            bindings.iter().all(|(slot, value)| {
                bindings_safe(value, inputs) && (known(value, inputs) || need.contains(slot))
            }) && bindings_safe(body, inputs)
        }
        Node::Neg(a) | Node::F1(_, _, a) | Node::Lookup(_, _, a) | Node::Dist(_, a) => {
            bindings_safe(a, inputs)
        }
        Node::Bin(_, a, b)
        | Node::Cmp(_, a, b)
        | Node::F2(_, a, b)
        | Node::And(a, b)
        | Node::Or(a, b) => bindings_safe(a, inputs) && bindings_safe(b, inputs),
        Node::Chain(args, _) | Node::MinMax(_, args) => {
            args.iter().all(|a| bindings_safe(a, inputs))
        }
        Node::Piece(branches) => branches.iter().all(|(c, v)| {
            c.as_ref().is_none_or(|c| bindings_safe(c, inputs)) && bindings_safe(v, inputs)
        }),
        Node::Integral { body, lo, hi, .. } => {
            bindings_safe(body, inputs) && bindings_safe(lo, inputs) && bindings_safe(hi, inputs)
        }
        Node::Series { body, lo, hi, step, .. } => {
            bindings_safe(body, inputs)
                && bindings_safe(lo, inputs)
                && bindings_safe(hi, inputs)
                && step.as_ref().is_none_or(|s| bindings_safe(s, inputs))
        }
        Node::Iterate { init, body, .. } => {
            init.iter().all(|n| bindings_safe(n, inputs)) && bindings_safe(body, inputs)
        }
        Node::Next(args) => args.iter().all(|n| bindings_safe(n, inputs)),
        _ => true,
    }
}
fn required_slots(n: &Node) -> std::collections::HashSet<usize> {
    use std::collections::HashSet;
    let merge = |a: &Node, b: &Node| {
        let mut result = required_slots(a);
        result.extend(required_slots(b));
        result
    };
    match n {
        Node::Slot(i) => HashSet::from([*i]),
        Node::Neg(a) | Node::F1(_, _, a) | Node::Lookup(_, _, a) | Node::Dist(_, a) => {
            required_slots(a)
        }
        Node::Bin(_, a, b) | Node::Cmp(_, a, b) | Node::F2(_, a, b) => merge(a, b),
        Node::And(a, _) | Node::Or(a, _) => required_slots(a),
        Node::Chain(args, _) => args.iter().take(2).flat_map(required_slots).collect(),
        Node::MinMax(_, args) => args.iter().flat_map(required_slots).collect(),
        Node::Piece(branches) => {
            // An undefined condition is read as false, so no condition is required: only what every
            // branch's value needs.
            let mut result = std::collections::HashSet::new();
            let mut values = branches.iter().map(|(_, v)| required_slots(v));
            if let Some(mut common) = values.next() {
                for other in values {
                    common.retain(|s| other.contains(s));
                }
                result.extend(common);
            }
            result
        }
        Node::Let(bindings, body) => {
            let mut result = required_slots(body);
            for (slot, value) in bindings.iter().rev() {
                if result.remove(slot) {
                    result.extend(required_slots(value));
                }
            }
            result
        }
        Node::Integral { lo, hi, .. } => merge(lo, hi),
        Node::Series { lo, hi, step, .. } => {
            let mut result = merge(lo, hi);
            if let Some(step) = step {
                result.extend(required_slots(step));
            }
            result
        }
        _ => HashSet::new(),
    }
}

/// Whether the program gives the complex-mode interpreter's value at every real input.
///
/// In complex mode, real arithmetic and every other function stay real for real
/// arguments (or are undefined in both modes). Only `sqrt`, `ln` and `log10` of a negative
/// real, and a negative real to a non-integer power (the principal value, `(-1)^x` =
/// `e^(iπx)`), return a non-real value there where this program returns a real one or NaN.
/// So the program matches wherever each of their per-sample arguments is provably
/// nonnegative, or a power's exponent is a constant integer. Complex constants never
/// lower, and constant subexpressions are folded by the interpreter itself.
pub(super) fn real_valued_in_complex_mode(root: &Node, slots: usize) -> bool {
    fn constant_integer(n: &Node) -> bool {
        match n {
            Node::Const(e) => e.fract() == 0.0,
            Node::Neg(inner) => constant_integer(inner),
            _ => false,
        }
    }
    fn visit(n: &Node, slots: usize) -> bool {
        let children: Vec<&Node> = match n {
            Node::Const(_) | Node::Slot(_) => Vec::new(),
            Node::Lookup(_, _, index) => vec![index],
            Node::Dist(_, arg) | Node::Neg(arg) => vec![arg],
            Node::F1(f, _, arg) => {
                if matches!(f, F1::Sqrt | F1::Ln | F1::Log10)
                    && !super::interval::nonnegative_for_all_inputs(arg, slots)
                {
                    return false;
                }
                vec![arg]
            }
            Node::Bin(Bin::Pow, a, b) | Node::F2(F2::Pow, a, b)
                if !constant_integer(b)
                    && !super::interval::nonnegative_for_all_inputs(a, slots) =>
            {
                return false;
            }
            Node::Bin(_, a, b)
            | Node::Cmp(_, a, b)
            | Node::And(a, b)
            | Node::Or(a, b)
            | Node::F2(_, a, b) => vec![a, b],
            Node::Chain(items, _) | Node::MinMax(_, items) => items.iter().collect(),
            Node::Piece(branches) => branches
                .iter()
                .flat_map(|(condition, value)| condition.iter().chain(std::iter::once(value)))
                .collect(),
            Node::Let(bindings, body) => bindings
                .iter()
                .map(|(_, value)| value)
                .chain(std::iter::once(&**body))
                .collect(),
            Node::Series { body, lo, hi, step, .. } => [&**body, &**lo, &**hi]
                .into_iter()
                .chain(step.as_deref())
                .collect(),
            Node::Integral { body, lo, hi, .. } => vec![body, lo, hi],
            Node::Iterate { init, body, .. } => init.iter().chain(std::iter::once(&**body)).collect(),
            Node::Next(args) => args.iter().collect(),
        };
        children.into_iter().all(|child| visit(child, slots))
    }
    visit(root, slots)
}
