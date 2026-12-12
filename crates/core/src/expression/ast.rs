#[derive(Clone, Debug, PartialEq)]
pub(super) enum TokenKind {
    Number(f64),
    Ident(String),
    Plus,
    Minus,
    /// `±` and `∓`. The parser rewrites them into lists, so they never reach an `Expr`.
    PlusMinus,
    MinusPlus,
    Star,
    Slash,
    Percent,
    Caret,
    Bang,
    Eq,
    EqEq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
    LParen,
    RParen,
    LBracket,
    RBracket,
    LBrace,
    RBrace,
    Comma,
    Colon,
    For,
    In,
    With,
    Ellipsis,
    Semicolon,
    Dot,
    DotProduct,
    Cross,
    Eof,
}

#[derive(Clone, Debug)]
pub(super) struct Token {
    pub(super) kind: TokenKind,
    pub(super) pos: usize,
}

#[derive(Clone, Debug)]
pub(super) enum Expr {
    Num(f64),
    Bool(bool),
    Var(String),
    Unary(TokenKind, Box<Expr>),
    Binary(TokenKind, Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
    List(Vec<Expr>),
    Point(Box<Expr>, Box<Expr>),
    Projection(Box<Expr>, String),
    MethodCall(Box<Expr>, String, Vec<Expr>),
    Comprehension(Vec<(String, Expr)>, Box<Expr>),
    Sequence(Box<Expr>, Option<Box<Expr>>, Box<Expr>),
    With(Box<Expr>, Vec<(String, Expr)>),
    Factorial(Box<Expr>),
    Index(Box<Expr>, Box<Expr>),
    Slice(Option<Box<Expr>>, Option<Box<Expr>>),
    MatrixIndex(Box<Expr>, Option<Box<Expr>>, Option<Box<Expr>>),
    Piece(Vec<(Option<Expr>, Expr)>),
    CompareChain(Vec<Expr>, Vec<TokenKind>),
}

#[derive(Clone, Debug)]
pub struct CompiledExpression {
    pub(super) ast: Expr,
}
