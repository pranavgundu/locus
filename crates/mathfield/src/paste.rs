//! Pasted text: LaTeX as it is, anything else typed with one-term scripts and denominators.
use crate::editor::Editor;
use crate::model::{BigKind, MAX_DEPTH, Node, Step};
use crate::names;

/// Inverse functions that typing splits (`a` times `sin`) but pasted code means whole.
const INVERSES: &[&str] = &[
    "asin", "acos", "atan", "acsc", "asec", "acot", "asinh", "acosh", "atanh", "acsch", "asech", "acoth",
];

/// Words that open a structure wherever they are typed, even inside a longer word.
const STRUCTURES: &[&str] = &["nthroot", "sqrt", "cbrt", "sum", "prod", "int"];

/// A run of letters longer than this holds no word worth looking for (and reading one
/// afresh after every letter takes quadratic time).
const LONGEST_RUN: usize = 48;

const RAISED: &str = "⁰¹²³⁴⁵⁶⁷⁸⁹⁺⁻⁼⁽⁾ⁿⁱˣʸ";
const RAISED_PLAIN: &str = "0123456789+-=()nixy";
const LOWERED: &str = "₀₁₂₃₄₅₆₇₈₉₊₋₌₍₎ₐₑₒₓₕₖₗₘₙₚₛₜᵢⱼᵣᵤᵥ";
const LOWERED_PLAIN: &str = "0123456789+-=()aeoxhklmnpstijruv";

fn from_table(c: char, table: &str, plain: &str) -> Option<char> {
    table.chars().position(|t| t == c).and_then(|i| plain.chars().nth(i))
}

/// `½` and its like as numerator and denominator.
fn vulgar(c: char) -> Option<(char, char)> {
    Some(match c {
        '½' => ('1', '2'),
        '⅓' => ('1', '3'),
        '⅔' => ('2', '3'),
        '¼' => ('1', '4'),
        '¾' => ('3', '4'),
        '⅕' => ('1', '5'),
        '⅖' => ('2', '5'),
        '⅗' => ('3', '5'),
        '⅘' => ('4', '5'),
        '⅙' => ('1', '6'),
        '⅚' => ('5', '6'),
        '⅛' => ('1', '8'),
        '⅜' => ('3', '8'),
        '⅝' => ('5', '8'),
        '⅞' => ('7', '8'),
        _ => return None,
    })
}

fn big_kind(word: &str) -> Option<BigKind> {
    Some(match word {
        "sum" | "∑" => BigKind::Sum,
        "prod" | "∏" => BigKind::Prod,
        "int" | "∫" => BigKind::Int,
        _ => return None,
    })
}

/// A letter outside ASCII, or another symbol that stands for a value.
fn is_symbol_operand(c: char) -> bool {
    !c.is_ascii() && (c.is_alphabetic() || matches!(c, '∞' | '°' | '∅') || vulgar(c).is_some())
}

fn is_digit_at(chars: &[char], at: usize) -> bool {
    chars.get(at).is_some_and(char::is_ascii_digit)
}

/// Where the number at `at` ends, with an exponent if it has one (`6.02e23`, `1E-3`); `at`
/// itself if there is none.
fn number_end(chars: &[char], at: usize) -> usize {
    let mut i = at;
    while is_digit_at(chars, i) || (chars.get(i) == Some(&'.') && is_digit_at(chars, i + 1)) {
        i += 1;
    }
    exponent_end(chars, i).filter(|_| i > at).unwrap_or(i)
}

/// The end of `e23`, `E-3` at `at`.
fn exponent_end(chars: &[char], at: usize) -> Option<usize> {
    if !matches!(chars.get(at), Some('e' | 'E')) {
        return None;
    }
    let digits = at + 1 + usize::from(matches!(chars.get(at + 1), Some('+' | '-')));
    let mut end = digits;
    while is_digit_at(chars, end) {
        end += 1;
    }
    (end > digits).then_some(end)
}

