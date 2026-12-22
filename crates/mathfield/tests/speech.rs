//! What a screen reader is given: the document, and the caret's place in it.
use mathfield::Editor;

fn said(latex: &str) -> String {
    Editor::from_latex(latex).speech()
}

#[test]
fn limits_do_not_run_into_what_they_apply_to() {
    assert_eq!(said("\\sum_{n=1}^{5}n"), "sum from n equals 1 to 5 of n");
    assert_eq!(said("\\int_{0}^{1}xdx"), "integral from 0 to 1 of x d x");
    assert_eq!(said("\\int xdx"), "integral x d x");
    assert_eq!(said("\\sum_{n=1}^{5}"), "sum from n equals 1 to 5");
}

#[test]
fn letters_and_spaces_separate_and_digits_join() {
    assert_eq!(said("abc"), "a b c");
    assert_eq!(said("2x+10"), "2 x plus 10");
    assert_eq!(said("1\\ 000"), "1 000");
    assert_eq!(said("x_{12}"), "x sub 12 end sub");
}

#[test]
fn empty_slots_are_said() {
    assert_eq!(said("\\frac{1}{}"), "start fraction 1 over empty end fraction");
    assert_eq!(said("\\sqrt{}"), "start root empty end root");
    assert_eq!(said("x^{}"), "x to the power empty end power");
    assert_eq!(said("\\left(\\right)"), "left parenthesis empty right parenthesis");
}

#[test]
fn marks_and_symbols_have_words() {
    assert_eq!(said("f'\\left(x\\right)"), "f prime left parenthesis x right parenthesis");
    assert_eq!(said("n!"), "n factorial");
    assert_eq!(said("50\\%"), "50 percent");
    assert_eq!(said("1...5"), "1 dot dot dot 5");
    assert_eq!(said("1.5"), "1 point 5");
    assert_eq!(said("y\\sim x"), "y tilde x");
    assert_eq!(said("A\\cup B\\ne\\emptyset"), "A union B not equal to empty set");
}

#[test]
fn every_step_of_the_caret_says_something_new() {
    let mut editor = Editor::from_latex("aaa+\\frac{12}{3}");
    editor.move_to_start();
    let mut last = editor.caret_speech();
    assert_eq!(last, "start of expression");
    while editor.move_right() {
        let now = editor.caret_speech();
        assert!(!now.is_empty() && now != last, "{now:?} twice");
        last = now;
    }
    assert_eq!(last, "end of expression");
    editor.move_left();
    assert_eq!(editor.caret_speech(), "in denominator, end of fraction, after 3");
}

#[test]
fn a_selection_is_read_out() {
    let mut editor = Editor::from_latex("a+b");
    editor.select_left();
    assert_eq!(editor.caret_speech(), "selected b");
    editor.select_left();
    assert_eq!(editor.caret_speech(), "selected plus b");
}
