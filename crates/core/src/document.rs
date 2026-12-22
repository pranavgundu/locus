use crate::expression::{AngleMode, Context, FunctionDef, RandomMode, Value, evaluate};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExpressionRow {
    pub id: String,
    pub source: String,
    #[serde(default)]
    pub disabled: bool,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Document {
    #[serde(default)]
    pub expressions: Vec<ExpressionRow>,
    /// Suppress geometry without removing definitions used by other rows.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_graphs: Vec<String>,
    /// Color fields keyed by row id: an expression in `x`, `y`, `z` returning a
    /// color, which paints that row's graph vertex by vertex.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub colors: HashMap<String, String>,
    /// Point label templates keyed by row id, resolved by the scene when
    /// they interpolate values with `${expr}`.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub labels: HashMap<String, String>,
    /// Per-row options for `~` regression rows, keyed by row id.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub regressions: HashMap<String, RegressionOptions>,
    /// Ids of the rows that hold a table column, `y_1=[(1),(2),…]`. An item with an error there counts as an
    /// empty cell instead of failing the column (see `SceneRow::cells`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tables: Vec<String>,
    #[serde(default)]
    pub variables: HashMap<String, Value>,

    #[serde(default)]
    pub overrides: HashMap<String, Value>,
    #[serde(default)]
    pub complex_mode: bool,
    #[serde(default)]
    pub random_seed: u64,
    #[serde(default)]
    pub random_mode: RandomMode,
    #[serde(default)]
    pub angle_mode: AngleMode,
    /// Rows are drawn in 3D: `rho=…` is a spherical surface and `r=…` a cylindrical one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub three_d: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RowResult {
    pub id: String,
    pub value: Option<Value>,
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub regression: Option<RegressionSummary>,
}
/// What an evaluation leaves for the next one of an edited document (see
/// [`Document::evaluate_with_memo`]).
pub(crate) struct EvalMemo {
    /// The evaluated document, after its sources were rewritten.
    document: Document,
    function_names: HashSet<String>,
    complex: bool,
    /// Each row's result before graphs were attached.
    stage: Vec<RowResult>,
    context: Context,
    graphs: Vec<crate::graphing::GraphExpression>,
    /// How many rows this evaluation took from the one before.
    reused: usize,
}

impl EvalMemo {
    pub(crate) fn reused(&self) -> usize {
        self.reused
    }
}

/// The rows of a document that an earlier evaluation can answer for.
pub(crate) struct Reuse<'a> {
    memo: &'a EvalMemo,
    /// Per row, the index of the row of the memo's document it is unchanged from.
    clean: Vec<Option<usize>>,
    graphs: HashMap<&'a str, &'a crate::graphing::GraphExpression>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RegressionOptions {
    /// Fit `ln(model)` to `ln(y)` (exponential and power models).
    #[serde(default)]
    pub log_mode: bool,
    /// Name of the published residual list.
    #[serde(default)]
    pub residual_variable: Option<String>,
    /// Parameters from the previous fit, used as the first start.
    #[serde(default)]
    pub warm_start: Vec<crate::nonlinear::NonlinearParameter>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegressionSummary {
    pub parameters: Vec<crate::nonlinear::NonlinearParameter>,
    pub r_squared: f64,
    pub rmse: f64,
    pub sample_count: usize,
    pub converged: bool,
    pub residuals: Vec<Option<f64>>,
    #[serde(default)]
    pub residual_variable: String,
    #[serde(default)]
    pub is_linear: bool,
    /// Pearson r; present only for `y ~ m x + b` style fits.
    #[serde(default)]
    pub correlation_r: Option<f64>,
    /// LaTeX of the fitted model as a function of `x`, for exporting.
    #[serde(default)]
    pub export_source: Option<String>,
    /// The single list the model reads, used to plot residuals against it.
    #[serde(default)]
    pub input_variable: Option<String>,
    /// Standard errors, p-values, intervals and adjusted R² for the parameters.
    #[serde(default)]
    pub diagnostics: Option<crate::diagnostics::RegressionDiagnostics>,
}

pub(crate) fn is_regression(source: &str) -> bool {
    let mut depth = 0i32;
    for c in source.chars() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            '~' if depth == 0 => return true,
            _ => {}
        }
    }
    false
}

/// The first name a fit reads whose definition failed. One that only waited for the result of an earlier fit is
/// worked out here instead.
fn unusable_name(source: &str, failed: &HashMap<&str, &str>, running: &mut Context) -> Option<String> {
    if failed.is_empty() {
        return None;
    }
    let mut names: Vec<String> = split_top_level(source, b'~')
        .into_iter()
        .filter_map(|side| crate::expression::compile(side).ok())
        .flat_map(|ast| transitive_dependencies(&ast, running))
        .filter(|name| failed.contains_key(name.as_str()) && !running.variables.contains_key(name))
        .collect();
    names.sort();
    names.dedup();
    names.into_iter().find(|name| match evaluate(failed[name.as_str()], running) {
        Ok(value) => {
            running.variables.insert(name.clone(), value);
            false
        }
        Err(_) => true,
    })
}

fn mentions_imaginary_unit(source: &str) -> bool {
    let bytes = source.as_bytes();
    let standalone = (0..bytes.len()).any(|k| {
        bytes[k] == b'i'
            && (k == 0 || !(bytes[k - 1].is_ascii_alphabetic() || bytes[k - 1] == b'_'))
            && bytes
                .get(k + 1)
                .is_none_or(|b| !b.is_ascii_alphanumeric() && *b != b'_')
    });
    if !standalone {
        return false;
    }
    let (lhs, body) = assignment(source).unwrap_or(("", source));
    // In `f(i,o)=6/(i+o)` every `i` of the body is the parameter.
    let parameter = lhs
        .split_once('(')
        .and_then(|(_, parameters)| parameters.strip_suffix(')'))
        .is_some_and(|parameters| parameters.split(',').any(|p| p.trim() == "i"));
    if parameter {
        return false;
    }
    body.split('~').any(|side| {
        crate::expression::compile(side).is_ok_and(|ast| ast.dependencies().contains("i"))
    })
}

