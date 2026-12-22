//! LaTeX in and out.
use crate::model::{BigKind, MAX_DEPTH, Node, Row};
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
            // Subscript first, this one would read back as belonging to the exponent before it.
            if let Node::Script { sup: Some(sup), sub: Some(sub) } = node
                && i > 0
                && matches!(row[i - 1], Node::Script { sub: None, .. })
            {
                self.text("^");
                self.group(sup);
                self.text("_");
                self.group(sub);
                continue;
            }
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
                // Bare, it would read back as a script.
                '^' => self.text("\\^"),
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
                    self.text("\\operatorname{");
                    for c in name.chars() {
                        if matches!(c, '{' | '}' | '%' | '&' | '#' | '$' | '_' | '^' | '\\') {
                            self.out.push('\\');
                        }
                        self.out.push(c);
                    }
                    self.out.push('}');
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
    "mathsf", "mathcal", "mathbb", "boldsymbol", "textbf", "textit", "mathtt", "mathopen", "mathclose", "mathbin",
    "mathrel", "mathord", "mathop", "mathstrut", "bm", "mbox",
];

/// Commands that change only the look of what follows: read as nothing.
const IGNORED: &[&str] = &[
    "displaystyle", "textstyle", "scriptstyle", "scriptscriptstyle", "limits", "nolimits", "rm", "bf", "it", "middle",
    "big", "Big", "bigg", "Bigg", "bigl", "Bigl", "biggl", "Biggl", "bigr", "Bigr", "biggr", "Biggr", "bigm", "Bigm",
    "biggm", "Biggm", "nonumber", "notag", "relax",
];

/// Commands whose one argument is a setting or invisible: both are read as nothing.
const DROPPED: &[&str] = &["color", "hspace", "vspace", "phantom", "hphantom", "vphantom", "label", "tag", "end"];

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
            c => {
                // `\text1` has taken its argument; the star of `\operatorname*` is not one.
                text_next &= c == '*';
                tokens.push(Token::Char(c));
            }
        }
        i += 1;
    }
    tokens
}

pub fn read(source: &str) -> Row {
    read_within(source, 0)
}

/// Read LaTeX that will be inserted `depth` slots deep. Structures that would nest past
/// [`MAX_DEPTH`] are read as the flat characters in them.
pub fn read_within(source: &str, depth: usize) -> Row {
    let tokens = tokenize(undelimited(source));
    let mut parser = Parser { tokens: &tokens, at: 0, depth, groups: 0, lefts: 0 };
    if depth >= MAX_DEPTH { parser.flat(Stop::End) } else { parser.row(Stop::End) }
}

/// The formula inside `$...$`, `$$...$$`, `\(...\)` or `\[...\]`, if that is all there is.
fn undelimited(source: &str) -> &str {
    let text = source.trim();
    for (open, close) in [("$$", "$$"), ("$", "$"), ("\\(", "\\)"), ("\\[", "\\]")] {
        if let Some(inner) = text.strip_prefix(open).and_then(|t| t.strip_suffix(close))
            && !inner.ends_with('\\')
            && !inner.contains(open)
        {
            return inner;
        }
    }
    source
}

/// What ends a row besides the end of the input (never consumed by the row).
#[derive(Clone, Copy, PartialEq)]
enum Stop {
    /// The input, or a `}` or `\right` that belongs to something outside.
    End,
    Char(char),
    Command(&'static str),
    /// `&`, `\\` or `\end`: the edge of a cell in an environment.
    Cell,
}

struct Parser<'a> {
    tokens: &'a [Token],
    at: usize,
    /// How many rows enclose what is being read, in the document and in the reader.
    depth: usize,
    /// Open `{` groups; without one a `}` is stray.
    groups: usize,
    /// `\left`s open in this group; without one a `\right` is stray.
    lefts: usize,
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

    fn eat(&mut self, token: &Token) -> bool {
        let found = self.peek() == Some(token);
        self.at += usize::from(found);
        found
    }

    fn peek_command(&self) -> Option<&str> {
        match self.peek() {
            Some(Token::Command(name)) => Some(name),
            _ => None,
        }
    }

    fn eat_command(&mut self, name: &str) -> bool {
        let found = self.peek_command() == Some(name);
        self.at += usize::from(found);
        found
    }

