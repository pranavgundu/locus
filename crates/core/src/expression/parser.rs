use super::CompiledExpression;
use super::{
    Expr, MAX_LIST_ITEMS, MAX_SOURCE_BYTES, MAX_SYNTAX_DEPTH, MAX_TOKENS, Token, TokenKind,
};

fn lex(source: &str) -> Result<Vec<Token>, String> {
    if source.len() > MAX_SOURCE_BYTES {
        return Err("expression is too long".into());
    }
    let b = source.as_bytes();
    let (mut i, mut out) = (0, Vec::new());
    while i < b.len() {
        if b[i].is_ascii_whitespace() {
            i += 1;
            continue;
        }
        let start = i;
        let kind = if b[i].is_ascii_digit()
            || (b[i] == b'.' && b.get(i + 1).is_some_and(u8::is_ascii_digit))
        {
            let mut saw_dot = false;
            if b[i] == b'.' {
                saw_dot = true;
                i += 1;
            }
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
            if !saw_dot && i < b.len() && b[i] == b'.' && b.get(i..i + 3) != Some(b"...") {
                if b.get(i..i + 2) == Some(b"..") && b.get(i + 2).is_some_and(u8::is_ascii_digit) {
                    return Err(format!("invalid number at byte {start}"));
                }
                i += 1;
                while i < b.len() && b[i].is_ascii_digit() {
                    i += 1;
                }
            }
            // A second decimal point followed immediately by digits is one malformed
            // numeric literal (e.g. `2..3`), not implicit multiplication.
            if b.get(i..i + 2).is_some_and(|pair| pair == b"..")
                && b.get(i + 2).is_some_and(u8::is_ascii_digit)
                || b.get(i) == Some(&b'.')
                    && b.get(i..i + 3) != Some(b"...")
                    && b.get(i + 1).is_some_and(u8::is_ascii_digit)
            {
                return Err(format!("invalid number at byte {start}"));
            }
            if i < b.len() && matches!(b[i], b'e' | b'E') {
                let exp = i;
                i += 1;
                if i < b.len() && matches!(b[i], b'+' | b'-') {
                    i += 1;
                }
                let digits = i;
                while i < b.len() && b[i].is_ascii_digit() {
                    i += 1;
                }
                if digits == i {
                    i = exp;
                }
            }
            let n = source[start..i]
                .parse::<f64>()
                .map_err(|_| format!("invalid number at byte {start}"))?;
            if !n.is_finite() {
                return Err("number must be finite".into());
            }
            TokenKind::Number(n)
        } else if b[i].is_ascii_alphabetic() || b[i] == b'_' {
            i += 1;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
            // `50%of10` is "50% of 10": a number may follow `of` directly.
            if matches!(out.last(), Some(Token { kind: TokenKind::Percent, .. }))
                && b.get(start..start + 2).is_some_and(|w| w.eq_ignore_ascii_case(b"of"))
                && b.get(start + 2).is_some_and(u8::is_ascii_digit)
            {
                i = start + 2;
            }
            match &source[start..i] {
                "and" => TokenKind::And,
                "or" => TokenKind::Or,
                "not" => TokenKind::Bang,
                "for" => TokenKind::For,
                "in" => TokenKind::In,
                "with" => TokenKind::With,
                word => TokenKind::Ident(word.to_string()),
            }
        } else {
            if b.get(i..i + 2) == Some(&[0xcf, 0x80]) {
                i += 2;
                TokenKind::Ident("pi".into())
            } else if b.get(i..i + 2) == Some(&[0xc3, 0x97]) {
                i += 2;
                TokenKind::Cross
            } else if b.get(i..i + 2) == Some(&[0xc2, 0xb1]) {
                i += 2;
                TokenKind::PlusMinus
            } else if b.get(i..i + 3) == Some(&[0xe2, 0x88, 0x93]) {
                i += 3;
                TokenKind::MinusPlus
            } else if b.get(i..i + 2) == Some(&[0xc2, 0xb7]) {
                i += 2;
                TokenKind::DotProduct
            } else if b.get(i..i + 3) == Some(&[0xe2, 0x8b, 0x85]) {
                i += 3;
                TokenKind::DotProduct
            } else {
                if b.get(i..i + 3) == Some(b"...") {
                    i += 3;
                    out.push(Token {
                        kind: TokenKind::Ellipsis,
                        pos: start,
                    });
                    if out.len() > MAX_TOKENS {
                        return Err("expression has too many tokens".into());
                    }
                    continue;
                }
                let two = b.get(i..i + 2);
                let pair = match two {
                    Some(b"==") => Some(TokenKind::EqEq),
                    Some(b"!=") => Some(TokenKind::Ne),
                    Some(b"<=") => Some(TokenKind::Le),
                    Some(b">=") => Some(TokenKind::Ge),
                    Some(b"&&") => Some(TokenKind::And),
                    Some(b"||") => Some(TokenKind::Or),
                    _ => None,
                };
                if let Some(k) = pair {
                    i += 2;
                    k
                } else {
                    i += 1;
                    match b[start] {
                        b'+' => TokenKind::Plus,
                        b'-' => TokenKind::Minus,
                        b'*' => TokenKind::Star,
                        b'/' => TokenKind::Slash,
                        b'%' => TokenKind::Percent,
                        b'^' => TokenKind::Caret,
                        b'!' => TokenKind::Bang,
                        b'=' => TokenKind::Eq,
                        b'<' => TokenKind::Lt,
                        b'>' => TokenKind::Gt,
                        b'(' => TokenKind::LParen,
                        b')' => TokenKind::RParen,
                        b'[' => TokenKind::LBracket,
                        b']' => TokenKind::RBracket,
                        b'{' => TokenKind::LBrace,
                        b'}' => TokenKind::RBrace,
                        b',' => TokenKind::Comma,
                        b':' => TokenKind::Colon,
                        b';' => TokenKind::Semicolon,
                        b'.' => TokenKind::Dot,
                        _ => {
                            let found = source[start..].chars().next().unwrap_or('?');
                            return Err(format!(
                                "unexpected character '{found}' at byte {start}"
                            ));
                        }
                    }
                }
            }
        };
        out.push(Token { kind, pos: start });
        if out.len() > MAX_TOKENS {
            return Err("expression has too many tokens".into());
        }
    }
    out.push(Token {
        kind: TokenKind::Eof,
        pos: source.len(),
    });
    Ok(out)
}

