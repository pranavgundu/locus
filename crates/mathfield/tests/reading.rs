//! LaTeX from elsewhere: what the reader makes of commands the editor never writes itself.
use mathfield::latex::{self, read_within};
use mathfield::model::MAX_DEPTH;
use mathfield::{Editor, Node, Row};

fn read(source: &str) -> String {
    let once = latex::write(&latex::read(source));
    assert_eq!(latex::write(&latex::read(&once)), once, "unstable: {source}");
    once
}

fn all(cases: &[(&str, &str)]) {
    for (source, want) in cases {
        assert_eq!(read(source), *want, "{source}");
    }
}

fn depth(row: &Row) -> usize {
    let below = |n: &Node| (0..n.slot_count()).map(|i| 1 + depth(n.slot(i).unwrap())).max().unwrap_or(0);
    row.iter().map(below).max().unwrap_or(0)
}

#[test]
fn floors_and_ceilings_keep_their_meaning() {
    all(&[
        ("\\left\\lfloor b\\right\\rfloor+1", "\\operatorname{floor}\\left(b\\right)+1"),
        ("\\left\\lceil b\\right\\rceil", "\\operatorname{ceil}\\left(b\\right)"),
        ("\\lfloor b\\rfloor+1", "\\operatorname{floor}\\left(b\\right)+1"),
        ("\\lceil\\frac{1}{2}\\rceil", "\\operatorname{ceil}\\left(\\frac{1}{2}\\right)"),
        ("\\left(\\lfloor b\\right)+1", "\\left(\\operatorname{floor}\\left(b\\right)\\right)+1"),
    ]);
}

#[test]
fn a_name_keeps_its_subscript() {
    all(&[
        ("\\operatorname{speed_{at}}\\left(t\\right)", "\\operatorname{speed}_{at}\\left(t\\right)"),
        ("\\operatorname{speed_at}\\left(t\\right)", "\\operatorname{speed}_{at}\\left(t\\right)"),
        ("\\operatorname{indefinite_{integral}}", "\\operatorname{indefinite}_{integral}"),
        ("\\operatorname{\\alpha}", "\\alpha"),
        ("\\mathrm{d}x", "\\operatorname{d}x"),
        ("\\operatorname*{argmax}x", "\\operatorname{argmax}x"),
    ]);
}

#[test]
fn text_is_kept_as_characters() {
    let words = |source: &str, want: &str| {
        let doc = latex::read(source);
        assert_eq!(doc, vec![Node::Func(want.into())], "{source}");
    };
    words("\\text{a_b}", "a_b");
    words("\\text{x^2}", "x^2");
    words("\\text{a\\,b}", "a b");
    words("\\operatorname{a\\ b}", "a b");
    words("\\text{50\\% of {all} \\alpha}", "50% of all α");
    for source in ["\\text{a_b}", "\\text{x^2}", "\\text{\\\\x}", "\\text{\\{\\}}", "\\text1{ x", "\\text{", "\\text{}"] {
        let doc = latex::read(source);
        assert_eq!(latex::read(&latex::write(&doc)), doc, "{source}");
        assert!(!latex::write(&doc).contains('\u{a0}'), "{source}");
    }
}

#[test]
fn sizing_bar_and_relation_commands_are_read() {
    all(&[
        ("\\bigl(b\\bigr)+1", "\\left(b\\right)+1"),
        ("\\Big[1,2\\Big]", "\\left[1,2\\right]"),
        ("\\lvert b\\rvert", "|b|"),
        ("\\left(a\\middle|b\\right)", "\\left(a|b\\right)"),
        ("b\\lt3", "b<3"),
        ("b\\gt3", "b>3"),
        ("b\\>+1", "b\\:+1"),
        ("a\\thinspace b", "a\\,b"),
        ("a\\bmod b", "a\\operatorname{mod}b"),
        ("\\binom{n}{k}", "\\operatorname{nCr}\\left(n,k\\right)"),
        ("{\\color{red}x}+\\textcolor{red}{y}", "x+y"),
        ("{a+1\\over b}+2", "\\frac{a+1}{b}+2"),
        ("a\\*b", "a\\cdot b"),
        ("y~x", "y\\sim x"),
    ]);
}

#[test]
fn fences_that_are_invisible_stray_or_unclosed() {
    all(&[
        ("\\left\\{x\\right.", "\\left\\{x\\right\\}"),
        ("\\left.x\\right|", "\\left|x\\right|"),
        ("\\left.x\\right.+1", "x+1"),
        ("x\\right)+1", "x)+1"),
        ("\\left(a\\right)\\right)", "\\left(a\\right))"),
        ("\\frac{\\left(1}{2}", "\\frac{\\left(1\\right)}{2}"),
        ("\\left(\\frac{1\\right)}{2}", "\\left(\\frac{1)}{2}\\right)"),
        ("\\left]1,2\\right[", "\\left]1,2\\right["),
        ("\\left{x\\right}", "\\left\\{x\\right\\}"),
    ]);
}

