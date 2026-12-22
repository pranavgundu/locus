use crate::{
    document::{Document, ExpressionRow, RowResult, transitive_dependencies},
    graphing::{
        GraphExpression, GraphKind, GraphOutput, SamplingOptions, Viewport, apply_color_field,
        sample_graphs_with_context,
    },
};
use serde::{Deserialize, Serialize};

const PLOT_VARIABLES: [&str; 10] = ["x", "y", "z", "r", "theta", "t", "u", "v", "rho", "phi"];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SceneRow {
    #[serde(flatten)]
    pub result: RowResult,
    pub graph: Option<GraphOutput>,
    pub missing: Vec<String>,
    /// A definition in terms of the real and imaginary coordinates of its argument.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub complex_function: bool,
    /// The free parameter of a parametric curve row, so the editor can offer
    /// bounds for it (`0 <= t <= 1` by default).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parameter: Option<String>,
    /// Resolved text for each point of a row whose label uses `${expr}`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub labels: Option<Vec<crate::labels::PointText>>,
    /// The cells of a table column (see `Document::tables`) that have an error and count as empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cells: Vec<CellError>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CellError {
    pub index: usize,
    pub error: String,
}

/// A table column's row, `y_1=[(1),(2),…]`, taken apart so that a bad cell can be emptied on its own.
struct Column {
    /// The row up to its list, `y_1=`.
    head: String,
    cells: Vec<String>,
    errors: Vec<CellError>,
}

impl Column {
    /// The editor sends no cell with a comma of its own, so LaTeX splits before it is translated.
    fn parse(source: &str, latex: bool) -> Option<Self> {
        let translate = |s: &str| if latex { crate::latex::to_source(s) } else { Ok(s.to_string()) };
        let (name, list) = source.split_once('=')?;
        let list = list.trim();
        let items = list
            .strip_prefix("\\left[")
            .and_then(|l| l.strip_suffix("\\right]"))
            .or_else(|| list.strip_prefix('[').and_then(|l| l.strip_suffix(']')))?;
        let mut column = Column { head: format!("{}=", translate(name).ok()?.trim()), cells: vec![], errors: vec![] };
        for (index, cell) in items.split(',').enumerate() {
            match translate(cell) {
                Ok(cell) => column.cells.push(cell),
                Err(error) => column.empty(index, error),
            }
        }
        Some(column)
    }
    /// Empties a cell, or adds it empty.
    fn empty(&mut self, index: usize, error: String) {
        const EMPTY: &str = "(0/0)";
        match self.cells.get_mut(index) {
            Some(cell) => *cell = EMPTY.into(),
            None => self.cells.push(EMPTY.into()),
        }
        self.errors.push(CellError { index, error: without_position(&error) });
    }
    fn source(&self) -> String {
        format!("{}[{}]", self.head, self.cells.join(","))
    }
    fn name(&self) -> &str {
        self.head.trim_end_matches('=')
    }
}

/// An error without its byte offset, for text the row does not show.
fn without_position(error: &str) -> String {
    let Some((before, after)) = error.split_once(" at byte ") else {
        return error.to_string();
    };
    format!("{before}{}", after.trim_start_matches(|c: char| c.is_ascii_digit()))
}

