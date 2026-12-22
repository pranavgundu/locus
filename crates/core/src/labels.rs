use crate::{
    expression::{Context, Value, evaluate},
    geometry::Vec2,
};
use serde::{Deserialize, Serialize};

const MAX_LABEL_BYTES: usize = 65_536;
const MAX_LABEL_BATCH_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LabelPosition {
    #[default]
    Above,
    Below,
    Left,
    Right,
    Center,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LabelSpec {
    pub anchor: Vec2,
    pub text: String,
    #[serde(default = "default_true")]
    pub visible: bool,
    #[serde(default)]
    pub show_point: bool,
    #[serde(default = "default_font_size")]
    pub font_size: f64,
    #[serde(default)]
    pub angle: f64,
    #[serde(default = "default_opacity")]
    pub opacity: f64,
    #[serde(default)]
    pub position: LabelPosition,
}
fn default_true() -> bool {
    true
}
fn default_font_size() -> f64 {
    16.0
}
fn default_opacity() -> f64 {
    1.0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResolvedLabel {
    pub anchor: Vec2,
    /// Height of the anchor when the label belongs to a point in space.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub z: Option<f64>,
    pub text: String,
    pub is_math: bool,
    pub visible: bool,
    pub show_point: bool,
    pub font_size: f64,
    pub angle: f64,
    pub opacity: f64,
    pub position: LabelPosition,
}

pub fn resolve_label(spec: &LabelSpec, context: &Context) -> Result<ResolvedLabel, String> {
    resolve_label_at(spec, Anchor { x: spec.anchor.x, y: spec.anchor.y, z: None }, &spec.text, context)
}

/// Where a label belongs: a point of the plane, or of space when `z` is set.
#[derive(Clone, Copy)]
struct Anchor {
    x: f64,
    y: f64,
    z: Option<f64>,
}

impl Anchor {
    fn of(value: &Value) -> Option<Self> {
        match value {
            Value::Point(x, y) => Some(Anchor { x: *x, y: *y, z: None }),
            Value::Point3(x, y, z) => Some(Anchor { x: *x, y: *y, z: Some(*z) }),
            _ => None,
        }
    }
    fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.z.is_none_or(f64::is_finite)
    }
}

pub fn resolve_labels_for_value(
    spec: &LabelSpec,
    value: &Value,
    context: &Context,
) -> Result<Vec<ResolvedLabel>, String> {
    let points = match value {
        Value::Point(..) | Value::Point3(..) => vec![Anchor::of(value)],
        Value::List(values) => values
            .iter()
            .map(|value| match value {
                Value::Point(..) | Value::Point3(..) => Ok(Anchor::of(value)),
                Value::Undefined => Ok(None),
                _ => Err("point label lists must contain only points or undefined values".into()),
            })
            .collect::<Result<Vec<_>, String>>()?,
        Value::Undefined => return Ok(Vec::new()),
        _ => return Err("point labels can only be attached to a point or point list".into()),
    };
    if points.len() > 10_000
        || points.len().saturating_mul(spec.text.matches("${").count()) > 10_000
    {
        return Err("point labels exceed the count or interpolation budget".into());
    }
    // Normalize the shared template and copy globals once per batch, rather
    // than once per point (globals may contain large lists and matrices).
    let template = {
        // Coordinate templates also work through the backend API.
        let mut text = spec.text.clone();
        for name in ["x", "y", "z", "n"] {
            text = text.replace(&format!("{{{name}}}"), &format!("${{{name}}}"));
            for precision in 0..=12 {
                for style in ["f", "e"] {
                    let token = format!("{{{name}:.{precision}{style}}}");
                    text = text.replace(&token, &format!("${token}"));
                }
            }
        }
        text.replace("$${", "${")
    };
    let mut local = context.clone();
    local
        .variables
        .entry("x".into()).or_insert(Value::Number(0.0));
    local
        .variables
        .entry("y".into()).or_insert(Value::Number(0.0));
    local
        .variables
        .entry("n".into()).or_insert(Value::Number(0.0));
    let mut labels = Vec::with_capacity(points.len());
    let mut bytes = 0usize;
    for (index, anchor) in points.into_iter().enumerate() {
        let Some(anchor) = anchor else {
            continue;
        };
        if !anchor.is_finite() {
            return Err("label point coordinates must be finite".into());
        }
        *local.variables.get_mut("x").unwrap() = Value::Number(anchor.x);
        *local.variables.get_mut("y").unwrap() = Value::Number(anchor.y);
        if let Some(z) = anchor.z {
            local.variables.insert("z".into(), Value::Number(z));
        }
        *local.variables.get_mut("n").unwrap() = Value::Number((index + 1) as f64);
        let default_text;
        let text = if spec.text.is_empty() {
            default_text = format_value(&match anchor.z {
                Some(z) => Value::Point3(anchor.x, anchor.y, z),
                None => Value::Point(anchor.x, anchor.y),
            });
            default_text.as_str()
        } else {
            template.as_str()
        };
        let label = resolve_label_at(spec, anchor, text, &local)?;
        bytes = bytes.saturating_add(label.text.len());
        if bytes > MAX_LABEL_BATCH_BYTES {
            return Err("point label text exceeds the 4 MiB batch limit".into());
        }
        labels.push(label);
    }
    Ok(labels)
}

fn resolve_label_at(
    spec: &LabelSpec,
    anchor: Anchor,
    source: &str,
    context: &Context,
) -> Result<ResolvedLabel, String> {
    if !spec.anchor.is_finite()
        || !anchor.is_finite()
        || !spec.font_size.is_finite()
        || spec.font_size <= 0.0
        || !spec.angle.is_finite()
        || !spec.opacity.is_finite()
        || !(0.0..=1.0).contains(&spec.opacity)
    {
        return Err("label geometry and opacity must be finite; font size positive and opacity between zero and one".into());
    }
    let is_math = source.len() >= 2 && source.starts_with('`') && source.ends_with('`');
    let content = if is_math {
        &source[1..source.len() - 1]
    } else {
        source
    };
    let text = interpolate(content, context)?;
    Ok(ResolvedLabel {
        anchor: Vec2 { x: anchor.x, y: anchor.y },
        z: anchor.z,
        text,
        is_math,
        visible: spec.visible,
        show_point: spec.show_point,
        font_size: spec.font_size,
        angle: spec.angle,
        opacity: spec.opacity,
        position: spec.position,
    })
}

pub fn interpolate(source: &str, context: &Context) -> Result<String, String> {
    let mut out = String::new();
    for segment in parse_template(source)? {
        match segment {
            Segment::Text(text) => out.push_str(text),
            Segment::Expr { body, format } => {
                out.push_str(&format_segment(&evaluate(body, context)?, format)?)
            }
        }
        if out.len() > MAX_LABEL_BYTES {
            return Err("resolved label exceeds 64 KiB".into());
        }
    }
    Ok(out)
}

enum Segment<'a> {
    Text(&'a str),
    /// `${body}` or `${body:.2f}`.
    Expr {
        body: &'a str,
        format: Option<&'a str>,
    },
}

fn parse_template(source: &str) -> Result<Vec<Segment<'_>>, String> {
    if source.len() > MAX_LABEL_BYTES || source.matches("${").count() > 256 {
        return Err("label source exceeds its size or interpolation limit".into());
    }
    let mut segments = Vec::new();
    let mut cursor = 0;
    while let Some(relative) = source[cursor..].find("${") {
        let start = cursor + relative;
        if start > cursor {
            segments.push(Segment::Text(&source[cursor..start]));
        }
        let expr_start = start + 2;
        let mut depth = 0i32;
        let mut end = None;
        for (offset, ch) in source[expr_start..].char_indices() {
            match ch {
                '{' => depth += 1,
                '}' if depth == 0 => {
                    end = Some(expr_start + offset);
                    break;
                }
                '}' => depth -= 1,
                _ => {}
            }
        }
        let Some(end) = end else {
            return Err("unterminated `${...}` label expression".into());
        };
        let expression = &source[expr_start..end];
        let (body, format) = expression
            .rsplit_once(':')
            .filter(|(_, spec)| spec.trim().starts_with('.'))
            .map_or((expression, None), |(body, spec)| (body, Some(spec.trim())));
        segments.push(Segment::Expr { body, format });
        cursor = end + 1;
    }
    if cursor < source.len() {
        segments.push(Segment::Text(&source[cursor..]));
    }
    Ok(segments)
}