struct Parser {
    ts: Vec<Token>,
    i: usize,
    operators: usize,
    /// The height of the tallest subtree `expr` has returned since its caller reset it.
    height: usize,
    /// How many `±` and `∓` have been expanded; each copies its operand.
    signs: usize,
}
impl Parser {
    fn peek(&self) -> &TokenKind {
        &self.ts[self.i].kind
    }
    fn take(&mut self) -> TokenKind {
        let k = self.ts[self.i].kind.clone();
        if !matches!(k, TokenKind::Eof) {
            self.i += 1;
        }
        k
    }
    fn eat(&mut self, k: &TokenKind) -> bool {
        if self.peek() == k {
            self.take();
            true
        } else {
            false
        }
    }
    fn expected(&self, what: &str) -> String {
        format!("expected {what} at byte {}", self.ts[self.i].pos)
    }
    fn parse(mut self) -> Result<Expr, String> {
        let e = self.expr(0, 0)?;
        if !matches!(self.peek(), TokenKind::Eof) {
            return Err(self.expected("end of expression"));
        }
        Ok(e)
    }
    fn expr(&mut self, min: u8, depth: usize) -> Result<Expr, String> {
        if depth > MAX_SYNTAX_DEPTH {
            return Err("expression nesting is too deep".into());
        }
        let outer = std::mem::take(&mut self.height);
        let t = self.take();
        // Parentheses around one expression add no node to the tree.
        let mut grouped = false;
        let mut lhs = match t {
            TokenKind::Number(n) => Expr::Num(n),
            TokenKind::Ident(s) if s == "true" => Expr::Bool(true),
            TokenKind::Ident(s) if s == "false" => Expr::Bool(false),
            // π and τ are never functions, so `π(3-√5)` is a product, as in Desmos.
            TokenKind::Ident(s)
                if matches!(self.peek(), TokenKind::LParen) && !matches!(s.as_str(), "pi" | "tau") =>
            {
                self.take();
                let args = self.args(TokenKind::RParen, depth + 1)?;
                // Two-argument arctan is the angle of the point (x, y), first argument y, as in Desmos.
                let s = if args.len() == 2 && matches!(s.as_str(), "arctan" | "atan") {
                    "atan2".into()
                } else {
                    s
                };
                Expr::Call(s, args)
            }
            TokenKind::Ident(s) => Expr::Var(s),
            TokenKind::Plus | TokenKind::Minus | TokenKind::Bang => {
                Expr::Unary(t, Box::new(self.expr(6, depth + 1)?))
            }
            // `±x` is the list [x, -x] and `∓x` is [-x, x].
            TokenKind::PlusMinus | TokenKind::MinusPlus => {
                let before = self.signs;
                let x = self.expr(6, depth + 1)?;
                self.count_sign(before)?;
                plus_minus(&t, None, x)
            }
            TokenKind::LParen => {
                let x = self.expr(0, depth + 1)?;
                if self.eat(&TokenKind::Comma) {
                    let y = self.expr(0, depth + 1)?;
                    if self.eat(&TokenKind::Comma) {
                        let z = self.expr(0, depth + 1)?;
                        if !self.eat(&TokenKind::RParen) {
                            return Err(self.expected("')'"));
                        }
                        Expr::Call("point3".into(), vec![x, y, z])
                    } else {
                        if !self.eat(&TokenKind::RParen) {
                            return Err(self.expected("')'"));
                        }
                        Expr::Point(Box::new(x), Box::new(y))
                    }
                } else if !self.eat(&TokenKind::RParen) {
                    return Err(self.expected("')'"));
                } else {
                    grouped = true;
                    x
                }
            }
            // `<a,b>` is the vector from the origin to (a,b). A value cannot start with `<`, so this
            // never competes with comparison. Components bind tighter than comparison so `>` closes.
            TokenKind::Lt => {
                let mut components = vec![self.expr(4, depth + 1)?];
                while self.eat(&TokenKind::Comma) {
                    components.push(self.expr(4, depth + 1)?);
                }
                if !self.eat(&TokenKind::Gt) {
                    return Err(self.expected("'>'"));
                }
                let zero = || Box::new(Expr::Num(0.0));
                match <[Expr; 2]>::try_from(components) {
                    Ok([x, y]) => Expr::Call(
                        "vector".into(),
                        vec![
                            Expr::Point(zero(), zero()),
                            Expr::Point(Box::new(x), Box::new(y)),
                        ],
                    ),
                    Err(components) if components.len() == 3 => Expr::Call(
                        "vector".into(),
                        vec![
                            Expr::Call("point3".into(), vec![Expr::Num(0.0); 3]),
                            Expr::Call("point3".into(), components),
                        ],
                    ),
                    Err(_) => return Err("a vector <a,b> needs two or three components".into()),
                }
            }
            TokenKind::LBracket => self.list_or_comprehension(depth + 1)?,
            TokenKind::LBrace => self.piece(depth + 1)?,
            _ => {
                return Err(format!(
                    "expected a value at byte {}",
                    self.ts[self.i.saturating_sub(1)].pos
                ));
            }
        };
        // A left-associative chain (`1+1+1+…`) nests one level per operator in the
        // tree, so it counts toward the depth limit like explicit nesting.
        let mut chain = 0usize;
        // The limit above restarts inside parentheses, so the height of the tree itself is bounded too:
        // everything that walks it recurses once per level.
        let mut height = std::mem::take(&mut self.height) + usize::from(!grouped);
        loop {
            // Every pass after the first put one node above what was on the left.
            if chain > 0 {
                height = height.max(std::mem::take(&mut self.height)) + 1;
            }
            if height > MAX_SYNTAX_DEPTH + 2 {
                return Err("expression nesting is too deep".into());
            }
            if depth + chain > MAX_SYNTAX_DEPTH {
                return Err("expression nesting is too deep".into());
            }
            chain += 1;
            if matches!(self.peek(), TokenKind::For) {
                if min > 0 {
                    break;
                }
                self.bump_operator()?;
                self.take();
                let bindings = self.for_bindings(depth + 1)?;
                if matches!(self.peek(), TokenKind::Semicolon) {
                    // `f(r,c) for r=R; c=C` builds a matrix, as in Desmos: one row per `r`, one column per
                    // `c`.
                    let mut groups = vec![bindings];
                    while self.eat(&TokenKind::Semicolon) {
                        groups.push(self.for_bindings(depth + 1)?);
                    }
                    if groups.len() != 2 {
                        return Err("a matrix comprehension takes a row variable and a column variable: f(r,c) for r=[…]; c=[…]".into());
                    }
                    let table = groups.into_iter().rev().fold(lhs, |body, bindings| {
                        Expr::Comprehension(bindings, Box::new(body))
                    });
                    lhs = Expr::Call("matrix".into(), vec![table]);
                } else {
                    lhs = Expr::Comprehension(bindings, Box::new(lhs));
                }
                continue;
            }
            if matches!(self.peek(), TokenKind::With) {
                if min > 0 {
                    break;
                }
                self.bump_operator()?;
                self.take();
                let bindings = self.with_bindings(depth + 1)?;
                lhs = Expr::With(Box::new(lhs), bindings);
                continue;
            }
            if matches!(self.peek(), TokenKind::Bang) {
                if 8 < min {
                    break;
                }
                self.bump_operator()?;
                self.take();
                lhs = Expr::Factorial(Box::new(lhs));
                continue;
            }
            if matches!(self.peek(), TokenKind::LBracket) {
                if 8 < min {
                    break;
                }
                self.bump_operator()?;
                self.take();
                let first = if matches!(self.peek(), TokenKind::Semicolon | TokenKind::RBracket) {
                    None
                } else {
                    Some(self.index_selector(depth + 1)?)
                };
                if self.eat(&TokenKind::Semicolon) {
                    let second = if matches!(self.peek(), TokenKind::RBracket) {
                        None
                    } else {
                        Some(self.index_selector(depth + 1)?)
                    };
                    if !self.eat(&TokenKind::RBracket) {
                        return Err(self.expected("']'"));
                    }
                    lhs =
                        Expr::MatrixIndex(Box::new(lhs), first.map(Box::new), second.map(Box::new));
                } else {
                    let selector = first.ok_or_else(|| self.expected("list index"))?;
                    if !self.eat(&TokenKind::RBracket) {
                        return Err(self.expected("']'"));
                    }
                    lhs = Expr::Index(Box::new(lhs), Box::new(selector));
                }
                continue;
            }
            if self.eat(&TokenKind::Dot) {
                self.bump_operator()?;
                let projection = match self.take() {
                    TokenKind::Ident(s) => s,
                    _ => return Err(self.expected("property name after '.'")),
                };
                if self.eat(&TokenKind::LParen) {
                    let args = self.args(TokenKind::RParen, depth + 1)?;
                    lhs = Expr::MethodCall(Box::new(lhs), projection, args);
                } else {
                    lhs = Expr::Projection(Box::new(lhs), projection);
                }
                continue;
            }
            let (op, prec, right) = match self.peek() {
                TokenKind::Or => (TokenKind::Or, 1, false),
                TokenKind::And => (TokenKind::And, 2, false),
                TokenKind::Eq
                | TokenKind::EqEq
                | TokenKind::Ne
                | TokenKind::Lt
                | TokenKind::Le
                | TokenKind::Gt
                | TokenKind::Ge => (self.peek().clone(), 3, false),
                TokenKind::Plus | TokenKind::Minus | TokenKind::PlusMinus | TokenKind::MinusPlus => {
                    (self.peek().clone(), 4, false)
                }
                TokenKind::Star
                | TokenKind::Slash
                | TokenKind::Percent
                | TokenKind::DotProduct
                | TokenKind::Cross => (self.peek().clone(), 5, false),
                TokenKind::Caret => (TokenKind::Caret, 7, true),

                // `2{x>0}` multiplies by a restriction, which is 1 or undefined, as in Desmos.
                TokenKind::Number(_)
                | TokenKind::Ident(_)
                | TokenKind::LParen
                | TokenKind::LBracket
                | TokenKind::LBrace
                    if 5 >= min =>
                {
                    (TokenKind::Star, 5, false)
                }
                _ => break,
            };
            if prec < min {
                break;
            }
            let percent_of = matches!(op, TokenKind::Percent)
                && matches!(
                    self.ts.get(self.i + 1).map(|token| &token.kind),
                    Some(TokenKind::Ident(word)) if word.eq_ignore_ascii_case("of")
                );
            self.bump_operator()?;
            if percent_of {
                self.take();
                self.take();
            } else if self.peek() == &op {
                self.take();
            }
            let before = self.signs;
            let rhs = self.expr(prec + if right { 0 } else { 1 }, depth + 1)?;
            if matches!(op, TokenKind::PlusMinus | TokenKind::MinusPlus) {
                self.count_sign(before)?;
            }
            if prec == 3 {
                // This loop consumes the entire chain. A chain already on the
                // left came from a grouped expression and is a single operand.
                let mut operands = vec![lhs, rhs];
                let mut operators = vec![op];
                while is_comparison(self.peek()) {
                    let next = self.take();
                    operators.push(next);
                    operands.push(self.expr(4, depth + 1)?);
                }
                lhs = Expr::CompareChain(operands, operators);
            } else {
                lhs = if percent_of {
                    Expr::Binary(
                        TokenKind::Star,
                        Box::new(Expr::Binary(
                            TokenKind::Slash,
                            Box::new(lhs),
                            Box::new(Expr::Num(100.0)),
                        )),
                        Box::new(rhs),
                    )
                } else if matches!(op, TokenKind::PlusMinus | TokenKind::MinusPlus) {
                    plus_minus(&op, Some(lhs), rhs)
                } else {
                    Expr::Binary(op, Box::new(lhs), Box::new(rhs))
                };
            }
        }
        self.height = outer.max(height);
        Ok(lhs)
    }
    /// `before` is the count when the operand of a `±` began: nested ones double each other.
    fn count_sign(&mut self, before: usize) -> Result<(), String> {
        if self.signs - before >= 10 {
            return Err("too many nested ± signs".into());
        }
        self.signs += 1;
        Ok(())
    }
    fn args(&mut self, end: TokenKind, depth: usize) -> Result<Vec<Expr>, String> {
        let mut a = Vec::new();
        if self.eat(&end) {
            return Ok(a);
        }
        loop {
            a.push(self.expr(0, depth + 1)?);
            if self.eat(&end) {
                break;
            }
            if !self.eat(&TokenKind::Comma) {
                return Err(self.expected("',' or closing delimiter"));
            }
        }
        Ok(a)
    }

