use super::super::AngleMode;
use super::super::Context;
use super::super::Expr;
use super::super::TokenKind;
use super::super::Value;
use super::super::compile;
use super::Bound;
use super::{Bin, Cmp, F1, F2, Kind, Node};

const PLOT_NAMES: [&str; 8] = ["x", "y", "z", "t", "u", "v", "r", "theta"];
const MAX_INLINE_DEPTH: usize = 16;
const MAX_NODES: usize = 4096;
/// Passes a tail-recursive function may take as a loop. The interpreter allows 128 nested calls;
/// a loop has no stack to spend, only time, so this is about how long one sample may take.
const MAX_ITERATIONS: usize = 1000;

pub(super) struct Lowering<'a> {
    pub(super) context: &'a Context,
    pub(super) inputs: Vec<String>,
    pub(super) unavailable: &'a [&'a str],
    pub(super) slots: usize,
    pub(super) nodes: usize,
    pub(super) stack: Vec<String>,
    pub(super) lane: Option<usize>,
    pub(super) used_lane: bool,
    pub(super) tables: std::collections::HashMap<String, (std::sync::Arc<[f64]>, Bound)>,
    pub(super) table_items: usize,
    pub(super) overrides: Scope,
    /// Names bound by frames outside the current scope: an inlined function body
    /// is lowered in a fresh scope, but the interpreter still evaluates it with
    /// the caller's locals visible, so constant folding must treat them as varying.
    pub(super) outer: Vec<String>,
}

pub(super) type Scope = Vec<(String, usize)>;