fn format_segment(value: &Value, format: Option<&str>) -> Result<String, String> {
    let Some(spec) = format else {
        return Ok(format_value(value));
    };
    let precision = spec
        .get(1..spec.len().saturating_sub(1))
        .and_then(|digits| digits.parse::<usize>().ok())
        .filter(|&precision| precision <= 12)
        .ok_or("label precision must be between 0 and 12, for example .2f or .3e")?;
    let number = value
        .as_number()
        .map_err(|_| "label numeric formatting requires a number")?;
    match spec.chars().last() {
        Some('f') => Ok(format!("{number:.precision$}")),
        Some('e') => Ok(format!("{number:.precision$e}")),
        _ => Err("label numeric format must end in f or e".into()),
    }
}

/// Label text for one drawn point.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PointText {
    pub x: f64,
    pub y: f64,
    /// Set for a point in space.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub z: Option<f64>,
    pub text: String,
}

/// Resolve a Desmos-style dynamic label (`${expr}`) for every point of a row.
pub fn point_texts(
    template: &str,
    value: &Value,
    context: &Context,
    translate: impl Fn(&str) -> String,
) -> Result<Vec<PointText>, String> {
    let (points, listed) = match value {
        Value::Point(..) | Value::Point3(..) => (vec![Anchor::of(value)], false),
        Value::List(values) => (values.iter().map(Anchor::of).collect(), true),
        _ => return Ok(Vec::new()),
    };
    let segments = parse_template(template)?;
    if points.len().saturating_mul(segments.len()) > 100_000 {
        return Err("point labels exceed the count or interpolation budget".into());
    }
    enum Part {
        Text(String),
        Once(Result<Value, String>, Option<String>),
        PerPoint(crate::expression::CompiledExpression, Option<String>),
    }
    let parts = segments
        .into_iter()
        .map(|segment| match segment {
            Segment::Text(text) => Part::Text(text.to_string()),
            Segment::Expr { body, format } => {
                let format = format.map(str::to_string);
                match crate::expression::compile(&translate(body)) {
                    Ok(compiled)
                        if compiled.dependencies().iter().any(|name| {
                            matches!(name.as_str(), "x" | "y" | "z" | "n")
                                && !context.variables.contains_key(name)
                        }) =>
                    {
                        Part::PerPoint(compiled, format)
                    }
                    Ok(compiled) => Part::Once(compiled.evaluate(context), format),
                    Err(error) => Part::Once(Err(error), format),
                }
            }
        })
        .collect::<Vec<_>>();
    let needs_point = parts.iter().any(|part| matches!(part, Part::PerPoint(..)));
    let mut local = needs_point.then(|| context.clone());
    let mut out = Vec::with_capacity(points.len());
    let mut bytes = 0usize;
    for (index, point) in points.into_iter().enumerate() {
        let Some(point) = point.filter(|p| p.is_finite()) else {
            continue;
        };
        if let Some(local) = local.as_mut() {
            local.variables.insert("x".into(), Value::Number(point.x));
            local.variables.insert("y".into(), Value::Number(point.y));
            if let Some(z) = point.z {
                local.variables.insert("z".into(), Value::Number(z));
            }
            local
                .variables
                .insert("n".into(), Value::Number((index + 1) as f64));
        }
        let mut text = String::new();
        for part in &parts {
            let (value, format) = match part {
                Part::Text(s) => {
                    text.push_str(s);
                    continue;
                }
                Part::Once(value, format) => (value.clone(), format),
                Part::PerPoint(compiled, format) => {
                    (compiled.evaluate(local.as_ref().unwrap()), format)
                }
            };
            let value = match value {
                Ok(Value::List(items)) if listed => {
                    items.get(index).cloned().unwrap_or(Value::Undefined)
                }
                Ok(value) => value,
                Err(_) => Value::Undefined,
            };
            text.push_str(
                &format_segment(&value, format.as_deref()).unwrap_or_else(|_| "undefined".into()),
            );
        }
        bytes = bytes.saturating_add(text.len());
        if text.len() > MAX_LABEL_BYTES || bytes > MAX_LABEL_BATCH_BYTES {
            return Err("point label text exceeds its size limit".into());
        }
        out.push(PointText {
            x: point.x,
            y: point.y,
            z: point.z,
            text,
        });
    }
    Ok(out)
}

