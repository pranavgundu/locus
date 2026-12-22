const GREEK: &[&str] = &[
    "alpha",
    "beta",
    "gamma",
    "delta",
    "epsilon",
    "zeta",
    "eta",
    "theta",
    "iota",
    "kappa",
    "omicron",
    "lambda",
    "mu",
    "nu",
    "xi",
    "pi",
    "rho",
    "sigma",
    "tau",
    "upsilon",
    "phi",
    "chi",
    "psi",
    "omega",
    "varepsilon",
    "vartheta",
    "varrho",
    "varsigma",
    "varkappa",
    "varpi",
    "varphi",
    "Alpha",
    "Beta",
    "Gamma",
    "Delta",
    "Epsilon",
    "Zeta",
    "Eta",
    "Theta",
    "Iota",
    "Kappa",
    "Lambda",
    "Mu",
    "Nu",
    "Xi",
    "Omicron",
    "Pi",
    "Rho",
    "Sigma",
    "Tau",
    "Upsilon",
    "Phi",
    "Chi",
    "Psi",
    "Omega",
    "GreekAlpha",
    "GreekBeta",
    "GreekGamma",
    "GreekDelta",
    "GreekEpsilon",
    "GreekZeta",
    "GreekEta",
    "GreekTheta",
    "GreekIota",
    "GreekKappa",
    "GreekLambda",
    "GreekMu",
    "GreekNu",
    "GreekXi",
    "GreekOmicron",
    "GreekPi",
    "GreekRho",
    "GreekSigma",
    "GreekTau",
    "GreekUpsilon",
    "GreekPhi",
    "GreekChi",
    "GreekPsi",
    "GreekOmega",
    "greekGamma",
];
// `width` and `height` are the graph paper's size in pixels, supplied by the calculator.
const WORDS: [&str; 10] = [
    "infinity", "theta", "and", "or", "with", "for", "of", "pi", "width", "height",
];
const GRAPH_COMMANDS: [&str; 5] = [
    "antiderivative",
    "indefinite_integral",
    "slopefield",
    "gradient",
    "vectorfield",
];
/// Functions Desmos lets you apply without parentheses: `\sin2x`, `\ln x`.
const PREFIX_FUNCTIONS: [&str; 21] = [
    "sin", "cos", "tan", "sec", "csc", "cot", "arcsin", "arccos", "arctan", "arcsec", "arccsc",
    "arccot", "sinh", "cosh", "tanh", "coth", "sech", "csch", "ln", "exp", "log",
];
const UNDERSCORE_COMMANDS: [&str; 7] = [
    "indefinite_integral",
    "speed_at",
    "eigenvectors_general",
    "normaldist",
    "vectorfield",
    "slopefield",
    "antiderivative",
];

pub fn to_source(latex: &str) -> Result<String, String> {
    source_at(latex, 0)
}

/// `depth` counts the arguments this text is already nested inside.
fn source_at(latex: &str, depth: usize) -> Result<String, String> {
    let normalized = normalize_greek_unicode(latex);
    let chars: Vec<char> = normalized.chars().collect();
    let mut out = String::with_capacity(normalized.len());
    let translator = Translator { s: &chars, depth: depth.into() };
    translator.run(0, chars.len(), &mut out)?;
    let source = split_letters(&out);
    // Recover domain declarations pasted by older editor versions, which
    // serialized TeX's thin spaces as commas. Coordinate/list commas remain.
    for (at, _) in source.match_indices("for") {
        let left = source[..at].trim_end();
        let right = source[at + 3..].trim_start();
        if let (Some(left), Some(right)) = (left.strip_suffix(','), right.strip_prefix(',')) {
            let depth = left.chars().fold(0i32, |n, c| {
                n + match c {
                    '(' | '[' | '{' => 1,
                    ')' | ']' | '}' => -1,
                    _ => 0,
                }
            });
            if depth == 0 {
                return Ok(format!("{} for {}", left.trim_end(), right.trim_start()));
            }
        }
    }
    Ok(source)
}

pub(crate) fn greek_symbol(c: char) -> Option<&'static str> {
    Some(match c {
        'α' => "alpha",
        'β' => "beta",
        'γ' => "greekGamma",
        'δ' => "delta",
        'ε' => "epsilon",
        'ϵ' => "varepsilon",
        'ζ' => "zeta",
        'η' => "eta",
        'θ' => "theta",
        'ϑ' => "vartheta",
        'ι' => "iota",
        'κ' => "kappa",
        'ϰ' => "varkappa",
        'λ' => "lambda",
        'μ' => "mu",
        'ν' => "nu",
        'ξ' => "xi",
        'ο' => "omicron",
        'π' => "pi",
        'ϖ' => "varpi",
        'ρ' => "rho",
        'ϱ' => "varrho",
        'σ' | 'ς' => "sigma",
        'τ' => "tau",
        'υ' => "upsilon",
        'φ' => "phi",
        'ϕ' => "varphi",
        'χ' => "chi",
        'ψ' => "psi",
        'ω' => "omega",
        'Α' => "GreekAlpha",
        'Β' => "GreekBeta",
        'Γ' => "GreekGamma",
        'Δ' => "GreekDelta",
        'Ε' => "GreekEpsilon",
        'Ζ' => "GreekZeta",
        'Η' => "GreekEta",
        'Θ' => "GreekTheta",
        'Ι' => "GreekIota",
        'Κ' => "GreekKappa",
        'Λ' => "GreekLambda",
        'Μ' => "GreekMu",
        'Ν' => "GreekNu",
        'Ξ' => "GreekXi",
        'Ο' => "GreekOmicron",
        'Π' => "GreekPi",
        'Ρ' => "GreekRho",
        'Σ' => "GreekSigma",
        'Τ' => "GreekTau",
        'Υ' => "GreekUpsilon",
        'Φ' => "GreekPhi",
        'Χ' => "GreekChi",
        'Ψ' => "GreekPsi",
        'Ω' => "GreekOmega",
        _ => return None,
    })
}

fn normalize_greek_unicode(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    for c in source.chars() {
        if let Some(alias) = greek_symbol(c) {
            out.push(' ');
            out.push_str(alias);
            out.push(' ');
        } else {
            out.push(c);
        }
    }
    out
}

struct Translator<'a> {
    s: &'a [char],
    depth: std::cell::Cell<usize>,
}

