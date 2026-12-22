//! What the view reads from the markup: the baseline mark, shared glyphs and selected nodes.
use mathfield::{Cursor, Editor, html::render};

fn drawn(latex: &str) -> String {
    render(&Editor::from_latex(latex), false)
}

#[test]
fn only_the_rows_with_the_caret_or_selection_mark_their_baseline() {
    let mut editor = Editor::from_latex("\\frac{a}{b}");
    assert_eq!(render(&editor, true).matches("mf-base").count(), 1);
    assert_eq!(render(&editor, false).matches("mf-base").count(), 0);
    editor.select_all();
    assert_eq!(render(&editor, false).matches("mf-base").count(), 1);
}

#[test]
fn a_selected_operator_is_marked_with_its_limits() {
    for (latex, element) in [("\\sum_{n=1}^{5}", "mf-limits mf-sel"), ("\\int_{0}^{1}", "mf-int mf-sel")] {
        let mut editor = Editor::from_latex(latex);
        editor.select_all();
        let html = render(&editor, true);
        assert!(html.contains(element), "{html}");
        assert!(html.contains("class=\"mf-bigop\""), "{html}");
    }
}

#[test]
fn primes_share_a_glyph_and_say_which_are_selected() {
    assert!(drawn("x'''").contains("data-primes=\"3\""));
    let mut editor = Editor::from_latex("x'''");
    editor.set_cursor(Cursor { path: vec![], offset: 2 });
    editor.extend_to(Cursor { path: vec![], offset: 3 });
    let html = render(&editor, true);
    assert!(html.contains("mf-prime mf-sel\" data-marked=\"1 2\" data-primes=\"3\""), "{html}");
}

#[test]
fn a_property_name_follows_its_dot() {
    assert!(!drawn("L.\\operatorname{mean}").contains("class=\"mf-sp\""));
    assert!(drawn("2\\operatorname{mean}").contains("class=\"mf-sp\""));
}

#[test]
fn small_radicals_are_told_from_tall_ones() {
    assert!(drawn("\\sqrt{x}").contains("mf-sqrt mf-low"));
    assert!(!drawn("\\sqrt{\\frac{1}{2}}").contains("mf-low"));
}
