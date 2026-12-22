//! Typing, moving and deleting, checked through the LaTeX the document writes.
use mathfield::Editor;

fn typed(text: &str) -> String {
    let mut editor = Editor::new();
    editor.type_text(text);
    editor.latex()
}

#[test]
fn plain_characters_and_operators() {
    assert_eq!(typed("x+2y=3"), "x+2y=3");
    assert_eq!(typed("a*b"), "a\\cdot b");
    assert_eq!(typed("x<=3"), "x\\le3");
    assert_eq!(typed("x>=3"), "x\\ge3");
    assert_eq!(typed("x!=3"), "x\\ne3");
}

#[test]
fn scripts_nest_and_close_with_space_or_arrows() {
    assert_eq!(typed("x^2"), "x^{2}");
    // A space is a space, even inside an exponent; the arrows leave it.
    assert_eq!(typed("x^2 +1"), "x^{2\\ +1}");
    assert_eq!(typed("x_1^2"), "x_{1}^{2}");
    assert_eq!(typed("e^x^2"), "e^{x^{2}}");
    assert_eq!(typed("x^2_3"), "x_{3}^{2}");
}

#[test]
fn slash_takes_the_operand_before_it() {
    assert_eq!(typed("1/2"), "\\frac{1}{2}");
    assert_eq!(typed("x+12/3"), "x+\\frac{12}{3}");
    // Inside the exponent a slash divides the exponent; a space steps out first.
    assert_eq!(typed("x^2/3"), "x^{\\frac{2}{3}}");
    let mut editor = Editor::new();
    editor.type_text("x^2");
    editor.move_right();
    editor.type_text("/3");
    assert_eq!(editor.latex(), "\\frac{x^{2}}{3}");
    assert_eq!(typed("(a+b)/c"), "\\frac{\\left(a+b\\right)}{c}");
    assert_eq!(typed("/"), "\\frac{}{}");
}

#[test]
fn brackets_pair_up_and_close_over_nested_slots() {
    assert_eq!(typed("(x)"), "\\left(x\\right)");
    assert_eq!(typed("(x+1)^2"), "\\left(x+1\\right)^{2}");
    assert_eq!(typed("[1,2)"), "\\left[1,2\\right)");
    assert_eq!(typed("|x|"), "\\left|x\\right|");
    assert_eq!(typed("(x^2)"), "\\left(x^{2}\\right)");
    assert_eq!(typed("(1/2)+3"), "\\left(\\frac{1}{2}\\right)+3");
    // A closing bracket with nothing to close is just a character.
    assert_eq!(typed("x)"), "x)");
}

#[test]
fn words_become_symbols_functions_and_structures() {
    assert_eq!(typed("pi"), "\\pi");
    assert_eq!(typed("2theta"), "2\\theta");
    assert_eq!(typed("sin(x)"), "\\sin\\left(x\\right)");
    assert_eq!(typed("sinh"), "\\sinh");
    assert_eq!(typed("arctan"), "\\arctan");
    assert_eq!(typed("asin"), "\\operatorname{asin}");
    assert_eq!(typed("sqrt"), "\\sqrt{}");
    assert_eq!(typed("sqrt2"), "\\sqrt{2}");
    assert_eq!(typed("infinity"), "\\infty");
    assert_eq!(typed("sum"), "\\sum");
    assert_eq!(typed("beta"), "\\beta");
    assert_eq!(typed("eta"), "\\eta");
    // Letters that merely contain a word do not change unless the word is complete.
    assert_eq!(typed("pie"), "\\pi e");
}

#[test]
fn big_operators_take_limits_by_script_keys() {
    let mut editor = Editor::new();
    editor.type_text("sum");
    editor.type_text("n=1");
    editor.type_char('^');
    editor.type_text("5");
    assert_eq!(editor.latex(), "\\sum_{n=1}^{5}");
}

#[test]
fn arrows_walk_every_slot_in_reading_order() {
    let mut editor = Editor::from_latex("\\frac{a}{b}+x^{2}");
    editor.move_to_start();
    let mut seen = Vec::new();
    for _ in 0..40 {
        let before = editor.cursor.clone();
        if !editor.move_right() {
            break;
        }
        assert_ne!(before, editor.cursor);
        seen.push(editor.cursor.clone());
    }
    // Walking right to the end and back left returns to the start without skipping.
    for _ in 0..seen.len() {
        assert!(editor.move_left());
    }
    assert_eq!(editor.cursor, mathfield::Cursor::default());
    assert!(!editor.move_left());
}

