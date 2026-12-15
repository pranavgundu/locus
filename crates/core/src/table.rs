use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Column {
    pub name: String,
    pub values: Vec<Option<f64>>,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Table {
    pub columns: Vec<Column>,
    #[serde(default)]
    pub computed: HashMap<String, String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TablePlotOptions {
    pub x: Option<String>,
    pub y: Vec<String>,
    pub z: Option<String>,
    pub connected: bool,
    pub show_points: bool,
    pub closed: bool,
}
impl Default for TablePlotOptions {
    fn default() -> Self {
        Self {
            x: None,
            y: vec![],
            z: None,
            connected: false,
            show_points: true,
            closed: false,
        }
    }
}
impl Table {
    pub fn plot(
        &self,
        id: &str,
        options: &TablePlotOptions,
        context: &crate::expression::Context,
    ) -> Result<Vec<crate::graphing::GraphExpression>, String> {
        use crate::{
            geometry::Vec3,
            graphing::{GraphExpression, GraphKind, LineStyle, Point},
        };
        self.validate()?;
        if id.is_empty() {
            return Err("table plot ID must be nonempty".into());
        }
        if self.columns.len() < 2 {
            return Ok(vec![]);
        }
        let mut table = self.clone();
        if !table.computed.is_empty() {
            table.recompute(context)?;
        }
        let column = |name: &str| {
            table
                .columns
                .iter()
                .find(|c| c.name == name)
                .ok_or_else(|| format!("Unknown plot column '{name}'"))
        };
        let x = column(options.x.as_deref().unwrap_or(&table.columns[0].name))?;
        let z = options.z.as_deref().map(column).transpose()?;
        let ys = if options.y.is_empty() {
            table
                .columns
                .iter()
                .filter(|c| c.name != x.name && z.is_none_or(|z| c.name != z.name))
                .collect::<Vec<_>>()
        } else {
            options
                .y
                .iter()
                .map(|name| column(name))
                .collect::<Result<Vec<_>, _>>()?
        };
        let mut unique = HashSet::new();
        if ys.len() > 128
            || ys.iter().any(|c| !unique.insert(&c.name))
            || ys.len().saturating_mul(x.values.len()) > 1_000_000
        {
            return Err(
                "table plotting exceeds the graph/point budget or repeats a y column".into(),
            );
        }
        ys.into_iter()
            .enumerate()
            .map(|(index, y)| {
                let kind = if let Some(z) = z {
                    let points = x
                        .values
                        .iter()
                        .zip(&y.values)
                        .zip(&z.values)
                        .map(|((x, y), z)| match (x, y, z) {
                            (Some(x), Some(y), Some(z)) => Some(Vec3 {
                                x: *x,
                                y: *y,
                                z: *z,
                            }),
                            _ => None,
                        })
                        .collect::<Vec<_>>();
                    if options.connected {
                        GraphKind::ConnectedPoints3d {
                            points,
                            style: LineStyle::Solid,
                            show_points: options.show_points,
                            closed: options.closed,
                        }
                    } else {
                        GraphKind::Points3d {
                            points: points.into_iter().flatten().collect(),
                        }
                    }
                } else {
                    let points = x
                        .values
                        .iter()
                        .zip(&y.values)
                        .map(|(x, y)| match (x, y) {
                            (Some(x), Some(y)) => Some(Point { x: *x, y: *y }),
                            _ => None,
                        })
                        .collect::<Vec<_>>();
                    if options.connected {
                        GraphKind::ConnectedPointList {
                            points,
                            style: LineStyle::Solid,
                            show_points: options.show_points,
                            closed: options.closed,
                            join_on_request: false,
                        }
                    } else {
                        GraphKind::Points {
                            points: points.into_iter().flatten().collect(),
                        }
                    }
                };
                Ok(GraphExpression {
                    id: format!("{id}:{}:{index}", y.name),
                    kind,
                    visible: true,
                })
            })
            .collect()
    }
    pub fn validate(&self) -> Result<(), String> {
        if self.columns.len() > 256 {
            return Err("At most 256 columns are supported".into());
        }
        if self
            .computed
            .keys()
            .any(|name| !self.columns.iter().any(|c| &c.name == name))
        {
            return Err("Computed formula references an unknown column".into());
        }
        let rows = self.columns.first().map_or(0, |c| c.values.len());
        if rows > 100_000 {
            return Err("At most 100000 table rows are supported".into());
        }
        let mut names = HashSet::new();
        for c in &self.columns {
            if c.name.trim().is_empty() || !names.insert(&c.name) {
                return Err("Column names must be nonempty and unique".into());
            }
            if c.values.len() != rows {
                return Err("All table columns must have equal length".into());
            }
            if c.values.iter().flatten().any(|v| !v.is_finite()) {
                return Err("Table cells must be finite or empty".into());
            }
        }
        Ok(())
    }
    pub fn paired(&self, x: &str, y: &str) -> Result<Vec<[f64; 2]>, String> {
        self.validate()?;
        let a = self
            .columns
            .iter()
            .find(|c| c.name == x)
            .ok_or("Unknown x column")?;
        let b = self
            .columns
            .iter()
            .find(|c| c.name == y)
            .ok_or("Unknown y column")?;
        Ok(a.values
            .iter()
            .zip(&b.values)
            .filter_map(|(x, y)| match (x, y) {
                (Some(x), Some(y)) => Some([*x, *y]),
                _ => None,
            })
            .collect())
    }
    pub fn sort_by(&mut self, name: &str, descending: bool) -> Result<(), String> {
        self.validate()?;
        let c = self
            .columns
            .iter()
            .find(|c| c.name == name)
            .ok_or("Unknown sort column")?;
        let mut indices: Vec<usize> = (0..c.values.len()).collect();
        indices.sort_by(|&a, &b| match (c.values[a], c.values[b]) {
            (Some(a), Some(b)) => {
                if descending {
                    b.total_cmp(&a)
                } else {
                    a.total_cmp(&b)
                }
            }
            (None, None) => std::cmp::Ordering::Equal,
            (None, _) => std::cmp::Ordering::Greater,
            (_, None) => std::cmp::Ordering::Less,
        });
        for c in &mut self.columns {
            c.values = indices.iter().map(|&i| c.values[i]).collect();
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn automatic_table_plots_preserve_2d_and_3d_gaps() {
        let table = Table {
            columns: vec![
                Column {
                    name: "x".into(),
                    values: vec![Some(1.), None, Some(3.)],
                },
                Column {
                    name: "y".into(),
                    values: vec![Some(2.), Some(4.), Some(6.)],
                },
                Column {
                    name: "z".into(),
                    values: vec![Some(5.), Some(6.), Some(7.)],
                },
            ],
            ..Default::default()
        };
        let graphs = table
            .plot(
                "t",
                &TablePlotOptions {
                    y: vec!["y".into()],
                    connected: true,
                    ..Default::default()
                },
                &Default::default(),
            )
            .unwrap();
        assert!(
            matches!(&graphs[0].kind, crate::graphing::GraphKind::ConnectedPointList{points,..} if points.len()==3 && points[1].is_none())
        );
        let graphs = table
            .plot(
                "t",
                &TablePlotOptions {
                    y: vec!["y".into()],
                    z: Some("z".into()),
                    connected: true,
                    ..Default::default()
                },
                &Default::default(),
            )
            .unwrap();
        assert!(
            matches!(&graphs[0].kind, crate::graphing::GraphKind::ConnectedPoints3d{points,..} if points.len()==3 && points[1].is_none())
        );
    }
    #[test]
    fn sorting_preserves_rows_and_gaps() {
        let mut t = Table {
            columns: vec![
                Column {
                    name: "x".into(),
                    values: vec![Some(2.), None, Some(1.)],
                },
                Column {
                    name: "y".into(),
                    values: vec![Some(20.), Some(90.), Some(10.)],
                },
            ],
            ..Default::default()
        };
        t.sort_by("x", false).unwrap();
        assert_eq!(t.paired("x", "y").unwrap(), vec![[1., 10.], [2., 20.]]);
        assert_eq!(t.columns[1].values[2], Some(90.));
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ImportOptions {
    pub delimiter: Option<char>,
    pub header: bool,
    pub decimal_comma: bool,
}

pub fn import_delimited(
    source: &str,
    options: &ImportOptions,
    context: &crate::expression::Context,
) -> Result<Vec<Table>, String> {
    if source.len() > 4 * 1024 * 1024 {
        return Err("Table import exceeds 4 MiB".into());
    }
    if source.trim().is_empty() {
        return Ok(vec![]);
    }
    let first = source
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("");
    let delimiter = options.delimiter.unwrap_or_else(|| {
        let mut quoted = false;
        let mut semicolon = false;
        for ch in first.chars() {
            match ch {
                '"' => quoted = !quoted,
                '\t' if !quoted => return '\t',
                ';' if !quoted => semicolon = true,
                _ => {}
            }
        }
        if semicolon {
            ';'
        } else {
            ','
        }
    });
    if !matches!(delimiter, ',' | ';' | '\t' | '|') {
        return Err("Unsupported table delimiter".into());
    }
    if options.decimal_comma && delimiter == ',' {
        return Err("Decimal-comma input requires a non-comma delimiter".into());
    }
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(delimiter as u8)
        .has_headers(false)
        .flexible(true)
        .from_reader(source.as_bytes());
    let records = reader
        .records()
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("Invalid table data: {e}"))?;
    let cols = records.iter().map(|r| r.len()).max().unwrap_or(0);
    if cols == 0 || cols > 256 {
        return Err("Table column count must be between 1 and 256".into());
    }
    let mut names: Vec<_> = (1..=cols).map(|i| format!("c_{i}")).collect();
    let mut start = 0;
    if options.header {
        for (i, name) in records[0].iter().enumerate() {
            if !name.trim().is_empty() {
                names[i] = name.trim().to_string();
            }
        }
        let mut unique = HashSet::new();
        if names.iter().any(|n| !unique.insert(n)) {
            return Err("Imported headers must be unique".into());
        }
        start = 1;
    }
    let mut tables = Vec::new();
    for (chunk_index, chunk) in records[start..].chunks(10_000).enumerate() {
        let mut table = Table {
            columns: names
                .iter()
                .map(|name| Column {
                    name: if chunk_index == 0 {
                        name.clone()
                    } else {
                        format!("{name}_t{}", chunk_index + 1)
                    },
                    values: vec![],
                })
                .collect(),
            ..Default::default()
        };
        for (row, record) in chunk.iter().enumerate() {
            for (col, column) in table.columns.iter_mut().enumerate() {
                let field = record.get(col).unwrap_or("").trim();
                let value = if field.is_empty() {
                    None
                } else {
                    let normalized = if options.decimal_comma {
                        field.replace(',', ".")
                    } else {
                        field.to_string()
                    };
                    let value = crate::expression::evaluate(&normalized, context)
                        .and_then(|v| v.as_number())
                        .map_err(|e| format!(
                            "Row {}, column {}: {e}",
                            start + chunk_index * 10_000 + row + 1,
                            col + 1
                        ))?;
                    if !value.is_finite() {
                        return Err("Imported cells must be finite".into());
                    }
                    Some(value)
                };
                column.values.push(value);
            }
        }
        table.validate()?;
        tables.push(table);
    }
    Ok(tables)
}
impl Table {
    pub fn bind_columns(&self, context: &mut crate::expression::Context) -> Result<(), String> {
        self.validate()?;
        if !self.computed.is_empty() {
            let mut refreshed = self.clone();
            refreshed.recompute(context)?;
            refreshed.computed.clear();
            return refreshed.bind_columns(context);
        }
        if let Some(column) = self
            .columns
            .iter()
            .find(|c| context.variables.contains_key(&c.name))
        {
            return Err(format!("Duplicate table-column variable '{}'", column.name));
        }
        for column in &self.columns {
            let values = column
                .values
                .iter()
                .map(|v| {
                    v.map_or(
                        crate::expression::Value::Undefined,
                        crate::expression::Value::Number,
                    )
                })
                .collect();
            context
                .variables
                .insert(column.name.clone(), crate::expression::Value::List(values));
        }
        Ok(())
    }

    pub fn compute_column(
        &mut self,
        name: &str,
        source: &str,
        context: &crate::expression::Context,
    ) -> Result<(), String> {
        self.validate()?;
        if self.columns.len() >= 256
            || name.is_empty()
            || self.columns.iter().any(|c| c.name == name)
        {
            return Err("Computed column name must be unique".into());
        }
        let ast = crate::expression::compile(source)?;
        let rows = self.columns.first().map_or(0, |c| c.values.len());
        let mut values = Vec::with_capacity(rows);
        for row in 0..rows {
            let mut env = context.clone();
            for c in &self.columns {
                env.variables.insert(
                    c.name.clone(),
                    c.values[row].map_or(
                        crate::expression::Value::Undefined,
                        crate::expression::Value::Number,
                    ),
                );
            }
            let value = match ast.evaluate(&env)? {
                crate::expression::Value::Number(n) if n.is_finite() => Some(n),
                crate::expression::Value::Undefined => None,
                _ => return Err("Computed table cells must be real numbers".into()),
            };
            values.push(value);
        }
        self.columns.push(Column {
            name: name.into(),
            values,
        });
        self.computed.insert(name.into(), source.into());
        self.validate()
    }
    pub fn recompute(&mut self, context: &crate::expression::Context) -> Result<(), String> {
        self.validate()?;
        let mut next = Table {
            columns: self
                .columns
                .iter()
                .filter(|c| !self.computed.contains_key(&c.name))
                .cloned()
                .collect(),
            ..Default::default()
        };
        let mut pending = self.computed.clone();
        while !pending.is_empty() {
            let names: Vec<_> = pending.keys().cloned().collect();
            let mut progress = false;
            for name in names {
                let source = &pending[&name];
                let ast = crate::expression::compile(source)?;
                if crate::document::transitive_dependencies(&ast, context)
                    .iter()
                    .any(|d| pending.contains_key(d))
                {
                    continue;
                }
                next.compute_column(&name, source, context)?;
                pending.remove(&name);
                progress = true;
            }
            if !progress {
                return Err("Cyclic computed table columns".into());
            }
        }
        let order: HashMap<_, _> = self
            .columns
            .iter()
            .enumerate()
            .map(|(i, c)| (c.name.clone(), i))
            .collect();
        next.columns.sort_by_key(|c| order[&c.name]);
        *self = next;
        Ok(())
    }
    pub fn zoom_fit(
        &self,
        x: &str,
        y: &str,
        padding: f64,
    ) -> Result<crate::graphing::Viewport, String> {
        if !padding.is_finite() || !(0. ..=1.).contains(&padding) {
            return Err("Zoom padding must be between zero and one".into());
        }
        let points = self.paired(x, y)?;
        if points.is_empty() {
            return Err("No defined data points to fit".into());
        }
        let mut lo = [f64::INFINITY; 2];
        let mut hi = [f64::NEG_INFINITY; 2];
        for p in points {
            for axis in 0..2 {
                lo[axis] = lo[axis].min(p[axis]);
                hi[axis] = hi[axis].max(p[axis]);
            }
        }
        for axis in 0..2 {
            let span = hi[axis] - lo[axis];
            let margin = if span == 0. {
                (1. + lo[axis].abs()) * 0.05
            } else {
                span * padding
            };
            lo[axis] -= margin;
            hi[axis] += margin;
        }
        let viewport = crate::graphing::Viewport {
            x_min: lo[0],
            x_max: hi[0],
            y_min: lo[1],
            y_max: hi[1],
        };
        viewport.validate()?;
        Ok(viewport)
    }

    pub fn move_point(
        &mut self,
        row: usize,
        x: &str,
        y: &str,
        point: [f64; 2],
    ) -> Result<(), String> {
        self.validate()?;
        if self.computed.contains_key(x) || self.computed.contains_key(y) {
            return Err("Computed table cells are read-only".into());
        }
        if row == 0 || point.iter().any(|v| !v.is_finite()) {
            return Err("Invalid point row or coordinates".into());
        }
        let xi = self
            .columns
            .iter()
            .position(|c| c.name == x)
            .ok_or("Unknown x column")?;
        let yi = self
            .columns
            .iter()
            .position(|c| c.name == y)
            .ok_or("Unknown y column")?;
        if xi == yi || row > self.columns[xi].values.len() {
            return Err("Invalid point row or repeated coordinate column".into());
        }
        self.columns[xi].values[row - 1] = Some(point[0]);
        self.columns[yi].values[row - 1] = Some(point[1]);
        Ok(())
    }
}
#[cfg(test)]
mod import_tests {
    use super::*;
    #[test]
    fn quoted_headers_decimal_commas_and_gaps() {
        let tables = import_delimited(
            "x;y\n1,5;2\n;3",
            &ImportOptions {
                delimiter: Some(';'),
                header: true,
                decimal_comma: true,
            },
            &Default::default(),
        )
        .unwrap();
        assert_eq!(tables[0].columns[0].values, vec![Some(1.5), None]);
        assert_eq!(tables[0].paired("x", "y").unwrap(), vec![[1.5, 2.]]);
        assert!(import_delimited("1,2\n3,bad", &Default::default(), &Default::default()).is_err());
    }
    #[test]
    fn computed_columns_and_dragged_points() {
        let mut t = import_delimited("0,1\n,2\n2,3", &Default::default(), &Default::default())
            .unwrap()
            .remove(0);
        t.compute_column("double", "2c_1", &Default::default())
            .unwrap();
        assert_eq!(t.columns[2].values, vec![Some(0.), None, Some(4.)]);
        assert!(t.move_point(1, "double", "c_2", [1., 2.]).is_err());
        t.move_point(1, "c_1", "c_2", [4., 5.]).unwrap();
        assert_eq!(t.columns[0].values[0], Some(4.));
        t.recompute(&Default::default()).unwrap();
        assert_eq!(t.columns[2].values[0], Some(8.));
    }
}
