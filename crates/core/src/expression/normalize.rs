use super::MAX_SOURCE_BYTES;

fn braced_group(source: &str, start: usize) -> Result<(usize, &str), String> {
    let bytes = source.as_bytes();
    if bytes.get(start) != Some(&b'{') {
        return Err("expected a braced LaTeX argument".into());
    }
    let mut depth = 1usize;
    let mut i = start + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Ok((i + 1, &source[start + 1..i]));
                }
            }
            _ => {}
        }
        i += 1;
    }
    Err("unclosed LaTeX brace".into())
}

pub(super) fn normalize_latex(source: &str) -> Result<String, String> {
    if source.len() > MAX_SOURCE_BYTES {
        return Err("expression is too long".into());
    }
    let mut out = String::with_capacity(source.len());
    let mut i = 0usize;
    while i < source.len() {
        let bytes = source.as_bytes();
        if bytes[i] == b'\\' {
            let start = i;
            i += 1;
            let command_start = i;
            while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
                i += 1;
            }
            if command_start == i {
                return Err(format!("unsupported LaTeX escape at byte {start}"));
            }
            let command = &source[command_start..i];
            match command {
                "left" | "right" => {}
                "frac" => {
                    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                        i += 1;
                    }
                    let (next, numerator) = braced_group(source, i)?;
                    i = next;
                    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                        i += 1;
                    }
                    let (next, denominator) = braced_group(source, i)?;
                    i = next;
                    out.push_str("((");
                    out.push_str(&normalize_latex(numerator)?);
                    out.push_str(")/(");
                    out.push_str(&normalize_latex(denominator)?);
                    out.push_str("))");
                }
                "sqrt" => {
                    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                        i += 1;
                    }
                    let (next, value) = braced_group(source, i)?;
                    i = next;
                    out.push_str("sqrt(");
                    out.push_str(&normalize_latex(value)?);
                    out.push(')');
                }
                "cdot" | "times" => out.push('*'),
                "pm" => out.push('±'),
                "mp" => out.push('∓'),
                "pi" => out.push_str("pi"),
                "theta" => out.push_str("theta"),
                "alpha" => out.push_str("alpha"),
                "beta" => out.push_str("beta"),
                "gamma" => out.push_str("gamma"),
                "le" | "leq" => out.push_str("<="),
                "ge" | "geq" => out.push_str(">="),
                "neq" => out.push_str("!="),
                "land" => out.push_str(" and "),
                "lor" => out.push_str(" or "),
                "operatorname" => {
                    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                        i += 1;
                    }
                    let (next, name) = braced_group(source, i)?;
                    i = next;
                    if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                        return Err("operatorname must contain only letters, digits, or '_'".into());
                    }
                    out.push_str(name);
                }
                "sin" | "cos" | "tan" | "asin" | "acos" | "atan" | "sinh" | "cosh" | "tanh"
                | "ln" | "log" | "exp" => out.push_str(command),
                _ => return Err(format!("unsupported LaTeX command '\\{command}'")),
            }
            continue;
        }
        if bytes[i] == b'^' && bytes.get(i + 1) == Some(&b'{') {
            let (next, value) = braced_group(source, i + 1)?;
            i = next;
            out.push_str("^(");
            out.push_str(&normalize_latex(value)?);
            out.push(')');
            continue;
        }
        if bytes[i] == b'_' && bytes.get(i + 1) == Some(&b'{') {
            let (next, value) = braced_group(source, i + 1)?;
            if value.is_empty() || !value.bytes().all(|b| b.is_ascii_alphanumeric()) {
                return Err("LaTeX subscripts must contain only letters and digits".into());
            }
            out.push('_');
            out.push_str(value);
            i = next;
            continue;
        }
        let ch = source[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    Ok(out)
}

