//! The document and the caret's place in words, for screen readers.
use crate::editor::Editor;
use crate::model::{BigKind, Node, Row, row_at};

/// Add `w` as a word of its own.
fn word(out: &mut String, w: &str) {
    if !out.is_empty() && !out.ends_with(' ') {
        out.push(' ');
    }
    out.push_str(w);
    out.push(' ');
}

/// The word for a character a screen reader would skip or run into its neighbours; None for
/// digits and letters, which are read as themselves.
fn char_word(c: char) -> Option<&'static str> {
    Some(match c {
        '+' => "plus",
        '-' => "minus",
        '=' => "equals",
        '<' => "less than",
        '>' => "greater than",
        ',' => "comma",
        '.' => "point",
        '\'' => "prime",
        '!' => "factorial",
        '%' => "percent",
        ':' => "colon",
        ';' => "semicolon",
        '~' => "tilde",
        '|' => "bar",
        '(' => "left parenthesis",
        ')' => "right parenthesis",
        '[' => "left bracket",
        ']' => "right bracket",
        '{' => "left brace",
        '}' => "right brace",
        '\\' => "backslash",
        '&' => "ampersand",
        '#' => "number sign",
        '$' => "dollar",
        '_' => "underscore",
        '?' => "question mark",
        '"' => "quote",
        _ => return None,
    })
}

fn symbol_word(name: &str) -> &str {
    match name {
        "cdot" | "times" => "times",
        "div" => "divided by",
        "pm" => "plus or minus",
        "mp" => "minus or plus",
        "le" => "less than or equal to",
        "ge" => "greater than or equal to",
        "ne" => "not equal to",
        "approx" => "approximately equal to",
        "sim" => "tilde",
        "infty" => "infinity",
        "ldots" => "dot dot dot",
        "in" => "in",
        "notin" => "not in",
        "subset" => "subset of",
        "supset" => "superset of",
        "subseteq" => "subset of or equal to",
        "supseteq" => "superset of or equal to",
        "cup" => "union",
        "cap" => "intersection",
        "emptyset" => "empty set",
        "equiv" => "equivalent to",
        "cong" => "congruent to",
        "propto" => "proportional to",
        "perp" => "perpendicular to",
        "parallel" => "parallel to",
        "forall" => "for all",
        "exists" => "there exists",
        "circ" => "ring",
        "degree" => "degrees",
        "hbar" => "h bar",
        "ell" => "script l",
        "varepsilon" => "epsilon",
        "vartheta" => "theta",
        "varpi" => "pi",
        "varrho" => "rho",
        "varsigma" => "final sigma",
        "varphi" => "phi",
        "Gamma" => "capital gamma",
        "Delta" => "capital delta",
        "Theta" => "capital theta",
        "Lambda" => "capital lambda",
        "Xi" => "capital xi",
        "Pi" => "capital pi",
        "Sigma" => "capital sigma",
        "Upsilon" => "capital upsilon",
        "Phi" => "capital phi",
        "Psi" => "capital psi",
        "Omega" => "capital omega",
        other => other,
    }
}

/// A slot's contents, or that it is empty.
fn slot(r: &Row, out: &mut String) {
    if r.is_empty() {
        word(out, "empty");
    } else {
        nodes(r, out);
    }
}

fn nodes(r: &[Node], out: &mut String) {
    let mut i = 0;
    while i < r.len() {
        // A range's dots are one mark, not three decimal points.
        let dots = r[i..].iter().take_while(|n| **n == Node::Char('.')).count();
        if dots > 1 {
            word(out, &vec!["dot"; dots].join(" "));
            i += dots;
            continue;
        }
        node(&r[i], out);
        // Without this the upper limit runs into what is summed (`to 5n`).
        if let Node::BigOp { lower, upper, .. } = &r[i]
            && !(lower.is_empty() && upper.is_empty())
            && i + 1 < r.len()
        {
            word(out, "of");
        }
        i += 1;
    }
}

