//! Rendering: the document as HTML, with the caret drawn as an element at its position.
//! Class names are `mf-*`; `assets/mathfield.css` styles them. Every row carries
//! `data-path`, its address in the tree (`"3.0/1.1"`: node 3 slot 0, then node 1 slot 1;
//! empty for the root), so a click on the page can be mapped back to a caret position.
use crate::editor::{Editor, Selection};
use crate::model::{BigKind, Cursor, Node, Row, Step};
use crate::ink;
use crate::names;

fn escape(c: char, out: &mut String) {
    match c {
        // A minus sign, not a hyphen.
        '-' => out.push('\u{2212}'),
        // An apostrophe is the derivative mark: draw the prime, which is raised and narrow.
        '\'' => out.push('\u{2032}'),
        '<' => out.push_str("&lt;"),
        '>' => out.push_str("&gt;"),
        '&' => out.push_str("&amp;"),
        c => out.push(c),
    }
}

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

/// The class that picks a fence's drawing.
fn fence_class(c: char, left: bool) -> &'static str {
    match (c, left) {
        ('(', _) | (')', _) => if left { "mf-lparen" } else { "mf-rparen" },
        ('[', _) | (']', _) => if left { "mf-lbracket" } else { "mf-rbracket" },
        ('{', _) | ('}', _) => if left { "mf-lbrace" } else { "mf-rbrace" },
        _ => "mf-bar",
    }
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

fn is_tall_letter(c: char) -> bool {
    matches!(c, 'b' | 'd' | 'f' | 'h' | 'k' | 'l' | 't')
}

/// A node's size in `em`: height above the baseline and depth below it. An estimate
/// from the typeface's proportions; it only picks bracket styles, script offsets and
/// caret heights, while the stylesheet does the actual layout.
#[derive(Clone, Copy, Debug)]
struct Ext {
    h: f32,
    d: f32,
}

const AXIS: f32 = 0.25;
/// Clearance between a fraction's rule and its denominator's line.
const FRAC_PAD_DEN: f32 = 0.13;
const SCRIPT: f32 = 0.7;
const FLOOR: Ext = Ext { h: 0.43, d: 0.0 };

impl Ext {
    fn scaled(self, k: f32) -> Ext {
        Ext { h: self.h * k, d: self.d * k }
    }
    fn max(self, o: Ext) -> Ext {
        Ext { h: self.h.max(o.h), d: self.d.max(o.d) }
    }
    fn total(self) -> f32 {
        self.h + self.d
    }
}

fn char_ext(c: char) -> Ext {
    match c {
        'g' | 'j' | 'p' | 'q' | 'y' => Ext { h: 0.43, d: 0.19 },
        ',' | ';' => Ext { h: 0.1, d: 0.19 },
        '.' => Ext { h: 0.1, d: 0.0 },
        '+' | '-' | '\u{2212}' | '=' | '<' | '>' | '*' => Ext { h: 0.58, d: 0.08 },
        c if is_tall_letter(c) => Ext { h: 0.69, d: 0.0 },
        c if c.is_ascii_lowercase() => Ext { h: 0.43, d: 0.0 },
        _ => Ext { h: 0.68, d: 0.0 },
    }
}

/// The heights above and below a fraction's rule: each row is a line tall at least, plus
/// the clearance either side of the rule.
fn frac_rows(num: &Row, den: &Row) -> (f32, f32) {
    // A fraction inside a fraction is drawn at 70% size, so it counts for that much here.
    let line = |row: &Row| (row_ext_k(row, 0.7).total() + 0.1).max(1.1) + 0.13;
    (line(num), line(den))
}

fn row_ext(row: &Row) -> Ext {
    row_ext_k(row, 1.0)
}

/// [`row_ext`] with fractions in the row scaled by `frac_scale`.
fn row_ext_k(row: &Row, frac_scale: f32) -> Ext {
    let mut ext = Ext { h: 0.0, d: 0.0 };
    let mut previous: Option<Ext> = None;
    for node in row {
        let e = match node {
            Node::Script { sup, sub } => {
                let base = previous.unwrap_or(FLOOR);
                let mut e = Ext { h: 0.0, d: 0.0 };
                if let Some(sup) = sup {
                    e.h = sup_shift(base) + row_ext_k(sup, 0.72).h * SCRIPT;
                }
                if let Some(sub) = sub {
                    e.d = sub_shift(base) + row_ext_k(sub, 0.72).d * SCRIPT;
                }
                e
            }
            Node::Frac { .. } => node_ext(node).scaled(frac_scale),
            other => node_ext(other),
        };
        if !matches!(node, Node::Script { .. }) {
            previous = Some(e);
        }
        ext = ext.max(e);
    }
    ext
}

