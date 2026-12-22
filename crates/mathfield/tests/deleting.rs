//! Keys that edit around structures: one-sided brackets, empty slots, selections and words.
//! Each case is typed keys and the LaTeX they leave. In the keys `←→↑↓` move, `⇤⇥` go to
//! either end, `⌫⌦` delete, `◁▷` extend the selection and `⊛` selects everything.
use mathfield::{Editor, Options};

fn app() -> Editor {
    let mut options = Options::default().with_words(
        "alpha beta delta theta eta tau mu xi pi psi phi sqrt sum prod int nthroot cbrt infinity infty cross",
        "sin cos tan sinh ln log abs exp mean normaldist integral integrate product",
    );
    options.auto_subscript_numerals = true;
    options.scripts_require_operand = true;
    options.break_out_of_scripts = "+-=<>~,*:;≤≥≠≈×÷±→".into();
    options.sum_starts_with_n_equals = true;
    Editor::with_options(options)
}

fn press(editor: &mut Editor, keys: &str) {
    for key in keys.chars() {
        match key {
            '←' => { editor.move_left(); },
            '→' => { editor.move_right(); },
            '↑' => { editor.move_up(); },
            '↓' => { editor.move_down(); },
            '⇤' => editor.move_to_start(),
            '⇥' => editor.move_to_end(),
            '⌫' => { editor.backspace(); },
            '⌦' => { editor.delete(); },
            '◁' => { editor.select_left(); },
            '▷' => { editor.select_right(); },
            '⊛' => editor.select_all(),
            c => editor.type_char(c),
        }
    }
}

#[track_caller]
fn check(cases: &[(&str, &str)]) {
    for (keys, latex) in cases {
        let mut editor = app();
        press(&mut editor, keys);
        assert_eq!(editor.latex(), *latex, "{keys}");
        // What it writes is what it holds.
        assert_eq!(Editor::from_latex(latex).root, editor.root, "{keys} read back");
    }
}

#[test]
fn either_bracket_can_be_deleted_and_the_contents_stay() {
    check(&[
        ("(x+1⇤→⌫", "x+1"),
        ("(x+1⌦", "x+1"),
        ("(x+1)⇤⌦", "x+1"),
        // Behind the closing bracket Backspace steps in, so one more edit goes on inside.
        ("(x+1)⌫y", "\\left(x+1y\\right)"),
        ("((x)⇤→⌫", "\\left(x\\right)"),
        ("[1,2⇤→⌫", "1,2"),
        ("|x|⇤⌦", "x"),
        ("(⌫", ""),
        ("x)⌫", "x"),
        ("2(x+1)⇤→⌦3", "23x+1"),
    ]);
}

#[test]
fn a_bracket_typed_on_one_side_finds_the_other() {
    check(&[
        // Opened in front of what is already there, then closed after it.
        ("x+1⇤(⇥)", "\\left(x+1\\right)"),
        ("x+1)⇤(", "\\left(x+1\\right)"),
        ("x+1)⇤(⌫", "x+1"),
        ("f()+1)", "f\\left(\\right)+1)"),
        // A closer typed inside leaves the rest outside.
        ("(x+1←←)", "\\left(x\\right)+1"),
        ("[1,2,3]←←←]", "\\left[1,2\\right],3"),
        ("(1/2←)", "\\left(\\frac{1}{2}\\right)"),
        ("x+1)^2", "x+1)^{2}"),
    ]);
}

#[test]
fn bars_open_after_an_operator_and_close_after_an_operand() {
    check(&[
        ("|x+|y||", "\\left|x+\\left|y\\right|\\right|"),
        ("|u-|v||+1", "\\left|u-\\left|v\\right|\\right|+1"),
        ("||x|-7|", "\\left|\\left|x\\right|-7\\right|"),
        ("|x||y|", "\\left|x\\right|\\left|y\\right|"),
    ]);
}

