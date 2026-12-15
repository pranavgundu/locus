//! LaTeX in and out. The writer emits one canonical spelling for every document; the
//! reader accepts that spelling plus the common alternatives (`\dfrac`, `\left|`,
//! `x^2`, `\operatorname{name}`, thin spaces) and never fails: what it does not
//! understand is kept as literal characters.
use crate::model::{BigKind, Node, Row};
use crate::names;

pub fn write(row: &Row) -> String {
    let mut writer = Writer { out: String::new(), command_open: false };
    writer.row(row);
    writer.out
}

/// Output so far, and whether it ends in a letter command (`\\pi`) that a following
/// letter would run into; a space is written only then.
struct Writer {
    out: String,
    command_open: bool,
}

impl Writer {
    fn text(&mut self, text: &str) {
        if self.command_open && text.starts_with(|c: char| c.is_ascii_alphabetic()) {
            self.out.push(' ');
        }
        self.command_open = false;
        self.out.push_str(text);
    }

    /// `\\name`, which swallows the letters that follow unless a space intervenes.
    fn command(&mut self, name: &str) {
        self.text("\\");
        self.out.push_str(name);
        self.command_open = name.ends_with(|c: char| c.is_ascii_alphabetic());
    }

    fn row(&mut self, row: &Row) {
        for (i, node) in row.iter().enumerate() {
            self.node(node);
            // A script after an operator whose matching limit is empty would read back as that limit.
            if let (Node::BigOp { lower, upper, .. }, Some(Node::Script { sup, sub })) = (node, row.get(i + 1)) {
                let first_empty = if sub.is_some() { lower.is_empty() } else { sup.is_some() && upper.is_empty() };
                if first_empty {
                    self.text("{}");
                }
            }
        }
    }

    fn group(&mut self, row: &Row) {
        self.text("{");
        self.row(row);
        self.text("}");
    }

    fn node(&mut self, node: &Node) {
        match node {
            Node::Char(c) => match c {
                '{' | '}' | '%' | '&' | '#' | '$' | '_' => {
                    self.text("\\");
                    self.out.push(*c);
                }
                '\\' => self.command("backslash"),
                // The engine reads a regression's `~` as LaTeX `\sim`.
                '~' => self.command("sim"),
                c => self.text(&c.to_string()),
            },
            Node::Symbol(name) => self.command(name),
            Node::Space(command) => {
                self.text("\\");
                self.out.push_str(command);
                // `\\ ` is a command whose name is the space itself.
                self.command_open = false;
                if command.len() > 1 {
                    self.out.push(' ');
                }
            }
            Node::Func(name) => {
                if names::latex_defines(name) {
                    self.command(name);
                } else {
                    self.text("\\operatorname");
                    self.group(&name.chars().map(Node::Char).collect());
                }
            }
            Node::Frac { num, den } => {
                self.command("frac");
                self.group(num);
                self.group(den);
            }
            Node::Sqrt { index, body } => {
                self.command("sqrt");
                if let Some(index) = index {
                    self.text("[");
                    if index.iter().any(|n| matches!(n, Node::Char(']'))) {
                        self.group(index);
                    } else {
                        self.row(index);
                    }
                    self.text("]");
                }
                self.group(body);
            }
            Node::Script { sup, sub } => {
                if let Some(sub) = sub {
                    self.text("_");
                    self.group(sub);
                }
                if let Some(sup) = sup {
                    self.text("^");
                    self.group(sup);
                }
            }
            Node::Delim { open, close, body } => {
                self.command("left");
                self.delim(*open);
                self.row(body);
                self.command("right");
                self.delim(*close);
            }
            Node::BigOp { kind, lower, upper } => {
                self.command(kind.command());
                if !lower.is_empty() {
                    self.text("_");
                    self.group(lower);
                }
                if !upper.is_empty() {
                    self.text("^");
                    self.group(upper);
                }
            }
        }
    }

    fn delim(&mut self, c: char) {
        match c {
            '{' => self.text("\\{"),
            '}' => self.text("\\}"),
            c => self.text(&c.to_string()),
        }
    }
}

/// Commands that only decorate their argument (`\bar{x}`, `\mathbf{v}`): read as the argument.
const WRAPPERS: &[&str] = &[
    "bar", "overline", "underline", "hat", "widehat", "vec", "tilde", "widetilde", "dot", "ddot", "mathbf", "mathit",
    "mathsf", "mathcal", "mathbb", "boldsymbol", "textbf", "textit", "mathtt",
];

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Char(char),
    Command(String),
    Open,
    Close,
}

