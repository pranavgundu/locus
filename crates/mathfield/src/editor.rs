//! The editing state — a document, a caret and an optional selection — and the
//! commands that change it.
use crate::latex;
use crate::model::{BigKind, Cursor, MAX_DEPTH, Node, Row, Step, row_at, row_at_mut};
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
    pub(crate) auto_subscript: bool,
    /// A structure word that fired inside a longer word (`point`, `integral`): the document
    /// as it was a moment before, so Backspace can take the conversion back.
    converted: Option<Converted>,
    /// The bracket pair last opened by typing (its row and index). While it is still empty, a
    /// closing bracket typed further along the row takes what lies between into it.
    opened: Option<(Vec<Step>, usize)>,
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
        self.converted = None;
        self.opened = None;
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

    pub(crate) fn row(&self) -> &Row {
        row_at(&self.root, &self.cursor.path).expect("cursor path is valid")
    }

    pub(crate) fn row_mut(&mut self) -> &mut Row {
        row_at_mut(&mut self.root, &self.cursor.path).expect("cursor path is valid")
    }

    pub(crate) fn owner_at(&self, depth: usize) -> &Node {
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
        self.auto_subscript = false;
        true
    }

    /// Remove and return the selection as LaTeX.
    pub fn cut(&mut self) -> Option<String> {
        let text = self.selected_latex()?;
        self.delete_selection();
        self.join_scripts(self.cursor.offset, true);
        Some(text)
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
        if !self.delete_selection() {
            self.leave_auto_subscript();
        }
        let nodes = latex::read_within(source, self.cursor.path.len());
        let count = nodes.len();
        let at = self.cursor.offset;
        self.row_mut().splice(at..at, nodes);
        self.cursor.offset = at + count;
        // A subscript written beside an exponent (or the reverse) is one script with it.
        if count > 0 {
            self.join_scripts(self.cursor.offset, false);
            if self.cursor.path.len() < MAX_DEPTH {
                self.join_scripts(at, false);
            }
        }
    }

    /// Step out of the subscript that digits typed after a letter made.
    fn leave_auto_subscript(&mut self) {
        if std::mem::take(&mut self.auto_subscript) {
            self.move_out_of_slot();
        }
    }

    pub fn type_char(&mut self, c: char) {
        let Some(c) = names::plain(c) else {
            return;
        };
        if c.is_control() {
            return;
        }
        if self.has_selection() {
            match c {
                '(' | '[' | '{' | '|' | ')' | ']' | '}' => return self.wrap_selection(c),
                '/' => return self.divide_selection(),
                '^' | '_' => return self.script_selection(c == '^'),
                _ => {
                    self.delete_selection();
                }
            }
        }
        self.anchor = None;
        if !c.is_ascii_digit() {
            // The subscript of `x1` ends where the digits do.
            self.leave_auto_subscript();
        }
        if let Some(depth) = self.leaves_fraction_before(c) {
            self.move_out_to(depth);
        }
        if self.leaves_script_before(c) {
            // `x^2!=3`: the `!` was the first half of ≠, not a factorial in the exponent.
            let unequal = c == '=' && self.row().len() > 1 && self.previous() == Some(&Node::Char('!'));
            if unequal {
                self.row_mut().pop();
            }
            self.move_out_of_slot();
            if unequal {
                self.insert(Node::Symbol("ne".into()));
                return;
            }
        }
        match c {
            '^' => self.script(true),
            '_' => self.script(false),
            '/' => self.fraction(),
            '(' => {
                self.join_log_base();
                self.open_delim('(', ')');
            }
            '[' => self.open_delim('[', ']'),
            '{' => self.open_delim('{', '}'),
            '|' => self.bar(),
            ')' | ']' | '}' => {
                if !self.close_delim(c) && !self.close_opened(c) {
                    self.insert(Node::Char(c));
                }
            }
            '*' => self.insert(Node::Symbol("cdot".into())),
            // The node `\sim` reads back as, so typed and loaded regressions are the same.
            '~' => self.insert(Node::Symbol("sim".into())),
            ' ' => self.insert(Node::Space(" ".into())),
            '=' => self.equals(),
            // `<` typed before an `=` that is already there makes ≤, as typing them in order does.
            '<' | '>' if self.row().get(self.cursor.offset) == Some(&Node::Char('=')) => {
                let at = self.cursor.offset;
                self.row_mut()[at] = Node::Symbol(if c == '<' { "le" } else { "ge" }.into());
                self.cursor.offset += 1;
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
            '√' => self.insert_structure(Node::Sqrt { index: None, body: Vec::new() }, 0, c),
            '∛' => self.insert_structure(Node::Sqrt { index: Some(vec![Node::Char('3')]), body: Vec::new() }, 1, c),
            '∑' => self.insert_structure(Node::BigOp { kind: BigKind::Sum, lower: Vec::new(), upper: Vec::new() }, 0, c),
            '∏' => self.insert_structure(Node::BigOp { kind: BigKind::Prod, lower: Vec::new(), upper: Vec::new() }, 0, c),
            '∫' => self.insert_structure(Node::BigOp { kind: BigKind::Int, lower: Vec::new(), upper: Vec::new() }, 0, c),
            '½' | '⅓' | '⅔' | '¼' | '¾' => {
                let (num, den) = match c {
                    '½' => ('1', '2'),
                    '⅓' => ('1', '3'),
                    '⅔' => ('2', '3'),
                    '¼' => ('1', '4'),
                    _ => ('3', '4'),
                };
                self.insert(Node::Frac { num: vec![Node::Char(num)], den: vec![Node::Char(den)] });
            }
            c if Self::small_digit(c).is_some() => {
                let (digit, up) = Self::small_digit(c).unwrap();
                let depth = self.cursor.path.len();
                if self.previous().is_some_and(Self::attachable) {
                    self.script(up);
                }
                self.insert(Node::Char(digit));
                self.move_out_to(depth);
            }
            c if names::name_of(c).is_some() => self.insert(Node::Symbol(names::name_of(c).unwrap().into())),
            c => self.insert(Node::Char(c)),
        }
    }

    /// The digit a superscript or subscript character shows, and whether it is raised.
    fn small_digit(c: char) -> Option<(char, bool)> {
        if let Some(i) = "⁰¹²³⁴⁵⁶⁷⁸⁹".chars().position(|d| d == c) {
            return Some((char::from(b'0' + i as u8), true));
        }
        "₀₁₂₃₄₅₆₇₈₉".chars().position(|d| d == c).map(|i| (char::from(b'0' + i as u8), false))
    }

    /// `=`, which also completes `<=`, `>=` and `!=`.
    fn equals(&mut self) {
        let symbol = match self.previous() {
            Some(Node::Char('<')) => Some("le"),
            Some(Node::Char('>')) => Some("ge"),
            Some(Node::Char('!')) => Some("ne"),
            _ => None,
        };
        if let Some(name) = symbol {
            let at = self.cursor.offset - 1;
            self.row_mut()[at] = Node::Symbol(name.into());
            return;
        }
        // A sum's index typed in full, `sumk=1`, replaces the `n=` it starts with.
        let in_lower = self.cursor.path.last().is_some_and(|s| {
            s.slot == 0 && matches!(self.owner_at(self.cursor.path.len() - 1), Node::BigOp { .. })
        });
        if self.options.sum_starts_with_n_equals
            && in_lower
            && self.cursor.offset == 3
            && matches!(&self.row()[..], [Node::Char('n'), Node::Char('='), Node::Char(c)] if c.is_alphabetic())
        {
            self.row_mut().drain(..2);
            self.cursor.offset = 1;
        }
        self.insert(Node::Char('='));
    }

    /// `log10(` and `log2(` are the logarithms to those bases, not `log` of a product.
    fn join_log_base(&mut self) {
        let end = self.cursor.offset;
        let row = self.row();
        let is_log = |i: usize| matches!(row.get(i), Some(Node::Func(name)) if name == "log");
        let (start, name) = match &row[..end] {
            [.., Node::Char('2')] if end >= 2 && is_log(end - 2) => (end - 2, "log2"),
            [.., Node::Char('1'), Node::Char('0')] if end >= 3 && is_log(end - 3) => (end - 3, "log10"),
            _ => return,
        };
        self.row_mut().splice(start..end, [Node::Func(name.into())]);
        self.cursor.offset = start + 1;
    }

    /// Insert a structure and enter one of its slots, or type `c` where nesting is too deep.
    fn insert_structure(&mut self, node: Node, slot: usize, c: char) {
        if self.cursor.path.len() >= MAX_DEPTH {
            return self.insert(Node::Char(c));
        }
        self.insert(node);
        self.enter_previous(slot, false);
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

    /// How deep the bracket is whose next item a separator typed now starts: `(sin(x)/x,` goes on
    /// after the fraction, since a bare separator means nothing inside a denominator.
    fn leaves_fraction_before(&self, c: char) -> Option<usize> {
        if !matches!(c, ',' | ';') || !self.options.break_out_of_scripts.contains(c) || self.row().is_empty() {
            return None;
        }
        let mut end = self.cursor.offset == self.row().len();
        let mut left = false;
        for depth in (0..self.cursor.path.len()).rev() {
            let step = self.cursor.path[depth];
            match self.owner_at(depth) {
                Node::Delim { .. } => return left.then_some(depth + 1),
                Node::Frac { .. } if end && step.slot == 1 => left = true,
                Node::Script { .. } if end => {}
                _ => return None,
            }
            let row = row_at(&self.root, &self.cursor.path[..depth]).expect("valid path");
            end = step.node + 1 == row.len();
        }
        None
    }

    /// Digits after a letter make its subscript, unless the letters and digits so far
    /// could still become a word (`log10`) or already are one.
    fn subscript_digit(&mut self, digit: char) -> bool {
        if self.auto_subscript || !self.options.auto_subscript_numerals || self.cursor.path.len() >= MAX_DEPTH {
            return false;
        }
        match self.previous() {
            Some(Node::Char(letter)) if letter.is_alphabetic() => {
                let end = self.cursor.offset;
                let mut start = end;
                let row = self.row();
                while start > 0 && matches!(&row[start - 1], Node::Char(c) if c.is_ascii_alphabetic()) {
                    start -= 1;
                }
                let mut word: String = row[start..end]
                    .iter()
                    .filter_map(|n| if let Node::Char(c) = n { Some(*c) } else { None })
                    .collect();
                if word.len() > 1 && self.typed_word(&word).is_some() {
                    return false;
                }
                word.push(digit);
                if self.options.is_word_prefix(&word) {
                    return false;
                }
            }
            // A Greek letter is a variable too (`theta1`); π is a number, so `pi2` is a product.
            Some(Node::Symbol(name))
                if name != "pi" && names::glyph(name).is_some_and(|g| g.chars().all(char::is_alphabetic)) => {}
            _ => return false,
        }
        // Between a letter and its script, the digit joins that script.
        let at = self.cursor.offset;
        if let Some(Node::Script { sub, .. }) = self.row_mut().get_mut(at) {
            sub.get_or_insert_with(Vec::new).insert(0, Node::Char(digit));
            let slot = self.script_slot(at, false);
            self.cursor.path.push(Step { node: at, slot });
            self.cursor.offset = 1;
        } else {
            self.insert(Node::Script { sup: None, sub: Some(vec![Node::Char(digit)]) });
            self.enter_previous(0, true);
        }
        self.auto_subscript = true;
        true
    }

    fn previous(&self) -> Option<&Node> {
        self.cursor.offset.checked_sub(1).and_then(|i| self.row().get(i))
    }

    pub(crate) fn insert(&mut self, node: Node) {
        let at = self.cursor.offset;
        self.row_mut().insert(at, node);
        self.cursor.offset += 1;
    }

    /// Enter slot `slot` of the node just inserted at `offset - 1`.
    pub(crate) fn enter_previous(&mut self, slot: usize, at_end: bool) {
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
        let mut end = self.cursor.offset;
        let row = self.row();
        let mut start = end;
        // Far enough back for any word; a run longer than that is not read afresh every time.
        let far = end.saturating_sub(4 * self.options.longest_word());
        while start > far {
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
        // `psin` and `xint` pass through ψ and ξ on the way to a word that starts inside them.
        if start > 0
            && let Node::Symbol(name) = &row[start - 1]
            && matches!(name.as_str(), "psi" | "xi")
        {
            let (letters, _) = Self::letters_of(&row[start - 1..end]);
            if ["sin", "int", "infinity"].iter().any(|w| {
                letters.ends_with(w) && letters.len() - w.len() < name.len() && self.typed_word(w).is_some()
            }) {
                start -= 1;
            }
        }
        let (mut letters, mut words) = Self::letters_of(&row[start..end]);
        // A letter typed into the middle of a word (`sn` to `sin`) completes it.
        let after = row[end..].iter().take_while(|n| matches!(n, Node::Char(c) if c.is_ascii_alphabetic())).count();
        if after > 0 {
            let (whole, _) = Self::letters_of(&row[start..end + after]);
            if self.typed_word(&whole).is_some() {
                letters = whole;
                end += after;
            }
        }
        for word in ["nthroot", "sqrt", "cbrt", "sum", "prod", "int"] {
            let from = letters.len().wrapping_sub(word.len());
            if self.options.auto_commands.contains(word)
                && letters.ends_with(word)
                // `sint` is sin t: the shortcut may not take letters of a name already formed.
                && !words.iter().any(|w| w.start < from && from < w.end)
                && self.cursor.path.len() < MAX_DEPTH
                && let Some(Typed::Structure(node, slot)) = self.typed_word(word)
            {
                let mut replacement = self.segment(&letters[..from]);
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
        let mut replacement = self.segment(&letters);
        // `absin` is a b sin, not abs followed by loose letters.
        if let Some(split) = self.late_word(&letters, &replacement) {
            replacement = split;
        } else if let Some(broken) = words.iter().rposition(|w| Self::splits(&replacement, w)) {
            // A name put there whole keeps its letters: read only what follows it.
            let from = words[broken].end;
            letters.drain(..from);
            let mut at = 0;
            while at < from {
                at += match &self.row()[start] {
                    Node::Func(name) => name.len(),
                    _ => 1,
                };
                start += 1;
            }
            words.clear();
            replacement = self.segment(&letters);
        }
        if self.row()[start..end] != replacement[..] {
            let count = replacement.len();
            self.row_mut().splice(start..end, replacement);
            self.cursor.offset = start + count;
        }
    }

    /// The letters a run of nodes was typed from, and where the names in it lie among them.
    fn letters_of(nodes: &[Node]) -> (String, Vec<std::ops::Range<usize>>) {
        let mut letters = String::new();
        let mut words = Vec::new();
        for node in nodes {
            match node {
                Node::Char(c) => letters.push(*c),
                Node::Symbol(name) => letters.push_str(name),
                Node::Func(name) => {
                    words.push(letters.len()..letters.len() + name.len());
                    letters.push_str(name);
                }
                _ => {}
            }
        }
        (letters, words)
    }

    /// Whether reading a run as `nodes` cuts through the letters at `word`.
    fn splits(nodes: &[Node], word: &std::ops::Range<usize>) -> bool {
        let mut at = 0;
        nodes.iter().any(|node| {
            at += match node {
                Node::Symbol(name) | Node::Func(name) => name.len(),
                _ => 1,
            };
            word.start < at && at < word.end
        })
    }

    /// `letters` read so that they end in a word, when `read` ends in letters left over from an
    /// earlier name, ψ or ξ that overlaps it (`abs`, i, n).
    fn late_word(&self, letters: &str, read: &[Node]) -> Option<Vec<Node>> {
        if !matches!(read.last(), Some(Node::Char(_))) || self.options.is_word_prefix(letters) {
            return None;
        }
        let mut at = 0;
        let mut last = 0..0;
        for node in read {
            let len = match node {
                Node::Func(name) | Node::Symbol(name) => name.len(),
                _ => 1,
            };
            if matches!(node, Node::Func(_)) || matches!(node, Node::Symbol(s) if matches!(s.as_str(), "psi" | "xi")) {
                last = at..at + len;
            }
            at += len;
        }
        let (from, word) = (last.start + 1..last.end)
            .filter(|&i| letters.len() - i > 2)
            .find_map(|i| Some((i, self.word_node(letters.get(i..)?)?)))?;
        let mut nodes = self.segment(&letters[..from]);
        nodes.push(word);
        Some(nodes)
    }

    /// Letters brought together by a deletion that now spell exactly one word become it.
    fn join_word(&mut self) {
        let row = self.row();
        let letter = |n: &Node| matches!(n, Node::Char(c) if c.is_ascii_alphabetic());
        let at = self.cursor.offset;
        let start = at - row[..at].iter().rev().take_while(|n| letter(n)).count();
        let end = at + row[at..].iter().take_while(|n| letter(n)).count();
        if start == at || end == at || (start > 0 && matches!(row[start - 1], Node::Char('.'))) {
            return;
        }
        let (word, _) = Self::letters_of(&row[start..end]);
        if let Some(node) = self.word_node(&word) {
            self.row_mut().splice(start..end, [node]);
            self.cursor.offset = start + 1;
        }
    }

    /// Whether `node` is something a script can attach to.
    fn attachable(node: &Node) -> bool {
        node.is_operand() || matches!(node, Node::Func(_) | Node::BigOp { .. } | Node::Char(')' | ']' | '}'))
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
                self.cursor.offset = self.row().len();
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

    /// Drop the spaces before the caret when an operand comes before them: `x / 2` and `x ^2`
    /// mean the same as without the blanks.
    fn skip_spaces_to_operand(&mut self) {
        let end = self.cursor.offset;
        let row = self.row();
        let start = end - row[..end].iter().rev().take_while(|n| matches!(n, Node::Space(_))).count();
        let operand = start > 0
            && (row[start - 1].is_operand()
                || matches!(row[start - 1], Node::Char(')' | ']' | '}'))
                || Self::ends_in_postfix(&row[..start]));
        if operand && start < end {
            self.row_mut().drain(start..end);
            self.cursor.offset = start;
        }
    }

    fn script(&mut self, up: bool) {
        // `sum_`: the limit is about to be typed in full, so the `n=` it starts with goes.
        if !up
            && self.options.sum_starts_with_n_equals
            && self.cursor.offset == 2
            && self.row()[..] == [Node::Char('n'), Node::Char('=')]
            && self.cursor.path.last().is_some_and(|s| s.slot == 0)
            && matches!(self.owner_at(self.cursor.path.len() - 1), Node::BigOp { .. })
        {
            self.row_mut().clear();
            self.cursor.offset = 0;
            return;
        }
        if self.switch_script_slot(up) {
            return;
        }
        self.skip_spaces_to_operand();
        if self.cursor.path.len() >= MAX_DEPTH {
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
            self.enter_previous(usize::from(up), true);
            return;
        }
        // Between a base and its script: the other half of that script, or the one there.
        let at = self.cursor.offset;
        if at > 0
            && let Some(Node::Script { sup, sub }) = self.row_mut().get_mut(at)
        {
            (if up { sup } else { sub }).get_or_insert_with(Vec::new);
            let slot = self.script_slot(at, up);
            self.cursor.path.push(Step { node: at, slot });
            self.cursor.offset = 0;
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
        self.skip_spaces_to_operand();
        // The numerator is the run of operands before the caret.
        let end = self.cursor.offset;
        let mut start = end;
        {
            let row = self.row();
            loop {
                while start > 0 && (row[start - 1].is_operand() || Self::ends_in_postfix(&row[..start])) {
                    // The dots of a range (`[1...n/2]`) end the operand.
                    let dots = row[..start].iter().rev().take_while(|n| matches!(n, Node::Char('.'))).count();
                    if dots > 1 {
                        break;
                    }
                    start -= 1;
                }
                // Loose brackets are one operand with what they hold.
                if start > 0
                    && let Some(open) = Self::loose_open(&row[..start])
                {
                    start = open;
                    continue;
                }
                // A function applied to a bracket is one operand: `sin(x)/2` divides `sin(x)`.
                let applied = start > 0
                    && matches!(row[start - 1], Node::Func(_))
                    && matches!(row.get(start), Some(Node::Delim { .. } | Node::Script { .. } | Node::Char('\'' | '(')));
                if !applied {
                    break;
                }
                start -= 1;
            }
        }
        self.divide(start, end);
    }

    /// Put the nodes from `start` to `end` over an empty denominator, and enter the first blank.
    fn divide(&mut self, start: usize, end: usize) {
        if self.cursor.path.len() + 1 + Self::depth(&self.row()[start..end]) > MAX_DEPTH {
            return self.insert(Node::Char('/'));
        }
        let num: Row = self.row_mut().drain(start..end).collect();
        self.cursor.offset = start;
        let slot = usize::from(!num.is_empty());
        self.insert(Node::Frac { num, den: Vec::new() });
        self.enter_previous(slot, false);
    }

    /// Where the loose bracket closed by the last of `nodes` was opened.
    fn loose_open(nodes: &[Node]) -> Option<usize> {
        if !matches!(nodes.last(), Some(Node::Char(')' | ']'))) {
            return None;
        }
        let mut depth = 0;
        for (i, node) in nodes.iter().enumerate().rev() {
            match node {
                Node::Char(')' | ']') => depth += 1,
                Node::Char('(' | '[') => {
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

    /// How many structures deep `nodes` go.
    fn depth(nodes: &[Node]) -> usize {
        nodes
            .iter()
            .filter(|n| n.slot_count() > 0)
            .map(|n| 1 + (0..n.slot_count()).filter_map(|i| n.slot(i)).map(|r| Self::depth(r)).max().unwrap_or(0))
            .max()
            .unwrap_or(0)
    }

    /// The selection widened so that it never starts with a script cut off from its base.
    fn whole_selection(&self) -> Option<Selection> {
        let mut selection = self.selection()?;
        let row = row_at(&self.root, &selection.path)?;
        while selection.start > 0 && matches!(row[selection.start], Node::Script { .. }) {
            selection.start -= 1;
        }
        Some(selection)
    }

    /// `/` typed over a selection divides it.
    fn divide_selection(&mut self) {
        let Some(Selection { path, start, end }) = self.whole_selection() else {
            return;
        };
        self.cursor = Cursor { path, offset: end };
        self.anchor = None;
        self.divide(start, end);
    }

    /// `^` or `_` typed over a selection applies to all of it, in brackets unless it is one
    /// thing already.
    fn script_selection(&mut self, up: bool) {
        let Some(selection) = self.whole_selection() else {
            return;
        };
        let row = row_at(&self.root, &selection.path).expect("valid path");
        let nodes = &row[selection.start..selection.end];
        let one = match nodes {
            [Node::Frac { .. } | Node::Script { .. }] => false,
            [node] => Self::attachable(node),
            _ => nodes.iter().all(|n| matches!(n, Node::Char(c) if c.is_ascii_digit() || *c == '.')),
        };
        if one {
            self.cursor = Cursor { path: selection.path, offset: selection.end };
            self.anchor = None;
            self.auto_subscript = false;
        } else {
            self.wrap_selection('(');
        }
        self.script(up);
    }

    fn open_delim(&mut self, open: char, close: char) {
        if self.cursor.path.len() >= MAX_DEPTH {
            return self.insert(Node::Char(open));
        }
        // A closing bracket already waiting further along is this one's.
        let at = self.cursor.offset;
        if open != '|'
            && let Some(end) = self.loose_close(at)
        {
            let row = self.row_mut();
            let mut body: Row = row.drain(at..=end).collect();
            let close = match body.pop() {
                Some(Node::Char(c)) => c,
                _ => close,
            };
            row.insert(at, Node::Delim { open, close, body });
            self.cursor.offset += 1;
            self.enter_previous(0, false);
            return;
        }
        self.insert(Node::Delim { open, close, body: Vec::new() });
        self.opened = (open != '|').then(|| (self.cursor.path.clone(), at));
        self.enter_previous(0, false);
    }

    /// The first closing bracket character at or after `from` that nothing in the row opens.
    fn loose_close(&self, from: usize) -> Option<usize> {
        if Self::depth(&self.row()[from..]) + self.cursor.path.len() >= MAX_DEPTH {
            return None;
        }
        let mut depth = 0;
        for (i, node) in self.row().iter().enumerate().skip(from) {
            match node {
                Node::Char('(' | '[' | '{') => depth += 1,
                Node::Char(')' | ']' | '}') if depth == 0 => return Some(i),
                Node::Char(')' | ']' | '}') => depth -= 1,
                _ => {}
            }
        }
        None
    }

    /// A closing bracket with no pair around the caret: if the pair opened last is still empty
    /// earlier in this row (`(` typed in front of `x+1`), it takes in everything up to here.
    fn close_opened(&mut self, close: char) -> bool {
        let Some((path, node)) = self.opened.take() else {
            return false;
        };
        let end = self.cursor.offset;
        if path != self.cursor.path || node + 1 >= end {
            return false;
        }
        let fits = matches!(&self.row()[node], Node::Delim { open, body, .. }
            if body.is_empty() && matches!((open, close), ('(' | '[', ')' | ']') | ('{', '}')));
        if !fits || Self::depth(&self.row()[node + 1..end]) + path.len() >= MAX_DEPTH {
            return false;
        }
        let inside: Row = self.row_mut().drain(node + 1..end).collect();
        if let Node::Delim { close: end, body, .. } = &mut self.row_mut()[node] {
            *end = close;
            *body = inside;
        }
        self.cursor.offset = node + 1;
        true
    }

    /// Put the selection inside a new bracket pair, leaving the caret after it.
    fn wrap_selection(&mut self, bracket: char) {
        let Some(selection) = self.whole_selection() else {
            return;
        };
        let (open, close) = match bracket {
            '(' | ')' => ('(', ')'),
            '[' | ']' => ('[', ']'),
            '{' | '}' => ('{', '}'),
            c => (c, c),
        };
        let row = row_at(&self.root, &selection.path).expect("valid path");
        if selection.path.len() + 1 + Self::depth(&row[selection.start..selection.end]) > MAX_DEPTH {
            return;
        }
        let body: Row = row_at_mut(&mut self.root, &selection.path)
            .expect("valid path")
            .splice(selection.start..selection.end, [Node::Delim { open, close, body: Vec::new() }])
            .collect();
        if let Node::Delim { body: inner, .. } = &mut row_at_mut(&mut self.root, &selection.path).expect("valid path")[selection.start] {
            *inner = body;
        }
        self.cursor = Cursor { path: selection.path, offset: selection.start + 1 };
        self.anchor = None;
        self.auto_subscript = false;
    }

    fn bar(&mut self) {
        // A bar closes an absolute value the caret is inside, and otherwise opens one. Where
        // nothing before it could be closed it opens another: `||x||`, `|x+|y||`.
        let opens = match self.previous() {
            None => true,
            Some(Node::Char(c)) => matches!(c, '+' | '-' | '=' | '<' | '>' | ',' | ':' | ';' | '(' | '[' | '{'),
            Some(Node::Symbol(name)) => {
                matches!(name.as_str(), "cdot" | "times" | "pm" | "mp" | "div" | "le" | "ge" | "ne" | "approx" | "to" | "sim")
            }
            _ => false,
        };
        if !opens && self.close_delim('|') {
            return;
        }
        self.open_delim('|', '|');
    }

    /// Step out of the nearest enclosing bracket pair closed by `close`. A round or
    /// square closer may also end a pair opened the other way: `[1,2)` is an interval.
    /// What follows the caret inside the pair is left outside it.
    fn close_delim(&mut self, close: char) -> bool {
        let Some(depth) = (0..self.cursor.path.len()).rev().find(|&depth| match self.owner_at(depth) {
            Node::Delim { open: '(' | '[', .. } if matches!(close, ')' | ']') => true,
            Node::Delim { close: c, .. } => *c == close && !matches!(close, ')' | ']'),
            _ => false,
        }) else {
            return false;
        };
        let rest: Row = if depth + 1 == self.cursor.path.len() {
            let at = self.cursor.offset;
            self.row_mut().drain(at..).collect()
        } else {
            Vec::new()
        };
        let step = self.cursor.path[depth];
        self.cursor.path.truncate(depth);
        if let Node::Delim { close: end, .. } = &mut self.row_mut()[step.node] {
            *end = close;
        }
        let after = step.node + 1;
        self.row_mut().splice(after..after, rest);
        self.cursor.offset = after;
        self.opened = None;
        true
    }

    // ---- movement ----

    /// Leave the slot the caret is in, to just after the node that owns it.
    pub fn move_out_of_slot(&mut self) -> bool {
        self.auto_subscript = false;
        self.anchor = None;
        match self.cursor.path.pop() {
            Some(step) => {
                self.cursor.offset = step.node + 1;
                true
            }
            None => false,
        }
    }

    /// Leave slots until only `depth` enclose the caret.
    pub(crate) fn move_out_to(&mut self, depth: usize) {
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

    /// Whether a selection from `anchor` takes in node `node` of the caret's row as a whole: it
    /// began in this row or beyond it, not inside that node.
    fn jumps_over(&self, anchor: &Cursor, node: usize) -> bool {
        anchor.path.starts_with(&self.cursor.path) && anchor.path.get(self.cursor.path.len()).is_none_or(|s| s.node != node)
    }

    /// Extend the selection one step; returns false at the edge of the document.
    pub fn select_right(&mut self) -> bool {
        self.auto_subscript = false;
        let anchor = self.anchor.clone().unwrap_or_else(|| self.cursor.clone());
        // Over a structure whole: a selection that starts outside it cannot end inside it.
        let moved = if self.row().get(self.cursor.offset).is_some() && self.jumps_over(&anchor, self.cursor.offset) {
            self.cursor.offset += 1;
            true
        } else {
            self.step_right()
        };
        self.anchor = Some(anchor);
        moved
    }

    pub fn select_left(&mut self) -> bool {
        self.auto_subscript = false;
        let anchor = self.anchor.clone().unwrap_or_else(|| self.cursor.clone());
        // Over a structure whole: a selection that starts outside it cannot end inside it.
        let moved = if self.cursor.offset > 0 && self.jumps_over(&anchor, self.cursor.offset - 1) {
            self.cursor.offset -= 1;
            true
        } else {
            self.step_left()
        };
        self.anchor = Some(anchor);
        moved
    }

    /// The slots of a node in the order the arrows and Tab visit them: as numbered, but a
    /// subscript before its superscript, so that leaving an exponent leaves the script.
    fn visit_order(node: &Node) -> &'static [usize] {
        match node {
            Node::Script { sup: Some(_), sub: Some(_) } => &[1, 0],
            node => &[0, 1][..node.slot_count()],
        }
    }

    /// The slot visited after (or before) `slot`, if there is one.
    fn next_slot(node: &Node, slot: usize, forward: bool) -> Option<usize> {
        let order = Self::visit_order(node);
        let at = order.iter().position(|&s| s == slot)?;
        if forward { order.get(at + 1).copied() } else { at.checked_sub(1).map(|i| order[i]) }
    }

    fn step_right(&mut self) -> bool {
        let row = self.row();
        if let Some(node) = row.get(self.cursor.offset) {
            if let Some(&slot) = Self::visit_order(node).first() {
                self.cursor.path.push(Step { node: self.cursor.offset, slot });
                self.cursor.offset = 0;
            } else {
                self.cursor.offset += 1;
            }
            return true;
        }
        // End of a row: the next slot of the owner, or out of it.
        let Some(step) = self.cursor.path.last().copied() else {
            return false;
        };
        let depth = self.cursor.path.len() - 1;
        if let Some(slot) = Self::next_slot(self.owner_at(depth), step.slot, true) {
            self.cursor.path[depth].slot = slot;
            self.cursor.offset = 0;
        } else {
            self.cursor.path.pop();
            self.cursor.offset = step.node + 1;
        }
        true
    }

    fn step_left(&mut self) -> bool {
        if self.cursor.offset > 0 {
            let index = self.cursor.offset - 1;
            if let Some(&slot) = Self::visit_order(&self.row()[index]).last() {
                self.cursor.path.push(Step { node: index, slot });
                self.cursor.offset = self.row().len();
            } else {
                self.cursor.offset = index;
            }
            return true;
        }
        let Some(step) = self.cursor.path.last().copied() else {
            return false;
        };
        let depth = self.cursor.path.len() - 1;
        if let Some(slot) = Self::next_slot(self.owner_at(depth), step.slot, false) {
            self.cursor.path[depth].slot = slot;
            self.cursor.offset = self.row().len();
        } else {
            self.cursor.path.pop();
            self.cursor.offset = step.node;
        }
        true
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
        self.join_scripts(start, true);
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
        self.join_scripts(start, true);
        true
    }

    /// Delete from the caret to the start of its row (⌘⌫); at the start, what Backspace does.
    pub fn delete_to_start(&mut self) -> bool {
        if self.has_selection() || self.cursor.offset == 0 {
            return self.backspace();
        }
        self.anchor = Some(Cursor { path: self.cursor.path.clone(), offset: 0 });
        self.delete_selection()
    }

    /// Delete from the caret to the end of its row (⌘⌦).
    pub fn delete_to_end(&mut self) -> bool {
        let end = self.row().len();
        if self.has_selection() || self.cursor.offset == end {
            return self.delete();
        }
        self.anchor = Some(Cursor { path: self.cursor.path.clone(), offset: end });
        self.delete_selection()
    }

    /// Select the word the caret is in or beside (a double click).
    pub fn select_word(&mut self) {
        self.auto_subscript = false;
        let row = self.row();
        let at = self.cursor.offset;
        let end = if at < row.len() { Self::word_end(row, at) } else { at };
        let start = if end > 0 { Self::word_start(row, end) } else { 0 };
        self.anchor = Some(Cursor { path: self.cursor.path.clone(), offset: start });
        self.cursor.offset = end;
    }

    /// Square the selection or the operand before the caret, in brackets where it needs
    /// them; the caret ends after it. Does nothing without an operand.
    pub fn square(&mut self) {
        if self.has_selection() {
            self.type_char('^');
        } else if matches!(self.previous(), Some(Node::Script { sup: Some(_), .. })) {
            let end = self.cursor.offset;
            let start = end - if end >= 2 { 2 } else { 1 };
            self.anchor = Some(Cursor { path: self.cursor.path.clone(), offset: start });
            self.type_char('^');
        } else {
            self.type_char('^');
        }
        let in_new_sup = self.cursor.path.last().is_some_and(|s| {
            s.slot == 0 && matches!(self.owner_at(self.cursor.path.len() - 1), Node::Script { sup: Some(_), .. })
        }) && self.row().is_empty();
        if in_new_sup {
            self.insert(Node::Char('2'));
            self.move_out_of_slot();
        }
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
                // A lone exponent or subscript: back to the line it stands on.
                Node::Script { sup, .. } if up != sup.is_some() => {
                    let at_start = depth == self.cursor.path.len() && self.cursor.offset == 0 && !self.row().is_empty();
                    self.cursor.path.truncate(depth - 1);
                    self.cursor.offset = step.node + usize::from(!at_start);
                    return true;
                }
                _ => None,
            };
            if let Some(slot) = target {
                // From deeper inside, the place in this row is beside the structure left.
                let keep = self.cursor.path.get(depth).map_or(self.cursor.offset, |s| s.node + 1);
                self.cursor.path.truncate(depth);
                self.cursor.path[depth - 1].slot = slot;
                self.cursor.offset = keep.min(self.row().len());
                return true;
            }
            depth -= 1;
        }
        // Nothing above or below the slots around the caret: into the structure beside it.
        let at = self.cursor.offset;
        for (node, at_end) in [(Some(at), false), (at.checked_sub(1), true)] {
            let Some(node) = node else { continue };
            let slot = match self.row().get(node) {
                Some(Node::Frac { .. }) => usize::from(!up),
                Some(Node::BigOp { .. }) => usize::from(up),
                Some(Node::Script { sup, sub }) if (if up { sup } else { sub }).is_some() => self.script_slot(node, up),
                _ => continue,
            };
            self.cursor.path.push(Step { node, slot });
            self.cursor.offset = if at_end { self.row().len() } else { 0 };
            return true;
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
                for &slot in Editor::visit_order(n) {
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
                Some(at) if at.node == step.node => {
                    let row = row_at(&self.root, &path[..shared]).expect("valid path");
                    let order = Self::visit_order(&row[at.node]);
                    order.iter().position(|&s| s == step.slot) < order.iter().position(|&s| s == at.slot)
                }
                Some(at) => step.node < at.node,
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
        self.auto_subscript = false;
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
        if !self.delete_selection() {
            self.leave_auto_subscript();
        }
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

    /// Two scripts side by side at `at` are one script on the same base. Where both have the
    /// same half, `append` runs the second on from the first (x² and ³ read x²³ as drawn).
    fn join_scripts(&mut self, at: usize, append: bool) {
        let caret = self.cursor.offset;
        let row = self.row_mut();
        let (Some(Node::Script { sup: a, sub: b }), Some(Node::Script { sup: c, sub: d })) =
            (at.checked_sub(1).and_then(|i| row.get(i)), row.get(at))
        else {
            return;
        };
        let overlap = (a.is_some() && c.is_some()) || (b.is_some() && d.is_some());
        if overlap && !append {
            return;
        }
        let Node::Script { sup: c, sub: d } = row.remove(at) else {
            return;
        };
        let mut seam = None;
        if let Node::Script { sup, sub } = &mut row[at - 1] {
            for (half, more, up) in [(sup, c, true), (sub, d, false)] {
                match (half.as_mut(), more) {
                    (Some(half), Some(more)) => {
                        seam = seam.or(Some((up, half.len())));
                        half.extend(more);
                    }
                    (None, more) => *half = more,
                    _ => {}
                }
            }
        }
        if caret > at {
            self.cursor.offset = caret - 1;
        } else if caret == at
            && let Some((up, offset)) = seam
        {
            let slot = self.script_slot(at - 1, up);
            self.cursor.path.push(Step { node: at - 1, slot });
            self.cursor.offset = offset;
        }
    }

    /// Replace the structure around the caret by what its slot `slot` holds, leaving the caret
    /// before (or after) it.
    fn unwrap_owner(&mut self, slot: usize, caret_after: bool) {
        let Some(step) = self.cursor.path.pop() else {
            return;
        };
        self.cursor.offset = step.node;
        self.unwrap_node(slot, caret_after);
    }

    /// The same for the structure just after the caret.
    fn unwrap_node(&mut self, slot: usize, caret_after: bool) {
        let at = self.cursor.offset;
        let mut node = self.row_mut().remove(at);
        let inside = node.slot_mut(slot).map(std::mem::take).unwrap_or_default();
        let count = inside.len();
        self.row_mut().splice(at..at, inside);
        self.cursor.offset = if caret_after { at + count } else { at };
        // Join from the right, so the earlier index stays good; the second may be inside a slot.
        let depth = self.cursor.path.len();
        self.join_scripts(at + count, true);
        if self.cursor.path.len() == depth && count > 0 {
            self.join_scripts(at, true);
        }
    }

    /// Backspace or Delete with the caret in a slot at the edge it deletes over. Takes away the
    /// empty part, or the brackets or root around a full one, and keeps everything else.
    /// Returns false if there is nothing to take and the caret should step out instead.
    fn delete_slot_edge(&mut self, forward: bool) -> bool {
        let Some(step) = self.cursor.path.last().copied() else {
            return false;
        };
        let depth = self.cursor.path.len() - 1;
        let empty = self.row().is_empty();
        let owner = self.owner_at(depth);
        if Self::slots_empty(owner) {
            self.cursor.path.pop();
            self.row_mut().remove(step.node);
            self.cursor.offset = step.node;
            self.join_scripts(step.node, true);
            return true;
        }
        match owner {
            Node::Script { sup: Some(_), sub: Some(_) } if empty => {
                self.cursor.path.pop();
                self.cursor.offset = step.node + 1;
                if let Node::Script { sup, sub } = &mut self.row_mut()[step.node] {
                    *(if step.slot == 0 { sup } else { sub }) = None;
                }
                if forward && step.slot == 1 {
                    // What comes after an empty subscript is the exponent.
                    self.cursor.path.push(Step { node: step.node, slot: 0 });
                    self.cursor.offset = 0;
                }
                true
            }
            Node::Frac { .. } if empty => {
                self.unwrap_owner(1 - step.slot, step.slot == 1);
                true
            }
            Node::Sqrt { index: Some(_), .. } if empty && step.slot == 0 => {
                self.cursor.path.pop();
                if let Node::Sqrt { index, .. } = &mut self.row_mut()[step.node] {
                    *index = None;
                }
                self.cursor = Cursor { path: self.cursor.path.clone(), offset: 0 };
                self.cursor.path.push(Step { node: step.node, slot: 0 });
                true
            }
            // `cbrt` typed by mistake: its 3 came with it.
            Node::Sqrt { index: Some(_), .. } if empty => {
                self.cursor.path.pop();
                self.row_mut().remove(step.node);
                self.cursor.offset = step.node;
                self.join_scripts(step.node, true);
                true
            }
            Node::Delim { .. } | Node::Sqrt { index: None, .. } => {
                self.unwrap_owner(0, forward);
                true
            }
            _ => false,
        }
    }

    /// Delete backwards: a selection, a character, an empty structure whole, or into a full
    /// one. At the start of a bracket pair or a root it takes that away and keeps what is
    /// inside. Returns false when there is nothing before the caret.
    pub fn backspace(&mut self) -> bool {
        let auto = std::mem::take(&mut self.auto_subscript);
        if self.just_converted().is_some()
            && let Some(c) = self.converted.take()
        {
            self.root = c.before;
            self.cursor = c.before_cursor;
            self.anchor = None;
            return true;
        }
        if self.delete_selection() {
            self.join_scripts(self.cursor.offset, true);
            return true;
        }
        if self.cursor.offset == 0 {
            return self.delete_slot_edge(false) || self.step_left();
        }
        let index = self.cursor.offset - 1;
        let node = &self.row()[index];
        if let Node::Func(name) = node
            && self.options.auto_operator_names.contains(name)
        {
            // A name goes a letter at a time, as it was typed; what is left may be a name too.
            let letters = name[..name.len() - 1].to_string();
            let left = self.segment(&letters);
            let count = left.len();
            self.row_mut().splice(index..=index, left);
            self.cursor.offset = index + count;
            return true;
        }
        if node.slot_count() > 0 && !Self::slots_empty(node) {
            // Step into the structure first; a second backspace deletes inside it.
            return self.step_left();
        }
        self.row_mut().remove(index);
        self.cursor.offset = index;
        if auto && self.row().is_empty() {
            // The subscript of `x1` came with its digit and goes with it.
            return self.delete_slot_edge(false);
        }
        self.auto_subscript = auto;
        self.join_word();
        self.join_scripts(self.cursor.offset, true);
        true
    }

    /// Delete forwards, the mirror of [`Editor::backspace`]; just before a bracket pair it
    /// takes the brackets away and keeps what is inside.
    pub fn delete(&mut self) -> bool {
        self.auto_subscript = false;
        if self.delete_selection() {
            self.join_scripts(self.cursor.offset, true);
            return true;
        }
        let index = self.cursor.offset;
        let Some(node) = self.row().get(index) else {
            return self.delete_slot_edge(true) || self.step_right();
        };
        if node.slot_count() == 0 || Self::slots_empty(node) {
            self.row_mut().remove(index);
            self.join_word();
            self.join_scripts(self.cursor.offset, true);
        } else if matches!(node, Node::Delim { .. }) {
            self.unwrap_node(0, false);
        } else {
            self.step_right();
        }
        true
    }
}