impl Lowering<'_> {
    /// Record the caller's locals before lowering a body in a fresh scope;
    /// returns the length to truncate back to.
    fn enter(&mut self, scope: &Scope) -> usize {
        let saved = self.outer.len();
        self.outer
            .extend(scope.iter().map(|(name, _)| name.clone()));
        saved
    }

    fn node(&mut self) -> Option<()> {
        self.nodes += 1;
        (self.nodes <= MAX_NODES).then_some(())
    }

    fn num(&mut self, e: &Expr, scope: &Scope) -> Option<Node> {
        match self.lower(e, scope)? {
            (node, Kind::Num) => Some(node),
            _ => None,
        }
    }

    pub(super) fn lower(&mut self, e: &Expr, scope: &Scope) -> Option<(Node, Kind)> {
        let used_lane = self.used_lane;
        if let Some(lowered) = self.lower_node(e, scope) {
            return Some(lowered);
        }
        if self.nodes > MAX_NODES || matches!(e, Expr::Num(_) | Expr::Bool(_) | Expr::Var(_)) {
            return None;
        }
        let folded = self.fold(e, scope)?;
        // A folded constant reads no list lane, whatever its failed lowering touched.
        self.used_lane = used_lane;
        Some(folded)
    }

    /// Evaluate a subexpression that cannot be lowered but cannot vary between
    /// samples either (`total(L)`, `normaldist(0,1).pdf(2)`, `gamma(3)`) once
    /// with the interpreter, and use its value as a constant. Only finite real
    /// numbers and booleans fold; anything else keeps the whole expression on
    /// the interpreter, as before.
    fn fold(&mut self, e: &Expr, scope: &Scope) -> Option<(Node, Kind)> {
        if !self.invariant(e, scope) {
            return None;
        }
        let value = super::super::CompiledExpression { ast: e.clone() }
            .evaluate(self.context)
            .ok()?;
        match value {
            Value::Number(n) if n.is_finite() => Some((Node::Const(n), Kind::Num)),
            Value::Bool(b) => Some((Node::Const(f64::from(u8::from(b))), Kind::Bool)),
            Value::Angle(angle) if angle.measure().is_finite() => {
                Some((Node::Const(angle.measure()), Kind::Num))
            }
            _ => None,
        }
    }

    /// Whether `e` reads nothing that can change between samples: no input,
    /// local, override or plot coordinate, directly or through the bodies of
    /// the functions it calls, and no random draw (whose seed depends on the
    /// call site within the whole expression).
    fn invariant(&self, e: &Expr, scope: &Scope) -> bool {
        use std::collections::HashSet;
        let mut names = HashSet::new();
        let mut calls = HashSet::new();
        if !scan(e, &mut names, &mut calls) {
            return false;
        }
        // A name may also refer to a function (`derivative_at(f, 2, 1)`), so
        // read the body of every user function the subexpression mentions.
        let mut pending: Vec<String> = calls.iter().chain(&names).cloned().collect();
        let mut seen = HashSet::new();
        while let Some(name) = pending.pop() {
            if !seen.insert(name.clone()) {
                continue;
            }
            let Some(function) = self.context.functions.get(&name) else {
                continue;
            };
            let Ok(body) = compile(&function.body) else {
                return false;
            };
            let (mut body_names, mut body_calls) = (HashSet::new(), HashSet::new());
            if !scan(&body.ast, &mut body_names, &mut body_calls) {
                return false;
            }
            for parameter in &function.parameters {
                body_names.remove(parameter);
            }
            names.extend(body_names);
            pending.extend(body_calls);
        }
        // A call reads a variable only when no user function has that name
        // (`k(x-1)` multiplies by `k`).
        let read_by_call = |name: &&String| !self.context.functions.contains_key(name.as_str());
        names
            .iter()
            .chain(calls.iter().filter(read_by_call))
            .all(|name| {
                let name = name.as_str();
                !self.inputs.iter().any(|n| n == name)
                    && !self.unavailable.contains(&name)
                    && !scope.iter().any(|(n, _)| n == name)
                    && !self.overrides.iter().any(|(n, _)| n == name)
                    && !self.outer.iter().any(|n| n == name)
                    && !((PLOT_NAMES.contains(&name) || matches!(name, "rho" | "phi"))
                        && !self.context.definitions.contains_key(name))
            })
    }

    fn lower_node(&mut self, e: &Expr, scope: &Scope) -> Option<(Node, Kind)> {
        self.node()?;
        Some(match e {
            Expr::Num(n) => (Node::Const(*n), Kind::Num),
            Expr::Bool(b) => (Node::Const(f64::from(u8::from(*b))), Kind::Bool),
            Expr::Var(name) => self.variable(name, scope)?,
            Expr::Unary(TokenKind::Minus, x) => {
                (Node::Neg(Box::new(self.num(x, scope)?)), Kind::Num)
            }
            Expr::Unary(TokenKind::Plus, x) => (self.num(x, scope)?, Kind::Num),
            Expr::Binary(op, a, b) => self.binary(op, a, b, scope)?,
            Expr::CompareChain(operands, operators) => {
                let operands = operands
                    .iter()
                    .map(|o| self.num(o, scope))
                    .collect::<Option<Vec<_>>>()?;
                let operators = operators.iter().map(cmp).collect::<Option<Vec<_>>>()?;
                (Node::Chain(operands, operators), Kind::Bool)
            }
            Expr::Piece(branches) => {
                let mut kind = None;
                let mut lowered = Vec::with_capacity(branches.len());
                for (condition, value) in branches {
                    let condition = match condition {
                        Some(c) => Some(self.lower(c, scope)?.0),
                        None => None,
                    };
                    let (value, k) = self.lower(value, scope)?;
                    if kind.is_some_and(|kind| kind != k) {
                        return None;
                    }
                    kind = Some(k);
                    lowered.push((condition, value));
                }
                (Node::Piece(lowered), kind?)
            }
            Expr::With(body, values) => {
                // Fresh scalar bindings do not replace cached definitions. Any
                // affected definition keeps the full interpreter's recomputation.
                if values.iter().any(|(name, _)| {
                    self.context.variables.contains_key(name)
                        || scope.iter().any(|(n, _)| n == name)
                        || self.context.definitions.contains_key(name)
                        || matches!(name.as_str(), "pi" | "e" | "tau" | "__degree")
                }) {
                    return None;
                }
                for definition in self.context.definitions.values() {
                    let definition = compile(definition).ok()?;
                    let deps = crate::document::transitive_dependencies(&definition, self.context);
                    if values.iter().any(|(name, _)| deps.contains(name)) {
                        return None;
                    }
                }
                let mut bindings = Vec::with_capacity(values.len());
                let mut frame = Vec::with_capacity(values.len());
                // RHSs all see the outer scope, as in simultaneous substitution.
                for (name, value) in values {
                    let value = self.num(value, scope)?;
                    let slot = self.slots;
                    self.slots += 1;
                    bindings.push((slot, value));
                    frame.push((name.clone(), slot));
                }
                let saved = self.overrides.len();
                self.overrides.extend(frame);
                let result = self.lower(body, scope);
                self.overrides.truncate(saved);
                let (body, kind) = result?;
                (Node::Let(bindings, Box::new(body)), kind)
            }
            Expr::Call(name, args) => self.call(name, args, scope)?,
            // `N.pdf(x)` where `N` is the same distribution for every sample: capture
            // it once and call the interpreter's method on each value (`pdf` and
            // `cdf` draw no random numbers, so the call site's seed never matters).
            Expr::MethodCall(base, method, args)
                if matches!(method.as_str(), "pdf" | "cdf")
                    && args.len() == 1
                    && self.invariant(base, scope) =>
            {
                let value = super::super::CompiledExpression {
                    ast: (**base).clone(),
                }
                .evaluate(self.context)
                .ok()?;
                if !matches!(
                    value,
                    Value::Distribution(_) | Value::DiscreteDistribution(_)
                ) {
                    return None;
                }
                let arg = self.num(&args[0], scope)?;
                let call = super::DistCall::new(value, method.clone());
                (
                    Node::Dist(std::sync::Arc::new(call), Box::new(arg)),
                    Kind::Num,
                )
            }
            Expr::Projection(value, property) if matches!(property.as_str(), "x" | "y" | "z") => {
                self.projection(value, property, scope)?
            }
            Expr::Index(inner, index)
                if self.lane.is_none() && !matches!(index.as_ref(), Expr::Num(_)) =>
            {
                let Expr::Var(name) = inner.as_ref() else {
                    return None;
                };
                if self.inputs.contains(name)
                    || scope.iter().any(|(n, _)| n == name)
                    || self.overrides.iter().any(|(n, _)| n == name)
                    || self.unavailable.contains(&name.as_str())
                {
                    return None;
                }
                let index = self.num(index, scope)?;
                let (table, range) = if let Some(table) = self.tables.get(name) {
                    table.clone()
                } else {
                    let Value::List(values) = self.context.variables.get(name)? else {
                        return None;
                    };
                    self.table_items = self.table_items.checked_add(values.len())?;
                    if self.table_items > 65_536 {
                        return None;
                    }
                    let numbers = values
                        .iter()
                        .map(|v| match v {
                            Value::Number(n) => Some(*n),
                            Value::Undefined => Some(f64::NAN),
                            _ => None,
                        })
                        .collect::<Option<Vec<_>>>()?;
                    let (lo, hi) = numbers
                        .iter()
                        .copied()
                        .filter(|x| x.is_finite())
                        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
                            (lo.min(v), hi.max(v))
                        });
                    let range = Bound::new(lo, hi);
                    let table: std::sync::Arc<[f64]> = numbers.into();
                    self.tables.insert(name.clone(), (table.clone(), range));
                    (table, range)
                };
                (Node::Lookup(table, range, Box::new(index)), Kind::Num)
            }
            Expr::Index(inner, index) if self.lane.is_none() => {
                let Expr::Num(k) = index.as_ref() else {
                    return None;
                };
                if *k < 1.0 || k.fract() != 0.0 {
                    return None;
                }
                self.lane = Some(*k as usize - 1);
                self.used_lane = false;
                let lowered = self.lower(inner, scope);
                let used = self.used_lane;
                self.lane = None;
                let lowered = lowered.filter(|_| used)?;
                if lowered.1 != Kind::Num {
                    return None;
                }
                lowered
            }
            Expr::List(items) => {
                let item = items.get(self.lane?)?;
                self.used_lane = true;
                self.lower(item, scope)?
            }
            _ => return None,
        })
    }

    fn variable(&mut self, name: &str, scope: &Scope) -> Option<(Node, Kind)> {
        if let Some((_, slot)) = scope.iter().rev().find(|(n, _)| n == name) {
            return Some((Node::Slot(*slot), Kind::Num));
        }
        match name {
            "pi" | "π" => return Some((Node::Const(std::f64::consts::PI), Kind::Num)),
            "e" => return Some((Node::Const(std::f64::consts::E), Kind::Num)),
            "tau" => return Some((Node::Const(std::f64::consts::TAU), Kind::Num)),
            "__degree" => {
                let unit = if self.context.angle_mode == AngleMode::Degrees {
                    1.0
                } else {
                    std::f64::consts::PI / 180.0
                };
                return Some((Node::Const(unit), Kind::Num));
            }
            _ => {}
        }
        if let Some((_, slot)) = self.overrides.iter().rev().find(|(n, _)| n == name) {
            return Some((Node::Slot(*slot), Kind::Num));
        }
        if self.unavailable.contains(&name) {
            return None;
        }
        if let Some(slot) = self.inputs.iter().position(|n| n == name) {
            return Some((Node::Slot(slot), Kind::Num));
        }
        // Samplers write their own parameters (x, y, t, …) into the context as they go, so a
        // plot name found there may be a leftover rather than a value. A user definition (a
        // slider `t=1.2`) is a real constant, and an animated surface depends on reading it.
        if PLOT_NAMES.contains(&name) && !self.context.definitions.contains_key(name) {
            return None;
        }
        match self.context.variables.get(name)? {
            Value::List(items) if self.lane.is_some() => match items.get(self.lane?)? {
                Value::Number(n) if n.is_finite() => {
                    self.used_lane = true;
                    Some((Node::Const(*n), Kind::Num))
                }
                _ => None,
            },
            Value::Number(n) if n.is_finite() => Some((Node::Const(*n), Kind::Num)),
            Value::Bool(b) => Some((Node::Const(f64::from(u8::from(*b))), Kind::Bool)),
            Value::Angle(angle) if angle.measure().is_finite() => {
                Some((Node::Const(angle.measure()), Kind::Num))
            }
            _ => None,
        }
    }

    fn binary(
        &mut self,
        op: &TokenKind,
        a: &Expr,
        b: &Expr,
        scope: &Scope,
    ) -> Option<(Node, Kind)> {
        if matches!(op, TokenKind::And | TokenKind::Or) {
            let a = Box::new(self.lower(a, scope)?.0);
            let b = Box::new(self.lower(b, scope)?.0);
            let node = if *op == TokenKind::And {
                Node::And(a, b)
            } else {
                Node::Or(a, b)
            };
            return Some((node, Kind::Bool));
        }
        if let Some(c) = cmp(op) {
            let (left, lk) = self.lower(a, scope)?;
            let (right, rk) = self.lower(b, scope)?;
            return match (lk, rk) {
                (Kind::Num, Kind::Num) => {
                    Some((Node::Cmp(c, Box::new(left), Box::new(right)), Kind::Bool))
                }
                (Kind::Bool, Kind::Bool) if matches!(c, Cmp::Eq | Cmp::Ne) => {
                    Some((Node::Cmp(c, Box::new(left), Box::new(right)), Kind::Bool))
                }
                _ => None,
            };
        }
        let op = match op {
            TokenKind::Plus => Bin::Add,
            TokenKind::Minus => Bin::Sub,
            TokenKind::Star | TokenKind::DotProduct => Bin::Mul,
            TokenKind::Slash => Bin::Div,
            TokenKind::Percent => Bin::Rem,
            TokenKind::Caret => Bin::Pow,
            _ => return None,
        };
        let left = self.num(a, scope)?;
        let right = self.num(b, scope)?;
        Some((Node::Bin(op, Box::new(left), Box::new(right)), Kind::Num))
    }

    fn projection(&mut self, value: &Expr, property: &str, scope: &Scope) -> Option<(Node, Kind)> {
        self.node()?;
        if let Expr::Call(name, args) = value {
            let (name, at, order) = if name == "derivative_at" && args.len() >= 3 {
                let Expr::Var(name) = &args[0] else {
                    return None;
                };
                let Expr::Num(order) = args.last()? else {
                    return None;
                };
                if order.fract() != 0.0 || !(1.0..=6.0).contains(order) {
                    return None;
                }
                (name, &args[1..args.len() - 1], *order as usize)
            } else {
                (name, args.as_slice(), 0)
            };
            if let Some(function) = self.context.functions.get(name) {
                if function.parameters.len() != at.len()
                    || self.stack.len() >= MAX_INLINE_DEPTH
                    || self.stack.contains(name)
                {
                    return None;
                }
                let mut body = compile(&function.body).ok()?.ast;
                if order > 0 {
                    body = super::differentiation::differentiate(
                        &body,
                        function.parameters.first()?,
                        self.context,
                        order,
                    )
                    .ok()?;
                }
                let mut bindings = Vec::new();
                let mut inner = Vec::new();
                for (parameter, arg) in function.parameters.iter().zip(at) {
                    let value = self.num(arg, scope)?;
                    let slot = self.slots;
                    self.slots += 1;
                    bindings.push((slot, value));
                    inner.push((parameter.clone(), slot));
                }
                self.stack.push(name.clone());
                let outer = self.enter(scope);
                let lowered = self.projection(&body, property, &inner);
                self.outer.truncate(outer);
                self.stack.pop();
                let (body, kind) = lowered?;
                return Some((Node::Let(bindings, Box::new(body)), kind));
            }
        }
        let coordinates = super::curves::components(value, self.context, 0)?;
        let axis = match property {
            "x" => 0,
            "y" => 1,
            _ => 2,
        };
        self.lower(coordinates.get(axis)?, scope)
    }

    /// `total`/`prod`/`mean` of a list built by broadcasting scalar arithmetic over
    /// one whole-number range (`mean(sin(x*[1...30]))`) is the same aggregate as
    /// the ranged form (`sum(sin(x*n), n, 1, 30)`), which has a lowering.
    fn list_reduction(&mut self, name: &str, list: &Expr, scope: &Scope) -> Option<(Node, Kind)> {
        const LANE: &str = "__list_element";
        if scope.iter().any(|(n, _)| n == LANE) {
            return None;
        }
        let mut range = None;
        let mut needs = Vec::new();
        let body = match list {
            Expr::Comprehension(bindings, body) if bindings.len() == 1 => {
                let (name, source) = &bindings[0];
                let Expr::Sequence(a, None, b) = source else {
                    return None;
                };
                let (a, b) = (signed_number(a)?, signed_number(b)?);
                if a.fract() != 0.0 || b.fract() != 0.0 || a.abs() > 1e9 || b.abs() > 1e9 {
                    return None;
                }
                // The body must be a scalar in the bound name: no range of its own (a
                // range there would make each element a list), and the name must not
                // be a function or already be the lane.
                if name == LANE || self.context.functions.contains_key(name) {
                    return None;
                }
                let renamed = rename_variable(body, name, LANE)?;
                let mut none_allowed = Some((f64::NAN, f64::NAN));
                let body = lift_range(&renamed, LANE, &mut none_allowed, &mut needs)?;
                range = Some((a, b));
                body
            }
            _ => lift_range(list, LANE, &mut range, &mut needs)?,
        };
        let (start, end) = range?;
        if end < start || end - start >= crate::expression::limits::MAX_LIST_ITEMS as f64 {
            return None;
        }
        // Every term must be defined: the list functions skip an undefined element but a
        // series is undefined if any term is.
        if !needs.iter().all(|(need, e)| need.holds(e, LANE, start, end)) {
            return None;
        }
        let product = matches!(name, "prod" | "product");
        let (series, kind) = self.call(
            if product { "prod" } else { "sum" },
            &[
                body,
                Expr::Var(LANE.into()),
                Expr::Num(start),
                Expr::Num(end),
            ],
            scope,
        )?;
        let Node::Series {
            body,
            slot,
            lo,
            hi,
            step,
            product,
            ..
        } = series
        else {
            return None;
        };
        let list_divisor = Some(if name == "mean" {
            end - start + 1.0
        } else {
            1.0
        });
        Some((
            Node::Series {
                body,
                slot,
                lo,
                hi,
                step,
                product,
                list_divisor,
            },
            kind,
        ))
    }

    fn derivative_at(&mut self, args: &[Expr], scope: &Scope) -> Option<(Node, Kind)> {
        let Expr::Var(name) = &args[0] else {
            return None;
        };
        let Expr::Num(order) = args[args.len() - 1] else {
            return None;
        };
        if order.fract() != 0.0 || !(1.0..=6.0).contains(&order) {
            return None;
        }
        let function = self.context.functions.get(name)?;
        let at = &args[1..args.len() - 1];
        if function.parameters.len() != at.len() || self.stack.len() >= MAX_INLINE_DEPTH {
            return None;
        }
        let body = compile(&function.body).ok()?;
        let derivative = super::differentiation::differentiate(
            &body.ast,
            &function.parameters[0],
            self.context,
            order as usize,
        )
        .ok()?;
        let mut bindings = Vec::with_capacity(at.len());
        let mut inner: Scope = Vec::with_capacity(at.len());
        for (parameter, arg) in function.parameters.iter().zip(at) {
            let value = self.num(arg, scope)?;
            let slot = self.slots;
            self.slots += 1;
            bindings.push((slot, value));
            inner.push((parameter.clone(), slot));
        }
        self.stack.push(name.to_string());
        let outer = self.enter(scope);
        let lowered = self.lower(&derivative, &inner);
        self.outer.truncate(outer);
        self.stack.pop();
        let (body, kind) = lowered?;
        (kind == Kind::Num).then(|| (Node::Let(bindings, Box::new(body)), kind))
    }

    /// `name(args)` where `name` is tail-recursive: a piecewise whose every call to itself is the
    /// whole value of a branch (`g(n,a)={n=0:a, g(n-1,2a)}`). It runs as a loop over its parameters,
    /// at most `MAX_ITERATIONS` passes, with no stack to run out of. Anything else that calls
    /// itself (`fib(n-1)+fib(n-2)`, a call inside a condition, an argument or a list) is left to the
    /// interpreter, which memoizes and bounds it.
    fn iterate_call(
        &mut self,
        name: &str,
        params: &[String],
        body: &Expr,
        args: &[Expr],
        scope: &Scope,
    ) -> Option<(Node, Kind)> {
        let calls = |e: &Expr| {
            let mut found = std::collections::HashSet::new();
            super::super::collect_function_calls(e, &mut found);
            found.contains(name)
        };
        let Expr::Piece(branches) = body else {
            return None;
        };
        let mut steps = 0;
        for (condition, value) in branches {
            if condition.as_ref().is_some_and(calls) {
                return None;
            }
            match value {
                Expr::Call(callee, call_args) if callee == name => {
                    if call_args.len() != params.len() || call_args.iter().any(calls) {
                        return None;
                    }
                    steps += 1;
                }
                other if calls(other) => return None,
                _ => {}
            }
        }
        if steps == 0 || params.len() > super::run::MAX_ITERATE_PARAMETERS {
            return None;
        }
        // The call's arguments start the parameters; the body sees only the parameters.
        let mut init = Vec::with_capacity(args.len());
        let mut slots = Vec::with_capacity(args.len());
        let mut inner: Scope = Vec::with_capacity(args.len());
        for (parameter, arg) in params.iter().zip(args) {
            init.push(self.num(arg, scope)?);
            slots.push(self.slots);
            inner.push((parameter.clone(), self.slots));
            self.slots += 1;
        }
        self.stack.push(name.to_string());
        let outer = self.enter(scope);
        let lowered = (|| {
            let mut kind = None;
            let mut lowered = Vec::with_capacity(branches.len());
            for (condition, value) in branches {
                let condition = match condition {
                    Some(c) => Some(self.lower(c, &inner)?.0),
                    None => None,
                };
                let value = match value {
                    Expr::Call(callee, call_args) if callee == name => Node::Next(
                        call_args
                            .iter()
                            .map(|a| self.num(a, &inner))
                            .collect::<Option<Vec<_>>>()?,
                    ),
                    other => {
                        let (node, k) = self.lower(other, &inner)?;
                        if kind.is_some_and(|kind| kind != k) {
                            return None;
                        }
                        kind = Some(k);
                        node
                    }
                };
                lowered.push((condition, value));
            }
            Some((Node::Piece(lowered), kind?))
        })();
        self.outer.truncate(outer);
        self.stack.pop();
        let (body, kind) = lowered?;
        Some((
            Node::Iterate {
                slots,
                init,
                body: Box::new(body),
                limit: MAX_ITERATIONS,
            },
            kind,
        ))
    }

    /// `iterate(F, x0, n)` with a constant `n`: `F` applied `n` times, as a loop over a counter and
    /// the value. (A user function of the same name keeps its own meaning, as in the interpreter.)
    fn iterate_function(&mut self, args: &[Expr], scope: &Scope) -> Option<(Node, Kind)> {
        const VALUE: &str = "__iterate_value";
        let (Expr::Var(function), Expr::Num(n)) = (&args[0], &args[2]) else {
            return None;
        };
        let definition = self.context.functions.get(function)?;
        if definition.parameters.len() != 1
            || n.fract() != 0.0
            || !(0.0..MAX_ITERATIONS as f64).contains(n)
            || scope.iter().any(|(name, _)| name == VALUE)
        {
            return None;
        }
        let start = self.num(&args[1], scope)?;
        let (counter, value) = (self.slots, self.slots + 1);
        self.slots += 2;
        let mut inner = scope.clone();
        inner.push((VALUE.into(), value));
        let applied = self.num(&Expr::Call(function.clone(), vec![Expr::Var(VALUE.into())]), &inner)?;
        let body = Node::Piece(vec![
            (
                Some(Node::Cmp(Cmp::Eq, Box::new(Node::Slot(counter)), Box::new(Node::Const(0.0)))),
                Node::Slot(value),
            ),
            (
                None,
                Node::Next(vec![
                    Node::Bin(Bin::Sub, Box::new(Node::Slot(counter)), Box::new(Node::Const(1.0))),
                    applied,
                ]),
            ),
        ]);
        Some((
            Node::Iterate {
                slots: vec![counter, value],
                init: vec![Node::Const(*n), start],
                body: Box::new(body),
                limit: *n as usize + 1,
            },
            Kind::Num,
        ))
    }

    fn call(&mut self, name: &str, args: &[Expr], scope: &Scope) -> Option<(Node, Kind)> {
        if name == "iterate" && args.len() == 3 && !self.context.functions.contains_key(name) {
            return self.iterate_function(args, scope);
        }
        if name == "is_defined" && args.len() == 1 {
            let (value, _) = self.lower(&args[0], scope)?;
            return Some((Node::F1(F1::IsDefined, false, Box::new(value)), Kind::Bool));
        }
        if name == "restrict" && args.len() == 2 {
            let (condition, kind) = self.lower(&args[1], scope)?;
            if kind != Kind::Bool {
                return None;
            }
            let (value, kind) = self.lower(&args[0], scope)?;
            return Some((Node::Piece(vec![(Some(condition), value)]), kind));
        }
        if matches!(name, "derivative" | "diff") && args.len() == 2 {
            let Expr::Var(variable) = &args[1] else {
                return None;
            };
            let derivative =
                super::differentiation::differentiate(&args[0], variable, self.context, 1).ok()?;
            return self.lower(&derivative, scope);
        }
        if super::curves::is_operation(name) {
            let expanded = super::curves::expand(name, args, self.context).ok()?;
            return self.lower(&expanded, scope);
        }
        if let Some(function) = self.context.functions.get(name) {
            if function.parameters.len() != args.len()
                || self.stack.len() >= MAX_INLINE_DEPTH
                || self.stack.iter().any(|n| n == name)
            {
                return None;
            }
            let body = compile(&function.body).ok()?;
            if body.function_calls().contains(name) {
                // A function that calls itself runs as a loop when every call is a tail call.
                return self.iterate_call(name, &function.parameters, &body.ast, args, scope);
            }
            let mut bindings = Vec::with_capacity(args.len());
            let mut inner: Scope = Vec::with_capacity(args.len());
            for (parameter, arg) in function.parameters.iter().zip(args) {
                let value = self.num(arg, scope)?;
                let slot = self.slots;
                self.slots += 1;
                bindings.push((slot, value));
                inner.push((parameter.clone(), slot));
            }
            self.stack.push(name.to_string());
            let outer = self.enter(scope);
            let lowered = self.lower(&body.ast, &inner);
            self.outer.truncate(outer);
            self.stack.pop();
            let (body, kind) = lowered?;
            return Some((Node::Let(bindings, Box::new(body)), kind));
        }
        if name == "derivative_at" && args.len() >= 3 {
            return self.derivative_at(args, scope);
        }
        if matches!(name, "sum" | "total" | "prod" | "product" | "mean")
            && args.len() == 1
            && self.lane.is_none()
        {
            return self.list_reduction(name, &args[0], scope);
        }
        if matches!(name, "sum" | "total" | "prod" | "product") && matches!(args.len(), 4 | 5) {
            let Expr::Var(variable) = &args[1] else {
                return None;
            };
            let lo = self.num(&args[2], scope)?;
            let hi = self.num(&args[3], scope)?;
            let step = match args.get(4) {
                Some(step) => Some(Box::new(self.num(step, scope)?)),
                None => None,
            };
            let slot = self.slots;
            self.slots += 1;
            let mut inner = scope.clone();
            inner.push((variable.clone(), slot));
            let body = self.num(&args[0], &inner)?;
            return Some((
                Node::Series {
                    body: Box::new(body),
                    slot,
                    lo: Box::new(lo),
                    hi: Box::new(hi),
                    step,
                    product: matches!(name, "prod" | "product"),
                    list_divisor: None,
                },
                Kind::Num,
            ));
        }
        if matches!(name, "integral" | "integrate") && args.len() == 4 {
            let Expr::Var(variable) = &args[1] else {
                return None;
            };
            let lo = self.num(&args[2], scope)?;
            let hi = self.num(&args[3], scope)?;
            let slot = self.slots;
            self.slots += 1;
            let mut inner = scope.clone();
            inner.push((variable.clone(), slot));
            let before = self.nodes;
            let body = self.num(&args[0], &inner)?;
            let cost = (self.nodes - before).max(1) + 2;
            let max_evaluations = (super::MAX_EVAL_STEPS / cost).clamp(1, 200_000);
            return Some((
                Node::Integral {
                    body: Box::new(body),
                    slot,
                    lo: Box::new(lo),
                    hi: Box::new(hi),
                    max_evaluations,
                },
                Kind::Num,
            ));
        }
        if name == "if" && args.len() == 3 {
            let condition = self.lower(&args[0], scope)?.0;
            let (then, a) = self.lower(&args[1], scope)?;
            let (otherwise, b) = self.lower(&args[2], scope)?;
            if a != b {
                return None;
            }
            return Some((
                Node::Piece(vec![(Some(condition), then), (None, otherwise)]),
                a,
            ));
        }
        if matches!(name, "min" | "max") && !args.is_empty() && self.lane.is_none() {
            let args = args
                .iter()
                .map(|a| self.num(a, scope))
                .collect::<Option<Vec<_>>>()?;
            return Some((Node::MinMax(name == "max", args), Kind::Num));
        }
        if args.len() == 2 {
            let f = match name {
                "atan2" if self.context.angle_mode == AngleMode::Degrees => F2::Atan2Degrees,
                "atan2" => F2::Atan2,
                "log" | "logbase" => F2::LogBase,
                "mod" => F2::Mod,
                "pow" => F2::Pow,
                "nthroot" => F2::NthRoot,
                "round" => F2::Round,
                _ => return None,
            };
            let a = self.num(&args[0], scope)?;
            let b = self.num(&args[1], scope)?;
            return Some((Node::F2(f, Box::new(a), Box::new(b)), Kind::Num));
        }
        if args.len() != 1 {
            return None;
        }
        let f = match name {
            "sin" => F1::Sin,
            "cos" => F1::Cos,
            "tan" => F1::Tan,
            "csc" => F1::Csc,
            "sec" => F1::Sec,
            "cot" => F1::Cot,
            "asin" | "arcsin" => F1::Asin,
            "acos" | "arccos" => F1::Acos,
            "atan" | "arctan" => F1::Atan,
            "acsc" | "arccsc" => F1::Acsc,
            "asec" | "arcsec" => F1::Asec,
            "acot" | "arccot" => F1::Acot,
            "sinh" => F1::Sinh,
            "cosh" => F1::Cosh,
            "tanh" => F1::Tanh,
            "asinh" => F1::Asinh,
            "acosh" => F1::Acosh,
            "atanh" => F1::Atanh,
            "csch" => F1::Csch,
            "sech" => F1::Sech,
            "coth" => F1::Coth,
            "sqrt" => F1::Sqrt,
            "cbrt" => F1::Cbrt,
            "sign" => F1::Sign,
            "abs" => F1::Abs,
            "floor" => F1::Floor,
            "ceil" => F1::Ceil,
            "round" => F1::Round,
            "trunc" => F1::Trunc,
            "exp" => F1::Exp,
            "ln" => F1::Ln,
            "log" | "log10" => F1::Log10,
            "log2" => F1::Log2,
            "erf" => F1::Erf,
            "erfc" => F1::Erfc,
            _ => return None,
        };
        let degrees = self.context.angle_mode == AngleMode::Degrees;
        let arg = self.num(&args[0], scope)?;
        Some((Node::F1(f, degrees, Box::new(arg)), Kind::Num))
    }
}