#[test]
fn vertical_movement_switches_between_numerator_and_denominator() {
    let mut editor = Editor::new();
    editor.type_text("1/2");
    assert!(editor.move_up());
    editor.type_char('x');
    assert!(editor.move_down());
    editor.type_char('y');
    assert_eq!(editor.latex(), "\\frac{1x}{2y}");
    assert!(!Editor::new().move_up());
}

#[test]
fn backspace_removes_characters_and_empty_structures_but_enters_full_ones() {
    let mut editor = Editor::new();
    editor.type_text("ab");
    editor.backspace();
    assert_eq!(editor.latex(), "a");

    let mut editor = Editor::new();
    editor.type_text("1/2");
    editor.move_right();
    // Caret is after the fraction; the first backspace steps in, nothing is lost.
    editor.backspace();
    assert_eq!(editor.latex(), "\\frac{1}{2}");
    editor.backspace();
    assert_eq!(editor.latex(), "\\frac{1}{}");
    // An empty denominator goes and leaves the numerator, so a mistaken `/` costs nothing.
    editor.backspace();
    assert_eq!(editor.latex(), "1");
    editor.backspace();
    assert!(editor.is_empty());
    assert!(!editor.backspace());

    let mut editor = Editor::new();
    editor.type_text("x^");
    editor.backspace();
    assert_eq!(editor.latex(), "x");
}

#[test]
fn delete_is_the_mirror_of_backspace() {
    let mut editor = Editor::from_latex("abc");
    editor.move_to_start();
    editor.delete();
    assert_eq!(editor.latex(), "bc");
    editor.move_to_end();
    assert!(!editor.delete());
}

#[test]
fn write_inserts_latex_at_the_caret() {
    let mut editor = Editor::new();
    editor.type_text("2");
    editor.write("\\frac{1}{2}");
    editor.type_text("x");
    assert_eq!(editor.latex(), "2\\frac{1}{2}x");
}

#[test]
fn rendering_marks_structure_and_the_caret() {
    let mut editor = Editor::new();
    editor.type_text("1/2");
    let html = mathfield::html::render(&editor, true);
    assert!(html.contains("mf-frac"), "{html}");
    assert!(html.contains("mf-numer"));
    // The caret sits in the denominator, after the 2: that row carries its offset.
    let denom = html.split("mf-denom").nth(1).unwrap();
    assert!(denom.contains("data-caret=\"1\""), "{html}");
    assert!(!mathfield::html::render(&editor, false).contains("data-caret"));
    let empty = mathfield::html::render(&Editor::new(), true);
    assert!(empty.contains("mf-empty") && empty.contains("data-caret=\"0\""));
}

#[test]
fn rendering_escapes_markup() {
    let mut editor = Editor::new();
    editor.type_text("a<b&c");
    let html = mathfield::html::render(&editor, false);
    assert!(html.contains("&lt;") && html.contains("&amp;"));
    assert!(!html.contains("<b"));
}

fn app_editor() -> Editor {
    let mut options = mathfield::Options::default().with_words(
        "alpha beta theta pi sqrt sum prod int nthroot cbrt infinity infty cross",
        "sin cos tan sinh ln mean normaldist log10 log2",
    );
    options.auto_subscript_numerals = true;
    options.scripts_require_operand = true;
    options.break_out_of_scripts = "+-=<>~,*".into();
    options.sum_starts_with_n_equals = true;
    Editor::with_options(options)
}

fn app_typed(text: &str) -> String {
    let mut editor = app_editor();
    editor.type_text(text);
    editor.latex()
}

#[test]
fn digits_after_a_letter_subscript_it_unless_they_spell_a_word() {
    assert_eq!(app_typed("x1"), "x_{1}");
    assert_eq!(app_typed("x12+y"), "x_{12}+y");
    assert_eq!(app_typed("a1b"), "a_{1}b");
    assert_eq!(app_typed("2x"), "2x");
    assert_eq!(app_typed("log10"), "log10");
    assert_eq!(app_typed("log2"), "log2");
    assert_eq!(app_typed("y=x1"), "y=x_{1}");
}

#[test]
fn break_out_characters_leave_a_script() {
    assert_eq!(app_typed("x^2+y"), "x^{2}+y");
    assert_eq!(app_typed("x^2*y"), "x^{2}\\cdot y");
    assert_eq!(app_typed("y_1~m"), "y_{1}\\sim m");
    assert_eq!(app_typed("e^x,y"), "e^{x},y");
}

