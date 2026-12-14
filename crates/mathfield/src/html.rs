//! Rendering: the document as MathML. The browser lays it out (fraction bars, radicals,
//! stretchy brackets, big operators and script placement come from the font's MATH table,
//! the way TeX sets them); this module only chooses elements and the spacing between atoms.
//!
//! Every row is an `mrow.mf-row` carrying `data-path`, its address in the tree (`"3.0/1.1"`:
//! node 3 slot 0, then node 1 slot 1; empty for the root), so a click on the page maps back to
//! a caret position. The row holding the caret carries `data-caret`, the offset; the view
//! draws the caret itself, from measured boxes. A scripted node and its base share one
//! element (`<msup>base sup</msup>`), marked `data-n` with the number of model nodes it
//! stands for; spaces between atoms are `mspace.mf-sp`, which are not nodes.
use crate::editor::{Editor, Selection};
use crate::model::{BigKind, Cursor, Node, Row, Step};
use crate::italic;
use crate::names;

/// `"3.0/1.1"` for a path; the inverse of [`parse_path`].
pub fn format_path(path: &[Step]) -> String {
    path.iter()
        .map(|s| format!("{}.{}", s.node, s.slot))
        .collect::<Vec<_>>()
        .join("/")
}

pub fn parse_path(text: &str) -> Option<Vec<Step>> {
    if text.is_empty() {
        return Some(Vec::new());
    }
    text.split('/')
        .map(|part| {
            let (node, slot) = part.split_once('.')?;
            Some(Step { node: node.parse().ok()?, slot: slot.parse().ok()? })
        })
        .collect()
}

/// How an atom behaves in TeX's inter-atom spacing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Class {
    Ord,
    Op,
    Bin,
    Rel,
    Open,
    Close,
    Punct,
}

fn char_class(c: char) -> Class {
    match c {
        '+' | '-' | '\u{2212}' | '*' => Class::Bin,
        '=' | '<' | '>' | ':' => Class::Rel,
        ',' | ';' => Class::Punct,
        '(' | '[' => Class::Open,
        ')' | ']' => Class::Close,
        _ => Class::Ord,
    }
}

fn node_class(node: &Node) -> Class {
    match node {
        Node::Char(c) => char_class(*c),
        Node::Symbol(name) => match name.as_str() {
            "cdot" | "times" | "div" | "pm" | "mp" | "cup" | "cap" | "circ" => Class::Bin,
            "le" | "ge" | "ne" | "approx" | "to" | "sim" | "in" | "notin" | "subset" | "supset" | "subseteq" | "supseteq" | "equiv" | "cong" | "propto"
            | "perp" | "parallel" => Class::Rel,
            _ => Class::Ord,
        },
        Node::Func(_) | Node::BigOp { .. } => Class::Op,
        _ => Class::Ord,
    }
}

/// TeX's space between two atoms in text style, in thin-space units (1 thin = 3mu,
/// medium = 4mu, thick = 5mu): 0 none, 1 thin, 2 medium, 3 thick.
fn gap(left: Class, right: Class) -> u8 {
    use Class::*;
    match (left, right) {
        (Ord, Op) | (Op, Ord) | (Op, Op) | (Close, Op) => 1,
        (Ord, Bin) | (Bin, Ord) | (Bin, Op) | (Bin, Open) | (Close, Bin) | (Op, Bin) => 2,
        (Ord, Rel) | (Rel, Ord) | (Rel, Op) | (Rel, Open) | (Op, Rel) | (Close, Rel) | (Rel, Close) => 3,
        (Punct, Bin) | (Bin, Close) | (Bin, Punct) | (Bin, Rel) | (Rel, Bin) | (Open, _) | (_, Close) | (_, Punct) => 0,
        (Punct, _) => 1,
        _ => 0,
    }
}