/// Rewrite `e` with its whole-number range `[a...b]` replaced by the variable
/// `lane`, provided every other part acts on list elements one at a time: the
/// arithmetic operators and the scalar functions, broadcast over the list.
/// Anything that mixes elements (`sort`, `max`, a dot product, an index) returns
/// `None`, as does more than one distinct range.
fn lift_range(
    e: &Expr,
    lane: &str,
    range: &mut Option<(f64, f64)>,
    needs: &mut Vec<(Need, Expr)>,
) -> Option<Expr> {
    Some(match e {
        Expr::Num(_) | Expr::Var(_) => e.clone(),
        Expr::Sequence(start, None, end) => {
            let (a, b) = (&signed_number(start)?, &signed_number(end)?);
            if a.fract() != 0.0 || b.fract() != 0.0 || a.abs() > 1e9 || b.abs() > 1e9 {
                return None;
            }
            if range.is_some_and(|r| r != (*a, *b)) {
                return None;
            }
            *range = Some((*a, *b));
            Expr::Var(lane.into())
        }
        Expr::Unary(op @ (TokenKind::Minus | TokenKind::Plus), x) => {
            Expr::Unary(op.clone(), Box::new(lift_range(x, lane, range, needs)?))
        }
        Expr::Binary(op @ (TokenKind::Plus | TokenKind::Minus | TokenKind::Star), a, b) => {
            Expr::Binary(
                op.clone(),
                Box::new(lift_range(a, lane, range, needs)?),
                Box::new(lift_range(b, lane, range, needs)?),
            )
        }
        // Division and powers are undefined for some elements, which the list
        // functions skip but a term-by-term sum would not: allow only the cases
        // that are defined everywhere.
        Expr::Binary(TokenKind::Slash, a, b) if matches!(b.as_ref(), Expr::Num(d) if *d != 0.0) => {
            Expr::Binary(
                TokenKind::Slash,
                Box::new(lift_range(a, lane, range, needs)?),
                b.clone(),
            )
        }
        Expr::Binary(TokenKind::Slash, a, b) => {
            let divisor = lift_range(b, lane, range, needs)?;
            needs.push((Need::NonZero, divisor.clone()));
            Expr::Binary(
                TokenKind::Slash,
                Box::new(lift_range(a, lane, range, needs)?),
                Box::new(divisor),
            )
        }
        // A negative whole power divides by the base.
        Expr::Binary(TokenKind::Caret, a, b) if signed_number(b).is_some_and(|n| n.fract() == 0.0 && (-64.0..0.0).contains(&n)) => {
            let base = lift_range(a, lane, range, needs)?;
            needs.push((Need::NonZero, base.clone()));
            Expr::Binary(TokenKind::Caret, Box::new(base), b.clone())
        }
        Expr::Binary(TokenKind::Caret, a, b) if matches!(b.as_ref(), Expr::Num(n) if n.fract() == 0.0 && (0.0..=64.0).contains(n)) => {
            Expr::Binary(
                TokenKind::Caret,
                Box::new(lift_range(a, lane, range, needs)?),
                b.clone(),
            )
        }
        Expr::Call(name, args) if args.len() == 1 && matches!(name.as_str(), "sqrt" | "ln" | "log") => {
            let arg = lift_range(&args[0], lane, range, needs)?;
            let need = if name == "sqrt" { Need::NonNegative } else { Need::Positive };
            needs.push((need, arg.clone()));
            Expr::Call(name.clone(), vec![arg])
        }
        Expr::Call(name, args)
            if args.len() == 1
                && matches!(
                    name.as_str(),
                    "sin"
                        | "cos"
                        | "atan"
                        | "arctan"
                        | "tanh"
                        | "abs"
                        | "sign"
                        | "floor"
                        | "ceil"
                        | "trunc"
                        | "cbrt"
                        | "exp"
                        | "erf"
                        | "erfc"
                ) =>
        {
            Expr::Call(name.clone(), vec![lift_range(&args[0], lane, range, needs)?])
        }
        _ => return None,
    })
}