fn node_ext(node: &Node) -> Ext {
    match node {
        Node::Char(c) => char_ext(*c),
        Node::Symbol(_) => Ext { h: 0.68, d: 0.0 },
        Node::Func(_) => Ext { h: 0.69, d: 0.2 },
        Node::Space(_) => Ext { h: 0.0, d: 0.0 },
        Node::Frac { num, den } => {
            let (hn, hd) = frac_rows(num, den);
            Ext { h: AXIS + hn, d: hd - AXIS }
        }
        Node::Sqrt { body, .. } => {
            let b = row_ext(body).max(FLOOR);
            Ext { h: b.h + 0.16, d: b.d }
        }
        Node::Script { .. } => Ext { h: 0.0, d: 0.0 },
        Node::Delim { body, .. } => {
            let b = row_ext(body).max(FLOOR);
            Ext { h: b.h.max(0.75), d: b.d.max(0.25) }
        }
        Node::BigOp { kind, lower, upper } => {
            let big = if *kind == BigKind::Int { 0.95 } else { 0.68 };
            let (u, l) = (row_ext(upper).total() * SCRIPT + 0.12, row_ext(lower).total() * SCRIPT + 0.12);
            if *kind == BigKind::Int {
                Ext { h: big + 0.3, d: big + 0.3 - 0.3 }
            } else {
                let half = big + u.max(l);
                Ext { h: AXIS + half, d: half - AXIS }
            }
        }
    }
}

/// How far a superscript's baseline rises above its base's (TeX rule 18a): at least the
/// font's superscript shift, and enough that its foot clears the top of a tall base.
fn sup_shift(base: Ext) -> f32 {
    (base.h - 0.386 * SCRIPT).max(0.363)
}

/// How far a subscript's baseline drops below its base's (rule 18b).
fn sub_shift(base: Ext) -> f32 {
    (base.d + 0.05).max(0.247)
}