#[test]
fn an_empty_part_goes_alone() {
    check(&[
        ("12/⌫", "12"),
        ("12/⌫3", "123"),
        ("/2←⌫", "\\frac{2}{}"),
        ("x_1^⌫", "x_{1}"),
        ("x_1^⌫⌫⌫", "x_{}"),
        ("x^2_⌫", "x^{2}"),
        ("x^2_⌦y", "x^{y2}"),
        ("cbrtx←⌫⌫⌫", "\\sqrt{x}"),
        ("cbrt⌫", ""),
        ("sqrtx⇤→⌫", "x"),
        ("sqrtx⌦", "x"),
        ("sqrt⌫", ""),
        ("sqrt⌦", ""),
        ("//⌫⌫", ""),
    ]);
}

#[test]
fn delete_from_the_start_empties_any_script() {
    let mut editor = Editor::from_latex("x_{1}^{2}y");
    editor.move_to_start();
    for _ in 0..8 {
        editor.delete();
    }
    assert!(editor.is_empty(), "{}", editor.latex());
}

#[test]
fn an_automatic_subscript_goes_with_its_digit() {
    check(&[
        ("x1⌫+2", "x+2"),
        ("x1⌫y", "xy"),
        ("x1⌫2", "x_{2}"),
        ("x12⌫y", "x_{1}y"),
        ("x12⌫3", "x_{13}"),
        ("x1◁a", "x_{a}"),
        ("theta1+1", "\\theta_{1}+1"),
        ("mu1=4", "\\mu_{1}=4"),
        ("pi2", "\\pi2"),
        ("x^2←←1", "x_{1}^{2}"),
    ]);
}

#[test]
fn scripts_side_by_side_are_one() {
    check(&[
        ("x1←←^2", "x_{1}^{2}"),
        ("x^2→y^3←←⌫", "x^{23}"),
        ("x^2→y_3←←⌫", "x_{3}^{2}"),
        // Right leaves an exponent past its subscript.
        ("x_1^2→y", "x_{1}^{2}y"),
        ("x_1^2→/3", "\\frac{x_{1}^{2}}{3}"),
    ]);
}

#[test]
fn keys_typed_over_a_selection_apply_to_it() {
    check(&[
        ("a+b⊛/c", "\\frac{a+b}{c}"),
        ("a+b⊛^2", "\\left(a+b\\right)^{2}"),
        ("a⊛^2", "a^{2}"),
        ("12⊛^2", "12^{2}"),
        ("a+b⊛)", "\\left(a+b\\right)"),
        ("a+b⊛]", "\\left[a+b\\right]"),
        // An exponent is never cut off from its base.
        ("2x^2→◁(", "2\\left(x^{2}\\right)"),
        ("a+b⊛x", "x"),
    ]);
    let mut editor = app();
    press(&mut editor, "a+b⊛\u{8}");
    assert_eq!(editor.latex(), "a+b", "a control character is not text");
}

#[test]
fn squaring_brackets_what_needs_it() {
    for (keys, latex) in [
        ("x+1⊛", "\\left(x+1\\right)^{2}"),
        ("x", "x^{2}"),
        ("x1", "x_{1}^{2}"),
        ("2^3→", "\\left(2^{3}\\right)^{2}"),
        ("", ""),
    ] {
        let mut editor = app();
        press(&mut editor, keys);
        editor.square();
        assert_eq!(editor.latex(), latex, "{keys}");
        editor.type_char('y');
        assert_eq!(editor.latex(), format!("{latex}y"), "{keys} then y");
    }
}

#[test]
fn spaces_before_a_slash_or_script_do_not_cut_off_the_operand() {
    check(&[
        ("x /2", "\\frac{x}{2}"),
        ("x ^2", "x^{2}"),
        ("(a+b) /c", "\\frac{\\left(a+b\\right)}{c}"),
        ("[1...n/2]", "\\left[1...\\frac{n}{2}\\right]"),
        ("/5", "\\frac{5}{}"),
        ("x^2!=3", "x^{2}\\ne3"),
        ("x^2:1", "x^{2}:1"),
    ]);
}