#[test]
fn scripts_need_something_to_attach_to() {
    assert_eq!(app_typed("^2"), "2");
    assert_eq!(app_typed("+^2"), "+2");
    assert_eq!(app_typed("sin^2"), "\\sin^{2}");
}

#[test]
fn a_new_sum_starts_with_n_equals_and_special_roots() {
    let mut editor = app_editor();
    editor.type_text("sum");
    editor.type_text("1");
    assert_eq!(editor.latex(), "\\sum_{n=1}");
    assert_eq!(app_typed("cbrt"), "\\sqrt[3]{}");
    assert_eq!(app_typed("cbrt8"), "\\sqrt[3]{8}");
    assert_eq!(app_typed("nthroot"), "\\sqrt[]{}");
}

#[test]
fn letters_after_a_dot_are_a_property_not_a_shortcut() {
    assert_eq!(app_typed("a.mean"), "a.mean");
    assert_eq!(app_typed("pi"), "\\pi");
    assert_eq!(app_typed("x.pi"), "x.pi");
    assert_eq!(app_typed("a.beta"), "a.beta");
    assert_eq!(app_typed("a.theta"), "a.theta");
}

#[test]
fn selection_extends_collapses_and_is_replaced_by_typing() {
    let mut editor = Editor::from_latex("abc");
    editor.move_to_end();
    editor.select_left();
    editor.select_left();
    assert_eq!(editor.selected_latex().as_deref(), Some("bc"));
    editor.type_char('x');
    assert_eq!(editor.latex(), "ax");

    let mut editor = Editor::from_latex("abc");
    editor.select_all();
    assert_eq!(editor.selected_latex().as_deref(), Some("abc"));
    editor.move_left();
    assert!(!editor.has_selection());
    assert_eq!(editor.cursor.offset, 0);

    let mut editor = Editor::from_latex("abc");
    editor.move_to_start();
    editor.select_right();
    editor.select_right();
    editor.move_right();
    assert_eq!(editor.cursor.offset, 2);
}

#[test]
fn a_selection_crossing_out_of_a_slot_widens_to_the_whole_structure() {
    let mut editor = Editor::from_latex("\\frac{a}{b}+c");
    editor.move_to_start();
    editor.move_right(); // into the numerator
    editor.select_right(); // over a
    assert_eq!(editor.selected_latex().as_deref(), Some("a"));
    editor.select_right(); // into the denominator
    editor.select_right();
    editor.select_right(); // out of the fraction
    assert_eq!(editor.selected_latex().as_deref(), Some("\\frac{a}{b}"));
}

#[test]
fn brackets_wrap_a_selection_and_cut_paste_round_trip() {
    let mut editor = Editor::from_latex("a+b");
    editor.select_all();
    editor.type_char('(');
    assert_eq!(editor.latex(), "\\left(a+b\\right)");

    let mut editor = Editor::from_latex("1+2");
    editor.select_all();
    let cut = editor.cut().unwrap();
    assert!(editor.is_empty());
    editor.paste(&cut);
    editor.paste("\\frac{1}{2}");
    assert_eq!(editor.latex(), "1+2\\frac{1}{2}");
}

#[test]
fn tab_jumps_to_the_next_blank_in_reading_order() {
    let mut editor = Editor::from_latex("\\int_{}^{}x");
    editor.move_to_start();
    assert!(editor.move_to_next_blank());
    editor.type_char('0');
    assert!(editor.move_to_next_blank());
    editor.type_char('1');
    assert!(!editor.move_to_next_blank());
    assert_eq!(editor.latex(), "\\int_{0}^{1}x");
}

#[test]
fn latex_around_the_caret_splits_the_document_for_macro_words() {
    let mut editor = Editor::from_latex("2+x");
    editor.move_left();
    assert_eq!(editor.latex_around_caret(), ("2+".into(), "x".into()));
}

#[test]
fn speech_reads_structure_aloud() {
    let editor = Editor::from_latex("\\frac{1}{2}+x^{2}");
    assert_eq!(editor.speech(), "start fraction 1 over 2 end fraction plus x to the power 2 end power");
}

#[test]
fn rendered_rows_carry_their_path_for_hit_testing() {
    use mathfield::html::{format_path, parse_path};
    let editor = Editor::from_latex("\\frac{a}{b}");
    let html = mathfield::html::render(&editor, false);
    assert!(html.contains("data-path=\"\""));
    assert!(html.contains("data-path=\"0.0\"") && html.contains("data-path=\"0.1\""));
    let path = parse_path("3.0/1.1").unwrap();
    assert_eq!(format_path(&path), "3.0/1.1");
    assert!(parse_path("x.y").is_none());
}