#[test]
fn loose_brackets_pair_up_only_when_the_whole_row_balances() {
    all(&[
        ("(\\frac{1}{2})^2", "\\left(\\frac{1}{2}\\right)^{2}"),
        ("f(x)+[1,2)", "f\\left(x\\right)+\\left[1,2\\right)"),
        ("\\{x>0:(1+2)\\}", "\\left\\{x>0:\\left(1+2\\right)\\right\\}"),
        ("(x", "(x"),
        ("x)", "x)"),
        ("(a)+b)", "(a)+b)"),
        ("(a\\}", "(a\\}"),
    ]);
}

#[test]
fn scripts_take_wrapped_arguments_and_primes_are_marks() {
    all(&[
        ("x^\\mathbf{2}", "x^{2}"),
        ("x^\\mathbf2+1", "x^{2}+1"),
        ("f^\\prime(x)", "f'\\left(x\\right)"),
        ("f^{\\prime\\prime}", "f''"),
        ("x^^2", "x^{}^{2}"),
        ("\\frac^2", "\\frac{}{}^{2}"),
        ("a\\^b", "a\\^b"),
    ]);
}

#[test]
fn environments_become_what_the_engine_reads() {
    all(&[
        (
            "\\begin{pmatrix}1&2\\\\3&\\frac{4}{5}\\end{pmatrix}+1",
            "\\operatorname{matrix}\\left(\\left[\\left[1,2\\right],\\left[3,\\frac{4}{5}\\right]\\right]\\right)+1",
        ),
        (
            "\\begin{vmatrix}1&2\\\\3&4\\\\\\end{vmatrix}",
            "\\det\\left(\\operatorname{matrix}\\left(\\left[\\left[1,2\\right],\\left[3,4\\right]\\right]\\right)\\right)",
        ),
        (
            "y=\\begin{cases}x, & x>0\\\\ -x & \\text{if } x<0 \\\\ 0 & \\text{otherwise}\\end{cases}",
            "y=\\left\\{x>0:x,x<0:-x,0\\right\\}",
        ),
        ("\\begin{align*}y&=x\\end{align*}", "y=x"),
        ("\\left[\\begin{array}{cc}1&2\\\\3&4\\end{array}\\right]", "\\left[\\left[1,2\\right],\\left[3,4\\right]\\right]"),
        ("\\begin{pmatrix}1&2", "\\operatorname{matrix}\\left(\\left[\\left[1,2\\right]\\right]\\right)"),
    ]);
}

#[test]
fn math_delimiters_around_the_whole_text_are_dropped() {
    all(&[
        ("$b^2$", "b^{2}"),
        ("$$b$$", "b"),
        ("\\(x^2\\)", "x^{2}"),
        ("\\[\\frac{1}{2}\\]", "\\frac{1}{2}"),
        ("\\$5", "\\$5"),
        ("\\$5\\$", "\\$5\\$"),
    ]);
}

#[test]
fn deep_input_stops_nesting_instead_of_overflowing() {
    for unit in ["(", "\\left(", "\\frac{1}{", "{", "\\sqrt", "\\sqrt[", "x^{", "\\frac", "\\lfloor ", "a\\over ", "\\begin{matrix}", "\\binom", "\\operatorname{\\sqrt{", "[(", "\\mathbf"] {
        let doc = latex::read(&unit.repeat(2000));
        assert!(depth(&doc) <= MAX_DEPTH, "{unit}: {}", depth(&doc));
        let editor = Editor::from_latex(&latex::write(&doc));
        let _ = (editor.speech(), mathfield::html::render(&editor, true));
    }
    let balanced = format!("{}x{}", "(".repeat(3000), ")".repeat(3000));
    assert_eq!(read(&balanced), balanced);
    let sized = latex::read(&format!("{}x+1{}+y", "\\left(".repeat(3000), "\\right)".repeat(3000)));
    assert!(depth(&sized) <= MAX_DEPTH);
    assert_eq!(sized.last(), Some(&Node::Char('y')));
    // Inserted deep in a document, only what still fits nests.
    assert_eq!(depth(&read_within(&"\\left(".repeat(50), MAX_DEPTH - 10)), 10);
}

#[test]
fn random_input_reads_to_a_stable_document() {
    let pieces = [
        "x", "1", "(", ")", "[", "]", "{", "}", "^", "_", "\\left", "\\right", "|", ".", "\\frac", "\\sqrt", "[3]", "\\sum",
        "\\int", "\\text{", "\\operatorname{", "a b", "\\\\", "&", "\\begin{matrix}", "\\begin{cases}", "\\end{matrix}",
        "\\lfloor", "\\rfloor", "\\prime", "'", "\\mathbf", "\\over", "\\{", "\\}", "~", "\\ ", "\\pi", "$", "\\color", "\\binom",
        "\\middle", "\\", "*", ",", "\\$", "\\^", "\\limits",
    ];
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    for _ in 0..15_000 {
        let mut source = String::new();
        for _ in 0..12 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            source.push_str(pieces[(seed % pieces.len() as u64) as usize]);
        }
        let doc = latex::read(&source);
        let text = latex::write(&doc);
        assert_eq!(latex::write(&latex::read(&text)), text, "{source}");
    }
}