/// Whether a row takes the real or imaginary part (or conjugate) of something:
/// meaningful only for complex numbers, so like `i` it turns complex mode on.
fn takes_complex_parts(source: &str) -> bool {
    const PARTS: [&str; 3] = ["real", "imag", "conj"];
    if !PARTS.iter().any(|name| source.contains(name)) {
        return false;
    }
    let (_, body) = assignment(source).unwrap_or(("", source));
    body.split('~').any(|side| {
        crate::expression::compile(side).is_ok_and(|ast| {
            ast.function_calls()
                .iter()
                .any(|name| PARTS.contains(&name.as_str()))
        })
    })
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocumentResult {
    pub rows: Vec<RowResult>,
    pub context: Context,
    #[serde(default)]
    pub graphs: Vec<crate::graphing::GraphExpression>,
}
fn identifier(s: &str) -> bool {
    if matches!(
        s,
        "pi" | "e" | "tau" | "infinity" | "infty" | "true" | "false"
    ) || crate::expression::is_builtin_function(s)
    {
        return false;
    }
    let mut chars = s.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Why a row cannot define what it tries to: `area=5` names a function and `e=2` a constant. A constant may
/// still stand on the left of an equation in a plot variable, `e=x`.
fn reserved_definition(source: &str) -> Option<String> {
    let at = top_level_equals(source)?;
    let (lhs, rhs) = (source[..at].trim(), source[at + 1..].trim());
    let name = lhs.split_once('(').map_or(lhs, |(name, _)| name.trim());
    if crate::expression::is_builtin_function(name) {
        // `sin(x)=y` is an equation; `area(x)=x^2` gives `area` one number, which it cannot take.
        return (name == lhs).then(|| format!("'{name}' is a built-in function; choose another name"));
    }
    (matches!(lhs, "e" | "pi" | "tau")
        && crate::expression::compile(rhs).is_ok_and(|ast| ast.dependencies().is_empty()))
    .then(|| format!("'{lhs}' is a built-in constant; choose another name"))
}

/// Says which definitions wait for themselves or each other, by name. `waiting` maps each definition that
/// could not be worked out to those of its dependencies that could not either.
fn cycle_errors(waiting: &HashMap<&str, Vec<&str>>) -> HashMap<String, String> {
    let reached = |from: &str| {
        let mut seen: HashSet<&str> = HashSet::new();
        let mut pending: Vec<&str> = waiting[from].clone();
        while let Some(name) = pending.pop() {
            if seen.insert(name) {
                pending.extend(&waiting[name]);
            }
        }
        seen
    };
    // Following every definition from every other is quadratic, so a very long chain gets the short answer.
    if waiting.len() > 200 {
        return waiting.keys()
            .map(|name| (name.to_string(), format!("'{name}' depends on itself or on a name that does")))
            .collect();
    }
    let reach: HashMap<&str, HashSet<&str>> = waiting.keys().map(|&name| (name, reached(name))).collect();
    waiting.keys().map(|&name| {
        let mut others: Vec<&str> = reach[name].iter().copied()
            .filter(|&other| other != name && reach[other].contains(name))
            .collect();
        others.sort_unstable();
        let error = if !reach[name].contains(name) {
            let mut cyclic: Vec<&str> = reach[name].iter().copied().filter(|&n| reach[n].contains(n)).collect();
            cyclic.sort_unstable();
            format!("'{name}' depends on '{}', which is defined in terms of itself", cyclic[0])
        } else if others.is_empty() {
            format!("'{name}' is defined in terms of itself")
        } else {
            let others: Vec<String> = others.iter().map(|n| format!("'{n}'")).collect();
            format!("'{name}' and {} are defined in terms of each other", others.join(" and "))
        };
        (name.to_string(), error)
    }).collect()
}

/// `polar(R(theta))=body` declares `R` a polar function: it defines `R(theta)=body` like any function, and
/// its row graphs as `r=R(theta)`.
pub(crate) fn polar_declaration(s: &str) -> Option<(&str, &str)> {
    let rest = s
        .trim_start()
        .strip_prefix("polar")?
        .trim_start()
        .strip_prefix('(')?;
    let close = rest.find(')')?;
    let lhs = rest[..=close].trim();
    let body = rest[close + 1..]
        .trim_start()
        .strip_prefix(')')?
        .trim_start()
        .strip_prefix('=')?;
    if body.starts_with('=') {
        return None;
    }
    let (name, parameter) = lhs.strip_suffix(')')?.split_once('(')?;
    (identifier(name.trim()) && identifier(parameter.trim())).then_some((lhs, body.trim()))
}

/// Splits `s` at commas outside brackets.
fn split_top_level(s: &str, separator: u8) -> Vec<&str> {
    let mut parts = Vec::new();
    let (mut depth, mut start) = (0i32, 0);
    for (i, &b) in s.as_bytes().iter().enumerate() {
        match b {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            _ if b == separator && depth == 0 => {
                parts.push(&s[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&s[start..]);
    parts
}

/// `h(x)=h(x-1)+1 with h(0)=0`: a `with` binding that gives the function being defined at fixed arguments is
/// a base case, the same as a separate `h(0)=0` row.
fn with_base_cases(name: &str, body: &str) -> (String, Vec<(Vec<String>, String)>) {
    let bytes = body.as_bytes();
    let word = |i: usize| bytes.get(i).is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_');
    let mut depth = 0i32;
    let mut split = None;
    for i in 0..bytes.len() {
        match bytes[i] {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            b'w' if depth == 0
                && body[i..].starts_with("with")
                && (i == 0 || !word(i - 1))
                && !word(i + 4) =>
            {
                split = Some(i);
            }
            _ => {}
        }
    }
    let Some(at) = split else {
        return (body.to_string(), Vec::new());
    };
    let mut kept = Vec::new();
    let mut base_cases = Vec::new();
    for binding in split_top_level(&body[at + 4..], b',') {
        let case = split_top_level(binding, b'=');
        let call = case[0].trim();
        let arguments = call
            .strip_prefix(name)
            .map(str::trim)
            .and_then(|rest| rest.strip_prefix('('))
            .and_then(|rest| rest.strip_suffix(')'));
        match (arguments, case.len()) {
            (Some(arguments), 2) => base_cases.push((
                split_top_level(arguments, b',')
                    .into_iter()
                    .map(|a| a.trim().to_string())
                    .collect(),
                case[1].trim().to_string(),
            )),
            _ => kept.push(binding.trim()),
        }
    }
    if base_cases.is_empty() {
        return (body.to_string(), Vec::new());
    }
    let main = body[..at].trim();
    let body = if kept.is_empty() {
        main.to_string()
    } else {
        format!("{main} with {}", kept.join(", "))
    };
    (body, base_cases)
}

/// The first `=` outside brackets that is not part of `<=`, `>=`, `==` or `!=`.
fn top_level_equals(s: &str) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut depth = 0i32;
    for (i, &b) in bytes.iter().enumerate() {
        match b {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            b'=' if depth == 0
                && (i == 0 || !b"<>=!".contains(&bytes[i - 1]))
                && bytes.get(i + 1) != Some(&b'=') =>
            {
                return Some(i);
            }
            _ => {}
        }
    }
    None
}

pub(crate) fn assignment(s: &str) -> Option<(&str, &str)> {
    if let Some(declaration) = polar_declaration(s) {
        return Some(declaration);
    }
    let i = top_level_equals(s)?;
    let lhs = s[..i].trim();
    let function_lhs = lhs.split_once('(').is_some_and(|(name, args)| {
        identifier(name.trim())
            && args.strip_suffix(')').is_some_and(|args| {
                args.trim().is_empty()
                    || args.split(',').all(|p| {
                        identifier(p.trim())
                            || crate::expression::compile(p.trim())
                                .is_ok_and(|ast| ast.dependencies().is_empty())
                    })
            })
    });
    (identifier(lhs) || function_lhs).then(|| (lhs, s[i + 1..].trim()))
}

/// The real and imaginary part names of a complex argument written `a+bi`, `a+ib`,
/// `bi+a` or `ib+a`, with optional multiplication and whitespace.
fn complex_parts(argument: &str) -> Option<(&str, &str)> {
    fn part(term: &str) -> bool {
        identifier(term) && term != "i"
    }
    fn imaginary(term: &str) -> Option<&str> {
        if let Some((left, right)) = term.split_once('*') {
            let (left, right) = (left.trim(), right.trim());
            return match (left, right) {
                ("i", name) | (name, "i") if part(name) => Some(name),
                _ => None,
            };
        }
        term.strip_suffix('i')
            .map(str::trim_end)
            .filter(|name| part(name))
            .or_else(|| term.strip_prefix('i').map(str::trim_start).filter(|name| part(name)))
    }
    let (first, second) = argument.split_once('+')?;
    let (first, second) = (first.trim(), second.trim());
    let (re, im) = match (imaginary(second), imaginary(first)) {
        (Some(im), _) if part(first) => (first, im),
        (_, Some(im)) if part(second) => (second, im),
        _ => return None,
    };
    (re != im).then_some((re, im))
}

/// A function of one complex argument written through its real and imaginary parts,
/// `f(a+bi)=body`, read as `f(z)=(body) with a=real(z), b=imag(z)`.
struct ComplexArgumentDefinition<'a> {
    name: &'a str,
    parts: [&'a str; 2],
    body: &'a str,
}

impl ComplexArgumentDefinition<'_> {
    fn definition(&self) -> String {
        let Self { name, parts: [re, im], body } = *self;
        let parameter = (0..)
            .map(|index| format!("__complex_arg_{index}"))
            .find(|p| ![name, re, im].contains(&p.as_str()) && !crate::graphing::source_mentions(body, p))
            .expect("a finite expression cannot use every name");
        format!("{name}({parameter})=({body}) with {re}=real({parameter}), {im}=imag({parameter})")
    }

    /// Its graph in 3D, the height over each point a+bi of the plane.
    fn height(&self) -> String {
        let bindings: Vec<_> = self.parts.into_iter().zip(["x", "y"])
            .filter(|(part, axis)| part != axis)
            .map(|(part, axis)| format!("{part}={axis}"))
            .collect();
        if bindings.is_empty() {
            self.body.to_string()
        } else {
            format!("({}) with {}", self.body, bindings.join(", "))
        }
    }
}
fn complex_argument_definition(source: &str) -> Option<ComplexArgumentDefinition<'_>> {
    if !source.contains('i') || !source.contains('+') {
        return None;
    }
    let at = top_level_equals(source)?;
    let (lhs, body) = (source[..at].trim(), source[at + 1..].trim());
    let (name, argument) = lhs.split_once('(')?;
    let name = name.trim();
    let (re, im) = complex_parts(argument.strip_suffix(')')?)?;
    if !identifier(name) || [re, im].contains(&name) || body.is_empty() {
        return None;
    }
    Some(ComplexArgumentDefinition { name, parts: [re, im], body })
}

impl Document {
    fn defines_imaginary_unit(&self) -> bool {
        self.variables.contains_key("i")
            || self.overrides.contains_key("i")
            || self.expressions.iter().any(|row| {
                !row.disabled && row.source.trim_start().starts_with('i')
                    && assignment(&row.source).is_some_and(|(lhs, _)| lhs == "i")
            })
    }

    /// Rows written like a definition, `u(x,y)=1`, whose arguments are all plot coordinates while another row
    /// defines `u` with other parameters, as in `u(a,b)=real(f(a+bi))`.
    fn coordinate_equations(&self) -> HashSet<usize> {
        let coordinates: &[&str] = if self.three_d { &["x", "y", "z"] } else { &["x", "y"] };
        let candidates: Vec<(usize, &str, bool)> = self
            .expressions
            .iter()
            .enumerate()
            .filter(|(_, row)| !row.disabled)
            .filter_map(|(i, row)| {
                let (lhs, _) = assignment(&row.source)?;
                let (name, args) = lhs.split_once('(')?;
                let args = args.strip_suffix(')')?;
                let parameters: Vec<&str> = args.split(',').map(str::trim).collect();
                (!args.trim().is_empty() && parameters.iter().all(|p| identifier(p))).then(|| {
                    (i, name.trim(), parameters.iter().all(|p| coordinates.contains(p)))
                })
            })
            .collect();
        candidates
            .iter()
            .filter(|(i, name, plotted)| {
                *plotted
                    && candidates
                        .iter()
                        .any(|(j, other, defines)| j != i && other == name && !defines)
            })
            .map(|(i, _, _)| *i)
            .collect()
    }
}
impl Document {
    /// A copy with every `f(a+bi)=…` row rewritten as a function of one complex variable (see
    /// [`complex_argument_definition`]) and complex mode on.
    pub(crate) fn with_complex_arguments(&self) -> Option<(Document, HashMap<usize, String>)> {
        if self.defines_imaginary_unit() {
            return None;
        }
        let candidates: Vec<Option<ComplexArgumentDefinition>> = self
            .expressions
            .iter()
            .map(|row| (!row.disabled).then(|| complex_argument_definition(&row.source)).flatten())
            .collect();
        // As with `u(x,y)=0` (see `coordinate_equations`), `f(x+yi)=1` is an equation in
        // the plane, not a second definition, when another row defines `f` otherwise.
        let coordinates: &[&str] = if self.three_d { &["x", "y", "z"] } else { &["x", "y"] };
        let plotted = |c: &ComplexArgumentDefinition| c.parts.iter().all(|p| coordinates.contains(p));
        let defined_elsewhere = |i: usize, name: &str| {
            self.expressions.iter().zip(&candidates).enumerate().any(|(j, (row, candidate))| {
                j != i
                    && !row.disabled
                    && match candidate {
                        Some(other) => other.name == name && !plotted(other),
                        None => assignment(&row.source)
                            .and_then(|(lhs, _)| lhs.split_once('('))
                            .is_some_and(|(other, args)| {
                                other.trim() == name
                                    && args.strip_suffix(')').is_some_and(|arg| identifier(arg.trim()))
                            }),
                    }
            })
        };
        if candidates.iter().all(Option::is_none) {
            return None;
        }
        let mut document = self.clone();
        let mut surfaces = HashMap::new();
        for (i, (row, candidate)) in document.expressions.iter_mut().zip(&candidates).enumerate() {
            if let Some(candidate) = candidate {
                if plotted(candidate) && defined_elsewhere(i, candidate.name) {
                    let [re, im] = candidate.parts;
                    row.source = format!("{}({re}+{im}*i)={}", candidate.name, candidate.body);
                } else {
                    row.source = candidate.definition();
                    surfaces.insert(i, candidate.height());
                }
            }
        }
        document.complex_mode = true;
        Some((document, surfaces))
    }
    pub fn evaluate(&self) -> Result<DocumentResult, String> {
        self.evaluate_inner(true)
    }
    pub fn resolved_context(&self) -> Result<Context, String> {
        self.evaluate_inner(false).map(|result| result.context)
    }
    fn evaluate_inner(&self, include_graphs: bool) -> Result<DocumentResult, String> {
        if let Some((document, surfaces)) = self.with_complex_arguments() {
            return document.evaluate_with_surfaces(include_graphs, &surfaces);
        }
        self.evaluate_with_surfaces(include_graphs, &HashMap::new())
    }
    /// `surfaces` are rows defining a function through the real and imaginary parts of
    /// its argument (see [`Self::graph_rows`]).
    pub(crate) fn evaluate_with_surfaces(
        &self,
        include_graphs: bool,
        surfaces: &HashMap<usize, String>,
    ) -> Result<DocumentResult, String> {
        let functions = self.function_names();
        let rewrite = |source: &str| {
            let source = if source.is_ascii() {
                std::borrow::Cow::Borrowed(source)
            } else {
                std::borrow::Cow::Owned(crate::expression::normalize_symbols(source))
            };
            crate::expression::implicit_products(&source, &|name| functions.contains(name))
        };
        if self.expressions.iter().any(|row| rewrite(&row.source) != row.source) {
            let mut normalized = self.clone();
            for row in &mut normalized.expressions {
                row.source = rewrite(&row.source);
            }
            let surfaces = surfaces.iter().map(|(&i, surface)| (i, rewrite(surface))).collect();
            normalized.evaluate_normalized(include_graphs, &surfaces)
        } else {
            self.evaluate_normalized(include_graphs, surfaces)
        }
    }

    /// Whether rows evaluate with complex numbers: asked for, or a row takes the
    /// parts of a complex argument or uses `i` without defining it.
    fn effective_complex_mode(&self) -> bool {
        self.complex_mode
            || self
                .expressions
                .iter()
                .any(|row| !row.disabled && takes_complex_parts(&row.source))
            || (!self.defines_imaginary_unit()
                && self
                    .expressions
                    .iter()
                    .any(|row| !row.disabled && mentions_imaginary_unit(&row.source)))
    }

    /// `evaluate_with_surfaces(true, surfaces)`, which also keeps what a later
    /// evaluation of an edited document needs to skip the rows the edit cannot reach
    /// (`None` when this document is not one that can be reused from: see
    /// [`Self::reusable`]). Given `prev`, the memo of an earlier call, rows whose
    /// source, and everything they transitively read, are unchanged take their value
    /// and graph from it, and the result is exactly the one a full evaluation gives.
    pub(crate) fn evaluate_with_memo(
        &self,
        surfaces: &HashMap<usize, String>,
        prev: Option<&EvalMemo>,
    ) -> Result<(DocumentResult, Option<EvalMemo>), String> {
        if !surfaces.is_empty() {
            return Ok((self.evaluate_with_surfaces(true, surfaces)?, None));
        }
        let functions = self.function_names();
        let mut normalized = self.clone();
        for row in &mut normalized.expressions {
            let source = if row.source.is_ascii() {
                std::borrow::Cow::Borrowed(row.source.as_str())
            } else {
                std::borrow::Cow::Owned(crate::expression::normalize_symbols(&row.source))
            };
            row.source =
                crate::expression::implicit_products(&source, &|name| functions.contains(name));
        }
        let none = HashMap::new();
        if !normalized.reusable() {
            return Ok((normalized.evaluate_normalized(true, &none)?, None));
        }
        let complex = normalized.effective_complex_mode();
        let reuse = prev
            .filter(|prev| {
                prev.function_names == functions
                    && prev.complex == complex
                    && prev.document.angle_mode == normalized.angle_mode
                    && prev.document.random_seed == normalized.random_seed
                    && prev.document.random_mode == normalized.random_mode
                    && prev.document.three_d == normalized.three_d
                    && prev.document.complex_mode == normalized.complex_mode
                    // A function of `t` is drawn along an axis the document leaves undefined.
                    && ["x", "y"].iter().all(|axis| prev.document.binds(axis) == normalized.binds(axis))
            })
            .map(|memo| Reuse {
                memo,
                clean: normalized.clean_rows(&memo.document),
                graphs: memo.graphs.iter().map(|g| (g.id.as_str(), g)).collect(),
            });
        let reused = reuse.as_ref().map_or(0, |r| r.clean.iter().flatten().count());
        let mut stage = Vec::new();
        let result = normalized.evaluate_rows_with(true, &none, reuse.as_ref(), Some(&mut stage))?;
        let memo = EvalMemo {
            context: result.context.clone(),
            graphs: result.graphs.clone(),
            document: normalized,
            function_names: functions,
            complex,
            stage,
            reused,
        };
        Ok((result, Some(memo)))
    }

    /// Whether the host, not a row, gives `name` a value.
    fn binds(&self, name: &str) -> bool {
        self.variables.contains_key(name) || self.overrides.contains_key(name)
    }

    /// Whether rows evaluate independently given their dependencies, which is what reusing an earlier
    /// evaluation relies on.
    fn reusable(&self) -> bool {
        if self.expressions.len() > 20_000 {
            return false;
        }
        let mut ids = HashSet::new();
        let mut names = HashSet::new();
        for row in &self.expressions {
            if row.id.is_empty() || !ids.insert(row.id.as_str()) || is_regression(&row.source) {
                return false;
            }
            if row.disabled {
                continue;
            }
            let Some((lhs, rhs)) = assignment(&row.source) else {
                continue;
            };
            if let Some((name, args)) = lhs.split_once('(') {
                if let Some(args) = args.strip_suffix(')') {
                    let parameters: Vec<&str> = if args.trim().is_empty() {
                        vec![]
                    } else {
                        args.split(',').map(str::trim).collect()
                    };
                    if parameters.iter().any(|p| !identifier(p))
                        || !with_base_cases(name.trim(), rhs).1.is_empty()
                    {
                        return false;
                    }
                }
                if !names.insert(name.trim()) {
                    return false;
                }
            } else if !self.skips_name(lhs) && !names.insert(lhs) {
                return false;
            }
        }
        true
    }

    /// `lhs=…` is a plot of that coordinate, not a definition of a name.
    fn skips_name(&self, lhs: &str) -> bool {
        matches!(lhs, "x" | "y" | "r" | "theta") || (self.three_d && matches!(lhs, "z" | "rho"))
    }

    /// The name a row defines, if it defines one.
    fn defined_name<'a>(&self, row: &'a ExpressionRow) -> Option<&'a str> {
        if row.disabled {
            return None;
        }
        let (lhs, _) = assignment(&row.source)?;
        match lhs.split_once('(') {
            Some((name, _)) => Some(name.trim()),
            None => (!self.skips_name(lhs)).then_some(lhs),
        }
    }

    /// For each row, the row of `previous` whose results it can take: the one with its id, provided nothing
    /// the row reads has changed.
    fn clean_rows(&self, previous: &Document) -> Vec<Option<usize>> {
        let old: HashMap<&str, usize> = previous
            .expressions
            .iter()
            .enumerate()
            .map(|(i, row)| (row.id.as_str(), i))
            .collect();
        let new: HashSet<&str> = self.expressions.iter().map(|row| row.id.as_str()).collect();
        let old_equations: HashSet<&str> = previous
            .coordinate_equations()
            .into_iter()
            .map(|i| previous.expressions[i].id.as_str())
            .collect();
        let equations: HashSet<&str> = self
            .coordinate_equations()
            .into_iter()
            .map(|i| self.expressions[i].id.as_str())
            .collect();
        let mut dirty = vec![false; self.expressions.len()];
        let mut names: Vec<String> = Vec::new();
        for (i, row) in self.expressions.iter().enumerate() {
            let earlier = old.get(row.id.as_str()).map(|&p| &previous.expressions[p]);
            let same = earlier.is_some_and(|earlier| {
                earlier.source == row.source
                    && earlier.disabled == row.disabled
                    && old_equations.contains(row.id.as_str()) == equations.contains(row.id.as_str())
            });
            if !same {
                dirty[i] = true;
                names.extend(self.defined_name(row).map(str::to_string));
                names.extend(earlier.and_then(|e| previous.defined_name(e)).map(str::to_string));
            }
        }
        for row in &previous.expressions {
            if !new.contains(row.id.as_str()) {
                names.extend(previous.defined_name(row).map(str::to_string));
            }
        }
        fn differing(
            names: &mut Vec<String>,
            a: &HashMap<String, Value>,
            b: &HashMap<String, Value>,
        ) {
            names.extend(
                a.iter()
                    .filter(|(name, value)| {
                        // Bit-aware: 0.0 -> -0.0 changes `1/a`.
                        !b.get(*name).is_some_and(|old| crate::scene::identical(old, *value))
                    })
                    .map(|(name, _)| name.clone()),
            );
            names.extend(b.keys().filter(|name| !a.contains_key(*name)).cloned());
        }
        differing(&mut names, &self.variables, &previous.variables);
        differing(&mut names, &self.overrides, &previous.overrides);
        let mut mentions: HashMap<String, Vec<usize>> = HashMap::new();
        for (i, row) in self.expressions.iter().enumerate() {
            crate::scene::words(&row.source, |word| {
                let rows = mentions.entry(word.to_string()).or_default();
                if rows.last() != Some(&i) {
                    rows.push(i);
                }
            });
        }
        // Names of the changed rows start the search too.
        for (i, row) in self.expressions.iter().enumerate() {
            if dirty[i] {
                names.extend(self.defined_name(row).map(str::to_string));
            }
        }
        let mut seen: HashSet<String> = HashSet::new();
        while let Some(name) = names.pop() {
            if !seen.insert(name.clone()) {
                continue;
            }
            for &i in mentions.get(&name).into_iter().flatten() {
                if !dirty[i] {
                    dirty[i] = true;
                    names.extend(self.defined_name(&self.expressions[i]).map(str::to_string));
                }
            }
        }
        self.expressions
            .iter()
            .zip(dirty)
            .map(|(row, dirty)| if dirty { None } else { old.get(row.id.as_str()).copied() })
            .collect()
    }

    /// Names the document defines as functions, `f(x)=…`. Anything else
    /// written before parentheses is multiplied, as in Desmos.
    pub fn function_names(&self) -> HashSet<String> {
        self.expressions
            .iter()
            .filter(|row| !row.disabled)
            .filter_map(|row| assignment(&row.source))
            .filter_map(|(lhs, _)| lhs.split_once('('))
            .map(|(name, _)| name.trim().to_string())
            .collect()
    }
    fn evaluate_normalized(
        &self,
        include_graphs: bool,
        surfaces: &HashMap<usize, String>,
    ) -> Result<DocumentResult, String> {
        let mut result = self.evaluate_rows(include_graphs, surfaces)?;
        let regressions: Vec<usize> = self
            .expressions
            .iter()
            .enumerate()
            .filter(|(_, row)| !row.disabled && is_regression(&row.source))
            .map(|(i, _)| i)
            .collect();
        if regressions.is_empty() {
            return Ok(result);
        }
        let defined: HashSet<&str> = self
            .expressions
            .iter()
            .filter_map(|row| assignment(&row.source).map(|(lhs, _)| lhs))
            .collect();
        let default_options = RegressionOptions::default();
        let claimed: HashSet<&str> = self
            .regressions
            .values()
            .filter_map(|options| options.residual_variable.as_deref())
            .collect();
        let mut fitted = HashMap::new();
        let mut summaries = Vec::new();
        // Each fit sees the parameters and residuals of the ones before it.
        let mut running = result.context.clone();
        // Names whose own row has an error: a fit that reads one has no data, and must not fit it as a parameter.
        let failed: HashMap<&str, &str> = self
            .expressions
            .iter()
            .zip(&result.rows)
            .filter(|(_, row)| row.error.is_some())
            .filter_map(|(row, _)| {
                let name = self.defined_name(row)?;
                let (lhs, rhs) = assignment(&row.source)?;
                (name == lhs && !result.context.variables.contains_key(name)).then_some((name, rhs))
            })
            .collect();
        for &i in &regressions {
            if let Some(name) = unusable_name(&self.expressions[i].source, &failed, &mut running) {
                summaries.push((i, Err(format!("'{name}' has an error, so there is nothing to fit it with"))));
                continue;
            }
            let options = self
                .regressions
                .get(&self.expressions[i].id)
                .unwrap_or(&default_options);
            let request = crate::fitting::RegressionSourceRequest {
                source: self.expressions[i].source.clone(),
                context: running.clone(),
                initial: vec![],
                options: Default::default(),
                log_mode: options.log_mode,
                warm_start: options.warm_start.clone(),
            };
            match crate::fitting::fit(&request) {
                Ok(fit) => {
                    for parameter in &fit.parameters {
                        if !defined.contains(parameter.name.as_str()) {
                            fitted.insert(parameter.name.clone(), Value::Number(parameter.value));
                            running
                                .variables
                                .insert(parameter.name.clone(), Value::Number(parameter.value));
                        }
                    }
                    let name = options.residual_variable.clone().unwrap_or_else(|| {
                        let mut k = 1;
                        loop {
                            let name = format!("e_{k}");
                            if !defined.contains(name.as_str())
                                && !claimed.contains(name.as_str())
                                && !running.variables.contains_key(&name)
                                && !self.variables.contains_key(&name)
                            {
                                break name;
                            }
                            k += 1;
                        }
                    });
                    if !defined.contains(name.as_str()) {
                        let list = Value::List(
                            fit.residuals
                                .iter()
                                .map(|r| r.map_or(Value::Undefined, Value::Number))
                                .collect(),
                        );
                        fitted.insert(name.clone(), list.clone());
                        running.variables.insert(name.clone(), list);
                    }
                    summaries.push((
                        i,
                        Ok(RegressionSummary {
                            parameters: fit.parameters,
                            r_squared: fit.r_squared,
                            rmse: fit.rmse,
                            sample_count: fit.sample_count,
                            converged: fit.converged,
                            residuals: fit.residuals,
                            residual_variable: name,
                            is_linear: fit.is_linear,
                            correlation_r: fit.correlation_r,
                            export_source: fit.export_source,
                            input_variable: fit.input_variable,
                            diagnostics: fit.diagnostics,
                        }),
                    ));
                }
                Err(error) => summaries.push((i, Err(error))),
            }
        }
        if !fitted.is_empty() {
            let mut with_fit = self.clone();
            for (name, value) in fitted {
                with_fit.variables.entry(name).or_insert(value);
            }
            result = with_fit.evaluate_rows(include_graphs, surfaces)?;
        }
        for (i, summary) in summaries {
            let row = &mut result.rows[i];
            match summary {
                Ok(summary) => {
                    row.error = None;
                    row.regression = Some(summary);
                }
                Err(error) => row.error = Some(error),
            }
        }
        Ok(result)
    }

    fn evaluate_rows(
        &self,
        include_graphs: bool,
        surfaces: &HashMap<usize, String>,
    ) -> Result<DocumentResult, String> {
        self.evaluate_rows_with(include_graphs, surfaces, None, None)
    }

    /// `evaluate_rows`, taking the rows `reuse` marks clean from an earlier evaluation instead of evaluating
    /// them, and leaving each row's result as it stood before graphs were attached in `stage` when asked.
    fn evaluate_rows_with(
        &self,
        include_graphs: bool,
        surfaces: &HashMap<usize, String>,
        reuse: Option<&Reuse<'_>>,
        stage: Option<&mut Vec<RowResult>>,
    ) -> Result<DocumentResult, String> {
        // Each row's evaluation is bounded on its own, so this only bounds the
        // size of one request; large drawings in Desmos run to several thousand rows.
        const MAX_ROWS: usize = 20_000;
        if self.expressions.len() > MAX_ROWS
            || self.variables.len() > MAX_ROWS
            || self.overrides.len() > MAX_ROWS
        {
            return Err(format!(
                "Document is limited to {MAX_ROWS} rows and {MAX_ROWS} variables"
            ));
        }
        let mut ids = HashSet::new();
        if self
            .expressions
            .iter()
            .any(|r| r.id.is_empty() || !ids.insert(&r.id))
        {
            return Err("Expression IDs must be nonempty and unique".into());
        }
        let complex_mode = self.effective_complex_mode();
        let clean = |i: usize| reuse.and_then(|reuse| reuse.clean[i].map(|p| (reuse, p)));
        let mut context = Context {
            variables: self.variables.clone().into(),
            angle_mode: self.angle_mode,
            complex_mode,
            random_seed: self.random_seed,
            random_mode: self.random_mode,
            three_d: self.three_d,
            ..Default::default()
        };
        context.variables.extend(self.overrides.clone());
        let mut names = HashSet::new();
        let mut rows: Vec<RowResult> = self
            .expressions
            .iter()
            .map(|r| RowResult {
                id: r.id.clone(),
                value: None,
                error: None,
                regression: None,
            })
            .collect();
        let mut pending = Vec::new();
        let mut patches = Vec::new();
        let equations = self.coordinate_equations();
        for (i, row) in self.expressions.iter().enumerate() {
            if row.disabled || equations.contains(&i) {
                continue;
            }
            if let Some((lhs, rhs)) = assignment(&row.source) {
                if matches!(lhs, "x" | "y" | "z" | "r" | "theta") || (self.three_d && lhs == "rho")
                {
                    continue;
                }
                if let Some((name, args)) = lhs.split_once('(') {
                    let name = name.trim();
                    let Some(args) = args.strip_suffix(')') else {
                        rows[i].error = Some("Invalid function definition".into());
                        continue;
                    };
                    let parameters: Vec<String> = if args.trim().is_empty() {
                        vec![]
                    } else {
                        args.split(',').map(|s| s.trim().to_string()).collect()
                    };
                    let unique: HashSet<_> = parameters.iter().collect();
                    if parameters.iter().any(|p| !identifier(p)) {
                        if let Err(error) = crate::expression::compile(rhs) {
                            rows[i].error = Some(error);
                        } else {
                            patches.push((i, name.to_string(), parameters, rhs.to_string()));
                        }
                        continue;
                    }
                    if unique.len() != parameters.len() {
                        rows[i].error = Some(format!("'{name}' uses the same input name twice"));
                        continue;
                    }
                    if !names.insert(name.to_string()) {
                        rows[i].error = Some(format!("'{name}' is already defined in another row"));
                        continue;
                    }
                    let (rhs, base_cases) = with_base_cases(name, rhs);
                    if let Err(error) = crate::expression::compile(&rhs) {
                        rows[i].error = Some(error);
                        continue;
                    }
                    for (arguments, value) in base_cases {
                        patches.push((i, name.to_string(), arguments, value));
                    }
                    context.functions.insert(
                        name.into(),
                        FunctionDef {
                            parameters,
                            body: rhs,
                        },
                    );
                    context.function_ids.insert(name.into(), row.id.clone());
                } else if !names.insert(lhs.to_string()) {
                    rows[i].error = Some(format!("'{lhs}' is already defined in another row"));
                } else {
                    if let Some(value) = self.overrides.get(lhs) {
                        context.variables.insert(lhs.to_string(), value.clone());
                        rows[i].value = Some(value.clone());
                    } else {
                        context.variables.remove(lhs);
                        context.definitions.insert(lhs.to_string(), rhs.to_string());
                        pending.push((i, lhs.to_string(), rhs.to_string()));
                    }
                }
            }
        }

        let mut patterns = HashSet::new();
        for (i, name, arguments, rhs) in patches.into_iter().rev() {
            let function = context
                .functions
                .entry(name.clone())
                .or_insert_with(|| FunctionDef {
                    parameters: (0..arguments.len())
                        .map(|i| format!("__base_arg_{i}"))
                        .collect(),
                    body: "{false:0}".into(),
                });
            if function.parameters.len() != arguments.len() {
                rows[i].error = Some("Base-case arguments must match the function arity".into());
                continue;
            }
            let mut conditions = Vec::new();
            let mut aliases = Vec::new();
            let mut pattern = Vec::new();
            let mut error = None;
            for (argument, parameter) in arguments.iter().zip(&function.parameters) {
                if identifier(argument) {
                    pattern.push("*".to_string());
                    if argument != parameter {
                        aliases.push(format!("{argument}={parameter}"));
                    }
                } else {
                    match evaluate(argument, &Context::default())
                        .and_then(|value| value.as_number())
                    {
                        Ok(value) if value.is_finite() => {
                            conditions.push(format!("{parameter}=({value})"));
                            pattern.push(value.to_string());
                        }
                        _ => {
                            error = Some(
                                "Base-case arguments must be finite constants or parameter names"
                                    .into(),
                            );
                            break;
                        }
                    }
                }
            }
            if let Some(error) = error {
                rows[i].error = Some(error);
                continue;
            }
            if !patterns.insert((name.clone(), pattern)) {
                rows[i].error = Some("Duplicate recursion base case".into());
                continue;
            }
            let body = if aliases.is_empty() {
                rhs
            } else {
                format!("({rhs}) with {}", aliases.join(","))
            };
            let merged = format!(
                "{{{}:({body}),({})}}",
                conditions.join(" and "),
                function.body
            );
            if let Err(error) = crate::expression::compile(&merged) {
                rows[i].error = Some(error);
            } else {
                function.body = merged;
            }
        }
        let mut compiled = HashMap::new();
        for (i, name, rhs) in pending {
            match crate::expression::compile(&rhs) {
                Ok(ast) => {
                    compiled.insert(name, (i, ast));
                }
                Err(error) => rows[i].error = Some(error),
            }
        }
        let mut indegree = HashMap::new();
        let mut dependents: HashMap<String, Vec<String>> = HashMap::new();
        for (name, (_, ast)) in &compiled {
            let deps = transitive_dependencies(ast, &context);
            let waiting: Vec<_> = deps
                .into_iter()
                .filter(|d| compiled.contains_key(d))
                .collect();
            indegree.insert(name.clone(), waiting.len());
            for dependency in waiting {
                dependents.entry(dependency).or_default().push(name.clone());
            }
        }
        let mut ready: std::collections::VecDeque<_> = indegree
            .iter()
            .filter(|(_, degree)| **degree == 0)
            .map(|(name, _)| name.clone())
            .collect();
        let mut processed = HashSet::new();
        while let Some(name) = ready.pop_front() {
            let (i, ast) = &compiled[&name];
            if let Some((reuse, previous)) = clean(*i) {
                // Nothing this row reads has changed: its value is the earlier one.
                let earlier = &reuse.memo.stage[previous];
                if earlier.value.is_some()
                    && let Some(shared) = reuse.memo.context.variables.get_shared(&name)
                {
                    context.variables.bind_shared(name.clone(), shared.clone());
                }
                rows[*i].value.clone_from(&earlier.value);
                rows[*i].error.clone_from(&earlier.error);
            } else {
                context.expression_id.clone_from(&self.expressions[*i].id);
                match ast.evaluate(&context) {
                    Ok(value) => {
                        context.variables.insert(name.clone(), value.clone());
                        rows[*i].value = Some(value);
                    }
                    Err(error) => rows[*i].error = Some(error),
                }
            }
            processed.insert(name.clone());
            if let Some(users) = dependents.get(&name) {
                for user in users {
                    let degree = indegree.get_mut(user).unwrap();
                    *degree -= 1;
                    if *degree == 0 {
                        ready.push_back(user.clone());
                    }
                }
            }
        }
        if processed.len() < compiled.len() {
            let mut waiting: HashMap<&str, Vec<&str>> = compiled
                .keys()
                .filter(|name| !processed.contains(*name))
                .map(|name| (name.as_str(), vec![]))
                .collect();
            for (dependency, users) in &dependents {
                if processed.contains(dependency) {
                    continue;
                }
                for user in users {
                    if let Some(on) = waiting.get_mut(user.as_str()) {
                        on.push(dependency);
                    }
                }
            }
            for (name, error) in cycle_errors(&waiting) {
                rows[compiled[&name].0].error = Some(error);
            }
        }
        for (i, row) in self.expressions.iter().enumerate() {
            if row.disabled || assignment(&row.source).is_some() || is_regression(&row.source) {
                continue;
            }
            if let Some((reuse, previous)) = clean(i) {
                let earlier = &reuse.memo.stage[previous];
                rows[i].value.clone_from(&earlier.value);
                rows[i].error.clone_from(&earlier.error);
                continue;
            }
            if let Some(error) = reserved_definition(&row.source) {
                rows[i].error = Some(error);
                continue;
            }
            context.expression_id.clone_from(&row.id);
            match evaluate(&row.source, &context) {
                Ok(value) => rows[i].value = Some(value),
                // In the plane a function of two variables is, like `f(x,y)=…`,
                // only a definition.
                Err(error)
                    if !self.three_d
                        && error.starts_with("unknown variable")
                        && matches!(
                            unnamed_function(&row.source, &context),
                            Some(Unnamed::PlaneSurface)
                        ) => {}
                Err(error) => rows[i].error = Some(error),
            }
        }
        context.expression_id.clear();
        if let Some(stage) = stage {
            stage.clone_from(&rows);
        }
        let graphs = if include_graphs {
            self.graph_rows(&context, surfaces, reuse)
        } else {
            vec![]
        };
        for graph in &graphs {
            if let Some(row) = rows.iter_mut().find(|row| row.id == graph.id)
                && row.error.as_deref().is_none_or(|error| {
                    ["x", "y", "z", "r", "theta", "t", "u", "v", "rho", "phi"]
                        .iter()
                        .any(|name| error == format!("unknown variable '{name}'"))
                        || matches!(&graph.kind,
                            crate::graphing::GraphKind::IntegralFamily { variable, .. }
                            if error == format!("unknown variable '{variable}'"))
                })
            {
                row.error = None;
            }
        }
        Ok(DocumentResult {
            rows,
            context,
            graphs,
        })
    }

    pub fn graph_definitions(&self, context: &Context) -> Vec<crate::graphing::GraphExpression> {
        match self.with_complex_arguments() {
            Some((document, surfaces)) => document.graph_rows(context, &surfaces, None),
            None => self.graph_rows(context, &HashMap::new(), None),
        }
    }
    /// `surfaces` are rows rewritten from `f(a+bi)=…`, with their 3D graphs.
    fn graph_rows(
        &self,
        context: &Context,
        surfaces: &HashMap<usize, String>,
        reuse: Option<&Reuse<'_>>,
    ) -> Vec<crate::graphing::GraphExpression> {
        let mut graphs = Vec::new();
        let equations = self.coordinate_equations();
        // Only the first row to define a variable draws it; later ones are rejected duplicates.
        let mut defined = HashSet::new();
        for (i, row) in self.expressions.iter().enumerate() {
            if row.disabled {
                continue;
            }
            if let Some(reuse) = reuse
                && reuse.clean[i].is_some()
            {
                // A row's graph is decided by what its value is: the same graph, or none.
                graphs.extend(reuse.graphs.get(row.id.as_str()).map(|graph| (*graph).clone()));
                continue;
            }
            let height = surfaces.get(&i);
            let source = if let Some(height) = height {
                let owns_definition = assignment(&row.source)
                    .and_then(|(lhs, _)| lhs.split_once('('))
                    .and_then(|(name, _)| context.function_ids.get(name.trim()))
                    .is_some_and(|id| id == &row.id);
                if !self.three_d || !owns_definition {
                    continue;
                }
                crate::expression::implicit_products(height, &|name| context.functions.contains_key(name))
            } else if equations.contains(&i) {
                row.source.clone()
            } else if is_regression(&row.source) {
                if let Some(expression) = regression_curve(&row.source, context) {
                    graphs.push(crate::graphing::GraphExpression {
                        id: row.id.clone(),
                        kind: crate::graphing::GraphKind::Function { expression },
                        visible: true,
                    });
                }
                continue;
            } else if let Some((lhs, _)) = assignment(&row.source) {
                if matches!(lhs, "x" | "y" | "r" | "theta")
                    || (self.three_d && matches!(lhs, "z" | "rho"))
                {
                    row.source.clone()
                } else if let Some((name, args)) = lhs.split_once('(') {
                    let args = args.trim_end_matches(')');
                    // A rejected duplicate would otherwise draw the definition that owns the name.
                    if context.function_ids.get(name.trim()) != Some(&row.id)
                        || args.split(',').any(|arg| !identifier(arg.trim()))
                    {
                        continue;
                    }
                    if args.contains(',') {
                        // A function of two variables is a surface in 3D; in the
                        // plane it is only a definition.
                        if args.split(',').count() == 2 && self.three_d {
                            format!("z={name}(x,y)")
                        } else {
                            continue;
                        }
                    } else if args.trim().is_empty() {
                        continue;
                    } else if polar_declaration(&row.source).is_some() {
                        // The function takes any parameter name; the curve's angle is theta.
                        format!("r={name}(theta)")
                    } else {
                        // A point-valued function such as `f(t)=(cos t, sin t)` is a
                        // building block, not a curve: it has no domain of its own,
                        // so drawing it over an arbitrary interval would mislead.
                        // Write `f(t)` on a row of its own to draw it.
                        if crate::expression::coordinate_sources(&format!("{name}(t)"), context)
                            .is_some()
                        {
                            continue;
                        }
                        let mut probe = context.clone();
                        // Whether any probe evaluated at all, if only to undefined.
                        let mut evaluates = false;
                        // Round numbers first, then interior points that are not on
                        // the edge of a typical domain such as [0,1) or x>0.
                        let sample = [0., 1., 0.5, 0.31, 0.77, -0.43, 2.9].into_iter().find_map(|v| {
                            probe
                                .variables
                                .insert("__locus_probe".into(), Value::Number(v));
                            let value = evaluate(&format!("{name}(__locus_probe)"), &probe).ok();
                            evaluates |= value.is_some();
                            value.filter(|v| !matches!(v, Value::Undefined))
                        });
                        // A list of numbers is a family of curves; a list of
                        // points or shapes is a value, like a point.
                        let scalar = |v: &Value| match v {
                            Value::List(items) => !items.iter().any(plottable_value),
                            _ => true,
                        };
                        match sample {
                            Some(v @ (Value::Number(_) | Value::List(_))) if scalar(&v) => {
                                if args.trim() == "y" {
                                    format!("x={name}(y)")
                                } else {
                                    format!("y={name}(x)")
                                }
                            }
                            // Undefined wherever it was tried, like `sqrt(x-10)`: it may
                            // still be defined somewhere in view.
                            None if evaluates => {
                                if args.trim() == "y" {
                                    format!("x={name}(y)")
                                } else {
                                    format!("y={name}(x)")
                                }
                            }
                            // A function that fails for every number takes something else, as
                            // `F(L)=L[1]+L[2]` takes a list and `T(M)=tanh(M[r;c]) for …` a matrix.
                            _ => continue,
                        }
                    }
                } else if defined.insert(lhs) && context.variables.get(lhs).is_some_and(plottable_value) {
                    lhs.into()
                } else {
                    continue;
                }
            } else {
                match unnamed_function(&row.source, context) {
                    Some(Unnamed::Graph(source)) => source,
                    Some(Unnamed::PlaneSurface) => continue,
                    None => row.source.clone(),
                }
            };
            let mut local = context.clone();
            local.expression_id.clone_from(&row.id);
            // Names defined in terms of a plot variable, `w=mod(12t,1)` or
            // `c=hsv(x,1,1)`, mean that expression wherever a graph uses them.
            let (source, _) = crate::graphing::expand_definitions(&source, &local);
            if let Ok(ast) = crate::expression::compile(&source) {
                let unknown = transitive_dependencies(&ast, &local).iter().any(|name| {
                    !local.variables.contains_key(name)
                        && !local.functions.contains_key(name)
                        && !matches!(
                            name.as_str(),
                            "x" | "y" | "z" | "r" | "theta" | "t" | "u" | "v"
                        )
                        && !(local.three_d && matches!(name.as_str(), "rho" | "phi"))
                        && !(local.complex_mode && name == "i")
                });
                if unknown {
                    continue;
                }
            }
            if height.is_some() {
                if crate::graphing::compile_restricted(&source).is_ok() {
                    graphs.push(crate::graphing::GraphExpression {
                        id: row.id.clone(),
                        kind: crate::graphing::GraphKind::HeightSurface3d { expression: source },
                        visible: true,
                    });
                }
                continue;
            }
            if let Ok(graph) = crate::graphing::classify_source(&row.id, &source, &local) {
                graphs.push(graph);
            }
        }
        graphs
    }
}
/// How a bare expression that is a function without a name graphs. See [`unnamed_function`].
enum Unnamed {
    /// The source to graph in place of the row's.
    Graph(String),
    /// A function of two variables in the plane, where it draws nothing.
    PlaneSurface,
}

/// A bare expression that depends on plot variables other than `x` alone, such as `sin(x)+sin(y)`, `tan(t)`
/// or `y^2`, is a function without a name.
fn unnamed_function(source: &str, context: &Context) -> Option<Unnamed> {
    const ORDER: [&str; 10] = ["x", "y", "z", "t", "u", "v", "r", "theta", "rho", "phi"];
    if crate::generalize::has_bindings(source) || crate::graphing::is_relation(source) {
        return None;
    }
    // A name defined in terms of a plot variable (`w=mod(12t,1)`) means its expression.
    let (source, _) = crate::graphing::expand_definitions(source, context);
    let ast = crate::expression::compile(&source).ok()?;
    let mut free = Vec::new();
    for name in transitive_dependencies(&ast, context) {
        if context.variables.contains_key(&name)
            || context.functions.contains_key(&name)
            || (context.complex_mode && name == "i")
        {
            continue;
        }
        let index = ORDER
            .iter()
            .position(|plot| *plot == name)
            .filter(|&k| context.three_d || k < 8)?;
        free.push(index);
    }
    free.sort_unstable();
    let free: Vec<&str> = free.into_iter().map(|k| ORDER[k]).collect();
    if free.is_empty() || free == ["x"] || free.len() > 2 {
        return None;
    }
    // It must be a real number, or a list of them, wherever it is defined. Pairs of
    // samples avoid the diagonal, where `x-y` would be 0.
    let samples = [0.31, 0.77, -0.43, 1., 0.5, 2.9, 0.];
    let mut probe = context.clone();
    let mut defined = false;
    for k in 0..samples.len() {
        for (j, name) in free.iter().enumerate() {
            let value = samples[(k + 3 * j) % samples.len()];
            probe.variables.insert((*name).into(), Value::Number(value));
        }
        let number = |value: &Value| matches!(value, Value::Number(_) | Value::Undefined);
        match evaluate(&source, &probe) {
            Ok(value) if number(&value) => defined = true,
            Ok(Value::List(items)) if items.iter().all(number) => defined = true,
            Ok(_) => return None,
            Err(_) => {}
        }
    }
    if !defined {
        return None;
    }
    if free.len() == 2 && !context.three_d {
        return Some(Unnamed::PlaneSurface);
    }
    let mut axes = ["x", "y"].into_iter().filter(|axis| !free.contains(axis));
    let mut renamed = source.clone();
    for name in &free {
        if matches!(*name, "x" | "y") {
            continue;
        }
        let axis = axes.next()?;
        // An axis the document defines, or one bound inside the expression as in
        // `sum(t*x,x,1,3)`, cannot take the variable's place.
        if context.variables.contains_key(axis)
            || crate::graphing::source_mentions(&source, axis)
        {
            return None;
        }
        renamed = crate::graphing::replace_identifier(&renamed, name, axis);
    }
    Some(Unnamed::Graph(match free.as_slice() {
        ["y"] => format!("x={renamed}"),
        [_] => format!("y={renamed}"),
        _ => format!("z={renamed}"),
    }))
}

fn regression_curve(source: &str, context: &Context) -> Option<String> {
    let (observed, model) = source.split_once('~')?;
    // Only data regressions have a curve to draw; `3cos(u) ~ 2` just fits u.
    if !matches!(evaluate(observed, context), Ok(Value::List(_))) {
        return None;
    }
    let (model, _) = crate::fitting::split_restrictions(model).ok()?;
    let ast = crate::expression::compile(model).ok()?;
    let dependencies = transitive_dependencies(&ast, context);
    if dependencies
        .iter()
        .any(|name| !context.variables.contains_key(name))
    {
        return None;
    }
    let inputs: Vec<&String> = dependencies
        .iter()
        .filter(|name| matches!(context.variables.get(name), Some(Value::List(_))))
        .collect();
    match inputs.as_slice() {
        [] => Some(format!("({model})")),
        [input] => Some(format!("({})", replace_identifier(model, input, "x"))),
        _ => None,
    }
}

fn replace_identifier(source: &str, name: &str, with: &str) -> String {
    let bytes = source.as_bytes();
    let is_ident = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut out = String::with_capacity(source.len());
    let mut i = 0;
    while i < source.len() {
        if source[i..].starts_with(name)
            && (i == 0 || !is_ident(bytes[i - 1]))
            && bytes.get(i + name.len()).is_none_or(|b| !is_ident(*b))
        {
            out.push_str(with);
            i += name.len();
        } else {
            let ch = source[i..].chars().next().expect("char boundary");
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}
/// Whether a definition's value is drawn, as Desmos draws `A=(1,2)` or `S=segment(A,B)`.
fn plottable_value(value: &Value) -> bool {
    match value {
        Value::Point(..)
        | Value::Point3(..)
        | Value::Complex(..)
        | Value::Vector { .. }
        | Value::Circle(_)
        | Value::Line(_)
        | Value::Arc(_)
        | Value::Polygon(_)
        | Value::Sphere(_)
        | Value::Triangle(_) => true,
        Value::List(values) => values.iter().any(plottable_value),
        _ => false,
    }
}
pub(crate) fn transitive_dependencies(
    ast: &crate::expression::CompiledExpression,
    context: &Context,
) -> HashSet<String> {
    let mut deps = ast.dependencies();
    // `k(x)` where `k` is neither a function nor a builtin multiplies by `k`.
    let implicit = |name: &str| {
        !context.functions.contains_key(name) && !crate::expression::is_reserved_call(name)
    };
    let mut pending: Vec<_> = ast.function_calls().into_iter().collect();
    deps.extend(pending.iter().filter(|n| implicit(n)).cloned());
    let mut seen = HashSet::new();
    while let Some(name) = pending.pop() {
        if !seen.insert(name.clone()) {
            continue;
        }
        if let Some(function) = context.functions.get(&name)
            && let Ok(body) = crate::expression::compile(&function.body)
        {
            deps.extend(
                body.dependencies()
                    .into_iter()
                    .filter(|d| !function.parameters.contains(d)),
            );
            let calls: Vec<String> = body
                .function_calls()
                .into_iter()
                .filter(|call| !function.parameters.contains(call))
                .collect();
            deps.extend(calls.iter().filter(|n| implicit(n)).cloned());
            pending.extend(calls);
        }
    }
    deps
}
#[cfg(test)]
mod tests {
    use super::*;
    fn row(id: &str, source: &str) -> ExpressionRow {
        ExpressionRow {
            id: id.into(),
            source: source.into(),
            disabled: false,
        }
    }
    #[test]
    fn substitution_ignores_definitions_the_body_does_not_read() {
        let value = |sources: &[&str]| {
            let document = Document {
                expressions: sources.iter().enumerate().map(|(i, s)| row(&format!("r{i}"), s)).collect(),
                ..Default::default()
            };
            document.evaluate().unwrap().rows.pop().unwrap()
        };
        for broken in ["q=a+b", "q=(", "q=(a,b)"] {
            assert_eq!(value(&[broken, "a+1 with a=1"]).value, Some(Value::Number(2.)), "{broken}");
        }
        // The definitions the body does read still follow the substitution.
        let read = ["a=1", "b=2a", "f(t)=b+t", "q=c+a", "f(0)+b with a=5"];
        assert_eq!(value(&read).value, Some(Value::Number(20.)));
        assert!(value(&["q=a+b", "q with a=1"]).error.unwrap().contains("'b'"));
    }
    #[test]
    fn rejected_duplicate_rows_draw_nothing() {
        for sources in [["f(x)=1", "f(x)=2"], ["a=(1,2)", "a=3"]] {
            let document = Document {
                expressions: vec![row("first", sources[0]), row("second", sources[1])],
                ..Default::default()
            };
            let result = document.evaluate().unwrap();
            assert!(result.rows[1].error.is_some(), "{sources:?}");
            assert_eq!(result.graphs.iter().map(|g| g.id.as_str()).collect::<Vec<_>>(), ["first"]);
        }
    }
    #[test]
    fn forward_definitions_and_functions() {
        let d = Document {
            expressions: vec![
                row("a", "b=a+1"),
                row("b", "a=2"),
                row("f", "f(t)=t+b"),
                row("r", "f(4)"),
            ],
            ..Default::default()
        };
        let r = d.evaluate().unwrap();
        assert_eq!(r.rows[3].value, Some(Value::Number(7.)));
    }
    #[test]
    fn functions_capture_forward_globals_and_overrides_keep_source() {
        let d = Document {
            expressions: vec![row("f", "f(t)=a*t"), row("b", "b=f(2)"), row("a", "a=3")],
            ..Default::default()
        };
        let r = d.evaluate().unwrap();
        assert_eq!(r.context.variables["b"], Value::Number(6.));
        let d = Document {
            overrides: HashMap::from([("a".into(), Value::Number(4.))]),
            ..d
        };
        let r = d.evaluate().unwrap();
        assert_eq!(r.context.variables["b"], Value::Number(8.));
        assert_eq!(d.expressions[2].source, "a=3");
    }
    #[test]
    fn cycles_and_duplicate_rows_report_errors() {
        let d = Document {
            expressions: vec![row("a", "a=b"), row("b", "b=a"), row("c", "a=3")],
            ..Default::default()
        };
        assert!(d.evaluate().unwrap().rows.iter().all(|r| r.error.is_some()));
        assert!(
            Document {
                expressions: vec![row("a", "1"), row("a", "2")],
                ..Default::default()
            }
            .evaluate()
            .is_err()
        );
    }
    #[test]
    fn row_randomness_is_stable_across_unrelated_edits_and_distinct_by_id() {
        let document = Document {
            random_seed: 17,
            expressions: vec![row("left", "a=random()"), row("right", "b=random()")],
            ..Default::default()
        };
        let first = document.evaluate().unwrap();
        assert_ne!(first.context.variables["a"], first.context.variables["b"]);
        let mut edited = document.clone();
        edited.expressions.insert(0, row("unrelated", "q=42"));
        let second = edited.evaluate().unwrap();
        assert_eq!(first.context.variables["a"], second.context.variables["a"]);
        assert_eq!(first.context.variables["b"], second.context.variables["b"]);
        edited.random_seed += 1;
        assert_ne!(
            first.context.variables["a"],
            edited.evaluate().unwrap().context.variables["a"]
        );
    }
    #[test]
    fn functions_and_graph_rows_produce_graph_definitions() {
        let document = Document {
            expressions: vec![
                row("f", "f(t)=t^2"),
                row("curve", "y=f(x)"),
                row("points", "p=[(1,2),(3,4)]"),
            ],
            ..Default::default()
        };
        let result = document.evaluate().unwrap();
        assert!(result.rows.iter().all(|row| row.error.is_none()));
        assert_eq!(result.graphs.len(), 3);
        let outputs = crate::graphing::sample_graphs_with_context(
            &result.graphs,
            crate::graphing::Viewport {
                x_min: -2.,
                x_max: 4.,
                y_min: -1.,
                y_max: 5.,
            },
            crate::graphing::SamplingOptions {
                samples: 9,
                ..Default::default()
            },
            &result.context,
        )
        .unwrap();
        assert_eq!(outputs[2].points.len(), 2);
    }
    /// A bare expression in plot variables is a function without a name, and graphs as
    /// it would after `f(…)=`: one variable is a curve in either mode, two a surface in 3D.
    #[test]
    fn unnamed_functions_graph_like_named_ones() {
        use crate::graphing::GraphKind;
        let graph = |three_d: bool, source: &str| {
            let document = Document {
                expressions: vec![row("g", source)],
                three_d,
                ..Default::default()
            };
            let result = document.evaluate().unwrap();
            assert_eq!(result.rows[0].error, None, "{source} in 3D: {three_d}");
            result.graphs.into_iter().next().map(|g| g.kind)
        };
        for three_d in [false, true] {
            for (source, expected) in [
                ("sin(t)", "sin(x)"),
                ("2u+1", "2x+1"),
                ("sin(t){t>0}", "sin(x) {x>0}"),
                ("tan(x)sec(x)", "tan(x)sec(x)"),
            ] {
                match graph(three_d, source) {
                    Some(GraphKind::Function { expression }) => assert_eq!(expression, expected),
                    other => panic!("{source} in 3D: {three_d} graphed as {other:?}"),
                }
            }
            // A function of y is a curve over y, as `f(y)=y^2` is.
            let curve = graph(three_d, "y^2");
            assert!(
                matches!(&curve, Some(GraphKind::Implicit { expression }) if expression == "(x)-(y^2)"),
                "{curve:?}"
            );
        }
        for (source, expected) in [
            ("sin(x)+sin(y)", "(sin(x)+sin(y))"),
            ("u*v^2", "(x*y^2)"),
            ("sin(y)+t", "(sin(y)+x)"),
        ] {
            let surface = graph(true, source);
            assert!(
                matches!(&surface, Some(GraphKind::HeightSurface3d { expression }) if expression == expected),
                "{source}: {surface:?}"
            );
            // In the plane, like `f(x,y)=…`, it is only a definition.
            assert!(graph(false, source).is_none(), "{source}");
        }
        // An undefined name asks for a slider instead.
        for three_d in [false, true] {
            let document = Document {
                expressions: vec![row("g", "sin(a)")],
                three_d,
                ..Default::default()
            };
            let result = document.evaluate().unwrap();
            assert!(result.graphs.is_empty());
            assert_eq!(result.rows[0].error.as_deref(), Some("unknown variable 'a'"));
        }
    }
    /// Desmos draws a named shape like an unnamed one, and Desmos Geometry names every
    /// object it constructs, so `S=segment(A,B)` must draw as `segment(A,B)` does.
    #[test]
    fn named_segments_lines_rays_and_arcs_are_drawn() {
        let document = Document {
            expressions: vec![
                row("a", "A=(0,0)"),
                row("s", "S=segment(A,(3,4))"),
                row("l", "L=line(A,(1,1))"),
                row("r", "R=ray(A,(-1,2))"),
                row("c", "C=arc((1,0),(0,1),(-1,0))"),
                row("n", "n=3"),
            ],
            ..Default::default()
        };
        let result = document.evaluate().unwrap();
        assert!(result.rows.iter().all(|row| row.error.is_none()));
        let drawn: Vec<&str> = result.graphs.iter().map(|g| g.id.as_str()).collect();
        assert_eq!(
            drawn,
            ["a", "s", "l", "r", "c"],
            "a number definition is still not drawn"
        );
    }
    /// A one-argument function is drawn as `y=f(x)` when it takes numbers, as in Desmos, even one undefined
    /// at every probe.
    #[test]
    fn functions_of_lists_and_matrices_are_not_drawn() {
        let document = Document {
            expressions: vec![
                row("square", "g(p)=p^2"),
                row("far", "h(t)=sqrt(t-10)"),
                row("total", "G(p)=total(p)"),
                row("weights", "A(p)=p[r] for r=[1...3]; c=[1]"),
                row("layer", "T(M)=tanh(M[r;c]) for r=[1...count(rows(M))]; c=[1]"),
                row("first", "F(L)=L[1]+L[2]"),
            ],
            ..Default::default()
        };
        let result = document.evaluate().unwrap();
        let drawn: Vec<&str> = result.graphs.iter().map(|g| g.id.as_str()).collect();
        assert_eq!(drawn, ["square", "far", "total"]);
    }
    #[test]
    fn regression_rows_define_parameters_and_plot_the_fit() {
        let d = Document {
            expressions: vec![
                row("x", "x_1=[1,2,3,4]"),
                row("y", "y_1=[3,5,7,9]"),
                row("fit", "y_1 ~ m x_1 + b"),
                row("use", "m+b"),
                row("e", "y_2 ~ a e^{k x_1}"),
                row("y2", "y_2=[2.7183,7.3891,20.0855,54.5982]"),
            ],
            ..Default::default()
        };
        let r = d.evaluate().unwrap();
        let fit = r.rows[2].regression.as_ref().unwrap();
        assert!(fit.r_squared > 0.999_999);
        let value = |name: &str| {
            fit.parameters
                .iter()
                .find(|p| p.name == name)
                .unwrap()
                .value
        };
        assert!((value("m") - 2.0).abs() < 1e-6 && (value("b") - 1.0).abs() < 1e-6);
        let sum = r.rows[3].value.as_ref().unwrap().as_number().unwrap();
        assert!((sum - 3.0).abs() < 1e-6);
        let k = r.context.variables["k"].as_number().unwrap();
        assert!((k - 1.0).abs() < 1e-3, "k = {k}");
        assert!(r.graphs.iter().any(|g| g.id == "fit"));
    }
    #[test]
    fn imaginary_unit_switches_on_complex_mode() {
        let d = Document {
            expressions: vec![
                row("z", "w=3+4i"),
                row("a", "abs(w)"),
                row("p", "(1+2i)(3-i)"),
            ],
            ..Default::default()
        };
        let r = d.evaluate().unwrap();
        assert_eq!(r.rows[1].value, Some(Value::Number(5.0)));
        assert_eq!(r.rows[2].value, Some(Value::Complex(5.0, 5.0)));
        let loops = Document {
            expressions: vec![row("l", "[i^2 for i=[1...3]]")],
            ..Default::default()
        };
        assert!(!loops.evaluate().unwrap().context.complex_mode);
    }
    #[test]
    fn degrees_survive_complex_mode() {
        // One row using i turns complex mode on; real trig elsewhere must still follow degrees.
        let d = Document {
            expressions: vec![
                row("z", "w=3+4i"),
                row("s", "sin(90)"),
                row("t", "arctan(1)"),
                row("a", "arg(i)"),
                row("n", "arg(-1)"),
            ],
            angle_mode: AngleMode::Degrees,
            ..Default::default()
        };
        let r = d.evaluate().unwrap();
        assert!(r.context.complex_mode);
        let num = |i: usize| match r.rows[i].value {
            Some(Value::Number(v)) => v,
            ref other => panic!("{other:?}"),
        };
        assert!((num(1) - 1.0).abs() < 1e-12);
        assert!((num(2) - 45.0).abs() < 1e-12);
        assert!((num(3) - 90.0).abs() < 1e-12);
        assert!((num(4) - 180.0).abs() < 1e-12);
    }
    #[test]
    fn real_errors_on_graph_rows_stay_visible() {
        let d = Document {
            expressions: vec![row("m", "det(5)"), row("g", "y=sin(x)")],
            ..Default::default()
        };
        let r = d.evaluate().unwrap();
        assert!(r.rows[0].error.is_some());
        assert!(r.rows[1].error.is_none());
    }

    #[test]
    fn regressions_publish_stable_residual_lists_and_chain() {
        let rows = |extra: Vec<ExpressionRow>| {
            let mut expressions = vec![
                row("x", "x_1=[1,2,3,4,5]"),
                row("y", "y_1=[2.1,3.9,6.2,7.8,10.1]"),
                row("fit1", "y_1 ~ m x_1 + b"),
                row("fit2", "y_1 ~ p x_1 + q"),
                row("e", "E=e_1+e_2"),
            ];
            expressions.extend(extra);
            expressions
        };
        let d = Document {
            expressions: rows(vec![]),
            ..Default::default()
        };
        let r = d.evaluate().unwrap();
        let first = r.rows[2].regression.as_ref().unwrap();
        let second = r.rows[3].regression.as_ref().unwrap();
        assert_eq!(
            (
                first.residual_variable.as_str(),
                second.residual_variable.as_str()
            ),
            ("e_1", "e_2")
        );
        assert!(first.is_linear && first.correlation_r.unwrap() > 0.99);
        let Value::List(e1) = &r.context.variables["e_1"] else {
            panic!("e_1 is not a list")
        };
        assert_eq!(e1.len(), 5);
        assert!((r.rows[4].value.as_ref().unwrap().as_number().is_err()));

        // A stored name wins over row order: dropping the first regression
        // must not rename the second one's residuals.
        let mut named = Document {
            expressions: rows(vec![]),
            ..Default::default()
        };
        named.regressions.insert(
            "fit2".into(),
            RegressionOptions {
                residual_variable: Some("e_2".into()),
                ..Default::default()
            },
        );
        named.expressions.remove(2);
        let r = named.evaluate().unwrap();
        let only = r.rows[2].regression.as_ref().unwrap();
        assert_eq!(only.residual_variable, "e_2");
        assert!(
            r.context.variables.contains_key("e_2") && !r.context.variables.contains_key("e_1")
        );

        // A later regression can fit the residuals of an earlier one.
        let d = Document {
            expressions: rows(vec![])
                .into_iter()
                .take(3)
                .chain([row("res", "e_1 ~ c x_1 + d")])
                .collect(),
            ..Default::default()
        };
        let r = d.evaluate().unwrap();
        assert!(r.rows[3].regression.is_some(), "{:?}", r.rows[3].error);
    }

    #[test]
    fn braced_exponent_models_still_plot_and_log_mode_is_per_row() {
        let mut d = Document {
            expressions: vec![
                row("x", "x_1=[1,2,3,4]"),
                row("y", "y_1=[2.7,7.4,20.1,54.6]"),
                row("fit", "y_1 ~ a e^{k x_1}"),
            ],
            ..Default::default()
        };
        assert!(d.evaluate().unwrap().graphs.iter().any(|g| g.id == "fit"));
        d.regressions.insert(
            "fit".into(),
            RegressionOptions {
                log_mode: true,
                ..Default::default()
            },
        );
        let r = d.evaluate().unwrap();
        let k = r.context.variables["k"].as_number().unwrap();
        assert!((k - 1.0).abs() < 0.01, "k = {k}");
    }

    fn value_of(rows: &[(&str, &str)], id: &str) -> Result<Value, String> {
        let d = Document {
            expressions: rows.iter().map(|(i, s)| row(i, s)).collect(),
            ..Default::default()
        };
        let r = d.evaluate()?;
        let row = r.rows.iter().find(|r| r.id == id).unwrap();
        match (&row.value, &row.error) {
            (_, Some(error)) => Err(error.clone()),
            (Some(value), None) => Ok(value.clone()),
            (None, None) => Err("no value".into()),
        }
    }

    #[test]
    fn derivatives_of_point_valued_functions() {
        let rows = [("q", "q=3"), ("n", "n(t)=(q,1)t"), ("a", "a=n'(1)")];
        assert_eq!(value_of(&rows, "a"), Ok(Value::Point(3.0, 1.0)));
        let rows = [
            ("t", "T(s)=(cos(s),sin(s),s)"),
            ("n", "N(s)=T'(s)/abs(T'(s))"),
            ("a", "a=N(0)"),
        ];
        let Value::Point3(x, y, z) = value_of(&rows, "a").unwrap() else {
            panic!("expected a 3D point");
        };
        let r = 2f64.sqrt() / 2.0;
        assert!(x.abs() < 1e-9 && (y - r).abs() < 1e-9 && (z - r).abs() < 1e-9);
    }

    #[test]
    fn primes_see_the_definitions_their_function_reads() {
        // An unrelated function must not change the evaluation order.
        for extra in [None, Some(("f", "f(t)=t"))] {
            let mut rows = vec![("p", "P=(1,2)"), ("g", "g(t)=P*t"), ("b", "b=g'(1)")];
            rows.extend(extra);
            assert_eq!(value_of(&rows, "b"), Ok(Value::Point(1.0, 2.0)));
        }
        // A name the function reads must exist even when its derivative is zero.
        let rows = [("g", "g(t)=Q*t+k"), ("b", "b=g'(1)")];
        assert!(value_of(&rows, "b").is_err_and(|e| e.contains("unknown variable")));
    }

    fn numbers(values: &[f64]) -> Value {
        Value::List(values.iter().copied().map(Value::Number).collect())
    }

    #[test]
    fn with_gives_recursion_base_cases() {
        let rows = [("h", "h(x)=h(x-1)+1 with h(0)=0"), ("a", "a=h(5)")];
        assert_eq!(value_of(&rows, "a"), Ok(Value::Number(5.0)));
        // Other bindings stay ordinary substitutions.
        let rows = [("h", "h(n)=h(n-1)*k with h(0)=1, k=2"), ("a", "a=h(3)")];
        assert_eq!(value_of(&rows, "a"), Ok(Value::Number(8.0)));
    }

    #[test]
    fn with_substitutes_whole_lists() {
        let rows = [("a", "a=Z[Z>3] with Z=[1...6]")];
        assert_eq!(value_of(&rows, "a"), Ok(numbers(&[4.0, 5.0, 6.0])));
        let rows = [("a", "a=total(L) with L=[1,2,3]")];
        assert_eq!(value_of(&rows, "a"), Ok(Value::Number(6.0)));
        let rows = [("a", "a=x^2 with x=[1,2,3]")];
        assert_eq!(value_of(&rows, "a"), Ok(numbers(&[1.0, 4.0, 9.0])));
    }

    #[test]
    fn recursive_functions_map_over_lists() {
        let rows = [("r", "r(n)={n=1:1, n*r(n-1)}"), ("a", "a=r([1...5])")];
        assert_eq!(value_of(&rows, "a"), Ok(numbers(&[1.0, 2.0, 6.0, 24.0, 120.0])));
    }

    #[test]
    fn semicolons_in_for_make_a_table() {
        let rows = [("a", "a=[p+10q for p=[1,2]; q=[1,2,3]]")];
        assert_eq!(
            value_of(&rows, "a"),
            Ok(Value::List(vec![
                numbers(&[11.0, 21.0, 31.0]),
                numbers(&[12.0, 22.0, 32.0]),
            ]))
        );
    }

    #[test]
    fn seeded_random_samples_and_distribution_draws() {
        let rows = [
            ("l", "L=[1...10]"),
            ("a", "a=random(L,3,7)"),
            ("b", "b=random(L,3,7)"),
            ("d", "d=normaldist().random"),
        ];
        let Ok(Value::List(a)) = value_of(&rows, "a") else {
            panic!("expected a list");
        };
        assert_eq!(a.len(), 3);
        assert!(a.iter().all(|v| matches!(v, Value::Number(n) if (1.0..=10.0).contains(n) && n.fract() == 0.0)));
        assert!(matches!(value_of(&rows, "d"), Ok(Value::Number(n)) if n.is_finite()));
    }

    #[test]
    fn integrals_across_jumps() {
        let rows = [("a", "a=integral({0.9<x<1, 0}, x, -2, 2)")];
        let Ok(Value::Number(a)) = value_of(&rows, "a") else {
            panic!("{:?}", value_of(&rows, "a"));
        };
        assert!((a - 0.1).abs() < 1e-9, "{a}");
    }

    #[test]
    fn whole_list_functions_apply_before_items() {
        let rows = [("a", "a=[1,5,3].max"), ("b", "b=[1,5,3].length")];
        assert_eq!(value_of(&rows, "a"), Ok(Value::Number(5.0)));
        assert_eq!(value_of(&rows, "b"), Ok(Value::Number(3.0)));
    }

    #[test]
    fn improper_integrals_converge_oscillate_or_diverge() {
        let number = |source: &str| match value_of(&[("a", source)], "a") {
            Ok(Value::Number(n)) => n,
            other => panic!("{source}: {other:?}"),
        };
        let pi = std::f64::consts::PI;
        assert!((number("a=integral(sin(x)/x, x, -infinity, infinity)") - pi).abs() < 1e-7);
        assert!((number("a=integral(sin(x)/x, x, 0, infinity)") - pi / 2.).abs() < 1e-7);
        assert!((number("a=integral(1/x^2, x, 1, infinity)") - 1.).abs() < 1e-8);
        assert!((number("a=integral(exp(-x^2), x, -infinity, infinity)") - pi.sqrt()).abs() < 1e-8);
        assert!((number("a=integral(exp(-x)*sin(x), x, 0, infinity)") - 0.5).abs() < 1e-8);
        for divergent in [
            "a=integral(1/(x*ln(x)), x, 2, infinity)",
            "a=integral(1/x, x, 1, infinity)",
            "a=integral(sin(x), x, 0, infinity)",
        ] {
            assert!(value_of(&[("a", divergent)], "a").is_err(), "{divergent}");
        }
    }

    #[test]
    fn for_ranges_over_a_whole_substitution() {
        let rows = [
            ("l", "L=[(1,0),(2,0),(3,0)]"),
            ("a", "a=[P.x+s with s=10, P=L[k] for k=[1...3]]"),
            ("b", "b=P.x with P=L[k] for k=[1...3]"),
        ];
        assert_eq!(value_of(&rows, "a"), Ok(numbers(&[11.0, 12.0, 13.0])));
        assert_eq!(value_of(&rows, "b"), Ok(numbers(&[1.0, 2.0, 3.0])));
    }

    #[test]
    fn restrictions_apply_to_shapes_and_colors() {
        let rows = [
            ("d", "d=1"),
            ("p", "p=polygon((0,0),(1,0),(0,1)){d=0, d=1}"),
            ("q", "q=polygon((0,0),(1,0),(0,1)){d=2}"),
            ("c", "c=rgb(255,0,0){d>0}"),
        ];
        assert!(matches!(value_of(&rows, "p"), Ok(Value::Polygon(_))));
        assert_eq!(value_of(&rows, "q"), Ok(Value::Undefined));
        assert!(matches!(value_of(&rows, "c"), Ok(Value::Color(_))));
    }

    #[test]
    fn deep_recursion_chains_and_nesting_evaluate() {
        crate::api::on_engine_stack(|| {
            // Recursion the (n, k) table cannot hold: an accumulator and a list.
            let rows = [("h", "h(m,k)={m=0:k, h(m-1,k+1)}"), ("a", "a=h(90,0)")];
            assert_eq!(value_of(&rows, "a"), Ok(Value::Number(90.0)));
            let rows = [("h", "h(m,L)={m=0:L, h(m-1,join(L,[m]))}"), ("a", "a=length(h(90,[0]))")];
            assert_eq!(value_of(&rows, "a"), Ok(Value::Number(91.0)));
            // A chain of definitions, each built on the last.
            let mut chain: Vec<(String, String)> = (1..=64)
                .map(|i| (format!("f{i}"), format!("f_{i}(x)=f_{}(x)+1", i - 1)))
                .collect();
            chain.push(("f0".into(), "f_0(x)=x".into()));
            chain.push(("a".into(), "a=f_64(1)".into()));
            let rows: Vec<(&str, &str)> = chain.iter().map(|(i, s)| (i.as_str(), s.as_str())).collect();
            assert_eq!(value_of(&rows, "a"), Ok(Value::Number(65.0)));
            // An iterated map written out: forty nested calls.
            let nested = format!("a={}0{}", "g(".repeat(40), ",1)".repeat(40));
            let rows = [("g", "g(p,q)=p+q"), ("a", nested.as_str())];
            assert_eq!(value_of(&rows, "a"), Ok(Value::Number(40.0)));
            // Past the limits is an error, never an overflow.
            let rows = [("h", "h(m,k)={m=0:k, h(m-1,k+1)}"), ("a", "a=h(5000,0)")];
            assert!(value_of(&rows, "a").is_err());
            let deep = format!("a={}1{}", "(1+".repeat(2000), ")".repeat(2000));
            assert!(value_of(&[("a", deep.as_str())], "a").is_err());
        });
    }

    #[test]
    fn a_condition_on_the_whole_list_keeps_all_or_nothing() {
        let rows = [("s", "s=[1,2]"), ("a", "a=s[length(s)=2]"), ("b", "b=s[length(s)=3]")];
        assert_eq!(value_of(&rows, "a"), Ok(numbers(&[1.0, 2.0])));
        assert_eq!(value_of(&rows, "b"), Ok(numbers(&[])));
    }

    #[test]
    fn latex_brackets_are_not_implicit_products() {
        let rows = [("a", r"\left(2\right)"), ("m", r"A=matrix\left(\left[\left[\left(1\right)\right]\right]\right)"), ("b", r"b\left(3\right)"), ("c", "b=2")];
        assert_eq!(value_of(&rows, "a"), Ok(Value::Number(2.0)));
        assert!(matches!(value_of(&rows, "m"), Ok(Value::Matrix(_))));
        assert_eq!(value_of(&rows, "b"), Ok(Value::Number(6.0)));
    }

    #[test]
    fn functions_returning_points_are_not_drawn_as_y_of_x() {
        let d = Document {
            expressions: vec![
                row("q", "q(n)={n=0:[(0,0)], join(q(n-1),[(n,n)])}"),
                row("k", "k(n)=[n,2n]"),
                // Undefined at 0, 1/2 and 1: its type shows only inside the domain.
                row("m", "m(t)=(sqrt(t-0.2),1){t<0.4}"),
            ],
            ..Default::default()
        };
        let graphs = d.evaluate().unwrap().graphs;
        assert!(!graphs.iter().any(|g| g.id == "q"), "{graphs:?}");
        assert!(!graphs.iter().any(|g| g.id == "m"), "{graphs:?}");
        assert_eq!(value_of(&[("p", "(0/0,1).x")], "p"), Ok(Value::Undefined));
        assert_eq!(value_of(&[("p", "p=(1/0).x")], "p"), Ok(Value::Undefined));
        assert!(graphs.iter().any(|g| g.id == "k"), "{graphs:?}");
    }

    #[test]
    fn infinity_is_a_value_and_division_by_zero_is_not() {
        let inf = f64::INFINITY;
        let value = |source: &str| value_of(&[("a", source)], "a");
        assert_eq!(value("a=[1,infinity,-infinity]"), Ok(numbers(&[1.0, inf, -inf])));
        assert_eq!(value("a=max([1,infinity])"), Ok(Value::Number(inf)));
        assert_eq!(value("a=sort([infinity,1,-infinity])"), Ok(numbers(&[-inf, 1.0, inf])));
        assert_eq!(value("a=ln(0)"), Ok(Value::Number(-inf)));
        assert_eq!(value("a=1/infinity"), Ok(Value::Number(0.0)));
        assert_eq!(value("a=exp(1000)"), Ok(Value::Number(inf)));
        // No value: the one-sided limits disagree, or the result is indeterminate.
        for undefined in ["a=1/0", "a=-1/0", "a=0^(-1)", "a=csc(0)", "a=coth(0)", "a=infinity-infinity", "a=0*infinity"] {
            assert_eq!(value(undefined), Ok(Value::Undefined), "{undefined}");
        }
        let rows = [("b", "b=infinity"), ("a", "a=b+1")];
        assert_eq!(value_of(&rows, "a"), Ok(Value::Number(inf)));
        // An all-undefined list has no maximum.
        assert_eq!(value("a=max([0/0])"), Ok(Value::Undefined));
        let json = serde_json::to_string(&numbers(&[inf, -inf, 2.0])).unwrap();
        assert!(json.contains("\"Infinity\"") && json.contains("\"-Infinity\""), "{json}");
        assert_eq!(serde_json::from_str::<Value>(&json).unwrap(), numbers(&[inf, -inf, 2.0]));
    }
}