pub(super) fn is_identifier_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}
const INVERTIBLE_FUNCTIONS: &[&str] = &[
    "sin", "cos", "tan", "csc", "sec", "cot", "sinh", "cosh", "tanh", "csch", "sech", "coth",
];
const POWERED_FUNCTIONS: &[&str] = &[
    "sin", "cos", "tan", "csc", "sec", "cot", "sinh", "cosh", "tanh", "csch", "sech", "coth", "ln",
    "log",
];

pub(crate) fn normalize_symbols(source: &str) -> String {
    if source.is_ascii() && !source.contains('^') && !source.contains("log_") {
        return source.to_string();
    }
    let source = source
        .replace("^(°)", "°")
        .replace("^{°}", "°")
        .replace("^°", "°");
    let mut text = String::with_capacity(source.len() + 8);
    let mut chars = source.chars().peekable();
    while let Some(ch) = chars.next() {
        if let Some(alias) = crate::latex::greek_symbol(ch) {
            if text
                .chars()
                .last()
                .is_some_and(|c| c.is_ascii_alphanumeric())
            {
                text.push(' ');
            }
            text.push_str(alias);
            if chars.peek().is_some_and(|c| c.is_alphanumeric()) {
                text.push(' ');
            }
            continue;
        }
        match ch {
            '°' => text.push_str(" __degree "),
            '−' | '–' => text.push('-'),
            '≤' => text.push_str("<="),
            '≥' => text.push_str(">="),
            '≠' => text.push_str("!="),
            '∞' => text.push_str("infinity"),
            'θ' => text.push_str("theta"),
            'τ' => text.push_str("tau"),
            'φ' => text.push_str("phi"),
            'ρ' => text.push_str("rho"),
            '√' => text.push_str("sqrt"),
            '→' => text.push_str("->"),
            '⁰' | '¹' | '²' | '³' | '⁴' | '⁵' | '⁶' | '⁷' | '⁸' | '⁹' | '⁻' | '⁺' =>
            {
                text.push_str("^(");
                let digit = |c| match c {
                    '⁰' => Some('0'),
                    '¹' => Some('1'),
                    '²' => Some('2'),
                    '³' => Some('3'),
                    '⁴' => Some('4'),
                    '⁵' => Some('5'),
                    '⁶' => Some('6'),
                    '⁷' => Some('7'),
                    '⁸' => Some('8'),
                    '⁹' => Some('9'),
                    '⁻' => Some('-'),
                    '⁺' => Some('+'),
                    _ => None,
                };
                text.push(digit(ch).unwrap());
                while let Some(next) = chars.peek().copied().and_then(digit) {
                    text.push(next);
                    chars.next();
                }
                text.push(')');
            }
            _ => text.push(ch),
        }
    }
    let text = text.replace("^-^", "^-");
    let bytes = text.as_bytes();
    let mut output = String::with_capacity(text.len());
    let mut i = 0;
    while i < bytes.len() {
        if !(bytes[i].is_ascii_alphabetic()) || (i > 0 && is_identifier_byte(bytes[i - 1])) {
            let ch = text[i..].chars().next().expect("valid boundary");
            output.push(ch);
            i += ch.len_utf8();
            continue;
        }
        let start = i;
        while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
            i += 1;
        }
        let name = &text[start..i];
        let rest = &text[i..];
        if name == "log"
            && let Some(after) = rest.strip_prefix('_')
        {
            let (base, consumed) = if let Some(inner) = after.strip_prefix('{') {
                match inner.find('}') {
                    Some(end) => (&inner[..end], end + 2),
                    None => ("", 0),
                }
            } else {
                let len = after
                    .bytes()
                    .take_while(|b| b.is_ascii_alphanumeric() || *b == b'.')
                    .count();
                (&after[..len], len)
            };
            if !base.is_empty() && after[consumed..].trim_start().starts_with('(') {
                let open = i
                    + 1
                    + consumed
                    + (after[consumed..].len() - after[consumed..].trim_start().len());
                if let Some(close) = matching_paren(bytes, open) {
                    output.push_str("logbase(");
                    output.push_str(&normalize_symbols(&text[open + 1..close]));
                    output.push_str(",(");
                    output.push_str(base);
                    output.push_str("))");
                    i = close + 1;
                    continue;
                }
            }
        }
        if (POWERED_FUNCTIONS.contains(&name) || INVERTIBLE_FUNCTIONS.contains(&name))
            && let Some((power, open)) = function_power(bytes, i)
            && let Some(close) = matching_paren(bytes, open)
        {
            let compact: String = power.chars().filter(|c| !c.is_whitespace()).collect();
            if compact == "-1" && INVERTIBLE_FUNCTIONS.contains(&name) {
                output.push_str("arc");
                output.push_str(name);
                i = open;
                continue;
            }
            if POWERED_FUNCTIONS.contains(&name) && compact != "-1" {
                output.push('(');
                output.push_str(name);
                output.push('(');
                output.push_str(&normalize_symbols(&text[open + 1..close]));
                output.push_str("))^(");
                output.push_str(&power);
                output.push(')');
                i = close + 1;
                continue;
            }
        }
        output.push_str(name);
    }
    output
}