fn is_greek_lower(c: char) -> bool {
    ('\u{3b1}'..='\u{3c9}').contains(&c) || matches!(c, '\u{3d1}' | '\u{3d5}' | '\u{3d6}' | '\u{3f1}' | '\u{3f5}')
}

fn escape(text: &str, out: &mut String) {
    for c in text.chars() {
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            c => out.push(c),
        }
    }
}

/// What a typed character is drawn as: the minus sign, not a hyphen, and the centred asterisk.
fn display_char(c: char) -> char {
    match c {
        '-' => '\u{2212}',
        '*' => '\u{2217}',
        c => c,
    }
}

/// The attributes every operator carries. The renderer does all spacing itself (TeX's table,
/// below), so the browser's own operator dictionary is switched off.
const MO: &str = "lspace=\"0\" rspace=\"0\" stretchy=\"false\"";

/// How tall a row's content stands, which decides how far the brackets around it may grow
/// (TeX sizes them from the content's extent; the browser would otherwise size them from
/// line metrics, and so draw them too big around plain text): 0 a line, 1 a little more (an
/// exponent), 2 a structure the font sets at several lines (fraction, root, big operator).
fn height_class(row: &Row) -> u8 {
    row.iter()
        .enumerate()
        .map(|(i, n)| match n {
            Node::Frac { .. } | Node::BigOp { .. } | Node::Sqrt { .. } => 2,
            Node::Delim { body, .. } => height_class(body),
            Node::Script { sup, sub } => {
                let rows = || sup.iter().chain(sub.iter());
                // An exponent on a bracketed group starts higher than one on a letter.
                let on_group = sup.is_some() && matches!(i.checked_sub(1).and_then(|k| row.get(k)), Some(Node::Delim { .. }));
                if on_group || rows().any(|r| height_class(r) > 0 || r.iter().any(|n| matches!(n, Node::Script { .. }))) { 2 } else { u8::from(sup.is_some()) }
            }
            _ => 0,
        })
        .max()
        .unwrap_or(0)
}

struct Renderer<'a> {
    cursor: Option<&'a Cursor>,
    selection: Option<Selection>,
    /// How many script rows enclose the row being drawn; TeX sets no operator spacing there.
    script: std::cell::Cell<u32>,
    /// Room to leave at the start of the next row drawn: a superscript's offset from an
    /// italic base that also has a subscript.
    lead: std::cell::Cell<f32>,
}

/// TeX sets what follows an italic letter (a script, the next atom) clear of the ink that
/// reaches past the letter's box; the browser does not, so the renderer adds that room.
fn italic_room(node: &Node) -> f32 {
    match node {
        Node::Char(c) if c.is_alphabetic() => italic::correction(*c),
        Node::Symbol(name) => names::glyph(name)
            .and_then(|g| g.chars().next())
            .filter(|c| is_greek_lower(*c))
            .map_or(0.0, italic::correction),
        _ => 0.0,
    }
}

fn room(width: f32) -> String {
    if width < 0.004 { String::new() } else { format!("<mspace class=\"mf-sp mf-ic\" width=\"{width:.4}em\"></mspace>") }
}