    fn index_selector(&mut self, depth: usize) -> Result<Expr, String> {
        // `L[...4]` is the first four items, as in Desmos.
        if self.eat(&TokenKind::Ellipsis) {
            let end = self.expr(0, depth + 1)?;
            return Ok(Expr::Sequence(
                Box::new(Expr::Num(1.0)),
                None,
                Box::new(end),
            ));
        }
        let first = self.expr(0, depth + 1)?;
        if self.eat(&TokenKind::Ellipsis) {
            if matches!(self.peek(), TokenKind::RBracket | TokenKind::Semicolon) {
                return Ok(Expr::Slice(Some(Box::new(first)), None));
            }
            let end = self.expr(0, depth + 1)?;
            return Ok(Expr::Sequence(Box::new(first), None, Box::new(end)));
        }
        if !self.eat(&TokenKind::Comma) {
            return Ok(first);
        }
        let mut items = vec![first];
        loop {
            let item = self.expr(0, depth + 1)?;
            if self.eat(&TokenKind::Ellipsis) {
                let end = self.expr(0, depth + 1)?;
                return Ok(Expr::Sequence(
                    Box::new(items[0].clone()),
                    Some(Box::new(item)),
                    Box::new(end),
                ));
            }
            items.push(item);
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        Ok(Expr::List(items))
    }
    /// Operators are bounded by MAX_TOKENS and nesting by MAX_SYNTAX_DEPTH; counting
    /// them separately would only reject long but shallow expressions.
    fn bump_operator(&mut self) -> Result<(), String> {
        self.operators += 1;
        Ok(())
    }
    fn for_bindings(&mut self, depth: usize) -> Result<Vec<(String, Expr)>, String> {
        let mut bindings = Vec::new();
        loop {
            let variable = match self.take() {
                TokenKind::Ident(s) => s,
                _ => return Err(self.expected("comprehension variable")),
            };
            if !self.eat(&TokenKind::In) && !self.eat(&TokenKind::Eq) {
                return Err(self.expected("'in' or '='"));
            }
            let source = self.expr(0, depth + 1)?;
            bindings.push((variable, source));
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        Ok(bindings)
    }
    fn with_bindings(&mut self, depth: usize) -> Result<Vec<(String, Expr)>, String> {
        let mut bindings = Vec::new();
        loop {
            let variable = match self.take() {
                TokenKind::Ident(s) => s,
                _ => return Err(self.expected("substitution variable")),
            };
            if !self.eat(&TokenKind::Eq) {
                return Err(self.expected("'='"));
            }
            // A value ends before `for`: in `p with p=L[k] for k=[1...3]` the
            // `for` ranges over the whole substitution, not over `L[k]` alone.
            let value = self.expr(1, depth + 1)?;
            bindings.push((variable, value));
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        Ok(bindings)
    }
    fn list_or_comprehension(&mut self, depth: usize) -> Result<Expr, String> {
        if self.eat(&TokenKind::RBracket) {
            return Ok(Expr::List(Vec::new()));
        }

        let mut first = self.expr(1, depth + 1)?;
        if self.eat(&TokenKind::With) {
            first = Expr::With(Box::new(first), self.with_bindings(depth + 1)?);
        }
        if self.eat(&TokenKind::For) {
            // `[f(a,b) for a=A; b=B]` is a table: one row per `a`, one column per
            // `b`. Commas within a group still take every combination as one list.
            let mut groups = vec![self.for_bindings(depth + 1)?];
            while self.eat(&TokenKind::Semicolon) {
                groups.push(self.for_bindings(depth + 1)?);
            }
            if !self.eat(&TokenKind::RBracket) {
                return Err(self.expected("']'"));
            }
            return Ok(groups
                .into_iter()
                .rev()
                .fold(first, |body, bindings| {
                    Expr::Comprehension(bindings, Box::new(body))
                }));
        }
        let mut items = vec![first];
        loop {
            // Ranges: `[1...10]`, `[1,...,10]`, `[1,3...11]` and `[1,3,...,11]`. The comma
            // before and after `...` is optional, as in Desmos.
            if matches!(self.peek(), TokenKind::Comma)
                && matches!(
                    self.ts.get(self.i + 1).map(|t| &t.kind),
                    Some(TokenKind::Ellipsis)
                )
            {
                self.take();
            }
            if self.eat(&TokenKind::Ellipsis) {
                self.eat(&TokenKind::Comma);
                let end = self.expr(0, depth + 1)?;
                if !self.eat(&TokenKind::RBracket) {
                    return Err(self.expected("']'"));
                }
                if items.len() > 2 && !arithmetic(&items) {
                    return Err("Ranges must be arithmetic sequences.".into());
                }
                let mut items = items.into_iter();
                let start = items.next().expect("a list has a first item");
                let second = items.next();
                return Ok(Expr::Sequence(
                    Box::new(start),
                    second.map(Box::new),
                    Box::new(end),
                ));
            }
            if !self.eat(&TokenKind::Comma) {
                break;
            }
            items.push(self.expr(1, depth + 1)?);
            if items.len() > MAX_LIST_ITEMS {
                return Err("list is too large".into());
            }
        }
        if !self.eat(&TokenKind::RBracket) {
            return Err(self.expected("',' or ']'"));
        }
        Ok(Expr::List(items))
    }
    fn piece(&mut self, depth: usize) -> Result<Expr, String> {
        let mut branches = Vec::new();
        // An empty piecewise has no failing condition, so it is 1, as in Desmos.
        if self.eat(&TokenKind::RBrace) {
            return Ok(Expr::Num(1.0));
        }
        loop {
            let first = self.expr(0, depth + 1)?;
            if self.eat(&TokenKind::Colon) {
                let val = self.expr(0, depth + 1)?;
                branches.push((Some(first), val));
            } else if is_condition(&first) {
                // A branch that is only a condition is 1 where it holds: `{0.9<x<1, 0}` is 1 between 0.9 and
                // 1 and 0 elsewhere, and a lone `{x>0}` is 1 where x>0 and undefined elsewhere.
                branches.push((Some(first), Expr::Num(1.0)));
            } else {
                branches.push((None, first));
            }
            if self.eat(&TokenKind::RBrace) {
                break;
            }
            if !self.eat(&TokenKind::Comma) {
                return Err(self.expected("',' or '}'"));
            }
        }
        Ok(Expr::Piece(branches))
    }
}

/// A comparison, or comparisons joined by `and`/`or`.
fn is_condition(e: &Expr) -> bool {
    match e {
        Expr::CompareChain(..) => true,
        Expr::Binary(TokenKind::And | TokenKind::Or, a, b) => is_condition(a) && is_condition(b),
        Expr::Binary(op, ..) => is_comparison(op),
        _ => false,
    }
}

/// `[1,2,3,...,10]` may list more than two values before `...` when they are evenly spaced.
fn arithmetic(items: &[Expr]) -> bool {
    fn literal(e: &Expr) -> Option<f64> {
        match e {
            Expr::Num(n) => Some(*n),
            Expr::Unary(TokenKind::Minus, inner) => literal(inner).map(|n| -n),
            Expr::Unary(TokenKind::Plus, inner) => literal(inner),
            _ => None,
        }
    }
    let Some(values) = items.iter().map(literal).collect::<Option<Vec<f64>>>() else {
        return true;
    };
    let step = values[1] - values[0];
    values.windows(2).all(|w| {
        let tolerance = 1e-9 * step.abs().max(w[0].abs()).max(w[1].abs()).max(1.0);
        ((w[1] - w[0]) - step).abs() <= tolerance
    })
}

fn is_comparison(token: &TokenKind) -> bool {
    matches!(
        token,
        TokenKind::Eq
            | TokenKind::EqEq
            | TokenKind::Ne
            | TokenKind::Lt
            | TokenKind::Le
            | TokenKind::Gt
            | TokenKind::Ge
    )
}

pub(super) fn parse(source: &str) -> Result<CompiledExpression, String> {
    let ast = Parser {
        ts: lex(source)?,
        i: 0,
        operators: 0,
        height: 0,
        signs: 0,
    }
    .parse()?;
    Ok(CompiledExpression { ast })
}

/// Rewrites `name(…)` as `name*(…)` wherever `name` is not something that can be called.
pub fn implicit_products(source: &str, callable: &dyn Fn(&str) -> bool) -> String {
    let bytes = source.as_bytes();
    let mut inserts = Vec::new();
    let mut previous = None::<u8>;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_digit() || (b == b'.' && bytes.get(i + 1).is_some_and(u8::is_ascii_digit)) {
            // Numbers, including exponents, so `2e5` is not the name `e5`.
            i += 1;
            while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                if bytes.get(i..i + 3) == Some(b"...") {
                    break;
                }
                i += 1;
            }
            if i < bytes.len()
                && matches!(bytes[i], b'e' | b'E')
                && bytes
                    .get(i + 1)
                    .is_some_and(|c| c.is_ascii_digit() || matches!(c, b'+' | b'-'))
            {
                i += 2;
                while i < bytes.len() && bytes[i].is_ascii_digit() {
                    i += 1;
                }
            }
            previous = Some(b'0');
            continue;
        }
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let name = &source[start..i];
            let mut k = i;
            while k < bytes.len() && bytes[k].is_ascii_whitespace() {
                k += 1;
            }
            // `\left(` and other LaTeX commands are markup, never products.
            if bytes.get(k) == Some(&b'(')
                && previous != Some(b'.')
                && previous != Some(b'\\')
                && !matches!(name, "and" | "or" | "not" | "for" | "in" | "with" | "true" | "false")
                && !super::is_reserved_call(name)
                && !callable(name)
            {
                inserts.push(k);
            }
            previous = Some(b'a');
            continue;
        }
        if !b.is_ascii_whitespace() {
            previous = Some(b);
        }
        i += 1;
    }
    if inserts.is_empty() {
        return source.to_string();
    }
    let mut out = String::with_capacity(source.len() + inserts.len());
    let mut last = 0;
    for at in inserts {
        out.push_str(&source[last..at]);
        out.push('*');
        last = at;
    }
    out.push_str(&source[last..]);
    out
}

/// `a ± b` is `a + [b, -b]` and `a ∓ b` is `a + [-b, b]`; with no `a`, just the list.
fn plus_minus(op: &TokenKind, lhs: Option<Expr>, rhs: Expr) -> Expr {
    let negated = Expr::Unary(TokenKind::Minus, Box::new(rhs.clone()));
    let items = if matches!(op, TokenKind::PlusMinus) { vec![rhs, negated] } else { vec![negated, rhs] };
    let list = Expr::List(items);
    match lhs {
        Some(lhs) => Expr::Binary(TokenKind::Plus, Box::new(lhs), Box::new(list)),
        None => list,
    }
}
