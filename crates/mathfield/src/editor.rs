//! The editing state — a document, a caret and an optional selection — and the
//! commands that change it.
use crate::latex;
use crate::model::{BigKind, Cursor, Node, Row, Step, row_at, row_at_mut};
use crate::names;
use crate::options::Options;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Editor {
    pub root: Row,
    pub cursor: Cursor,
    /// The fixed end of a selection; the caret is the moving end.
    pub anchor: Option<Cursor>,
    pub options: Options,
    /// The caret is at the end of a subscript made by typing digits after a letter, which
    /// the next non-digit leaves.
    auto_subscript: bool,
    /// A structure word that fired inside a longer word (`point`, `integral`): the document
    /// as it was a moment before, so Backspace can take the conversion back.
    converted: Option<Converted>,
}

/// The state either side of a structure word firing mid-word.
#[derive(Clone, Debug, PartialEq)]
struct Converted {
    before: Row,
    before_cursor: Cursor,
    after: Row,
    after_cursor: Cursor,
    /// Where the new structure sits: the row holding it and its index.
    path: Vec<Step>,
    node: usize,
}

/// A selected run of nodes: the row holding them and the half-open range.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    pub path: Vec<Step>,
    pub start: usize,
    pub end: usize,
}

enum Typed {
    Node(Node),
    /// A structure and the slot the caret enters.
    Structure(Node, usize),
}

impl Editor {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_options(options: Options) -> Self {
        Self { options, ..Self::default() }
    }

    pub fn from_latex(source: &str) -> Self {
        let mut editor = Self::default();
        editor.set_latex(source);
        editor
    }

    /// Replace the document, leaving the caret at its end.
    pub fn set_latex(&mut self, source: &str) {
        self.root = latex::read(source);
        self.cursor = Cursor { path: Vec::new(), offset: self.root.len() };
        self.anchor = None;
        self.auto_subscript = false;
    }

    pub fn latex(&self) -> String {
        latex::write(&self.root)
    }

    pub fn is_empty(&self) -> bool {
        self.root.is_empty()
    }

    pub fn clear(&mut self) {
        self.set_latex("");
    }

    fn row(&self) -> &Row {
        row_at(&self.root, &self.cursor.path).expect("cursor path is valid")
    }

    fn row_mut(&mut self) -> &mut Row {
        row_at_mut(&mut self.root, &self.cursor.path).expect("cursor path is valid")
    }

    fn owner_at(&self, depth: usize) -> &Node {
        let step = self.cursor.path[depth];
        &row_at(&self.root, &self.cursor.path[..depth]).expect("valid path")[step.node]
    }

    // ---- selection ----

    /// The selected nodes, if any. Both ends are lifted to the innermost row that holds
    /// them, widening to a whole structure when the ends lie in different slots of it.
    pub fn selection(&self) -> Option<Selection> {
        let anchor = self.anchor.as_ref()?;
        let cursor = &self.cursor;
        let common = anchor
            .path
            .iter()
            .zip(&cursor.path)
            .take_while(|(a, b)| a.node == b.node && a.slot == b.slot)
            .count();
        // Where each end sits at the common level: an offset, or the structure that holds it.
        let (start, end) = match (anchor.path.get(common), cursor.path.get(common)) {
            (None, None) => (anchor.offset, cursor.offset),
            // The anchor is at the common level and the cursor inside a structure of it.
            (None, Some(s)) => {
                if anchor.offset <= s.node { (anchor.offset, s.node + 1) } else { (s.node, anchor.offset) }
            }
            (Some(s), None) => {
                if cursor.offset <= s.node { (cursor.offset, s.node + 1) } else { (s.node, cursor.offset) }
            }
            (Some(a), Some(c)) => (a.node.min(c.node), a.node.max(c.node) + 1),
        };
        let (start, end) = (start.min(end), start.max(end));
        (start != end).then(|| Selection { path: cursor.path[..common].to_vec(), start, end })
    }

    /// The structure a word just turned into inside a longer word (`point`), while Backspace would still
    /// take it back: the row holding it and its index. The view marks it.
    pub fn just_converted(&self) -> Option<(&[Step], usize)> {
        let c = self.converted.as_ref()?;
        (c.after == self.root && c.after_cursor == self.cursor && !self.has_selection()).then_some((&c.path[..], c.node))
    }

    pub fn has_selection(&self) -> bool {
        self.selection().is_some()
    }

    pub fn clear_selection(&mut self) {
        self.anchor = None;
    }

    pub fn select_all(&mut self) {
        self.anchor = Some(Cursor::default());
        self.cursor = Cursor { path: Vec::new(), offset: self.root.len() };
        self.auto_subscript = false;
    }

    /// The selection as LaTeX.
    pub fn selected_latex(&self) -> Option<String> {
        let selection = self.selection()?;
        let row = row_at(&self.root, &selection.path)?;
        Some(latex::write(&row[selection.start..selection.end].to_vec()))
    }

    /// Delete the selection, leaving the caret where it was. Returns whether there was one.
    pub fn delete_selection(&mut self) -> bool {
        let Some(selection) = self.selection() else {
            self.anchor = None;
            return false;
        };
        row_at_mut(&mut self.root, &selection.path)
            .expect("valid path")
            .drain(selection.start..selection.end);
        self.cursor = Cursor { path: selection.path, offset: selection.start };
        self.anchor = None;
        true
    }

    /// Remove and return the selection as LaTeX.
    pub fn cut(&mut self) -> Option<String> {
        let text = self.selected_latex()?;
        self.delete_selection();
        Some(text)
    }

    /// Replace the selection (if any) with pasted text.
    pub fn paste(&mut self, source: &str) {
        if Self::looks_like_latex(source) {
            self.write(source);
            return;
        }
        self.delete_selection();
        // Line breaks and runs of blanks are one space, which separates words (`for`, `with`).
        let text = source.split_whitespace().collect::<Vec<_>>().join(" ");
        self.type_pasted(&text);
    }

