//! How typing behaves. The defaults give a general-purpose editor; a host replaces the
//! word lists to match its own vocabulary.
use crate::names;
use std::collections::BTreeSet;
use std::ops::Bound;

#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    /// Words that become a symbol or structure the moment their last letter is typed
    /// (`pi`, `theta`, `sqrt`, `sum`, ...).
    pub auto_commands: BTreeSet<String>,
    /// Words kept upright as operator names (`sin`, `normaldist`, ...).
    pub auto_operator_names: BTreeSet<String>,
    /// Digits typed straight after a letter become its subscript (`x1` → x₁).
    pub auto_subscript_numerals: bool,
    /// `^` and `_` do nothing unless there is something before them to attach to.
    pub scripts_require_operand: bool,
    /// Typing one of these at the end of a script leaves it first, so `x^2+y`
    /// continues beside the exponent rather than inside it.
    pub break_out_of_scripts: String,
    /// A new sum starts with `n=` in its lower limit.
    pub sum_starts_with_n_equals: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            // The two-letter relation words (`le`, `in`, `to`) would fire inside longer words.
            auto_commands: names::SYMBOLS
                .iter()
                .map(|(n, _)| n.to_string())
                .filter(|n| !matches!(n.as_str(), "le" | "ge" | "ne" | "to" | "in" | "cup" | "cap" | "circ" | "ell" | "perp" | "angle" | "cong"))
                .chain(
                    ["sqrt", "sum", "prod", "int", "nthroot", "cbrt", "infinity", "cross", "leq", "geq", "neq"]
                        .map(String::from),
                )
                .collect(),
            auto_operator_names: names::FUNCTIONS.iter().map(|(n, _)| n.to_string()).collect(),
            auto_subscript_numerals: false,
            scripts_require_operand: false,
            break_out_of_scripts: String::new(),
            sum_starts_with_n_equals: false,
        }
    }
}

impl Options {
    /// Replace the word lists from space-separated text.
    pub fn with_words(mut self, auto_commands: &str, auto_operator_names: &str) -> Self {
        self.auto_commands = auto_commands.split_whitespace().map(String::from).collect();
        self.auto_operator_names = auto_operator_names.split_whitespace().map(String::from).collect();
        self
    }

    /// The longest word either list holds.
    pub fn longest_word(&self) -> usize {
        self.auto_commands
            .iter()
            .chain(&self.auto_operator_names)
            .map(String::len)
            .max()
            .unwrap_or(0)
    }

    /// Whether `text` is the start of some longer word in either list.
    pub fn is_proper_word_prefix(&self, text: &str) -> bool {
        [&self.auto_commands, &self.auto_operator_names]
            .into_iter()
            .any(|words| Self::words_from(words, text).find(|w| *w != text).is_some_and(|w| w.starts_with(text)))
    }

    /// Whether `text` begins some word in either list, so that typing on may complete it.
    pub fn is_word_prefix(&self, text: &str) -> bool {
        [&self.auto_commands, &self.auto_operator_names]
            .into_iter()
            .any(|words| Self::words_from(words, text).next().is_some_and(|w| w.starts_with(text)))
    }

    /// The words from `text` on in order; those that start with it come first.
    fn words_from<'a>(words: &'a BTreeSet<String>, text: &str) -> impl Iterator<Item = &'a str> {
        words.range::<str, _>((Bound::Included(text), Bound::Unbounded)).map(String::as_str)
    }
}
