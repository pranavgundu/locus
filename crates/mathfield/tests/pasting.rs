//! Pasted text, checked through the LaTeX the document writes.
use mathfield::{Editor, Options};

fn app_editor() -> Editor {
    let mut options = Options::default().with_words(
        "alpha beta theta mu xi pi psi sqrt sum prod int nthroot cbrt infinity infty cross",
        "sin cos tan sinh ln log mean normaldist integral midpoint cumsum abs for with floor",
    );
    options.auto_subscript_numerals = true;
    options.scripts_require_operand = true;
    options.break_out_of_scripts = "+-=<>~,*".into();
    options.sum_starts_with_n_equals = true;
    Editor::with_options(options)
}

fn pasted_after(typed: &str, text: &str) -> String {
    let mut editor = app_editor();
    editor.type_text(typed);
    editor.paste(text);
    editor.latex()
}

fn check(cases: &[(&str, &str)]) {
    let wrong: Vec<String> = cases
        .iter()
        .filter_map(|(text, latex)| {
            let got = pasted_after("", text);
            (got != *latex).then(|| format!("{text}\n   got {got}\n  want {latex}"))
        })
        .collect();
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

#[test]
fn blanks_around_a_mark_do_not_hide_its_operands() {
    check(&[
        ("x ^ 2 + 1", "x^{2}\\ +\\ 1"),
        ("1 / 2", "\\frac{1}{2}"),
        ("y = x / 2", "y\\ =\\ \\frac{x}{2}"),
        ("(1+2) / 3", "\\frac{\\left(1+2\\right)}{3}"),
        ("1/ 2+1", "\\frac{1}{2}+1"),
        ("x _1", "x_{1}"),
    ]);
}

#[test]
fn a_term_can_start_with_any_value() {
    check(&[
        ("1/.5+1", "\\frac{1}{.5}+1"),
        ("1/|a|+1", "\\frac{1}{\\left|a\\right|}+1"),
        ("1/|a-|b||+1", "\\frac{1}{\\left|a-\\left|b\\right|\\right|}+1"),
        ("1/[1,2]+1", "\\frac{1}{\\left[1,2\\right]}+1"),
        ("1/L[2]+1", "\\frac{1}{L\\left[2\\right]}+1"),
        ("2/π+1", "\\frac{2}{\\pi}+1"),
        ("1/√4+1", "\\frac{1}{\\sqrt{4}}+1"),
        ("2/sin^2(1)+1", "\\frac{2}{\\sin^{2}\\left(1\\right)}+1"),
        ("1/-x+1", "\\frac{1}{-x}+1"),
        ("d/dx(x^2)", "\\frac{d}{dx}\\left(x^{2}\\right)"),
        ("d^2/dx^2(y)", "\\frac{d^{2}}{dx^{2}}\\left(y\\right)"),
        ("1/2^3^2+1", "\\frac{1}{2^{3^{2}}}+1"),
        ("[1...n/2]", "\\left[1...\\frac{n}{2}\\right]"),
    ]);
}

#[test]
fn numbers_with_exponents_stay_numbers() {
    check(&[
        ("1e5", "1e5"),
        ("2E10", "2E10"),
        ("6.02e23+1", "6.02e23+1"),
        ("1/2e3+1", "\\frac{1}{2e3}+1"),
        ("x^1.5e-3+1", "x^{1.5e-3}+1"),
        ("2e+x", "2e+x"),
    ]);
}

#[test]
fn code_names_are_read_whole() {
    check(&[
        ("asin(1)", "\\operatorname{asin}\\left(1\\right)"),
        ("log10(100)", "\\operatorname{log10}\\left(100\\right)"),
        ("log2(8)+1", "\\operatorname{log2}\\left(8\\right)+1"),
        ("cumsum(L)", "\\operatorname{cumsum}\\left(L\\right)"),
        ("midpoint(A,B)", "\\operatorname{midpoint}\\left(A,B\\right)"),
        ("sum(n^2,n,1,4)", "\\operatorname{sum}\\left(n^{2},n,1,4\\right)"),
        ("int(t^2,t,0,1)+1", "\\int_{0}^{1}t^{2}dt+1"),
        ("nthroot(27,3)+1", "\\sqrt[3]{27}+1"),
        ("set point to 3", "set\\ point\\ to\\ 3"),
    ]);
}

#[test]
fn roots_and_operators_take_only_their_own_part() {
    check(&[
        ("xsqrt(2)+1", "x\\sqrt{2}+1"),
        ("sqrt 2 + 1", "\\sqrt{2}\\ +\\ 1"),
        ("sqrt(x", "\\sqrt{x}"),
        ("1/(2x", "\\frac{1}{2x}"),
        ("e^(x", "e^{x}"),
        ("sqrt", "\\sqrt{}"),
        ("sum", "\\sum_{n=}"),
        ("int x dx", "\\int\\ x\\ dx"),
        ("∫_0^1 x", "\\int_{0}^{1}\\ x"),
        ("∑ₙ₌₁⁵ n", "\\sum_{n=1}^{5}\\ n"),
    ]);
}

#[test]
fn a_structure_does_not_join_the_letters_before_the_caret() {
    assert_eq!(pasted_after("a+b+x", "int_0^1 t"), "a+b+x\\int_{0}^{1}\\ t");
    assert_eq!(pasted_after("y=2+.", "sum_(k=1)^n k"), "y=2+.\\sum_{k=1}^{n}\\ k");
    assert_eq!(pasted_after("y=3.", "sqrt(x+1)+7"), "y=3.\\sqrt{x+1}+7");
    // The operator just typed takes pasted limits.
    assert_eq!(pasted_after("int", "_0^1 x"), "\\int_{0}^{1}\\ x");
    assert_eq!(pasted_after("sum", "_(k=1)^5 k"), "\\sum_{k=1}^{5}\\ k");
}

#[test]
fn a_mark_after_an_automatic_subscript_still_takes_one_term() {
    check(&[
        ("x1/2+3", "\\frac{x_{1}}{2}+3"),
        ("x1/x2+x3", "\\frac{x_{1}}{x_{2}}+x_{3}"),
        ("x1^2y", "x_{1}^{2}y"),
    ]);
}

#[test]
fn typographic_text_is_read_as_mathematics() {
    check(&[
        ("x²+1", "x^{2}+1"),
        ("x₁₂+y", "x_{12}+y"),
        ("e⁻ˣ", "e^{-x}"),
        ("√(x+1)+∛8", "\\sqrt{x+1}+\\sqrt[3]{8}"),
        ("½+1", "\\frac{1}{2}+1"),
        ("f’(2)", "f'\\left(2\\right)"),
        ("2—1", "2-1"),
        ("a∙b", "a\\cdot b"),
        ("\u{feff}x\u{200b}+1", "x+1"),
        ("３＋２", "3+2"),
        ("x**2+1", "x^{2}+1"),
        ("x ** 2", "x^{2}"),
        ("x==1", "x=1"),
    ]);
}

#[test]
fn latex_loses_its_delimiters_and_keeps_whole_numbers() {
    check(&[
        ("$x^2$", "x^{2}"),
        ("$$\\frac{1}{2}$$", "\\frac{1}{2}"),
        ("\\(x^2\\)", "x^{2}"),
        ("\\[\\frac{1}{2}\\]", "\\frac{1}{2}"),
        ("2^10\\cdot2", "2^{10}\\cdot2"),
        ("x_10^{2}", "x_{10}^{2}"),
    ]);
    assert_eq!(pasted_after("x1", "\\pi"), "x_{1}\\pi");
    assert_eq!(pasted_after("x^2", "+\\pi"), "x^{2}+\\pi");
    assert_eq!(pasted_after("x^2", "\\cdot\\pi"), "x^{2}\\cdot\\pi");
    assert_eq!(pasted_after("x^2", "\\left(a\\right)"), "x^{2\\left(a\\right)}");
}

#[test]
fn huge_pastes_do_not_nest_without_end() {
    // The levels the limit allows need more than a test thread's stack in a debug build.
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(|| {
            for unit in ["(", "sqrt(", "1/(", "x^(", "2^", "|", "√", "int_(", "a", "[(", "nthroot("] {
                let mut editor = app_editor();
                editor.paste(&unit.repeat(600));
                assert!(editor.cursor.path.len() <= mathfield::model::MAX_DEPTH + 1, "{unit}");
                editor.latex();
            }
        })
        .unwrap()
        .join()
        .unwrap();
}