fn function_power(bytes: &[u8], at: usize) -> Option<(String, usize)> {
    let skip = |mut k: usize| {
        while bytes.get(k).is_some_and(u8::is_ascii_whitespace) {
            k += 1;
        }
        k
    };
    let mut k = skip(at);
    if bytes.get(k) != Some(&b'^') {
        return None;
    }
    k = skip(k + 1);
    let (power, after) = match bytes.get(k)? {
        b'{' => {
            let close = k + bytes[k..].iter().position(|b| *b == b'}')?;
            (&bytes[k + 1..close], close + 1)
        }
        b'(' => {
            let close = matching_paren(bytes, k)?;
            (&bytes[k + 1..close], close + 1)
        }
        _ => {
            let negative = usize::from(bytes[k] == b'-');
            let len = negative
                + bytes[k + negative..]
                    .iter()
                    .take_while(|b| b.is_ascii_digit())
                    .count();
            (&bytes[k..k + len], k + len)
        }
    };
    let open = skip(after);
    (bytes.get(open) == Some(&b'(') && !power.is_empty())
        .then(|| (String::from_utf8_lossy(power).trim().to_string(), open))
}

fn matching_paren(bytes: &[u8], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (offset, byte) in bytes[open..].iter().enumerate() {
        match byte {
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(open + offset);
                }
            }
            _ => {}
        }
    }
    None
}

pub(super) fn normalize_domain_restriction(source: &str) -> Result<String, String> {
    let trimmed_end = source.trim_end();
    if !trimmed_end.ends_with('}') {
        return Ok(source.to_string());
    }
    let bytes = trimmed_end.as_bytes();
    let mut braces = 0isize;
    let mut parens = 0isize;
    let mut brackets = 0isize;
    let mut start = None;
    for (index, byte) in bytes.iter().enumerate().rev() {
        match byte {
            b'}' => braces += 1,
            b'{' => {
                braces -= 1;
                if braces == 0 && parens == 0 && brackets == 0 {
                    start = Some(index);
                    break;
                }
                if braces < 0 {
                    return Err("unmatched domain restriction brace".into());
                }
            }
            b')' => parens += 1,
            b'(' => parens -= 1,
            b']' => brackets += 1,
            b'[' => brackets -= 1,
            _ => {}
        }
    }
    let Some(start) = start else {
        return Err("unclosed domain restriction brace".into());
    };
    let condition = trimmed_end[start + 1..bytes.len() - 1].trim();
    if condition.is_empty() {
        // `x\{\}` restricts nothing; a bare `{}` is the empty piecewise, 1.
        let body = trimmed_end[..start].trim_end();
        if body.is_empty() || body.ends_with(['+', '-', '±', '∓', '*', '/', '^', '(', ',', '=', '<', '>']) {
            return Ok(source.to_string());
        }
        return Ok(format!("{body}{}", &source[trimmed_end.len()..]));
    }
    let mut nested = 0isize;
    let mut has_piece_separator = false;
    for byte in condition.bytes() {
        match byte {
            b'{' => nested += 1,
            b'}' => nested -= 1,
            b':' if nested == 0 => has_piece_separator = true,
            _ => {}
        }
    }
    if has_piece_separator {
        return Ok(source.to_string());
    }
    let body = trimmed_end[..start].trim_end();
    if body.is_empty() {
        return Ok(source.to_string());
    }
    // `{a, b}` holds where either does, as the branches of a piecewise would.
    let parts = top_level_commas(condition);
    let condition = if parts.len() > 1 && parts.iter().all(|part| part.contains(['<', '>', '=', '≤', '≥'])) {
        parts.iter().map(|part| format!("({part})")).collect::<Vec<_>>().join(" or ")
    } else {
        condition.to_string()
    };
    Ok(format!(
        "restrict(({body}),({condition})){}",
        &source[trimmed_end.len()..]
    ))
}