fn node(node: &Node, out: &mut String) {
    match node {
        Node::Char(c) => match char_word(*c) {
            Some(w) => word(out, w),
            // Digits run together as a number; letters are separate variables.
            None if c.is_numeric() => out.push(*c),
            None => word(out, c.encode_utf8(&mut [0; 4])),
        },
        Node::Symbol(name) => word(out, symbol_word(name)),
        Node::Func(name) => word(out, name),
        // A space parts two numbers or words (`1 000` is not a thousand).
        Node::Space(_) => {
            if !out.ends_with(' ') {
                out.push(' ');
            }
        }
        Node::Frac { num, den } => {
            word(out, "start fraction");
            slot(num, out);
            word(out, "over");
            slot(den, out);
            word(out, "end fraction");
        }
        Node::Sqrt { index, body } => {
            word(out, "start root");
            if let Some(index) = index {
                word(out, "with index");
                slot(index, out);
                word(out, "of");
            }
            slot(body, out);
            word(out, "end root");
        }
        Node::Script { sup, sub } => {
            if let Some(sub) = sub {
                word(out, "sub");
                slot(sub, out);
                word(out, "end sub");
            }
            if let Some(sup) = sup {
                word(out, "to the power");
                slot(sup, out);
                word(out, "end power");
            }
        }
        Node::Delim { open, close, body } => {
            let name = |c: char, left: bool| match char_word(c) {
                Some(w) if c != '|' => w,
                _ => if left { "start absolute value" } else { "end absolute value" },
            };
            word(out, name(*open, true));
            slot(body, out);
            word(out, name(*close, false));
        }
        Node::BigOp { kind, lower, upper } => {
            word(out, big_word(*kind));
            if !lower.is_empty() {
                word(out, "from");
                nodes(lower, out);
            }
            if !upper.is_empty() {
                word(out, "to");
                nodes(upper, out);
            }
        }
    }
}

fn big_word(kind: BigKind) -> &'static str {
    match kind {
        BigKind::Sum => "sum",
        BigKind::Prod => "product",
        BigKind::Int => "integral",
    }
}

fn spoken(r: &[Node]) -> String {
    let mut out = String::new();
    nodes(r, &mut out);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl Editor {
    /// The document read aloud, for screen readers.
    pub fn speech(&self) -> String {
        spoken(&self.root)
    }

    /// Where the caret is, for a screen reader to say when it moves: the slot it is in and
    /// whether that is the start or end of the structure (`in numerator, start of fraction`),
    /// or else what it stands after. With a selection, what is selected.
    pub fn caret_speech(&self) -> String {
        if let Some(selection) = self.selection()
            && let Some(row) = row_at(&self.root, &selection.path)
        {
            let text = spoken(&row[selection.start..selection.end]);
            return format!("selected {}", if text.is_empty() { "space" } else { &text });
        }
        let row = self.row();
        let Some(step) = self.cursor.path.last().copied() else {
            return if row.is_empty() {
                "empty expression".into()
            } else if self.cursor.offset == 0 {
                "start of expression".into()
            } else if self.cursor.offset == row.len() {
                "end of expression".into()
            } else {
                self.passed().unwrap_or_default()
            };
        };
        let owner = self.owner_at(self.cursor.path.len() - 1);
        let (structure, slot) = match owner {
            Node::Frac { .. } => ("fraction", ["numerator", "denominator"][step.slot]),
            Node::Sqrt { index, .. } => ("root", if index.is_some() && step.slot == 0 { "root index" } else { "radicand" }),
            Node::Script { sup, sub } => (
                "script",
                if sup.is_some() && (sub.is_none() || step.slot == 0) { "exponent" } else { "subscript" },
            ),
            Node::Delim { open, .. } => match open {
                '(' => ("parentheses", "parentheses"),
                '[' => ("brackets", "brackets"),
                '{' => ("braces", "braces"),
                _ => ("absolute value", "absolute value"),
            },
            Node::BigOp { kind, .. } => (big_word(*kind), ["lower limit", "upper limit"][step.slot]),
            _ => ("", ""),
        };
        let mut parts = vec![if row.is_empty() { format!("empty {slot}") } else { format!("in {slot}") }];
        let last = owner.slot_count() - 1;
        if row.is_empty() || structure == slot || matches!(owner, Node::Script { .. }) {
            // An empty slot says so already; a script or a bracket pair is its own slot.
        } else if self.cursor.offset == 0 && step.slot == 0 {
            parts.push(format!("start of {structure}"));
        } else if self.cursor.offset == row.len() && step.slot == last {
            parts.push(format!("end of {structure}"));
        }
        // Said last, so that each step within a slot reads differently from the one before.
        parts.extend(self.passed());
        parts.join(", ")
    }

    /// What the caret stands after in its row: `after b`. In a run of the same thing, which
    /// one, or stepping through it would say nothing new.
    fn passed(&self) -> Option<String> {
        let before = &self.row()[..self.cursor.offset];
        let node = before.last()?;
        let text = spoken(std::slice::from_ref(node));
        let text = if text.is_empty() { "space" } else { &text };
        let run = before.iter().rev().take_while(|n| *n == node).count();
        Some(if run > 1 { format!("after {text}, number {run}") } else { format!("after {text}") })
    }
}
