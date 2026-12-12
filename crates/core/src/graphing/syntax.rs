use super::{BoundaryStyle, compile_restricted, eval_restricted, polar_point, split_restrictions};
use crate::expression::Context;

pub(super) fn wrapped_call<'a>(source: &'a str, name: &str) -> Option<&'a str> {
    let rest = source.strip_prefix(name)?.trim_start();
    rest.strip_prefix('(')?.strip_suffix(')')
}

pub(super) fn split_call_arguments(source: &str) -> Vec<&str> {
    let mut depth = 0i32;
    let mut start = 0;
    let mut arguments = Vec::new();
    for (index, ch) in source.char_indices() {
        match ch {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => {
                arguments.push(source[start..index].trim());
                start = index + 1;
            }
            _ => {}
        }
    }
    arguments.push(source[start..].trim());
    arguments
}

pub(crate) fn replace_identifier(source: &str, identifier: &str, replacement: &str) -> String {
    let mut result = String::with_capacity(source.len());
    let chars: Vec<char> = source.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii_alphabetic() || chars[i] == '_' {
            let start = i;
            i += 1;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            result.push_str(if word == identifier {
                replacement
            } else {
                &word
            });
        } else {
            result.push(chars[i]);
            i += 1;
        }
    }
    result
}

pub(super) fn reduce_polar_period(
    source: &str,
    parameter: &str,
    full_domain: f64,
    context: &Context,
) -> f64 {
    let Ok(expression) = compile_restricted(source) else {
        return full_domain;
    };
    let mut graph_context = context.clone();
    let mut base_values = Vec::new();
    for i in 0..24 {
        let t = full_domain * i as f64 / 23.0;
        if let Ok(value) =
            eval_restricted(&expression, &[(parameter, t)], &mut graph_context, false)
        {
            base_values.push((t, value));
        }
    }
    if base_values.len() < 12 {
        return full_domain;
    }
    let min = base_values
        .iter()
        .map(|(_, value)| *value)
        .fold(f64::INFINITY, f64::min);
    let max = base_values
        .iter()
        .map(|(_, value)| *value)
        .fold(f64::NEG_INFINITY, f64::max);
    if max - min <= 1e-9 * (1.0 + min.abs().max(max.abs())) {
        return full_domain;
    }
    for divisor in (2..=48).rev() {
        let period = full_domain / divisor as f64;
        let mut matches = 0usize;
        let mut valid = true;
        for (t, radius) in &base_values {
            if *t + period >= full_domain {
                continue;
            }
            let point0 = polar_point(*radius, *t, context);
            match eval_restricted(
                &expression,
                &[(parameter, *t + period)],
                &mut graph_context,
                false,
            ) {
                Ok(actual) => {
                    let point1 = polar_point(actual, *t + period, context);
                    let error = (point0.x - point1.x).hypot(point0.y - point1.y);
                    let scale = 1.0
                        + point0
                            .x
                            .abs()
                            .max(point0.y.abs())
                            .max(point1.x.abs())
                            .max(point1.y.abs());
                    if error <= 1e-8 * scale {
                        matches += 1;
                    } else {
                        valid = false;
                        break;
                    }
                }
                _ => {
                    valid = false;
                    break;
                }
            }
        }
        if valid && matches >= 8 {
            return period;
        }
    }
    full_domain
}

/// `for` and `with` start bindings (`a+b for a=[1,2]`, `m/n with m=10`), so a
/// comparison after either keyword at top level is not a relation of the graph.
fn starts_bindings(bytes: &[u8], i: usize) -> bool {
    [b"for".as_slice(), b"with".as_slice()].iter().any(|word| {
        bytes[i..].starts_with(word)
            && (i == 0 || !is_word_byte(bytes[i - 1]))
            && bytes.get(i + word.len()).is_none_or(|&b| !is_word_byte(b))
    })
}

/// The part of `source` before a top-level `for` or `with`: the expression itself,
/// without its bindings.
pub(crate) fn before_bindings(source: &str) -> &str {
    let bytes = source.as_bytes();
    let mut depth = 0i32;
    for i in 0..bytes.len() {
        match bytes[i] {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            b'f' | b'w' if depth == 0 && starts_bindings(bytes, i) => return &source[..i],
            _ => {}
        }
    }
    source
}

fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

pub(super) fn find_comparison(source: &str) -> Option<(char, usize, usize)> {
    let (mut paren, mut bracket, mut brace) = (0i32, 0i32, 0i32);
    let bytes = source.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'(' => paren += 1,
            b')' => paren -= 1,
            b'[' => bracket += 1,
            b']' => bracket -= 1,
            b'{' => brace += 1,
            b'}' => brace -= 1,
            b'f' | b'w'
                if paren == 0 && bracket == 0 && brace == 0 && starts_bindings(bytes, i) =>
            {
                return None;
            }
            b'<' | b'>' | b'=' if paren == 0 && bracket == 0 && brace == 0 => {
                let op = bytes[i] as char;
                if op == '='
                    && (bytes.get(i.wrapping_sub(1)) == Some(&b'<')
                        || bytes.get(i.wrapping_sub(1)) == Some(&b'>')
                        || bytes.get(i.wrapping_add(1)) == Some(&b'='))
                {
                    i += 1;
                    continue;
                }
                if op == '='
                    && (bytes.get(i.wrapping_sub(1)) == Some(&b'=')
                        || bytes.get(i.wrapping_add(1)) == Some(&b'='))
                {
                    i += 1;
                    continue;
                }
                let width = if bytes.get(i + 1) == Some(&b'=') {
                    2
                } else {
                    1
                };
                return Some((op, i, width));
            }
            _ => {}
        }
        i += 1
    }
    None
}