    /// The contents of a group whose `{` has been read, through its `}`.
    fn group(&mut self) -> Row {
        let lefts = std::mem::take(&mut self.lefts);
        self.groups += 1;
        let row = self.nested(Stop::End);
        self.groups -= 1;
        self.lefts = lefts;
        self.eat(&Token::Close);
        row
    }

    /// One argument: a braced row, or the single next token.
    fn argument(&mut self) -> Row {
        // Accents and font switches have no drawing of their own: take what they wrap.
        while self.peek_command().is_some_and(|name| WRAPPERS.contains(&name) || IGNORED.contains(&name)) {
            self.at += 1;
        }
        match self.peek() {
            Some(Token::Open) => {
                self.at += 1;
                self.group()
            }
            // A script mark has no argument to give: `^^` is an empty exponent and another.
            Some(Token::Close | Token::Char('^' | '_')) | None => Vec::new(),
            Some(Token::Command(name)) if matches!(name.as_str(), "right" | "end" | "over") => Vec::new(),
            Some(_) => {
                let mut row = Row::new();
                if self.depth + 1 >= MAX_DEPTH {
                    self.flat_token(&mut row);
                } else {
                    self.depth += 1;
                    self.atom(&mut row);
                    self.depth -= 1;
                }
                self.paired(row)
            }
        }
    }

    /// A row one level further in.
    fn nested(&mut self, stop: Stop) -> Row {
        if self.depth + 1 >= MAX_DEPTH {
            return self.flat(stop);
        }
        self.depth += 1;
        let row = self.row(stop);
        self.depth -= 1;
        row
    }

    fn stops(&self, stop: Stop, token: &Token) -> bool {
        match (token, stop) {
            (Token::Close, _) if self.groups > 0 => true,
            (Token::Command(c), _) if c == "right" && self.lefts > 0 => true,
            (Token::Char(c), Stop::Char(s)) => *c == s,
            (Token::Command(c), Stop::Command(s)) => c == s,
            (Token::Char('&'), Stop::Cell) => true,
            (Token::Command(c), Stop::Cell) => c == "\\" || c == "end",
            _ => false,
        }
    }

    /// Too deep for more structure: the characters and symbols up to the row's end, in a loop.
    fn flat(&mut self, stop: Stop) -> Row {
        let mut row = Row::new();
        let (mut groups, mut lefts) = (0usize, 0usize);
        while let Some(token) = self.peek() {
            if groups == 0 && lefts == 0 && self.stops(stop, token) {
                break;
            }
            match token {
                Token::Open => groups += 1,
                Token::Close if groups == 0 && self.groups > 0 => break,
                Token::Close => groups = groups.saturating_sub(1),
                Token::Command(c) if c == "left" => lefts += 1,
                Token::Command(c) if c == "right" => lefts = lefts.saturating_sub(1),
                _ => {
                    self.flat_token(&mut row);
                    continue;
                }
            }
            self.at += 1;
        }
        row
    }

    fn flat_token(&mut self, row: &mut Row) {
        match self.next() {
            Some(Token::Char('\u{a0}')) => {}
            Some(Token::Char('*')) => row.push(Node::Symbol("cdot".into())),
            Some(Token::Char('~')) => row.push(Node::Symbol("sim".into())),
            Some(Token::Char(c)) => row.push(Node::Char(c)),
            Some(Token::Command(name)) => match name.as_str() {
                "{" | "}" => row.extend(name.chars().map(Node::Char)),
                name => row.extend(symbol(name)),
            },
            _ => {}
        }
    }

    fn row(&mut self, stop: Stop) -> Row {
        let mut row = Row::new();
        while let Some(token) = self.peek() {
            if self.stops(stop, token) {
                break;
            }
            match token {
                Token::Close => {
                    // A stray `}` is kept as text.
                    self.at += 1;
                    row.push(Node::Char('}'));
                }
                Token::Open => {
                    // A bare group only groups: splice its contents in place.
                    self.at += 1;
                    let mut inner = self.group();
                    row.append(&mut inner);
                }
                Token::Char(c @ ('^' | '_')) => {
                    let up = *c == '^';
                    self.at += 1;
                    if up && let Some(primes) = self.primes() {
                        row.extend((0..primes).map(|_| Node::Char('\'')));
                    } else {
                        let argument = self.argument();
                        attach(&mut row, up, argument);
                    }
                }
                Token::Command(name) if WRAPPERS.contains(&name.as_str()) => {
                    let mut inner = self.argument();
                    row.append(&mut inner);
                }
                // `a \over b` divides everything before it in the group by everything after.
                Token::Command(name) if name == "over" => {
                    self.at += 1;
                    let num = self.paired(std::mem::take(&mut row));
                    let den = self.nested(stop);
                    row.push(Node::Frac { num, den });
                }
                _ => self.atom(&mut row),
            }
        }
        self.paired(row)
    }