/// A number, possibly negated (`-3` parses as a negation of 3).
fn signed_number(e: &Expr) -> Option<f64> {
    match e {
        Expr::Num(n) => Some(*n),
        Expr::Unary(TokenKind::Minus, x) => signed_number(x).map(|n| -n),
        _ => None,
    }
}

/// What a lifted term needs of the lane for every element to be defined.
#[derive(Clone, Copy)]
enum Need {
    NonZero,
    NonNegative,
    Positive,
}
impl Need {
    /// Proved over every whole number of `[lo, hi]` from an enclosure of the expression;
    /// anything the enclosure cannot bound fails.
    fn holds(self, e: &Expr, lane: &str, lo: f64, hi: f64) -> bool {
        let Some((a, b)) = lane_bounds(e, lane, lo, hi) else {
            return false;
        };
        let slack = 1e-9 * a.abs().max(b.abs());
        match self {
            Need::NonZero => a > slack || b < -slack,
            Need::NonNegative => a >= 0.0,
            Need::Positive => a > slack,
        }
    }
}

/// A closed interval containing the value of `e` for every lane value in `[lo, hi]`.
fn lane_bounds(e: &Expr, lane: &str, lo: f64, hi: f64) -> Option<(f64, f64)> {
    let r = match e {
        Expr::Num(n) => (*n, *n),
        Expr::Var(v) if v == lane => (lo, hi),
        Expr::Unary(TokenKind::Plus, x) => lane_bounds(x, lane, lo, hi)?,
        Expr::Unary(TokenKind::Minus, x) => {
            let (a, b) = lane_bounds(x, lane, lo, hi)?;
            (-b, -a)
        }
        Expr::Binary(op @ (TokenKind::Plus | TokenKind::Minus | TokenKind::Star), a, b) => {
            let (a0, a1) = lane_bounds(a, lane, lo, hi)?;
            let (b0, b1) = lane_bounds(b, lane, lo, hi)?;
            match op {
                TokenKind::Plus => (a0 + b0, a1 + b1),
                TokenKind::Minus => (a0 - b1, a1 - b0),
                _ => {
                    let p = [a0 * b0, a0 * b1, a1 * b0, a1 * b1];
                    (p.iter().cloned().fold(f64::INFINITY, f64::min), p.iter().cloned().fold(f64::NEG_INFINITY, f64::max))
                }
            }
        }
        Expr::Binary(TokenKind::Caret, a, n) => {
            let Expr::Num(n) = n.as_ref() else { return None };
            if n.fract() != 0.0 || !(0.0..=64.0).contains(n) {
                return None;
            }
            let (a0, a1) = lane_bounds(a, lane, lo, hi)?;
            let n = *n as i32;
            if n == 0 {
                (1.0, 1.0)
            } else if n % 2 == 1 {
                (a0.powi(n), a1.powi(n))
            } else if a0 >= 0.0 {
                (a0.powi(n), a1.powi(n))
            } else if a1 <= 0.0 {
                (a1.powi(n), a0.powi(n))
            } else {
                (0.0, a0.abs().max(a1.abs()).powi(n))
            }
        }
        Expr::Call(name, args) if args.len() == 1 && name == "abs" => {
            let (a, b) = lane_bounds(&args[0], lane, lo, hi)?;
            if a >= 0.0 {
                (a, b)
            } else if b <= 0.0 {
                (-b, -a)
            } else {
                (0.0, a.abs().max(b.abs()))
            }
        }
        _ => return None,
    };
    (r.0.is_finite() && r.1.is_finite()).then_some(r)
}

