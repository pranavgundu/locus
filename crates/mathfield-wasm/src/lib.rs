//! The editor as a JavaScript class.
use mathfield::html::{self, parse_path};
use mathfield::{Cursor, Editor, Options};
use wasm_bindgen::prelude::*;

/// What a key did.
#[wasm_bindgen]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    /// Not a key the editor handles; the page may treat it as it likes.
    Ignored = 0,
    /// The document changed.
    Edited = 1,
    /// Only the caret or selection moved.
    Moved = 2,
    /// The caret tried to move past the left edge.
    LeftEdge = 3,
    RightEdge = 4,
    /// An up or down move found no slot above or below.
    UpEdge = 5,
    DownEdge = 6,
    /// Backspace or Delete with nothing left to delete in that direction.
    DeleteLeftEdge = 7,
    DeleteRightEdge = 8,
}

#[wasm_bindgen]
pub struct Field {
    editor: Editor,
}

#[wasm_bindgen]
impl Field {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Field {
        Field { editor: Editor::new() }
    }

    /// Replace the typing vocabulary (space-separated words).
    #[wasm_bindgen(js_name = setWords)]
    pub fn set_words(&mut self, auto_commands: &str, auto_operator_names: &str) {
        let options = std::mem::take(&mut self.editor.options).with_words(auto_commands, auto_operator_names);
        self.editor.options = options;
    }

    /// Typing behaviour switches.
    #[wasm_bindgen(js_name = setBehavior)]
    pub fn set_behavior(
        &mut self,
        auto_subscript_numerals: bool,
        scripts_require_operand: bool,
        break_out_of_scripts: &str,
        sum_starts_with_n_equals: bool,
    ) {
        let o = &mut self.editor.options;
        o.auto_subscript_numerals = auto_subscript_numerals;
        o.scripts_require_operand = scripts_require_operand;
        o.break_out_of_scripts = break_out_of_scripts.to_string();
        o.sum_starts_with_n_equals = sum_starts_with_n_equals;
    }

    pub fn latex(&self) -> String {
        self.editor.latex()
    }

    #[wasm_bindgen(js_name = setLatex)]
    pub fn set_latex(&mut self, source: &str) {
        self.editor.set_latex(source);
    }

    pub fn write(&mut self, source: &str) {
        self.editor.write(source);
    }

    /// Insert LaTeX and put the caret in its first blank (false if it has none).
    #[wasm_bindgen(js_name = writeIntoBlank)]
    pub fn write_into_blank(&mut self, source: &str) -> bool {
        self.editor.write_into_blank(source)
    }

    /// Remove the last `count` typed letters before the caret.
    #[wasm_bindgen(js_name = eraseLetters)]
    pub fn erase_letters(&mut self, count: usize) {
        self.editor.erase_letters(count);
    }

    /// Leave the slot the caret is in; false at the top level.
    #[wasm_bindgen(js_name = exitSlot)]
    pub fn exit_slot(&mut self) -> bool {
        // A selection left behind would grow to the whole structure, for the next key to replace.
        self.editor.clear_selection();
        self.editor.move_out_of_slot()
    }

    /// Select the word at the caret (a double click).
    #[wasm_bindgen(js_name = selectWord)]
    pub fn select_word(&mut self) {
        self.editor.select_word();
    }

    /// Square the selection or the operand before the caret.
    pub fn square(&mut self) {
        self.editor.square();
    }

    #[wasm_bindgen(js_name = typeText)]
    pub fn type_text(&mut self, text: &str) {
        self.editor.type_text(text);
    }

    #[wasm_bindgen(js_name = isEmpty)]
    pub fn is_empty(&self) -> bool {
        self.editor.is_empty()
    }

    /// A named key (`Left`, `Right`, `Up`, `Down`, `Backspace`, `Delete`, `Home`, `End`,
    /// `a` with `command`).
    pub fn key(&mut self, name: &str, shift: bool, command: bool) -> Outcome {
        let e = &mut self.editor;
        match (name, shift, command) {
            // By word: Ctrl+arrows, or ⌥+arrows on a Mac; the host picks the modifier.
            ("WordLeft", false, _) => if e.move_word_left() { Outcome::Moved } else { Outcome::LeftEdge },
            ("WordRight", false, _) => if e.move_word_right() { Outcome::Moved } else { Outcome::RightEdge },
            // Selecting never leaves the field, so at an edge it is still only a move.
            ("WordLeft", true, _) => {
                e.select_word_left();
                Outcome::Moved
            }
            ("WordRight", true, _) => {
                e.select_word_right();
                Outcome::Moved
            }
            ("WordBackspace", _, _) => if e.delete_word_left() { Outcome::Edited } else { Outcome::DeleteLeftEdge },
            ("WordDelete", _, _) => if e.delete_word_right() { Outcome::Edited } else { Outcome::DeleteRightEdge },
            ("LineBackspace", _, _) => if e.delete_to_start() { Outcome::Edited } else { Outcome::DeleteLeftEdge },
            ("LineDelete", _, _) => if e.delete_to_end() { Outcome::Edited } else { Outcome::DeleteRightEdge },
            // ⇧Home/⇧End, ⇧↑/⇧↓, and ⇧⌘←/→ on a Mac, select to either end of the expression.
            ("Left", true, true) | ("Home" | "Up", true, _) => {
                e.select_to_start();
                Outcome::Moved
            }
            ("Right", true, true) | ("End" | "Down", true, _) => {
                e.select_to_end();
                Outcome::Moved
            }
            ("Left", true, _) => {
                e.select_left();
                Outcome::Moved
            }
            ("Right", true, _) => {
                e.select_right();
                Outcome::Moved
            }
            ("Left", false, true) | ("Home", false, _) => {
                e.move_to_start();
                Outcome::Moved
            }
            ("Right", false, true) | ("End", false, _) => {
                e.move_to_end();
                Outcome::Moved
            }
            ("Left", false, false) => if e.move_left() { Outcome::Moved } else { Outcome::LeftEdge },
            ("Right", false, false) => if e.move_right() { Outcome::Moved } else { Outcome::RightEdge },
            ("Up", _, _) => if e.move_up() { Outcome::Moved } else { Outcome::UpEdge },
            ("Down", _, _) => if e.move_down() { Outcome::Moved } else { Outcome::DownEdge },
            ("Backspace", _, _) => if e.backspace() { Outcome::Edited } else { Outcome::DeleteLeftEdge },
            ("Delete", _, _) => if e.delete() { Outcome::Edited } else { Outcome::DeleteRightEdge },
            ("a", false, true) => {
                e.select_all();
                Outcome::Moved
            }
            _ => Outcome::Ignored,
        }
    }