#[test]
fn writing_a_template_lands_in_its_first_blank() {
    let mut editor = Editor::new();
    editor.type_text("x+");
    assert!(editor.write_into_blank("\\int_{}^{}\\frac{}{}"));
    editor.type_char('a');
    assert_eq!(editor.latex(), "x+\\int_{a}\\frac{}{}");
    let mut plain = Editor::new();
    assert!(!plain.write_into_blank("2x"));
    assert_eq!(plain.cursor.offset, 2);
}

#[test]
fn spaces_are_kept_and_separate_words() {
    assert_eq!(typed("a b"), "a\\ b");
    let mut editor = app_editor();
    editor.type_text("for 0");
    assert_eq!(editor.latex(), "for\\ 0");
    let mut editor = Editor::from_latex("a\\ b\\ c");
    assert_eq!(editor.latex(), "a\\ b\\ c");
    editor.move_to_end();
    editor.backspace();
    editor.backspace();
    assert_eq!(editor.latex(), "a\\ b");
}

#[test]
fn a_word_is_read_afresh_as_letters_are_added() {
    let mut options = mathfield::Options::default().with_words("pi sqrt", "vector vectorfield arc length arclength sin sinh");
    options.break_out_of_scripts = String::new();
    let typed = |text: &str| {
        let mut e = Editor::with_options(options.clone());
        e.type_text(text);
        e.latex()
    };
    assert_eq!(typed("vectorfield"), "\\operatorname{vectorfield}");
    assert_eq!(typed("vector"), "\\operatorname{vector}");
    assert_eq!(typed("arclength"), "\\operatorname{arclength}");
    assert_eq!(typed("arc"), "\\operatorname{arc}");
    assert_eq!(typed("sinx"), "\\sin x");
    assert_eq!(typed("sinh"), "\\sinh");
    assert_eq!(typed("xsin"), "x\\sin");
}

#[test]
fn a_typed_word_can_be_taken_back_out_even_when_it_became_one_node() {
    let mut editor = app_editor();
    editor.type_text("x+mean");
    editor.erase_letters(4);
    assert_eq!(editor.latex(), "x+");
    let mut editor = app_editor();
    editor.type_text("2sinh");
    editor.erase_letters(2);
    assert_eq!(editor.latex(), "2si");
}

#[test]
fn words_move_over_names_numbers_and_whole_structures() {
    let mut editor = Editor::new();
    editor.type_text("abc+12/3");
    editor.move_right();
    editor.type_text("+x_1");
    assert_eq!(editor.latex(), "abc+\\frac{12}{3}+x_{1}");
    editor.move_to_start();
    editor.move_word_right();
    editor.type_text("!");
    assert_eq!(editor.latex(), "abc!+\\frac{12}{3}+x_{1}");
    // An operator run is one word and the fraction another; the caret never enters it.
    editor.move_word_right();
    editor.move_word_right();
    editor.type_text("?");
    assert_eq!(editor.latex(), "abc!+\\frac{12}{3}?+x_{1}");
    // A name keeps its subscript.
    editor.move_to_end();
    editor.move_word_left();
    editor.type_text("y");
    assert_eq!(editor.latex(), "abc!+\\frac{12}{3}?+yx_{1}");
}

#[test]
fn deleting_a_word_takes_the_run_before_the_caret() {
    let mut editor = Editor::new();
    editor.type_text("2+abc");
    assert!(editor.delete_word_left());
    assert_eq!(editor.latex(), "2+");
    assert!(editor.delete_word_left());
    assert_eq!(editor.latex(), "2");
    editor.move_to_start();
    assert!(editor.delete_word_right());
    assert_eq!(editor.latex(), "");
    // At the very start there is nothing before the caret.
    assert!(!editor.delete_word_left());
}

#[test]
fn selecting_by_word_and_to_either_end() {
    let mut editor = Editor::new();
    editor.type_text("ab+cd");
    editor.move_to_start();
    editor.select_word_right();
    assert_eq!(editor.selected_latex().as_deref(), Some("ab"));
    editor.select_to_end();
    assert_eq!(editor.selected_latex().as_deref(), Some("ab+cd"));
    editor.move_to_end();
    editor.select_to_start();
    assert_eq!(editor.selected_latex().as_deref(), Some("ab+cd"));
}