    /// `row` with unsized brackets paired into structures, if every one of them has a partner
    /// here. A row with a bracket left over stays as the characters it was written with.
    fn paired(&self, mut row: Row) -> Row {
        join_scripts(&mut row);
        let mut open = Vec::new();
        let (mut deepest, mut pairs) = (0, 0);
        for node in &row {
            match node {
                Node::Char(c @ ('(' | '[' | '{')) => {
                    open.push(*c);
                    deepest = deepest.max(open.len());
                }
                Node::Char(c @ (')' | ']' | '}')) => match open.pop() {
                    Some(o) if (o == '{') == (*c == '}') => pairs += 1,
                    _ => return row,
                },
                _ => {}
            }
        }
        if pairs == 0 || !open.is_empty() || self.depth + deepest + height(&row) >= MAX_DEPTH {
            return row;
        }
        let mut outer: Vec<(char, Row)> = Vec::new();
        let mut out = Row::new();
        for node in row {
            match node {
                Node::Char(c @ ('(' | '[' | '{')) => outer.push((c, std::mem::take(&mut out))),
                Node::Char(close @ (')' | ']' | '}')) => {
                    let (open, before) = outer.pop().expect("an opener for every closer");
                    let body = std::mem::replace(&mut out, before);
                    out.push(Node::Delim { open, close, body });
                }
                node => out.push(node),
            }
        }
        out
    }