#[test]
fn words_are_read_as_meant() {
    check(&[
        ("sintheta", "\\sin\\theta"),
        ("sint", "\\sin t"),
        ("sintau", "\\sin\\tau"),
        ("sinint", "\\sin\\int"),
        ("absin(x)", "ab\\sin\\left(x\\right)"),
        ("psin(x)", "p\\sin\\left(x\\right)"),
        ("xint", "x\\int"),
        ("xinfinity", "x\\infty"),
        ("sn←i", "\\sin"),
        ("si+n←⌫", "\\sin"),
        ("sinh⌫", "\\sin"),
        ("sin⌫", "si"),
        ("log2(8)", "\\operatorname{log2}\\left(8\\right)"),
        ("log10(100)", "\\operatorname{log10}\\left(100\\right)"),
        ("log2x", "\\log2x"),
        ("a=b←←<", "a\\le b"),
    ]);
    let mut editor = app();
    editor.type_char('p');
    editor.write("\\operatorname{mean}");
    editor.type_char('q');
    assert_eq!(editor.latex(), "p\\operatorname{mean}q");
}

#[test]
fn sum_limits_can_be_typed_in_full() {
    check(&[
        ("sum_n=1^5", "\\sum_{n=1}^{5}"),
        ("sumk=1^5", "\\sum_{k=1}^{5}"),
        ("sum1^5", "\\sum_{n=1}^{5}"),
        ("sum1^5_2", "\\sum_{n=12}^{5}"),
    ]);
}

#[test]
fn look_alike_characters_are_the_ones_meant() {
    check(&[
        ("f’", "f'"),
        ("３＋２", "3+2"),
        ("a—b", "a-b"),
        ("x²+1", "x^{2}+1"),
        ("x₁", "x_{1}"),
        ("√9", "\\sqrt{9}"),
        ("½", "\\frac{1}{2}"),
        ("x\u{200b}y", "xy"),
    ]);
}

#[test]
fn up_and_down_enter_and_leave_scripts() {
    check(&[
        ("x^2↓+1", "x^{2}+1"),
        ("x_a↑y", "x_{a}y"),
        ("x^2→↑3", "x^{23}"),
        ("1/2→↓3", "\\frac{1}{23}"),
    ]);
}

#[test]
fn written_latex_leaves_an_automatic_subscript() {
    let mut editor = app();
    press(&mut editor, "x1");
    editor.write("\\pi");
    assert_eq!(editor.latex(), "x_{1}\\pi");
}

#[test]
fn shift_arrows_step_over_a_structure_whole() {
    let mut editor = Editor::from_latex("\\frac{12}{34}5");
    press(&mut editor, "⇤▷▷");
    assert_eq!(editor.selected_latex().as_deref(), Some("\\frac{12}{34}5"));
    press(&mut editor, "◁◁");
    assert!(!editor.has_selection());
    // From inside a slot the way back is the way out.
    let mut editor = app();
    press(&mut editor, "(x");
    let start = editor.cursor.clone();
    press(&mut editor, "▷◁");
    assert_eq!(editor.cursor, start);
}

fn nests(key: &str) {
    let mut editor = app();
    press(&mut editor, &key.repeat(600));
    assert!(editor.cursor.path.len() <= mathfield::model::MAX_DEPTH, "{key}");
    editor.latex();
    editor.speech();
    mathfield::html::render(&editor, true);
}

#[test]
fn nested_brackets_stop_before_the_stack_does() {
    nests("(");
}

#[test]
fn nested_exponents_stop_before_the_stack_does() {
    nests("x^");
}

#[test]
fn nested_fractions_stop_before_the_stack_does() {
    nests("1/");
}

#[test]
fn nested_roots_stop_before_the_stack_does() {
    nests("√");
}

#[test]
fn nested_bars_stop_before_the_stack_does() {
    nests("|");
}

#[test]
fn wrapping_again_and_again_stops_too() {
    let mut editor = app();
    press(&mut editor, "x");
    for _ in 0..400 {
        press(&mut editor, "⊛(");
    }
    editor.latex();
}