/// A syntax error found in a part of a row counts bytes from the start of that part, after rewriting. This
/// counts them from the start of `source`, the whole row, or drops the position when it cannot be found again.
fn position_in_row(error: &str, source: &str) -> String {
    let Some((problem, after)) = error.split_once(" at byte ") else {
        return error.to_string();
    };
    let rest = after.trim_start_matches(|c: char| c.is_ascii_digit());
    let mut parts = vec![(0, source.len())];
    let (mut depth, mut start) = (0i32, 0);
    for (i, b) in source.bytes().enumerate() {
        match b {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            b'=' | b'<' | b'>' | b'~' if depth == 0 => {
                parts.push((start, i));
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push((start, source.len()));
    parts
        .into_iter()
        .find_map(|(from, to)| {
            let found = crate::expression::compile(&source[from..to]).err()?;
            let (same, at) = found.split_once(" at byte ")?;
            let at: usize = at.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()?;
            (same == problem).then(|| format!("{problem} at byte {}{rest}", from + at))
        })
        .unwrap_or_else(|| without_position(error))
}

/// A problem with a row's color field, told apart from one with the row itself. A position in the field would
/// be shown against the row, so it goes.
fn color_error(error: &str) -> String {
    format!("color field: {}", without_position(error))
}

/// Empties the cells that keep a table column from being a list of values, recording why. Returns whether any
/// cell changed, in which case the document has to be evaluated again.
fn empty_bad_cells<'a>(
    document: &'a Document,
    latex: bool,
    tables: &std::collections::HashSet<&str>,
    result: &crate::document::DocumentResult,
    translated: &mut Document,
    columns: &mut std::collections::HashMap<&'a str, Column>,
) -> bool {
    if tables.is_empty() {
        return false;
    }
    let context = &result.context;
    let failing: Vec<usize> = (0..result.rows.len())
        .filter(|&i| {
            result.rows[i].error.is_some()
                && !document.expressions[i].disabled
                && tables.contains(document.expressions[i].id.as_str())
        })
        .collect();
    for &i in &failing {
        let original = &document.expressions[i];
        if !columns.contains_key(original.id.as_str())
            && let Some(column) = Column::parse(&original.source, latex)
        {
            columns.insert(&original.id, column);
        }
    }
    // A cell that reads a column which failed too may be fine once that one is repaired.
    let waiting: Vec<String> = failing
        .iter()
        .filter_map(|&i| columns.get(document.expressions[i].id.as_str()))
        .filter(|column| !context.variables.contains_key(column.name()))
        .map(|column| format!("unknown variable '{}'", column.name()))
        .collect();
    let mut changed = false;
    for i in failing {
        let Some(column) = columns.get_mut(document.expressions[i].id.as_str()) else {
            continue;
        };
        let mut repaired = false;
        for index in 0..column.cells.len() {
            let cell = crate::expression::implicit_products(&column.cells[index], &|name| {
                context.functions.contains_key(name)
            });
            use crate::expression::Value;
            let error = match crate::expression::evaluate(&cell, context) {
                Ok(Value::Number(_) | Value::Undefined | Value::Complex(..)) => continue,
                Ok(_) => "a cell holds one number".to_string(),
                Err(error) if waiting.contains(&error) => continue,
                Err(error) => error,
            };
            column.empty(index, error);
            repaired = true;
        }
        if repaired {
            translated.expressions[i].source = column.source();
            changed = true;
        }
    }
    changed
}

fn curve_parameter(graph: &GraphExpression) -> Option<String> {
    match &graph.kind {
        GraphKind::Parametric { parameter, .. }
        | GraphKind::ParametricCurve3d { parameter, .. } => Some(parameter.clone()),
        _ => None,
    }
}

const NON_FINITE: &str = "Non-finite result cannot be represented in JSON";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Scene {
    pub rows: Vec<SceneRow>,
}

impl SceneRow {
    /// Replaces a result JSON cannot carry with an error on this row alone.
    pub(crate) fn contain_non_finite(&mut self) -> bool {
        if crate::finite::validate(self).is_ok() {
            return false;
        }
        self.graph = None;
        self.labels = None;
        self.result.value = None;
        self.result.regression = None;
        self.result.error = Some(NON_FINITE.into());
        true
    }
}

/// A document evaluated once, ready to sample on multiple cores or workers.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreparedScene {
    pub rows: Vec<SceneRow>,
    pub graphs: Vec<crate::graphing::GraphExpression>,
    pub context: crate::expression::Context,
    /// Color field source per row id, already translated from LaTeX.
    #[serde(default, skip_serializing_if = "std::collections::HashMap::is_empty")]
    pub colors: std::collections::HashMap<String, String>,
    /// Per graph id, a digest of everything its sampled geometry depends on besides the viewport and options
    /// (see `fingerprints`).
    #[serde(default, skip_serializing_if = "std::collections::HashMap::is_empty")]
    pub fingerprints: std::collections::HashMap<String, String>,
}

/// Continuous-domain declarations need the actual viewport during classification.
/// Both native caching and WASM preparation use this same routing decision.
pub fn requires_viewport_preparation(document: &Document, latex: bool) -> bool {
    document
        .expressions
        .iter()
        .filter(|r| !r.disabled && !document.hidden_graphs.contains(&r.id))
        .any(|row| {
            let source = if latex {
                crate::latex::to_source(&row.source).unwrap_or_else(|_| row.source.clone())
            } else {
                row.source.clone()
            };
            let body = crate::document::assignment(&source).map_or(source.as_str(), |(_, rhs)| rhs);
            // A list comprehension needs no viewport, but a mixed list/interval family does.
            crate::generalize::has_interval_binding(body)
        })
}

/// What one preparation keeps so the next, of an edited document, evaluates only the
/// rows the edit reaches (see [`prepare_incremental`]).
pub struct PrepareState(Option<crate::document::EvalMemo>);

impl PrepareState {
    /// How many rows the preparation that left this state took from the one before
    /// it rather than evaluating.
    pub fn reused_rows(&self) -> usize {
        self.0.as_ref().map_or(0, crate::document::EvalMemo::reused)
    }
}

/// `prepare`, reusing from the preparation `prev` left whatever the edit between the two documents cannot
/// have changed.
pub fn prepare_incremental(
    prev: Option<&PrepareState>,
    document: &Document,
    latex: bool,
) -> Result<(PreparedScene, PrepareState), String> {
    let mut state = None;
    let scene = prepare_with(document, latex, prev.and_then(|p| p.0.as_ref()), &mut state)?;
    Ok((scene, PrepareState(state)))
}

/// `prepare_incremental` over the last preparation of this process, which is the plan a host that prepares
/// the documents of one editing session holds.
pub fn prepare_reusing(document: &Document, latex: bool) -> Result<PreparedScene, String> {
    static LAST: std::sync::Mutex<Option<PrepareState>> = std::sync::Mutex::new(None);
    let prev = LAST.lock().ok().and_then(|mut last| last.take());
    let result = prepare_incremental(prev.as_ref(), document, latex);
    match result {
        Ok((scene, state)) => {
            if let Ok(mut last) = LAST.lock() {
                *last = Some(state);
            }
            Ok(scene)
        }
        Err(error) => {
            if let Ok(mut last) = LAST.lock() {
                *last = prev;
            }
            Err(error)
        }
    }
}

pub fn prepare(document: &Document, latex: bool) -> Result<PreparedScene, String> {
    prepare_with(document, latex, None, &mut None)
}

fn prepare_with(
    document: &Document,
    latex: bool,
    prev: Option<&crate::document::EvalMemo>,
    state: &mut Option<crate::document::EvalMemo>,
) -> Result<PreparedScene, String> {
    let mut translated = document.clone();
    let mut translation_errors = std::collections::HashMap::new();
    let tables: std::collections::HashSet<&str> = document.tables.iter().map(String::as_str).collect();
    let mut columns: std::collections::HashMap<&str, Column> = std::collections::HashMap::new();
    if latex {
        for (row, original) in translated.expressions.iter_mut().zip(&document.expressions) {
            match crate::latex::to_source(&row.source) {
                Ok(source) => row.source = source,
                Err(error) => {
                    if tables.contains(original.id.as_str())
                        && let Some(column) = Column::parse(&original.source, true)
                    {
                        row.source = column.source();
                        columns.insert(&original.id, column);
                        continue;
                    }
                    translation_errors.insert(row.id.clone(), error);
                    // The name it was to define stays claimed, with no value, so that nothing takes it for a
                    // free one to fit or to offer a slider for.
                    let name = original
                        .source
                        .split_once('=')
                        .and_then(|(name, _)| crate::latex::to_source(name).ok())
                        .map(|name| format!("{}=", name.trim()))
                        .filter(|lhs| {
                            crate::document::assignment(lhs).is_some_and(|(name, _)| !name.contains('('))
                        });
                    match name {
                        Some(name) => row.source = name,
                        None => row.disabled = true,
                    }
                }
            }
        }
    }
    // Named differentials of explicit dependent coordinates, e.g. dy/dx after y=x^3.
    for (dependent, independent) in [("y", "x"), ("x", "y"), ("r", "theta")] {
        let definitions: Vec<_> = translated
            .expressions
            .iter()
            .filter(|row| !row.disabled)
            .filter_map(|row| crate::document::assignment(&row.source))
            .filter(|(lhs, rhs)| {
                *lhs == dependent
                    && crate::expression::compile(rhs)
                        .is_ok_and(|ast| !ast.dependencies().contains(dependent))
            })
            .map(|(_, rhs)| rhs.to_string())
            .collect();
        if let [body] = definitions.as_slice() {
            let needle = format!("derivative({dependent}({independent}),{independent})");
            let replacement = format!("derivative(({body}),{independent})");
            for row in &mut translated.expressions {
                row.source = row.source.replace(&needle, &replacement);
            }
        }
    }
    let no_surfaces = std::collections::HashMap::new();
    let mut rewritten = translated.with_complex_arguments();
    let mut evaluation = {
        let (evaluated, surfaces) = rewritten
            .as_ref()
            .map_or((&translated, &no_surfaces), |(doc, surfaces)| (doc, surfaces));
        evaluated.evaluate_with_memo(surfaces, prev)?
    };
    // A column may read another, so emptying one's bad cells can be what the next needs.
    for _ in 0..=tables.len() {
        if !empty_bad_cells(document, latex, &tables, &evaluation.0, &mut translated, &mut columns) {
            break;
        }
        rewritten = translated.with_complex_arguments();
        let (evaluated, surfaces) = rewritten
            .as_ref()
            .map_or((&translated, &no_surfaces), |(doc, surfaces)| (doc, surfaces));
        evaluation = evaluated.evaluate_with_memo(surfaces, evaluation.1.as_ref())?;
    }
    let (evaluated, surfaces) = rewritten
        .as_ref()
        .map_or((&translated, &no_surfaces), |(doc, surfaces)| (doc, surfaces));
    let (mut result, memo) = evaluation;
    *state = memo;
    // A branch or empty aggregate may evaluate without visiting its free plot variable.
    for (row, source) in result.rows.iter_mut().zip(&evaluated.expressions) {
        if matches!(row.value, Some(crate::expression::Value::Number(_))) {
            let body = crate::document::assignment(&source.source)
                .map_or(source.source.as_str(), |(_, rhs)| rhs);
            if let Ok(ast) = crate::expression::compile(body) {
                let dependencies = transitive_dependencies(&ast, &result.context);
                if PLOT_VARIABLES.iter().any(|name| {
                    dependencies.contains(*name) && !result.context.variables.contains_key(name)
                }) {
                    row.value = None;
                }
            }
        }
    }
    // Bare scalar calculations are results, not horizontal plots. Preserve
    // explicit equations (y=3) and all point/list-valued geometry.
    let scalars: std::collections::HashSet<_> = result
        .rows
        .iter()
        .zip(&evaluated.expressions)
        .filter(|(row, source)| {
            matches!(row.value, Some(crate::expression::Value::Number(_)))
                && !crate::graphing::before_bindings(&source.source).contains(['=', '<', '>', '~'])
        })
        .map(|(row, _)| row.id.clone())
        .collect();
    // One row's non-finite value would fail the whole response, and the context carries it too.
    let mut unrepresentable = std::collections::HashSet::new();
    for (row, source) in result.rows.iter_mut().zip(&evaluated.expressions) {
        if crate::finite::validate(&*row).is_err() {
            row.value = None;
            row.regression = None;
            row.error = Some(NON_FINITE.into());
            unrepresentable.insert(row.id.clone());
            if let Some((name, _)) = crate::document::assignment(&source.source)
                && result.context.variables.contains_key(name)
            {
                result.context.variables.insert(name.to_string(), crate::expression::Value::Undefined);
            }
        }
    }
    let graph_index = result
        .graphs
        .iter()
        .map(|g| (g.id.as_str(), g))
        .collect::<std::collections::HashMap<_, _>>();
    let hidden = document
        .hidden_graphs
        .iter()
        .map(String::as_str)
        .collect::<std::collections::HashSet<_>>();
    let rows = result
        .rows
        .into_iter()
        .zip(&evaluated.expressions)
        .enumerate()
        .map(|(index, (mut row, source))| {
            if !graph_index.contains_key(row.id.as_str())
                && row.error.is_none()
                && row.regression.is_none()
                && !source.disabled
            {
                let body = crate::document::assignment(&source.source)
                    .map_or(source.source.as_str(), |(_, rhs)| rhs);
                if let Err(error) = crate::expression::compile(body) {
                    row.error = Some(error);
                }
            }
            if let Some(error) = translation_errors.get(&row.id) {
                row.error = Some(error.clone());
            }
            if let Some(error) = &mut row.error
                && error.contains(" at byte ")
                && !translation_errors.contains_key(&row.id)
            {
                let typed = &document.expressions[index].source;
                let typed = if latex { crate::latex::to_source(typed) } else { Ok(typed.clone()) };
                *error = typed.map_or_else(|_| without_position(error), |typed| {
                    let start = typed.len() - typed.trim_start().len();
                    position_in_row(error, typed[start..].trim_end())
                });
            }
            // `y=sin` lacks an argument, not a value for `sin`.
            let (functions, missing): (Vec<_>, Vec<_>) = missing_variables(source, &result.context)
                .into_iter()
                .partition(|name| crate::expression::is_builtin_function(name));
            if let Some(name) = functions.first() {
                row.error.get_or_insert_with(|| format!("unknown variable '{name}'"));
            }
            let mut cells = columns.remove(row.id.as_str()).map_or_else(Vec::new, |column| column.errors);
            cells.sort_by_key(|cell| cell.index);
            let parameter = graph_index
                .get(row.id.as_str())
                .and_then(|g| curve_parameter(g));
            let complex_function = surfaces.contains_key(&index) && row.error.is_none();
            SceneRow {
                result: row,
                graph: None,
                missing,
                complex_function,
                parameter,
                labels: None,
                cells,
            }
        })
        .collect();
    let mut colors = std::collections::HashMap::new();
    let mut rows: Vec<SceneRow> = rows;
    for row in rows.iter_mut() {
        let Some(template) = document
            .labels
            .get(&row.result.id)
            .filter(|t| t.contains("${"))
        else {
            continue;
        };
        let Some(value) = &row.result.value else {
            continue;
        };
        let translate = |body: &str| {
            if latex {
                crate::latex::to_source(body).unwrap_or_else(|_| body.to_string())
            } else {
                body.to_string()
            }
        };
        row.labels = crate::labels::point_texts(template, value, &result.context, translate).ok();
    }
    let result_context = result.context.clone();
    let translated_names: std::collections::HashMap<String, String> = translated
        .expressions
        .iter()
        .filter_map(|row| {
            Some((
                row.id.clone(),
                crate::document::assignment(&row.source)?
                    .0
                    .trim()
                    .to_string(),
            ))
        })
        .collect();
    // A definition in terms of a plot variable (`w=mod(12t,1)`) is not an error
    // when another row or a color uses it: it means that expression there.
    let color_sources: Vec<String> = document
        .colors
        .values()
        .filter_map(|field| {
            if latex {
                crate::latex::to_source(field).ok()
            } else {
                Some(field.clone())
            }
        })
        .collect();
    for row in rows.iter_mut() {
        let Some(name) = translated_names.get(&row.result.id) else {
            continue;
        };
        let free = row.result.error.as_deref().is_some_and(|error| {
            PLOT_VARIABLES
                .iter()
                .any(|v| error == format!("unknown variable '{v}'"))
        });
        if free
            && !name.contains('(')
            && (translated.expressions.iter().any(|other| {
                other.id != row.result.id
                    && crate::graphing::source_mentions(&other.source, name)
            }) || color_sources
                .iter()
                .any(|field| crate::graphing::source_mentions(field, name)))
        {
            row.result.error = None;
        }
    }
    for (id, field) in &document.colors {
        let source = if latex {
            crate::latex::to_source(field)
        } else {
            Ok(field.clone())
        };
        match source {
            Ok(source) if !source.trim().is_empty() => {
                // `C=rgb(x,y,z)` cannot evaluate until it is placed on the graph.
                let (_, inlined) = crate::graphing::expand_definitions(&source, &result_context);
                for row in rows.iter_mut() {
                    let defines = translated_names
                        .get(&row.result.id)
                        .is_some_and(|n| inlined.contains(n));
                    let free = matches!(
                        row.result.error.as_deref(),
                        Some(
                            "unknown variable 'x'"
                                | "unknown variable 'y'"
                                | "unknown variable 'z'"
                        )
                    );
                    if defines && free {
                        row.result.error = None;
                    }
                }
                colors.insert(id.clone(), source);
            }
            Ok(_) => {}
            Err(error) => {
                if let Some(row) = rows.iter_mut().find(|r| &r.result.id == id) {
                    row.result
                        .error
                        .get_or_insert_with(|| color_error(&error));
                }
            }
        }
    }
    let graphs: Vec<GraphExpression> = result
        .graphs
        .into_iter()
        .filter(|graph| {
            !hidden.contains(graph.id.as_str())
                && !scalars.contains(&graph.id)
                && !unrepresentable.contains(&graph.id)
        })
        .collect();
    Ok(PreparedScene {
        rows,
        fingerprints: fingerprints(&graphs, &colors, &result.context),
        colors,
        graphs,
        context: result.context,
    })
}

pub fn sample(
    prepared: &PreparedScene,
    viewport: Viewport,
    options: SamplingOptions,
) -> Result<Scene, String> {
    sample_selected(prepared, None, viewport, options)
}

/// Sample selected rows without cloning/re-importing their shared document context.
/// Output order follows the document; unknown IDs are ignored, as in worker sampling.
pub fn sample_selected(
    prepared: &PreparedScene,
    ids: Option<&[String]>,
    viewport: Viewport,
    options: SamplingOptions,
) -> Result<Scene, String> {
    sample_selected_with_cancel(prepared, ids, viewport, options, &|| Ok(()))
}

/// A color field that reads a surface's own parameters (`hsv(360u, 1, v)`) cannot be evaluated from positions
/// after sampling; the sampler evaluates it at each (u, v) instead.
fn parametric_color(
    expression: &GraphExpression,
    field: &str,
    context: &crate::expression::Context,
) -> Option<GraphExpression> {
    fn paint(kind: &mut GraphKind, source: &str, deps: &std::collections::HashSet<String>) -> bool {
        match kind {
            GraphKind::ParametricSurface3d { u_parameter, v_parameter, color_expression, .. }
                if deps.contains(u_parameter) || deps.contains(v_parameter) =>
            {
                *color_expression = Some(source.to_owned());
                true
            }
            GraphKind::Group { items } => {
                let mut painted = false;
                for item in items {
                    painted |= paint(item, source, deps);
                }
                painted
            }
            _ => false,
        }
    }
    let (source, _) = crate::graphing::expand_definitions(field, context);
    let dependencies = crate::expression::compile(&source).ok()?.dependencies_with_functions(context);
    let mut surface = expression.clone();
    paint(&mut surface.kind, &source, &dependencies).then_some(surface)
}

pub fn sample_with_cancel(
    prepared: &PreparedScene,
    viewport: Viewport,
    options: SamplingOptions,
    check: &(impl Fn() -> Result<(), String> + Sync),
) -> Result<Scene, String> {
    sample_selected_with_cancel(prepared, None, viewport, options, check)
}

pub fn sample_selected_with_cancel(
    prepared: &PreparedScene,
    ids: Option<&[String]>,
    viewport: Viewport,
    options: SamplingOptions,
    check: &(impl Fn() -> Result<(), String> + Sync),
) -> Result<Scene, String> {
    check()?;
    viewport.validate()?;
    let selected = ids.map(|ids| {
        ids.iter()
            .map(String::as_str)
            .collect::<std::collections::HashSet<_>>()
    });
    let rows = prepared
        .rows
        .iter()
        .filter(|r| {
            selected
                .as_ref()
                .is_none_or(|ids| ids.contains(r.result.id.as_str()))
        })
        .collect::<Vec<_>>();
    let mut graphs = std::collections::HashMap::with_capacity(prepared.graphs.len());
    for graph in &prepared.graphs {
        graphs.entry(graph.id.as_str()).or_insert(graph);
    }
    let build = |row: &&SceneRow| -> Result<SceneRow, String> {
        check()?;
        let mut row = (**row).clone();
        if let Some(expression) = graphs.get(row.result.id.as_str()) {
            let field = prepared.colors.get(row.result.id.as_str());
            let parametric = field.and_then(|field| parametric_color(expression, field, &prepared.context));
            let sampled = |expression: &GraphExpression| {
                sample_graphs_with_context(std::slice::from_ref(expression), viewport, options, &prepared.context)
            };
            let mut outputs = sampled(parametric.as_ref().unwrap_or(*expression));
            if parametric.is_some()
                && let Err(error) = &outputs
                && let Ok(plain) = sampled(expression)
            {
                // Only the color is at fault: draw the surface without it.
                row.result.error.get_or_insert_with(|| color_error(error));
                outputs = Ok(plain);
            }
            match outputs {
                Ok(mut outputs) => {
                    check()?;
                    row.graph = outputs.pop();
                    if parametric.is_none()
                        && let (Some(graph), Some(field)) = (row.graph.as_mut(), field)
                        && let Err(error) = apply_color_field(graph, field, &prepared.context, viewport, options)
                    {
                        row.result.error.get_or_insert_with(|| color_error(&error));
                    }
                }
                Err(error) => row.result.error = Some(error),
            }
        }
        check()?;
        Ok(row)
    };
    #[cfg(not(target_arch = "wasm32"))]
    let rows: Result<Vec<_>, _> = {
        use rayon::prelude::*;
        if rows.len() > 1 {
            rows.par_iter().map(build).collect()
        } else {
            rows.iter().map(build).collect()
        }
    };
    #[cfg(target_arch = "wasm32")]
    let rows: Result<Vec<_>, _> = rows.iter().map(build).collect();
    Ok(Scene { rows: rows? })
}

pub fn scene(
    document: &Document,
    viewport: Viewport,
    options: SamplingOptions,
    latex: bool,
) -> Result<Scene, String> {
    scene_with_cancel(document, viewport, options, latex, &|| Ok(()))
}

pub fn scene_with_cancel(
    document: &Document,
    viewport: Viewport,
    options: SamplingOptions,
    latex: bool,
    check: &(impl Fn() -> Result<(), String> + Sync),
) -> Result<Scene, String> {
    check()?;
    let mut prepared = prepare(document, latex)?;
    // The editor's continuous-domain notation (`(x(t), y(t)) for a<=t<=b`) is a graph declaration, not a
    // scalar/list expression.
    for source_row in &document.expressions {
        check()?;
        if source_row.disabled || document.hidden_graphs.contains(&source_row.id) {
            continue;
        }
        let translated = if latex {
            match crate::latex::to_source(&source_row.source) {
                Ok(source) => source,
                Err(_) => continue,
            }
        } else {
            crate::expression::normalize_symbols(&source_row.source)
        };
        let translated = crate::expression::implicit_products(&translated, &|name| {
            prepared.context.functions.contains_key(name)
        });
        let body = match crate::document::assignment(&translated) {
            Some(("r", _)) => translated.as_str(),
            Some((_, rhs)) => rhs,
            None => translated.as_str(),
        }
        .trim();
        if !body.contains(" for ") {
            continue;
        }
        let Ok(crate::generalize::GeneralizedOutput::Graphs(mut graphs)) =
            crate::generalize::evaluate(body, &prepared.context, viewport)
        else {
            continue;
        };
        if graphs.is_empty() {
            continue;
        }
        let parameter = graphs.iter().find_map(curve_parameter);
        // A family is one row: sampling keeps one graph per row, so its members
        // travel as a group.
        if graphs.len() > 1 {
            let items = graphs.drain(..).map(|graph| graph.kind).collect();
            graphs.push(GraphExpression {
                id: source_row.id.clone(),
                kind: GraphKind::Group { items },
                visible: true,
            });
        }
        for graph in &mut graphs {
            graph.id.clone_from(&source_row.id);
        }
        let row = prepared
            .rows
            .iter_mut()
            .find(|row| row.result.id == source_row.id);
        if let Some(row) = row {
            row.result.error = None;
            row.result.value = None;
            row.parameter = parameter;
        }
        prepared.graphs.retain(|graph| graph.id != source_row.id);
        prepared.graphs.extend(graphs);
    }
    sample_with_cancel(&prepared, viewport, options, check)
}

fn missing_variables(row: &ExpressionRow, context: &crate::expression::Context) -> Vec<String> {
    let (head, body) = crate::document::assignment(&row.source).unwrap_or(("", &row.source));
    let signature = head.split_once('(');
    let function = signature
        .map(|(name, _)| name.trim())
        .filter(|name| context.function_ids.get(name) == Some(&row.id))
        .and_then(|name| context.functions.get(name));
    // Use the registered body so multiplication and local bindings agree with evaluation.
    let (body, params): (&str, Vec<&str>) = if let Some(function) = function {
        (&function.body, function.parameters.iter().map(String::as_str).collect())
    } else {
        let params = signature
            .map(|(_, args)| args.trim_end_matches(')').split(',').map(str::trim).collect())
            .unwrap_or_default();
        (body, params)
    };
    let Ok(ast) = crate::expression::compile(body) else {
        return vec![];
    };
    let mut missing: Vec<_> = transitive_dependencies(&ast, context)
        .into_iter()
        .filter(|name| {
            !context.variables.contains_key(name)
                && !context.definitions.contains_key(name)
                && !context.functions.contains_key(name)
                && !PLOT_VARIABLES.contains(&name.as_str())
                && !params.contains(&name.as_str())
                && !name.starts_with("__")
                && !(context.complex_mode && name == "i")
        })
        .collect();
    missing.sort();
    missing
}

// --------------------------------------------------------------------------- Incremental preparation: row
// fingerprints, plan deltas and the row cache.

type Digest = std::collections::hash_map::DefaultHasher;

/// Calls `visit` with each identifier the lexer could read out of `text`.
pub(crate) fn words(text: &str, mut visit: impl FnMut(&str)) {
    let mut word = |word: &str| {
        visit(word);
        if word.starts_with(|c: char| c.is_ascii_digit()) {
            let rest = word.trim_start_matches(|c: char| c.is_ascii_digit());
            if !rest.is_empty() {
                visit(rest);
                if let Some(exponent) = rest.strip_prefix(['e', 'E']) {
                    let after = exponent.trim_start_matches(|c: char| c.is_ascii_digit());
                    if !after.is_empty() && after.len() < exponent.len() {
                        visit(after);
                    }
                }
            }
        }
    };
    let mut start = None;
    for (index, c) in text.char_indices() {
        let in_word = c.is_alphanumeric() || c == '_';
        match (in_word, start) {
            (true, None) => start = Some(index),
            (false, Some(from)) => {
                word(&text[from..index]);
                start = None;
            }
            _ => {}
        }
    }
    if let Some(from) = start {
        word(&text[from..]);
    }
}

/// What one context name contributes to the graphs that mention it: a digest of
/// its value or definition, and the names its definition mentions in turn.
struct NameInfo {
    digest: u64,
    mentions: Vec<String>,
}

fn name_info(context: &crate::expression::Context, name: &str) -> Option<NameInfo> {
    use std::hash::{Hash, Hasher};
    static UNIQUE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let mut hasher = Digest::new();
    let mut mentions = Vec::new();
    let mut found = false;
    if let Some(value) = context.variables.get(name) {
        found = true;
        1u8.hash(&mut hasher);
        match serde_json::to_string(value) {
            Ok(text) => text.hash(&mut hasher),
            // A value that cannot be digested never compares equal.
            Err(_) => UNIQUE
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
                .hash(&mut hasher),
        }
    }
    if let Some(function) = context.functions.get(name) {
        found = true;
        2u8.hash(&mut hasher);
        function.parameters.hash(&mut hasher);
        function.body.hash(&mut hasher);
        words(&function.body, |w| mentions.push(w.to_string()));
    }
    if let Some(id) = context.function_ids.get(name) {
        found = true;
        3u8.hash(&mut hasher);
        id.hash(&mut hasher);
    }
    if let Some(source) = context.definitions.get(name) {
        found = true;
        4u8.hash(&mut hasher);
        source.hash(&mut hasher);
        words(source, |w| mentions.push(w.to_string()));
    }
    found.then(|| NameInfo {
        digest: hasher.finish(),
        mentions,
    })
}

/// A digest per graph id of everything its sampled geometry depends on apart from the viewport and sampling
/// options: the graph itself, its color field, the context settings.
pub fn fingerprints(
    graphs: &[GraphExpression],
    colors: &std::collections::HashMap<String, String>,
    context: &crate::expression::Context,
) -> std::collections::HashMap<String, String> {
    use std::hash::{Hash, Hasher};
    use std::collections::{HashMap, HashSet};
    let mut seen = HashSet::new();
    let mut shared = HashSet::new();
    for graph in graphs {
        if !seen.insert(graph.id.as_str()) {
            shared.insert(graph.id.as_str());
        }
    }
    let mut settings = Digest::new();
    format!(
        "{:?}|{}|{}|{}|{:?}|{}",
        context.angle_mode,
        context.complex_mode,
        context.random_seed,
        context.expression_id,
        context.random_mode,
        context.three_d
    )
    .hash(&mut settings);
    let settings = settings.finish();
    let mut infos: HashMap<String, Option<NameInfo>> = HashMap::new();
    let mut result = HashMap::with_capacity(graphs.len());
    for graph in graphs {
        if shared.contains(graph.id.as_str()) {
            continue;
        }
        let Ok(text) = serde_json::to_string(graph) else {
            continue;
        };
        let field = colors.get(&graph.id);
        let mut pending = Vec::new();
        words(&text, |w| pending.push(w.to_string()));
        if let Some(field) = field {
            words(field, |w| pending.push(w.to_string()));
        }
        let mut reached: std::collections::BTreeMap<String, u64> = Default::default();
        let mut visited = HashSet::new();
        while let Some(word) = pending.pop() {
            if !visited.insert(word.clone()) {
                continue;
            }
            let info = infos
                .entry(word.clone())
                .or_insert_with(|| name_info(context, &word));
            if let Some(info) = info {
                reached.insert(word, info.digest);
                pending.extend(info.mentions.iter().cloned());
            }
        }
        let mut hasher = Digest::new();
        settings.hash(&mut hasher);
        text.hash(&mut hasher);
        field.hash(&mut hasher);
        reached.hash(&mut hasher);
        result.insert(graph.id.clone(), format!("{:016x}", hasher.finish()));
    }
    result
}

/// Whether two values are the same to the bit.
pub(crate) fn identical<T: PartialEq + Serialize>(a: &T, b: &T) -> bool {
    a == b
        && match (serde_json::to_string(a), serde_json::to_string(b)) {
            (Ok(a), Ok(b)) => a == b,
            _ => false,
        }
}

fn map_changes<V: Clone + PartialEq>(
    old: &crate::expression::SharedMap<V>,
    new: &crate::expression::SharedMap<V>,
) -> (std::collections::HashMap<String, V>, Vec<String>) {
    let changed = new
        .iter()
        .filter(|(name, value)| old.get(name) != Some(*value))
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    let removed = old
        .keys()
        .filter(|name| !new.contains_key(name))
        .cloned()
        .collect();
    (changed, removed)
}

fn apply_map<V: Clone>(
    target: &mut crate::expression::SharedMap<V>,
    changed: std::collections::HashMap<String, V>,
    removed: Vec<String>,
) {
    for name in removed {
        target.remove(&name);
    }
    for (name, value) in changed {
        target.insert(name, value);
    }
}

/// What differs between two preparations of one document, so a host holding the older one can become the
/// newer one without receiving all of it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreparedDelta {
    row_order: Vec<String>,
    rows: Vec<SceneRow>,
    graph_order: Vec<String>,
    graphs: Vec<GraphExpression>,
    /// The new context's settings; its tables travel as the changes below.
    context: crate::expression::Context,
    variables: std::collections::HashMap<String, crate::expression::Value>,
    removed_variables: Vec<String>,
    functions: std::collections::HashMap<String, crate::expression::FunctionDef>,
    removed_functions: Vec<String>,
    function_ids: std::collections::HashMap<String, String>,
    removed_function_ids: Vec<String>,
    definitions: std::collections::HashMap<String, String>,
    removed_definitions: Vec<String>,
    colors: std::collections::HashMap<String, String>,
    fingerprints: std::collections::HashMap<String, String>,
}

