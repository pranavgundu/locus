//! Rendering: the document as HTML, with the caret drawn as an element at its position.
//! Class names are `mf-*`; `assets/mathfield.css` styles them. Every row carries
//! `data-path`, its address in the tree (`"3.0/1.1"`: node 3 slot 0, then node 1 slot 1;
//! empty for the root), so a click on the page can be mapped back to a caret position.
use crate::editor::{Editor, Selection};
use crate::model::{Cursor, Node, Row, Step};
use crate::names;

fn escape(c: char, out: &mut String) {
    match c {
        // A minus sign, not a hyphen.
        '-' => out.push('\u{2212}'),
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

struct Renderer<'a> {
    cursor: Option<&'a Cursor>,
    selection: Option<Selection>,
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

    fn row(&self, row: &Row, path: &mut Vec<Step>, class: &str, out: &mut String) {
        let caret = self.caret_in(path);
        out.push_str(&format!("<span class=\"mf-row {class}"));
        if row.is_empty() {
            out.push_str(" mf-empty");
        }
        out.push_str(&format!("\" data-path=\"{}\">", format_path(path)));
        for (i, node) in row.iter().enumerate() {
            if caret == Some(i) {
                out.push_str("<span class=\"mf-caret\"></span>");
            }
            let sel = self.selected(path, i);
            self.node(node, i, sel, path, out);
        }
        if caret == Some(row.len()) {
            out.push_str("<span class=\"mf-caret\"></span>");
        }
        out.push_str("</span>");
    }

    fn slot(&self, node: &Node, index: usize, slot: usize, path: &mut Vec<Step>, class: &str, out: &mut String) {
        if let Some(row) = node.slot(slot) {
            path.push(Step { node: index, slot });
            self.row(row, path, class, out);
            path.pop();
        }
    }

    fn node(&self, node: &Node, index: usize, sel: bool, path: &mut Vec<Step>, out: &mut String) {
        let mark = if sel { " mf-sel" } else { "" };
        match node {
            Node::Char(c) => {
                let class = if c.is_ascii_digit() || *c == '.' {
                    "mf-num"
                } else if c.is_alphabetic() {
                    "mf-var"
                } else {
                    "mf-op"
                };
                out.push_str(&format!("<span class=\"{class}{mark}\">"));
                escape(*c, out);
                out.push_str("</span>");
            }
            Node::Symbol(name) => {
                let class = if matches!(name.as_str(), "cdot" | "times" | "div" | "pm" | "mp" | "le" | "ge" | "ne" | "approx" | "to" | "sim" | "in") {
                    "mf-op"
                } else {
                    "mf-var"
                };
                out.push_str(&format!("<span class=\"{class}{mark}\">{}</span>", names::glyph(name).unwrap_or("?")));
            }
            Node::Func(name) => out.push_str(&format!("<span class=\"mf-func{mark}\">{name}</span>")),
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
            Node::Frac { .. } => {
                out.push_str(&format!("<span class=\"mf-frac{mark}\">"));
                self.slot(node, index, 0, path, "mf-numer", out);
                self.slot(node, index, 1, path, "mf-denom", out);
                out.push_str("</span>");
            }
            Node::Sqrt { index: has_index, .. } => {
                out.push_str(&format!("<span class=\"mf-sqrt{mark}\">"));
                if has_index.is_some() {
                    self.slot(node, index, 0, path, "mf-rindex", out);
                }
                out.push_str("<span class=\"mf-radical\"></span>");
                self.slot(node, index, usize::from(has_index.is_some()), path, "mf-radicand", out);
                out.push_str("</span>");
            }
            Node::Script { sup, sub } => {
                let shape = match (sup.is_some(), sub.is_some()) {
                    (true, true) => "mf-both",
                    (true, false) => "mf-sup-only",
                    _ => "mf-sub-only",
                };
                out.push_str(&format!("<span class=\"mf-script {shape}{mark}\">"));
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
            Node::Delim { open, close, .. } => {
                // Fences are drawn by the stylesheet; they hold no text.
                out.push_str(&format!("<span class=\"mf-delim{mark}\"><span class=\"mf-fence {}\"></span>", fence_class(*open, true)));
                self.slot(node, index, 0, path, "mf-inner", out);
                out.push_str(&format!("<span class=\"mf-fence {}\"></span></span>", fence_class(*close, false)));
            }
            Node::BigOp { kind, .. } => {
                out.push_str(&format!("<span class=\"mf-bigop mf-{}{mark}\">", kind.command()));
                self.slot(node, index, 1, path, "mf-upper", out);
                out.push_str(&format!("<span class=\"mf-glyph\">{}</span>", kind.glyph()));
                self.slot(node, index, 0, path, "mf-lower", out);
                out.push_str("</span>");
            }
        }
    }
}

/// The document as HTML. Pass `show_caret = false` for a static rendering.
pub fn render(editor: &Editor, show_caret: bool) -> String {
    let renderer = Renderer {
        cursor: show_caret.then_some(&editor.cursor),
        selection: editor.selection(),
    };
    let mut out = String::new();
    renderer.row(&editor.root, &mut Vec::new(), "mf-root", &mut out);
    out
}