pub(super) fn top_level_comparisons(source: &str) -> Vec<(char, usize)> {
    let bytes = source.as_bytes();
    let (mut p, mut b, mut c) = (0i32, 0i32, 0i32);
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'(' => p += 1,
            b')' => p -= 1,
            b'[' => b += 1,
            b']' => b -= 1,
            b'{' => c += 1,
            b'}' => c -= 1,
            b'f' | b'w' if p == 0 && b == 0 && c == 0 && starts_bindings(bytes, i) => break,
            b'<' | b'>' if p == 0 && b == 0 && c == 0 => {
                let width = if bytes.get(i + 1) == Some(&b'=') {
                    2
                } else {
                    1
                };
                out.push((bytes[i] as char, width));
                i += width - 1
            }
            b'=' if p == 0 && b == 0 && c == 0 => {
                let prior = i > 0 && matches!(bytes[i - 1], b'<' | b'>' | b'=');
                let next = bytes.get(i + 1) == Some(&b'=');
                if !prior && !next {
                    out.push(('=', 1))
                }
            }
            _ => {}
        }
        i += 1
    }
    out
}
/// Whether `source` is a relation (an equation, inequality, regression or logical
/// combination) rather than a value. Comparisons in brackets, restrictions and
/// bindings do not count.
pub(crate) fn is_relation(source: &str) -> bool {
    !top_level_comparisons(source).is_empty()
        || has_top_level_logic(source)
        || before_bindings(source).contains('~')
}
pub(super) fn has_top_level_logic(source: &str) -> bool {
    let bytes = source.as_bytes();
    let (mut p, mut b, mut c) = (0i32, 0i32, 0i32);
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'(' => p += 1,
            b')' => p -= 1,
            b'[' => b += 1,
            b']' => b -= 1,
            b'{' => c += 1,
            b'}' => c -= 1,
            _ => {}
        }
        if p == 0 && b == 0 && c == 0 {
            for word in ["and", "or"] {
                let word = word.as_bytes();
                if bytes.get(i..i + word.len()) == Some(word) {
                    let before =
                        i == 0 || !bytes[i - 1].is_ascii_alphanumeric() && bytes[i - 1] != b'_';
                    let end = i + word.len();
                    let after = end == bytes.len()
                        || !bytes[end].is_ascii_alphanumeric() && bytes[end] != b'_';
                    if before && after {
                        return true;
                    }
                }
            }
        }
        i += 1
    }
    false
}

fn split_top_level_logic_terms(source: &str) -> Vec<&str> {
    let bytes = source.as_bytes();
    let (mut p, mut b, mut c) = (0i32, 0i32, 0i32);
    let mut start = 0;
    let mut terms = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'(' => p += 1,
            b')' => p -= 1,
            b'[' => b += 1,
            b']' => b -= 1,
            b'{' => c += 1,
            b'}' => c -= 1,
            _ => {}
        }
        if p == 0 && b == 0 && c == 0 {
            let word = ["and", "or"].into_iter().find(|word| {
                bytes.get(i..i + word.len()) == Some(word.as_bytes())
                    && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric() && bytes[i - 1] != b'_')
                    && (i + word.len() == bytes.len()
                        || !bytes[i + word.len()].is_ascii_alphanumeric()
                            && bytes[i + word.len()] != b'_')
            });
            if let Some(word) = word {
                terms.push(source[start..i].trim());
                i += word.len();
                start = i;
                continue;
            }
        }
        i += 1;
    }
    terms.push(source[start..].trim());
    terms.into_iter().filter(|term| !term.is_empty()).collect()
}

pub(super) fn region_boundary_constraints(source: &str) -> Vec<(String, BoundaryStyle)> {
    let source = split_restrictions(source)
        .map(|(base, _)| base)
        .unwrap_or(source);
    let terms = if has_top_level_logic(source) {
        split_top_level_logic_terms(source)
    } else {
        vec![source]
    };
    let mut constraints = Vec::new();
    for term in terms {
        let spans = comparison_spans(term);
        if spans.is_empty() {
            continue;
        }
        let mut operands = Vec::with_capacity(spans.len() + 1);
        let mut begin = 0;
        for (_, index, width) in &spans {
            operands.push(term[begin..*index].trim());
            begin = index + width;
        }
        operands.push(term[begin..].trim());
        for (i, (op, _, width)) in spans.iter().enumerate() {
            let (Some(lhs), Some(rhs)) = (operands.get(i), operands.get(i + 1)) else {
                continue;
            };
            if lhs.is_empty() || rhs.is_empty() {
                continue;
            }
            let style = match (*op, *width) {
                ('<', 1) | ('>', 1) => BoundaryStyle::Dashed,
                _ => BoundaryStyle::Solid,
            };
            constraints.push((format!("({lhs})-({rhs})"), style));
        }
    }
    constraints
}