/// `e` with the free variable `from` renamed `to`; `None` if `e` rebinds `from`
/// (a comprehension or a range) or is not one of the forms a lifted term may take.
fn rename_variable(e: &Expr, from: &str, to: &str) -> Option<Expr> {
    Some(match e {
        Expr::Num(_) => e.clone(),
        Expr::Var(v) if v == from => Expr::Var(to.into()),
        Expr::Var(_) => e.clone(),
        Expr::Unary(op, x) => Expr::Unary(op.clone(), Box::new(rename_variable(x, from, to)?)),
        Expr::Binary(op, a, b) => Expr::Binary(
            op.clone(),
            Box::new(rename_variable(a, from, to)?),
            Box::new(rename_variable(b, from, to)?),
        ),
        Expr::Call(name, args) => Expr::Call(
            name.clone(),
            args.iter().map(|a| rename_variable(a, from, to)).collect::<Option<_>>()?,
        ),
        _ => return None,
    })
}

pub(super) fn cmp(op: &TokenKind) -> Option<Cmp> {
    Some(match op {
        TokenKind::Eq | TokenKind::EqEq => Cmp::Eq,
        TokenKind::Ne => Cmp::Ne,
        TokenKind::Lt => Cmp::Lt,
        TokenKind::Le => Cmp::Le,
        TokenKind::Gt => Cmp::Gt,
        TokenKind::Ge => Cmp::Ge,
        _ => return None,
    })
}

