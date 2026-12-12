use locus_core::api::execute_json;
use serde_json::{Value, json};
fn call(request: Value) -> Value {
    serde_json::from_str(&execute_json(&request.to_string()).unwrap()).unwrap()
}
#[test]
fn document_context_drives_graph() {
    let document = call(json!({"operation":"document","document":{"expressions":[
        {"id":"parameter","source":"a=3"},{"id":"function","source":"f(t)=a*t"},{"id":"value","source":"f(2)"}
    ]}}));
    assert_eq!(document["rows"][2]["value"]["value"], 6.);
    let graph = call(
        json!({"operation":"graph","context":document["context"],"viewport":{"x_min":-2.,"x_max":2.,"y_min":-10.,"y_max":10.},"options":{"samples":5,"discontinuity_threshold":8.,"contour_resolution":8},"expressions":[{"id":"g","kind":{"type":"function","expression":"f(x)"}}]}),
    );
    let points = graph[0]["segments"][0].as_array().unwrap();
    assert_eq!(points.len(), 5);
    for p in points {
        assert!((p["y"].as_f64().unwrap() - 3. * p["x"].as_f64().unwrap()).abs() < 1e-9);
    }
}
#[test]
fn table_pairs_feed_regression() {
    let pairs = call(
        json!({"operation":"table_pairs","table":{"columns":[{"name":"x","values":[0,1,null,2]},{"name":"y","values":[1,3,100,5]}]},"x":"x","y":"y"}),
    );
    let rows = pairs.as_array().unwrap();
    let result = call(
        json!({"operation":"regression","model":"linear","x":rows.iter().map(|p|p[0].clone()).collect::<Vec<_>>(),"y":rows.iter().map(|p|p[1].clone()).collect::<Vec<_>>()}),
    );
    assert!((result["r_squared"].as_f64().unwrap() - 1.).abs() < 1e-10);
    assert!((result["coefficients"][1].as_f64().unwrap() - 2.).abs() < 1e-10);
}
#[test]
fn errors_cross_protocol_without_panics() {
    for request in [
        json!({"operation":"evaluate","source":"sqrt(1,2)"}),
        json!({"operation":"integrate","expression":"1/x","interval":{"start":-1,"end":1},"tolerance":1e-8}),
        json!({"operation":"matrix","matrix":[[1,2],[2,4]],"action":{"type":"inverse"}}),
        json!({"operation":"histogram","values":[1,2],"bins":0}),
        json!({"operation":"distribution","distribution":{"normal":{"mean":0,"std_dev":1}},"function":"inverse_cdf","value":1}),
    ] {
        assert!(execute_json(&request.to_string()).is_err(), "{request}");
    }
}
#[test]
fn simultaneous_actions_do_not_partially_apply() {
    let result = call(
        json!({"operation":"actions","state":{"a":{"type":"number","value":1},"b":{"type":"number","value":2}},"actions":[{"variable":"a","expression":"b"},{"variable":"b","expression":"a"}]}),
    );
    assert_eq!(result["a"]["value"], 2.);
    assert_eq!(result["b"]["value"], 1.);
}

#[test]
fn nested_function_parameters_do_not_shadow_global_coefficients() {
    let result = call(json!({"operation":"document","document":{"expressions":[
        {"id":"a","source":"a=2"},
        {"id":"g","source":"g(x)=a*x"},
        {"id":"f","source":"f(a)=g(a)"},
        {"id":"value","source":"f(3)"},
        {"id":"substituted","source":"f(3) with a=4"}
    ]}}));
    assert_eq!(result["rows"][3]["value"]["value"], 6.);
    assert_eq!(result["rows"][4]["value"]["value"], 12.);
}

#[test]
fn table_columns_keep_alignment_and_missing_cells_in_expressions() {
    let table = call(json!({"operation":"table_import","source":"1,4\n,5\n3,6"}))[0].clone();
    let result = call(json!({"operation":"state_validate","state":{
        "version":1,"viewport":{"x_min":-10,"x_max":10,"y_min":-10,"y_max":10},
        "tables":{"data":table},"document":{"expressions":[{"id":"mean","source":"mean(c_1)"}]}
    }}));
    assert_eq!(
        result["tables"]["data"]["columns"][0]["values"],
        json!([1.0, null, 3.0])
    );

    let state: locus_core::session::CalculatorState = serde_json::from_value(result).unwrap();
    let context = state.context().unwrap();
    let points = locus_core::expression::evaluate("(c_1,c_2)", &context).unwrap();
    use locus_core::expression::Value;
    assert_eq!(
        points,
        Value::List(vec![
            Value::Point(1., 4.),
            Value::Undefined,
            Value::Point(3., 6.)
        ])
    );
    assert_eq!(
        locus_core::expression::evaluate("mean(c_1)", &context).unwrap(),
        Value::Number(2.)
    );
}

#[test]
fn source_regression_and_improper_integrals_cross_json_boundary() {
    let result = call(json!({"operation":"regression_source","request":{
        "source":"y~m*x+b", "context":{"variables":{
            "x":{"type":"list","value":[{"type":"number","value":0},{"type":"undefined"},{"type":"number","value":1},{"type":"number","value":2}]},
            "y":{"type":"list","value":[{"type":"number","value":1},{"type":"number","value":100},{"type":"number","value":3},{"type":"number","value":5}]}
        }}
    }}));
    assert_eq!(result["row_indices"], json!([1, 3, 4]));
    assert!(result["predictions"][1].is_null());
    assert!(
        (result["context"]["variables"]["m"]["value"]
            .as_f64()
            .unwrap()
            - 2.)
            .abs()
            < 1e-6
    );
    let integral = call(
        json!({"operation":"integrate_advanced","expression":"a*exp(-t)","variable":"t",
            "bounds":[{"kind":"finite","value":0},{"kind":"positive_infinity"}],
            "context":{"variables":{"a":{"type":"number","value":2}}}
        }),
    );
    assert!((integral["value"].as_f64().unwrap() - 2.).abs() < 1e-8);
    assert_eq!(integral["converged"], true);
    assert!(
        execute_json(
            &json!({"operation":"integrate_advanced","expression":"x","variable":"x",
                "bounds":[{"kind":"negative_infinity"},{"kind":"positive_infinity"}]
            })
            .to_string()
        )
        .is_err()
    );
}

#[test]
fn source_log_regression_diagnostics_use_the_documented_scales() {
    let result = call(json!({"operation":"regression_source","request":{
        "source":"y~exp(a+b*x)","log_mode":true,"context":{"variables":{
            "x":{"type":"list","value":[{"type":"number","value":0},{"type":"number","value":1},{"type":"number","value":2},{"type":"number","value":3}]},
            "y":{"type":"list","value":[{"type":"number","value":1},{"type":"number","value":3},{"type":"number","value":8},{"type":"number","value":20}]}
        }}
    }}));
    let y = [1_f64, 3., 8., 20.];
    let mean_log = y.iter().map(|n| n.ln()).sum::<f64>() / 4.;
    let total_log = y.iter().map(|n| (n.ln() - mean_log).powi(2)).sum::<f64>();
    let mut sse = 0.;
    let mut log_sse = 0.;
    for (i, actual) in y.iter().enumerate() {
        let prediction = result["predictions"][i].as_f64().unwrap();
        sse += (actual - prediction).powi(2);
        log_sse += (actual.ln() - prediction.ln()).powi(2);
    }
    assert!((result["sum_squared_residuals"].as_f64().unwrap() - sse).abs() < 1e-8);
    assert!((result["r_squared"].as_f64().unwrap() - (1. - log_sse / total_log)).abs() < 1e-8);
}