fn tokenize(source: &str) -> Vec<Token> {
    let chars: Vec<char> = source.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0;
    // Brace depth inside a `\text{...}`, where spaces are part of the words.
    let mut text_depth = 0usize;
    let mut text_next = false;
    while i < chars.len() {
        match chars[i] {
            '{' => {
                if text_depth > 0 {
                    text_depth += 1;
                } else if text_next {
                    text_depth = 1;
                }
                text_next = false;
                tokens.push(Token::Open);
            }
            '}' => {
                text_depth = text_depth.saturating_sub(1);
                tokens.push(Token::Close);
            }
            c if c.is_whitespace() && text_depth > 0 => tokens.push(Token::Char('\u{a0}')),
            '\\' => {
                let mut j = i + 1;
                if j < chars.len() && chars[j].is_ascii_alphabetic() {
                    while j < chars.len() && chars[j].is_ascii_alphabetic() {
                        j += 1;
                    }
                } else if j < chars.len() {
                    j += 1;
                }
                let name: String = chars[i + 1..j].iter().collect();
                text_next = matches!(name.as_str(), "text" | "textrm" | "operatorname" | "mathrm");
                tokens.push(Token::Command(name));
                i = j;
                continue;
            }
            c if c.is_whitespace() => {}
            c => tokens.push(Token::Char(c)),
        }
        i += 1;
    }
    tokens
}

pub fn read(source: &str) -> Row {
    let tokens = tokenize(source);
    let mut parser = Parser { tokens: &tokens, at: 0 };
    parser.row(&[])
}

