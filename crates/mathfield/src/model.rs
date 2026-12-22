//! The document: a tree of rows.

/// A sequence of nodes read left to right.
pub type Row = Vec<Node>;

/// How deep structures may nest. Reading, writing and drawing recurse, and WebAssembly's
/// stack is small, so past this an opening bracket stays a plain character.
pub const MAX_DEPTH: usize = 200;

#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    /// A letter, digit or punctuation mark typed as itself.
    Char(char),
    /// A named symbol such as `alpha`, `pi`, `infty`, `cdot`, `le`.
    Symbol(String),
    /// Horizontal space, as the LaTeX command that makes it: `,` `;` `:` `!` ` ` `quad` `qquad`.
    /// It separates words (`for 0`) and is kept through every round trip.
    Space(String),
    /// An operator name set upright: `sin`, `ln`, `max`, ...
    Func(String),
    Frac { num: Row, den: Row },
    Sqrt { index: Option<Row>, body: Row },
    /// Superscript and/or subscript attached to the node before it.
    Script { sup: Option<Row>, sub: Option<Row> },
    /// A bracket pair around a body. `open` and `close` are `(` `)`, `[` `]`, `{` `}` or `|` `|`.
    Delim { open: char, close: char, body: Row },
    /// `sum`, `prod` or `int` with optional limits; its operand follows it in the row.
    BigOp { kind: BigKind, lower: Row, upper: Row },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BigKind {
    Sum,
    Prod,
    Int,
}

impl BigKind {
    pub fn command(self) -> &'static str {
        match self {
            BigKind::Sum => "sum",
            BigKind::Prod => "prod",
            BigKind::Int => "int",
        }
    }
    pub fn glyph(self) -> char {
        match self {
            BigKind::Sum => '∑',
            BigKind::Prod => '∏',
            BigKind::Int => '∫',
        }
    }
}

impl Node {
    /// Number of rows this node owns.
    pub fn slot_count(&self) -> usize {
        match self {
            Node::Char(_) | Node::Symbol(_) | Node::Space(_) | Node::Func(_) => 0,
            Node::Frac { .. } | Node::BigOp { .. } => 2,
            Node::Sqrt { index, .. } => 1 + usize::from(index.is_some()),
            Node::Script { sup, sub } => usize::from(sup.is_some()) + usize::from(sub.is_some()),
            Node::Delim { .. } => 1,
        }
    }

    /// The `i`th row, in the order a caret visits them: numerator then denominator,
    /// root index then radicand, superscript then subscript, lower then upper limit.
    pub fn slot(&self, i: usize) -> Option<&Row> {
        match self {
            Node::Frac { num, den } => [num, den].into_iter().nth(i),
            Node::Sqrt { index, body } => match index {
                Some(index) => [index, body].into_iter().nth(i),
                None => (i == 0).then_some(body),
            },
            Node::Script { sup, sub } => [sup.as_ref(), sub.as_ref()]
                .into_iter()
                .flatten()
                .nth(i),
            Node::Delim { body, .. } => (i == 0).then_some(body),
            Node::BigOp { lower, upper, .. } => [lower, upper].into_iter().nth(i),
            _ => None,
        }
    }

    pub fn slot_mut(&mut self, i: usize) -> Option<&mut Row> {
        match self {
            Node::Frac { num, den } => [num, den].into_iter().nth(i),
            Node::Sqrt { index, body } => match index {
                Some(index) => [index, body].into_iter().nth(i),
                None => (i == 0).then_some(body),
            },
            Node::Script { sup, sub } => [sup.as_mut(), sub.as_mut()]
                .into_iter()
                .flatten()
                .nth(i),
            Node::Delim { body, .. } => (i == 0).then_some(body),
            Node::BigOp { lower, upper, .. } => [lower, upper].into_iter().nth(i),
            _ => None,
        }
    }

    /// Whether this node can be the operand of `/`, `^` and `_` typed after it.
    pub fn is_operand(&self) -> bool {
        match self {
            Node::Char(c) => c.is_alphanumeric() || *c == '.',
            Node::Symbol(name) => !matches!(
                name.as_str(),
                "cdot" | "times" | "pm" | "mp" | "div" | "le" | "ge" | "ne" | "approx" | "to" | "sim" | "in" | "notin"
                    | "subset" | "supset" | "subseteq" | "supseteq" | "cup" | "cap" | "equiv" | "cong" | "propto"
                    | "perp" | "parallel" | "therefore" | "ldots" | "circ" | "forall" | "exists"
            ),
            Node::Func(_) | Node::Space(_) | Node::BigOp { .. } => false,
            Node::Frac { .. } | Node::Sqrt { .. } | Node::Delim { .. } | Node::Script { .. } => true,
        }
    }
}

/// One step of a path into the tree: the node's index in its row and which of its slots.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Step {
    pub node: usize,
    pub slot: usize,
}

/// A caret position: the rows to descend through, then an offset in the final row
/// (0 is before its first node).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Cursor {
    pub path: Vec<Step>,
    pub offset: usize,
}

pub fn row_at<'a>(root: &'a Row, path: &[Step]) -> Option<&'a Row> {
    let mut row = root;
    for step in path {
        row = row.get(step.node)?.slot(step.slot)?;
    }
    Some(row)
}

pub fn row_at_mut<'a>(root: &'a mut Row, path: &[Step]) -> Option<&'a mut Row> {
    let mut row = root;
    for step in path {
        row = row.get_mut(step.node)?.slot_mut(step.slot)?;
    }
    Some(row)
}
