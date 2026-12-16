use super::Bound;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Kind {
    Num,
    Bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Bin {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Pow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Cmp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum F1 {
    Sin,
    Cos,
    Tan,
    Csc,
    Sec,
    Cot,
    Asin,
    Acos,
    Atan,
    Acsc,
    Asec,
    Acot,
    Sinh,
    Cosh,
    Tanh,
    Asinh,
    Acosh,
    Atanh,
    Csch,
    Sech,
    Coth,
    Sqrt,
    Cbrt,
    IsDefined,
    Sign,
    Abs,
    Floor,
    Ceil,
    Round,
    Trunc,
    Exp,
    Ln,
    Log10,
    Log2,
    Erf,
    Erfc,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum F2 {
    Atan2,
    Atan2Degrees,
    LogBase,
    Mod,
    Pow,
    NthRoot,
    Round,
}

/// `D.pdf(x)` / `D.cdf(x)` of a distribution that is the same for every sample.
pub(super) struct DistCall {
    pub(super) value: crate::expression::Value,
    pub(super) method: String,
    /// The method resolved once (see `distribution_scalar`); `None` runs the interpreter's.
    scalar: Option<super::super::methods::DistributionScalar>,
}

impl std::fmt::Debug for DistCall {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DistCall")
            .field("value", &self.value)
            .field("method", &self.method)
            .finish()
    }
}

impl DistCall {
    pub(super) fn new(value: crate::expression::Value, method: String) -> Self {
        let scalar = super::super::methods::distribution_scalar(&value, &method);
        Self {
            value,
            method,
            scalar,
        }
    }

    /// The method at `x`, NaN where it is undefined or fails.
    pub(super) fn eval(&self, x: f64) -> f64 {
        if x.is_nan() {
            return f64::NAN;
        }
        if let Some(scalar) = &self.scalar {
            return scalar(x);
        }
        // pdf and cdf draw no random numbers; the generator is never read.
        let mut rng = crate::statistics::SeededRng::new(0);
        match super::super::methods::distribution_method(
            self.value.clone(),
            &self.method,
            vec![crate::expression::Value::Number(x)],
            &mut rng,
        ) {
            Ok(crate::expression::Value::Number(n)) => n,
            _ => f64::NAN,
        }
    }
}

#[derive(Clone, Debug)]
pub(super) enum Node {
    Const(f64),
    Slot(usize),
    Lookup(std::sync::Arc<[f64]>, Bound, Box<Node>),
    /// Evaluated by the interpreter's own distribution method, so values match it exactly.
    Dist(std::sync::Arc<DistCall>, Box<Node>),
    Neg(Box<Node>),
    Bin(Bin, Box<Node>, Box<Node>),
    Cmp(Cmp, Box<Node>, Box<Node>),
    Chain(Vec<Node>, Vec<Cmp>),
    And(Box<Node>, Box<Node>),
    Or(Box<Node>, Box<Node>),
    F1(F1, bool, Box<Node>),
    F2(F2, Box<Node>, Box<Node>),
    MinMax(bool, Vec<Node>),
    Piece(Vec<(Option<Node>, Node)>),
    Let(Vec<(usize, Node)>, Box<Node>),
    /// `sum`/`prod` over an integer range, as the interpreter evaluates it: from ⌈lo⌉ to
    /// ⌊hi⌋ by an integer step, compensated summation, undefined past the list limit.
    Series {
        body: Box<Node>,
        slot: usize,
        lo: Box<Node>,
        hi: Box<Node>,
        step: Option<Box<Node>>,
        product: bool,
        /// A sum over the elements of a list, as the list functions evaluate
        /// it (compensated differently from the aggregate form), divided by
        /// this count: 1 for `total`, the length for `mean`.
        list_divisor: Option<f64>,
    },
    Integral {
        body: Box<Node>,
        slot: usize,
        lo: Box<Node>,
        hi: Box<Node>,
        max_evaluations: usize,
    },
    /// A tail-recursive function, called with its arguments, run as a loop. `slots` hold its
    /// parameters, starting at `init`. Each pass evaluates `body`, a piecewise whose branches
    /// either give the result or are [`Node::Next`], which replaces every parameter and goes
    /// round again. After `limit` passes without a result it is undefined, as a recursion that
    /// never ends is.
    Iterate {
        slots: Vec<usize>,
        init: Vec<Node>,
        body: Box<Node>,
        limit: usize,
    },
    /// Only in the value of an [`Node::Iterate`] branch: the next values of its parameters.
    Next(Vec<Node>),
}