/// The index of the bracket closing the one at `open`.
fn matching(chars: &[char], open: usize) -> Option<usize> {
    let mut depth = 0;
    for (i, c) in chars.iter().enumerate().skip(open) {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => {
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

/// The end of the group opened at `open`; one never closed runs to the end of the text.
fn group_end(chars: &[char], open: usize) -> usize {
    matching(chars, open).map_or(chars.len(), |close| close + 1)
}

/// The contents of a group without its outer round brackets, if they are one pair.
fn unbracketed(term: &[char]) -> &[char] {
    if term.first() != Some(&'(') {
        return term;
    }
    match matching(term, 0) {
        None => &term[1..],
        Some(close) if close == term.len() - 1 => &term[1..close],
        Some(_) => term,
    }
}

/// The arguments of a call, split at its own commas.
fn arguments(inner: &[char]) -> Vec<&[char]> {
    let (mut depth, mut from, mut out) = (0, 0, Vec::new());
    for (i, c) in inner.iter().enumerate() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => {
                out.push(&inner[from..i]);
                from = i + 1;
            }
            _ => {}
        }
    }
    out.push(&inner[from..]);
    out
}

/// The text inside one pair of LaTeX maths delimiters around the whole of it.
fn unwrapped(text: &str) -> &str {
    // A copied `\\ ` at the end is a space of the document's own; its blank is not trimmed.
    let end = text.trim_end().len();
    let kept = end + usize::from(text[..end].ends_with('\\') && text[end..].starts_with(' '));
    let text = text[..kept].trim_start();
    for (open, close) in [("$$", "$$"), ("\\[", "\\]"), ("\\(", "\\)"), ("$", "$")] {
        if let Some(inner) = text.strip_prefix(open).and_then(|t| t.strip_suffix(close))
            && !inner.contains(open)
            && !inner.contains(close)
        {
            return inner.trim();
        }
    }
    text
}

/// Plain text in the characters the typing rules know: raised and lowered characters as `^(…)`
/// and `_(…)`, look-alikes as what they stand for, `**` and `==` as mathematics writes them,
/// blanks as one space, and none around `^`, `_` and `/`.
fn normalised(text: &str) -> Vec<char> {
    let mut out: Vec<char> = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let script = [('^', RAISED, RAISED_PLAIN), ('_', LOWERED, LOWERED_PLAIN)]
            .into_iter()
            .find(|(_, table, _)| table.contains(c));
        if let Some((mark, table, plain)) = script {
            while out.last() == Some(&' ') {
                out.pop();
            }
            out.extend([mark, '(']);
            out.extend(from_table(c, table, plain));
            while let Some(next) = chars.peek().and_then(|&c| from_table(c, table, plain)) {
                out.push(next);
                chars.next();
            }
            out.push(')');
            continue;
        }
        let Some(c) = names::plain(c) else {
            continue;
        };
        let c = if c.is_whitespace() { ' ' } else { c };
        match (c, out.last()) {
            (' ', None | Some(' ' | '^' | '_' | '/')) | ('=', Some('=')) => {}
            ('*', Some('*')) => {
                out.pop();
                while out.last() == Some(&' ') {
                    out.pop();
                }
                out.push('^');
            }
            ('^' | '_' | '/', Some(' ')) => {
                out.pop();
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    while out.last() == Some(&' ') {
        out.pop();
    }
    out
}

/// LaTeX with its longer runs of digits after `^` and `_` in braces: text that mixes the two
/// (`2^10\cdot3`) means the whole number, where TeX would take one digit.
fn with_braced_digits(source: &str) -> String {
    let chars: Vec<char> = source.chars().filter(|&c| names::plain(c).is_some()).collect();
    let mut out = String::with_capacity(source.len());
    let mut i = 0;
    while i < chars.len() {
        out.push(chars[i]);
        i += 1;
        if matches!(chars[i - 1], '^' | '_') && !(i > 1 && chars[i - 2] == '\\') {
            let end = (i..chars.len()).find(|&j| !chars[j].is_ascii_digit()).unwrap_or(chars.len());
            if end > i + 1 {
                out.push('{');
                out.extend(&chars[i..end]);
                out.push('}');
                i = end;
            }
        }
    }
    out
}

impl Editor {
    /// Replace the selection (if any) with pasted text.
    pub fn paste(&mut self, source: &str) {
        let source = unwrapped(source);
        if self.has_selection() {
            self.delete_selection();
            self.auto_subscript = false;
        }
        self.anchor = None;
        if Self::looks_like_latex(source) {
            self.leave_script_for(source);
            self.write(&with_braced_digits(source));
            return;
        }
        let text = normalised(source);
        let limits = self.paste_limits(&text);
        self.type_pasted(&text[limits..]);
    }

    /// LaTeX pasted at the end of an automatic subscript, or starting with a sign at the end of
    /// a script, goes after it, as the same text typed would.
    fn leave_script_for(&mut self, source: &str) {
        if std::mem::take(&mut self.auto_subscript) {
            if !source.starts_with(|c: char| c.is_ascii_digit()) {
                self.move_out_of_slot();
            }
            return;
        }
        let breaks = &self.options.break_out_of_scripts;
        let command: Option<String> = source
            .strip_prefix('\\')
            .map(|rest| rest.chars().take_while(char::is_ascii_alphabetic).collect());
        let leaves = match command.as_deref() {
            Some(name) => !breaks.is_empty() && matches!(name, "cdot" | "times" | "le" | "leq" | "ge" | "geq" | "ne" | "neq" | "sim" | "pm"),
            None => source.starts_with(|c| breaks.contains(c)),
        };
        if leaves
            && !self.row().is_empty()
            && self.cursor.offset == self.row().len()
            && let Some(depth) = self.cursor.path.len().checked_sub(1)
            && matches!(self.owner_at(depth), Node::Script { .. })
        {
            self.move_out_of_slot();
        }
    }

    /// `_0^1` pasted into a limit of an operator fills both limits; returns the text used.
    fn paste_limits(&mut self, chars: &[char]) -> usize {
        let Some(depth) = self.cursor.path.len().checked_sub(1) else {
            return 0;
        };
        // In a limit with something in it already, a mark is a script on that.
        let fresh = matches!(&self.row()[..], [] | [_, Node::Char('=')]) && self.cursor.offset == self.row().len();
        if !fresh || !matches!(self.owner_at(depth), Node::BigOp { .. }) {
            return 0;
        }
        let (limits, end) = Self::limits(chars, 0);
        if end > 0 {
            self.fill_limits(limits);
            self.move_out_to(depth);
        }
        end
    }

    /// Type pasted text. Calls that are structures (`sqrt(x)`, `int_0^1`) are built directly, since
    /// their letters would join the ones before the caret.
    fn type_pasted(&mut self, chars: &[char]) {
        let mut i = 0;
        while i < chars.len() {
            let c = chars[i];
            // The subscript of `x1` ends where the digits do, before what follows looks at the caret.
            if self.auto_subscript && !c.is_ascii_digit() {
                self.move_out_of_slot();
            }
            let after = |offset: usize| i.checked_sub(offset).map(|j| chars[j]);
            let in_name = after(1).is_some_and(|c| c.is_ascii_alphanumeric() || c == '.');
            if !in_name
                && let end = number_end(chars, i)
                && end > i
                && chars[i..end].iter().any(|c| matches!(c, 'e' | 'E'))
            {
                self.insert_letters(&chars[i..end]);
                i = end;
                continue;
            }
            if c.is_ascii_alphabetic() && !after(1).is_some_and(|c| c.is_ascii_alphabetic()) {
                // Letters after a dot name a property (`L.mean`), unless the dot ends a number.
                let property = after(1) == Some('.') && !after(2).is_some_and(|c| c.is_ascii_digit());
                if !property {
                    i = self.type_run(chars, i);
                    continue;
                }
            }
            if matches!(c, '√' | '∛') {
                let end = self.root_end(chars, i + 1);
                i = self.paste_root(if c == '√' { "sqrt" } else { "cbrt" }, chars, i + 1, end);
                continue;
            }
            if let Some(kind) = big_kind(c.encode_utf8(&mut [0; 4])) {
                i = self.paste_big_operator(kind, chars, i + 1);
                continue;
            }
            if let Some((num, den)) = vulgar(c) {
                self.insert(Node::Frac { num: vec![Node::Char(num)], den: vec![Node::Char(den)] });
                i += 1;
                continue;
            }
            i += 1;
            // Past the deepest nesting, brackets are plain characters and marks are dropped.
            if self.cursor.path.len() >= MAX_DEPTH {
                match c {
                    '(' | '[' | '{' | '|' | '/' => {
                        self.insert(Node::Char(c));
                        continue;
                    }
                    '^' | '_' => continue,
                    _ => {}
                }
            }
            // In ASCII an exponent, subscript or denominator is one term (`x^2/3` is x² over
            // 3), where typing would keep extending the slot (`x^{2/3}`). Type the term, then leave.
            let depth = self.cursor.path.len();
            self.type_char(c);
            if matches!(c, '^' | '_' | '/') && self.cursor.path.len() > depth {
                let end = self.term_end(chars, i, c);
                let term = unbracketed(&chars[i..end]);
                if end > i {
                    if c == '/' && self.cursor.path.len() == depth + 1 {
                        // With nothing to divide, the text is still the denominator.
                        self.cursor.path[depth].slot = 1;
                        self.cursor.offset = 0;
                    }
                    // The term is the whole slot: a `+` or `-` in it must not step out.
                    let breaks = std::mem::take(&mut self.options.break_out_of_scripts);
                    self.type_pasted(term);
                    self.options.break_out_of_scripts = breaks;
                    self.move_out_to(depth);
                    i = end;
                }
            }
        }
    }

    /// The run of letters at `at`: a call or structure whole, else typed. Returns where the text goes on.
    fn type_run(&mut self, chars: &[char], at: usize) -> usize {
        let end = (at..chars.len()).find(|&i| !chars[i].is_ascii_alphabetic()).unwrap_or(chars.len());
        let run: String = chars[at..end].iter().collect();
        let commands = &self.options.auto_commands;
        // `int(f,x,0,1)` is the integral itself; `sum(f,n,1,4)` a call the engine reads.
        if run == "int" && commands.contains("int") && chars.get(end) == Some(&'(') && self.cursor.path.len() < MAX_DEPTH {
            let close = group_end(chars, end);
            let args = arguments(unbracketed(&chars[end..close]));
            if let [body, var, limits @ ..] = &args[..]
                && matches!(limits.len(), 0 | 2)
            {
                let depth = self.cursor.path.len();
                if self.enter(Node::BigOp { kind: BigKind::Int, lower: Vec::new(), upper: Vec::new() }, 0) {
                    if let [lower, upper] = limits {
                        self.fill_limits([Some(lower.to_vec()), Some(upper.to_vec())]);
                    }
                    self.move_out_to(depth);
                }
                self.type_pasted(body);
                self.move_out_to(depth);
                self.insert(Node::Char('d'));
                self.type_symbol_name(var);
                return close;
            }
        }
        if let Some(call) = self.pasted_call(chars, at) {
            self.insert(Node::Func(chars[at..call].iter().collect()));
            return call;
        }
        // The operator or root may follow a factor: `xsqrt(2)`.
        let word = STRUCTURES.iter().find(|w| run.ends_with(**w) && commands.contains(**w)).copied();
        if let Some(word) = word
            && !self.options.auto_operator_names.contains(&run)
        {
            let start = end - word.len();
            let factor = start - at;
            match big_kind(word) {
                // Letters before `int` are more likely a word (`point`) than a product.
                Some(kind) if factor <= 1 => {
                    self.insert_letters(&chars[at..start]);
                    return self.paste_big_operator(kind, chars, end);
                }
                None => {
                    if factor > 0 {
                        self.type_run(&chars[at..start], 0);
                    }
                    let term = self.root_end(chars, end);
                    return self.paste_root(word, chars, end, term);
                }
                Some(_) => {}
            }
        }
        if self.options.auto_operator_names.contains(&run) && STRUCTURES.iter().any(|w| run.contains(w)) {
            self.insert(Node::Func(run));
        } else if run.len() > LONGEST_RUN || STRUCTURES.iter().any(|w| run.contains(w) && commands.contains(*w)) {
            // `point` in a sentence: a limit opened inside it would take in the rest of the text.
            self.insert_letters(&chars[at..end]);
        } else {
            for &c in &chars[at..end] {
                self.type_char(c);
            }
        }
        end
    }

    fn insert_letters(&mut self, letters: &[char]) {
        for &c in letters {
            self.insert(Node::Char(c));
        }
    }

    /// The variable after a `d`, whose letters must not join it (`dt`, `d\theta`).
    fn type_symbol_name(&mut self, name: &[char]) {
        let word: String = name.iter().filter(|c| **c != ' ').collect();
        if word.chars().count() > 1 && names::is_symbol(&word) {
            self.insert(Node::Symbol(word));
        } else if let (1, Some(c)) = (word.len(), word.chars().next().filter(char::is_ascii_alphabetic)) {
            self.insert(Node::Char(c));
        } else {
            self.type_pasted(name);
        }
    }

    /// Insert a structure and enter one of its slots; false, with nothing inserted, past the
    /// deepest nesting.
    fn enter(&mut self, node: Node, slot: usize) -> bool {
        if self.cursor.path.len() >= MAX_DEPTH {
            return false;
        }
        self.insert(node);
        self.enter_previous(slot, true);
        true
    }

    /// Where the radicand starting at `at` ends: brackets, or one term.
    fn root_end(&self, chars: &[char], at: usize) -> usize {
        if chars.get(at) == Some(&'(') {
            return group_end(chars, at);
        }
        let start = at + usize::from(chars.get(at) == Some(&' '));
        let end = self.term_end(chars, start, '_');
        if end > start { end } else { at }
    }

    /// The root `word` of the text from `at` to `end`. Returns where the text goes on.
    fn paste_root(&mut self, word: &str, chars: &[char], at: usize, end: usize) -> usize {
        let depth = self.cursor.path.len();
        let mut inner = unbracketed(&chars[at..end]);
        if inner.first() == Some(&' ') {
            inner = &inner[1..];
        }
        let args = arguments(inner);
        let (index, body_slot) = match word {
            "sqrt" => (None, 0),
            "cbrt" => (Some(vec![Node::Char('3')]), 1),
            _ => (Some(Vec::new()), 1),
        };
        let nth = word == "nthroot";
        if !self.enter(Node::Sqrt { index, body: Vec::new() }, if nth { 0 } else { body_slot }) {
            // The name alone; its brackets follow as plain characters.
            self.insert(Node::Func(word.to_string()));
            return at;
        }
        // Nothing follows the word: the caret waits in its first slot, as after typing it.
        if at == chars.len() {
            return end;
        }
        if nth {
            // `nthroot(27,3)`: the radicand, then the index.
            if let [body, index] = &args[..] {
                self.type_pasted(index);
                inner = body;
            }
            self.move_out_to(depth + 1);
            self.cursor.path[depth] = Step { slot: 1, ..self.cursor.path[depth] };
            self.cursor.offset = 0;
        }
        self.type_pasted(inner);
        self.move_out_to(depth);
        end
    }

    /// A name directly before `(` that the typing shortcuts would break up (`intersection`
    /// and `point3` hold `int`, `cross` is also ×, `asin` is also a times sine) or read as
    /// something else (`log10`): where it ends, to be inserted whole.
    fn pasted_call(&self, chars: &[char], at: usize) -> Option<usize> {
        let end = (at..chars.len()).find(|&i| !chars[i].is_ascii_alphanumeric()).unwrap_or(chars.len());
        if chars.get(end) != Some(&'(') {
            return None;
        }
        let name: String = chars[at..end].iter().collect();
        let commands = &self.options.auto_commands;
        let split = ["sum", "prod", "int"].into_iter().any(|w| name.contains(w) && commands.contains(w));
        // A lone letter before an operator is a factor (`xint(…)`), not part of a name.
        let factor = STRUCTURES.iter().any(|w| name.len() == w.len() + 1 && name.ends_with(w));
        ((split && !factor)
            || (name == "cross" && commands.contains("cross"))
            || INVERSES.contains(&name.as_str())
            || matches!(name.as_str(), "log10" | "log2"))
        .then_some(end)
    }

    /// Whether a name is a function, so that brackets after its exponent are its argument.
    fn is_known_function(&self, name: &str) -> bool {
        self.options.auto_operator_names.contains(name)
            || INVERSES.contains(&name)
            || matches!(name, "sqrt" | "cbrt" | "nthroot" | "log" | "log10" | "log2")
    }

    /// Whether the text before the `/` at `slash` is the `d` or `d^2` of a derivative.
    fn is_differential(chars: &[char], slash: usize) -> bool {
        let before = &chars[..slash];
        let d = match before {
            [rest @ .., '^', n] if n.is_ascii_digit() => rest,
            _ => before,
        };
        matches!(d, [.., 'd']) && !(d.len() > 1 && d[d.len() - 2].is_ascii_alphanumeric())
    }

    /// Where the term after `mark` (`^`, `_` or `/`) starting at `at` ends: a bracketed group,
    /// a root, or a run of letters, digits or a number (with a sign first), with its primes, a call's
    /// arguments and factorial marks, then optionally `^` terms (and `_` ones in a denominator).
    fn term_end(&self, chars: &[char], at: usize, mark: char) -> usize {
        let (mut at, mut mark) = (at, mark);
        let mut function_before = false;
        loop {
            let mut i = at + usize::from(chars.get(at) == Some(&'-'));
            while matches!(chars.get(i), Some('√' | '∛')) {
                i += 1;
            }
            let start = i;
            let mut name = false;
            match chars.get(i) {
                Some('(' | '[' | '{') => i = group_end(chars, i),
                Some('|') => i = Self::bar_end(chars, i).unwrap_or(i),
                Some(&c) if is_symbol_operand(c) => i += 1,
                // A number stops at its last digit (`x^2y` is x² times y); a name runs on.
                Some(c) if c.is_ascii_digit() || (*c == '.' && is_digit_at(chars, i + 1)) => i = number_end(chars, i),
                Some(c) if c.is_ascii_alphabetic() => {
                    while i < chars.len() && chars[i].is_ascii_alphanumeric() {
                        i += 1;
                    }
                    name = true;
                }
                _ => {}
            }
            if i == start {
                // Nothing here: the mark before this one ends the term.
                return if mark == '^' && function_before { at - 1 } else { at };
            }
            let word: String = chars[start..i].iter().collect();
            let known = name && self.is_known_function(&word);
            while mark != '_' && name && chars.get(i) == Some(&'\'') {
                i += 1;
            }
            // Only a name is called: `x^2(x+1)` and `x_1(t)` are products. In an exponent it must
            // be a known one, since `p^k(1-p)` is a product too, and `d/dx(y)` applies to y.
            let called = match mark {
                '/' => name && !(word.starts_with('d') && at > 0 && Self::is_differential(chars, at - 1)),
                '^' => known,
                _ => known && matches!(chars.get(at.wrapping_sub(1)), Some('√' | '∛' | ' ')),
            };
            if called && matches!(chars.get(i), Some('(')) {
                i = group_end(chars, i);
            }
            // An element or property of a list belongs to it: `1/L[2]`.
            while mark == '/' && name && chars.get(i) == Some(&'[') {
                i = group_end(chars, i);
            }
            while mark != '_' && chars.get(i) == Some(&'!') && chars.get(i + 1) != Some(&'=') {
                i += 1;
            }
            if mark == '/' && chars.get(i) == Some(&'_') {
                let end = self.term_end(chars, i + 1, '_');
                if end > i + 1 {
                    i = end;
                    if known && chars.get(i) == Some(&'(') {
                        i = group_end(chars, i);
                    }
                }
            }
            if mark != '_' && chars.get(i) == Some(&'^') && self.starts_term(chars, i + 1) {
                // An exponent in a denominator follows the exponent's rule for calls.
                function_before |= known;
                (at, mark) = (i + 1, '^');
                continue;
            }
            // The argument after a function's own exponent: `2/sin^2(x)`.
            if function_before && chars.get(i) == Some(&'(') {
                i = group_end(chars, i);
            }
            return i;
        }
    }

    /// Whether `term_end` would find a term at `at`.
    fn starts_term(&self, chars: &[char], at: usize) -> bool {
        self.term_end(&chars[..chars.len().min(at + 3)], at, '_') > at
    }

    /// The end of the absolute value opened at `open`. A bar after an operator, an opening
    /// bracket or another opening bar opens one more.
    fn bar_end(chars: &[char], open: usize) -> Option<usize> {
        let mut depth = 0;
        let mut opens = true;
        for (i, &c) in chars.iter().enumerate().skip(open) {
            if c == '|' {
                depth += if opens { 1 } else { -1 };
                if depth == 0 {
                    return Some(i + 1);
                }
            } else if c != ' ' {
                opens = "+-*/^=<>,([{".contains(c);
            }
        }
        None
    }

    /// `sum_(k=1)^n`, `prod_1^(2n)` or `int_0^1`, with the text after the word at `at`: the operator
    /// with its limits filled in. Returns where the text goes on.
    fn paste_big_operator(&mut self, kind: BigKind, chars: &[char], at: usize) -> usize {
        let depth = self.cursor.path.len();
        let (limits, end) = Self::limits(chars, at);
        // On its own, the caret waits in its lower limit, as after typing it.
        let alone = at == chars.len();
        let lower = if alone && kind == BigKind::Sum && self.options.sum_starts_with_n_equals {
            vec![Node::Char('n'), Node::Char('=')]
        } else {
            Vec::new()
        };
        if self.enter(Node::BigOp { kind, lower, upper: Vec::new() }, 0) && !alone {
            self.fill_limits(limits);
            self.move_out_to(depth);
        }
        end
    }

    /// The `_` and `^` limits at `at`, in either order, and where the text after them starts.
    fn limits(chars: &[char], at: usize) -> ([Option<Vec<char>>; 2], usize) {
        let mut i = at;
        let mut limits = [None, None];
        while let Some(&mark @ ('_' | '^')) = chars.get(i) {
            let slot = usize::from(mark == '^');
            let Some((text, next)) = Self::limit(chars, i + 1).filter(|_| limits[slot].is_none()) else {
                break;
            };
            limits[slot] = Some(text);
            i = next;
        }
        (limits, i)
    }

    /// Type limits into the operator whose limit the caret is in, leaving the caret in the last.
    fn fill_limits(&mut self, limits: [Option<Vec<char>>; 2]) {
        let depth = self.cursor.path.len();
        for (slot, text) in limits.into_iter().enumerate() {
            let Some(text) = text else {
                continue;
            };
            self.cursor.path[depth - 1].slot = slot;
            self.row_mut().clear();
            self.cursor.offset = 0;
            self.type_pasted(&text);
            self.move_out_to(depth);
        }
    }

    /// A limit after `_` or `^`: a bracketed group (`(k=1)`) or a run of letters, digits and dots.
    fn limit(chars: &[char], at: usize) -> Option<(Vec<char>, usize)> {
        if chars.get(at) == Some(&'(') {
            let end = group_end(chars, at);
            return Some((unbracketed(&chars[at..end]).to_vec(), end));
        }
        let end = (at..chars.len())
            .find(|&i| {
                let c = chars[i];
                !(c.is_ascii_alphanumeric() || c == '.' || is_symbol_operand(c) || (i == at && c == '-'))
            })
            .unwrap_or(chars.len());
        (end > at).then(|| (chars[at..end].to_vec(), end))
    }

    /// A backslash command or a braced script means the text is already LaTeX.
    fn looks_like_latex(source: &str) -> bool {
        source.contains('\\') || source.contains("^{") || source.contains("_{")
    }
}