impl Renderer<'_> {
    fn caret_in(&self, path: &[Step]) -> Option<usize> {
        self.cursor.filter(|c| c.path == path).map(|c| c.offset)
    }

    /// Whether the caret is in this row or one inside it.
    fn caret_within(&self, path: &[Step]) -> bool {
        self.cursor.is_some_and(|c| c.path.starts_with(path))
    }

    fn selected(&self, path: &[Step], index: usize) -> bool {
        self.selection
            .as_ref()
            .is_some_and(|s| s.path == path && (s.start..s.end).contains(&index))
    }

    fn row(&self, row: &Row, path: &mut Vec<Step>, class: &str, out: &mut String) {
        let in_script = self.script.get() > 0;
        out.push_str(&format!("<mrow class=\"mf-row {class}"));
        if row.is_empty() {
            out.push_str(" mf-empty");
        }
        out.push_str(&format!("\" data-path=\"{}\"", format_path(path)));
        if let Some(at) = self.caret_in(path) {
            out.push_str(&format!(" data-caret=\"{at}\""));
        }
        out.push('>');
        out.push_str(&room(self.lead.replace(0.0)));
        if row.is_empty() {
            out.push_str("<mspace class=\"mf-hole\" width=\"0.5em\" height=\"0.65em\"></mspace>");
        }
        // The atom class before the node being drawn; scripts attach to the node before them.
        let mut previous: Option<Class> = None;
        let mut i = 0;
        while i < row.len() {
            let node = &row[i];
            let mut class = node_class(node);
            // A sign at the start of a group or after an operator or relation is not an infix.
            if class == Class::Bin && matches!(previous, None | Some(Class::Bin | Class::Rel | Class::Open | Class::Punct | Class::Op)) {
                class = Class::Ord;
            }
            // And an infix with nothing to bind on its right is just a mark.
            let binds = match row.get(i + 1) {
                None | Some(Node::Space(_)) => false,
                Some(next) => !matches!(node_class(next), Class::Rel | Class::Close | Class::Punct),
            };
            if class == Class::Bin && !binds {
                class = Class::Ord;
            }
            // A bracket pair stands as an opening atom after an operator name (`sin(x)`).
            let left = if matches!(node, Node::Delim { .. }) && previous == Some(Class::Op) { Class::Open } else { class };
            let spaced = match node {
                Node::Script { .. } | Node::Space(_) => 0,
                // Two bracket groups side by side, one of them stretched, get a thin space (TeX's inner atoms).
                Node::Delim { body, .. }
                    if i > 0 && matches!(&row[i - 1], Node::Delim { body: before, .. } if height_class(body) > 1 || height_class(before) > 1) => 1,
                _ => previous.map_or(0, |p| gap(p, left)),
            };
            if spaced > 0 && !in_script {
                let width = [0.0, 0.1667, 0.2222, 0.2778][spaced as usize];
                out.push_str(&format!("<mspace class=\"mf-sp\" width=\"{width}em\"></mspace>"));
            }
            let used = self.unit(row, i, path, out);
            match node {
                Node::Script { .. } => {}
                Node::Space(_) => previous = None,
                _ => previous = Some(class),
            }
            i += used;
        }
        out.push_str("</mrow>");
    }

    fn slot(&self, node: &Node, index: usize, slot: usize, path: &mut Vec<Step>, class: &str, script: bool, out: &mut String) {
        if let Some(row) = node.slot(slot) {
            if script {
                self.script.set(self.script.get() + 1);
            }
            path.push(Step { node: index, slot });
            self.row(row, path, class, out);
            path.pop();
            if script {
                self.script.set(self.script.get() - 1);
            }
        }
    }

    /// Draw the node at `i` with the scripts and primes that attach to it, as one element.
    /// Returns how many model nodes that covered. Primes (`f'`) are ordinary marks set right
    /// after the letter, inside the base, so a subscript or exponent follows them.
    fn unit(&self, row: &Row, i: usize, path: &mut Vec<Step>, out: &mut String) -> usize {
        let is_prime = |k: usize| matches!(row.get(k), Some(Node::Char('\'')));
        if let Node::Script { sup, sub } = &row[i] {
            // A script with nothing before it: an empty base.
            let tag = match (sup.is_some(), sub.is_some()) {
                (true, true) => "msubsup",
                (true, false) => "msup",
                _ => "msub",
            };
            out.push_str(&format!("<{tag} class=\"mf-group\" data-n=\"1\"><mrow></mrow>"));
            self.scripts(row, i, 0.0, path, out);
            out.push_str(&format!("</{tag}>"));
            return 1;
        }
        let mut next = i + 1;
        while is_prime(next) {
            next += 1;
        }
        let primes_before = next - i - 1;
        let script = match row.get(next) {
            Some(Node::Script { sup, sub }) if sup.is_some() || sub.is_some() => {
                next += 1;
                Some((next - 1, sup.is_some(), sub.is_some()))
            }
            _ => None,
        };
        let mut primes_after = 0;
        if script.map_or(true, |(_, sup, _)| !sup) {
            while is_prime(next) {
                next += 1;
                primes_after += 1;
            }
        }
        let used = next - i;
        let primes = primes_before + primes_after;
        let italic = italic_room(&row[i]);
        if used == 1 {
            self.node(row, i, path, out);
            out.push_str(&room(italic));
            return 1;
        }
        let stacked = matches!(&row[i], Node::Func(name) if matches!(name.as_str(), "lim" | "max" | "min"))
            && matches!(script, Some((_, false, true)));
        let has_sup = script.is_some_and(|(_, sup, _)| sup);
        let has_sub = script.is_some_and(|(_, _, sub)| sub);
        // The base, with the room after an italic letter and then its primes.
        let marks: Vec<bool> = (0..primes)
            .map(|k| self.selected(path, if k < primes_before { i + 1 + k } else { i + 2 + k }))
            .collect();
        let base = |out: &mut String, path: &mut Vec<Step>| {
            self.node(row, i, path, out);
            out.push_str(&room(italic));
            if primes > 0 {
                // Two, three and four primes are single glyphs in the font.
                let glyphs = ["\u{2032}", "\u{2033}", "\u{2034}", "\u{2057}"];
                let text = if primes <= 4 { glyphs[primes - 1].to_string() } else { "\u{2032}".repeat(primes) };
                let mark = if marks.iter().any(|&m| m) { " mf-sel" } else { "" };
                out.push_str(&format!("<mo class=\"mf-prime{mark}\" {MO}>{text}</mo>"));
            }
        };
        let Some((at, _, _)) = script else {
            out.push_str(&format!("<mrow class=\"mf-group\" data-n=\"{used}\">"));
            base(out, path);
            out.push_str("</mrow>");
            return used;
        };
        let tag = if stacked { "munder" } else {
            match (has_sup, has_sub) {
                (true, true) => "msubsup",
                (true, false) => "msup",
                _ => "msub",
            }
        };
        out.push_str(&format!("<{tag} class=\"mf-group\" data-n=\"{used}\">"));
        if stacked {
            let Node::Func(name) = &row[i] else { unreachable!() };
            let mark = if self.selected(path, i) { " mf-sel" } else { "" };
            out.push_str(&format!("<mo class=\"mf-func{mark}\" lspace=\"0\" rspace=\"0\" stretchy=\"false\" movablelimits=\"true\">{name}</mo>"));
        } else if primes > 0 || (has_sup && !has_sub && italic > 0.004) {
            // The room goes inside the base, so the script is set clear of the letter's ink.
            out.push_str("<mrow>");
            base(out, path);
            out.push_str("</mrow>");
        } else {
            self.node(row, i, path, out);
        }
        // With a subscript too, only the superscript is set clear (as in TeX).
        let lead = if has_sup && has_sub && primes == 0 { italic / 0.7 } else { 0.0 };
        self.scripts(row, at, lead, path, out);
        out.push_str(&format!("</{tag}>"));
        used
    }

    /// The script rows of the `Script` node at `at`, as the children `msub`, `msup` or
    /// `msubsup` expect: subscript first.
    fn scripts(&self, row: &Row, at: usize, lead: f32, path: &mut Vec<Step>, out: &mut String) {
        let Node::Script { sup, sub } = &row[at] else { return };
        let marked = self.selected(path, at);
        let sup_slot = 0;
        let sub_slot = usize::from(sup.is_some());
        let class = |base: &str| if marked { format!("{base} mf-sel") } else { base.to_string() };
        if sub.is_some() {
            self.slot(&row[at], at, sub_slot, path, &class("mf-sub"), true, out);
        }
        if sup.is_some() {
            self.lead.set(lead);
            self.slot(&row[at], at, sup_slot, path, &class("mf-sup"), true, out);
        }
    }

    /// One node, as a single element (scripts are handled by [`Renderer::unit`]).
    fn node(&self, row: &Row, index: usize, path: &mut Vec<Step>, out: &mut String) {
        let node = &row[index];
        let mark = if self.selected(path, index) { " mf-sel" } else { "" };
        match node {
            Node::Char(c) => {
                let c = display_char(*c);
                let mut text = String::new();
                escape(&c.to_string(), &mut text);
                if c.is_ascii_digit() || c == '.' {
                    out.push_str(&format!("<mn class=\"mf-num{mark}\">{text}</mn>"));
                } else if c.is_alphabetic() {
                    // Single letters are set in math italic by the browser; capital Greek and
                    // other scripts stay upright.
                    let upright = if c.is_ascii_alphabetic() || is_greek_lower(c) { "" } else { " mathvariant=\"normal\"" };
                    out.push_str(&format!("<mi class=\"mf-var{mark}\"{upright}>{text}</mi>"));
                } else if c == '\'' {
                    out.push_str(&format!("<mo class=\"mf-prime{mark}\" {MO}>\u{2032}</mo>"));
                } else {
                    out.push_str(&format!("<mo class=\"mf-op{mark}\" {MO}>{text}</mo>"));
                }
            }
            Node::Symbol(name) => {
                let glyph = names::glyph(name).unwrap_or("?");
                let mut text = String::new();
                escape(glyph, &mut text);
                if node_class(node) != Class::Ord {
                    out.push_str(&format!("<mo class=\"mf-op{mark}\" {MO}>{text}</mo>"));
                } else if glyph.chars().next().is_some_and(is_greek_lower) {
                    out.push_str(&format!("<mi class=\"mf-var{mark}\">{text}</mi>"));
                } else {
                    out.push_str(&format!("<mi class=\"mf-sym{mark}\" mathvariant=\"normal\">{text}</mi>"));
                }
            }
            Node::Func(name) => {
                if name.contains(' ') {
                    out.push_str(&format!("<mtext class=\"mf-func{mark}\">{}</mtext>", name.replace(' ', "\u{a0}")));
                } else {
                    out.push_str(&format!("<mi class=\"mf-func{mark}\" mathvariant=\"normal\">{name}</mi>"));
                }
            }
            Node::Space(command) => {
                let width = match command.as_str() {
                    "," => "0.1667em",
                    ":" => "0.2222em",
                    ";" => "0.2778em",
                    "!" => "-0.1667em",
                    "quad" => "1em",
                    "qquad" => "2em",
                    _ => "0.3333em",
                };
                if width.starts_with('-') {
                    // The browser ignores a negative width on a space; a negative margin it honours.
                    out.push_str(&format!("<mspace class=\"mf-space{mark}\" width=\"0\" style=\"margin-left:{width}\"></mspace>"));
                } else {
                    out.push_str(&format!("<mspace class=\"mf-space{mark}\" width=\"{width}\"></mspace>"));
                }
            }
            Node::Frac { .. } => {
                out.push_str(&format!("<mfrac class=\"mf-frac{mark}\">"));
                self.slot(node, index, 0, path, "mf-numer", false, out);
                self.slot(node, index, 1, path, "mf-denom", false, out);
                out.push_str("</mfrac>");
            }
            Node::Sqrt { index: has_index, .. } => {
                let radicand = usize::from(has_index.is_some());
                if has_index.is_some() {
                    out.push_str(&format!("<mroot class=\"mf-sqrt{mark}\">"));
                    self.slot(node, index, radicand, path, "mf-radicand", false, out);
                    self.slot(node, index, 0, path, "mf-rindex", true, out);
                    out.push_str("</mroot>");
                } else {
                    out.push_str(&format!("<msqrt class=\"mf-sqrt{mark}\">"));
                    self.slot(node, index, 0, path, "mf-radicand", false, out);
                    out.push_str("</msqrt>");
                }
            }
            Node::Script { .. } => {}
            Node::Delim { open, close, body } => {
                // The fences stretch to the one row between them, and only to it, and only
                // when it is tall.
                // Around a line of text the ordinary glyph; around anything taller the browser
                // stretches the fence to the body. Around a little more (an exponent) TeX's
                // first larger size: the browser ignores a size limit, so the fence is stretched
                // against a strut of exactly that height, in a row of its own.
                let class = height_class(body);
                let fence = |c: char, form: &str| {
                    let stretchy = if class == 0 { "false" } else { "true" };
                    let family = match c {
                        '(' | ')' => "paren",
                        '[' | ']' => "bracket",
                        '{' | '}' => "brace",
                        _ => "bar",
                    };
                    let mo = format!("<mo class=\"mf-fence mf-f-{family}\" form=\"{form}\" fence=\"true\" stretchy=\"{stretchy}\" symmetric=\"true\" lspace=\"0\" rspace=\"0\">{c}</mo>");
                    if class == 1 {
                        format!("<mrow>{mo}<mspace height=\"0.845em\" depth=\"0.345em\"></mspace></mrow>")
                    } else {
                        mo
                    }
                };
                out.push_str(&format!("<mrow class=\"mf-delim{mark}\">{}", fence(*open, "prefix")));
                self.slot(node, index, 0, path, "mf-inner", false, out);
                out.push_str(&fence(*close, "postfix"));
                out.push_str("</mrow>");
            }
            Node::BigOp { kind, lower, upper } => {
                let glyph = kind.glyph();
                let op = format!("<mo class=\"mf-bigop{mark}\" largeop=\"true\" movablelimits=\"true\" lspace=\"0\" rspace=\"0\" stretchy=\"false\">{glyph}</mo>");
                if *kind == BigKind::Int {
                    // An integral keeps its limits beside it, and only as many as it has;
                    // an empty one shows while the caret is in it.
                    path.push(Step { node: index, slot: 0 });
                    let lower_open = !lower.is_empty() || self.caret_within(path);
                    path.pop();
                    path.push(Step { node: index, slot: 1 });
                    let upper_open = !upper.is_empty() || self.caret_within(path);
                    path.pop();
                    let tag = match (lower_open, upper_open) {
                        (true, true) => "msubsup",
                        (true, false) => "msub",
                        (false, true) => "msup",
                        _ => "",
                    };
                    if tag.is_empty() {
                        out.push_str(&op.replace("movablelimits=\"true\"", "movablelimits=\"false\""));
                    } else {
                        out.push_str(&format!("<{tag} class=\"mf-int\">{}", op.replace("movablelimits=\"true\"", "movablelimits=\"false\"")));
                        if lower_open {
                            self.slot(node, index, 0, path, "mf-lower", true, out);
                        }
                        if upper_open {
                            self.slot(node, index, 1, path, "mf-upper", true, out);
                        }
                        out.push_str(&format!("</{tag}>"));
                    }
                } else {
                    out.push_str(&format!("<munderover class=\"mf-limits\">{op}"));
                    self.slot(node, index, 0, path, "mf-lower", true, out);
                    self.slot(node, index, 1, path, "mf-upper", true, out);
                    out.push_str("</munderover>");
                }
            }
        }
    }
}

/// The document as MathML. Pass `show_caret = false` for a static rendering.
pub fn render(editor: &Editor, show_caret: bool) -> String {
    let renderer = Renderer {
        cursor: show_caret.then_some(&editor.cursor),
        selection: editor.selection(),
        script: std::cell::Cell::new(0),
        lead: std::cell::Cell::new(0.0),
    };
    let mut out = String::from("<math class=\"mf-math\" display=\"inline\">");
    renderer.row(&editor.root, &mut Vec::new(), "mf-root", &mut out);
    out.push_str("</math>");
    out
}