    /// `\prime`s that are the whole argument of a `^`, which are marks beside the letter.
    fn primes(&mut self) -> Option<usize> {
        let braced = self.peek() == Some(&Token::Open);
        let mut i = self.at + usize::from(braced);
        let from = i;
        while matches!(self.tokens.get(i), Some(Token::Command(c)) if c == "prime") {
            i += 1;
            if !braced {
                break;
            }
        }
        let count = i - from;
        if count == 0 || (braced && self.tokens.get(i) != Some(&Token::Close)) {
            return None;
        }
        self.at = i + usize::from(braced);
        Some(count)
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

    /// The fence after `\left` or `\right`; None, consuming nothing, if none is there. `.` is
    /// the invisible one, and floors and ceilings come back as `⌊⌋⌈⌉`.
    fn delimiter(&mut self) -> Option<char> {
        let c = match self.peek()? {
            Token::Char(c @ ('(' | ')' | '[' | ']' | '|' | '.' | '<' | '>' | '/')) => *c,
            Token::Command(name) => match name.as_str() {
                "{" | "lbrace" => '{',
                "}" | "rbrace" => '}',
                "|" | "vert" | "lvert" | "rvert" | "Vert" | "lVert" | "rVert" => '|',
                "langle" | "lgroup" => '(',
                "rangle" | "rgroup" => ')',
                "lbrack" => '[',
                "rbrack" => ']',
                "lfloor" => '⌊',
                "rfloor" => '⌋',
                "lceil" => '⌈',
                "rceil" => '⌉',
                _ => return None,
            },
            _ => return None,
        };
        self.at += 1;
        Some(c)
    }

    /// `\left` has been read: the fences and what they hold.
    fn left(&mut self, row: &mut Row) {
        // `\left{` for `\left\{`.
        let bare_brace = self.eat(&Token::Open);
        let open = if bare_brace { '{' } else { self.delimiter().unwrap_or('(') };
        self.lefts += 1;
        let groups = if bare_brace { std::mem::take(&mut self.groups) } else { self.groups };
        let mut body = self.nested(Stop::End);
        self.groups = groups;
        self.lefts -= 1;
        let mut close = None;
        if self.eat_command("right") {
            close = if bare_brace && self.eat(&Token::Close) { Some('}') } else { self.delimiter() };
        }
        let close = close.unwrap_or(partner(open));
        match (open, close) {
            ('⌊' | '⌈', _) => call(if open == '⌊' { "floor" } else { "ceil" }, body, row),
            // Invisible on both sides only groups; on one side it shows as the other's partner.
            ('.', '.') => row.append(&mut body),
            ('.', close) => row.push(Node::Delim { open: partner(plain_fence(close)), close: plain_fence(close), body }),
            (open, '.') => row.push(Node::Delim { open: plain_fence(open), close: partner(plain_fence(open)), body }),
            (open, close) => row.push(Node::Delim { open: plain_fence(open), close: plain_fence(close), body }),
        }
    }

    /// The contents of `\begin{...}`: matrices as the engine's `matrix([[1,2],[3,4]])`, cases as
    /// a brace piecewise. The editor has no grid of its own (docs/CASES.md).
    fn environment(&mut self, row: &mut Row) {
        let mut kind = String::new();
        if self.eat(&Token::Open) {
            while let Some(token) = self.next() {
                match token {
                    Token::Char(c) => kind.push(c),
                    Token::Close => break,
                    _ => {}
                }
            }
        }
        if kind == "array" && self.eat(&Token::Open) {
            // The column layout.
            while self.next().is_some_and(|t| t != Token::Close) {}
        }
        // The cells end up inside up to three bracket pairs.
        let (depth, groups, lefts) = (self.depth, std::mem::take(&mut self.groups), std::mem::take(&mut self.lefts));
        self.depth += 3;
        let mut rows: Vec<Vec<Row>> = vec![Vec::new()];
        loop {
            let cell = self.nested(Stop::Cell);
            rows.last_mut().expect("one row").push(cell);
            match self.next() {
                Some(Token::Char('&')) => {}
                Some(Token::Command(c)) if c == "\\" => rows.push(Vec::new()),
                Some(_) => {
                    self.argument();
                    break;
                }
                None => break,
            }
        }
        (self.depth, self.groups, self.lefts) = (depth, groups, lefts);
        rows.retain(|r| r.iter().any(|cell| !cell.is_empty()));
        let comma = || Node::Char(',');
        let list = |cells: Vec<Row>| Node::Delim { open: '[', close: ']', body: self.paired(joined(cells, comma())) };
        match kind.trim_end_matches('*') {
            "cases" | "dcases" | "rcases" => {
                let parts = rows.into_iter().map(piece).collect();
                row.push(Node::Delim { open: '{', close: '}', body: self.paired(joined(parts, comma())) });
            }
            "array" => {
                let lists = rows.into_iter().map(|r| vec![list(r)]).collect();
                row.append(&mut joined(lists, comma()));
            }
            "matrix" | "pmatrix" | "bmatrix" | "Bmatrix" | "smallmatrix" | "vmatrix" | "Vmatrix" => {
                let lists = rows.into_iter().map(|r| vec![list(r)]).collect();
                let mut matrix = Row::new();
                call("matrix", vec![list(lists)], &mut matrix);
                if kind.starts_with(['v', 'V']) {
                    call("det", matrix, row);
                } else {
                    row.append(&mut matrix);
                }
            }
            // Alignment only: the lines one after another.
            _ => row.append(&mut joined(rows.into_iter().map(|r| r.concat()).collect(), Node::Space(" ".into()))),
        }
    }

    /// The argument of `\text` or `\operatorname`: words, set upright. In a name `_` and `^`
    /// are scripts on it (`speed_{at}`) and commands are math; in text they are characters.
    fn words(&mut self, text: bool, row: &mut Row) {
        self.eat(&Token::Char('*'));
        let braced = self.eat(&Token::Open);
        let mut word = String::new();
        let mut inner = 0usize;
        fn flush(word: &mut String, row: &mut Row) {
            if !word.is_empty() {
                row.push(Node::Func(std::mem::take(word)));
            }
        }
        if !braced && matches!(self.peek(), Some(Token::Close) | None) {
            return;
        }
        while let Some(token) = self.next() {
            match token {
                Token::Open => inner += 1,
                Token::Close if inner == 0 => break,
                Token::Close => inner -= 1,
                Token::Char('\u{a0}') => word.push(' '),
                Token::Char(mark @ ('_' | '^')) if !text && !word.is_empty() => {
                    flush(&mut word, row);
                    let argument = if matches!(self.peek(), Some(Token::Char(c)) if c.is_alphanumeric()) {
                        // Unbraced, the script is the rest of the name: `speed_at`.
                        let mut run = Row::new();
                        while let Some(Token::Char(c)) = self.peek()
                            && c.is_alphanumeric()
                        {
                            run.push(Node::Char(*c));
                            self.at += 1;
                        }
                        run
                    } else {
                        self.argument()
                    };
                    attach(row, mark == '^', argument);
                }
                Token::Char(c) => word.push(c),
                Token::Command(name) => match name.as_str() {
                    "{" | "}" | "%" | "&" | "#" | "$" | "_" | "^" | "\\" => word.push_str(&name),
                    "backslash" => word.push('\\'),
                    "," | ";" | ":" | "!" | " " | ">" | "quad" | "qquad" => word.push(' '),
                    name if text => word.push_str(names::glyph(name).unwrap_or(name)),
                    _ if self.depth + 1 >= MAX_DEPTH => {}
                    _ => {
                        flush(&mut word, row);
                        self.at -= 1;
                        self.depth += 1;
                        self.atom(row);
                        self.depth -= 1;
                    }
                },
            }
            if !braced {
                break;
            }
        }
        flush(&mut word, row);
    }

    /// The next token, with any arguments it takes, added to `row`.
    fn atom(&mut self, row: &mut Row) {
        match self.next() {
            Some(Token::Char('*')) => row.push(Node::Symbol("cdot".into())),
            Some(Token::Char('~')) => row.push(Node::Symbol("sim".into())),
            // A blank kept for a name that math interrupted: outside words it means nothing.
            Some(Token::Char('\u{a0}')) => {}
            Some(Token::Char(c)) => row.push(Node::Char(c)),
            Some(Token::Command(name)) => self.command(&name, row),
            Some(Token::Open | Token::Close) | None => {}
        }
    }

    fn command(&mut self, name: &str, row: &mut Row) {
        match name {
            name if IGNORED.contains(&name) => {}
            name if DROPPED.contains(&name) => {
                self.argument();
            }
            "textcolor" => {
                self.argument();
                row.append(&mut self.argument());
            }
            name if WRAPPERS.contains(&name) => row.append(&mut self.argument()),
            "frac" | "dfrac" | "tfrac" | "cfrac" => {
                let num = self.argument();
                let den = self.argument();
                row.push(Node::Frac { num, den });
            }
            "binom" | "dbinom" | "tbinom" => {
                let mut body = self.argument();
                body.push(Node::Char(','));
                body.append(&mut self.argument());
                let body = self.paired(body);
                call("nCr", body, row);
            }
            "sqrt" => {
                let index = self.eat(&Token::Char('[')).then(|| {
                    let index = self.nested(Stop::Char(']'));
                    self.eat(&Token::Char(']'));
                    index
                });
                let body = self.argument();
                row.push(Node::Sqrt { index, body });
            }
            "left" => self.left(row),
            // With no `\left` open it is only the size of the bracket after it.
            "right" => row.extend(self.delimiter().filter(|c| *c != '.').map(|c| Node::Char(plain_fence(c)))),
            "lfloor" | "lceil" => {
                let (function, close) = if name == "lfloor" { ("floor", "rfloor") } else { ("ceil", "rceil") };
                let body = self.nested(Stop::Command(close));
                self.eat_command(close);
                call(function, body, row);
            }
            "begin" => self.environment(row),
            "sum" | "prod" | "int" => {
                let kind = match name {
                    "sum" => BigKind::Sum,
                    "prod" => BigKind::Prod,
                    _ => BigKind::Int,
                };
                while self.peek_command().is_some_and(|c| c == "limits" || c == "nolimits") {
                    self.at += 1;
                }
                let (lower, upper) = self.big_limits();
                row.push(Node::BigOp { kind, lower, upper });
            }
            "operatorname" | "mathrm" => self.words(false, row),
            "text" | "textrm" => self.words(true, row),
            name => row.extend(symbol(name)),
        }
    }
}

/// A command that takes no argument, as its node.
fn symbol(name: &str) -> Option<Node> {
    Some(match name {
        // Each kind of horizontal space keeps its width; the engine reads them all as a space.
        "," | ";" | ":" | "!" | " " | "quad" | "qquad" => Node::Space(name.into()),
        ">" | "medspace" => Node::Space(":".into()),
        "thinspace" => Node::Space(",".into()),
        "thickspace" => Node::Space(";".into()),
        "negthinspace" => Node::Space("!".into()),
        "enspace" | "space" => Node::Space(" ".into()),
        "backslash" => Node::Char('\\'),
        "prime" => Node::Char('\''),
        "{" | "lbrace" => Node::Char('{'),
        "}" | "rbrace" => Node::Char('}'),
        "lbrack" => Node::Char('['),
        "rbrack" => Node::Char(']'),
        "|" | "vert" | "lvert" | "rvert" | "Vert" | "lVert" | "rVert" | "mid" => Node::Char('|'),
        "rfloor" | "rceil" => Node::Char(')'),
        "%" | "&" | "#" | "$" | "_" | "^" => Node::Char(name.chars().next()?),
        "lt" => Node::Char('<'),
        "gt" => Node::Char('>'),
        "colon" => Node::Char(':'),
        "le" | "leq" | "leqslant" => Node::Symbol("le".into()),
        "ge" | "geq" | "geqslant" => Node::Symbol("ge".into()),
        "ne" | "neq" => Node::Symbol("ne".into()),
        "ast" | "*" => Node::Symbol("cdot".into()),
        "~" => Node::Symbol("sim".into()),
        "rightarrow" => Node::Symbol("to".into()),
        "dots" | "cdots" => Node::Symbol("ldots".into()),
        "bmod" => Node::Func("mod".into()),
        name if names::is_function(name) => Node::Func(name.to_string()),
        name if names::is_symbol(name) => Node::Symbol(name.to_string()),
        // An unknown command stays visible as its name, upright, rather than losing letters.
        other if other.chars().count() > 1 && other.chars().all(|c| c.is_ascii_alphabetic()) => Node::Func(other.to_string()),
        other => return other.chars().next().map(Node::Char),
    })
}

/// The fence that closes or opens what `c` opens or closes.
fn partner(c: char) -> char {
    match c {
        '(' => ')',
        ')' => '(',
        '[' => ']',
        ']' => '[',
        '{' => '}',
        '}' => '{',
        '<' => '>',
        '>' => '<',
        '⌊' => '⌋',
        '⌈' => '⌉',
        c => c,
    }
}

/// Half a floor or ceiling beside some other fence is drawn round.
fn plain_fence(c: char) -> char {
    match c {
        '⌊' | '⌈' => '(',
        '⌋' | '⌉' => ')',
        c => c,
    }
}

/// `name(body)`.
fn call(name: &str, body: Row, row: &mut Row) {
    row.push(Node::Func(name.into()));
    row.push(Node::Delim { open: '(', close: ')', body });
}

fn joined(rows: Vec<Row>, separator: Node) -> Row {
    let mut out = Row::new();
    for (i, mut row) in rows.into_iter().enumerate() {
        if i > 0 {
            out.push(separator.clone());
        }
        out.append(&mut row);
    }
    out
}

/// One line of a `cases` environment, `value & condition`, as `condition:value`.
fn piece(cells: Vec<Row>) -> Row {
    let blank = |n: &Node| matches!(n, Node::Space(_) | Node::Char(',' | '.' | ';'));
    let filler = |n: &Node, words: &[&str]| matches!(n, Node::Func(w) if words.contains(&w.trim().trim_end_matches('.')));
    let mut cells = cells.into_iter();
    let mut value = cells.next().unwrap_or_default();
    while value.last().is_some_and(blank) {
        value.pop();
    }
    let mut condition: Row = cells.flatten().collect();
    while condition.last().is_some_and(blank) {
        condition.pop();
    }
    while condition.first().is_some_and(|n| blank(n) || filler(n, &["if", "for", "when"])) {
        condition.remove(0);
    }
    if condition.is_empty() || filler(&condition[0], &["otherwise", "else"]) {
        return value;
    }
    condition.push(Node::Char(':'));
    condition.append(&mut value);
    condition
}

/// How many levels of structure `row` holds.
fn height(row: &Row) -> usize {
    row.iter().flat_map(|n| (0..n.slot_count()).filter_map(|i| n.slot(i))).map(|r| 1 + height(r)).max().unwrap_or(0)
}

/// Two scripts side by side, one above and one below, are on the same base: a spliced group
/// (`x^2{_1}`) can bring them together.
fn join_scripts(row: &mut Row) {
    row.dedup_by(|next, kept| match (kept, next) {
        (Node::Script { sup, sub }, Node::Script { sup: up, sub: down })
            if !(sup.is_some() && up.is_some() || sub.is_some() && down.is_some()) =>
        {
            *sup = sup.take().or(up.take());
            *sub = sub.take().or(down.take());
            true
        }
        _ => false,
    });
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