    /// Move to the next empty slot; false when there is none.
    #[wasm_bindgen(js_name = previousBlank)]
    pub fn previous_blank(&mut self) -> bool {
        self.editor.move_to_previous_blank()
    }

    #[wasm_bindgen(js_name = nextBlank)]
    pub fn next_blank(&mut self) -> bool {
        self.editor.move_to_next_blank()
    }

    /// Place the caret (or, with `extend`, the moving end of the selection) at a row
    /// address read from a `data-path` attribute and an offset in that row.
    #[wasm_bindgen(js_name = setCursor)]
    pub fn set_cursor(&mut self, path: &str, offset: usize, extend: bool) -> bool {
        let Some(path) = parse_path(path) else { return false };
        let cursor = Cursor { path, offset };
        if extend { self.editor.extend_to(cursor) } else { self.editor.set_cursor(cursor) }
    }

    #[wasm_bindgen(js_name = clearSelection)]
    pub fn clear_selection(&mut self) {
        self.editor.clear_selection();
    }

    #[wasm_bindgen(js_name = selectAll)]
    pub fn select_all(&mut self) {
        self.editor.select_all();
    }

    #[wasm_bindgen(js_name = hasSelection)]
    pub fn has_selection(&self) -> bool {
        self.editor.has_selection()
    }

    #[wasm_bindgen(js_name = selectedLatex)]
    pub fn selected_latex(&self) -> Option<String> {
        self.editor.selected_latex()
    }

    pub fn cut(&mut self) -> Option<String> {
        self.editor.cut()
    }

    pub fn paste(&mut self, source: &str) {
        self.editor.paste(source);
    }

    #[wasm_bindgen(js_name = moveToStart)]
    pub fn move_to_start(&mut self) {
        self.editor.move_to_start();
    }

    #[wasm_bindgen(js_name = moveToEnd)]
    pub fn move_to_end(&mut self) {
        self.editor.move_to_end();
    }

    /// The LaTeX before and after the caret, joined by a NUL character.
    #[wasm_bindgen(js_name = latexAroundCaret)]
    pub fn latex_around_caret(&self) -> String {
        let (before, after) = self.editor.latex_around_caret();
        format!("{before}\0{after}")
    }

    pub fn speech(&self) -> String {
        self.editor.speech()
    }

    /// Where the caret is in the structure, for a screen reader (`in numerator, start of fraction`).
    #[wasm_bindgen(js_name = caretSpeech)]
    pub fn caret_speech(&self) -> String {
        self.editor.caret_speech()
    }

    /// The caret and the selection's fixed end as text (`path@offset`, the anchor after a NUL,
    /// empty without a selection), to put back with [`Field::restore_caret`].
    #[wasm_bindgen(js_name = caretState)]
    pub fn caret_state(&self) -> String {
        let at = |c: &Cursor| format!("{}@{}", html::format_path(&c.path), c.offset);
        format!("{}\0{}", at(&self.editor.cursor), self.editor.anchor.as_ref().map(at).unwrap_or_default())
    }

    /// Put the caret (and selection) back from [`Field::caret_state`]; false if it no longer fits.
    #[wasm_bindgen(js_name = restoreCaret)]
    pub fn restore_caret(&mut self, state: &str) -> bool {
        let parse = |text: &str| {
            let (path, offset) = text.rsplit_once('@')?;
            Some(Cursor { path: parse_path(path)?, offset: offset.parse().ok()? })
        };
        let Some((cursor, anchor)) = state.split_once('\0') else { return false };
        let Some(cursor) = parse(cursor) else { return false };
        if anchor.is_empty() {
            return self.editor.set_cursor(cursor);
        }
        let Some(anchor) = parse(anchor) else { return false };
        self.editor.set_cursor(anchor) && self.editor.extend_to(cursor)
    }

    pub fn html(&self, show_caret: bool) -> String {
        html::render(&self.editor, show_caret)
    }
}

impl Default for Field {
    fn default() -> Self {
        Self::new()
    }
}

/// A static rendering of LaTeX with no caret, for display only (table cells).
#[wasm_bindgen(js_name = renderLatex)]
pub fn render_latex(source: &str) -> String {
    html::render(&Editor::from_latex(source), false)
}

/// LaTeX typed key by key through an editor with the given vocabulary.
#[wasm_bindgen(js_name = latexFromTyping)]
pub fn latex_from_typing(
    text: &str,
    auto_commands: &str,
    auto_operator_names: &str,
    break_out_of_scripts: &str,
    scripts_require_operand: bool,
) -> String {
    let mut options = Options::default().with_words(auto_commands, auto_operator_names);
    options.break_out_of_scripts = break_out_of_scripts.to_string();
    options.scripts_require_operand = scripts_require_operand;
    let mut editor = Editor::with_options(options);
    editor.type_text(text);
    editor.latex()
}