#[test]
fn rendering_spaces_atoms_the_way_tex_does() {
    let html = |latex: &str| mathfield::html::render(&Editor::from_latex(latex), false);
    // Spacing is an `mspace.mf-sp` between atoms (the browser's operator dictionary is off).
    let gaps = |h: &str| h.matches("class=\"mf-sp\"").count();
    let width = |h: &str| h.split("mf-sp\" width=\"").nth(1).unwrap().split("em").next().unwrap().to_string();
    // A sign at the start is not an infix; a plus between operands has medium space.
    assert_eq!(gaps(&html("-3")), 0, "{}", html("-3"));
    assert_eq!(width(&html("a+b")), "0.2222");
    assert_eq!(width(&html("a=b")), "0.2778");
    // A sign after a relation is a sign too.
    assert_eq!(gaps(&html("a=-b")), 2, "{}", html("a=-b"));
    // No space before a comma, a thin one after; none between an operator name and its bracket.
    assert_eq!(gaps(&html("a,b")), 1);
    assert_eq!(gaps(&html("\\sin(x)")), 0, "{}", html("\\sin(x)"));
    assert_eq!(width(&html("\\sin x")), "0.1667");
    // None inside a script.
    assert_eq!(gaps(&html("x^{a+b}")), 0, "{}", html("x^{a+b}"));
    // Every operator carries explicit zero spacing, so the browser's own never applies.
    assert!(html("a+b").contains("lspace=\"0\" rspace=\"0\""));
}

#[test]
fn rendering_groups_a_node_with_its_scripts() {
    let html = |latex: &str| mathfield::html::render(&Editor::from_latex(latex), false);
    // One element holds the base and its scripts, and says how many nodes it stands for.
    assert!(html("x^2").contains("<msup class=\"mf-group\" data-n=\"2\">"), "{}", html("x^2"));
    assert!(html("x_1^2").contains("<msubsup"), "{}", html("x_1^2"));
    // Primes are marks set right after the letter, inside the base, so a script follows them.
    assert!(html("a_n'").contains("<msub") && html("a_n'").contains("data-n=\"3\""), "{}", html("a_n'"));
    assert!(html("f'(x)").contains("mf-prime") && !html("f'(x)").contains("<msup"));
    assert!(html("x'^2").contains("<msup") && html("x'^2").contains("data-n=\"3\""), "{}", html("x'^2"));
    // Limits sit under `lim`; a bare script has an empty base.
    assert!(html("\\lim_{x\\to0}x").contains("<munder"), "{}", html("\\lim_{x\\to0}x"));
    // Stretchy fences are in their own row, so they size to that row and nothing else.
    let fenced = html("f\\left(\\frac{a}{b}\\right)");
    assert!(fenced.contains("<mrow class=\"mf-delim\"><mo class=\"mf-fence mf-f-paren\""), "{fenced}");
    assert!(fenced.contains("stretchy=\"true\""), "{fenced}");
    // Around plain text the ordinary glyph; around an exponent a strut sets the size.
    assert!(html("\\left(x\\right)").contains("stretchy=\"false\""));
    assert!(html("\\left(x^2\\right)").contains("<mspace height=\"0.845em\""));
    // Two and three primes are single glyphs.
    assert!(html("y''").contains("\u{2033}") && html("y'''").contains("\u{2034}"));
    // Lower-case Greek is a single letter for the browser to set in italic; capitals are upright.
    assert!(!html("\\alpha").contains("mathvariant"));
    assert!(html("\\Gamma").contains("mathvariant=\"normal\""));
    // An integral always has both limits, so an empty one is a box to click.
    assert!(html("\\int x").contains("largeop") && html("\\int x").contains("<msubsup"));
    assert!(html("\\int_0^1x").contains("<msubsup"));
}

#[test]
fn a_sign_typed_first_belongs_to_the_exponent() {
    let typed_app = |text: &str| {
        let o = mathfield::Options {
            break_out_of_scripts: "+-=<>~,*".into(),
            scripts_require_operand: true,
            ..Default::default()
        };
        let mut e = Editor::with_options(o);
        e.type_text(text);
        e.latex()
    };
    assert_eq!(typed_app("x^-1"), "x^{-1}");
    assert_eq!(typed_app("e^-x+1"), "e^{-x}+1");
    assert_eq!(typed_app("x^2-1"), "x^{2}-1");
    // Typed symbols are the same as their words.
    assert_eq!(typed_app("x≤π"), "x\\le\\pi");
    assert_eq!(typed_app("2×3"), "2\\times3");
}

