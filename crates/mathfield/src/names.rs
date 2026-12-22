//! The vocabulary the editor knows: named symbols and operator names, with the glyph
//! each is drawn as and the LaTeX command each is written as.

/// `(name, glyph)` for symbols written `\name` in LaTeX.
pub const SYMBOLS: &[(&str, &str)] = &[
    ("alpha", "α"), ("beta", "β"), ("gamma", "γ"), ("delta", "δ"), ("epsilon", "ϵ"),
    ("varepsilon", "ε"), ("zeta", "ζ"), ("eta", "η"), ("theta", "θ"), ("vartheta", "ϑ"),
    ("iota", "ι"), ("kappa", "κ"), ("lambda", "λ"), ("mu", "μ"), ("nu", "ν"), ("xi", "ξ"),
    ("pi", "π"), ("varpi", "ϖ"), ("rho", "ρ"), ("varrho", "ϱ"), ("sigma", "σ"), ("tau", "τ"),
    ("upsilon", "υ"), ("phi", "ϕ"), ("varphi", "φ"), ("chi", "χ"), ("psi", "ψ"), ("omega", "ω"),
    ("Gamma", "Γ"), ("Delta", "Δ"), ("Theta", "Θ"), ("Lambda", "Λ"), ("Xi", "Ξ"), ("Pi", "Π"),
    ("Sigma", "Σ"), ("Upsilon", "Υ"), ("Phi", "Φ"), ("Psi", "Ψ"), ("Omega", "Ω"),
    ("infty", "∞"), ("partial", "∂"), ("nabla", "∇"), ("degree", "°"),
    ("cdot", "·"), ("times", "×"), ("div", "÷"), ("pm", "±"), ("mp", "∓"),
    ("le", "≤"), ("ge", "≥"), ("ne", "≠"), ("approx", "≈"), ("to", "→"), ("ldots", "…"),
    ("forall", "∀"), ("exists", "∃"), ("sim", "∼"), ("varsigma", "ς"), ("in", "∈"),
    ("notin", "∉"), ("subset", "⊂"), ("supset", "⊃"), ("subseteq", "⊆"), ("supseteq", "⊇"), ("cup", "∪"), ("cap", "∩"),
    ("emptyset", "∅"), ("equiv", "≡"), ("cong", "≅"), ("propto", "∝"), ("perp", "⟂"), ("parallel", "∥"),
    ("angle", "∠"), ("therefore", "∴"), ("circ", "∘"), ("hbar", "ℏ"), ("ell", "ℓ"),
];

/// Operator names set upright. `(name, takes the \name form in LaTeX)`: names LaTeX
/// defines are written `\sin`; the rest go through `\operatorname{...}`.
pub const FUNCTIONS: &[(&str, bool)] = &[
    ("sin", true), ("cos", true), ("tan", true), ("sec", true), ("csc", true), ("cot", true),
    ("arcsin", true), ("arccos", true), ("arctan", true), ("sinh", true), ("cosh", true),
    ("tanh", true), ("coth", true), ("ln", true), ("log", true), ("exp", true), ("min", true),
    ("max", true), ("lim", true), ("det", true), ("gcd", true),
    ("arcsec", false), ("arccsc", false), ("arccot", false), ("sech", false), ("csch", false),
    ("asin", false), ("acos", false), ("atan", false), ("sign", false), ("abs", false),
    ("floor", false), ("ceil", false), ("round", false), ("mod", false), ("sqrt", false),
];

pub fn glyph(symbol: &str) -> Option<&'static str> {
    SYMBOLS.iter().find(|(n, _)| *n == symbol).map(|(_, g)| *g)
}

/// The name of the symbol drawn as this character, so typing `≤` or `π` gives the same
/// document as typing `<=` or `pi`.
pub fn name_of(c: char) -> Option<&'static str> {
    let mut buf = [0u8; 4];
    let glyph: &str = c.encode_utf8(&mut buf);
    SYMBOLS.iter().find(|(_, g)| *g == glyph).map(|(n, _)| *n)
}

pub fn is_symbol(name: &str) -> bool {
    glyph(name).is_some()
}

pub fn is_function(name: &str) -> bool {
    FUNCTIONS.iter().any(|(n, _)| *n == name)
}

/// Whether LaTeX has a built-in `\name` for this operator.
pub fn latex_defines(name: &str) -> bool {
    FUNCTIONS.iter().any(|(n, builtin)| *n == name && *builtin)
}

/// The plain character a look-alike stands for: smart quotes and primes, dashes, dots and
/// asterisks used for a product, full-width forms and odd spaces. None for invisible ones.
pub fn plain(c: char) -> Option<char> {
    Some(match c {
        '\u{200b}'..='\u{200d}' | '\u{2060}' | '\u{feff}' | '\u{ad}' => return None,
        '\u{a0}' | '\u{2000}'..='\u{200a}' | '\u{202f}' | '\u{205f}' | '\u{3000}' => ' ',
        '’' | '‘' | '′' => '\'',
        '‐' | '‑' | '‒' | '–' | '—' | '−' => '-',
        '∙' | '•' | '∗' | '⋅' => '*',
        '✕' | '✖' => '×',
        '∕' | '⁄' => '/',
        'µ' => 'μ',
        '∆' => 'Δ',
        '\u{ff01}'..='\u{ff5e}' => char::from_u32(c as u32 - 0xfee0).unwrap_or(c),
        c => c,
    })
}