struct Parser<'a> {
    tokens: &'a [Token],
    at: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.at)
    }

    fn next(&mut self) -> Option<Token> {
        let token = self.tokens.get(self.at).cloned();
        self.at += usize::from(token.is_some());
        token
    }

    /// One argument: a braced row, or the single next token.
    fn argument(&mut self) -> Row {
        match self.peek() {
            Some(Token::Open) => {
                self.at += 1;
                let row = self.row(&[Token::Close]);
                if self.peek() == Some(&Token::Close) {
                    self.at += 1;
                }
                row
            }
            Some(Token::Close) | None => Vec::new(),
            Some(_) => self.atom().into_iter().collect(),
        }
    }

    /// A row ends at one of `stops` (not consumed) or at the end of input.
    fn row(&mut self, stops: &[Token]) -> Row {
        let mut row = Row::new();
        while let Some(token) = self.peek() {
            if stops.contains(token) {
                break;
            }
            if let Token::Close = token {
                // A stray `}` is kept as text.
                self.at += 1;
                row.push(Node::Char('}'));
                continue;
            }
            match token {
                Token::Open => {
                    // A bare group only groups: splice its contents in place.
                    self.at += 1;
                    let mut inner = self.row(&[Token::Close]);
                    if self.peek() == Some(&Token::Close) {
                        self.at += 1;
                    }
                    row.append(&mut inner);
                }
                Token::Char('^') | Token::Char('_') => {
                    let up = *token == Token::Char('^');
                    self.at += 1;
                    let argument = self.argument();
                    attach(&mut row, up, argument);
                }
                // Accents and font switches have no drawing of their own here: keep what they wrap.
                Token::Command(name) if WRAPPERS.contains(&name.as_str()) => {
                    self.at += 1;
                    let mut inner = self.argument();
                    row.append(&mut inner);
                }
                _ => {
                    if let Some(node) = self.atom() {
                        row.push(node);
                    }
                }
            }
        }
        row
    }

    fn big_limits(&mut self) -> (Row, Row) {
        let (mut lower, mut upper) = (Row::new(), Row::new());
        let (mut seen_up, mut seen_down) = (false, false);
        while let Some(Token::Char(c @ ('^' | '_'))) = self.peek().cloned() {
            // One limit of each kind; a repeat is a script on the operator.
            if (c == '^' && seen_up) || (c == '_' && seen_down) {
                break;
            }
            self.at += 1;
            let argument = self.argument();
            if c == '^' {
                upper = argument;
                seen_up = true;
            } else {
                lower = argument;
                seen_down = true;
            }
        }
        (lower, upper)
    }

    fn delimiter(&mut self) -> Option<char> {
        match self.next()? {
            Token::Char(c) => Some(c),
            Token::Command(name) => match name.as_str() {
                "{" | "lbrace" => Some('{'),
                "}" | "rbrace" => Some('}'),
                "|" | "vert" | "lvert" | "rvert" => Some('|'),
                "langle" => Some('('),
                "rangle" => Some(')'),
                _ => None,
            },
            _ => None,
        }
    }

    fn atom(&mut self) -> Option<Node> {
        let token = self.next()?;
        Some(match token {
            Token::Char(c) => Node::Char(match c {
                '*' => return Some(Node::Symbol("cdot".into())),
                c => c,
            }),
            Token::Open => return None,
            Token::Close => return None,
            Token::Command(name) => return self.command(&name),
        })
    }

    fn command(&mut self, name: &str) -> Option<Node> {
        Some(match name {
            // Each kind of horizontal space keeps its width; the engine reads them all as a space.
            "," | ";" | ":" | "!" | " " | "quad" | "qquad" => Node::Space(name.into()),
            "displaystyle" | "textstyle" | "limits" | "nolimits" => return None,
            "backslash" => Node::Char('\\'),
            "frac" | "dfrac" | "tfrac" | "cfrac" => {
                let num = self.argument();
                let den = self.argument();
                Node::Frac { num, den }
            }
            "sqrt" => {
                let index = if self.peek() == Some(&Token::Char('[')) {
                    self.at += 1;
                    let mut index = Row::new();
                    while let Some(token) = self.peek() {
                        if *token == Token::Char(']') {
                            self.at += 1;
                            break;
                        }
                        let mut inner = self.row(&[Token::Char(']')]);
                        index.append(&mut inner);
                    }
                    Some(index)
                } else {
                    None
                };
                let body = self.argument();
                Node::Sqrt { index, body }
            }
            "left" => {
                let open = self.delimiter().unwrap_or('(');
                let body = self.row(&[Token::Command("right".into())]);
                let close = if self.peek() == Some(&Token::Command("right".into())) {
                    self.at += 1;
                    self.delimiter().unwrap_or(')')
                } else {
                    match open {
                        '(' => ')',
                        '[' => ']',
                        '{' => '}',
                        c => c,
                    }
                };
                Node::Delim { open, close, body }
            }
            "sum" | "prod" | "int" => {
                let kind = match name {
                    "sum" => BigKind::Sum,
                    "prod" => BigKind::Prod,
                    _ => BigKind::Int,
                };
                while matches!(self.peek(), Some(Token::Command(c)) if c == "limits" || c == "nolimits") {
                    self.at += 1;
                }
                let (lower, upper) = self.big_limits();
                Node::BigOp { kind, lower, upper }
            }
            "operatorname" | "mathrm" | "text" | "textrm" => {
                let row = self.argument();
                let word: String = row
                    .iter()
                    .filter_map(|n| if let Node::Char(c) = n { Some(if *c == '\u{a0}' { ' ' } else { *c }) } else { None })
                    .collect();
                if word.is_empty() {
                    return None;
                }
                Node::Func(word)
            }
            "{" | "lbrace" => Node::Char('{'),
            "}" | "rbrace" => Node::Char('}'),
            "|" | "vert" => Node::Char('|'),
            "%" | "&" | "#" | "$" | "_" => Node::Char(name.chars().next()?),
            "le" | "leq" | "leqslant" => Node::Symbol("le".into()),
            "ge" | "geq" | "geqslant" => Node::Symbol("ge".into()),
            "ne" | "neq" => Node::Symbol("ne".into()),
            "ast" => Node::Symbol("cdot".into()),
            "rightarrow" => Node::Symbol("to".into()),
            "dots" | "cdots" => Node::Symbol("ldots".into()),
            name if names::is_function(name) => Node::Func(name.to_string()),
            name if names::is_symbol(name) => Node::Symbol(name.to_string()),
            // An unknown command stays visible as its name, upright, rather than losing letters.
            other if other.chars().count() > 1 && other.chars().all(|c| c.is_ascii_alphabetic()) => Node::Func(other.to_string()),
            other => {
                return other.chars().next().map(Node::Char);
            }
        })
    }
}

/// Attach a script argument to the preceding node, merging with an existing script.
fn attach(row: &mut Row, up: bool, argument: Row) {
    if let Some(Node::Script { sup, sub }) = row.last_mut() {
        let slot = if up { sup } else { sub };
        if slot.is_none() {
            *slot = Some(argument);
            return;
        }
    }
    row.push(if up {
        Node::Script { sup: Some(argument), sub: None }
    } else {
        Node::Script { sup: None, sub: Some(argument) }
    });
}