fn top_level_commas(source: &str) -> Vec<&str> {
    let (mut parts, mut start, mut depth) = (Vec::new(), 0usize, 0i32);
    for (i, byte) in source.bytes().enumerate() {
        match byte {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            b',' if depth == 0 => {
                parts.push(source[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(source[start..].trim());
    parts
}

pub(super) fn normalize_prime_notation(source: &str) -> Result<String, String> {
    let mut output = String::with_capacity(source.len());
    let mut i = 0;
    while i < source.len() {
        let ch = source[i..].chars().next().unwrap();
        if ch.is_ascii_alphabetic() || ch == '_' {
            let start = i;
            i += ch.len_utf8();
            while i < source.len() {
                let next = source[i..].chars().next().unwrap();
                if next.is_ascii_alphanumeric() || next == '_' {
                    i += next.len_utf8();
                } else {
                    break;
                }
            }
            let name = &source[start..i];
            let mut primes = 0;
            while source.as_bytes().get(i) == Some(&b'\'') {
                primes += 1;
                i += 1;
            }
            if primes == 0 {
                output.push_str(name);
                continue;
            }
            if source.as_bytes().get(i) != Some(&b'(') {
                return Err("prime notation must be applied to a function call".into());
            }
            let open = i;
            let mut depth = 0usize;
            let mut close = None;
            for (offset, byte) in source.as_bytes()[open..].iter().enumerate() {
                match byte {
                    b'(' => depth += 1,
                    b')' => {
                        depth -= 1;
                        if depth == 0 {
                            close = Some(open + offset);
                            break;
                        }
                    }
                    _ => {}
                }
            }
            let close = close.ok_or_else(|| "unclosed primed function call".to_string())?;
            let arg = &source[open + 1..close];
            let mut pieces = Vec::new();
            let mut nested = 0isize;
            let mut start = 0;
            for (offset, byte) in arg.bytes().enumerate() {
                match byte {
                    b'(' | b'[' | b'{' => nested += 1,
                    b')' | b']' | b'}' => nested -= 1,
                    b',' if nested == 0 => {
                        pieces.push(arg[start..offset].trim());
                        start = offset + 1;
                    }
                    _ => {}
                }
            }
            pieces.push(arg[start..].trim());
            if pieces.iter().any(|piece| piece.is_empty()) {
                return Err("primed function call has an empty argument".into());
            }
            output.push_str(&format!(
                "derivative_at({name},{} ,{primes})",
                pieces.join(",")
            ));
            i = close + 1;
        } else {
            output.push(ch);
            i += ch.len_utf8();
        }
    }
    Ok(output)
}

pub(super) fn normalize_leibniz_notation(source: &str) -> Result<String, String> {
    let bytes = source.as_bytes();
    let mut result = String::with_capacity(source.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes.get(i..i + 3) != Some(b"d/d") {
            let ch = source[i..].chars().next().ok_or("invalid UTF-8 boundary")?;
            result.push(ch);
            i += ch.len_utf8();
            continue;
        }
        let start = i;
        i += 3;
        let variable_start = i;
        while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
            i += 1;
        }
        if variable_start == i {
            result.push_str("d/d");
            continue;
        }
        let variable = &source[variable_start..i];
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if bytes.get(i) != Some(&b'(') {
            result.push_str(&source[start..i]);
            continue;
        }
        let open = i;
        let mut depth = 0usize;
        let mut close = None;
        for (offset, byte) in bytes[open..].iter().enumerate() {
            match byte {
                b'(' => depth += 1,
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        close = Some(open + offset);
                        break;
                    }
                }
                _ => {}
            }
        }
        let close = close.ok_or_else(|| "unclosed Leibniz derivative expression".to_string())?;
        let body = normalize_leibniz_notation(&source[open + 1..close])?;
        result.push_str(&format!("derivative(({body}),{variable})"));
        i = close + 1;
    }
    Ok(result)
}

pub(super) fn normalize_absolute_bars(source: &str) -> Result<String, String> {
    let mut output = String::with_capacity(source.len());
    let mut open = false;
    let mut chars = source.char_indices().peekable();
    while let Some((_, ch)) = chars.next() {
        if ch == '|' {
            if chars.peek().is_some_and(|(_, next)| *next == '|') {
                chars.next();
                output.push_str("||");
            } else if !open {
                open = true;
                output.push_str("abs(");
            } else {
                open = false;
                output.push(')');
            }
            continue;
        }
        output.push(ch);
    }
    if open {
        return Err("absolute-value bars must be paired".into());
    }
    Ok(output)
}

pub(super) fn normalize_function_prefixes(source: &str) -> String {
    const PREFIX_FUNCTIONS: &[&str] = &[
        "sin", "cos", "tan", "asin", "acos", "atan", "sinh", "cosh", "tanh", "asinh", "acosh",
        "atanh", "sqrt", "cbrt", "ln", "log", "log2", "log10", "exp", "abs",
    ];
    let bytes = source.as_bytes();
    let mut output = String::with_capacity(source.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_alphabetic() || bytes[i] == b'_' {
            let start = i;
            i += 1;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let name = &source[start..i];
            let whitespace_start = i;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if PREFIX_FUNCTIONS.contains(&name)
                && i > whitespace_start
                && let Some(arg_end) = prefix_atom_end(source, i)
            {
                output.push_str(name);
                output.push('(');
                output.push_str(&source[i..arg_end]);
                output.push(')');
                i = arg_end;
            } else {
                output.push_str(name);
                output.push_str(&source[whitespace_start..i]);
            }
            continue;
        }
        let ch = source[i..].chars().next().expect("valid source boundary");
        output.push(ch);
        i += ch.len_utf8();
    }
    output
}

fn prefix_atom_end(source: &str, start: usize) -> Option<usize> {
    let bytes = source.as_bytes();
    let first = bytes.get(start)?;
    if first.is_ascii_alphabetic() || *first == b'_' {
        let mut i = start + 1;
        while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
            i += 1;
        }
        return Some(i);
    }
    if first.is_ascii_digit()
        || (*first == b'.' && bytes.get(start + 1).is_some_and(u8::is_ascii_digit))
    {
        let mut i = start;
        let mut saw_dot = false;
        if bytes[i] == b'.' {
            saw_dot = true;
            i += 1;
        }
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if !saw_dot && i < bytes.len() && bytes[i] == b'.' && bytes.get(i..i + 3) != Some(b"...") {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
        }
        if i < bytes.len() && matches!(bytes[i], b'e' | b'E') {
            let exp = i;
            i += 1;
            if i < bytes.len() && matches!(bytes[i], b'+' | b'-') {
                i += 1;
            }
            let digits = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            if digits == i {
                i = exp;
            }
        }
        return Some(i);
    }
    None
}