fn comparison_spans(source: &str) -> Vec<(char, usize, usize)> {
    let bytes = source.as_bytes();
    let (mut p, mut b, mut c) = (0i32, 0i32, 0i32);
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'(' => p += 1,
            b')' => p -= 1,
            b'[' => b += 1,
            b']' => b -= 1,
            b'{' => c += 1,
            b'}' => c -= 1,
            b'f' | b'w' if p == 0 && b == 0 && c == 0 && starts_bindings(bytes, i) => break,
            b'<' | b'>' | b'=' if p == 0 && b == 0 && c == 0 => {
                let op = bytes[i] as char;
                if op == '='
                    && (bytes.get(i.wrapping_sub(1)) == Some(&b'<')
                        || bytes.get(i.wrapping_sub(1)) == Some(&b'>')
                        || bytes.get(i.wrapping_sub(1)) == Some(&b'='))
                {
                    i += 1;
                    continue;
                }
                if op == '=' && bytes.get(i + 1) == Some(&b'=') {
                    i += 1;
                    continue;
                }
                let width = usize::from(bytes.get(i + 1) == Some(&b'=')) + 1;
                out.push((op, i, width));
                i += width - 1;
            }
            _ => {}
        }
        i += 1;
    }
    out
}
/// The items of a literal list `[a, b, c]`, or None for anything else, including
/// ranges and comprehensions. Each item can then be evaluated on its own instead
/// of evaluating the whole list to take one item from it.
pub(crate) fn literal_list_items(source: &str) -> Option<Vec<&str>> {
    let inner = source.trim().strip_prefix('[')?.strip_suffix(']')?;
    let mut depth = 0i32;
    for ch in inner.chars() {
        match ch {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            _ => {}
        }
        // `[a][b]` or `[a] + [b]`: the brackets do not enclose one list.
        if depth < 0 {
            return None;
        }
    }
    let items = split_call_arguments(inner);
    let plain = |item: &&str| !item.is_empty() && before_bindings(item) == *item && !item.contains("...");
    items.iter().all(plain).then_some(items)
}

pub(super) fn split_point_pair(source: &str) -> Option<(&str, &str)> {
    let s = source.trim();
    if !s.starts_with('(') || !s.ends_with(')') {
        return None;
    }
    let inner = &s[1..s.len() - 1];
    let (mut p, mut b, mut c) = (0i32, 0i32, 0i32);
    for (i, ch) in inner.char_indices() {
        match ch {
            '(' => p += 1,
            ')' => p -= 1,
            '[' => b += 1,
            ']' => b -= 1,
            '{' => c += 1,
            '}' => c -= 1,
            ',' if p == 0 && b == 0 && c == 0 => {
                return Some((inner[..i].trim(), inner[i + 1..].trim()));
            }
            _ => {}
        }
    }
    None
}
/// `(a, b, c)` split at its two top-level commas.
pub(super) fn split_point_triple(source: &str) -> Option<[&str; 3]> {
    let s = source.trim();
    let inner = s.strip_prefix('(')?.strip_suffix(')')?;
    let mut parts = Vec::with_capacity(3);
    let (mut depth, mut start) = (0i32, 0usize);
    for (i, ch) in inner.char_indices() {
        match ch {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(inner[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
        if depth < 0 {
            return None;
        }
    }
    parts.push(inner[start..].trim());
    match parts[..] {
        [a, b, c] if !a.is_empty() && !b.is_empty() && !c.is_empty() => Some([a, b, c]),
        _ => None,
    }
}
pub(super) fn detect_parameter(x: &str, y: &str, context: &Context) -> String {
    for candidate in ["t", "u", "v", "c", "theta"] {
        if (source_has_identifier(x, candidate) || source_has_identifier(y, candidate))
            && !context.variables.contains_key(candidate)
        {
            return candidate.into();
        }
    }
    "t".into()
}
pub(crate) fn source_has_identifier(s: &str, name: &str) -> bool {
    s.match_indices(name).any(|(i, _)| {
        let b = s.as_bytes();
        // A coefficient is not part of the name: the `z` in `0z` or `2.5z` counts,
        // the one in `a2z` does not.
        let word = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
        let mut start = i;
        while start > 0 && (word(b[start - 1]) || b[start - 1] == b'.') {
            start -= 1;
        }
        let left = start == i || b[start].is_ascii_digit() || b[start] == b'.';
        let end = i + name.len();
        let right = end == b.len() || !b[end].is_ascii_alphanumeric() && b[end] != b'_';
        left && right
    })
}
