use crate::{
    action::Ticker,
    document::ExpressionRow,
    expression::{Context, Value, evaluate},
    table::Table,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Item {
    pub id: String,
    #[serde(default)]
    pub hidden: bool,
    #[serde(flatten)]
    pub kind: ItemKind,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ItemKind {
    Expression {
        source: String,
        #[serde(default)]
        disabled: bool,
    },
    Note {
        text: String,
    },
    Table {
        table: Table,
    },
    Folder {
        title: String,
        #[serde(default)]
        collapsed: bool,
        items: Vec<Item>,
    },
    Image {
        source: String,
        transform: ImageTransform,
        #[serde(default)]
        draggable: bool,
        #[serde(default)]
        clickable: bool,
        #[serde(default)]
        screen_reader_label: String,
        #[serde(default)]
        in_front: bool,
    },
    Ticker {
        ticker: Ticker,
    },
    Inference {
        request: serde_json::Value,
    },
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImageTransform {
    pub center: String,
    pub width: String,
    pub height: String,
    pub angle: String,
    pub opacity: String,
}
impl Default for ImageTransform {
    fn default() -> Self {
        Self {
            center: "(0,0)".into(),
            width: "10".into(),
            height: "10".into(),
            angle: "0".into(),
            opacity: "1".into(),
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvaluatedImageTransform {
    pub center: [f64; 2],
    pub width: f64,
    pub height: f64,
    pub angle: f64,
    pub opacity: f64,
}
impl ImageTransform {
    pub fn evaluate(&self, context: &Context) -> Result<EvaluatedImageTransform, String> {
        let center = match evaluate(&self.center, context)? {
            Value::Point(x, y) => [x, y],
            _ => return Err("Image center must be a 2D point".into()),
        };
        let width = evaluate(&self.width, context)?.as_number()?;
        let height = evaluate(&self.height, context)?.as_number()?;
        let angle = evaluate(&self.angle, context)?.as_number()?;
        let opacity = evaluate(&self.opacity, context)?.as_number()?;
        if center
            .iter()
            .chain([width, height, angle, opacity].iter())
            .any(|v| !v.is_finite())
            || width <= 0.
            || height <= 0.
            || !(0. ..=1.).contains(&opacity)
        {
            return Err("Invalid image transform dimensions or opacity".into());
        }
        Ok(EvaluatedImageTransform {
            center,
            width,
            height,
            angle,
            opacity,
        })
    }
}
pub fn validate(items: &[Item]) -> Result<(), String> {
    fn walk(
        items: &[Item],
        depth: usize,
        count: &mut usize,
        ids: &mut HashSet<String>,
    ) -> Result<(), String> {
        if depth > 32 {
            return Err("Folder nesting exceeds 32".into());
        }
        for item in items {
            *count += 1;
            if *count > 1000 {
                return Err("Graph list exceeds 1000 items".into());
            }
            if item.id.is_empty() || !ids.insert(item.id.clone()) {
                return Err("Graph item IDs must be nonempty and unique".into());
            }
            match &item.kind {
                ItemKind::Folder { items, .. } => walk(items, depth + 1, count, ids)?,
                ItemKind::Table { table } => table.validate()?,
                ItemKind::Image { source, .. } if source.len() > 4 * 1024 * 1024 => {
                    return Err("Image source reference exceeds limit".into());
                }
                ItemKind::Ticker { ticker }
                    if !ticker.interval_ms.is_finite()
                        || ticker.interval_ms < 0.
                        || !ticker.accumulated_ms.is_finite()
                        || ticker.accumulated_ms < 0. =>
                {
                    return Err("Invalid ticker interval or accumulated time".into());
                }
                _ => {}
            }
        }
        Ok(())
    }
    walk(items, 0, &mut 0, &mut HashSet::new())
}
pub fn expressions(items: &[Item]) -> Vec<ExpressionRow> {
    let mut rows = Vec::new();
    for item in items {
        match &item.kind {
            ItemKind::Expression { source, disabled } => rows.push(ExpressionRow {
                id: item.id.clone(),
                source: source.clone(),
                disabled: *disabled,
            }),
            ItemKind::Folder { items, .. } => rows.extend(expressions(items)),
            _ => {}
        }
    }
    rows
}
pub fn bind_tables(items: &[Item], context: &mut Context) -> Result<(), String> {
    for item in items {
        match &item.kind {
            ItemKind::Table { table } => table.bind_columns(context)?,
            ItemKind::Folder { items, .. } => bind_tables(items, context)?,
            _ => {}
        }
    }
    Ok(())
}

pub fn table_plots(
    items: &[Item],
    context: &Context,
    options: &HashMap<String, crate::table::TablePlotOptions>,
) -> Result<Vec<crate::graphing::GraphExpression>, String> {
    validate(items)?;
    fn walk(
        items: &[Item],
        context: &Context,
        options: &HashMap<String, crate::table::TablePlotOptions>,
        visible: bool,
        out: &mut Vec<crate::graphing::GraphExpression>,
    ) -> Result<(), String> {
        for item in items {
            let visible = visible && !item.hidden;
            match &item.kind {
                ItemKind::Table { table } => {
                    let mut plots = table.plot(
                        &format!("item:{}", item.id),
                        options.get(&item.id).unwrap_or(&Default::default()),
                        context,
                    )?;
                    for plot in &mut plots {
                        plot.visible = visible;
                    }
                    out.extend(plots);
                }
                ItemKind::Folder { items, .. } => walk(items, context, options, visible, out)?,
                _ => {}
            }
        }
        Ok(())
    }
    let mut out = vec![];
    walk(items, context, options, true, &mut out)?;
    Ok(out)
}

pub fn visibility(items: &[Item]) -> HashMap<String, bool> {
    fn walk(items: &[Item], parent: bool, out: &mut HashMap<String, bool>) {
        for item in items {
            let visible = parent && !item.hidden;
            out.insert(item.id.clone(), visible);
            if let ItemKind::Folder { items, .. } = &item.kind {
                walk(items, visible, out);
            }
        }
    }
    let mut out = HashMap::new();
    walk(items, true, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hidden_folder_keeps_global_definitions() {
        let folder = Item {
            id: "folder".into(),
            hidden: true,
            kind: ItemKind::Folder {
                title: "test".into(),
                collapsed: false,
                items: vec![Item {
                    id: "a".into(),
                    hidden: false,
                    kind: ItemKind::Expression {
                        source: "a=3".into(),
                        disabled: false,
                    },
                }],
            },
        };
        validate(std::slice::from_ref(&folder)).unwrap();
        assert!(!visibility(std::slice::from_ref(&folder))["a"]);
        assert_eq!(expressions(std::slice::from_ref(&folder)).len(), 1);
    }
    #[test]
    fn image_parameters_use_context() {
        let mut c = Context::default();
        c.variables.insert("a".into(), Value::Number(2.));
        let t = ImageTransform {
            center: "(a,0)".into(),
            width: "a+1".into(),
            ..Default::default()
        }
        .evaluate(&c)
        .unwrap();
        assert_eq!(t.center, [2., 0.]);
        assert_eq!(t.width, 3.);
    }
}
