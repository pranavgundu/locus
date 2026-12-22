//! Table columns, `Document::tables`: a cell with an error empties itself, never its column.

use locus_core::{
    document::Document,
    expression::Value,
    scene::{SceneRow, prepare},
};

fn rows(latex: bool, tables: &[&str], expressions: &[(&str, &str)]) -> Vec<SceneRow> {
    let document: Document = serde_json::from_value(serde_json::json!({
        "expressions": expressions.iter().map(|(id, source)| serde_json::json!({"id": id, "source": source})).collect::<Vec<_>>(),
        "tables": tables,
    }))
    .unwrap();
    prepare(&document, latex).unwrap().rows
}

fn row<'a>(rows: &'a [SceneRow], id: &str) -> &'a SceneRow {
    rows.iter().find(|row| row.result.id == id).unwrap()
}

fn numbers(row: &SceneRow) -> Vec<Option<f64>> {
    let Some(Value::List(items)) = &row.result.value else {
        panic!("{:?} is not a list", row.result);
    };
    items
        .iter()
        .map(|item| match item {
            Value::Number(n) => Some(*n),
            _ => None,
        })
        .collect()
}

#[test]
fn a_bad_cell_empties_itself_only() {
    // Unknown names, a lone sign, characters the parser refuses and LaTeX the translator refuses.
    for bad in ["n/a", "abc", "+", "-", "\\$5", "\\frac{1}", "\\nosuchthing"] {
        let y = format!("y_{{1}}=\\left[\\left(4\\right),\\left({bad}\\right),\\left(6\\right)\\right]");
        let rows = rows(true, &["y"], &[("y", &y)]);
        let y = row(&rows, "y");
        assert_eq!(y.result.error, None, "{bad}");
        assert_eq!(numbers(y), [Some(4.0), None, Some(6.0)], "{bad}");
        assert_eq!(y.cells.iter().map(|c| c.index).collect::<Vec<_>>(), [1], "{bad}");
        assert!(!y.cells[0].error.contains("at byte"), "{bad}");
    }
}

#[test]
fn good_cells_keep_functions_with_commas_and_other_columns() {
    let rows = rows(
        true,
        &["x", "y"],
        &[
            ("y", "y_{1}=\\left[\\left(\\sqrt[3]{8}\\right),\\left(x_{1}\\left[1\\right]\\right),\\left(q\\right)\\right]"),
            ("x", "x_{1}=\\left[\\left(5\\right),\\left(-\\right),\\left(7\\right)\\right]"),
        ],
    );
    assert_eq!(numbers(row(&rows, "x")), [Some(5.0), None, Some(7.0)]);
    let y = row(&rows, "y");
    assert_eq!(numbers(y), [Some(2.0), Some(5.0), None]);
    assert_eq!(y.cells.len(), 1);
    assert_eq!(y.cells[0].index, 2);
}

#[test]
fn a_fit_leaves_out_the_row_of_a_bad_cell() {
    let rows = rows(
        false,
        &["x", "y"],
        &[
            ("x", "x_1=[(1),(2),(3),(4)]"),
            ("y", "y_1=[(3),(n/a),(7),(9)]"),
            ("fit", "y_1~m*x_1+b"),
        ],
    );
    let fit = row(&rows, "fit").result.regression.as_ref().unwrap();
    assert_eq!(fit.sample_count, 3);
    assert_eq!(fit.parameters.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["b", "m"]);
    assert!((fit.parameters[1].value - 2.0).abs() < 1e-9);
}

#[test]
fn a_fit_never_finds_a_name_whose_definition_failed() {
    for y in ["y_1=[1,n/a,3]", "y_1=[1,2", "y_1=y_1"] {
        let rows = rows(false, &[], &[("x", "x_1=[1,2,3]"), ("y", y), ("fit", "y_1~m*x_1+b")]);
        let fit = &row(&rows, "fit").result;
        assert!(fit.regression.is_none(), "{y}");
        assert!(fit.error.as_ref().unwrap().contains("'y_1'"), "{y}: {:?}", fit.error);
    }
    // LaTeX that cannot be read at all, and data that is not there.
    for y in ["y_{1}=\\left[1,\\nosuchthing\\right]", "a=1"] {
        let rows = rows(
            true,
            &[],
            &[("x", "x_{1}=\\left[1,2,3\\right]"), ("y", y), ("fit", "y_{1}\\sim mx_{1}+b")],
        );
        let fit = &row(&rows, "fit").result;
        assert!(fit.regression.is_none(), "{y}");
        assert!(fit.error.as_ref().unwrap().contains("'y_1'"), "{y}: {:?}", fit.error);
    }
}

#[test]
fn a_fit_may_read_a_name_that_waited_for_an_earlier_fit() {
    let rows = rows(
        false,
        &[],
        &[
            ("x", "x_1=[1,2,3]"),
            ("y", "y_1=[2,4,6]"),
            ("double", "d=2*m"),
            ("first", "y_1~m*x_1"),
            ("second", "y_1~d*x_1+c"),
        ],
    );
    let second = row(&rows, "second").result.regression.as_ref().unwrap();
    assert_eq!(second.parameters.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["c"]);
}