impl Translator<'_> {
    fn run(&self, mut i: usize, end: usize, out: &mut String) -> Result<(), String> {
        let depth = self.depth.get();
        if depth > crate::expression::MAX_NESTING {
            return Err("expression nesting is too deep".into());
        }
        self.depth.set(depth + 1);
        while i < end {
            i = self.step(i, end, out)?;
        }
        self.depth.set(depth);
        Ok(())
    }

    fn sub(&self, start: usize, end: usize) -> Result<String, String> {
        let mut out = String::new();
        self.run(start, end, &mut out)?;
        Ok(out)
    }

    fn skip_space(&self, mut i: usize, end: usize) -> usize {
        while i < end && self.s[i].is_whitespace() {
            i += 1;
        }
        i
    }

    fn command(&self, i: usize, end: usize) -> (usize, String) {
        let mut j = i + 1;
        while j < end && self.s[j].is_ascii_alphabetic() {
            j += 1;
        }
        if j == i + 1 && j < end {
            j += 1;
        }
        (j, self.s[i + 1..j].iter().collect())
    }

    fn group(&self, i: usize, end: usize) -> Result<(usize, usize, usize), String> {
        let i = self.skip_space(i, end);
        if i >= end {
            return Err("missing LaTeX argument".into());
        }
        if self.s[i] == '{' {
            let mut depth = 0;
            for j in i..end {
                match self.s[j] {
                    '\\' if j + 1 < end && matches!(self.s[j + 1], '{' | '}') => continue,
                    '{' if j == 0 || self.s[j - 1] != '\\' => depth += 1,
                    '}' if j == 0 || self.s[j - 1] != '\\' => {
                        depth -= 1;
                        if depth == 0 {
                            return Ok((j + 1, i + 1, j));
                        }
                    }
                    _ => {}
                }
            }
            return Err("unclosed LaTeX brace".into());
        }
        if self.s[i] == '\\' {
            let (next, _) = self.command(i, end);
            return Ok((next, i, next));
        }
        Ok((i + 1, i, i + 1))
    }

    fn raw(&self, start: usize, end: usize) -> String {
        self.s[start..end].iter().collect::<String>()
    }

    fn term_end(&self, start: usize, end: usize) -> usize {
        let mut depth = 0i32;
        let mut i = self.skip_space(start, end);
        let first = i;
        while i < end {
            let c = self.s[i];
            if c == '\\' {
                let (next, name) = self.command(i, end);
                match name.as_str() {
                    "left" | "{" => depth += 1,
                    "right" | "}" => {
                        if depth == 0 {
                            return i;
                        }
                        depth -= 1;
                    }
                    "pm" | "mp" if depth == 0 && i != first => return i,
                    "le" | "leq" | "ge" | "geq" | "lt" | "gt" | "ne" | "neq" | "to"
                    | "rightarrow"
                        if depth == 0 =>
                    {
                        return i;
                    }
                    _ => {}
                }
                i = next;
                continue;
            }
            match c {
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => {
                    if depth == 0 {
                        return i;
                    }
                    depth -= 1;
                }
                '+' | '-' | '±' | '∓' if depth == 0 && i != first => return i,
                ',' | '=' | '<' | '>' | ':' if depth == 0 => return i,
                _ => {}
            }
            i += 1;
        }
        end
    }

    fn limits(
        &self,
        mut i: usize,
        end: usize,
    ) -> Result<(usize, Option<String>, Option<String>), String> {
        let (mut lower, mut upper) = (None, None);
        loop {
            let j = self.skip_space(i, end);
            match self.s.get(j) {
                Some('_') if lower.is_none() && j < end => {
                    let (next, a, b) = self.group(j + 1, end)?;
                    lower = Some(self.sub(a, b)?);
                    i = next;
                }
                Some('^') if upper.is_none() && j < end => {
                    let (next, a, b) = self.group(j + 1, end)?;
                    upper = Some(self.sub(a, b)?);
                    i = next;
                }
                _ => return Ok((i, lower, upper)),
            }
        }
    }

    fn big_operator(
        &self,
        name: &str,
        i: usize,
        end: usize,
        out: &mut String,
    ) -> Result<usize, String> {
        let (i, lower, upper) = self.limits(i, end)?;
        let (Some(lower), Some(upper)) = (lower, upper) else {
            return Err(format!("\\{name} needs lower and upper limits"));
        };
        let Some((variable, start)) = lower.split_once('=') else {
            return Err(format!("\\{name} lower limit must look like n=1"));
        };
        let body_end = self.term_end(i, end);
        let body = self.sub(i, body_end)?;
        if body.trim().is_empty() {
            return Err(format!("\\{name} is missing its body"));
        }
        let function = if name == "sum" { "sum" } else { "product" };
        out.push_str(&format!(
            "{function}(({body}),{},({}),({upper}))",
            variable.trim(),
            start.trim()
        ));
        Ok(body_end)
    }

    fn differential_variable(&self, start: usize, end: usize) -> Option<(usize, String)> {
        let i = self.skip_space(start, end);
        if i >= end {
            return None;
        }
        let (mut next, raw) = if matches!(self.s[i], '\\' | '{') {
            let (next, a, b) = self.group(i, end).ok()?;
            (next, self.raw(a, b))
        } else {
            let mut next = i;
            while next < end && (self.s[next].is_ascii_alphanumeric() || self.s[next] == '_') {
                next += 1;
            }
            let name = self.raw(i, next);
            let base = name.split('_').next().unwrap_or("");
            if base.len() != 1 && !GREEK.contains(&base) {
                // `dxdy`: one letter, then the next differential.
                if !self.s[i].is_ascii_alphabetic() || name.contains('_') {
                    return None;
                }
                (i + 1, self.raw(i, i + 1))
            } else {
                (next, name)
            }
        };
        let mut variable = source_at(&raw, self.depth.get()).ok()?.trim().to_string();
        let subscript = self.skip_space(next, end);
        if self.s.get(subscript) == Some(&'_') {
            let (after, a, b) = self.group(subscript + 1, end).ok()?;
            variable.push('_');
            variable.push_str(&self.raw(a, b));
            next = after;
        }
        let mut chars = variable.chars();
        if !chars
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
            || !chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            return None;
        }
        Some((next, variable))
    }

    fn differential(&self, start: usize, end: usize) -> Option<(usize, usize, String)> {
        let mut depth = 0i32;
        let mut i = start;
        while i < end {
            let c = self.s[i];
            if c == '\\' {
                let (next, name) = self.command(i, end);
                match name.as_str() {
                    "left" | "{" => depth += 1,
                    "right" | "}" => depth -= 1,
                    "mathrm" | "differentialD" | "operatorname" if depth == 0 => {
                        let (after, a, b) = if name == "differentialD" {
                            (next, next, next)
                        } else {
                            self.group(next, end).ok()?
                        };
                        if (name == "differentialD" || self.raw(a, b) == "d")
                            && let Some((var_end, variable)) =
                                self.differential_variable(after, end)
                        {
                            return Some((i, var_end, variable));
                        }
                    }
                    _ => {}
                }
                i = next;
                continue;
            }
            match c {
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth -= 1,
                c if depth == 0 && c.is_ascii_alphabetic() => {
                    // Letters typed together are split into names and factors, as the integrand
                    // will be, so `xdx` ends in a differential and `distance` holds none.
                    let mut next = i;
                    while next < end && self.s[next].is_ascii_alphabetic() {
                        next += 1;
                    }
                    let run = self.raw(i, next);
                    // A name after `.` is a member (`a.cdf`), never split.
                    if i == start || self.s[i - 1] != '.' {
                        let mut at = i;
                        for piece in split_run(&run) {
                            if matches!(piece, "d" | "dx" | "dy")
                                && let Some((var_end, variable)) =
                                    self.differential_variable(at + 1, end)
                            {
                                // Joined to the letters before it, `d` may still be a factor:
                                // the `d` of `adb dx`, or of `cd dx`, yields to the one set apart.
                                let glued = at > start && self.s[at - 1].is_ascii_alphabetic();
                                if !glued
                                    || !(self.later_differential(at + 1, end)
                                        || variable == "d" && var_end < end
                                            && self.s[var_end].is_ascii_alphabetic())
                                {
                                    return Some((at, var_end, variable));
                                }
                            }
                            at += piece.len();
                        }
                    }
                    i = next;
                    continue;
                }
                _ => {}
            }
            i += 1;
        }
        None
    }

    /// Whether a `d` set apart from the letters before it follows in the same term.
    fn later_differential(&self, start: usize, end: usize) -> bool {
        let mut depth = 0i32;
        let mut i = start;
        while i < end {
            match self.s[i] {
                '\\' => {
                    let (next, name) = self.command(i, end);
                    match name.as_str() {
                        "left" | "{" => depth += 1,
                        "right" | "}" => depth -= 1,
                        "int" if depth == 0 => return false,
                        _ => {}
                    }
                    i = next;
                    continue;
                }
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth -= 1,
                '+' | '-' | '=' | ',' if depth == 0 => return false,
                'd' if depth == 0
                    && !self.s[i - 1].is_ascii_alphabetic()
                    && self.differential_variable(i + 1, end).is_some() =>
                {
                    return true;
                }
                _ => {}
            }
            i += 1;
        }
        false
    }

    /// What an integral's limits are followed by: the body, the variable, and where it ends.
    fn integrand(&self, i: usize, end: usize) -> Result<(String, String, usize), String> {
        let missing = || "integral is missing its differential, e.g. dx".to_string();
        let mut found = self.differential(i, end);
        // `\int\int f\,dx\,dy`: each inner integral claims the nearest
        // differential, so this one takes the next unclaimed one.
        if let Some((d_start, ..)) = found {
            let mut inner = self.count_integrals(i, d_start);
            while inner > 0 {
                let Some((_, d_end, _)) = found else { break };
                let Some(next) = self.differential(d_end, end) else {
                    // None left over: it may be in a fraction, `\int\frac{dx}{x}+\int ydy`.
                    match self.fraction_integrand(i, end)? {
                        Some(fraction) => return Ok(fraction),
                        None => break,
                    }
                };
                inner += self.count_integrals(d_end, next.0);
                found = Some(next);
                inner -= 1;
            }
        }
        let Some((d_start, d_end, variable)) = found else {
            return self.fraction_integrand(i, end)?.ok_or_else(missing);
        };
        let body = self.sub(i, d_start)?;
        // `\int_0^1 dx` integrates 1.
        let body = if body.trim().is_empty() { "1".into() } else { body };
        Ok((body, variable, d_end))
    }

    /// `\int\frac{dx}{x}`: the differential ends a numerator, whose fraction ends the integral.
    fn fraction_integrand(&self, start: usize, end: usize) -> Result<Option<(String, String, usize)>, String> {
        let mut depth = 0i32;
        let mut i = start;
        while i < end {
            match self.s[i] {
                '\\' => {
                    let (next, name) = self.command(i, end);
                    match name.as_str() {
                        "left" | "{" => depth += 1,
                        "right" | "}" => depth -= 1,
                        "int" if depth == 0 => return Ok(None),
                        "frac" | "dfrac" | "tfrac" | "cfrac" if depth == 0 => {
                            let (after, a, b) = self.group(next, end)?;
                            let (after, da, db) = self.group(after, end)?;
                            if let Some((d_start, d_end, variable)) = self.differential(a, b)
                                && self.skip_space(d_end, b) == b
                            {
                                let before = self.sub(start, i)?;
                                let top = self.sub(a, d_start)?;
                                let top = if top.trim().is_empty() { "1".into() } else { top };
                                let quotient = format!("(({top})/({}))", self.sub(da, db)?);
                                let body = if before.trim().is_empty() { quotient } else { format!("({before})*{quotient}") };
                                return Ok(Some((body, variable, after)));
                            }
                            i = after;
                            continue;
                        }
                        _ => {}
                    }
                    i = next;
                    continue;
                }
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth -= 1,
                _ => {}
            }
            i += 1;
        }
        Ok(None)
    }

    fn integral(&self, i: usize, end: usize, out: &mut String) -> Result<usize, String> {
        let (i, lower, upper) = self.limits(i, end)?;
        // The editor serializes an unbounded ∫ with two empty limit blocks.
        let lower = lower.filter(|s| !s.trim().is_empty());
        let upper = upper.filter(|s| !s.trim().is_empty());
        let (body, variable, d_end) = self.integrand(i, end)?;
        match (lower, upper) {
            (Some(lower), Some(upper)) => out.push_str(&format!(
                "integral(({body}),{variable},({lower}),({upper}))"
            )),
            (None, None) => out.push_str(&format!("antiderivative(({body}),{variable})")),
            _ => return Err("integral needs both lower and upper limits".into()),
        }
        Ok(d_end)
    }

    fn count_integrals(&self, start: usize, end: usize) -> usize {
        let mut count = 0;
        let mut i = start;
        while i < end {
            if self.s[i] == '\\' {
                let (next, name) = self.command(i, end);
                count += usize::from(name == "int");
                i = next;
            } else {
                i += 1;
            }
        }
        count
    }

    /// `\begin{bmatrix}1&2\\3&4\end{bmatrix}` is the matrix [[1,2],[3,4]].
    fn environment(&self, next: usize, end: usize, out: &mut String) -> Result<usize, String> {
        let (after, a, b) = self.group(next, end)?;
        let kind = self.raw(a, b);
        if !matches!(
            kind.trim(),
            "matrix" | "bmatrix" | "pmatrix" | "Bmatrix" | "vmatrix" | "Vmatrix"
        ) {
            return Err(format!("unsupported LaTeX environment '{kind}'"));
        }
        let closing = format!("\\end{{{kind}}}");
        let body_end = (after..end)
            .find(|&k| self.raw(k, (k + closing.chars().count()).min(end)) == closing)
            .ok_or_else(|| format!("unclosed {kind} environment"))?;
        let mut rows = Vec::new();
        let mut cells = Vec::new();
        let (mut cell, mut depth, mut k) = (after, 0i32, after);
        while k <= body_end {
            let at_end = k == body_end;
            let c = if at_end { '\0' } else { self.s[k] };
            match c {
                '{' => depth += 1,
                '}' => depth -= 1,
                _ => {}
            }
            let row_break = c == '\\' && self.s.get(k + 1) == Some(&'\\');
            if depth == 0 && (at_end || c == '&' || row_break) {
                cells.push(self.sub(cell, k)?.trim().to_string());
                if at_end || row_break {
                    if cells.iter().any(|c| !c.is_empty()) {
                        rows.push(format!("[{}]", cells.join(",")));
                    }
                    cells.clear();
                }
                k += if row_break { 2 } else { 1 };
                cell = k;
                continue;
            }
            k += 1;
        }
        let matrix = format!("matrix([{}])", rows.join(","));
        if kind.trim().starts_with('v') || kind.trim().starts_with('V') {
            out.push_str(&format!(" det({matrix}) "));
        } else {
            out.push_str(&format!(" {matrix} "));
        }
        Ok(body_end + closing.chars().count())
    }

    /// Whether a factorial or an index comes next.
    fn postfix_follows(&self, i: usize, end: usize) -> bool {
        let i = self.skip_space(i, end);
        match self.s[..end].get(i) {
            Some('!') => self.s[..end].get(i + 1) != Some(&'='),
            Some('[') => true,
            Some('\\') => {
                let (next, name) = self.command(i, end);
                name == "left" && self.s[..end].get(self.skip_space(next, end)) == Some(&'[')
            }
            _ => false,
        }
    }

    fn step(&self, i: usize, end: usize, out: &mut String) -> Result<usize, String> {
        let c = self.s[i];
        match c {
            '\\' => self.backslash(i, end, out),
            '^' => {
                let (next, a, b) = self.group(i + 1, end)?;
                let inner = self.sub(a, b)?;
                if inner.trim() == "'" {
                    out.push('\'');
                } else {
                    // Drawn after a raised exponent, `!` and `[2]` apply to the whole power.
                    if self.postfix_follows(next, end)
                        && let Some(base) = power_base(out)
                    {
                        out.insert(base, '(');
                        out.push_str(&format!("^({inner}))"));
                    } else {
                        out.push_str(&format!("^({inner})"));
                    }
                }
                Ok(next)
            }
            '_' => {
                let (next, a, b) = self.group(i + 1, end)?;
                // Auto-operator names can occur inside a typed subscript:
                // indefinite_{\operatorname{integral}} is still an identifier.
                let inner = self.sub(a, b)?.trim().to_string();
                if inner.is_empty() || !inner.chars().all(|c| c.is_ascii_alphanumeric()) {
                    return Err("subscripts must contain only letters and digits".into());
                }
                // Commands emit a separator after their name. A subscript
                // belongs to that name, including upright function names.
                out.truncate(out.trim_end().len());
                // `F'_{0}` is the derivative of `F_0`: the subscript is part of
                // the name, so the primes move after it.
                let primes = out.len() - out.trim_end_matches('\'').len();
                out.truncate(out.len() - primes);
                out.push('_');
                out.push_str(&inner);
                out.push_str(&"'".repeat(primes));
                // `A_{0}B_{0}` and `c_{1}k` are products of two names, not one
                // longer identifier.
                if self.s.get(next).is_some_and(char::is_ascii_alphanumeric) {
                    out.push(' ');
                }
                Ok(next)
            }
            '~' => {
                out.push(' ');
                Ok(i + 1)
            }
            '·' | '×' => {
                out.push('*');
                Ok(i + 1)
            }
            '≤' => {
                out.push_str("<=");
                Ok(i + 1)
            }
            '≥' => {
                out.push_str(">=");
                Ok(i + 1)
            }
            '−' => {
                out.push('-');
                Ok(i + 1)
            }
            'π' => {
                out.push_str(" pi ");
                Ok(i + 1)
            }
            'θ' => {
                out.push_str(" theta ");
                Ok(i + 1)
            }
            _ => {
                out.push(c);
                Ok(i + 1)
            }
        }
    }

    fn backslash(&self, i: usize, end: usize, out: &mut String) -> Result<usize, String> {
        let (next, name) = self.command(i, end);
        let word = |out: &mut String, w: &str| {
            // Keep a word after a decimal point glued to it so `.\operatorname{cdf}`
            // becomes `.cdf` and stays a member access instead of ". c df".
            if !out.ends_with('.') {
                out.push(' ');
            }
            out.push_str(w);
            out.push(' ');
        };
        match name.as_str() {
            "," | ";" | ":" | "!" | " " | "quad" | "qquad" => out.push(' '),
            "displaystyle" => {}
            // Delimiter sizing carries no meaning for the value.
            "big" | "Big" | "bigg" | "Bigg" | "bigl" | "bigr" | "Bigl" | "Bigr" | "biggl"
            | "biggr" | "Biggl" | "Biggr" => {}
            "lfloor" => out.push_str(" floor("),
            "lceil" => out.push_str(" ceil("),
            "rfloor" | "rceil" => out.push(')'),
            "{" | "lbrace" => out.push('{'),
            "}" | "rbrace" => out.push('}'),
            "|" | "vert" | "lvert" | "rvert" | "mid" => out.push('|'),
            "%" => out.push('%'),
            "left" | "right" => {
                let j = self.skip_space(next, end);
                if self.s.get(j) == Some(&'.') {
                    return Ok(j + 1);
                }
                // `\left|` and `\right|` say which bar opens and which closes,
                // so nested absolute values such as |1-|x|| stay unambiguous.
                let bar = if self.s.get(j) == Some(&'|') {
                    Some(j + 1)
                } else if self.s.get(j) == Some(&'\\') {
                    let (after, command) = self.command(j, end);
                    matches!(command.as_str(), "vert" | "lvert" | "rvert" | "|").then_some(after)
                } else {
                    None
                };
                if let Some(after) = bar {
                    out.push_str(if name == "left" { " abs(" } else { ")" });
                    return Ok(after);
                }
            }
            "" => out.push(' '),
            "frac" | "dfrac" | "tfrac" | "cfrac" => {
                let (after_num, na, nb) = self.group(next, end)?;
                let (after_den, da, db) = self.group(after_num, end)?;
                let numerator = self.raw(na, nb);
                let denominator = self.raw(da, db);
                let numerator_trimmed = numerator.trim();
                let denominator_trimmed = denominator.trim();
                if let Some(partial_body) = numerator_trimmed.strip_prefix("\\partial")
                    && let Some(variable) = denominator_trimmed.strip_prefix("\\partial")
                {
                    let variable = source_at(variable.trim(), self.depth.get())?;
                    let variable = variable.trim();
                    if !variable.is_empty()
                        && variable
                            .chars()
                            .all(|c| c.is_ascii_alphanumeric() || c == '_')
                    {
                        if partial_body.trim().is_empty() {
                            let j = self.skip_space(after_den, end);
                            let term_end = self.term_end(j, end);
                            let body = self.sub(j, term_end)?;
                            if !body.trim().is_empty() {
                                out.push_str(&format!("derivative(({body}),{variable})"));
                                return Ok(term_end);
                            }
                        } else {
                            let body = source_at(partial_body.trim(), self.depth.get())?;
                            out.push_str(&format!("derivative(({body}),{variable})"));
                            return Ok(after_den);
                        }
                    }
                }
                // A named differential, e.g. df/dx, means the derivative of
                // the named function evaluated at x, not d*f divided by d*x.
                if let (Some(body), Some(variable)) = (
                    numerator_trimmed.strip_prefix('d'),
                    denominator_trimmed.strip_prefix('d'),
                ) {
                    let body = source_at(body, self.depth.get())?;
                    let variable = source_at(variable, self.depth.get())?;
                    let (body, variable) = (body.trim(), variable.trim());
                    if !body.is_empty()
                        && !variable.is_empty()
                        && body.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                        && variable
                            .chars()
                            .all(|c| c.is_ascii_alphanumeric() || c == '_')
                    {
                        out.push_str(&format!("derivative({body}({variable}),{variable})"));
                        return Ok(after_den);
                    }
                }
                let leibniz = denominator_trimmed
                    .strip_prefix('d')
                    .map(|v| source_at(v, self.depth.get()))
                    .transpose()?;
                let leibniz = leibniz.as_deref().map(str::trim).filter(|v| {
                    numerator.trim() == "d"
                        && v.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                        && !v.is_empty()
                });
                if let Some(variable) = leibniz {
                    let j = self.skip_space(after_den, end);
                    let term_end = self.term_end(j, end);
                    let body = self.sub(j, term_end)?;
                    // Written out rather than as `d/d{variable}(…)`: letter
                    // splitting would turn `dtheta` into `d*theta`.
                    out.push_str(&format!("derivative(({body}),{variable})"));
                    return Ok(term_end);
                }
                out.push_str(&format!(
                    "(({})/({}))",
                    self.sub(na, nb)?,
                    self.sub(da, db)?
                ));
                return Ok(after_den);
            }
            "sqrt" => {
                let j = self.skip_space(next, end);
                if self.s.get(j) == Some(&'[') {
                    let close = (j..end)
                        .find(|&k| self.s[k] == ']')
                        .ok_or("unclosed root index")?;
                    let degree = self.sub(j + 1, close)?;
                    let (after, a, b) = self.group(close + 1, end)?;
                    out.push_str(&format!("nthroot(({}),({degree}))", self.sub(a, b)?));
                    return Ok(after);
                }
                let (after, a, b) = self.group(j, end)?;
                out.push_str(&format!("sqrt({})", self.sub(a, b)?));
                return Ok(after);
            }
            "operatorname" | "mathrm" | "mathit" | "mathbf" | "text" | "textrm" | "textit"
            | "mathsf" => {
                let (after, a, b) = self.group(next, end)?;
                let inner: String = self.raw(a, b).split_whitespace().collect();
                word(out, &inner);
                return Ok(after);
            }
            "log" => {
                let j = self.skip_space(next, end);
                if self.s.get(j) == Some(&'_') {
                    let (after, a, b) = self.group(j + 1, end)?;
                    let base = self.sub(a, b)?;
                    let k = self.skip_space(after, end);
                    let arg_end = if self.s.get(k) == Some(&'(')
                        || self.raw(k, (k + 5).min(end)) == "\\left"
                    {
                        self.term_end_closing(k, end)
                    } else {
                        self.term_end(k, end)
                    };
                    let argument = self.sub(k, arg_end)?;
                    out.push_str(&format!("logbase(({argument}),({base}))"));
                    return Ok(arg_end);
                }
                return self.prefix_function("log", next, end, out);
            }
            "begin" => return self.environment(next, end, out),
            "sum" | "prod" => return self.big_operator(&name, next, end, out),
            "int" => return self.integral(next, end, out),
            "sgn" => word(out, "sign"),
            "cdot" | "ast" => out.push('*'),
            "times" => out.push('×'),
            // `a \pm b` is the list [a+b, a-b] (see the parser), so `y=\pm\sqrt{x}` draws both halves.
            "pm" => out.push('±'),
            "mp" => out.push('∓'),
            "div" => out.push('/'),
            "le" | "leq" | "leqslant" => out.push_str("<="),
            "ge" | "geq" | "geqslant" => out.push_str(">="),
            "ne" | "neq" => out.push_str("!="),
            "lt" => out.push('<'),
            "gt" => out.push('>'),
            "land" | "wedge" => word(out, "and"),
            "lor" | "vee" => word(out, "or"),
            "to" | "rightarrow" => out.push_str("->"),
            "ldots" | "dots" | "cdots" => out.push_str("..."),
            "infty" => word(out, "infinity"),
            "prime" => out.push('\''),
            "exponentialE" => word(out, "e"),
            "imaginaryI" => word(out, "i"),
            "differentialD" => out.push('d'),
            "degree" | "circ" => out.push('°'),
            "sim" => out.push('~'),
            n if PREFIX_FUNCTIONS.contains(&n) => {
                return self.prefix_function(n, next, end, out);
            }
            "min" | "max" | "gcd" | "det" | "lcm" | "mod" | "arg" => word(out, &name),
            g if GREEK.contains(&g) => {
                let alias = if g.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
                    format!("Greek{g}")
                } else if g == "gamma" {
                    "greekGamma".to_string()
                } else {
                    g.to_string()
                };
                word(out, &alias);
            }
            _ => return Err(format!("unsupported LaTeX command '\\{name}'")),
        }
        Ok(next)
    }

    /// `\sin`, `\ln` and friends written without parentheses.
    fn prefix_function(
        &self,
        name: &str,
        next: usize,
        end: usize,
        out: &mut String,
    ) -> Result<usize, String> {
        let mut j = self.skip_space(next, end);
        let mut power = None;
        if self.s.get(j) == Some(&'^') {
            let (after, a, b) = self.group(j + 1, end)?;
            power = Some((self.sub(a, b)?, j));
            j = self.skip_space(after, end);
        }
        let parenthesized = self.s.get(j) == Some(&'(') || {
            let k = self.skip_space(j + 5, end);
            self.raw(j, (j + 5).min(end)) == "\\left" && self.s.get(k) == Some(&'(')
        };
        let argument_end = if parenthesized || j >= end {
            j
        } else {
            self.prefix_argument_end(j, end)
        };
        let argument = self.sub(j, argument_end)?;
        if argument.trim().is_empty() {
            // `\sin(x)`, `\sin^{2}(x)`: the parenthesized call is handled
            // when the source is compiled.
            out.push(' ');
            out.push_str(name);
            if let Some((_, at)) = power {
                return Ok(at);
            }
            out.push(' ');
            return Ok(j);
        }
        let invertible = !matches!(name, "ln" | "log" | "exp") && !name.starts_with("arc");
        out.push(' ');
        match power.as_ref().map(|(p, _)| p.trim().replace(' ', "")) {
            Some(p) if p == "-1" && invertible => {
                out.push_str(&format!("arc{name}(({argument}))"));
            }
            Some(_) => {
                let (p, _) = power.expect("power is present");
                out.push_str(&format!("({name}(({argument})))^({p})"));
            }
            None => out.push_str(&format!("{name}(({argument}))")),
        }
        out.push(' ');
        Ok(argument_end)
    }

    fn prefix_argument_end(&self, start: usize, end: usize) -> usize {
        let mut depth = 0i32;
        let mut i = self.skip_space(start, end);
        let first = i;
        while i < end {
            let c = self.s[i];
            if c == '\\' {
                let (mut next, name) = self.command(i, end);
                // The bar of `\left|`/`\right|` belongs to the delimiter.
                if matches!(name.as_str(), "left" | "right") && self.s.get(next) == Some(&'|') {
                    next += 1;
                }
                match name.as_str() {
                    "left" | "{" => depth += 1,
                    "right" | "}" => {
                        if depth == 0 {
                            return i;
                        }
                        depth -= 1;
                    }
                    "pm" | "mp" if depth == 0 && i != first => return i,
                    "le" | "leq" | "ge" | "geq" | "lt" | "gt" | "ne" | "neq" | "to"
                    | "rightarrow" | "sim" | "," | ";" | " " | "quad" | "qquad"
                        if depth == 0 && i != first =>
                    {
                        return i;
                    }
                    n if depth == 0
                        && i != first
                        && (PREFIX_FUNCTIONS.contains(&n) || n == "log") =>
                    {
                        // `\sin x\cdot\cos x`: the dot joins the two functions.
                        return self.operator_start(first, i).unwrap_or(i);
                    }
                    "operatorname" if depth == 0 => {
                        if let Ok((_, a, b)) = self.group(next, end)
                            && matches!(self.raw(a, b).trim(), "for" | "with" | "and" | "or")
                        {
                            return i;
                        }
                    }
                    _ => {}
                }
                i = next;
                continue;
            }
            match c {
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => {
                    if depth == 0 {
                        return i;
                    }
                    depth -= 1;
                }
                // A sign after a product belongs to the term: `\sin x\cdot-1`.
                '+' | '-' | '±' | '∓'
                    if depth == 0 && i != first && self.operator_start(first, i).is_none() =>
                {
                    return i;
                }
                ',' | '=' | '<' | '>' | ':' | '|' | '~' | ';' if depth == 0 => return i,
                _ => {}
            }
            i += 1;
        }
        end
    }

    /// Where the product or quotient sign that ends the text before `at` begins.
    fn operator_start(&self, first: usize, at: usize) -> Option<usize> {
        let mut end = at;
        while end > first && self.s[end - 1].is_whitespace() {
            end -= 1;
        }
        if end > first && matches!(self.s[end - 1], '*' | '/' | '·' | '×') {
            return Some(end - 1);
        }
        ["\\cdot", "\\times", "\\div"].iter().find_map(|command| {
            let start = end.checked_sub(command.len()).filter(|start| *start > first)?;
            (self.raw(start, end) == *command).then_some(start)
        })
    }

    fn term_end_closing(&self, j: usize, end: usize) -> usize {
        let mut depth = 0i32;
        let mut i = j;
        while i < end {
            if self.s[i] == '\\' {
                let (next, name) = self.command(i, end);
                if name == "left" {
                    depth += 1;
                } else if name == "right" {
                    depth -= 1;
                    if depth == 0 {
                        let k = self.skip_space(next, end);
                        return (k + 1).min(end);
                    }
                }
                i = next;
                continue;
            }
            match self.s[i] {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        return i + 1;
                    }
                }
                _ => {}
            }
            i += 1;
        }
        end
    }
}