#[test]
fn bars_nest_and_text_keeps_its_spaces() {
    assert_eq!(typed("||x||"), "\\left|\\left|x\\right|\\right|");
    assert_eq!(typed("|x||y|"), "\\left|x\\right|\\left|y\\right|");
    assert_eq!(typed("|x|"), "\\left|x\\right|");
    let e = Editor::from_latex("\\text{two words}");
    assert_eq!(e.latex(), "\\operatorname{two words}");
    assert!(mathfield::html::render(&e, false).contains("two\u{a0}words"));
    // Spaces outside a \text stay insignificant.
    assert_eq!(Editor::from_latex("a  b").latex(), "ab");
}

#[test]
fn a_slash_divides_a_whole_function_call() {
    assert_eq!(typed("sin(x)/2"), "\\frac{\\sin\\left(x\\right)}{2}");
    assert_eq!(typed("2sin(x)/3"), "\\frac{2\\sin\\left(x\\right)}{3}");
    assert_eq!(typed("ln(x+1)/x"), "\\frac{\\ln\\left(x+1\\right)}{x}");
    // A bare name is not a call; the slash still takes what is before it.
    assert_eq!(typed("x/2"), "\\frac{x}{2}");
}

#[test]
fn mp_types_minus_plus_but_not_inside_words() {
    assert_eq!(typed("a mp b"), "a\\ \\mp\\ b");
    assert_eq!(typed("1mp2"), "1\\mp2");
    assert_eq!(typed("amp"), "amp");
    assert_eq!(typed("temp"), "temp");
    assert_eq!(typed("pm"), "\\pm");
}

#[test]
fn selection_from_inside_structure_to_just_before_it() {
    use mathfield::{Cursor, Step};
    let mut editor = Editor::from_latex("a\\frac{12}{3}b");
    editor.set_cursor(Cursor { path: vec![Step { node: 1, slot: 0 }], offset: 2 });
    editor.extend_to(Cursor { path: vec![], offset: 1 });
    let selection = editor.selection().expect("selection");
    assert_eq!((selection.start, selection.end), (1, 2));
}

#[test]
fn selection_from_before_structure_into_it() {
    use mathfield::{Cursor, Step};
    for (src, at) in [("a\\frac{12}{3}b", 1), ("ab\\frac{12}{3}c", 2)] {
        let mut editor = Editor::from_latex(src);
        editor.set_cursor(Cursor { path: vec![], offset: at });
        editor.extend_to(Cursor { path: vec![Step { node: at, slot: 0 }], offset: 0 });
        let selection = editor.selection().expect("selection");
        assert_eq!((selection.start, selection.end), (at, at + 1));
        // And backwards: anchor after the structure, cursor inside it.
        let mut editor = Editor::from_latex(src);
        editor.set_cursor(Cursor { path: vec![], offset: at + 1 });
        editor.extend_to(Cursor { path: vec![Step { node: at, slot: 0 }], offset: 1 });
        let selection = editor.selection().expect("selection");
        assert_eq!((selection.start, selection.end), (at, at + 1));
    }
}

#[test]
fn tab_skips_earlier_slots_and_reverse_tab_respects_the_caret() {
    let mut editor = Editor::from_latex("\\frac{}{1}+2");
    editor.move_to_end();
    assert!(!editor.move_to_next_blank());
    assert!(editor.move_to_previous_blank());
    editor.type_char('3');
    assert_eq!(editor.latex(), "\\frac{3}{1}+2");
    let mut editor = Editor::from_latex("\\frac{}{}");
    editor.move_to_start();
    assert!(editor.move_to_next_blank());
    assert!(!editor.move_to_previous_blank());
    assert!(editor.move_to_next_blank());
    assert!(editor.move_to_previous_blank());
}

fn app_pasted(text: &str) -> String {
    let mut editor = app_editor();
    editor.paste(text);
    editor.latex()
}