/// Collect every name `e` reads or calls, binders included (conservatively, a
/// bound name is treated as read). Returns false when `e` draws random values
/// or substitutes with `with`.
fn scan(
    e: &Expr,
    names: &mut std::collections::HashSet<String>,
    calls: &mut std::collections::HashSet<String>,
) -> bool {
    let all = |items: &[Expr], names: &mut _, calls: &mut _| {
        items.iter().all(|item| scan(item, names, calls))
    };
    match e {
        Expr::Num(_) | Expr::Bool(_) => true,
        Expr::Var(name) => {
            names.insert(name.clone());
            true
        }
        Expr::Unary(_, x) | Expr::Factorial(x) => scan(x, names, calls),
        Expr::Projection(x, property) => property != "random" && scan(x, names, calls),
        Expr::Binary(_, a, b) | Expr::Point(a, b) | Expr::Index(a, b) => {
            scan(a, names, calls) && scan(b, names, calls)
        }
        Expr::Call(name, args) => {
            if matches!(name.as_str(), "random" | "shuffle" | "sample") {
                return false;
            }
            calls.insert(name.clone());
            all(args, names, calls)
        }
        Expr::MethodCall(x, method, args) => {
            !matches!(method.as_str(), "random" | "sample")
                && scan(x, names, calls)
                && all(args, names, calls)
        }
        Expr::List(items) => all(items, names, calls),
        // Substitutions recompute dependent definitions; the contract keeps
        // them on the interpreter (or on `Let` lowering) and never folds them.
        Expr::With(..) => false,
        Expr::Comprehension(bindings, body) => {
            bindings.iter().all(|(name, value)| {
                names.insert(name.clone());
                scan(value, names, calls)
            }) && scan(body, names, calls)
        }
        Expr::Sequence(start, step, end) => {
            scan(start, names, calls)
                && step.as_ref().is_none_or(|step| scan(step, names, calls))
                && scan(end, names, calls)
        }
        Expr::Slice(start, end) => [start, end]
            .into_iter()
            .flatten()
            .all(|x| scan(x, names, calls)),
        Expr::MatrixIndex(base, rows, cols) => {
            scan(base, names, calls)
                && [rows, cols]
                    .into_iter()
                    .flatten()
                    .all(|x| scan(x, names, calls))
        }
        Expr::Piece(branches) => branches.iter().all(|(condition, value)| {
            condition
                .as_ref()
                .is_none_or(|condition| scan(condition, names, calls))
                && scan(value, names, calls)
        }),
        Expr::CompareChain(operands, _) => all(operands, names, calls),
    }
}