fn split_letters(source: &str) -> String {
    let chars: Vec<char> = source.chars().collect();
    let mut out = String::with_capacity(source.len() + 8);
    let mut i = 0;
    while i < chars.len() {
        if let Some(token) = UNDERSCORE_COMMANDS.iter().find(|token| {
            let token_chars: Vec<char> = token.chars().collect();
            chars
                .get(i..i + token_chars.len())
                .is_some_and(|slice| slice == token_chars)
                && chars
                    .get(i + token_chars.len())
                    .is_none_or(|next| !next.is_ascii_alphanumeric() && *next != '_')
        }) {
            out.push_str(token);
            i += token.chars().count();
            continue;
        }
        // A subscript is part of its name, however many letters it has:
        // `v_ar`, `c_olor`, `b_eforeNoon`.
        if chars[i] == '_' && i > 0 && chars[i - 1].is_ascii_alphanumeric() {
            out.push('_');
            i += 1;
            while i < chars.len() && chars[i].is_ascii_alphanumeric() {
                out.push(chars[i]);
                i += 1;
            }
            continue;
        }
        if !chars[i].is_ascii_alphabetic() {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len() && chars[i].is_ascii_alphabetic() {
            i += 1;
        }
        let run: String = chars[start..i].iter().collect();
        let after_dot = start > 0 && chars[start - 1] == '.';
        let subscripted = chars.get(i) == Some(&'_');
        // `g(1).yg(3)` is the y coordinate times g(3), as in Desmos: a
        // coordinate projection does not absorb the name written after it.
        if after_dot
            && run.len() > 1
            && matches!(run.as_bytes()[0], b'x' | b'y' | b'z')
            && !keep_whole(&run)
        {
            out.push_str(&run[..1]);
            out.push(' ');
            i = start + 1;
            continue;
        }
        if after_dot || run.len() == 1 || keep_whole(&run) {
            out.push_str(&run);
            continue;
        }
        let pieces = split_run(&run);
        out.push(' ');
        out.push_str(&pieces.join(" "));
        if !subscripted {
            out.push(' ');
        }
    }
    out
}

/// Where the operand that ends `out` starts, for a power written after it: a name with its
/// subscript and primes, a number, or a bracket with the function it is applied to. None if
/// that is unclear: `f(x)` may be a call or a product.
fn power_base(out: &str) -> Option<usize> {
    let text = out.trim_end().trim_end_matches('\'');
    // The last whole name in the letters that end `text`.
    let name_start = |text: &str| {
        let run = text.len() - text.bytes().rev().take_while(u8::is_ascii_alphabetic).count();
        split_run(&text[run..]).last().map(|name| text.len() - name.len())
    };
    let last = text.chars().next_back()?;
    if matches!(last, ')' | ']') {
        let mut depth = 0;
        let open = text.char_indices().rev().find_map(|(i, c)| {
            match c {
                ')' | ']' => depth += 1,
                '(' | '[' => depth -= 1,
                _ => {}
            }
            (depth == 0).then_some(i)
        })?;
        let before = text[..open].trim_end();
        if last == ']' && !before.is_empty() && !before.ends_with(['+', '-', '*', '/', '(', ',', '=']) {
            return None;
        }
        if !before.ends_with(|c: char| c.is_ascii_alphanumeric() || c == '\'') {
            return Some(open);
        }
        if before.ends_with(|c: char| c.is_ascii_digit()) && !before.contains('_') {
            return Some(open);
        }
        let start = name_start(before)?;
        return crate::expression::is_builtin_function(&before[start..]).then_some(start);
    }
    if !last.is_ascii_alphanumeric() {
        return None;
    }
    let word = text.len() - text.bytes().rev().take_while(|b| b.is_ascii_alphanumeric()).count();
    if text[..word].ends_with('_') {
        return name_start(&text[..word - 1]);
    }
    if last.is_ascii_digit() {
        let number = text.bytes().rev().take_while(|b| b.is_ascii_digit() || *b == b'.').count();
        return Some(text.len() - number);
    }
    name_start(text)
}

/// The names and single letters a run of letters stands for, longest name first.
fn split_run(run: &str) -> Vec<&str> {
    if run.len() == 1 || keep_whole(run) {
        return vec![run];
    }
    let mut pieces = Vec::new();
    let mut k = 0;
    while k < run.len() {
        let len = (2..=run.len() - k)
            .rev()
            .find(|&len| keep_whole(&run[k..k + len]))
            .unwrap_or(1);
        pieces.push(&run[k..k + len]);
        k += len;
    }
    pieces
}

fn keep_whole(name: &str) -> bool {
    crate::expression::is_builtin_function(name)
        || GREEK.contains(&name)
        || GRAPH_COMMANDS.contains(&name)
        || WORDS.contains(&name)
        || matches!(name, "deg" | "true" | "false" | "dx" | "dy")
}

#[cfg(test)]
mod tests {
    use super::to_source;
    use crate::expression::{Context, Value, evaluate};

    fn eval(latex: &str) -> f64 {
        let mut context = Context::default();
        context.variables.insert("a".into(), Value::Number(2.0));
        context.variables.insert("x".into(), Value::Number(3.0));
        let source = to_source(latex).unwrap();
        evaluate(&source, &context)
            .unwrap_or_else(|e| panic!("{latex} -> {source}: {e}"))
            .as_number()
            .unwrap()
    }

    #[test]
    fn upright_underscored_functions_keep_their_names() {
        assert!((eval(r"\operatorname{speed}_{at}((t^2,3t),t,2)") - 5.0).abs() < 1e-9);
        let source =
            to_source(r"\operatorname{eigenvectors}_{general}(matrix([[1,0],[0,2]]))").unwrap();
        assert!(source.contains("eigenvectors_general"), "{source}");
    }

    #[test]
    fn all_greek_commands_and_unicode_keep_case_and_variants() {
        for (latex, name) in [
            ("\\Gamma", "GreekGamma"),
            ("\\varpi", "varpi"),
            ("\\Omicron", "GreekOmicron"),
            ("α", "alpha"),
            ("ϑ", "vartheta"),
            ("Ω", "GreekOmega"),
        ] {
            assert_eq!(to_source(latex).unwrap().trim(), name);
        }
        let source = to_source("\\Gamma x").unwrap();
        let context = Context {
            variables: crate::expression::Variables::from([
                ("GreekGamma".into(), Value::Number(2.0)),
                ("x".into(), Value::Number(3.0)),
            ]),
            ..Context::default()
        };
        assert_eq!(evaluate(&source, &context).unwrap(), Value::Number(6.0));
    }

    #[test]
    fn desmos_editor_notation_round_trips() {
        let close = |latex: &str, expected: f64| {
            let value = eval(latex);
            assert!(
                (value - expected).abs() < 1e-12,
                "{latex} = {value}, expected {expected}"
            );
        };
        close("\\sin^{2}\\left(\\frac{\\pi}{6}\\right)", 0.25);
        close("\\sin^{-1}\\left(0.5\\right)", std::f64::consts::FRAC_PI_6);
        close("\\arcsin\\left(0.5\\right)", std::f64::consts::FRAC_PI_6);
        close("\\cos\\left(60^{\\circ}\\right)", 0.5);
        close("\\log_{2}\\left(8\\right)", 3.0);
        close("\\operatorname{mean}\\left(1,2,3\\right)", 2.0);
        close("\\operatorname{arcsinh}\\left(0\\right)", 0.0);
        close("\\left[5,6,7,8\\right]\\left[2\\right]", 6.0);
        close("\\operatorname{erf}\\left(0\\right)", 0.0);
        close(
            "\\operatorname{normaldist}\\left(\\right).\\operatorname{cdf}\\left(0\\right)",
            0.5,
        );
        assert_eq!(
            to_source("normaldist\\left(\\left[0,0\\right],matrix\\left(\\left[\\left[1,0\\right],\\left[0,1\\right]\\right]\\right)\\right).\\operatorname{covariance}")
                .unwrap()
                .trim(),
            "normaldist([0,0],matrix([[1,0],[0,1]])).covariance"
        );
        assert_eq!(
            to_source(
                "\\operatorname{normaldist}\\left(\\right).\\operatorname{cdf}\\left(0\\right)"
            )
            .unwrap()
            .trim(),
            "normaldist ().cdf (0)"
        );
        close(
            "\\left(\\left(1,2,3\\right)\\times\\left(4,5,6\\right)\\right).x",
            -3.0,
        );
        close("2\\times3", 6.0);
        assert_eq!(
            to_source("y_{1}\\sim mx_{1}+b")
                .unwrap()
                .matches('~')
                .count(),
            1
        );
    }

    #[test]
    fn translates_editor_latex() {
        assert_eq!(eval("ax"), 6.0);
        assert_eq!(eval("\\frac{x}{a}"), 1.5);
        assert_eq!(eval("x^{a}"), 9.0);
        assert_eq!(eval("\\sqrt[3]{27}"), 3.0);
        assert_eq!(eval("\\left|x-5\\right|"), 2.0);
        assert_eq!(eval("\\log_{2}\\left(8\\right)"), 3.0);
        assert_eq!(eval("\\log_2 8"), 3.0);
        assert_eq!(eval("\\sum_{n=1}^{4}n^2+1"), 31.0);
        // A raw brace group keeps its commas inside the summand.
        assert_eq!(eval("\\sum_{w=0}^{3}\\{w=2,0\\}w"), 2.0);
        assert_eq!(eval("\\prod_{n=1}^{4}n"), 24.0);
        assert_eq!(
            eval("\\operatorname{mean}\\left(\\left[1,2,3\\right]\\right)"),
            2.0
        );
        assert_eq!(eval("2\\cdot\\pi x"), 6.0 * std::f64::consts::PI);
        assert!((eval("\\int_{0}^{x}t^2dt") - 9.0).abs() < 1e-9);
        assert!((eval("\\int_0^1 2u\\,\\mathrm{d}u") - 1.0).abs() < 1e-9);
        assert!((eval("\\frac{d}{dx}x^2") - 6.0).abs() < 1e-6);
        assert_eq!(eval("\\sin x\\cdot0+\\max\\left(a,x\\right)"), 3.0);
        assert!((eval("\\cos55") - 55f64.cos()).abs() < 1e-12);
        assert!(
            (eval("\\frac{20\\cos55-0.18\\left(75.183\\right)}{6}")
                - ((20.0 * 55f64.cos() - 0.18 * 75.183) / 6.0))
                .abs()
                < 1e-12
        );
        assert_eq!(eval("\\left\\{x>a:1,0\\right\\}"), 1.0);
    }

    #[test]
    fn parametric_domains_accept_spacing_and_legacy_editor_commas() {
        let expected = "(sin(3t+a),sin(4t))for0<=t<=2pi";
        for latex in [
            r"\left(\sin(3t+a),\sin(4t)\right)\,for\,0\le t\le 2\pi",
            r"\left(\sin(3t+a),\sin(4t)\right)\ for\ 0\le t\le 2\pi",
            r"\left(\sin(3t+a),\sin(4t)\right),for,0\le t\le 2\pi",
        ] {
            assert_eq!(
                to_source(latex).unwrap().replace(' ', ""),
                expected,
                "{latex}"
            );
        }
        // Never remove coordinate or list separators inside a group.
        assert_eq!(to_source("(1,2)").unwrap().replace(' ', ""), "(1,2)");
        assert_eq!(
            to_source("[1,for,2]").unwrap().replace(' ', ""),
            "[1,for,2]"
        );
    }

    #[test]
    fn indefinite_integrals_accept_editor_limits_and_operator_subscripts() {
        for latex in [r"\int x^2 dx", r"\int_{ }^{ }x^2\ dx"] {
            let source = to_source(latex).unwrap();
            assert_eq!(source.replace(' ', ""), "antiderivative((x^(2)),x)");
        }
        let source =
            to_source(r"indefinite_{\operatorname{integral}}\left(x^{2},x\right)").unwrap();
        assert_eq!(source, "indefinite_integral(x^(2),x)");
        assert!(
            to_source(r"\int_{0}^{ } x dx")
                .unwrap_err()
                .contains("both")
        );
        assert!(
            to_source(r"\int_{ }^{1} x dx")
                .unwrap_err()
                .contains("both")
        );
        assert!(
            to_source(r"\int_{ }^{ } x")
                .unwrap_err()
                .contains("differential")
        );
        assert!(to_source(r"x_{a+b}").is_err());
    }

    #[test]
    fn translates_partial_derivative_notation() {
        let mut context = Context::default();
        context.variables.insert("x".into(), Value::Number(3.));
        context.variables.insert("y".into(), Value::Number(5.));
        for latex in [
            r"\frac{\partial (x^2+y^2)}{\partial x}",
            r"\frac{\partial}{\partial x}(x^2+y^2)",
        ] {
            let source = to_source(latex).unwrap();
            assert_eq!(
                evaluate(&source, &context).unwrap(),
                Value::Number(6.),
                "{latex} -> {source}"
            );
        }
    }
    #[test]
    fn calculus_notation_accepts_greek_differentials_and_variables() {
        for latex in [
            r"\int_0^1 \theta^2 d\theta",
            r"\int_0^1 θ^2 dθ",
            r"\int_0^1 \theta^2 \mathrm{d}\theta",
        ] {
            let source = to_source(latex).unwrap();
            let value = evaluate(&source, &Context::default())
                .unwrap()
                .as_number()
                .unwrap();
            assert!((value - 1.0 / 3.0).abs() < 1e-10, "{latex} -> {source}");
        }
        let mut context = Context::default();
        context.variables.insert("alpha".into(), Value::Number(3.0));
        let source = to_source(r"\frac{\partial \alpha^2}{\partial \alpha}").unwrap();
        assert_eq!(evaluate(&source, &context).unwrap(), Value::Number(6.0));
    }

    fn eval_with(latex: &str, variables: &[(&str, Value)]) -> Value {
        let mut context = Context::default();
        for (name, value) in variables {
            context.variables.insert((*name).into(), value.clone());
        }
        let source = to_source(latex).unwrap_or_else(|e| panic!("{latex}: {e}"));
        let source = crate::expression::implicit_products(&source, &|_| false);
        evaluate(&source, &context).unwrap_or_else(|e| panic!("{latex} -> {source}: {e}"))
    }

    fn close_to(latex: &str, variables: &[(&str, f64)], expected: f64) {
        let variables: Vec<_> = variables
            .iter()
            .map(|(n, v)| (*n, Value::Number(*v)))
            .collect();
        let value = eval_with(latex, &variables).as_number().unwrap();
        assert!(
            (value - expected).abs() < 1e-9,
            "{latex} = {value}, expected {expected}"
        );
    }

    /// Values checked against the Desmos calculator.
    #[test]
    fn bare_function_arguments_take_the_whole_product() {
        let q = 0.2;
        close_to(r"\sin2x_{1}", &[("x_1", 0.25)], 0.5f64.sin());
        close_to(r"\cos3q", &[("q", q)], (3.0 * q).cos());
        close_to(r"\sin\pi q", &[("q", q)], (std::f64::consts::PI * q).sin());
        close_to(
            r"\sin q\cdot\pi",
            &[("q", q)],
            (std::f64::consts::PI * q).sin(),
        );
        close_to(r"\sin q^{2}", &[("q", q)], (q * q).sin());
        close_to(r"\ln2q", &[("q", q)], (2.0 * q).ln());
        close_to(r"\sin2\left(q+1\right)", &[("q", 1.0)], 4f64.sin());
        close_to(r"\sin^{2}q", &[("q", 1.0)], 1f64.sin().powi(2));
        close_to(r"\sin^{-1}0.5q", &[("q", 1.0)], 0.5f64.asin());
        close_to(r"\log100q", &[("q", 1.0)], 2.0);
        close_to(r"\cos t+q", &[("t", 1.0), ("q", 2.0)], 1f64.cos() + 2.0);
        // Desmos asks for parentheses here; the reading is unambiguous.
        close_to(r"\sin q\cos q", &[("q", 1.0)], 1f64.sin() * 1f64.cos());
        close_to(r"\sin\left|q-3\right|", &[("q", 1.0)], 2f64.sin());
    }

    #[test]
    fn subscripts_are_part_of_one_name() {
        for (latex, name) in [
            (r"v_{ar}", "v_ar"),
            (r"c_{olor}", "c_olor"),
            (r"b_{eforeNoon}", "b_eforeNoon"),
            (r"x_{or}", "x_or"),
            (r"a_{dapt}", "a_dapt"),
        ] {
            assert_eq!(to_source(latex).unwrap().trim(), name);
        }
        close_to(r"A_{0}B_{0}", &[("A_0", 2.0), ("B_0", 3.0)], 6.0);
        close_to(r"c_{1}k\left(2\right)", &[("c_1", 2.0), ("k", 3.0)], 12.0);
        assert_eq!(
            to_source(r"F'_{0}\left(t\right)").unwrap().replace(' ', ""),
            "F_0'(t)"
        );
    }

    #[test]
    fn names_before_parentheses_multiply_when_not_functions() {
        close_to(r"t\left(1+2\right)", &[("t", 2.0)], 6.0);
        close_to(r"x\frac{1}{2}", &[("x", 3.0)], 1.5);
        let functions = std::collections::HashSet::from(["f".to_string()]);
        let source = crate::expression::implicit_products("f(x)+g(x)+sin(x)+a.cdf(2)", &|n| {
            functions.contains(n)
        });
        assert_eq!(source, "f(x)+g*(x)+sin(x)+a.cdf(2)");
        assert_eq!(
            crate::expression::implicit_products("2e5(x)+v_1 (2)", &|_| false),
            "2e5(x)+v_1 *(2)"
        );
    }

    #[test]
    fn projections_do_not_absorb_the_next_name() {
        let point = Value::Point(1.0, 2.0);
        let mut context = Context::default();
        context.variables.insert("p".into(), point);
        context.variables.insert("g".into(), Value::Number(3.0));
        let source = to_source(r"p.yg").unwrap();
        assert_eq!(evaluate(&source, &context).unwrap(), Value::Number(6.0));
    }

    #[test]
    fn desmos_list_piecewise_and_bar_syntax() {
        close_to(r"\left|1-\left|0.5-2\right|\right|", &[], 0.5);
        let list = Value::List(vec![1.0, 5.0, 9.0].into_iter().map(Value::Number).collect());
        assert_eq!(
            eval_with(r"L\left[...2\right]", &[("L", list.clone())]),
            Value::List(vec![Value::Number(1.0), Value::Number(5.0)])
        );
        assert_eq!(
            eval_with(r"L\left[L>2\operatorname{and}L<8\right]", &[("L", list)]),
            Value::List(vec![Value::Number(5.0)])
        );
        close_to(r"\left\{\right\}", &[], 1.0);
        close_to(r"3\left\{\right\}", &[], 3.0);
        close_to(r"\sin\theta\ ", &[("theta", 1.0)], 1f64.sin());
    }

    #[test]
    fn a_postfix_after_an_exponent_applies_to_the_power() {
        close_to(r"2^{3}!", &[], 40320.0);
        close_to(r"2^{3!}", &[], 64.0);
        close_to(r"5\cdot2^{2}!", &[], 120.0);
        close_to(r"3x^{2}!", &[("x", 2.0)], 72.0);
        close_to(r"x_{1}^{2}!", &[("x_1", 2.0)], 24.0);
        close_to(r"\left(1+1\right)^{2}!+1", &[], 25.0);
        close_to(r"\left|-2\right|^{2}!", &[], 24.0);
        close_to(r"\pi^{0}!", &[], 1.0);
        let list = Value::List([4.0, 9.0, 16.0].into_iter().map(Value::Number).collect());
        let index = |latex: &str| eval_with(latex, &[("L", list.clone())]);
        assert_eq!(index(r"L^{2}\left[2\right]"), Value::Number(81.0));
        assert_eq!(index(r"2^{L}[1]"), Value::Number(16.0));
        // `!=` is a relation, and a name before brackets may be a product.
        assert_eq!(to_source(r"x^{2}!=3").unwrap().replace(' ', ""), "x^(2)!=3");
        assert_eq!(to_source(r"f\left(x\right)^{2}!").unwrap().replace(' ', ""), "f(x)^(2)!");
    }

    #[test]
    fn integrals_of_one_and_with_the_differential_in_a_numerator() {
        close_to(r"\int_{0}^{3}dx", &[], 3.0);
        close_to(r"\int_{1}^{2}\frac{dx}{x}", &[], 2f64.ln());
        close_to(r"\int_{1}^{2}3\frac{2dx}{x}+1", &[], 6.0 * 2f64.ln() + 1.0);
        close_to(r"\int_{1}^{2}\frac{dx}{x}+\int_{0}^{1}2ydy", &[], 2f64.ln() + 1.0);
        close_to(r"\int_{0}^{1}\int_{0}^{2}dxdy", &[], 2.0);
        assert!(to_source(r"\int_{0}^{1}\frac{x}{2}").is_err());
    }

    #[test]
    fn nested_integrals_and_matrix_environments() {
        close_to(r"\int_{0}^{1}\int_{0}^{2}xy\ dx\ dy", &[], 1.0);
        close_to(r"\int_{0}^{1}\int_{0}^{y}1dxdy", &[], 0.5);
        let source = to_source(r"\begin{bmatrix}1&2\\3&4\end{bmatrix}").unwrap();
        assert_eq!(source.replace(' ', ""), "matrix([[1,2],[3,4]])");
        close_to(r"\begin{vmatrix}1&2\\3&4\end{vmatrix}", &[], -2.0);
    }
}

#[cfg(test)]
mod delimiter_tests {
    use super::to_source;

    #[test]
    fn floor_ceiling_sign_and_sized_delimiters_read_like_their_plain_forms() {
        let plain = |latex: &str| {
            to_source(latex)
                .unwrap()
                .split_whitespace()
                .collect::<String>()
        };
        assert_eq!(plain(r"y=\lfloor x\rfloor"), "y=floor(x)");
        assert_eq!(plain(r"y=\left\lceil x+1\right\rceil"), "y=ceil(x+1)");
        assert_eq!(plain(r"y=\sgn(x)"), "y=sign(x)");
        assert_eq!(plain(r"y=\cfrac{1}{x}"), plain(r"y=\frac{1}{x}"));
        assert_eq!(plain(r"y=\bigl(x+1\bigr)^2"), "y=(x+1)^(2)");
    }
}