#[test]
fn pasted_ascii_is_typed_and_pasted_latex_is_read() {
    // Plain text goes through the typing rules, exactly as if it had been typed.
    for text in ["x+x", "(cos(t),sin(t)) for 0<=t<=2*pi", "a*b<=c", "2theta", "sin(x)/x"] {
        assert_eq!(app_pasted(text), app_typed(text), "{text}");
    }
    assert_eq!(app_pasted("x^2+sqrt(x)"), "x^{2}+\\sqrt{x}");
    assert_eq!(app_pasted("sqrt(x+1)/2"), "\\frac{\\sqrt{x+1}}{2}");
    assert_eq!(app_pasted("sqrt(sqrt(x)+(1))"), "\\sqrt{\\sqrt{x}+\\left(1\\right)}");
    assert_eq!(app_pasted("cbrt(8)+1"), "\\sqrt[3]{8}+1");
    assert_eq!(app_pasted("sum_(k=1)^n k"), "\\sum_{k=1}^{n}\\ k");
    assert_eq!(app_pasted("int_0^1 x^2"), "\\int_{0}^{1}\\ x^{2}");
    assert_eq!(app_pasted("prod_(i=1)^(2n)i+1"), "\\prod_{i=1}^{2n}i+1");
    // A term ends at the next operator, as in ASCII: x^2/3 is x squared over 3.
    assert_eq!(app_pasted("1/2+3"), "\\frac{1}{2}+3");
    assert_eq!(app_pasted("x^2/3"), "\\frac{x^{2}}{3}");
    assert_eq!(app_pasted("x^2y+1"), "x^{2}y+1");
    assert_eq!(app_pasted("e^-x+1"), "e^{-x}+1");
    assert_eq!(app_pasted("e^(2x)/(a+b)"), "\\frac{e^{2x}}{a+b}");
    assert_eq!(app_pasted("1/2^3+f(x)"), "\\frac{1}{2^{3}}+f\\left(x\\right)");
    assert_eq!(app_pasted("x_1^2"), "x_{1}^{2}");
    assert_eq!(app_pasted("a_n+1"), "a_{n}+1");
    assert_eq!(app_pasted("e^sin(x)+1"), "e^{\\sin\\left(x\\right)}+1");
    assert_eq!(app_pasted("a<=b"), "a\\le b");
    // Blanks and line breaks collapse to one space that separates words.
    assert_eq!(app_pasted("f(x)\n  for   x>0"), app_typed("f(x) for x>0"));
    // Text with a backslash command or a braced script is LaTeX, as a copy from the editor is.
    assert_eq!(app_pasted("\\frac{1}{2}"), "\\frac{1}{2}");
    assert_eq!(app_pasted("x^{2}+1"), "x^{2}+1");
    assert_eq!(app_pasted("x_{1}"), "x_{1}");
}

#[test]
fn pasting_replaces_the_selection_and_copy_round_trips() {
    let mut editor = app_editor();
    editor.type_text("a+b");
    editor.select_all();
    editor.paste("x^2");
    assert_eq!(editor.latex(), "x^{2}");
    // A pasted `(` replaces the selection rather than wrapping it.
    editor.select_all();
    editor.paste("(1)");
    assert_eq!(editor.latex(), "\\left(1\\right)");
    // What the editor copies reads back unchanged.
    let mut source = app_editor();
    source.type_text("sqrt(x)/2+sum_(k=1)^n k");
    let copied = source.latex();
    source.select_all();
    let selected = source.selected_latex().unwrap();
    assert_eq!(selected, copied);
    let mut target = app_editor();
    target.paste(&selected);
    assert_eq!(target.latex(), copied);
}

#[test]
fn a_structure_word_firing_inside_a_longer_word_is_marked_and_backspace_takes_it_back() {
    let marked = |e: &Editor| mathfield::html::render(e, true).contains("mf-conv");
    // `point` is po then an integral, as in Desmos; Backspace restores the letters.
    let mut editor = app_editor();
    editor.type_text("point");
    assert_eq!(editor.latex(), "po\\int");
    assert!(marked(&editor));
    assert!(editor.backspace());
    assert_eq!(editor.latex(), "point");
    assert!(!marked(&editor));
    // `int` at the start of a run may be the start of `integral`: marked too, and the
    // letters can then carry on as the word.
    let mut options = mathfield::Options::default().with_words("sqrt sum prod int", "integral sin");
    options.sum_starts_with_n_equals = true;
    let mut editor = Editor::with_options(options);
    editor.type_text("int");
    assert!(marked(&editor));
    editor.backspace();
    assert_eq!(editor.latex(), "int");
    editor.type_text("egral");
    assert_eq!(editor.latex(), "\\operatorname{integral}");
    // A word that cannot be the start of anything longer is a plain shortcut: no mark.
    let mut editor = app_editor();
    editor.type_text("prod");
    assert!(!marked(&editor));
    editor.backspace();
    assert_eq!(editor.latex(), "");
    // Moving on or typing more ends the offer.
    let mut editor = app_editor();
    editor.type_text("xsqrt");
    assert!(marked(&editor));
    editor.type_text("2");
    assert!(!marked(&editor));
    editor.backspace();
    assert_eq!(editor.latex(), "x\\sqrt{}");
}