    /// Type pasted text. A root written as a call, `sqrt(x)`, fills the radicand with its
    /// argument instead of opening a bracket pair inside it, as typing `sqrt` then `(` would.
    fn type_pasted(&mut self, text: &str) {
        let chars: Vec<char> = text.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            let root = ["sqrt(", "cbrt("].into_iter().find(|w| {
                chars[i..].iter().copied().take(w.len()).eq(w.chars())
                    && self.options.auto_commands.contains(&w[..4])
                    && !(i > 0 && chars[i - 1].is_ascii_alphabetic())
            });
            if let Some(word) = root
                && let Some(close) = Self::matching_paren(&chars, i + word.len() - 1)
            {
                self.type_text(&word[..4]);
                let inner: String = chars[i + word.len()..close].iter().collect();
                let depth = self.cursor.path.len();
                self.type_pasted(&inner);
                self.move_out_to(depth - 1);
                i = close + 1;
                continue;
            }
            if let Some(end) = self.pasted_call(&chars, i) {
                if std::mem::take(&mut self.auto_subscript) {
                    self.move_out_of_slot();
                }
                self.insert(Node::Func(chars[i..end].iter().collect()));
                i = end;
                continue;
            }
            if let Some(next) = self.type_big_operator(&chars, i) {
                i = next;
                continue;
            }
            let c = chars[i];
            i += 1;
            // In ASCII an exponent, subscript or denominator is one term (`x^2/3` is x² over
            // 3), where typing would keep extending the slot (`x^{2/3}`). Type the term, then leave.
            let depth = self.cursor.path.len();
            self.type_char(c);
            if matches!(c, '^' | '_' | '/') && self.cursor.path.len() > depth {
                let end = self.term_end(&chars, i, c);
                let mut term: &[char] = &chars[i..end];
                if term.first() == Some(&'(') && Self::matching_paren(term, 0) == Some(term.len() - 1) {
                    term = &term[1..term.len() - 1];
                }
                if !term.is_empty() {
                    let term: String = term.iter().collect();
                    // The term is the whole slot: a `+` or `-` in it must not step out.
                    let breaks = std::mem::take(&mut self.options.break_out_of_scripts);
                    self.type_pasted(&term);
                    self.options.break_out_of_scripts = breaks;
                    self.move_out_to(depth);
                    i = end;
                }
            }
        }
    }

    /// A name directly before `(` that the typing shortcuts would break up (`intersection`
    /// and `point3` hold `int`, `cross` is also ×): where it ends, to be inserted whole.
    fn pasted_call(&self, chars: &[char], at: usize) -> Option<usize> {
        let starts_name = |c: char| c.is_ascii_alphabetic() || c == '.';
        if !chars[at].is_ascii_alphabetic() || (at > 0 && starts_name(chars[at - 1])) {
            return None;
        }
        let end = (at..chars.len()).find(|&i| !chars[i].is_ascii_alphanumeric()).unwrap_or(chars.len());
        if chars.get(end) != Some(&'(') {
            return None;
        }
        let name: String = chars[at..end].iter().collect();
        let split = ["sum", "prod", "int"]
            .into_iter()
            .any(|w| name != w && name.contains(w) && self.options.auto_commands.contains(w));
        (split || (name == "cross" && self.options.auto_commands.contains("cross"))).then_some(end)
    }

    /// Where the term after `mark` (`^`, `_` or `/`) starting at `at` ends: a bracketed group,
    /// or a run of letters, digits or a number (with a sign first), with its primes, a call's
    /// arguments and factorial marks, then optionally `^` terms (and `_` ones in a denominator).
    fn term_end(&self, chars: &[char], at: usize, mark: char) -> usize {
        let mut i = at;
        if chars.get(i) == Some(&'-') {
            i += 1;
        }
        let start = i;
        let mut name = false;
        if chars.get(i) != Some(&'(') {
            // A number stops at its last digit (`x^2y` is x² times y); a name runs on.
            let number = chars.get(i).is_some_and(char::is_ascii_digit);
            while i < chars.len()
                && (if number { chars[i].is_ascii_digit() || chars[i] == '.' } else { chars[i].is_ascii_alphanumeric() })
            {
                i += 1;
            }
            name = !number && i > start;
        }
        let word: String = chars[start..i].iter().collect();
        while mark != '_' && name && chars.get(i) == Some(&'\'') {
            i += 1;
        }
        // Only a name is called: `x^2(x+1)` and `x_1(t)` are products. In an exponent it must
        // be a known one, since `p^k(1-p)` is a product too.
        let called = name && match mark {
            '/' => true,
            '^' => self.options.auto_operator_names.contains(&word) || matches!(word.as_str(), "sqrt" | "cbrt"),
            _ => false,
        };
        if (i == start || called)
            && chars.get(i) == Some(&'(')
            && let Some(close) = Self::matching_paren(chars, i)
        {
            i = close + 1;
        }
        while mark != '_' && i > start && chars.get(i) == Some(&'!') && chars.get(i + 1) != Some(&'=') {
            i += 1;
        }
        if mark == '/' && i > at && chars.get(i) == Some(&'_') {
            let end = self.term_end(chars, i + 1, '_');
            if end > i + 1 {
                i = end;
            }
        }
        if mark != '_' && i > at && chars.get(i) == Some(&'^') {
            // An exponent in a denominator follows the exponent's rule for calls.
            let end = self.term_end(chars, i + 1, '^');
            if end > i + 1 {
                return end;
            }
        }
        i
    }

    /// `sum_(k=1)^n`, `prod_1^(2n)` or `int_0^1` at `at`: the operator with its limits filled
    /// in. Returns where the text goes on, or None if there is no operator with limits here.
    fn type_big_operator(&mut self, chars: &[char], at: usize) -> Option<usize> {
        let word = ["sum", "prod", "int"].into_iter().find(|w| {
            chars[at..].starts_with(&w.chars().collect::<Vec<_>>())
                && self.options.auto_commands.contains(*w)
                && !(at > 0 && chars[at - 1].is_ascii_alphabetic())
        })?;
        let mut i = at + word.len();
        let mut limits: [Option<String>; 2] = [None, None];
        while let Some(&mark @ ('_' | '^')) = chars.get(i) {
            let slot = usize::from(mark == '^');
            if limits[slot].is_some() {
                break;
            }
            let (text, next) = Self::limit(chars, i + 1)?;
            limits[slot] = Some(text);
            i = next;
        }
        if limits.iter().all(Option::is_none) {
            return None;
        }
        self.type_text(word);
        // The new operator's caret is in its lower limit, which may start as `n=`.
        self.row_mut().clear();
        self.cursor.offset = 0;
        let depth = self.cursor.path.len();
        self.type_pasted(limits[0].as_deref().unwrap_or(""));
        self.move_out_to(depth);
        self.type_char('^');
        self.type_pasted(limits[1].as_deref().unwrap_or(""));
        self.move_out_to(depth - 1);
        Some(i)
    }

    /// A limit after `_` or `^`: a bracketed group (`(k=1)`) or a run of letters, digits and dots.
    fn limit(chars: &[char], at: usize) -> Option<(String, usize)> {
        if chars.get(at) == Some(&'(') {
            let close = Self::matching_paren(chars, at)?;
            return Some((chars[at + 1..close].iter().collect(), close + 1));
        }
        let end = (at..chars.len())
            .find(|&i| !(chars[i].is_ascii_alphanumeric() || chars[i] == '.' || (i == at && chars[i] == '-')))
            .unwrap_or(chars.len());
        (end > at).then(|| (chars[at..end].iter().collect(), end))
    }

    /// The index of the `)` closing the `(` at `open`.
    fn matching_paren(chars: &[char], open: usize) -> Option<usize> {
        let mut depth = 0;
        for (i, &c) in chars.iter().enumerate().skip(open) {
            match c {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(i);
                    }
                }
                _ => {}
            }
        }
        None
    }

    /// A backslash command or a braced script means the text is already LaTeX.
    fn looks_like_latex(source: &str) -> bool {
        source.contains('\\') || source.contains("^{") || source.contains("_{")
    }

    // ---- typing ----

    /// Type text one character at a time, as a keyboard would.
    pub fn type_text(&mut self, text: &str) {
        for c in text.chars() {
            self.type_char(c);
        }
    }

    /// Insert LaTeX at the caret, leaving the caret after it.
    pub fn write(&mut self, source: &str) {
        self.delete_selection();
        self.auto_subscript = false;
        let nodes = latex::read(source);
        let count = nodes.len();
        let at = self.cursor.offset;
        self.row_mut().splice(at..at, nodes);
        self.cursor.offset = at + count;
    }

    pub fn type_char(&mut self, c: char) {
        if self.has_selection() {
            match c {
                '(' | '[' | '{' | '|' => return self.wrap_selection(c),
                _ => {
                    self.delete_selection();
                }
            }
        }
        self.anchor = None;
        if self.auto_subscript && !c.is_ascii_digit() {
            // The subscript of `x1` ends where the digits do.
            self.move_out_of_slot();
        }
        self.auto_subscript &= c.is_ascii_digit();
        if self.leaves_script_before(c) {
            self.move_out_of_slot();
        }
        match c {
            '^' => self.script(true),
            '_' => self.script(false),
            '/' => self.fraction(),
            '(' => self.open_delim('(', ')'),
            '[' => self.open_delim('[', ']'),
            '{' => self.open_delim('{', '}'),
            '|' => self.bar(),
            ')' | ']' | '}' => {
                if !self.close_delim(c) {
                    self.insert(Node::Char(c));
                }
            }
            '*' => self.insert(Node::Symbol("cdot".into())),
            ' ' => self.insert(Node::Space(" ".into())),
            '=' => {
                let symbol = match self.previous() {
                    Some(Node::Char('<')) => Some("le"),
                    Some(Node::Char('>')) => Some("ge"),
                    Some(Node::Char('!')) => Some("ne"),
                    _ => None,
                };
                match symbol {
                    Some(name) => {
                        self.cursor.offset -= 1;
                        let at = self.cursor.offset;
                        self.row_mut()[at] = Node::Symbol(name.into());
                        self.cursor.offset += 1;
                    }
                    None => self.insert(Node::Char('=')),
                }
            }
            c if c.is_ascii_digit() => {
                if !self.subscript_digit(c) {
                    self.insert(Node::Char(c));
                }
            }
            c if c.is_ascii_alphabetic() => {
                self.insert(Node::Char(c));
                self.complete_word();
            }
            c if c.is_control() => {}
            '\u{2212}' => self.insert(Node::Char('-')),
            c if names::name_of(c).is_some() => self.insert(Node::Symbol(names::name_of(c).unwrap().into())),
            c => self.insert(Node::Char(c)),
        }
    }

    /// Whether `c` typed now should first step out of the script the caret ends.
    fn leaves_script_before(&self, c: char) -> bool {
        // A sign typed first is the exponent's own (`x^-1`); only a finished one is left.
        if !self.options.break_out_of_scripts.contains(c) || self.cursor.path.is_empty() || self.row().is_empty() {
            return false;
        }
        self.cursor.offset == self.row().len()
            && matches!(self.owner_at(self.cursor.path.len() - 1), Node::Script { .. })
    }

    /// Digits after a letter make its subscript, unless the letters and digits so far
    /// could still become a word (`log10`).
    fn subscript_digit(&mut self, digit: char) -> bool {
        if self.auto_subscript {
            return false;
        }
        if !self.options.auto_subscript_numerals {
            return false;
        }
        let Some(Node::Char(letter)) = self.previous() else {
            return false;
        };
        if !letter.is_alphabetic() {
            return false;
        }
        let end = self.cursor.offset;
        let mut start = end;
        let row = self.row();
        while start > 0 && matches!(&row[start - 1], Node::Char(c) if c.is_ascii_alphabetic()) {
            start -= 1;
        }
        let word: String = row[start..end]
            .iter()
            .filter_map(|n| if let Node::Char(c) = n { Some(*c) } else { None })
            .chain([digit])
            .collect();
        if self.options.is_word_prefix(&word) {
            return false;
        }
        self.insert(Node::Script { sup: None, sub: Some(vec![Node::Char(digit)]) });
        self.enter_previous(0, true);
        self.auto_subscript = true;
        true
    }

    fn previous(&self) -> Option<&Node> {
        self.cursor.offset.checked_sub(1).and_then(|i| self.row().get(i))
    }

    fn insert(&mut self, node: Node) {
        let at = self.cursor.offset;
        self.row_mut().insert(at, node);
        self.cursor.offset += 1;
    }

    /// Enter slot `slot` of the node just inserted at `offset - 1`.
    fn enter_previous(&mut self, slot: usize, at_end: bool) {
        let node = self.cursor.offset - 1;
        self.cursor.path.push(Step { node, slot });
        self.cursor.offset = if at_end { self.row().len() } else { 0 };
    }

    fn typed_word(&self, word: &str) -> Option<Typed> {
        let commands = &self.options.auto_commands;
        if commands.contains(word) {
            let structure = |node: Node, slot: usize| Some(Typed::Structure(node, slot));
            match word {
                "sqrt" => return structure(Node::Sqrt { index: None, body: Vec::new() }, 0),
                "nthroot" => return structure(Node::Sqrt { index: Some(Vec::new()), body: Vec::new() }, 0),
                "cbrt" => {
                    return structure(Node::Sqrt { index: Some(vec![Node::Char('3')]), body: Vec::new() }, 1);
                }
                "sum" | "prod" | "int" => {
                    let kind = match word {
                        "sum" => BigKind::Sum,
                        "prod" => BigKind::Prod,
                        _ => BigKind::Int,
                    };
                    let lower = if kind == BigKind::Sum && self.options.sum_starts_with_n_equals {
                        vec![Node::Char('n'), Node::Char('=')]
                    } else {
                        Vec::new()
                    };
                    return structure(Node::BigOp { kind, lower, upper: Vec::new() }, 0);
                }
                "infinity" | "infty" => return Some(Typed::Node(Node::Symbol("infty".into()))),
                "cross" => return Some(Typed::Node(Node::Symbol("times".into()))),
                "leq" => return Some(Typed::Node(Node::Symbol("le".into()))),
                "geq" => return Some(Typed::Node(Node::Symbol("ge".into()))),
                "neq" => return Some(Typed::Node(Node::Symbol("ne".into()))),
                _ if names::is_symbol(word) => {
                    return Some(Typed::Node(Node::Symbol(word.to_string())));
                }
                _ => {}
            }
        }
        self.options
            .auto_operator_names
            .contains(word)
            .then(|| Typed::Node(Node::Func(word.to_string())))
    }

    /// The node a finished word turns into, if it is not a structure.
    fn word_node(&self, word: &str) -> Option<Node> {
        match self.typed_word(word)? {
            Typed::Node(node) => Some(node),
            Typed::Structure(..) => None,
        }
    }

    /// Read a run of letters as the words it contains, longest first from the left, and
    /// the loose characters between them.
    fn segment(&self, letters: &str) -> Vec<Node> {
        // Slices, not new strings: a long run is read afresh after every letter.
        let longest = self.options.longest_word();
        let mut nodes = Vec::new();
        // Letters since the last word: if they are still the start of a longer word, a short
        // word inside them (`psi` in `upsilon`) must wait to see how the typing goes.
        let mut loose_from = 0;
        let mut i = 0;
        'next: while i < letters.len() {
            // No tail longer than the longest word can be the start of one.
            let waiting = (loose_from.max(i.saturating_sub(longest))..i)
                .any(|j| letters.get(j..).is_some_and(|tail| self.options.is_proper_word_prefix(tail)));
            if !waiting {
                for len in (2..=longest.min(letters.len() - i)).rev() {
                    let Some(word) = letters.get(i..i + len) else {
                        continue;
                    };
                    // `mp` (minus-plus) is also the middle of `amp` and `temp`, so it only
                    // counts when it starts the run of letters.
                    if word == "mp" && i != 0 {
                        continue;
                    }
                    if let Some(node) = self.word_node(word) {
                        nodes.push(node);
                        i += len;
                        loose_from = i;
                        continue 'next;
                    }
                }
            }
            let Some(c) = letters[i..].chars().next() else {
                break;
            };
            nodes.push(Node::Char(c));
            i += c.len_utf8();
        }
        nodes
    }

    /// After a letter: read the whole run of letters (and operator names already formed from them) afresh, so
    /// `vector` followed by `field` becomes `vectorfield`.
    fn complete_word(&mut self) {
        let end = self.cursor.offset;
        let (start, letters) = {
            let row = self.row();
            let mut start = end;
            while start > 0 {
                match &row[start - 1] {
                    Node::Char(c) if c.is_ascii_alphabetic() => start -= 1,
                    Node::Func(name) if self.options.auto_operator_names.contains(name) => start -= 1,
                    _ => break,
                }
            }
            // Letters after a dot name a property (`.mean`), never a typing shortcut.
            if start > 0 && matches!(&row[start - 1], Node::Char('.')) {
                return;
            }
            let letters: String = row[start..end]
                .iter()
                .map(|n| match n {
                    Node::Char(c) => c.to_string(),
                    Node::Func(name) => name.clone(),
                    _ => String::new(),
                })
                .collect();
            (start, letters)
        };
        for word in ["nthroot", "sqrt", "cbrt", "sum", "prod", "int"] {
            if self.options.auto_commands.contains(word)
                && letters.ends_with(word)
                && let Some(Typed::Structure(node, slot)) = self.typed_word(word)
            {
                let mut replacement = self.segment(&letters[..letters.len() - word.len()]);
                // Mid-word (`point`), or the start of a longer operator name (`int` of `integral`).
                let longer_name = self.options.auto_operator_names.iter().any(|n| n.len() > word.len() && n.starts_with(word));
                let before = (letters.len() > word.len() || longer_name).then(|| (self.root.clone(), self.cursor.clone()));
                let limits_start = matches!(&node, Node::BigOp { lower, .. } if !lower.is_empty());
                replacement.push(node);
                let at = replacement.len() - 1;
                self.row_mut().splice(start..end, replacement);
                self.cursor.offset = start + at + 1;
                let path = self.cursor.path.clone();
                self.enter_previous(slot, limits_start);
                // The user may have meant the letters of a longer word.
                self.converted = before.map(|(root, cursor)| Converted {
                    before: root,
                    before_cursor: cursor,
                    after: self.root.clone(),
                    after_cursor: self.cursor.clone(),
                    path,
                    node: start + at,
                });
                return;
            }
        }
        let replacement = self.segment(&letters);
        if self.row()[start..end] != replacement[..] {
            let count = replacement.len();
            self.row_mut().splice(start..end, replacement);
            self.cursor.offset = start + count;
        }
    }

    /// Whether `node` is something a script can attach to.
    fn attachable(node: &Node) -> bool {
        node.is_operand() || matches!(node, Node::Func(_) | Node::BigOp { .. })
    }

    /// `^` or `_` typed inside a slot whose owner takes the other script: the second
    /// script belongs to the same base (`x_1^2`), and a big operator's limits switch.
    fn switch_script_slot(&mut self, up: bool) -> bool {
        let Some(step) = self.cursor.path.last().copied() else {
            return false;
        };
        let depth = self.cursor.path.len() - 1;
        let at_end = self.cursor.offset == self.row().len();
        match self.owner_at(depth) {
            Node::BigOp { .. } if (up && step.slot == 0) || (!up && step.slot == 1) => {
                self.cursor.path[depth].slot = usize::from(up);
                self.cursor.offset = 0;
                return true;
            }
            Node::Script { sup, sub } => {
                let in_sub = sup.is_none() && sub.is_some();
                let in_sup = sub.is_none() && sup.is_some();
                if !(at_end && ((up && in_sub) || (!up && in_sup))) {
                    return false;
                }
            }
            _ => return false,
        }
        let owner_path: Vec<Step> = self.cursor.path[..depth].to_vec();
        if let Node::Script { sup, sub } = &mut row_at_mut(&mut self.root, &owner_path).expect("valid path")[step.node] {
            if up {
                *sup = Some(Vec::new());
            } else {
                *sub = Some(Vec::new());
            }
        }
        self.cursor.path[depth].slot = usize::from(!up);
        self.cursor.offset = 0;
        true
    }

    /// Whether `nodes` end in an operand followed by factorial, prime or percent marks.
    fn ends_in_postfix(nodes: &[Node]) -> bool {
        let marks = nodes.iter().rev().take_while(|n| matches!(n, Node::Char('!' | '\'' | '%'))).count();
        marks > 0
            && nodes[..nodes.len() - marks]
                .last()
                .is_some_and(|n| n.is_operand() || matches!(n, Node::Func(_)))
    }

    fn script(&mut self, up: bool) {
        if self.switch_script_slot(up) {
            return;
        }
        if self.options.scripts_require_operand
            && !self.previous().is_some_and(Self::attachable)
            && !Self::ends_in_postfix(&self.row()[..self.cursor.offset])
        {
            return;
        }
        // Extend the script just before the caret, or the limits of a big operator.
        if let Some(Node::Script { sup, sub }) = self.previous() {
            let have = if up { sup.is_some() } else { sub.is_some() };
            let node = self.cursor.offset - 1;
            if !have {
                if let Node::Script { sup, sub } = &mut self.row_mut()[node] {
                    if up {
                        *sup = Some(Vec::new());
                    } else {
                        *sub = Some(Vec::new());
                    }
                }
                let slot = self.script_slot(node, up);
                self.cursor.path.push(Step { node, slot });
                self.cursor.offset = 0;
                return;
            }
            // Both sides exist: enter the one asked for.
            let slot = self.script_slot(node, up);
            self.cursor.path.push(Step { node, slot });
            self.cursor.offset = self.row().len();
            return;
        }
        if let Some(Node::BigOp { .. }) = self.previous() {
            self.enter_previous(usize::from(up), false);
            return;
        }
        let node = if up {
            Node::Script { sup: Some(Vec::new()), sub: None }
        } else {
            Node::Script { sup: None, sub: Some(Vec::new()) }
        };
        self.insert(node);
        self.enter_previous(0, false);
    }

    /// Index of the sup or sub slot among the slots a script node has.
    fn script_slot(&self, node: usize, up: bool) -> usize {
        match &self.row()[node] {
            Node::Script { sup: Some(_), sub: Some(_) } => usize::from(!up),
            _ => 0,
        }
    }

    fn fraction(&mut self) {
        // The numerator is the run of operands before the caret.
        let end = self.cursor.offset;
        let mut start = end;
        {
            let row = self.row();
            loop {
                while start > 0 && (row[start - 1].is_operand() || Self::ends_in_postfix(&row[..start])) {
                    start -= 1;
                }
                // A function applied to a bracket is one operand: `sin(x)/2` divides `sin(x)`.
                let applied = start > 0
                    && matches!(row[start - 1], Node::Func(_))
                    && matches!(row.get(start), Some(Node::Delim { .. } | Node::Script { .. } | Node::Char('\'')));
                if !applied {
                    break;
                }
                start -= 1;
            }
        }
        let num: Row = self.row_mut().drain(start..end).collect();
        self.cursor.offset = start;
        self.insert(Node::Frac { num, den: Vec::new() });
        self.enter_previous(1, false);
    }

    fn open_delim(&mut self, open: char, close: char) {
        self.insert(Node::Delim { open, close, body: Vec::new() });
        self.enter_previous(0, false);
    }

    /// Put the selection inside a new bracket pair, leaving the caret after it.
    fn wrap_selection(&mut self, open: char) {
        let Some(selection) = self.selection() else {
            return;
        };
        let close = match open {
            '(' => ')',
            '[' => ']',
            '{' => '}',
            c => c,
        };
        let body: Row = row_at_mut(&mut self.root, &selection.path)
            .expect("valid path")
            .splice(selection.start..selection.end, [Node::Delim { open, close, body: Vec::new() }])
            .collect();
        if let Node::Delim { body: inner, .. } = &mut row_at_mut(&mut self.root, &selection.path).expect("valid path")[selection.start] {
            *inner = body;
        }
        self.cursor = Cursor { path: selection.path, offset: selection.start + 1 };
        self.anchor = None;
    }

    fn bar(&mut self) {
        // A bar closes an absolute value the caret is inside, and otherwise opens one. In a
        // pair with nothing in it yet it opens another: `||x||` nests.
        let in_empty_pair = !self.cursor.path.is_empty()
            && self.row().is_empty()
            && matches!(self.owner_at(self.cursor.path.len() - 1), Node::Delim { open: '|', .. });
        if !in_empty_pair && self.close_delim('|') {
            return;
        }
        self.open_delim('|', '|');
    }

    /// Step out of the nearest enclosing bracket pair closed by `close`. A round or
    /// square closer may also end a pair opened the other way: `[1,2)` is an interval.
    fn close_delim(&mut self, close: char) -> bool {
        if matches!(close, ')' | ']') {
            for depth in (0..self.cursor.path.len()).rev() {
                let step = self.cursor.path[depth];
                let parent_path: Vec<Step> = self.cursor.path[..depth].to_vec();
                let parent = row_at_mut(&mut self.root, &parent_path).expect("valid path");
                if let Node::Delim { open, close: end, .. } = &mut parent[step.node]
                    && matches!(open, '(' | '[')
                {
                    *end = close;
                    self.cursor.path.truncate(depth);
                    self.cursor.offset = step.node + 1;
                    return true;
                }
            }
            return false;
        }
        for depth in (0..self.cursor.path.len()).rev() {
            let step = self.cursor.path[depth];
            let parent = row_at(&self.root, &self.cursor.path[..depth]).expect("valid path");
            if matches!(&parent[step.node], Node::Delim { close: c, .. } if *c == close) {
                self.cursor.path.truncate(depth);
                self.cursor.offset = step.node + 1;
                return true;
            }
        }
        false
    }

    // ---- movement ----

    /// Leave the slot the caret is in, to just after the node that owns it.
    pub fn move_out_of_slot(&mut self) -> bool {
        self.auto_subscript = false;
        match self.cursor.path.pop() {
            Some(step) => {
                self.cursor.offset = step.node + 1;
                true
            }
            None => false,
        }
    }

    /// Leave slots until only `depth` enclose the caret.
    fn move_out_to(&mut self, depth: usize) {
        while self.cursor.path.len() > depth {
            self.move_out_of_slot();
        }
    }

    /// Place the caret at an explicit position (a click); clears any selection.
    pub fn set_cursor(&mut self, cursor: Cursor) -> bool {
        let valid = row_at(&self.root, &cursor.path).is_some_and(|row| cursor.offset <= row.len());
        if valid {
            self.cursor = cursor;
            self.anchor = None;
            self.auto_subscript = false;
        }
        valid
    }

    /// Extend the selection to an explicit position (a drag), keeping its fixed end.
    pub fn extend_to(&mut self, cursor: Cursor) -> bool {
        if !row_at(&self.root, &cursor.path).is_some_and(|row| cursor.offset <= row.len()) {
            return false;
        }
        if self.anchor.is_none() {
            self.anchor = Some(self.cursor.clone());
        }
        self.cursor = cursor;
        self.auto_subscript = false;
        true
    }

    /// Move right; returns false at the end of the document. A selection collapses to its end.
    pub fn move_right(&mut self) -> bool {
        self.auto_subscript = false;
        if let Some(selection) = self.selection() {
            self.cursor = Cursor { path: selection.path, offset: selection.end };
            self.anchor = None;
            return true;
        }
        self.anchor = None;
        self.step_right()
    }

    pub fn move_left(&mut self) -> bool {
        self.auto_subscript = false;
        if let Some(selection) = self.selection() {
            self.cursor = Cursor { path: selection.path, offset: selection.start };
            self.anchor = None;
            return true;
        }
        self.anchor = None;
        self.step_left()
    }

    /// Extend the selection one step; returns false at the edge of the document.
    pub fn select_right(&mut self) -> bool {
        let anchor = self.anchor.clone().unwrap_or_else(|| self.cursor.clone());
        let moved = self.step_right();
        self.anchor = Some(anchor);
        moved
    }

    pub fn select_left(&mut self) -> bool {
        let anchor = self.anchor.clone().unwrap_or_else(|| self.cursor.clone());
        let moved = self.step_left();
        self.anchor = Some(anchor);
        moved
    }

    fn step_right(&mut self) -> bool {
        let row = self.row();
        if let Some(node) = row.get(self.cursor.offset) {
            if node.slot_count() > 0 {
                let node_index = self.cursor.offset;
                self.cursor.path.push(Step { node: node_index, slot: 0 });
                self.cursor.offset = 0;
            } else {
                self.cursor.offset += 1;
            }
            return true;
        }
        // End of a row: the next slot of the owner, or out of it.
        match self.cursor.path.last().copied() {
            None => false,
            Some(step) => {
                let depth = self.cursor.path.len() - 1;
                if step.slot + 1 < self.owner_at(depth).slot_count() {
                    self.cursor.path[depth].slot += 1;
                    self.cursor.offset = 0;
                } else {
                    self.cursor.path.pop();
                    self.cursor.offset = step.node + 1;
                }
                true
            }
        }
    }

    fn step_left(&mut self) -> bool {
        if self.cursor.offset > 0 {
            let index = self.cursor.offset - 1;
            let slots = self.row()[index].slot_count();
            if slots > 0 {
                self.cursor.path.push(Step { node: index, slot: slots - 1 });
                self.cursor.offset = self.row().len();
            } else {
                self.cursor.offset = index;
            }
            return true;
        }
        match self.cursor.path.last().copied() {
            None => false,
            Some(step) => {
                if step.slot > 0 {
                    let depth = self.cursor.path.len() - 1;
                    self.cursor.path[depth].slot -= 1;
                    self.cursor.offset = self.row().len();
                } else {
                    self.cursor.path.pop();
                    self.cursor.offset = step.node;
                }
                true
            }
        }
    }

    // ---- words ----

    /// How a node groups when moving by word: names and numbers (with their scripts) run together, an
    /// operator run is one word.
    fn word_class(node: &Node) -> u8 {
        match node {
            Node::Space(_) => 0,
            Node::Char(c) if c.is_alphanumeric() || *c == '.' => 1,
            Node::Symbol(name) if names::glyph(name).is_some_and(|g| g.chars().all(char::is_alphabetic)) => 1,
            Node::Script { .. } => 1,
            Node::Char(_) | Node::Symbol(_) => 2,
            Node::Func(_) => 3,
            _ => 4,
        }
    }

    /// The offset one word to the right of `from` in `row`, skipping spaces first.
    fn word_end(row: &Row, from: usize) -> usize {
        let mut i = from;
        while i < row.len() && Self::word_class(&row[i]) == 0 {
            i += 1;
        }
        if let Some(node) = row.get(i) {
            let class = Self::word_class(node);
            i += 1;
            if class <= 2 {
                while i < row.len() && Self::word_class(&row[i]) == class {
                    i += 1;
                }
            }
        }
        i
    }

    fn word_start(row: &Row, from: usize) -> usize {
        let mut i = from;
        while i > 0 && Self::word_class(&row[i - 1]) == 0 {
            i -= 1;
        }
        if i > 0 {
            let class = Self::word_class(&row[i - 1]);
            i -= 1;
            if class <= 2 {
                while i > 0 && Self::word_class(&row[i - 1]) == class {
                    i -= 1;
                }
            }
        }
        i
    }

    /// One word right within the row; at its end, out of the slot as a plain step would go.
    fn word_step_right(&mut self) -> bool {
        let row = self.row();
        if self.cursor.offset >= row.len() {
            return self.step_right();
        }
        self.cursor.offset = Self::word_end(row, self.cursor.offset);
        true
    }

    fn word_step_left(&mut self) -> bool {
        if self.cursor.offset == 0 {
            return self.step_left();
        }
        self.cursor.offset = Self::word_start(self.row(), self.cursor.offset);
        true
    }

    /// Move one word right (Ctrl+→, or ⌥→ on a Mac); a selection collapses to its end first.
    pub fn move_word_right(&mut self) -> bool {
        if self.has_selection() {
            return self.move_right();
        }
        self.auto_subscript = false;
        self.anchor = None;
        self.word_step_right()
    }

    pub fn move_word_left(&mut self) -> bool {
        if self.has_selection() {
            return self.move_left();
        }
        self.auto_subscript = false;
        self.anchor = None;
        self.word_step_left()
    }

    /// Extend the selection by a word.
    pub fn select_word_right(&mut self) -> bool {
        let anchor = self.anchor.clone().unwrap_or_else(|| self.cursor.clone());
        self.auto_subscript = false;
        let moved = self.word_step_right();
        self.anchor = Some(anchor);
        moved
    }

    pub fn select_word_left(&mut self) -> bool {
        let anchor = self.anchor.clone().unwrap_or_else(|| self.cursor.clone());
        self.auto_subscript = false;
        let moved = self.word_step_left();
        self.anchor = Some(anchor);
        moved
    }

    /// Delete the word before the caret (or the selection). At the start of a slot it does
    /// what Backspace does there.
    pub fn delete_word_left(&mut self) -> bool {
        self.auto_subscript = false;
        if self.delete_selection() {
            return true;
        }
        if self.cursor.offset == 0 {
            return self.backspace();
        }
        let end = self.cursor.offset;
        let start = Self::word_start(self.row(), end);
        self.row_mut().drain(start..end);
        self.cursor.offset = start;
        true
    }

    pub fn delete_word_right(&mut self) -> bool {
        self.auto_subscript = false;
        if self.delete_selection() {
            return true;
        }
        let start = self.cursor.offset;
        if start >= self.row().len() {
            return self.delete();
        }
        let end = Self::word_end(self.row(), start);
        self.row_mut().drain(start..end);
        true
    }

    /// Extend the selection to the start or end of the whole expression (⇧Home, ⇧End).
    pub fn select_to_start(&mut self) {
        self.extend_to(Cursor::default());
    }

    pub fn select_to_end(&mut self) {
        let end = Cursor { path: Vec::new(), offset: self.root.len() };
        self.extend_to(end);
    }

    /// Move to the slot above (numerator, superscript, upper limit); false if none.
    pub fn move_up(&mut self) -> bool {
        self.move_vertically(true)
    }

    pub fn move_down(&mut self) -> bool {
        self.move_vertically(false)
    }

    fn move_vertically(&mut self, up: bool) -> bool {
        self.auto_subscript = false;
        self.anchor = None;
        // Climb until some owner has a slot in the requested direction.
        let mut depth = self.cursor.path.len();
        while depth > 0 {
            let step = self.cursor.path[depth - 1];
            let owner = self.owner_at(depth - 1);
            let target = match owner {
                Node::Frac { .. } | Node::Sqrt { index: Some(_), .. } | Node::Script { sup: Some(_), sub: Some(_) } => {
                    match (up, step.slot) {
                        (true, 1) => Some(0),
                        (false, 0) => Some(1),
                        _ => None,
                    }
                }
                Node::BigOp { .. } => match (up, step.slot) {
                    (true, 0) => Some(1),
                    (false, 1) => Some(0),
                    _ => None,
                },
                _ => None,
            };
            if let Some(slot) = target {
                let keep = self.cursor.offset;
                self.cursor.path.truncate(depth);
                self.cursor.path[depth - 1].slot = slot;
                self.cursor.offset = keep.min(self.row().len());
                return true;
            }
            depth -= 1;
        }
        false
    }

    pub fn move_to_start(&mut self) {
        self.cursor = Cursor::default();
        self.anchor = None;
        self.auto_subscript = false;
    }

    pub fn move_to_end(&mut self) {
        self.cursor = Cursor { path: Vec::new(), offset: self.root.len() };
        self.anchor = None;
        self.auto_subscript = false;
    }

    /// Every row of the document in reading order, as paths from the root.
    fn rows_in_order(&self) -> Vec<Vec<Step>> {
        fn walk(row: &Row, path: &mut Vec<Step>, out: &mut Vec<Vec<Step>>) {
            out.push(path.clone());
            for (node, n) in row.iter().enumerate() {
                for slot in 0..n.slot_count() {
                    path.push(Step { node, slot });
                    walk(n.slot(slot).expect("slot in range"), path, out);
                    path.pop();
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.root, &mut Vec::new(), &mut out);
        out
    }

    /// Jump to the next empty slot after the caret in reading order (an integral's lower
    /// limit before its upper), so a template fills in with one key. False if none.
    pub fn move_to_next_blank(&mut self) -> bool {
        self.move_to_blank(false)
    }

    pub fn move_to_previous_blank(&mut self) -> bool {
        self.move_to_blank(true)
    }

    fn move_to_blank(&mut self, backward: bool) -> bool {
        let rows = self.rows_in_order();
        let mut candidates = rows.into_iter().filter(|path| {
            let mut shared = 0;
            while shared < path.len() && shared < self.cursor.path.len()
                && path[shared] == self.cursor.path[shared] {
                shared += 1;
            }
            let Some(step) = path.get(shared) else { return false };
            let before = match self.cursor.path.get(shared) {
                Some(at) => (step.node, step.slot) < (at.node, at.slot),
                None => step.node < self.cursor.offset,
            };
            before == backward && row_at(&self.root, path).is_some_and(|row| row.is_empty())
        });
        let target = if backward { candidates.next_back() } else { candidates.next() };
        if let Some(path) = target {
            return self.set_cursor(Cursor { path, offset: 0 });
        }
        false
    }

    /// Remove the last `count` typed letters before the caret. An operator name counts as
    /// the letters it was typed from, so a word that became one node can be taken back out.
    pub fn erase_letters(&mut self, count: usize) {
        self.delete_selection();
        let mut left = count;
        while left > 0 && self.cursor.offset > 0 {
            let i = self.cursor.offset - 1;
            if let Node::Func(name) = &self.row()[i] {
                let letters: Vec<Node> = name.chars().map(Node::Char).collect();
                let extra = letters.len() - 1;
                self.row_mut().splice(i..=i, letters);
                self.cursor.offset += extra;
            } else {
                self.row_mut().remove(i);
                self.cursor.offset = i;
                left -= 1;
            }
        }
    }

    /// Insert LaTeX, then put the caret in the first blank among what was inserted: a big operator's lower
    /// limit if there is one, otherwise the leftmost blank.
    pub fn write_into_blank(&mut self, source: &str) -> bool {
        self.delete_selection();
        let (base, start) = (self.cursor.path.clone(), self.cursor.offset);
        self.write(source);
        let end = self.cursor.offset;
        let rows = self.rows_in_order();
        let inside = |path: &Vec<Step>| {
            path.len() > base.len()
                && path[..base.len()] == base[..]
                && (start..end).contains(&path[base.len()].node)
        };
        let blanks: Vec<&Vec<Step>> = rows
            .iter()
            .filter(|p| inside(p) && row_at(&self.root, p).is_some_and(|r| r.is_empty()))
            .collect();
        let lower_limit = blanks.iter().find(|p| {
            let depth = p.len() - 1;
            let owner = &row_at(&self.root, &p[..depth]).expect("valid path")[p[depth].node];
            matches!(owner, Node::BigOp { .. }) && p[depth].slot == 0
        });
        match lower_limit.or(blanks.first()) {
            Some(path) => {
                self.cursor = Cursor { path: (*path).clone(), offset: 0 };
                true
            }
            None => false,
        }
    }

    /// The LaTeX before and after the caret, which is where a macro word that was just
    /// typed (and deleted) sat.
    pub fn latex_around_caret(&self) -> (String, String) {
        let mut marked = self.clone();
        marked.anchor = None;
        let at = marked.cursor.offset;
        marked.row_mut().insert(at, Node::Char('\u{1}'));
        let text = latex::write(&marked.root);
        match text.split_once('\u{1}') {
            Some((before, after)) => (before.to_string(), after.to_string()),
            None => (text, String::new()),
        }
    }

    // ---- deleting ----

    fn slots_empty(node: &Node) -> bool {
        (0..node.slot_count()).all(|i| node.slot(i).is_some_and(|r| r.is_empty()))
    }

    /// Delete backwards: a selection, a character, or into a structure, or an empty
    /// structure whole. Returns false when there is nothing before the caret.
    pub fn backspace(&mut self) -> bool {
        self.auto_subscript = false;
        if self.just_converted().is_some()
            && let Some(c) = self.converted.take()
        {
            self.root = c.before;
            self.cursor = c.before_cursor;
            return true;
        }
        if self.delete_selection() {
            return true;
        }
        if self.cursor.offset > 0 {
            let index = self.cursor.offset - 1;
            let node = &self.row()[index];
            if node.slot_count() == 0 || Self::slots_empty(node) {
                self.row_mut().remove(index);
                self.cursor.offset = index;
            } else {
                // Step into the structure first; a second backspace deletes inside it.
                self.step_left();
            }
            return true;
        }
        let Some(step) = self.cursor.path.last().copied() else {
            return false;
        };
        if Self::slots_empty(self.owner_at(self.cursor.path.len() - 1)) {
            self.cursor.path.pop();
            self.row_mut().remove(step.node);
            self.cursor.offset = step.node;
        } else {
            self.step_left();
        }
        true
    }

    /// Delete forwards, the mirror of [`Editor::backspace`].
    pub fn delete(&mut self) -> bool {
        self.auto_subscript = false;
        if self.delete_selection() {
            return true;
        }
        if self.cursor.offset < self.row().len() {
            let index = self.cursor.offset;
            let node = &self.row()[index];
            if node.slot_count() == 0 || Self::slots_empty(node) {
                self.row_mut().remove(index);
            } else {
                self.step_right();
            }
            return true;
        }
        let Some(step) = self.cursor.path.last().copied() else {
            return false;
        };
        if Self::slots_empty(self.owner_at(self.cursor.path.len() - 1)) {
            self.cursor.path.pop();
            self.row_mut().remove(step.node);
            self.cursor.offset = step.node;
        } else {
            self.step_right();
        }
        true
    }

    /// The document read aloud, for screen readers.
    pub fn speech(&self) -> String {
        fn row(r: &Row, out: &mut String) {
            for node in r {
                node_speech(node, out);
            }
        }
        fn node_speech(node: &Node, out: &mut String) {
            let word = |out: &mut String, w: &str| {
                if !out.is_empty() && !out.ends_with(' ') {
                    out.push(' ');
                }
                out.push_str(w);
                out.push(' ');
            };
            match node {
                Node::Char(c) => match c {
                    '+' => word(out, "plus"),
                    '-' => word(out, "minus"),
                    '=' => word(out, "equals"),
                    '<' => word(out, "less than"),
                    '>' => word(out, "greater than"),
                    ',' => word(out, "comma"),
                    '.' => word(out, "point"),
                    c => out.push(*c),
                },
                Node::Symbol(name) => word(
                    out,
                    match name.as_str() {
                        "cdot" | "times" => "times",
                        "div" => "divided by",
                        "pm" => "plus or minus",
                        "le" => "less than or equal to",
                        "ge" => "greater than or equal to",
                        "ne" => "not equal to",
                        "infty" => "infinity",
                        other => other,
                    },
                ),
                Node::Func(name) => word(out, name),
                Node::Space(_) => {}
                Node::Frac { num, den } => {
                    word(out, "start fraction");
                    row(num, out);
                    word(out, "over");
                    row(den, out);
                    word(out, "end fraction");
                }
                Node::Sqrt { index, body } => {
                    word(out, "start root");
                    if let Some(index) = index {
                        word(out, "with index");
                        row(index, out);
                        word(out, "of");
                    }
                    row(body, out);
                    word(out, "end root");
                }
                Node::Script { sup, sub } => {
                    if let Some(sub) = sub {
                        word(out, "sub");
                        row(sub, out);
                        word(out, "end sub");
                    }
                    if let Some(sup) = sup {
                        word(out, "to the power");
                        row(sup, out);
                        word(out, "end power");
                    }
                }
                Node::Delim { open, close, body } => {
                    let name = |c: char, left: bool| match (c, left) {
                        ('(', _) | (')', _) => if left { "left parenthesis" } else { "right parenthesis" },
                        ('[', _) | (']', _) => if left { "left bracket" } else { "right bracket" },
                        ('{', _) | ('}', _) => if left { "left brace" } else { "right brace" },
                        _ => if left { "start absolute value" } else { "end absolute value" },
                    };
                    word(out, name(*open, true));
                    row(body, out);
                    word(out, name(*close, false));
                }
                Node::BigOp { kind, lower, upper } => {
                    word(
                        out,
                        match kind {
                            BigKind::Sum => "sum",
                            BigKind::Prod => "product",
                            BigKind::Int => "integral",
                        },
                    );
                    if !lower.is_empty() {
                        word(out, "from");
                        row(lower, out);
                    }
                    if !upper.is_empty() {
                        word(out, "to");
                        row(upper, out);
                    }
                }
            }
        }
        let mut out = String::new();
        row(&self.root, &mut out);
        out.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    /// Where the caret is, for a screen reader to say when it moves: the slot it is in and
    /// whether that is the start or end of the structure (`in numerator, start of fraction`).
    pub fn caret_speech(&self) -> String {
        let row = self.row();
        let Some(step) = self.cursor.path.last().copied() else {
            return if row.is_empty() {
                "empty expression"
            } else if self.cursor.offset == 0 {
                "start of expression"
            } else if self.cursor.offset == row.len() {
                "end of expression"
            } else {
                ""
            }
            .to_string();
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
            Node::BigOp { kind, .. } => (
                match kind {
                    BigKind::Sum => "sum",
                    BigKind::Prod => "product",
                    BigKind::Int => "integral",
                },
                ["lower limit", "upper limit"][step.slot],
            ),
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
        parts.join(", ")
    }
}