impl PreparedScene {
    /// The changes that turn `base` into `self`. None when ids repeat (a delta
    /// addresses rows and graphs by id) or a part cannot be compared.
    pub fn delta_from(&self, base: &PreparedScene) -> Option<PreparedDelta> {
        fn unique<'a>(ids: impl Iterator<Item = &'a str>) -> bool {
            let mut seen = std::collections::HashSet::new();
            ids.into_iter().all(|id| seen.insert(id))
        }
        if !unique(self.rows.iter().map(|r| r.result.id.as_str()))
            || !unique(base.rows.iter().map(|r| r.result.id.as_str()))
            || !unique(self.graphs.iter().map(|g| g.id.as_str()))
            || !unique(base.graphs.iter().map(|g| g.id.as_str()))
        {
            return None;
        }
        let old_rows: std::collections::HashMap<_, _> = base
            .rows
            .iter()
            .map(|r| (r.result.id.as_str(), serde_json::to_string(r).ok()))
            .collect();
        let mut rows = Vec::new();
        for row in &self.rows {
            let text = serde_json::to_string(row).ok()?;
            if old_rows.get(row.result.id.as_str()) != Some(&Some(text)) {
                rows.push(row.clone());
            }
        }
        let old_graphs: std::collections::HashMap<_, _> =
            base.graphs.iter().map(|g| (g.id.as_str(), g)).collect();
        let graphs = self
            .graphs
            .iter()
            .filter(|g| !old_graphs.get(g.id.as_str()).is_some_and(|old| identical(*old, *g)))
            .cloned()
            .collect();
        let (variables, removed_variables) = {
            let changed = self
                .context
                .variables
                .iter()
                .filter(|(name, value)| {
                    !base.context.variables.get(name).is_some_and(|old| identical(old, *value))
                })
                .map(|(name, value)| (name.clone(), value.clone()))
                .collect();
            let removed = base
                .context
                .variables
                .keys()
                .filter(|name| !self.context.variables.contains_key(name))
                .cloned()
                .collect();
            (changed, removed)
        };
        let (functions, removed_functions) = map_changes(&base.context.functions, &self.context.functions);
        let (function_ids, removed_function_ids) =
            map_changes(&base.context.function_ids, &self.context.function_ids);
        let (definitions, removed_definitions) =
            map_changes(&base.context.definitions, &self.context.definitions);
        let mut context = self.context.clone();
        context.variables = Default::default();
        context.functions = Default::default();
        context.function_ids = Default::default();
        context.definitions = Default::default();
        Some(PreparedDelta {
            row_order: self.rows.iter().map(|r| r.result.id.clone()).collect(),
            rows,
            graph_order: self.graphs.iter().map(|g| g.id.clone()).collect(),
            graphs,
            context,
            variables,
            removed_variables,
            functions,
            removed_functions,
            function_ids,
            removed_function_ids,
            definitions,
            removed_definitions,
            colors: self.colors.clone(),
            fingerprints: self.fingerprints.clone(),
        })
    }

    /// Becomes the plan the delta was computed from, given that this is its base.
    pub fn apply_delta(&mut self, delta: PreparedDelta) -> Result<(), String> {
        let mut old_rows: std::collections::HashMap<String, SceneRow> = std::mem::take(&mut self.rows)
            .into_iter()
            .map(|r| (r.result.id.clone(), r))
            .collect();
        let mut new_rows: std::collections::HashMap<String, SceneRow> = delta
            .rows
            .into_iter()
            .map(|r| (r.result.id.clone(), r))
            .collect();
        let pick = |id: &String, new: &mut std::collections::HashMap<String, SceneRow>, old: &mut std::collections::HashMap<String, SceneRow>| {
            new.remove(id).or_else(|| old.remove(id))
        };
        let rows = delta
            .row_order
            .iter()
            .map(|id| pick(id, &mut new_rows, &mut old_rows).ok_or_else(|| format!("Delta references unknown row '{id}'")))
            .collect::<Result<Vec<_>, _>>()?;
        let mut old_graphs: std::collections::HashMap<String, GraphExpression> =
            std::mem::take(&mut self.graphs)
                .into_iter()
                .map(|g| (g.id.clone(), g))
                .collect();
        let mut new_graphs: std::collections::HashMap<String, GraphExpression> =
            delta.graphs.into_iter().map(|g| (g.id.clone(), g)).collect();
        let graphs = delta
            .graph_order
            .iter()
            .map(|id| {
                new_graphs
                    .remove(id)
                    .or_else(|| old_graphs.remove(id))
                    .ok_or_else(|| format!("Delta references unknown graph '{id}'"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let mut context = delta.context;
        context.variables = std::mem::take(&mut self.context.variables);
        for name in &delta.removed_variables {
            context.variables.remove(name);
        }
        context.variables.extend(delta.variables);
        context.functions = std::mem::take(&mut self.context.functions);
        apply_map(&mut context.functions, delta.functions, delta.removed_functions);
        context.function_ids = std::mem::take(&mut self.context.function_ids);
        apply_map(&mut context.function_ids, delta.function_ids, delta.removed_function_ids);
        context.definitions = std::mem::take(&mut self.context.definitions);
        apply_map(&mut context.definitions, delta.definitions, delta.removed_definitions);
        self.rows = rows;
        self.graphs = graphs;
        self.context = context;
        self.colors = delta.colors;
        self.fingerprints = delta.fingerprints;
        Ok(())
    }
}

/// How many sampling configurations (viewport and options) keep rows at once; a
/// slider drag alternates preview and full density, and one pan has few more.
const ROW_CACHE_CONFIGURATIONS: usize = 3;

struct CachedRow {
    fingerprint: String,
    graph: Option<GraphOutput>,
    /// The row's error after sampling, when sampling changed it.
    error: Option<Option<String>>,
}

/// Sampled rows kept between scenes of one host, so a scene whose document changed in a few rows samples only
/// those.
#[derive(Default)]
pub struct RowCache {
    configurations: Vec<(String, std::collections::HashMap<String, CachedRow>)>,
}

/// `sample_with_cancel`, taking rows from and adding them to `cache`.
pub fn sample_cached_with_cancel(
    prepared: &PreparedScene,
    viewport: Viewport,
    options: SamplingOptions,
    check: &(impl Fn() -> Result<(), String> + Sync),
    cache: &std::sync::Mutex<RowCache>,
) -> Result<Scene, String> {
    let Ok(configuration) = serde_json::to_string(&(viewport, options)) else {
        return sample_with_cancel(prepared, viewport, options, check);
    };
    let (hits, fresh) = {
        let mut cache = cache.lock().map_err(|e| e.to_string())?;
        let position = cache.configurations.iter().position(|(key, _)| *key == configuration);
        if let Some(position) = position {
            // Most recently used last.
            let used = cache.configurations.remove(position);
            cache.configurations.push(used);
        }
        let entries = position.map(|_| &cache.configurations.last().unwrap().1);
        let mut hits = std::collections::HashMap::new();
        let mut fresh = Vec::new();
        for graph in &prepared.graphs {
            let hit = entries
                .and_then(|entries| entries.get(&graph.id))
                .zip(prepared.fingerprints.get(&graph.id))
                .filter(|(cached, fingerprint)| &cached.fingerprint == *fingerprint);
            match hit {
                Some((cached, _)) => {
                    hits.insert(graph.id.clone(), (cached.graph.clone(), cached.error.clone()));
                }
                None => fresh.push(graph.id.clone()),
            }
        }
        (hits, fresh)
    };
    let sampled = sample_selected_with_cancel(prepared, Some(&fresh), viewport, options, check)?;
    let mut sampled: std::collections::HashMap<String, SceneRow> = sampled
        .rows
        .into_iter()
        .map(|row| (row.result.id.clone(), row))
        .collect();
    let mut rows = Vec::with_capacity(prepared.rows.len());
    let mut remember = Vec::new();
    for row in &prepared.rows {
        if let Some(sampled) = sampled.remove(&row.result.id) {
            rows.push(sampled);
        } else {
            let mut row = row.clone();
            if let Some((graph, error)) = hits.get(&row.result.id) {
                row.graph = graph.clone();
                if let Some(error) = error {
                    row.result.error = error.clone();
                }
            }
            rows.push(row);
        }
    }
    // Rows sharing an id with another may have been sampled once each; only a
    // row with a unique fingerprinted graph is remembered.
    let fresh_ids: std::collections::HashSet<&String> = fresh.iter().collect();
    for row in &rows {
        let id = &row.result.id;
        if hits.contains_key(id) || !fresh_ids.contains(id) {
            continue;
        }
        let Some(fingerprint) = prepared.fingerprints.get(id) else {
            continue;
        };
        let before = prepared.rows.iter().find(|r| &r.result.id == id);
        let error = before
            .filter(|before| before.result.error != row.result.error)
            .map(|_| row.result.error.clone());
        remember.push((
            id.clone(),
            CachedRow {
                fingerprint: fingerprint.clone(),
                graph: row.graph.clone(),
                error,
            },
        ));
    }
    let mut cache = cache.lock().map_err(|e| e.to_string())?;
    let position = cache.configurations.iter().position(|(key, _)| *key == configuration);
    let position = position.unwrap_or_else(|| {
        cache.configurations.push((configuration, Default::default()));
        let excess = cache.configurations.len().saturating_sub(ROW_CACHE_CONFIGURATIONS);
        cache.configurations.drain(..excess);
        cache.configurations.len() - 1
    });
    let entries = &mut cache.configurations[position].1;
    let live: std::collections::HashSet<&str> = prepared.graphs.iter().map(|g| g.id.as_str()).collect();
    entries.retain(|id, _| live.contains(id.as_str()));
    entries.extend(remember);
    Ok(Scene { rows })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::ExpressionRow;
    use crate::expression::Value;

    fn row(id: &str, source: &str) -> ExpressionRow {
        ExpressionRow {
            id: id.into(),
            source: source.into(),
            disabled: false,
        }
    }

    fn viewport() -> Viewport {
        Viewport {
            x_min: -10.,
            x_max: 10.,
            y_min: -10.,
            y_max: 10.,
        }
    }

    fn painted(rows: &[(&str, &str)], field: &str) -> Scene {
        let mut document = Document {
            expressions: rows.iter().map(|(id, source)| row(id, source)).collect(),
            ..Document::default()
        };
        document.colors.insert("g".into(), field.into());
        scene(&document, viewport(), SamplingOptions::default(), false).unwrap()
    }

    #[test]
    fn incremental_preparation_matches_a_fresh_one() {
        let document = |sources: &[&str]| Document {
            expressions: sources.iter().enumerate().map(|(i, s)| row(&format!("r{i}"), s)).collect(),
            ..Document::default()
        };
        let with_x = |mut d: Document| {
            d.variables.insert("x".into(), Value::Number(3.));
            d
        };
        for (before, after) in [
            (document(&["1 with a=1"]), document(&["1 with a=1", "q=a+b"])),
            (with_x(document(&["t^2"])), document(&["t^2"])),
            (document(&["t^2"]), with_x(document(&["t^2"]))),
        ] {
            let (_, state) = prepare_incremental(None, &before, false).unwrap();
            let (incremental, _) = prepare_incremental(Some(&state), &after, false).unwrap();
            let fresh = prepare(&after, false).unwrap();
            assert_eq!(
                serde_json::to_value(incremental).unwrap(),
                serde_json::to_value(fresh).unwrap()
            );
        }
    }

    #[test]
    fn a_non_finite_value_is_an_error_on_its_own_row() {
        for bad in ["v=vector((0,0),(infinity,0))", "normaldist(infinity,1)"] {
            let document = Document {
                expressions: vec![row("g", "y=x"), row("bad", bad), row("w", "y=1")],
                ..Document::default()
            };
            let prepared = prepare(&document, false).unwrap();
            crate::finite::validate(&prepared).unwrap();
            let scene = sample(&prepared, viewport(), SamplingOptions::default()).unwrap();
            assert!(scene.rows[1].result.error.is_some() && scene.rows[1].graph.is_none(), "{bad}");
            for i in [0, 2] {
                assert!(scene.rows[i].result.error.is_none() && scene.rows[i].graph.is_some(), "{bad}");
            }
        }
    }

    #[test]
    fn dynamic_labels_pair_list_values_with_their_points() {
        let mut document = Document {
            expressions: vec![
                row("a", "a=3"),
                row("l", "L=[1,2,3]"),
                row("p", "(L,L^2)"),
                row("q", "(a,1)"),
            ],
            ..Document::default()
        };
        document
            .labels
            .insert("p".into(), "L=${L}, n=${n}, sum ${total(L)}".into());
        document
            .labels
            .insert("q".into(), "a is ${\\frac{a}{2}:.2f}".into());
        let prepared = prepare(&document, true).unwrap();
        let texts = |id: &str| {
            prepared
                .rows
                .iter()
                .find(|r| r.result.id == id)
                .unwrap()
                .labels
                .as_ref()
                .unwrap()
                .iter()
                .map(|l| (l.x, l.y, l.text.clone()))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            texts("p"),
            [
                (1.0, 1.0, "L=1, n=1, sum 6".to_string()),
                (2.0, 4.0, "L=2, n=2, sum 6".to_string()),
                (3.0, 9.0, "L=3, n=3, sum 6".to_string()),
            ]
        );
        assert_eq!(texts("q"), [(3.0, 1.0, "a is 1.50".to_string())]);
    }

    #[test]
    fn a_defined_color_paints_a_2d_curve_by_position() {
        let scene = painted(&[("c", "C=rgb(255*(x+10)/20, 0, 128)"), ("g", "y=x")], "C");
        let graph = scene.rows[1].graph.as_ref().unwrap();
        assert!(
            scene.rows[0].result.error.is_none(),
            "{:?}",
            scene.rows[0].result.error
        );
        assert!(
            scene.rows[1].result.error.is_none(),
            "{:?}",
            scene.rows[1].result.error
        );
        let colors = graph.vertex_colors.as_ref().unwrap();
        let (path, shades) = (&graph.segments[0], &colors.segments[0]);
        assert_eq!(path.len(), shades.len());
        for (p, c) in path.iter().zip(shades) {
            assert!((c[0] as f64 - (p.x + 10.) / 20.).abs() < 1e-4);
            assert!((c[2] - 128. / 255.).abs() < 1e-4);
        }
    }

    #[test]
    fn a_color_field_paints_a_3d_surface_by_height() {
        let mut document = Document {
            expressions: vec![row("g", "z=x+y")],
            three_d: true,
            ..Document::default()
        };
        document.colors.insert("g".into(), "hsv(60*(z+20), 1, 1)".into());
        let scene = scene(&document, viewport(), SamplingOptions::default(), false).unwrap();
        let graph = scene.rows[0].graph.as_ref().unwrap();
        assert!(
            scene.rows[0].result.error.is_none(),
            "{:?}",
            scene.rows[0].result.error
        );
        let painted = graph
            .surface_triangles
            .iter()
            .filter(|t| t.colors.is_some())
            .count();
        assert!(painted > 0 && painted == graph.surface_triangles.len());
    }

    #[test]
    fn a_color_field_in_u_and_v_paints_a_parametric_surface() {
        let mut document = Document {
            expressions: vec![
                row("s", "(cos(u)cos(v), sin(u)cos(v), sin(v))"),
                row("c", "C=hsv(360u/(2pi), 1, 1)"),
            ],
            three_d: true,
            ..Document::default()
        };
        document.colors.insert("s".into(), "C".into());
        let scene = scene(&document, viewport(), SamplingOptions::default(), false).unwrap();
        for row in &scene.rows {
            assert!(row.result.error.is_none(), "{:?}", row.result.error);
        }
        let graph = scene.rows[0].graph.as_ref().unwrap();
        assert!(!graph.surface_triangles.is_empty());
        assert!(graph.surface_triangles.iter().all(|t| t.colors.is_some()));
    }

    #[test]
    fn relations_restricted_in_z_are_solids_and_surfaces() {
        for source in ["x^2+y^2<1 {-1<z<0}", "x^2+y^2=1 {-1<z<0}", "z=x {z<0}"] {
            let document = Document {
                expressions: vec![row("g", source)],
                three_d: true,
                ..Document::default()
            };
            let scene = scene(&document, viewport(), SamplingOptions::default(), false).unwrap();
            assert!(scene.rows[0].result.error.is_none(), "{source}: {:?}", scene.rows[0].result.error);
            let graph = scene.rows[0].graph.as_ref().unwrap();
            assert!(!graph.surface_triangles.is_empty(), "{source}");
            assert!(
                graph.surface_triangles.iter().flat_map(|t| t.vertices).all(|p| p.z <= 1e-6),
                "{source} leaves its restriction"
            );
        }
    }

    #[test]
    fn a_value_that_fails_without_x_is_an_error_not_a_function() {
        let heavy = "sum(sum(i j, j, 1, 1000), i, 1, 1000)";
        let document = Document {
            expressions: vec![row("h", &format!("[(1,2),({heavy},3)]"))],
            ..Document::default()
        };
        let scene = scene(&document, viewport(), SamplingOptions::default(), false).unwrap();
        for row in &scene.rows {
            assert!(row.result.error.as_deref().is_some_and(|e| e.contains("work limit")), "{:?}", row.result.error);
            assert!(row.graph.is_none());
        }
    }

    #[test]
    fn a_list_of_points_in_t_traces_one_curve_per_point() {
        for curve in ["f(t)+[(0,0),(3,0),(6,0)]", "f(t)+[(0,0),(3,0),(6,0)] for 0<=t<=1"] {
            let document = Document {
                expressions: vec![row("f", "f(t)=(cos(2pi t), sin(2pi t))"), row("g", curve)],
                ..Document::default()
            };
            let scene = scene(&document, viewport(), SamplingOptions::default(), false).unwrap();
            assert!(scene.rows[1].result.error.is_none(), "{curve}: {:?}", scene.rows[1].result.error);
            let graph = scene.rows[1].graph.as_ref().unwrap();
            let xs: Vec<f64> = graph.segments.iter().flatten().map(|p| p.x).collect();
            assert!(xs.iter().any(|x| *x < -0.5) && xs.iter().any(|x| *x > 6.5), "{curve}");
        }
    }

    #[test]
    fn typed_color_fields_translate_like_other_editor_input() {
        for field in [
            "C",
            "rgb(255*abs(sin(x)), 40, 200)",
            "rgb(12x+127, 0, 255)",
            "\\operatorname{rgb}\\left(x+10,y+10,0\\right)",
        ] {
            let mut document = Document {
                expressions: vec![row("g", "z=x+y")],
                three_d: true,
                ..Document::default()
            };
            if field == "C" {
                document.expressions.push(row("c", "C=rgb(x+10, y+10, 0)"));
            }
            document.colors.insert("g".into(), field.into());
            let scene = scene(&document, viewport(), SamplingOptions::default(), true).unwrap();
            assert!(
                scene.rows.iter().all(|r| r.result.error.is_none()),
                "{field}: {:?}",
                scene
                    .rows
                    .iter()
                    .map(|r| r.result.error.clone())
                    .collect::<Vec<_>>()
            );
            assert!(
                scene.rows[0]
                    .graph
                    .as_ref()
                    .unwrap()
                    .surface_triangles
                    .iter()
                    .all(|t| t.colors.is_some()),
                "{field}"
            );
        }
    }

    #[test]
    fn a_color_field_clamps_channels_that_leave_the_range() {
        let scene = painted(&[("g", "y=x")], "rgb(x*100, 0, 0)");
        assert!(scene.rows[0].result.error.is_none());
        let graph = scene.rows[0].graph.as_ref().unwrap();
        let colors = &graph.vertex_colors.as_ref().unwrap().segments[0];
        assert!(colors.iter().all(|c| (0.0..=1.0).contains(&c[0])));
        assert!(colors.iter().any(|c| c[0] == 0.0) && colors.iter().any(|c| c[0] == 1.0));
        let scene = painted(&[("g", "y=x")], "x");
        assert!(
            scene.rows[0]
                .result
                .error
                .as_deref()
                .unwrap()
                .contains("must return a color")
        );
    }

    #[test]
    fn parametric_rows_report_their_parameter_with_and_without_bounds() {
        let document = Document {
            expressions: vec![
                row("bare", "(cos(t),sin(t))"),
                row("bounded", "(cos(t),sin(t)) for 0<=t<=2*pi"),
                row("uvar", "(u,u^2) for -1<=u<=2"),
                row("plain", "y=x^2"),
            ],
            ..Document::default()
        };
        let scene = scene(&document, viewport(), SamplingOptions::default(), false).unwrap();
        let parameters: Vec<_> = scene.rows.iter().map(|r| r.parameter.as_deref()).collect();
        assert_eq!(parameters, [Some("t"), Some("t"), Some("u"), None]);
        assert!(scene.rows[1].result.error.is_none());
        let serialized = serde_json::to_value(&scene.rows[3]).unwrap();
        assert!(serialized.get("parameter").is_none());
    }

    #[test]
    fn prepared_scene_round_trip_preserves_dependencies_errors_and_randomness() {
        let document = Document {
            expressions: vec![
                row("a", "a=2"),
                row("f", "f(t)=a*t^2"),
                row("g", "y=f(x)"),
                row("bad", "y=sin(x"),
                row("r", "q=random()"),
            ],
            random_seed: 42,
            ..Document::default()
        };
        let direct = scene(&document, viewport(), SamplingOptions::default(), false).unwrap();
        let plan = prepare(&document, false).unwrap();
        let wire = serde_json::to_string(&plan).unwrap();
        let restored: PreparedScene = serde_json::from_str(&wire).unwrap();
        let sampled = sample(&restored, viewport(), SamplingOptions::default()).unwrap();
        assert_eq!(
            serde_json::to_value(direct).unwrap(),
            serde_json::to_value(sampled).unwrap()
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn native_contours_are_identical_with_one_or_multiple_threads() {
        let one = rayon::ThreadPoolBuilder::new()
            .num_threads(1)
            .build()
            .unwrap();
        let four = rayon::ThreadPoolBuilder::new()
            .num_threads(4)
            .build()
            .unwrap();
        let document = Document {
            expressions: vec![row("g", "sin(x)=cos(y)")],
            ..Document::default()
        };
        let plan = prepare(&document, false).unwrap();
        let serial = one
            .install(|| sample(&plan, viewport(), SamplingOptions::default()))
            .unwrap();
        let parallel = four
            .install(|| sample(&plan, viewport(), SamplingOptions::default()))
            .unwrap();
        assert_eq!(
            serde_json::to_value(serial).unwrap(),
            serde_json::to_value(parallel).unwrap()
        );
    }

    #[test]
    fn indefinite_integral_variables_are_local_binders() {
        for source in ["antiderivative(q^2,q)", "indefinite_integral(a*q,q)"] {
            let prepared = prepare(
                &Document {
                    expressions: vec![row("family", source)],
                    ..Document::default()
                },
                false,
            )
            .unwrap();
            if !source.contains("a*q") {
                assert!(prepared.rows[0].result.error.is_none(), "{source}");
            }
            let expected: Vec<String> = if source.contains("a*q") {
                vec!["a".into()]
            } else {
                vec![]
            };
            assert_eq!(prepared.rows[0].missing, expected, "{source}");
        }
    }

    #[test]
    fn plots_rows_and_reports_missing_sliders() {
        let document = Document {
            expressions: vec![row("1", "a=2"), row("2", "y=a x^2"), row("3", "y=b x")],
            ..Document::default()
        };
        let scene = scene(&document, viewport(), SamplingOptions::default(), false).unwrap();
        assert!(scene.rows[0].graph.is_none());
        assert!(!scene.rows[1].graph.as_ref().unwrap().segments.is_empty());
        assert_eq!(scene.rows[2].missing, vec!["b".to_string()]);
    }

    #[test]
    fn empty_sums_and_inactive_branches_remain_curves_of_their_free_axis() {
        for source in ["sum(x^n,n,1,a)", "if(a>0,x,0)", "product(x,n,1,a)"] {
            for a in [0, 1, 2] {
                let document = Document {
                    expressions: vec![row("a", &format!("a={a}")), row("g", source)],
                    ..Document::default()
                };
                let result =
                    scene(&document, viewport(), SamplingOptions::default(), false).unwrap();
                assert!(result.rows[1].result.error.is_none(), "{source}, a={a}");
                assert!(result.rows[1].result.value.is_none(), "{source}, a={a}");
                assert!(
                    !result.rows[1].graph.as_ref().unwrap().segments.is_empty(),
                    "{source}, a={a}"
                );
            }
        }
        // Local indices and bound function parameters are not free plot axes.
        let document = Document {
            expressions: vec![row("g", "sum(x,x,1,0)")],
            ..Document::default()
        };
        let result = scene(&document, viewport(), SamplingOptions::default(), false).unwrap();
        assert!(result.rows[0].graph.is_none());
    }

    #[test]
    fn one_bad_row_does_not_hide_others() {
        let document = Document {
            expressions: vec![row("1", "y=sin(x"), row("2", "x^2+y^2=4")],
            ..Document::default()
        };
        let scene = scene(&document, viewport(), SamplingOptions::default(), false).unwrap();
        assert!(scene.rows[0].result.error.is_some());
        assert!(!scene.rows[1].graph.as_ref().unwrap().contours.is_empty());
    }

    #[test]
    fn scene_sampling_aborts_instead_of_returning_partial_rows() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let document = Document {
            expressions: vec![row("1", "y=x^2")],
            ..Document::default()
        };
        let prepared = prepare(&document, false).unwrap();
        let checks = AtomicUsize::new(0);
        let check = || {
            if checks.fetch_add(1, Ordering::Relaxed) < 2 {
                Ok(())
            } else {
                Err("cancelled".into())
            }
        };
        assert_eq!(
            sample_with_cancel(&prepared, viewport(), SamplingOptions::default(), &check)
                .unwrap_err(),
            "cancelled",
        );
        assert_eq!(
            sample(&prepared, viewport(), SamplingOptions::default())
                .unwrap()
                .rows
                .len(),
            1
        );
    }

    #[test]
    fn translates_latex_rows() {
        let document = Document {
            expressions: vec![row("1", "y=\\frac{1}{2}ax"), row("2", "\\sqrt[")],
            ..Document::default()
        };
        let scene = scene(&document, viewport(), SamplingOptions::default(), true).unwrap();
        assert_eq!(scene.rows[0].missing, vec!["a".to_string()]);
        assert!(scene.rows[1].result.error.is_some());
    }

    #[test]
    fn latex_scene_supports_uppercase_and_unicode_greek_identifiers() {
        let document = Document {
            expressions: vec![
                row("g", "\\Gamma=2"),
                row("y", "y=\\Gamma x"),
                row("u", "Ω=3"),
                row("z", "z=Ωx"),
            ],
            ..Document::default()
        };
        let scene = scene(&document, viewport(), SamplingOptions::default(), true).unwrap();
        assert!(
            scene.rows.iter().all(|row| row.result.error.is_none()),
            "{:?}",
            scene
                .rows
                .iter()
                .map(|row| row.result.error.clone())
                .collect::<Vec<_>>()
        );
        assert_eq!(scene.rows[1].missing, Vec::<String>::new());
        assert_eq!(scene.rows[3].missing, Vec::<String>::new());
    }

    #[test]
    fn latex_editor_domain_and_graph_only_commands_reach_scene_sampler() {
        let document = Document {
            expressions: vec![
                row(
                    "param",
                    "\\left(\\operatorname{cos}\\left(t\\right),\\operatorname{sin}\\left(t\\right)\\right)\\,for\\,0\\le t\\le 2\\cdot pi",
                ),
                row("anti", "\\int x\\,dx"),
                row("speed", "s=\\operatorname{speed_at}((t^2,3t),t,2)"),
                row("slope", "\\operatorname{slopefield}(x+y)"),
                row("grad", "\\operatorname{gradient}(x^2+y^2)"),
                row("vector", "\\operatorname{vectorfield}(y,-x)"),
                row(
                    "curve3d",
                    "(\\operatorname{cos}(t),\\operatorname{sin}(t),t)\\,for\\,0\\le t\\le 2\\cdot pi",
                ),
            ],
            ..Document::default()
        };
        let scene = scene(
            &document,
            viewport(),
            SamplingOptions {
                samples: 40,
                contour_resolution: 12,
                ..SamplingOptions::default()
            },
            true,
        )
        .unwrap();
        assert!(
            scene.rows.iter().all(|row| row.result.error.is_none()),
            "{:?}",
            scene
                .rows
                .iter()
                .map(|row| row.result.error.clone())
                .collect::<Vec<_>>()
        );
        assert!(!scene.rows[0].graph.as_ref().unwrap().segments.is_empty());
        assert_eq!(scene.rows[1].graph.as_ref().unwrap().segments.len(), 5);
        assert!(
            !scene.rows[1]
                .graph
                .as_ref()
                .unwrap()
                .field_segments
                .is_empty()
        );
        assert_eq!(
            scene.rows[2].result.value,
            Some(crate::expression::Value::Number(5.0))
        );
        assert!(
            scene.rows[3..6].iter().all(|row| !row
                .graph
                .as_ref()
                .unwrap()
                .field_segments
                .is_empty())
        );
        assert!(
            !scene.rows[6]
                .graph
                .as_ref()
                .unwrap()
                .space_segments
                .is_empty()
        );
    }

    #[test]
    fn angle_bracket_vectors_plot_from_editor_latex() {
        let document = Document {
            expressions: vec![
                row("a", "a=1"),
                row("b", "b=2"),
                row("v", "<a,b>"),
                row("w", "<3,-4>"),
            ],
            ..Document::default()
        };
        let scene = scene(&document, viewport(), SamplingOptions::default(), true).unwrap();
        for row in &scene.rows[2..4] {
            assert!(row.result.error.is_none(), "{:?}", row.result.error);
        }
        let v = &scene.rows[2].graph.as_ref().unwrap().connected_paths[0].points;
        assert_eq!((v[1].x, v[1].y), (1.0, 2.0));
        let w = &scene.rows[3].graph.as_ref().unwrap().connected_paths[0].points;
        assert_eq!((w[1].x, w[1].y), (3.0, -4.0));
    }

    #[test]
    fn plots_lists_of_geometry_and_transformed_shapes() {
        let document = Document {
            expressions: vec![
                row("1", "P=polygon((0,0),(4,0),(4,3))"),
                row("2", "segments(P)"),
                row("3", "circle((0,0),[1,2,3])"),
                row("4", "rotate(P,(0,0),90)"),
                row("5", "translate(segments(P),(1,1))"),
            ],
            ..Document::default()
        };
        let scene = scene(&document, viewport(), SamplingOptions::default(), false).unwrap();
        for row in &scene.rows {
            assert!(
                row.result.error.is_none(),
                "{}: {:?}",
                row.result.id,
                row.result.error
            );
        }
        let graph = |i: usize| scene.rows[i].graph.as_ref().unwrap();
        assert_eq!(graph(1).segments.len() + graph(1).connected_paths.len(), 3);
        assert!(graph(2).segments.len() + graph(2).connected_paths.len() >= 3);
        assert_eq!(graph(3).polygons.len(), 1);
        assert_eq!(graph(4).segments.len() + graph(4).connected_paths.len(), 3);
    }

    #[test]
    fn bindings_are_not_relations_and_bare_results_are_not_graphed() {
        let document = Document {
            expressions: vec![
                row("1", "a+b for a=[1,2],b=[10,20]"),
                row("2", "m/n with m=10,n=2"),
                row("3", "[1,3,...,11]"),
            ],
            ..Document::default()
        };
        let scene = scene(&document, viewport(), SamplingOptions::default(), false).unwrap();
        for row in &scene.rows {
            assert!(
                row.result.error.is_none(),
                "{}: {:?}",
                row.result.id,
                row.result.error
            );
        }
        assert!(
            matches!(scene.rows[0].result.value, Some(Value::List(ref items)) if items.len() == 4)
        );
        assert_eq!(scene.rows[1].result.value, Some(Value::Number(5.0)));
        assert!(
            scene.rows[1]
                .graph
                .as_ref()
                .is_none_or(|g| g.segments.is_empty())
        );
    }

    #[test]
    fn graph_size_variables_and_three_d_coordinates_reach_the_scene() {
        let document = Document {
            expressions: vec![
                row("1", "width/height"),
                row("2", "rho=2"),
                row("3", "rho=3"),
            ],
            variables: std::collections::HashMap::from([
                ("width".into(), Value::Number(800.0)),
                ("height".into(), Value::Number(400.0)),
            ]),
            three_d: true,
            ..Document::default()
        };
        let scene = scene(&document, viewport(), SamplingOptions::default(), false).unwrap();
        assert_eq!(scene.rows[0].result.value, Some(Value::Number(2.0)));
        // In 3D, rho is a coordinate: two spheres, not a duplicate variable definition.
        for row in &scene.rows[1..] {
            assert!(row.result.error.is_none(), "{:?}", row.result.error);
            assert!(!row.graph.as_ref().unwrap().surface_triangles.is_empty());
        }
    }

    fn complex(rows: &[(&str, &str)], complex_mode: bool) -> Scene {
        let document = Document {
            expressions: rows.iter().map(|(id, source)| row(id, source)).collect(),
            complex_mode,
            ..Document::default()
        };
        let options = SamplingOptions {
            prefer_implicit_shader: true,
            ..SamplingOptions::default()
        };
        scene(&document, viewport(), options, false).unwrap()
    }

    #[test]
    fn complex_mode_draws_provably_real_graphs_as_real_mode_does() {
        for source in ["sin(x)+sin(y)=sin(x*y)", "x^2+y^2=4", "sqrt(x^2+y^2)=2+sin(3*atan2(y,x))"] {
            let real = complex(&[("g", source)], false);
            let complex = complex(&[("g", source)], true);
            let (real, complex) = (real.rows[0].graph.as_ref().unwrap(), complex.rows[0].graph.as_ref().unwrap());
            assert!(complex.implicit_shader.is_some(), "{source} lost the GPU path");
            assert_eq!(real.implicit_shader.is_some(), complex.implicit_shader.is_some(), "{source}");
            assert_eq!(real.contours, complex.contours, "{source}");
        }
        // A square root of a negative is imaginary in complex mode, so these stay on the complex path.
        for source in ["y=sqrt(x)", "y=ln(x)"] {
            let real = complex(&[("g", source)], false);
            let complex = complex(&[("g", source)], true);
            assert_ne!(
                real.rows[0].graph.as_ref().unwrap().segments,
                complex.rows[0].graph.as_ref().unwrap().segments,
                "{source}"
            );
        }
    }

    #[test]
    fn negative_bases_take_principal_powers_in_complex_mode() {
        // imag(...) turns complex mode on, and (-1)^x is e^(iπx): its parts are sin(πx)
        // and cos(πx) at every x, not only where x is a fraction with an odd denominator.
        for (source, part) in [
            ("y=imag((-1)^x)", f64::sin as fn(f64) -> f64),
            ("y=real((-1)^x)", f64::cos),
        ] {
            let scene = complex(&[("g", source)], false);
            let graph = scene.rows[0].graph.as_ref().unwrap();
            let points: Vec<_> = graph.segments.iter().flatten().collect();
            assert!(points.len() > 100, "{source}: {} points", points.len());
            for p in points {
                let expected = part(std::f64::consts::PI * p.x);
                assert!(
                    (p.y - expected).abs() < 1e-9,
                    "{source} at {}: {} vs {expected}",
                    p.x,
                    p.y
                );
            }
        }
        // A graph built from a non-integer power of a possibly negative base is not
        // provably real, so it leaves the real fast path; integer powers keep it.
        let real = complex(&[("g", "x^2+y^3=4")], true);
        assert!(
            real.rows[0]
                .graph
                .as_ref()
                .unwrap()
                .implicit_shader
                .is_some()
        );
        let root = complex(&[("g", "y=x^(1/3)")], true);
        assert!(
            root.rows[0]
                .graph
                .as_ref()
                .unwrap()
                .segments
                .iter()
                .flatten()
                .all(|p| p.x >= -1e-12)
        );
        let root = complex(&[("g", "y=x^(1/3)")], false);
        assert!(
            root.rows[0]
                .graph
                .as_ref()
                .unwrap()
                .segments
                .iter()
                .flatten()
                .any(|p| p.x < -1.0)
        );
    }

    #[test]
    fn a_function_of_a_complex_argument_is_a_function_of_its_real_and_imaginary_parts() {
        let rows = [
            ("f", "f(z)=z^2+1"),
            ("u", "u(a,b)=real(f(a+b*i))"),
            ("v", "v(a,b)=imag(f(a+b*i))"),
            ("c", "u(1,2)"),
        ];
        // Written before or after the definition, u(x,y)=0 is an equation in the plane.
        for equation_first in [false, true] {
            let mut ordered: Vec<_> = rows.to_vec();
            if equation_first {
                ordered.insert(0, ("g", "u(x,y)=0"));
            } else {
                ordered.push(("g", "u(x,y)=0"));
            }
            ordered.push(("h", "v(x,y)=0"));
            let scene = complex(&ordered, false);
            for row in &scene.rows {
                assert!(row.result.error.is_none(), "{}: {:?}", row.result.id, row.result.error);
            }
            let by_id = |id: &str| scene.rows.iter().find(|row| row.result.id == id).unwrap();
            assert_eq!(by_id("c").result.value, Some(Value::Number(-2.0)));
            // Re((x+iy)^2+1) = x^2-y^2+1: a hyperbola with two branches; Im = 2xy: the two axes.
            assert_eq!(by_id("g").graph.as_ref().unwrap().contours.len(), 2);
            assert!(!by_id("h").graph.as_ref().unwrap().contours.is_empty());
        }
        // When both rows use plot coordinates, which one defines f stays ambiguous.
        let scene = complex(&[("a", "f(x)=x^2"), ("b", "f(x)=2")], false);
        assert!(scene.rows[1].result.error.is_some());
    }

    #[test]
    fn a_definition_through_real_and_imaginary_parts_is_a_function_of_a_complex_variable() {
        let by_id = |scene: &Scene, id: &str| {
            scene.rows.iter().find(|row| row.result.id == id).unwrap().clone()
        };
        // Every spelling of the head, with complex mode switched on by the head itself.
        for head in ["f(a+b*i)", "f(a + b i)", "f(a+i*b)", "f(b*i+a)"] {
            let scene = complex(&[("f", &format!("{head}=a^2-b^2")), ("c", "f(3+4*i)")], false);
            assert_eq!(by_id(&scene, "f").result.error, None, "{head}");
            assert!(by_id(&scene, "f").complex_function, "{head}");
            assert!(by_id(&scene, "f").missing.is_empty(), "{head}");
            assert_eq!(by_id(&scene, "c").result.value, Some(Value::Number(-7.0)), "{head}");
        }
        // Plot coordinates as the parts still define f when nothing else does...
        let scene = complex(&[("f", "f(x+y*i)=x^2+y^2"), ("c", "f(1+i)")], false);
        assert_eq!(by_id(&scene, "c").result.value, Some(Value::Number(2.0)));
        // ...and make an equation in the plane when another row defines f, in either order:
        // Re(z)^2-Im(z)^2=1 is the hyperbola x^2-y^2=1, two branches.
        for equation_first in [false, true] {
            let mut rows = vec![("f", "f(a+b*i)=a^2-b^2")];
            rows.insert(usize::from(!equation_first), ("g", "f(x+yi)=1"));
            let scene = complex(&rows, false);
            assert_eq!(by_id(&scene, "g").result.error, None);
            assert_eq!(by_id(&scene, "g").graph.as_ref().unwrap().contours.len(), 2);
            assert!(!by_id(&scene, "g").complex_function);
            assert!(by_id(&scene, "g").missing.is_empty());
        }
        // With i defined by the document, a+bi is not a complex number.
        let scene = complex(&[("i", "i=2"), ("f", "f(a+b*i)=a^2+b^2")], false);
        assert!(by_id(&scene, "f").result.error.is_some());
    }

    #[test]
    fn complex_argument_diagnostics_respect_bindings_and_disabled_rows() {
        let mut disabled = row("i", "i=2");
        disabled.disabled = true;
        let prepared = prepare(&Document {
            expressions: vec![
                disabled,
                row("f", "f(a+bi)=a(c+b)"),
                row("g", "g(a+b**i)=a+b"),
                row("h", "h(a*b+i)=a+b"),
                row("j", "j(a+bi)=total([a+n*b for n=[1,2]])"),
                row("value", "j(3+4i)"),
                row("bad", "p(a+bi)=a+"),
            ],
            ..Document::default()
        }, false).unwrap();
        let rows = &prepared.rows;
        assert!(rows[1].complex_function);
        assert_eq!(rows[1].missing, ["c"]);
        assert!(!rows[2].complex_function && !rows[3].complex_function);
        assert!(rows[4].complex_function && rows[4].missing.is_empty());
        assert_eq!(rows[5].result.value, Some(Value::Number(18.0)));
        assert!(rows[6].result.error.is_some());
        assert!(rows[6].missing.is_empty());
    }

    #[test]
    fn complex_height_uses_the_bound_coordinates_and_ignores_duplicate_definitions() {
        let document = Document {
            expressions: vec![
                row("f", "f(a+zi)=a-2z"),
                row("duplicate", "f(a+bi)=a+b"),
                row("value", "f(3+4i)"),
            ],
            three_d: true,
            ..Document::default()
        };
        let prepared = prepare(&document, false).unwrap();
        assert!(matches!(prepared.graphs.as_slice(), [GraphExpression {
            kind: GraphKind::HeightSurface3d { .. }, ..
        }]));
        let scene = sample(&prepared, viewport(), SamplingOptions::default()).unwrap();
        let rows = &scene.rows;
        assert!(rows[1].result.error.is_some());
        assert!(rows[1].graph.is_none());
        assert_eq!(rows[2].result.value, Some(Value::Number(-5.0)));
        let triangles = &rows[0].graph.as_ref().unwrap().surface_triangles;
        assert!(!triangles.is_empty());
        for vertex in triangles.iter().flat_map(|triangle| &triangle.vertices) {
            assert!((vertex.z - (vertex.x - 2.0 * vertex.y)).abs() < 1e-9, "{vertex:?}");
        }
    }

    #[test]
    fn a_definition_through_real_and_imaginary_parts_is_a_surface_over_the_plane() {
        let definition = row("f", "f(a+b*i)=a^2-b^2");
        // Like f(a,b)=…, in the plane it is only a definition: not a curve along the real axis.
        let flat = complex(&[("f", "f(a+b*i)=a^2-b^2")], false);
        assert_eq!(flat.rows[0].result.error, None);
        assert!(flat.rows[0].graph.is_none());
        // In 3D the point a+bi of the plane is at height f(a+bi): z = x^2-y^2.
        let document = Document {
            expressions: vec![definition],
            three_d: true,
            ..Document::default()
        };
        let scene = scene(&document, viewport(), SamplingOptions::default(), false).unwrap();
        let triangles = &scene.rows[0].graph.as_ref().unwrap().surface_triangles;
        assert!(!triangles.is_empty());
        for vertex in triangles.iter().flat_map(|triangle| &triangle.vertices) {
            assert!((vertex.z - (vertex.x * vertex.x - vertex.y * vertex.y)).abs() < 1e-9, "{vertex:?}");
        }
    }

    fn collected(text: &str) -> Vec<String> {
        let mut found = Vec::new();
        words(text, |w| found.push(w.to_string()));
        found
    }

    #[test]
    fn words_include_identifiers_that_follow_a_number() {
        for (text, name) in [
            ("2a", "a"),
            ("0.5a x", "a"),
            ("3x2", "x2"),
            ("hsv(360u,1,1)", "u"),
            ("2e3x", "x"),
            ("2ex", "ex"),
            ("1.5e3k+1", "k"),
            ("12_n", "_n"),
        ] {
            assert!(collected(text).iter().any(|w| w == name), "{text}: {:?}", collected(text));
        }
        assert!(!collected("a b").iter().any(|w| w == "ab"));
    }

    #[test]
    fn fingerprints_follow_names_written_after_a_number() {
        let graph = |expression: &str| GraphExpression {
            id: "g".into(),
            kind: GraphKind::Function { expression: expression.into() },
            visible: true,
        };
        for (source, field) in [("0.5a x", None), ("2e1a", None), ("x", Some("hsv(360a,1,1)"))] {
            let print = |a: f64| {
                let mut context = crate::expression::Context::default();
                context.variables.insert("a".into(), Value::Number(a));
                let colors = field
                    .map(|f| std::collections::HashMap::from([("g".to_string(), f.to_string())]))
                    .unwrap_or_default();
                fingerprints(&[graph(source)], &colors, &context)["g"].clone()
            };
            assert_ne!(print(1.), print(2.), "{source} {field:?}");
            assert_eq!(print(1.), print(1.));
        }
    }

    #[test]
    fn a_delta_keeps_the_sign_of_zero() {
        let plan = |value: f64| {
            let mut document = Document {
                expressions: vec![row("a", "a=1"), row("c", "c=a")],
                ..Document::default()
            };
            document.variables.insert("z".into(), Value::Number(value));
            let mut plan = prepare(&document, false).unwrap();
            plan.context.variables.insert("z".into(), Value::Number(value));
            plan.graphs.push(GraphExpression {
                id: "p".into(),
                kind: GraphKind::Parametric {
                    x_expression: "t".into(),
                    y_expression: "0".into(),
                    parameter: "t".into(),
                    start: value,
                    end: 1.,
                },
                visible: true,
            });
            plan
        };
        let (zero, negative) = (plan(0.), plan(-0.));
        let delta = negative.delta_from(&zero).unwrap();
        assert_eq!(delta.graphs.len(), 1);
        assert!(delta.variables.contains_key("z"));
        let mut rebuilt = zero.clone();
        rebuilt.apply_delta(delta).unwrap();
        assert!(matches!(rebuilt.context.variables["z"], Value::Number(z) if z.is_sign_negative()));
        // Equal plans make an empty delta.
        let same = plan(0.).delta_from(&zero).unwrap();
        assert!(same.graphs.is_empty() && same.variables.is_empty());
    }
}