#[test]
fn a_pasted_bracketed_term_stays_in_its_slot() {
    for (text, latex) in [
        ("x^(n+1)", "x^{n+1}"),
        ("e^(2*x)", "e^{2\\cdot x}"),
        ("y=2^(x+1)-3", "y=2^{x+1}-3"),
        ("a_(n+1)=a_n+1", "a_{n+1}=a_{n}+1"),
        ("x_(i-1)", "x_{i-1}"),
        ("x^(x1)+2", "x^{x_{1}}+2"),
        ("1/x1+2", "\\frac{1}{x_{1}}+2"),
        ("sqrt(x1)+2", "\\sqrt{x_{1}}+2"),
        ("sum_(n=x1)^(x2) n", "\\sum_{n=x_{1}}^{x_{2}}\\ n"),
    ] {
        assert_eq!(app_pasted(text), latex, "{text}");
    }
}

#[test]
fn a_pasted_bracket_after_a_term_is_a_call_only_after_a_name() {
    for (text, latex) in [
        ("x^2(x+1)", "x^{2}\\left(x+1\\right)"),
        ("sin^2(x)", "\\sin^{2}\\left(x\\right)"),
        ("ln_2(8)", "\\ln_{2}\\left(8\\right)"),
        ("x_1(t)/2", "\\frac{x_{1}\\left(t\\right)}{2}"),
        ("p^k(1-p)", "p^{k}\\left(1-p\\right)"),
        ("1/2(x+1)", "\\frac{1}{2}\\left(x+1\\right)"),
        ("e^sin(x)", "e^{\\sin\\left(x\\right)}"),
        ("1/f(x)", "\\frac{1}{f\\left(x\\right)}"),
        ("1/f'(x)", "\\frac{1}{f'\\left(x\\right)}"),
        ("1/x_1^2", "\\frac{1}{x_{1}^{2}}"),
    ] {
        assert_eq!(app_pasted(text), latex, "{text}");
    }
}

#[test]
fn pasted_names_are_not_split_by_typing_shortcuts() {
    for (text, latex) in [
        ("intersection(a,b)", "\\operatorname{intersection}\\left(a,b\\right)"),
        ("integral(x)", "\\operatorname{integral}\\left(x\\right)"),
        ("point3(1,2,3)", "\\operatorname{point3}\\left(1,2,3\\right)"),
        ("cross(a,b)", "\\operatorname{cross}\\left(a,b\\right)"),
    ] {
        assert_eq!(app_pasted(text), latex, "{text}");
    }
}

#[test]
fn factorials_primes_and_percents_stay_with_their_operand() {
    for (text, latex) in [
        ("n!/2", "\\frac{n!}{2}"),
        ("f'(x)/2", "\\frac{f'\\left(x\\right)}{2}"),
        ("50%/2", "\\frac{50\\%}{2}"),
        ("n!^2", "n!^{2}"),
    ] {
        assert_eq!(app_typed(text), latex, "typed {text}");
        assert_eq!(app_pasted(text), latex, "pasted {text}");
    }
    assert_eq!(app_pasted("n!/k!"), "\\frac{n!}{k!}");
    assert_eq!(app_pasted("x^n!"), "x^{n!}");
}

#[test]
fn a_long_pasted_word_is_read_quickly() {
    let word = "lorem".repeat(120);
    let started = std::time::Instant::now();
    assert_eq!(app_pasted(&word).len(), word.len());
    assert!(started.elapsed().as_secs() < 30, "{:?}", started.elapsed());
}

#[test]
fn a_separator_leaves_a_denominator_inside_brackets() {
    let app = |text: &str, breaks: &str| {
        let mut editor = Editor::with_options(mathfield::Options { break_out_of_scripts: breaks.into(), ..Default::default() });
        editor.type_text(text);
        editor.latex()
    };
    assert_eq!(app("(a/b,c)", ",;"), "\\left(\\frac{a}{b},c\\right)");
    assert_eq!(app("[1/2,3/4;5]", ",;"), "\\left[\\frac{1}{2},\\frac{3}{4};5\\right]");
    assert_eq!(app("(1/x^2,3)", ",;"), "\\left(\\frac{1}{x^{2}},3\\right)");
    // Brackets inside the denominator hold their own items.
    assert_eq!(app("(1/f(a,b),c)", ",;"), "\\left(\\frac{1}{f\\left(a,b\\right)},c\\right)");
    // Outside brackets there is no next item, and with a decimal comma it belongs to the number.
    assert_eq!(app("1/2,3", ",;"), "\\frac{1}{2,3}");
    assert_eq!(app("(1/2,5)", ";"), "\\left(\\frac{1}{2,5}\\right)");
}