pub fn format_number(value: f64) -> String {
    if !value.is_finite() {
        return "undefined".into();
    }
    if value == 0.0 {
        return "0".into();
    }
    let abs = value.abs();
    let mut result = if abs >= 1e7 || abs < 1e-5 {
        format!("{value:.5e}")
    } else {
        format!("{value:.6}")
    };
    if let Some(e) = result.find('e') {
        let (mantissa, exponent) = result.split_at(e);
        let mut m = mantissa
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string();
        if m.is_empty() || m == "-" {
            m.push('0')
        }
        result = format!("{m}{exponent}");
    } else {
        result = result
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string();
    }
    result
}
fn format_value(value: &Value) -> String {
    match value {
        Value::Number(n) => format_number(*n),
        Value::Bool(b) => b.to_string(),
        Value::Undefined => "undefined".into(),
        Value::Point(x, y) => format!("({}, {})", format_number(*x), format_number(*y)),
        Value::Point3(x, y, z) => {
            format!("({}, {}, {})", format_number(*x), format_number(*y), format_number(*z))
        }
        Value::List(xs) => format!(
            "[{}]",
            xs.iter().map(format_value).collect::<Vec<_>>().join(", ")
        ),
        _ => "undefined".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interpolation_cannot_expand_large_values_into_unbounded_labels() {
        let mut context = Context::default();
        context.variables.insert(
            "values".into(),
            Value::List(vec![Value::Number(123456789.); 10_000]),
        );
        assert!(interpolate("${values}", &context).is_err());
    }
    #[test]
    fn dynamic_labels_interpolate_values_and_math() {
        let mut c = Context::default();
        c.variables.insert("m".into(), Value::Number(2.5));
        let s = LabelSpec {
            anchor: Vec2 { x: 1., y: 2. },
            text: "`y=${m}x`".into(),
            visible: true,
            show_point: false,
            font_size: 16.,
            angle: 0.,
            opacity: 1.,
            position: LabelPosition::Above,
        };
        let l = resolve_label(&s, &c).unwrap();
        assert!(l.is_math);
        assert_eq!(l.text, "y=2.5x");
    }
    #[test]
    fn formats_nonfinite_without_json_nan() {
        assert_eq!(format_number(f64::NAN), "undefined");
        assert_eq!(format_number(12.0), "12");
    }

    #[test]
    fn point_labels_default_to_coordinates_and_expand_lists() {
        let context = Context::default();
        let spec = LabelSpec {
            anchor: Vec2 { x: 0.0, y: 0.0 },
            text: String::new(),
            visible: true,
            show_point: false,
            font_size: 16.0,
            angle: 0.0,
            opacity: 1.0,
            position: LabelPosition::Above,
        };
        let labels = resolve_labels_for_value(
            &spec,
            &Value::List(vec![
                Value::Point(1.5, 2.0),
                Value::Undefined,
                Value::Point(-3.0, 4.25),
            ]),
            &context,
        )
        .unwrap();
        assert_eq!(labels.len(), 2);
        assert_eq!(labels[0].text, "(1.5, 2)");
        assert_eq!(labels[1].anchor, Vec2 { x: -3.0, y: 4.25 });
        assert_eq!(labels[1].text, "(-3, 4.25)");
    }

    #[test]
    fn point_label_interpolation_uses_local_coordinates() {
        let spec = LabelSpec {
            anchor: Vec2 { x: 0.0, y: 0.0 },
            text: "`${x}+${y}`".into(),
            visible: true,
            show_point: false,
            font_size: 16.0,
            angle: 0.0,
            opacity: 1.0,
            position: LabelPosition::Above,
        };
        let labels =
            resolve_labels_for_value(&spec, &Value::Point(2.0, 3.0), &Context::default()).unwrap();
        assert_eq!(labels[0].text, "2+3");
        assert!(labels[0].is_math);
    }
}

#[cfg(test)]
mod formatting_contract {
    use super::*;
    #[test]
    fn batch_label_context_does_not_leak_between_points_or_into_globals() {
        let mut context = Context::default();
        context.variables.insert("x".into(), Value::Number(99.0));
        let spec = LabelSpec {
            anchor: Vec2 { x: 0.0, y: 0.0 },
            text: "{n}: {x:.1f}, ${x+y:.1f}".into(),
            visible: true,
            show_point: false,
            font_size: 16.0,
            angle: 0.0,
            opacity: 1.0,
            position: LabelPosition::Above,
        };
        let value = Value::List(vec![
            Value::Point(1.0, 2.0),
            Value::Undefined,
            Value::Point(4.0, 5.0),
        ]);
        let labels = resolve_labels_for_value(&spec, &value, &context).unwrap();
        assert_eq!(
            labels
                .iter()
                .map(|label| label.text.as_str())
                .collect::<Vec<_>>(),
            vec!["1: 1.0, 3.0", "3: 4.0, 9.0"]
        );
        assert_eq!(context.variables["x"], Value::Number(99.0));
        assert!(!context.variables.contains_key("n"));
    }

    #[test]
    fn expression_and_coordinate_templates_share_number_formatting() {
        let context = Context {
            variables: crate::expression::Variables::from([("a".into(), Value::Number(1.0 / 3.0))]),
            ..Context::default()
        };
        assert_eq!(
            interpolate("value=${a:.2f}; ${a*300:.1e}", &context).unwrap(),
            "value=0.33; 1.0e2"
        );
        assert!(
            interpolate("${a:.99f}", &context)
                .unwrap_err()
                .contains("precision")
        );
        assert!(
            interpolate("${a:.2q}", &context)
                .unwrap_err()
                .contains("format")
        );
        let spec = LabelSpec {
            anchor: Vec2 { x: 0., y: 0. },
            text: "P{n}: ({x:.2f}, {y:.1f}) / ${x+y:.3f}".into(),
            visible: true,
            show_point: true,
            font_size: 16.,
            angle: 0.,
            opacity: 1.,
            position: LabelPosition::Above,
        };
        let labels = resolve_labels_for_value(
            &spec,
            &Value::List(vec![Value::Undefined, Value::Point(1.0 / 3.0, 2.0)]),
            &context,
        )
        .unwrap();
        assert_eq!(labels[0].text, "P2: (0.33, 2.0) / 2.333");
    }

    #[test]
    fn labels_on_points_in_space_know_their_height() {
        let context = Context::default();
        let points = Value::List(vec![Value::Point3(1.0, 2.0, 3.0), Value::Undefined, Value::Point3(4.0, 5.0, 6.5)]);
        let same = |s: &str| s.to_string();
        let texts = point_texts("p${n}: ${x+z} ${z:.1f}", &points, &context, same).unwrap();
        let found: Vec<_> = texts.iter().map(|t| (t.x, t.y, t.z, t.text.as_str())).collect();
        assert_eq!(found, [(1.0, 2.0, Some(3.0), "p1: 4 3.0"), (4.0, 5.0, Some(6.5), "p3: 10.5 6.5")]);
        let one = point_texts("${z}", &Value::Point3(0.0, 0.0, -2.0), &context, same).unwrap();
        assert_eq!(one[0].text, "-2");

        let spec: LabelSpec =
            serde_json::from_value(serde_json::json!({"anchor": {"x": 0, "y": 0}, "text": "h=${z} {z}"})).unwrap();
        let labels = resolve_labels_for_value(&spec, &points, &context).unwrap();
        assert_eq!(labels.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), ["h=3 3", "h=6.5 6.5"]);
        let spec = LabelSpec { text: String::new(), ..spec };
        assert_eq!(resolve_labels_for_value(&spec, &points, &context).unwrap()[0].text, "(1, 2, 3)");
    }
}