fn fmt(v: f32) -> String {
    let s = format!("{v:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

struct Renderer<'a> {
    cursor: Option<&'a Cursor>,
    selection: Option<Selection>,
    /// How many script rows enclose the row being drawn; TeX sets no operator spacing there.
    script: std::cell::Cell<u32>,
    /// How many fractions enclose the node being drawn.
    fracs: std::cell::Cell<u32>,
}

impl Renderer<'_> {
    fn caret_in(&self, path: &[Step]) -> Option<usize> {
        self.cursor.filter(|c| c.path == path).map(|c| c.offset)
    }

    fn selected(&self, path: &[Step], index: usize) -> bool {
        self.selection
            .as_ref()
            .is_some_and(|s| s.path == path && (s.start..s.end).contains(&index))
    }

    /// The caret, as tall as what it stands beside.
    fn caret(&self, row: &Row, at: usize, out: &mut String) {
        let mut e = Ext { h: 0.72, d: 0.2 };
        for node in [at.checked_sub(1).and_then(|i| row.get(i)), row.get(at)].into_iter().flatten() {
            if !matches!(node, Node::Script { .. }) {
                e = e.max(node_ext(node));
            }
        }
        let e = Ext { h: e.h.min(5.0), d: e.d.min(3.0) };
        // A letter whose ink reaches left of its origin (the descender of an italic f or j)
        // would run through a caret drawn at the boundary, unless the letter before it already
        // left room.
        let before_room = at.checked_sub(1).is_some_and(|i| !italic_padding(row, i).is_empty());
        let left = row.get(at).and_then(italic_letter).map_or(0.0, ink::left);
        let shift = if before_room || left < 0.01 { String::new() } else { format!(";left:-{}em", fmt(left)) };
        out.push_str(&format!(
            "<span class=\"mf-caret\" style=\"height:{}em;vertical-align:-{}em{shift}\"></span>",
            fmt(e.total()),
            fmt(e.d)
        ));
    }

    fn row(&self, row: &Row, path: &mut Vec<Step>, class: &str, out: &mut String) {
        let caret = self.caret_in(path);
        let in_script = self.script.get() > 0;
        out.push_str(&format!("<span class=\"mf-row {class}"));
        if row.is_empty() {
            out.push_str(" mf-empty");
        }
        out.push_str(&format!("\" data-path=\"{}\">", format_path(path)));
        // A zero-width space gives an empty row a line to stand on; text, not a pseudo-element,
        // so the stylesheet can use both pseudo-elements for drawing (the radical sign).
        if row.is_empty() {
            out.push('\u{200b}');
        }
        // The atom class before the node being drawn; scripts attach to the node before them.
        let mut previous: Option<Class> = None;
        let mut stacked = false;
        for (i, node) in row.iter().enumerate() {
            if caret == Some(i) {
                self.caret(row, i, out);
            }
            // `lim`, `max` and `min` carry their subscript underneath, as TeX does in display style.
            if matches!(node, Node::Func(name) if matches!(name.as_str(), "lim" | "max" | "min"))
                && matches!(row.get(i + 1), Some(Node::Script { sup: None, sub: Some(_) }))
            {
                out.push_str("<span class=\"mf-limits\">");
                stacked = true;
            }
            let sel = self.selected(path, i);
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
            let tall = |n: &Node| matches!(n, Node::Delim { body, .. } if row_ext(body).max(Ext { h: 0.0, d: 0.0 }).total() > 1.02);
            let spaced = match node {
                Node::Script { .. } | Node::Space(_) => 0,
                // Two bracket groups side by side, one of them stretched, get a thin space (TeX's inner atoms).
                Node::Delim { .. } if i > 0 && matches!(row[i - 1], Node::Delim { .. }) && (tall(node) || tall(&row[i - 1])) => 1,
                _ => previous.map_or(0, |p| gap(p, left)),
            };
            self.node(row, node, i, sel, if in_script { 0 } else { spaced }, path, out);
            if stacked && matches!(node, Node::Script { .. }) {
                out.push_str("</span>");
                stacked = false;
            }
            match node {
                Node::Script { .. } => {}
                Node::Space(_) => previous = None,
                _ => previous = Some(class),
            }
        }
        if caret == Some(row.len()) {
            self.caret(row, row.len(), out);
        }
        out.push_str("</span>");
    }

    fn slot(&self, node: &Node, index: usize, slot: usize, path: &mut Vec<Step>, class: &str, out: &mut String) {
        if let Some(row) = node.slot(slot) {
            let script = matches!(class, "mf-sup" | "mf-sub" | "mf-rindex" | "mf-upper" | "mf-lower");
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

    #[allow(clippy::too_many_arguments)]
    fn node(&self, row: &Row, node: &Node, index: usize, sel: bool, space: u8, path: &mut Vec<Step>, out: &mut String) {
        let mark = if sel { " mf-sel" } else { "" };
        let gap = match space {
            1 => " mf-g1",
            2 => " mf-g2",
            3 => " mf-g3",
            _ => "",
        };
        match node {
            Node::Char(c) => {
                let class = if c.is_ascii_digit() || *c == '.' {
                    "mf-num"
                } else if is_greek_lower(*c) {
                    "mf-var mf-greek"
                } else if c.is_alphabetic() {
                    "mf-var"
                } else if *c == '\'' {
                    "mf-prime"
                } else {
                    "mf-op"
                };
                out.push_str(&format!("<span class=\"{class}{gap}{mark}\"{}>", italic_padding(row, index)));
                escape(*c, out);
                out.push_str("</span>");
            }
            Node::Symbol(name) => {
                let glyph = names::glyph(name).unwrap_or("?");
                let class = if name == "cdot" {
                    "mf-op mf-cdot"
                } else if node_class(node) != Class::Ord {
                    "mf-op"
                } else if glyph.chars().next().is_some_and(is_greek_lower) {
                    "mf-var mf-greek"
                } else if glyph.chars().next().is_some_and(char::is_alphabetic) {
                    "mf-up"
                } else {
                    "mf-sym"
                };
                out.push_str(&format!("<span class=\"{class}{gap}{mark}\"{}>{glyph}</span>", italic_padding(row, index)));
            }
            Node::Func(name) => out.push_str(&format!("<span class=\"mf-func{gap}{mark}\">{}</span>", name.replace(' ', "\u{a0}"))),
            Node::Space(command) => {
                let width = match command.as_str() {
                    "," => "mf-thin",
                    ":" => "mf-medium",
                    ";" => "mf-thick",
                    "!" => "mf-negative",
                    "quad" => "mf-quad",
                    "qquad" => "mf-qquad",
                    _ => "mf-word",
                };
                out.push_str(&format!("<span class=\"mf-space {width}{mark}\"></span>"));
            }
            Node::Frac { num, den } => {
                // The box's baseline is the denominator's; lower it until the rule is on the
                // axis. Inside another fraction the stylesheet shrinks the font, so work in
                // that smaller em.
                // The stylesheet shrinks a fraction inside one fraction, and stops shrinking after that.
                let k = if self.fracs.get() == 1 { 0.7 } else if self.fracs.get() == 0 && self.script.get() > 0 { 0.72 } else { 1.0 };
                let above = row_ext_k(den, 0.7).h.max(0.8);
                let lower = FRAC_PAD_DEN + above - AXIS / k;
                out.push_str(&format!("<span class=\"mf-frac{gap}{mark}\" style=\"vertical-align:-{}em\">", fmt(lower)));
                self.fracs.set(self.fracs.get() + 1);
                self.slot(node, index, 0, path, "mf-numer", out);
                self.slot(node, index, 1, path, "mf-denom", out);
                self.fracs.set(self.fracs.get() - 1);
                out.push_str("</span>");
            }
            Node::Sqrt { index: has_index, .. } => {
                out.push_str(&format!("<span class=\"mf-sqrt{gap}{mark}\">"));
                if has_index.is_some() {
                    self.slot(node, index, 0, path, "mf-rindex", out);
                }
                self.slot(node, index, usize::from(has_index.is_some()), path, "mf-radicand", out);
                out.push_str("</span>");
            }
            Node::Script { sup, sub } => {
                // Offsets follow the node the script attaches to.
                let base = row[..index]
                    .iter()
                    .rev()
                    .find(|n| !matches!(n, Node::Script { .. }))
                    .map_or(FLOOR, node_ext);
                let (up, down) = (sup_shift(base), sub_shift(base));
                let (shape, style) = match (sup.is_some(), sub.is_some()) {
                    (true, true) => {
                        // Baselines are `up + down` apart; each row is one line tall.
                        let apart = (up + down + 0.07) / SCRIPT;
                        ("mf-both", format!("vertical-align:-{}em;--mf-apart:{}em", fmt(down / SCRIPT), fmt(apart)))
                    }
                    (true, false) => ("mf-sup-only", format!("vertical-align:{}em", fmt(up / SCRIPT))),
                    _ => ("mf-sub-only", format!("vertical-align:-{}em", fmt(down / SCRIPT))),
                };
                out.push_str(&format!("<span class=\"mf-script {shape}{mark}\" style=\"{style}\">"));
                let mut slot = 0;
                if sup.is_some() {
                    self.slot(node, index, slot, path, "mf-sup", out);
                    slot += 1;
                }
                if sub.is_some() {
                    self.slot(node, index, slot, path, "mf-sub", out);
                }
                out.push_str("</span>");
            }
            Node::Delim { open, close, body } => {
                let flat = row_ext(body).max(Ext { h: 0.0, d: 0.0 }).total() <= 1.02;
                let kind = if flat { "mf-flat" } else { "mf-tall" };
                out.push_str(&format!(
                    "<span class=\"mf-delim {kind}{gap}{mark}\"><span class=\"mf-fence {}\"></span>",
                    fence_class(*open, true)
                ));
                self.slot(node, index, 0, path, "mf-inner", out);
                out.push_str(&format!("<span class=\"mf-fence {}\"></span></span>", fence_class(*close, false)));
            }
            Node::BigOp { kind, .. } => {
                out.push_str(&format!("<span class=\"mf-bigop mf-{}{gap}{mark}\">", kind.command()));
                self.slot(node, index, 1, path, "mf-upper", out);
                out.push_str(&format!("<span class=\"mf-glyph\">{}</span>", kind.glyph()));
                self.slot(node, index, 0, path, "mf-lower", out);
                out.push_str("</span>");
            }
        }
    }
}

/// The letter a node is drawn as when that letter is italic (so its ink can overhang).
fn italic_letter(node: &Node) -> Option<char> {
    match node {
        Node::Char(c) if c.is_alphabetic() => Some(*c),
        Node::Symbol(name) => names::glyph(name).and_then(|g| g.chars().next()).filter(|c| is_greek_lower(*c)),
        _ => None,
    }
}

/// The italic correction after the node at `index`: room for the ink that reaches past the
/// letter's box, so what follows (a bracket, an exponent, the caret) clears it. A subscript
/// alone sits under the letter, so it needs none.
fn italic_padding(row: &Row, index: usize) -> String {
    let Some(c) = italic_letter(&row[index]) else { return String::new() };
    let under = matches!(row.get(index + 1), Some(Node::Script { sup: None, sub: Some(_) }));
    let ink = ink::right(c);
    if under || ink < 0.01 {
        return String::new();
    }
    // A hair more than the ink, so a caret beside it does not touch.
    format!(" style=\"padding-right:{}em\"", fmt(ink + 0.02))
}

fn is_greek_lower(c: char) -> bool {
    ('\u{3b1}'..='\u{3c9}').contains(&c) || matches!(c, '\u{3d1}' | '\u{3d5}' | '\u{3d6}' | '\u{3f1}' | '\u{3f5}')
}

/// The document as HTML. Pass `show_caret = false` for a static rendering.
pub fn render(editor: &Editor, show_caret: bool) -> String {
    let renderer = Renderer {
        cursor: show_caret.then_some(&editor.cursor),
        selection: editor.selection(),
        script: std::cell::Cell::new(0),
        fracs: std::cell::Cell::new(0),
    };
    let mut out = String::new();
    renderer.row(&editor.root, &mut Vec::new(), "mf-root", &mut out);
    out
}
