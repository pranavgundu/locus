//! The LaTeX reader and writer: canonical text survives a round trip, and the
//! alternatives found in the wild read as the same document.
use mathfield::latex;

fn round_trip(source: &str) -> String {
    latex::write(&latex::read(source))
}

#[test]
fn canonical_text_is_a_fixed_point() {
    for source in [
        "x+2y=3",
        "\\frac{1}{2}",
        "\\frac{x^{2}+1}{\\sqrt{x}}",
        "\\sqrt[3]{x}",
        "x_{1}^{2}",
        "\\left(x+1\\right)^{2}",
        "\\left|x\\right|",
        "\\left[1,2\\right)",
        "\\sum_{n=1}^{10}\\frac{1}{n}",
        "\\int_{0}^{1}xdx",
        "\\sin\\left(x\\right)\\cdot\\pi",
        "\\operatorname{asin}\\left(x\\right)",
        "a\\le b",
    ] {
        assert_eq!(round_trip(source), source, "{source}");
    }
}

#[test]
fn alternative_spellings_read_as_the_canonical_document() {
    let same = |a: &str, b: &str| assert_eq!(round_trip(a), round_trip(b), "{a} vs {b}");
    same("\\dfrac{1}{2}", "\\frac{1}{2}");
    same("\\tfrac12", "\\frac{1}{2}");
    same("x^2", "x^{2}");
    same("x_i^2", "x_{i}^{2}");
    same("x^2_i", "x_{i}^{2}");
    same("\\left\\lvert x\\right\\rvert", "\\left|x\\right|");
    same("\\operatorname{sin}x", "\\sin x");
    same("a\\leq b", "a\\le b");
    same("a\\,b", "a\\,b");
    same("a\\quad b", "a\\quad b");
    same("1 000", "1000");
    same("{x+1}^2", "x+1^{2}");
    same("a\\ast b", "a\\cdot b");
}

#[test]
fn malformed_input_never_panics_and_keeps_what_it_can() {
    for source in [
        "", "{", "}", "\\", "\\frac", "\\frac{1", "x^", "x_", "\\left(", "\\right)", "\\sqrt[",
        "\\unknowncommand", "^^^", "{{{{", "\\left\\right", "\\sum^_", "a\\\\b",
    ] {
        let _ = round_trip(source);
    }
    assert_eq!(round_trip("\\frac{1}{"), "\\frac{1}{}");
    assert_eq!(round_trip("\\left(x"), "\\left(x\\right)");
}

#[test]
fn unknown_commands_keep_their_name_and_wrappers_their_argument() {
    // `\subset` used to keep only its `s`.
    assert_eq!(mathfield::Editor::from_latex("A\\subset B").latex(), "A\\subset B");
    assert_eq!(mathfield::Editor::from_latex("A\\cup B").latex(), "A\\cup B");
    assert_eq!(mathfield::Editor::from_latex("\\frobnicate x").latex(), "\\operatorname{frobnicate}x");
    assert_eq!(mathfield::Editor::from_latex("\\bar{x}+\\vec{F}").latex(), "x+F");
    assert_eq!(mathfield::Editor::from_latex("\\phi+\\varphi").latex(), "\\phi+\\varphi");
}
