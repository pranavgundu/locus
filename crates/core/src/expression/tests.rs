use super::*;

#[test]
fn numeric_regressions() {
    let eval = |s: &str| evaluate(s, &Context::default()).unwrap();
    assert_eq!(eval("lcm(0,0)"), Value::Number(0.0));
    assert!(evaluate("gcd(18446744073709551616,2)", &Context::default()).is_err());
    assert!(matches!(eval("gamma(-2)"), Value::Undefined));
    match eval("gamma(171)") {
        Value::Number(v) => assert!((v / 7.257415615307999e306 - 1.0).abs() < 1e-12),
        v => panic!("{v:?}"),
    }
    assert_eq!(eval("round(1e300,25)"), Value::Number(1e300));
    assert_eq!(eval("coth(800)"), Value::Number(1.0));
    assert!(matches!(eval("sech(711)"), Value::Number(v) if v > 0.0));
    assert!(matches!(eval("csch(711)"), Value::Number(v) if v > 0.0));
    assert!(matches!(eval("acoth(1e20)"), Value::Number(v) if (v/1e-20-1.0).abs() < 1e-12));
    assert!(matches!(eval("acsch(1e-310)"), Value::Number(v) if (v-714.494).abs() < 0.01));
    assert!(matches!(eval("asech(1e-310)"), Value::Number(v) if (v-714.494).abs() < 0.01));
    assert_eq!(eval("nCr(200,2)"), Value::Number(19900.0));
    assert_eq!(eval("nPr(200,2)"), Value::Number(39800.0));
    assert_eq!(eval("nCr(1e20,1)"), Value::Number(1e20));
    assert_eq!(eval("sum([1e16,1,-1e16])"), Value::Number(1.0));
    assert_eq!(eval("mean([1e308,1e308])"), Value::Number(1e308));
    assert_eq!(eval("mean([2,4,4,7,9])"), Value::Number(5.2));
    assert!(
        matches!(eval("stdev([1e155,-1e155])"), Value::Number(v) if (v/1.414213562373095e155-1.0).abs() < 1e-14)
    );
    assert_eq!(
        eval("midpoint((1e308,1e308),(1e308,1e308))"),
        Value::Point(1e308, 1e308)
    );
    assert_eq!(
        eval("dot((1e308,1e308,1e308),(1,1,-1))"),
        Value::Number(1e308)
    );
    assert_eq!(
        eval("cross((1e200,1e200,0),(1e200,1e200,0))"),
        Value::Point3(0.0, 0.0, 0.0)
    );
    assert_eq!(
        eval("dot((1e308,1e308,1e-300),(1e308,-1e308,1))"),
        Value::Number(1e-300)
    );
    assert!(matches!(
        eval("cross((1e308,1e-50,0),(1e308,0,0))"),
        Value::Point3(0.0, 0.0, z) if (z / -1e258 - 1.0).abs() < 2.0 * f64::EPSILON
    ));
    let complex = Context {
        complex_mode: true,
        ..Context::default()
    };
    match evaluate("sqrt(-1e308+1e308i)", &complex).unwrap() {
        Value::Complex(re, im) => {
            assert!(re.is_finite() && im.is_finite());
            assert!((re / 4.5509e153 - 1.0).abs() < 0.001);
        }
        v => panic!("{v:?}"),
    }
    assert!(evaluate("2..3", &Context::default()).is_err());
    assert!(evaluate("2.3.4", &Context::default()).is_err());
    assert!(evaluate("2...3", &Context::default()).is_err()); // ellipsis remains a distinct token
}
#[test]
fn precedence_implicit_multiplication_and_factorial() {
    assert_eq!(
        evaluate_number("2x + 3!", &HashMap::from([("x".into(), 4.0)])).unwrap(),
        14.0
    );
    assert_eq!(evaluate_number("-2^2", &HashMap::new()).unwrap(), -4.0);
    // π and τ before parentheses multiply, as in Desmos: they are never functions.
    let pi = std::f64::consts::PI;
    assert_eq!(evaluate_number("pi(3-1)", &HashMap::new()).unwrap(), 2.0 * pi);
    assert_eq!(evaluate_number("2π(x)", &HashMap::from([("x".into(), 3.0)])).unwrap(), 6.0 * pi);
    assert_eq!(evaluate_number("tau(2)", &HashMap::new()).unwrap(), 4.0 * pi);
}
#[test]
fn lists_broadcast_and_index() {
    assert_eq!(
        evaluate("[1,2,3] * 2", &Context::default()).unwrap(),
        Value::List(vec![
            Value::Number(2.0),
            Value::Number(4.0),
            Value::Number(6.0)
        ])
    );
    assert_eq!(
        evaluate("([1,2,3],[4,5])", &Context::default()).unwrap(),
        Value::List(vec![Value::Point(1.0, 4.0), Value::Point(2.0, 5.0)])
    );
    assert_eq!(
        evaluate("[4,5][1]", &Context::default()).unwrap(),
        Value::Number(4.0)
    );
    assert_eq!(
        evaluate("[1,2,3]+[4]", &Context::default()).unwrap(),
        Value::List(vec![Value::Number(5.0)])
    );
    assert_eq!(
        evaluate("sort([10,20,30],[3,1])", &Context::default()).unwrap(),
        Value::List(vec![Value::Number(20.0), Value::Number(10.0)])
    );
    assert_eq!(
        evaluate("[10,20,30,40][1,3]", &Context::default()).unwrap(),
        Value::List(vec![Value::Number(10.0), Value::Number(30.0)])
    );
    assert_eq!(
        evaluate("[10,20,30,40][2...3]", &Context::default()).unwrap(),
        Value::List(vec![Value::Number(20.0), Value::Number(30.0)])
    );
    assert_eq!(
        evaluate("[10,20,30,40][3...]", &Context::default()).unwrap(),
        Value::List(vec![Value::Number(30.0), Value::Number(40.0)])
    );
}

#[test]
fn matrix_semicolon_indexing_selects_rows_and_columns() {
    let context = Context::default();
    assert_eq!(
        evaluate("matrix([[1,2,3],[4,5,6]])[2;3]", &context).unwrap(),
        Value::Number(6.0)
    );
    assert_eq!(
        evaluate("matrix([[1,2,3],[4,5,6]])[1,2;3,1]", &context).unwrap(),
        Value::Matrix(crate::matrix::Matrix::new(vec![vec![3.0, 1.0], vec![6.0, 4.0]]).unwrap())
    );
    assert_eq!(
        evaluate("matrix([[1,2,3],[4,5,6]])[2;]", &context).unwrap(),
        Value::Matrix(crate::matrix::Matrix::new(vec![vec![4.0, 5.0, 6.0]]).unwrap())
    );
    assert_eq!(
        evaluate("matrix([[1,2,3],[4,5,6]])[;3]", &context).unwrap(),
        Value::Matrix(crate::matrix::Matrix::new(vec![vec![3.0], vec![6.0]]).unwrap())
    );
    assert_eq!(
        evaluate("rows(matrix([[1,2],[3,4]]))", &context).unwrap(),
        Value::List(vec![
            Value::Matrix(crate::matrix::Matrix::new(vec![vec![1.0, 2.0]]).unwrap()),
            Value::Matrix(crate::matrix::Matrix::new(vec![vec![3.0, 4.0]]).unwrap()),
        ])
    );
    assert_eq!(
        evaluate("columns(matrix([[1,2],[3,4]]))", &context).unwrap(),
        Value::List(vec![
            Value::Matrix(crate::matrix::Matrix::new(vec![vec![1.0], vec![3.0]]).unwrap()),
            Value::Matrix(crate::matrix::Matrix::new(vec![vec![2.0], vec![4.0]]).unwrap()),
        ])
    );
}

#[test]
fn matrix_elementwise_diagonal_and_eigen_functions_work() {
    let context = Context::default();
    assert_eq!(
        evaluate("sin(matrix([[0,0],[0,0]]))", &context).unwrap(),
        Value::Matrix(crate::matrix::Matrix::new(vec![vec![0., 0.], vec![0., 0.]]).unwrap())
    );
    assert_eq!(
        evaluate("diag([2,3])", &context).unwrap(),
        Value::Matrix(crate::matrix::Matrix::new(vec![vec![2., 0.], vec![0., 3.]]).unwrap())
    );
    assert_eq!(
        evaluate("diag(matrix([[2,1],[1,2]]))", &context).unwrap(),
        Value::List(vec![Value::Number(2.), Value::Number(2.)])
    );
    assert_eq!(
        evaluate("adjugate(matrix([[2,1],[1,2]]))", &context).unwrap(),
        Value::Matrix(crate::matrix::Matrix::new(vec![vec![2., -1.], vec![-1., 2.]]).unwrap())
    );
    assert_eq!(
        evaluate("eigenvalues(matrix([[2,1],[1,2]]))", &context).unwrap(),
        Value::List(vec![Value::Number(1.), Value::Number(3.)])
    );
    assert_eq!(
        evaluate("eigenvalues(matrix([[0,-1],[1,0]]))", &context).unwrap(),
        Value::List(vec![Value::Complex(0., -1.), Value::Complex(0., 1.)])
    );
    assert_eq!(
        evaluate("eigenvalues(matrix([[1,2,3],[0,4,5],[0,0,6]]))", &context).unwrap(),
        Value::List(vec![
            Value::Number(1.),
            Value::Number(4.),
            Value::Number(6.)
        ])
    );
    assert!(
        matches!(evaluate("eigenvectors(matrix([[0,-1],[1,0]]))", &context).unwrap(), Value::List(ref vectors) if vectors.len()==2)
    );
    assert!(
        matches!(evaluate("eigenvectors_general([[0,-1],[1,0]])", &context).unwrap(), Value::List(ref vectors) if vectors.len()==2 && vectors.iter().all(|v|matches!(v, Value::List(c) if c.len()==2 && c.iter().all(|z|matches!(z,Value::Complex(_,_)|Value::Number(_))))) && vectors.iter().any(|v|matches!(v, Value::List(c) if c.iter().any(|z|matches!(z,Value::Complex(_, im) if im.abs()>0.5)))))
    );
    assert_eq!(
        evaluate("det(adj(matrix([[2,1],[1,2]])))", &context).unwrap(),
        Value::Number(3.)
    );
    assert_eq!(
        evaluate("ref([[1,2],[2,4]])", &context).unwrap(),
        Value::Matrix(crate::matrix::Matrix::new(vec![vec![2., 4.], vec![0., 0.]]).unwrap())
    );
    assert_eq!(
        evaluate("rank(ref(matrix([[1,2],[2,4]])))", &context).unwrap(),
        Value::Number(1.)
    );
}

#[test]
fn multivariate_normal_uses_mean_and_covariance_for_density() {
    let context = Context::default();
    let distribution = "normaldist([0,0],matrix([[1,0],[0,1]]))";
    let pdf = evaluate(&format!("{distribution}.pdf([0,0])"), &context)
        .unwrap()
        .as_number()
        .unwrap();
    assert!((pdf - 1.0 / (2.0 * std::f64::consts::PI)).abs() < 1e-12);
    let sample = evaluate(&format!("{distribution}.sample(3)"), &context).unwrap();
    assert!(
        matches!(sample, Value::List(ref points) if points.len() == 3 && points.iter().all(|p| matches!(p, Value::List(v) if v.len() == 2)))
    );
    assert!(
        matches!(evaluate(&format!("{distribution}.sample(1)"), &context).unwrap(), Value::List(ref points) if points.len()==1)
    );
    assert!(evaluate(&format!("{distribution}.sample(40000)"), &context).is_err());
    assert_eq!(
        evaluate(&format!("{distribution}.mean"), &context).unwrap(),
        Value::List(vec![Value::Number(0.), Value::Number(0.)])
    );
    assert!(evaluate("normaldist([0,0],matrix([[1,2],[0,1]]))", &context).is_err());
    assert!(evaluate("normaldist([0,0],matrix([[1,0],[0,0]]))", &context).is_err());
    assert!(
        evaluate(
            "normaldist([0,0],matrix([[1e-20,1e-20],[0,1e-20]]))",
            &context
        )
        .is_err()
    );
    let tiny = evaluate("normaldist([0],matrix([[1e-300]])).pdf([0])", &context)
        .unwrap()
        .as_number()
        .unwrap();
    assert!((tiny / 3.989_422_804e149 - 1.0).abs() < 1e-9);
    let huge = evaluate("normaldist([0],matrix([[1e300]])).pdf([0])", &context)
        .unwrap()
        .as_number()
        .unwrap();
    assert!((huge / 3.989_422_804e-151 - 1.0).abs() < 1e-9);
}

#[test]
fn lists_can_exceed_ten_thousand_items_and_matrices_support_101_by_101() {
    let context = Context::default();
    let Value::List(items) = evaluate("range(1,10001)", &context).unwrap() else {
        panic!()
    };
    assert_eq!(items.len(), 10_001);
    let Value::Matrix(m) = evaluate("identity(101)", &context).unwrap() else {
        panic!()
    };
    assert_eq!((m.rows(), m.cols()), (101, 101));
    assert_eq!(m.rank(1e-10).unwrap(), 101);
    assert!(evaluate("range(1,65537)", &context).is_err());
}

#[test]
fn speed_uses_the_norm_of_a_vector_valued_derivative() {
    assert_eq!(
        evaluate("speed_at((t^2,3t),t,2)", &Context::default()).unwrap(),
        Value::Number(5.0)
    );
    assert_eq!(
        evaluate("speed([t^2,3t],t,2)", &Context::default()).unwrap(),
        Value::Number(5.0)
    );
}

#[test]
fn scalar_builtins_broadcast_over_any_list_argument() {
    let colors = evaluate("hsv([0,120,240],1,1)", &Context::default()).unwrap();
    let Value::List(colors) = colors else {
        panic!("color channels should broadcast to a list")
    };
    assert_eq!(colors.len(), 3);
    assert!(colors.iter().all(|value| matches!(value, Value::Color(_))));

    let hues = evaluate("hsv(0,[0,1],1)", &Context::default()).unwrap();
    let Value::List(hues) = hues else {
        panic!("a list in any color channel should broadcast")
    };
    assert_eq!(hues.len(), 2);
    assert_eq!(
        evaluate("log([10,100],10)", &Context::default()).unwrap(),
        Value::List(vec![Value::Number(1.0), Value::Number(2.0)])
    );
    assert_eq!(
        evaluate("round([1.24,1.26],[1,1])", &Context::default()).unwrap(),
        Value::List(vec![Value::Number(1.2), Value::Number(1.3)])
    );
    assert_eq!(
        evaluate("sin([])", &Context::default()).unwrap(),
        Value::List(vec![])
    );
    assert_eq!(
        evaluate("tone([],440)", &Context::default()).unwrap(),
        Value::List(vec![])
    );
    assert_eq!(
        evaluate("(-8)^(1/3)", &Context::default()).unwrap(),
        Value::Number(-2.0)
    );
    assert_eq!(
        evaluate("pow(-8,1/3)", &Context::default()).unwrap(),
        Value::Number(-2.0)
    );
    assert_eq!(
        evaluate("(-32)^(2/5)", &Context::default()).unwrap(),
        Value::Number(4.0)
    );
    assert_eq!(
        evaluate("(-8)^(-1/3)", &Context::default()).unwrap(),
        Value::Number(-0.5)
    );
    assert_eq!(
        evaluate("(-1)^1000001", &Context::default()).unwrap(),
        Value::Number(-1.0)
    );
    assert!(evaluate("(-8)^(1/2)", &Context::default()).is_err());
    assert!(evaluate("(-2)^pi", &Context::default()).is_err());
    assert!(evaluate("1e999", &Context::default()).is_err());
    // ∞ is a value; a literal too large for a float is a typo, not ∞.
    let infinite_context = Context {
        variables: crate::expression::Variables::from([("x".into(), Value::Number(f64::INFINITY))]),
        ..Context::default()
    };
    assert_eq!(
        evaluate("x", &infinite_context),
        Ok(Value::Number(f64::INFINITY))
    );
}

#[test]
fn point3_vector_and_geometry_expression_operations() {
    let context = Context::default();
    assert_eq!(evaluate("(1,2,3).z", &context).unwrap(), Value::Number(3.0));
    assert_eq!(
        evaluate("-(1,2,3)", &context).unwrap(),
        Value::Point3(-1.0, -2.0, -3.0)
    );
    assert_eq!(
        evaluate("-[(1,2),(3,4)]", &context).unwrap(),
        Value::List(vec![Value::Point(-1.0, -2.0), Value::Point(-3.0, -4.0),])
    );
    assert_eq!(
        evaluate("-vector((1,2),(3,4))", &context).unwrap(),
        Value::Vector {
            start: Box::new(Value::Point(0.0, 0.0)),
            end: Box::new(Value::Point(-2.0, -2.0)),
        }
    );
    assert_eq!(
        evaluate("abs((3,4,12))", &context).unwrap(),
        Value::Number(13.0)
    );
    assert_eq!(
        evaluate("(1,2,3)·(4,5,6)", &context).unwrap(),
        Value::Number(32.0)
    );
    assert_eq!(
        evaluate("(1,2,3)×(0,1,0)", &context).unwrap(),
        Value::Point3(-3.0, 0.0, 1.0)
    );
    assert_eq!(
        evaluate("cross((1,2,3),(0,1,0))", &context).unwrap(),
        Value::Point3(-3.0, 0.0, 1.0)
    );
    let vector = evaluate("vector((0,0,0),(3,4,0))", &context).unwrap();
    assert_eq!(
        evaluate("length(vector((0,0,0),(3,4,0)))", &context).unwrap(),
        Value::Number(5.0)
    );
    assert_eq!(
        project(vector.clone(), "start").unwrap(),
        Value::Point3(0.0, 0.0, 0.0)
    );
    assert_eq!(
        project(vector, "end").unwrap(),
        Value::Point3(3.0, 4.0, 0.0)
    );
    assert_eq!(
        evaluate("area(circle((0,0),2))", &context).unwrap(),
        Value::Number(4.0 * std::f64::consts::PI)
    );
    assert_eq!(
        evaluate("perimeter(polygon([(0,0),(4,0),(0,3)]))", &context).unwrap(),
        Value::Number(12.0)
    );
    assert_eq!(
        evaluate("area(triangle((0,0,0),(1,0,0),(0,1,0)))", &context).unwrap(),
        Value::Number(0.5)
    );
    assert_eq!(
        evaluate("radius(sphere((1,2,3),4))", &context).unwrap(),
        Value::Number(4.0)
    );
    let Value::Line(line) = evaluate("segment((0,0),(3,4))", &context).unwrap() else {
        panic!("segment should return a line geometry value")
    };
    assert_eq!(line.extent, crate::geometry::LineExtent::Segment);
    let Value::Arc(arc) = evaluate("arc((1,0),(0,1),(-1,0))", &context).unwrap() else {
        panic!("arc should return an arc geometry value")
    };
    assert!((arc.radius - 1.0).abs() < 1e-12);
    assert!((arc.end_angle - arc.start_angle - std::f64::consts::PI).abs() < 1e-12);
    assert!(evaluate("arc((0,0),(1,1),(2,2))", &context).is_err());
    assert_eq!(
        evaluate("perimeter(arc((1,0),(0,1),(-1,0)))", &context).unwrap(),
        Value::Number(std::f64::consts::PI)
    );
    let degrees = Context {
        angle_mode: AngleMode::Degrees,
        ..Context::default()
    };
    let angle = evaluate("angle((1,0),(0,0),(0,1))", &degrees).unwrap();
    assert_eq!(angle.as_number().unwrap(), 90.0);
    assert_eq!(
        evaluate("angle((1,0),(0,0),(0,1))+10", &degrees).unwrap(),
        Value::Number(100.0)
    );
    assert_eq!(
        evaluate("glider(segment((0,0),(4,0)),.25)", &context).unwrap(),
        Value::Point(1.0, 0.0)
    );
    let Value::List(crossings) = evaluate(
        "intersections(line((0,0),(1,1)),line((0,1),(1,0)))",
        &context,
    )
    .unwrap() else {
        panic!("expected a list of intersections");
    };
    let [Value::Point(x, y)] = crossings.as_slice() else {
        panic!("expected one 2D intersection");
    };
    assert!((x - 0.5).abs() < 1e-12 && (y - 0.5).abs() < 1e-12);
}

#[test]
fn matrix_generalization_uses_public_evaluate_entrypoint() {
    let value = evaluate("i+j for i=[1,2,3];j=[1,2,3,4,5]", &Context::default()).unwrap();
    let Value::Matrix(matrix) = value else {
        panic!("matrix semicolon generalization should return a matrix")
    };
    assert_eq!((matrix.rows(), matrix.cols()), (3, 5));
    assert_eq!(matrix.data()[2][4], 8.0);
}
#[test]
fn infinity_is_a_value() {
    let c = Context::default();
    assert_eq!(evaluate("infinity", &c).unwrap(), Value::Number(f64::INFINITY));
    assert_eq!(evaluate("-infinity", &c).unwrap(), Value::Number(f64::NEG_INFINITY));
    assert_eq!(evaluate("1/infinity", &c).unwrap(), Value::Number(0.0));
    let Value::Number(a) = evaluate("arctan(infinity)", &c).unwrap() else {
        panic!()
    };
    assert!((a - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
    assert_eq!(evaluate("infinity>5", &c).unwrap(), Value::Bool(true));
    // A row of ∞ must not fail the whole scene's JSON response.
    let scene = crate::api::execute_json(
        r#"{"operation":"scene","latex":true,"document":{"expressions":[{"id":"a","source":"\\infty"},{"id":"b","source":"y=x"}]},"viewport":{"x_min":-1,"x_max":1,"y_min":-1,"y_max":1}}"#,
    );
    assert!(scene.is_ok(), "{scene:?}");
}
#[test]
fn desmos_repeat_and_restriction_products() {
    let c = Context::default();
    assert_eq!(
        evaluate("repeat(1,3)", &c).unwrap(),
        Value::List(vec![Value::Number(1.0); 3])
    );
    let Value::List(twice) = evaluate("repeat([1,2],2)", &c).unwrap() else {
        panic!()
    };
    assert_eq!(twice.len(), 4);
    assert_eq!(evaluate("2{x>0} with x=1", &c).unwrap(), Value::Number(2.0));
    assert_eq!(
        evaluate("x^(2{x>0}) with x=3", &c).unwrap(),
        Value::Number(9.0)
    );
}
#[test]
fn comprehension_over_several_bindings_is_one_flat_list() {
    let Value::List(points) =
        evaluate("[(a,b) for a=[1...5],b=[1...5]]", &Context::default()).unwrap()
    else {
        panic!("expected a list");
    };
    assert_eq!(points.len(), 25);
    assert!(points.iter().all(|p| matches!(p, Value::Point(..))));
    let Value::List(single) = evaluate("[n^2 for n=[1,2,3]]", &Context::default()).unwrap() else {
        panic!("expected a list");
    };
    assert_eq!(single.len(), 3);
}
#[test]
fn piecewise_and_functions() {
    assert_eq!(
        evaluate_number("{x < 0: -x, x}", &HashMap::from([("x".into(), -3.0)])).unwrap(),
        3.0
    );
    assert_eq!(evaluate_number("sin(pi/2)", &HashMap::new()).unwrap(), 1.0);
}
#[test]
fn errors_are_explicit() {
    assert!(evaluate("unknown + 1", &Context::default()).is_err());
    assert!(evaluate("sin(1,2)", &Context::default()).is_err());
}
#[test]
fn domain_failures_are_undefined_like_desmos() {
    let c = Context::default();
    for source in ["1/0", "0/0", "sqrt(-1)", "ln(-1)", "{1<0: 5}"] {
        assert_eq!(evaluate(source, &c).unwrap(), Value::Undefined, "{source}");
    }
    // A one-sided limit is a value: ln x → −∞ as x → 0⁺, and ln has no left side.
    assert_eq!(evaluate("ln(0)", &c).unwrap(), Value::Number(f64::NEG_INFINITY));
    let n = Value::Number;
    assert_eq!(
        evaluate("[1/0, 2, sqrt(-1)]", &c).unwrap(),
        Value::List(vec![Value::Undefined, n(2.0), Value::Undefined])
    );
    assert_eq!(
        evaluate("1/[0,2]", &c).unwrap(),
        Value::List(vec![Value::Undefined, n(0.5)])
    );
    assert_eq!(
        evaluate("ln([0,1])", &c).unwrap(),
        Value::List(vec![n(f64::NEG_INFINITY), n(0.0)])
    );
}
#[test]
fn desmos_notation_and_list_idioms() {
    let c = Context::default();
    let n = |source: &str| evaluate(source, &c).unwrap().as_number().unwrap();
    let close = |source: &str, expected: f64| {
        let value = n(source);
        assert!(
            (value - expected).abs() < 1e-12,
            "{source} = {value}, expected {expected}"
        );
    };
    close("sin^{-1}(0.5)", std::f64::consts::FRAC_PI_6);
    close("sin⁻¹(0.5)", std::f64::consts::FRAC_PI_6);
    close("sin^2(pi/6)", 0.25);
    close("cos²(0)", 1.0);
    close("log_2(8)", 3.0);
    close("log_{10}(1000)", 3.0);
    close("sin(30°)", 0.5);
    close("arcsinh(sinh(2))", 2.0);
    close("mean(1,2,3)", 2.0);
    close("[1,5,3].max", 5.0);
    close("[1,5,3].length", 3.0);
    close("segment((0,0),(3,4)).length", 5.0);
    close("det([[1,2],[3,4]])", -2.0);
    close("[[1,2],[3,4]][2;1]", 3.0);
    close("arg(-2)", std::f64::consts::PI);
    close("erf(0.5)", 0.520_499_877_813_046_5);
    close("cdf(normaldist(0,1),-1,1)", 0.682_689_492_137_085_9);
    let degrees = Context {
        angle_mode: AngleMode::Degrees,
        ..Context::default()
    };
    assert!((evaluate("sin(30°)", &degrees).unwrap().as_number().unwrap() - 0.5).abs() < 1e-12);
    let list = |source: &str| evaluate(source, &c).unwrap();
    let nums = |xs: &[f64]| Value::List(xs.iter().copied().map(Value::Number).collect());
    assert_eq!(list("[5,6,7,8][[5,6,7,8]>6]"), nums(&[7.0, 8.0]));
    assert_eq!(list("join([1,2],3,[4])"), nums(&[1.0, 2.0, 3.0, 4.0]));
    assert_eq!(
        list("{[1,2,3,4]>2: [1,2,3,4], 0}"),
        nums(&[0.0, 0.0, 3.0, 4.0])
    );
    assert_eq!(list("[3,1,2].sort"), nums(&[1.0, 2.0, 3.0]));
    assert_eq!(list("normaldist().cdf([0])"), nums(&[0.5]));
    assert_eq!(
        list("[[1,2],[3,4]]^T"),
        Value::Matrix(crate::matrix::Matrix::new(vec![vec![1.0, 3.0], vec![2.0, 4.0]]).unwrap())
    );
}
#[test]
fn angle_modes_ranges_and_comprehensions() {
    let degrees = Context {
        angle_mode: AngleMode::Degrees,
        ..Context::default()
    };
    assert!((evaluate("sin(90)", &degrees).unwrap().as_number().unwrap() - 1.0).abs() < 1e-12);
    assert_eq!(
        evaluate("[x^2 for x in range(1,4)]", &Context::default()).unwrap(),
        Value::List(vec![
            Value::Number(1.0),
            Value::Number(4.0),
            Value::Number(9.0),
            Value::Number(16.0)
        ])
    );
    assert_eq!(
        evaluate("[1,2,3]+[4,5,6]", &Context::default()).unwrap(),
        Value::List(vec![
            Value::Number(5.0),
            Value::Number(7.0),
            Value::Number(9.0)
        ])
    );
    assert_eq!(
        evaluate("[1,2]+[1]", &Context::default()).unwrap(),
        Value::List(vec![Value::Number(2.0)])
    );
}
#[test]
fn custom_function_and_domain_errors() {
    let context = Context {
        functions: crate::expression::SharedMap::from([(
            "f".into(),
            FunctionDef {
                parameters: vec!["x".into()],
                body: "x^2+1".into(),
            },
        )]),
        ..Context::default()
    };
    assert_eq!(evaluate("f(3)", &context).unwrap(), Value::Number(10.0));
    assert_eq!(
        evaluate("sqrt(-1)", &Context::default()).unwrap(),
        Value::Undefined
    );
    assert!(evaluate("f(f(2))", &context).is_ok());
    assert_eq!(
        evaluate("if(true, 7, 1/0)", &Context::default()).unwrap(),
        Value::Number(7.0)
    );
    assert_eq!(
        evaluate("sin(π/2)", &Context::default()).unwrap(),
        Value::Number(1.0)
    );
}

#[test]
fn builtin_registry_covers_complex_projections() {
    for name in BUILTIN_NAMES {
        assert!(is_builtin_function(name), "{name} is missing from registry");
        if !matches!(
            *name,
            "if" | "restrict" | "derivative" | "integral" | "integrate"
        ) && !curves::is_operation(name)
        {
            let mut candidates = (0..=5)
                .map(|n| vec![Value::Number(1.0); n])
                .collect::<Vec<_>>();
            candidates.push(vec![Value::Complex(1.0, 2.0)]);
            let errors = candidates
                .into_iter()
                .map(|args| {
                    builtin(
                        name,
                        args,
                        AngleMode::Radians,
                        true,
                        &mut crate::statistics::SeededRng::new(0),
                    )
                    .err()
                    .unwrap_or_default()
                })
                .collect::<Vec<_>>();
            assert!(
                errors
                    .iter()
                    .any(|error| !error.contains("unknown function")),
                "registered builtin {name} has no evaluator case: {errors:?}"
            );
        }
    }
    for name in ["arg", "real", "imag", "conj"] {
        assert!(is_builtin_function(name), "{name} is missing from registry");
    }
    assert_eq!(
        evaluate(
            "real(2+3i)",
            &Context {
                complex_mode: true,
                ..Context::default()
            }
        )
        .unwrap(),
        Value::Number(2.0)
    );
}

#[test]
fn function_parameters_do_not_leak_into_callee_globals() {
    let context = Context {
        variables: crate::expression::Variables::from([("a".into(), Value::Number(2.0))]),
        functions: crate::expression::SharedMap::from([
            (
                "g".into(),
                FunctionDef {
                    parameters: vec!["x".into()],
                    body: "a*x".into(),
                },
            ),
            (
                "f".into(),
                FunctionDef {
                    parameters: vec!["a".into()],
                    body: "g(a)".into(),
                },
            ),
        ]),
        ..Context::default()
    };
    assert_eq!(evaluate("f(3)", &context).unwrap(), Value::Number(6.0));
    assert_eq!(
        evaluate("f(3) with a=4", &context).unwrap(),
        Value::Number(12.0)
    );
}

#[test]
fn symbolic_differentiation_api_round_trips() {
    let context = Context {
        variables: crate::expression::Variables::from([("x".into(), Value::Number(3.0))]),
        ..Context::default()
    };
    let derivative = differentiate("x^3+2x", "x", 1, &context).unwrap();
    assert_eq!(
        evaluate(&derivative, &context).unwrap(),
        Value::Number(29.0)
    );
    assert!(
        differentiate("x", "x", 7, &context)
            .unwrap_err()
            .contains("limited")
    );
    let functions = Context {
        variables: crate::expression::Variables::from([("x".into(), Value::Number(3.0))]),
        functions: crate::expression::SharedMap::from([(
            "f".into(),
            FunctionDef {
                parameters: vec!["t".into()],
                body: "t^2".into(),
            },
        )]),
        ..Context::default()
    };
    let Value::Number(slope) = evaluate("f'(x)", &functions).unwrap() else {
        panic!("prime notation derivative should evaluate numerically");
    };
    assert!((slope - 6.0).abs() < 1e-6);
}

#[test]
fn prime_and_leibniz_derivatives_are_symbolic_and_accept_numeric_points() {
    let context = Context {
        functions: crate::expression::SharedMap::from([(
            "f".into(),
            FunctionDef {
                parameters: vec!["x".into()],
                body: "x^3".into(),
            },
        )]),
        variables: crate::expression::Variables::from([("x".into(), Value::Number(2.0))]),
        ..Context::default()
    };
    assert_eq!(evaluate("f'(2)", &context).unwrap(), Value::Number(12.0));
    assert_eq!(evaluate("f''(2)", &context).unwrap(), Value::Number(12.0));
    assert_eq!(evaluate("f'(x)", &context).unwrap(), Value::Number(12.0));
    assert_eq!(
        evaluate("d/dx (x^3)", &context).unwrap(),
        Value::Number(12.0)
    );
    let trig = Context {
        variables: crate::expression::Variables::from([("y".into(), Value::Number(0.0))]),
        ..Context::default()
    };
    assert_eq!(evaluate("d/dy (sin y)", &trig).unwrap(), Value::Number(1.0));
    assert_eq!(evaluate("|x-5|", &context).unwrap(), Value::Number(3.0));
}

#[test]
fn advanced_complex_number_theory_is_wired() {
    let context = Context {
        complex_mode: true,
        ..Context::default()
    };
    assert_eq!(
        evaluate("floor(1.8+2.1i)", &context).unwrap(),
        Value::Complex(1.0, 2.0)
    );
    assert_eq!(
        evaluate("round(1.24+2.26i,1)", &context).unwrap(),
        Value::Complex(1.2, 2.3)
    );
    assert!(matches!(
        evaluate("(1+2i)%(2+i)", &context).unwrap(),
        Value::Complex(_, _)
    ));
    assert!(matches!(
        evaluate("gcd(5+0i,3+i)", &context).unwrap(),
        Value::Complex(_, _)
    ));
    assert_eq!(
        evaluate("1+0i < 3+0i", &context).unwrap(),
        Value::Bool(true)
    );
}
#[test]
fn latex_points_chained_comparisons_and_calculus() {
    let vars = HashMap::from([("x".to_string(), Value::Number(3.0))]);
    let context = Context {
        variables: vars.into(),
        ..Context::default()
    };
    assert_eq!(
        evaluate("\\frac{1}{2}+\\sqrt{9}", &Context::default()).unwrap(),
        Value::Number(3.5)
    );
    assert_eq!(
        evaluate("(3,4).y", &Context::default()).unwrap(),
        Value::Number(4.0)
    );
    assert_eq!(evaluate("0<x<4", &context).unwrap(), Value::Bool(true));
    assert_eq!(
        evaluate("sum(x^2,x,1,3)", &Context::default()).unwrap(),
        Value::Number(14.0)
    );
    assert_eq!(
        evaluate("product(x,x,1,4)", &Context::default()).unwrap(),
        Value::Number(24.0)
    );
    assert!(
        (evaluate("derivative(x^2,x)", &context)
            .unwrap()
            .as_number()
            .unwrap()
            - 6.0)
            .abs()
            < 1e-5
    );
    assert!(
        (evaluate("integral(x^2,x,0,1)", &Context::default())
            .unwrap()
            .as_number()
            .unwrap()
            - 1.0 / 3.0)
            .abs()
            < 1e-8
    );
    assert!(compile("\\unsupported{1}").is_err());
}
#[test]
fn exponent_right_associativity_and_malformed_input() {
    assert_eq!(
        evaluate("2^-2^2", &Context::default()).unwrap(),
        Value::Number(0.0625)
    );
    assert_eq!(
        evaluate("2^3^2", &Context::default()).unwrap(),
        Value::Number(512.0)
    );
    for invalid in ["", "1+", "(1+2", "[1,]", "1<2<", "\\frac{1}{"] {
        assert!(
            compile(invalid).is_err(),
            "accepted malformed expression {invalid:?}"
        );
    }
}
#[test]
fn chained_comparisons_cover_both_bounds() {
    for (x, expected) in [(-1.0, false), (0.5, true), (2.0, false)] {
        let context = Context {
            variables: crate::expression::Variables::from([("x".into(), Value::Number(x))]),
            ..Context::default()
        };
        assert_eq!(evaluate("0<x<1", &context).unwrap(), Value::Bool(expected));
    }
}
#[test]
fn calculus_and_aggregate_boundaries() {
    assert_eq!(
        evaluate("sum(x,x,3,1,-1)", &Context::default()).unwrap(),
        Value::Number(6.0)
    );
    assert_eq!(
        evaluate("product(x,x,1,1)", &Context::default()).unwrap(),
        Value::Number(1.0)
    );
    assert_eq!(
        evaluate("sum([1,2,3])", &Context::default()).unwrap(),
        Value::Number(6.0)
    );
    assert_eq!(
        evaluate("sum(n,n,1.2,3.9)", &Context::default()).unwrap(),
        Value::Number(5.0)
    );
    assert_eq!(
        evaluate("product(n,n,3.9,1.2)", &Context::default()).unwrap(),
        Value::Number(1.0)
    );
    let at_zero = Context {
        variables: crate::expression::Variables::from([("x".into(), Value::Number(0.0))]),
        ..Context::default()
    };
    assert_eq!(
        evaluate("derivative(abs(x),x)", &at_zero).unwrap(),
        Value::Undefined
    );
    assert_eq!(
        evaluate("integral(2,x,2,0)", &Context::default()).unwrap(),
        Value::Number(-4.0)
    );
    match evaluate("integral((t,t^2),t,0,1)", &Context::default()).unwrap() {
        Value::Point(x, y) => {
            assert!((x - 0.5).abs() < 1e-12);
            assert!((y - 1.0 / 3.0).abs() < 1e-12);
        }
        other => panic!("{other:?}"),
    }
    match evaluate("integral([t,t^2,1],t,0,1)", &Context::default()).unwrap() {
        Value::List(v) => {
            assert!((v[0].as_number().unwrap() - 0.5).abs() < 1e-12);
            assert!((v[1].as_number().unwrap() - 1.0 / 3.0).abs() < 1e-12);
            assert!((v[2].as_number().unwrap() - 1.0).abs() < 1e-12);
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(
        evaluate("sum(x,x,1,10001)", &Context::default()).unwrap(),
        Value::Number(50_015_001.0)
    );
    assert!(evaluate("sum(x,x,1,65537)", &Context::default()).is_err());
}
#[test]
fn nested_latex_and_point_coordinates() {
    assert_eq!(
        evaluate("\\frac{\\frac{1}{2}}{\\frac{3}{4}}", &Context::default()).unwrap(),
        Value::Number(2.0 / 3.0)
    );
    assert_eq!(
        evaluate("\\sqrt{3^{2}+4^{2}}", &Context::default()).unwrap(),
        Value::Number(5.0)
    );
    assert_eq!(
        evaluate("(3,4).x", &Context::default()).unwrap(),
        Value::Number(3.0)
    );
    assert_eq!(
        evaluate("\\left(3,4\\right).y", &Context::default()).unwrap(),
        Value::Number(4.0)
    );
}
#[test]
fn lazy_branches_and_recursive_work_limits() {
    assert_eq!(
        evaluate("if(false,1/0,7)", &Context::default()).unwrap(),
        Value::Number(7.0)
    );
    let context = Context {
        variables: crate::expression::Variables::from([("x".into(), Value::Number(0.0))]),
        ..Context::default()
    };
    assert_eq!(
        evaluate("{x>0:1/0, 5}", &context).unwrap(),
        Value::Number(5.0)
    );
    let recursive = Context {
        functions: crate::expression::SharedMap::from([(
            "countdown".into(),
            FunctionDef {
                parameters: vec!["n".into()],
                body: "if(n<=0,0,countdown(n-1)+1)".into(),
            },
        )]),
        ..Context::default()
    };
    assert_eq!(
        evaluate("countdown(1000)", &recursive).unwrap(),
        Value::Number(1000.0)
    );
    assert!(
        evaluate("countdown(10001)", &recursive)
            .unwrap_err()
            .contains("term limit")
    );
}

#[test]
fn recursive_cache_ignores_unused_large_globals_and_function_bodies_parse_latex() {
    let recursive = Context {
        variables: crate::expression::Variables::from([(
            "unused".into(),
            Value::List((0..10_000).map(|x| Value::Number(x as f64)).collect()),
        )]),
        functions: crate::expression::SharedMap::from([(
            "countdown".into(),
            FunctionDef {
                parameters: vec!["n".into()],
                body: "if(n<=0,0,countdown(n-1)+1)".into(),
            },
        )]),
        ..Context::default()
    };
    assert_eq!(
        evaluate("countdown(1000)", &recursive).unwrap(),
        Value::Number(1000.0)
    );
    let late_base = Context {
        functions: crate::expression::SharedMap::from([(
            "late".into(),
            FunctionDef {
                parameters: vec!["n".into()],
                body: "if(n==100,0,late(n-1)+1)".into(),
            },
        )]),
        ..Context::default()
    };
    assert_eq!(
        evaluate("late(1000)", &late_base).unwrap(),
        Value::Number(900.0)
    );
    let latex_function = Context {
        functions: crate::expression::SharedMap::from([(
            "half".into(),
            FunctionDef {
                parameters: vec!["t".into()],
                body: r"\frac{t}{2}".into(),
            },
        )]),
        ..Context::default()
    };
    assert_eq!(
        evaluate("half(8)", &latex_function).unwrap(),
        Value::Number(4.0)
    );
}
#[test]
fn malformed_latex_and_comprehension_growth_are_bounded() {
    for invalid in [
        "\\frac{1}{",
        "\\frac{{1}{2}",
        "\\sqrt{x",
        "\\unknown{x}",
        "x_{a+b}",
        "\\left(1",
    ] {
        assert!(
            compile(invalid).is_err(),
            "accepted malformed LaTeX {invalid:?}"
        );
    }
    let growth = "[[1 for y in range(1,8192)] for x in range(1,8192)]";
    assert!(
        evaluate(growth, &Context::default())
            .unwrap_err()
            .contains("too large")
    );
    let items = std::iter::repeat_n("1", 200).collect::<Vec<_>>().join(",");
    let work = format!("[sum([{items}]) for x in range(1,8192)]");
    let work_error = evaluate(&work, &Context::default()).unwrap_err();
    assert!(
        work_error.contains("work limit"),
        "unexpected error: {work_error}"
    );
}
#[test]
fn context_deserialization_defaults_missing_fields() {
    let context: Context = serde_json::from_str(r#"{"variables":{}}"#).unwrap();
    assert_eq!(context.angle_mode, AngleMode::Radians);
    assert!(context.functions.is_empty());
}

#[test]
fn supported_statistics_and_properties() {
    assert_eq!(
        evaluate("gcd(6,12,18)", &Context::default()).unwrap(),
        Value::Number(6.0)
    );
    assert_eq!(
        evaluate("lcm([2,3,4])", &Context::default()).unwrap(),
        Value::Number(12.0)
    );
    assert_eq!(
        evaluate("nPr(5,2)", &Context::default()).unwrap(),
        Value::Number(20.0)
    );
    assert_eq!(
        evaluate("nPr(21,21)", &Context::default()).unwrap(),
        Value::Number((1..=21).fold(1.0, |p, n| p * n as f64))
    );
    assert_eq!(
        evaluate("nCr(5,2)", &Context::default()).unwrap(),
        Value::Number(10.0)
    );
    assert_eq!(
        evaluate("quartile([1,2,3,4,5],2)", &Context::default()).unwrap(),
        Value::Number(3.0)
    );
    assert_eq!(
        evaluate("var([1,2,3])", &Context::default()).unwrap(),
        Value::Number(1.0)
    );
    assert_eq!(
        evaluate("varp([1,2,3])", &Context::default()).unwrap(),
        Value::Number(2.0 / 3.0)
    );
    assert_eq!(
        evaluate("unique([3,1,3,2,1])", &Context::default()).unwrap(),
        Value::List(vec![
            Value::Number(3.0),
            Value::Number(1.0),
            Value::Number(2.0)
        ])
    );
    assert_eq!(
        evaluate("stats([1,2,3]).mean", &Context::default()).unwrap(),
        Value::Number(2.0)
    );
    assert_eq!(
        evaluate("stats([1,2,3]).var", &Context::default()).unwrap(),
        Value::Number(1.0)
    );
    let data = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
    let expected = crate::statistics::box_plot(&data).unwrap().q1;
    assert_eq!(
        evaluate("quartile([1,2,3,4,5,6],1)", &Context::default()).unwrap(),
        Value::Number(expected)
    );
}

#[test]
fn modulo_follows_divisor_sign_and_percent_of_is_distinct() {
    for (source, expected) in [
        ("mod(1,5)", 1.0),
        ("mod(-1,5)", 4.0),
        ("mod(1,-5)", -4.0),
        ("mod(-1,-5)", -1.0),
        ("110% of 20", 22.0),
    ] {
        assert_eq!(
            evaluate_number(source, &HashMap::new()).unwrap(),
            expected,
            "{source}"
        );
    }
}

#[test]
fn distribution_methods_and_inference_properties() {
    let pdf = evaluate("normaldist(0,1).pdf(0)", &Context::default())
        .unwrap()
        .as_number()
        .unwrap();
    assert!((pdf - 1.0 / (2.0 * std::f64::consts::PI).sqrt()).abs() < 1e-12);
    assert_eq!(
        evaluate("uniformdist(0,4).cdf(1,3)", &Context::default()).unwrap(),
        Value::Number(0.5)
    );
    assert_eq!(
        evaluate("discretedist([1,3]).mean", &Context::default()).unwrap(),
        Value::Number(2.0)
    );
    assert!(matches!(
        evaluate("ttest([1,2,3])", &Context::default()).unwrap(),
        Value::Inference(_)
    ));
    assert!(
        evaluate("ttest([1,2,3]).p", &Context::default())
            .unwrap()
            .as_number()
            .is_ok()
    );
    assert!(
        evaluate("ttest([1,2,3]).conf(0.95).lower", &Context::default())
            .unwrap()
            .as_number()
            .is_ok()
    );
}

#[test]
fn dependencies_respect_local_binders() {
    let expression = compile("x + sum(y*x,x,1,n) + z with y=q").unwrap();
    assert_eq!(
        expression.dependencies(),
        std::collections::HashSet::from(["x".into(), "n".into(), "q".into(), "z".into()])
    );
    assert!(expression.function_calls().contains("sum"));

    // `speed`/`speed_at` bind their variable argument, so the path
    // parameter is not an unknown graph dependency.
    let speed = compile("speed_at((t^2,3t),t,2) + y").unwrap();
    assert_eq!(
        speed.dependencies(),
        std::collections::HashSet::from(["y".into()])
    );
    assert_eq!(
        compile("speed(t^2,t) + y").unwrap().dependencies(),
        std::collections::HashSet::from(["y".into()])
    );
}

#[test]
fn random_sequence_points_and_gamma_factorial() {
    let context = Context {
        random_seed: 1234,
        ..Context::default()
    };
    let Value::List(draws) = evaluate("[random() for x in [1,2,3,4]]", &context).unwrap() else {
        panic!("expected list")
    };
    assert!(draws.windows(2).all(|w| w[0] != w[1]));
    let points = Context {
        variables: crate::expression::Variables::from([
            (
                "xs".into(),
                Value::List(vec![
                    Value::Number(1.0),
                    Value::Number(2.0),
                    Value::Number(3.0),
                ]),
            ),
            (
                "ys".into(),
                Value::List(vec![
                    Value::Number(4.0),
                    Value::Undefined,
                    Value::Number(6.0),
                ]),
            ),
        ]),
        ..Context::default()
    };
    assert_eq!(
        evaluate("(xs,ys).x", &points).unwrap(),
        Value::List(vec![
            Value::Number(1.0),
            Value::Undefined,
            Value::Number(3.0)
        ])
    );
    assert!(
        (evaluate("(-1.5)!", &Context::default())
            .unwrap()
            .as_number()
            .unwrap()
            + 2.0 * std::f64::consts::PI.sqrt())
        .abs()
            < 1e-12
    );
    let quotient = c_div((1e200, 1e200), (1e200, 1e200)).unwrap();
    assert!((quotient.0 - 1.0).abs() < 1e-12 && quotient.1.abs() < 1e-12);
}

#[test]
fn deep_ast_and_memoized_integer_recursion() {
    let long_sum = std::iter::repeat_n("1", 30).collect::<Vec<_>>().join("+");
    assert_eq!(
        evaluate(&long_sum, &Context::default()).unwrap(),
        Value::Number(30.0)
    );
    let fibonacci = Context {
        functions: crate::expression::SharedMap::from([(
            "fib".into(),
            FunctionDef {
                parameters: vec!["n".into()],
                body: "if(n<=1,n,fib(n-1)+fib(n-2))".into(),
            },
        )]),
        ..Context::default()
    };
    assert_eq!(
        evaluate("fib(50)", &fibonacci).unwrap(),
        Value::Number(12586269025.0)
    );

    let mutual = Context {
        functions: crate::expression::SharedMap::from([
            (
                "f".into(),
                FunctionDef {
                    parameters: vec!["n".into()],
                    body: "if(n<=0,0,g(n-1)+1)".into(),
                },
            ),
            (
                "g".into(),
                FunctionDef {
                    parameters: vec!["n".into()],
                    body: "if(n<=0,0,f(n-1)+2)".into(),
                },
            ),
        ]),
        ..Context::default()
    };
    assert_eq!(evaluate("f(1000)", &mutual).unwrap(), Value::Number(1500.0));
    assert_eq!(evaluate("g(1000)", &mutual).unwrap(), Value::Number(1500.0));

    let same_index_cycle = Context {
        functions: crate::expression::SharedMap::from([
            (
                "f".into(),
                FunctionDef {
                    parameters: vec!["n".into()],
                    body: "g(n)".into(),
                },
            ),
            (
                "g".into(),
                FunctionDef {
                    parameters: vec!["n".into()],
                    body: "f(n)".into(),
                },
            ),
        ]),
        ..Context::default()
    };
    assert!(
        evaluate("f(3)", &same_index_cycle)
            .unwrap_err()
            .contains("base case")
    );

    let cycle = Context {
        functions: crate::expression::SharedMap::from([(
            "looping".into(),
            FunctionDef {
                parameters: vec!["n".into()],
                body: "looping(n)".into(),
            },
        )]),
        ..Context::default()
    };
    assert!(
        evaluate("looping(2)", &cycle)
            .unwrap_err()
            .contains("recursive")
    );

    let mutual = Context {
        functions: crate::expression::SharedMap::from([
            (
                "evenish".into(),
                FunctionDef {
                    parameters: vec!["n".into()],
                    body: "if(n==0,true,oddish(n-1))".into(),
                },
            ),
            (
                "oddish".into(),
                FunctionDef {
                    parameters: vec!["n".into()],
                    body: "if(n==0,false,evenish(n-1))".into(),
                },
            ),
        ]),
        ..Context::default()
    };
    assert_eq!(evaluate("evenish(10)", &mutual).unwrap(), Value::Bool(true));
    assert_eq!(
        evaluate("evenish(100)", &mutual).unwrap(),
        Value::Bool(true)
    );

    let with_globals = Context {
        functions: crate::expression::SharedMap::from([(
            "scale".into(),
            FunctionDef {
                parameters: vec!["n".into()],
                body: "if(n<=0,a,scale(n-1)+a)".into(),
            },
        )]),
        ..Context::default()
    };
    assert_eq!(
        evaluate("scale(3) with a=[2,5]", &with_globals).unwrap(),
        Value::List(vec![Value::Number(8.0), Value::Number(20.0)])
    );
}

#[test]
fn function_domains_are_lazy_and_mask_list_values() {
    let context = Context {
        functions: crate::expression::SharedMap::from([
            (
                "f".into(),
                FunctionDef {
                    parameters: vec!["x".into()],
                    body: "1/sqrt(x){x>0}".into(),
                },
            ),
            (
                "g".into(),
                FunctionDef {
                    parameters: vec!["x".into()],
                    body: "x^2{0<x<1}".into(),
                },
            ),
        ]),
        ..Context::default()
    };
    assert_eq!(evaluate("f(-1)", &context).unwrap(), Value::Undefined);
    assert_eq!(evaluate("g(2)", &context).unwrap(), Value::Undefined);
    assert_eq!(evaluate("g(0.5)", &context).unwrap(), Value::Number(0.25));
    assert_eq!(
        evaluate("g(x) with x=[0,0.5,1]", &context).unwrap(),
        Value::List(vec![
            Value::Undefined,
            Value::Number(0.25),
            Value::Undefined
        ])
    );
}

#[test]
fn multivariate_prime_derivative_uses_first_parameter() {
    let context = Context {
        functions: crate::expression::SharedMap::from([(
            "f".into(),
            FunctionDef {
                parameters: vec!["x".into(), "y".into()],
                body: "x^2*y+sin(y)".into(),
            },
        )]),
        ..Context::default()
    };
    assert_eq!(evaluate("f'(3,2)", &context).unwrap(), Value::Number(12.0));
    assert_eq!(evaluate("f''(3,2)", &context).unwrap(), Value::Number(4.0));
}

#[test]
fn adaptive_integral_supports_infinite_intervals() {
    let result = evaluate(
        "integral(1/(1+x^2),x,-infinity,infinity)",
        &Context::default(),
    )
    .unwrap()
    .as_number()
    .unwrap();
    assert!((result - std::f64::consts::PI).abs() < 1e-7);
    let finite_result = evaluate("integral(x^2,x,0,1)", &Context::default())
        .unwrap()
        .as_number()
        .unwrap();
    assert!((finite_result - 1.0 / 3.0).abs() < 1e-12);
}

#[test]
fn desmos_random_keys_calls_arguments_and_comprehension_items() {
    let context = Context {
        random_seed: 17,
        expression_id: "expr-1".into(),
        ..Context::default()
    };
    let first = evaluate("random()", &context).unwrap();
    assert_eq!(first, evaluate("random()", &context).unwrap());
    let separate_sites = evaluate("random()-random()", &context).unwrap();
    assert_ne!(separate_sites, Value::Number(0.0));
    let functions = Context {
        functions: crate::expression::SharedMap::from([
            (
                "f".into(),
                FunctionDef {
                    parameters: vec!["x".into()],
                    body: "random()".into(),
                },
            ),
            (
                "g".into(),
                FunctionDef {
                    parameters: vec!["x".into()],
                    body: "f(x)".into(),
                },
            ),
            (
                "h".into(),
                FunctionDef {
                    parameters: vec!["x".into()],
                    body: "random()".into(),
                },
            ),
        ]),
        function_ids: crate::expression::SharedMap::from([
            ("f".into(), "f-row".into()),
            ("g".into(), "g-row".into()),
            ("h".into(), "h-row".into()),
        ]),
        ..context.clone()
    };
    assert_eq!(
        evaluate("f(1)", &functions).unwrap(),
        evaluate("f(1)", &functions).unwrap()
    );
    assert_eq!(
        evaluate("f(1)-f(1)", &functions).unwrap(),
        Value::Number(0.0)
    );
    assert_eq!(
        evaluate("[f(1),f(1),g(1)]", &functions).unwrap(),
        Value::List(vec![
            evaluate("f(1)", &functions).unwrap(),
            evaluate("f(1)", &functions).unwrap(),
            evaluate("f(1)", &functions).unwrap(),
        ])
    );
    assert_ne!(
        evaluate("f(1)", &functions).unwrap(),
        evaluate("h(1)", &functions).unwrap()
    );
    assert_ne!(
        evaluate("f(1)", &functions).unwrap(),
        evaluate("f(2)", &functions).unwrap()
    );
    assert_ne!(
        evaluate("random(2,1)", &context).unwrap(),
        evaluate("random(2,2)", &context).unwrap()
    );
    let Value::List(draws) = evaluate("[random() for x in [1,2,3,4]]", &context).unwrap() else {
        panic!("expected list")
    };
    assert_eq!(draws.len(), 4);
    assert!(draws.windows(2).all(|pair| pair[0] != pair[1]));
}

#[test]
fn substitutions_recompute_dependent_geometry_definitions() {
    let original_sphere = crate::geometry::Sphere::new(
        crate::geometry::Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        2.0,
    )
    .unwrap();
    let context = Context {
        variables: crate::expression::Variables::from([
            ("A".into(), Value::Point(1.0, 0.0)),
            ("origin".into(), Value::Point(0.0, 0.0)),
            ("theta".into(), Value::Number(0.0)),
            ("P".into(), Value::Point(1.0, 0.0)),
            ("c".into(), Value::Point3(0.0, 0.0, 0.0)),
            ("r".into(), Value::Number(2.0)),
            ("S".into(), Value::sphere(original_sphere)),
        ]),
        definitions: crate::expression::SharedMap::from([
            ("P".into(), "rotate(A,origin,theta)".into()),
            ("S".into(), "sphere(c,r)".into()),
        ]),
        angle_mode: AngleMode::Degrees,
        ..Context::default()
    };
    let Value::Point(x, y) = evaluate("P with theta=90", &context).unwrap() else {
        panic!("expected substituted point")
    };
    assert!(x.abs() < 1e-12);
    assert!((y - 1.0).abs() < 1e-12);
    let Value::Sphere(sphere) = evaluate("S with c=(2,2,2)", &context).unwrap() else {
        panic!("expected substituted sphere")
    };
    assert_eq!(sphere.center.x, 2.0);
    assert_eq!(sphere.center.y, 2.0);
    assert_eq!(sphere.center.z, 2.0);
    assert_eq!(sphere.radius, 2.0);
}

#[test]
fn two_parameter_integer_recursion_uses_bounded_bottom_up_memoization() {
    let context = Context {
        functions: crate::expression::SharedMap::from([(
            "choose".into(),
            FunctionDef {
                parameters: vec!["n".into(), "k".into()],
                body: "if(k>n,0,if(k==0,1,if(k==n,1,choose(n-1,k-1)+choose(n-1,k))))".into(),
            },
        )]),
        ..Context::default()
    };
    assert_eq!(
        evaluate("choose(40,20)", &context).unwrap(),
        Value::Number(137_846_528_820.0)
    );
    assert_eq!(
        evaluate("choose(5,7)", &context).unwrap(),
        Value::Number(0.0)
    );
    assert!(evaluate("choose(1000,500)", &context).is_err());
}

#[test]
fn fractional_well_founded_recursion_uses_an_iterative_trampoline() {
    let context = Context {
        functions: crate::expression::SharedMap::from([(
            "steps".into(),
            FunctionDef {
                parameters: vec!["x".into()],
                body: "if(x<=0,0,steps(x-0.5)+1)".into(),
            },
        )]),
        ..Context::default()
    };
    assert_eq!(
        evaluate("steps(2.5)", &context).unwrap(),
        Value::Number(5.0)
    );
    assert_eq!(
        evaluate("steps(2.25)", &context).unwrap(),
        Value::Number(5.0)
    );
    let no_base = Context {
        functions: crate::expression::SharedMap::from([(
            "loop".into(),
            FunctionDef {
                parameters: vec!["x".into()],
                body: "loop(x-0.5)+1".into(),
            },
        )]),
        ..Context::default()
    };
    assert!(
        evaluate("loop(1.25)", &no_base)
            .unwrap_err()
            .contains("well-founded base case")
    );
}

fn numbers(source: &str) -> Vec<f64> {
    match evaluate(source, &Context::default()).unwrap_or_else(|e| panic!("{source}: {e}")) {
        Value::List(items) => items
            .into_iter()
            .map(|v| match v {
                Value::Number(n) => n,
                other => panic!("{source}: {other:?}"),
            })
            .collect(),
        other => panic!("{source}: {other:?}"),
    }
}

#[test]
fn ranges_accept_desmos_spellings_and_count_toward_their_end() {
    assert_eq!(numbers("[1,3,...,11]"), [1.0, 3.0, 5.0, 7.0, 9.0, 11.0]);
    assert_eq!(numbers("[1,...,4]"), [1.0, 2.0, 3.0, 4.0]);
    assert_eq!(numbers("[1,3...7]"), [1.0, 3.0, 5.0, 7.0]);
    assert_eq!(numbers("[1,2,3,...,5]"), [1.0, 2.0, 3.0, 4.0, 5.0]);
    assert_eq!(numbers("[5...1]"), [5.0, 4.0, 3.0, 2.0, 1.0]);
    assert_eq!(numbers("[-1,-3,...,-7]"), [-1.0, -3.0, -5.0, -7.0]);
    assert!(evaluate("[1,2,4,...,10]", &Context::default()).is_err());
}

#[test]
fn two_argument_arctan_and_percent_of_follow_desmos() {
    let close = |source: &str, expected: f64| {
        let value = evaluate_number(source, &HashMap::new()).unwrap();
        assert!((value - expected).abs() < 1e-12, "{source} = {value}");
    };
    close("arctan(1,-1)", 3.0 * std::f64::consts::FRAC_PI_4);
    close("arctan(1,0)", std::f64::consts::FRAC_PI_2);
    close("atan(-1,-1)", -3.0 * std::f64::consts::FRAC_PI_4);
    close("20% of 50", 10.0);
    let degrees = Context {
        angle_mode: AngleMode::Degrees,
        ..Context::default()
    };
    assert_eq!(
        evaluate("arctan(1,0)", &degrees).unwrap(),
        Value::Number(90.0)
    );
}

#[test]
fn reducers_pair_several_list_arguments_index_by_index() {
    assert_eq!(numbers("mean([1,2],[3,10])"), [2.0, 6.0]);
    assert_eq!(numbers("median([1,2],[3,10])"), [2.0, 6.0]);
    assert_eq!(numbers("total([1,2],[3,10])"), [4.0, 12.0]);
    assert_eq!(numbers("mean([1,2],5)"), [3.0, 3.5]);
    assert_eq!(numbers("min([1,7],[3,2])"), [1.0, 2.0]);
    assert_eq!(numbers("max([1,7],5)"), [5.0, 7.0]);
    // The shortest list sets the length.
    assert_eq!(numbers("max([1,7,9],[3,2])"), [3.0, 7.0]);
    // A single list, or several scalars, still reduce to one number.
    assert_eq!(
        evaluate("mean([1,2,3])", &Context::default()).unwrap(),
        Value::Number(2.0)
    );
    assert_eq!(
        evaluate("max(1,7,3)", &Context::default()).unwrap(),
        Value::Number(7.0)
    );
}

#[test]
fn polygon_takes_vertex_coordinates_as_two_lists() {
    assert_eq!(
        evaluate("area(polygon([0,4,0],[0,0,3]))", &Context::default()).unwrap(),
        Value::Number(6.0)
    );
    assert!(evaluate("polygon([0,4,0],[0,0])", &Context::default()).is_err());
}

#[test]
fn two_variable_comprehensions_change_the_first_variable_fastest() {
    // Desmos: [11,21,12,22,13,23].
    assert_eq!(
        numbers("[10a+b for a=[1,2], b=[1,2,3]]"),
        vec![11., 21., 12., 22., 13., 23.]
    );
    // A list that depends on an earlier variable keeps its written nesting.
    assert_eq!(
        numbers("[10i+j for i=[1,2], j=[1...i]]"),
        vec![11., 21., 22.]
    );
}

/// Remembering a function's results within one evaluation must never change one: each of these reads
/// something besides its arguments that differs between calls with the same arguments.
#[test]
fn repeated_function_calls_see_what_differs_between_them() {
    let document = |rows: &[(&str, &str)]| crate::document::Document {
        expressions: rows
            .iter()
            .map(|(id, source)| crate::document::ExpressionRow {
                id: (*id).into(),
                source: (*source).into(),
                disabled: false,
            })
            .collect(),
        ..Default::default()
    };
    let rows = [
        ("f", "f(x)=x+k"),
        ("k", "k=100"),
        ("loop", "[f(1) for k=[1,2,3]]"),
        ("a", "a=10"),
        ("h", "h(x)=x+a"),
        ("with", "[h(1), (h(1) with a=5), h(1)]"),
        ("p", "p=1000"),
        ("g", "g(x)=x+p"),
        ("u", "u(p)=g(1)+p"),
        ("hidden", "[u(3), (u(3) with p=2000), u(3)]"),
        ("r", "r(x)=random()"),
        ("draws", "[r(1), r(1), r(2)]"),
        ("m", "m=7"),
        ("v", "v(x)=m(x-1)"),
        ("product", "[v(3), (v(3) with m=8)]"),
        ("sum", "sum(h(n),n,1,3)"),
    ];
    let result = document(&rows).evaluate().unwrap();
    let value = |id: &str| result.rows.iter().find(|row| row.id == id).unwrap().value.clone();
    let numbers = |values: &[f64]| Some(Value::List(values.iter().map(|v| Value::Number(*v)).collect()));
    assert_eq!(value("loop"), numbers(&[2.0, 3.0, 4.0]));
    assert_eq!(value("with"), numbers(&[11.0, 6.0, 11.0]));
    assert_eq!(value("hidden"), numbers(&[1004.0, 2004.0, 1004.0]));
    assert_eq!(value("product"), numbers(&[14.0, 16.0]));
    assert_eq!(value("sum"), Some(Value::Number(36.0)));
    let Some(Value::List(draws)) = value("draws") else { panic!("draws: {:?}", value("draws")) };
    assert_eq!(draws[0], draws[1], "a call's draws come from its name and arguments");
    assert_ne!(draws[0], draws[2]);
}

#[test]
fn complex_mode_powers_of_negative_bases_are_principal() {
    let complex = Context {
        complex_mode: true,
        ..Context::default()
    };
    let eval = |s: &str, c: &Context| evaluate(s, c).unwrap();
    assert_eq!(eval("(-1)^0.5", &complex), Value::Complex(0.0, 1.0));
    assert_eq!(eval("(-4)^(1/2)", &complex), Value::Complex(0.0, 2.0));
    assert_eq!(eval("pow(-4,1.5)", &complex), Value::Complex(0.0, -8.0));
    match eval("(-8)^(1/3)", &complex) {
        Value::Complex(re, im) => {
            assert!((re - 1.0).abs() < 1e-12 && (im - 3f64.sqrt()).abs() < 1e-12)
        }
        v => panic!("{v:?}"),
    }
    // Integer exponents stay real, exactly.
    assert_eq!(eval("(-2)^3", &complex), Value::Number(-8.0));
    assert_eq!(eval("(-3)^(-2)", &complex), Value::Number(1.0 / 9.0));
    // Lists combine element by element.
    assert_eq!(
        eval("(-4)^[0.5,2]", &complex),
        Value::List(vec![Value::Complex(0.0, 2.0), Value::Number(16.0)])
    );
    assert_eq!(
        eval("[-4,4]^0.5", &complex),
        Value::List(vec![Value::Complex(0.0, 2.0), Value::Number(2.0)])
    );
    // The root functions keep their real roots; real mode keeps real odd powers.
    assert_eq!(eval("cbrt(-8)", &complex), Value::Number(-2.0));
    assert_eq!(eval("nthroot(-8,3)", &complex), Value::Number(-2.0));
    assert_eq!(eval("(-8)^(1/3)", &Context::default()), Value::Number(-2.0));
    assert!(evaluate("(-1)^0.5", &Context::default()).is_err());
}

mod performance_paths {
    use super::*;

    fn ctx(list: Vec<Value>) -> Context {
        let mut c = Context::default();
        c.variables.insert("L".into(), Value::List(list));
        c
    }

    fn numbers(values: &[f64]) -> Vec<Value> {
        values.iter().map(|v| Value::Number(*v)).collect()
    }

    /// The expression through the borrowed-list path (`L[...]`) must equal the
    /// same expression over an inline literal list, which takes the general path.
    fn same(list: &[f64], literal: &str, indexed: &str) {
        let c = ctx(numbers(list));
        let general = evaluate(literal, &Context::default());
        let shared = evaluate(indexed, &c);
        assert_eq!(format!("{general:?}"), format!("{shared:?}"), "{indexed}");
    }

    #[test]
    fn indexing_a_stored_list_matches_a_literal_list() {
        let data = [3.0, -0.0, 0.0, f64::NAN, 1.5, 3.0, 7.0];
        let _ = data;
        let safe = [3.0, -0.0, 0.0, 1.5, 3.0, 7.0];
        let lit = "[3,-0,0,1.5,3,7]";
        for (a, b) in [
            ("[3,-0,0,1.5,3,7][2]", "L[2]"),
            ("[3,-0,0,1.5,3,7][9]", "L[9]"),
            ("[3,-0,0,1.5,3,7][0]", "L[0]"),
            ("[3,-0,0,1.5,3,7][2.7]", "L[2.7]"),
            ("[3,-0,0,1.5,3,7][[1,5,9]]", "L[[1,5,9]]"),
            ("[3,-0,0,1.5,3,7][2...4]", "L[2...4]"),
            ("[3,-0,0,1.5,3,7][3>2]", "L[3>2]"),
            ("[3,-0,0,1.5,3,7][3<2]", "L[3<2]"),
            ("[3,-0,0,1.5,3,7][[1...6]>2]", "L[[1...6]>2]"),
            ("[3,-0,0,1.5,3,7][[1,2]>2]", "L[[1,2]>2]"),
            ("[3,-0,0,1.5,3,7][1]+1", "L[1]+1"),
            ("sum(lst[k], k, 1, 6)", "sum(L[k], k, 1, 6)"),
        ] {
            let a = a.replace("lst", lit);
            let expected = evaluate(&a, &Context::default());
            let actual = evaluate(b, &ctx(numbers(&safe)));
            assert_eq!(format!("{expected:?}"), format!("{actual:?}"), "{b}");
        }
        same(&safe, "[3,-0,0,1.5,3,7]", "L");
    }

    #[test]
    fn stored_list_errors_keep_their_messages() {
        let c = ctx(numbers(&[1.0, f64::NAN]));
        let first = evaluate("L[1]", &c).unwrap_err();
        let second = evaluate("L[1]+L[2]", &c).unwrap_err();
        assert_eq!(first, "variable 'L' contains a non-finite value");
        assert_eq!(second, first);
        let c = ctx(vec![Value::List(vec![Value::Number(1.0)])]);
        assert!(evaluate("L[1]", &c).is_ok());
        assert_eq!(evaluate("M[1]", &c).unwrap_err(), "unknown variable 'M'");
        assert_eq!(evaluate("L", &Context::default()).unwrap_err(), "unknown variable 'L'");
    }

    #[test]
    fn list_variable_rebinding_in_a_loop_is_revalidated() {
        let c = ctx(numbers(&[1.0, 2.0, 3.0]));
        assert_eq!(
            format!("{:?}", evaluate("L[2] + (L[3] with L=[10,20,30])", &c)),
            format!("{:?}", evaluate("2 + 30", &c))
        );
    }

    #[test]
    fn unique_matches_equality_semantics() {
        let cases: &[&[f64]] = &[
            &[1.0, 2.0, 1.0, 3.0, 2.0],
            &[0.0, -0.0, 0.0],
            &[-0.0, 0.0],
            &[f64::NAN, f64::NAN, 1.0],
            &[f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY],
            &[],
        ];
        for case in cases {
            let mut expected: Vec<f64> = Vec::new();
            for x in *case {
                if !expected.contains(x) {
                    expected.push(*x);
                }
            }
            let mut rng = crate::statistics::SeededRng::new(0);
            let got = builtin(
                "unique",
                vec![Value::List(numbers(case))],
                AngleMode::Radians,
                false,
                &mut rng,
            );
            let Ok(Value::List(got)) = got else {
                // Non-finite inputs may be rejected; the rest must succeed.
                assert!(case.iter().any(|x| !x.is_finite()), "{case:?}");
                continue;
            };
            assert_eq!(got.len(), expected.len(), "{case:?}");
            for (g, e) in got.iter().zip(&expected) {
                let Value::Number(g) = g else { panic!() };
                assert_eq!(g.to_bits(), e.to_bits(), "{case:?}");
            }
        }
    }

    #[test]
    fn list_arithmetic_pairs_and_scalars() {
        assert_eq!(
            format!("{:?}", evaluate("[1,2,3]+[10,20]", &Context::default())),
            format!("{:?}", evaluate("[11,22]", &Context::default()))
        );
        assert_eq!(
            format!("{:?}", evaluate("[1,0,-1]/[0,0,0]", &Context::default())),
            format!("{:?}", evaluate("[1/0,0/0,-1/0]", &Context::default()))
        );
        assert!(evaluate("[[1,2],[3]]+[[1,1],[1]]", &Context::default()).is_ok());
    }

    #[test]
    fn aggregate_loops_shadow_and_restore_variables() {
        let mut c = Context::default();
        c.variables.insert("k".into(), Value::Number(100.0));
        assert_eq!(evaluate("sum(k^2, k, 1, 4) + k", &c).unwrap().as_number().unwrap(), 130.0);
        assert_eq!(evaluate("prod(k, k, 1, 5)", &c).unwrap().as_number().unwrap(), 120.0);
        assert_eq!(
            evaluate("sum(sum(j*k, j, 1, k), k, 1, 3)", &c).unwrap().as_number().unwrap(),
            1.0 + 6.0 + 18.0
        );
        assert_eq!(evaluate("sum(k, k, 5, 1, -2)", &c).unwrap().as_number().unwrap(), 9.0);
    }

    #[test]
    fn compile_cache_is_transparent() {
        for source in ["x^2+1", "a b", "[1,2,3]", "(((", "x^2+1"] {
            let first = compile(source).map(|c| format!("{:?}", c.ast));
            let second = compile(source).map(|c| format!("{:?}", c.ast));
            let fresh = compile_uncached(source).map(|c| format!("{:?}", c.ast));
            assert_eq!(first, second);
            assert_eq!(first, fresh);
        }
        for i in 0..(COMPILE_CACHE_CAPACITY * 2) {
            assert!(compile_shared(&format!("x+{i}")).is_ok());
        }
        COMPILE_CACHE.with(|cache| assert!(cache.borrow().entries.len() <= COMPILE_CACHE_CAPACITY));
    }
}

#[test]
fn expression_bug_batch_regressions() {
    let ctx = |pairs: &[(&str, f64)]| {
        let mut c = Context::default();
        for (k, v) in pairs {
            c.variables.insert((*k).to_string(), Value::Number(*v));
        }
        c
    };
    let ev = |s: &str, c: &Context| evaluate(s, c);
    let c = ctx(&[("x", -1.0)]);
    assert_eq!(ev("sqrt(x)>1", &c), Ok(Value::Undefined));
    assert_eq!(ev("{sqrt(x)>1:5,2}", &c), Ok(Value::Number(2.0)));
    assert_eq!(ev("{1/x>1 and x<5:1,2}", &ctx(&[("x", 0.0)])), Ok(Value::Number(2.0)));
    // Recursion.
    let mut c = Context::default();
    c.functions.insert(
        "c".into(),
        FunctionDef { parameters: vec!["n".into(), "k".into()], body: "{k=0:1,k=n:1,c(n-1,k-1)+c(n-1,k)}".into() },
    );
    assert_eq!(ev("c(5,2)", &c), Ok(Value::Number(10.0)));
    assert_eq!(ev("c(1,1)", &c), Ok(Value::Number(1.0)));
    let mut c = Context::default();
    c.functions.insert(
        "s".into(),
        FunctionDef { parameters: vec!["n".into()], body: "{n<=1:1,s(n/2)+1}".into() },
    );
    assert_eq!(ev("s(6)", &c), Ok(Value::Number(4.0)));
    assert_eq!(ev("s(3)", &c), Ok(Value::Number(3.0)));
    c.functions.insert(
        "w".into(),
        FunctionDef { parameters: vec!["n".into()], body: "{n<=0:0,w(n-0.5)+1}".into() },
    );
    assert_eq!(ev("w(3)", &c), Ok(Value::Number(6.0)));
    // Derivative at the origin, negative base, dependencies.
    assert_eq!(ev("derivative(x^(3/2),x)", &ctx(&[("x", 0.0)])), Ok(Value::Number(0.0)));
    assert_eq!(compile("derivative(t^2,t)").unwrap().dependencies().len(), 1);
    assert_eq!(
        ev("derivative(x*(-2)^y,x)", &ctx(&[("x", 1.0), ("y", 2.0)])),
        Ok(Value::Number(4.0))
    );
    // Complex arithmetic.
    let cm = Context { complex_mode: true, ..Context::default() };
    assert_eq!(ev("(3+4i)^2", &cm), Ok(Value::Complex(-7.0, 24.0)));
    assert_eq!(ev("(-8)^(2/3)", &Context::default()), Ok(Value::Number(4.0)));
    assert_eq!(ev("(-27)^(2/3)", &Context::default()), Ok(Value::Number(9.0)));
    assert_eq!(ev("gamma(5)", &Context::default()), Ok(Value::Number(24.0)));
    assert_eq!(ev("log(-1,2)", &Context::default()), Ok(Value::Undefined));
    assert_eq!(
        ev("[0,0.1...6000][60001]", &Context::default()),
        Ok(Value::Number(6000.0))
    );
}

#[test]
fn long_operator_chain_fails_cleanly() {
    assert!(compile(&"1+".repeat(100_000).add("1")).is_err());
    assert!(compile(&"1+".repeat(300).add("1")).is_ok());
}

trait AddStr {
    fn add(self, other: &str) -> String;
}
impl AddStr for String {
    fn add(mut self, other: &str) -> String {
        self.push_str(other);
        self
    }
}

#[test]
fn undefined_operands_short_circuit_and_complex_inverses_follow_angle_mode() {
    let at = |src: &str| {
        let mut c = Context::default();
        c.variables.insert("x".into(), Value::Number(-1.0));
        evaluate(src, &c).unwrap()
    };
    assert_eq!(at("sqrt(x)>1 or true"), Value::Bool(true));
    assert_eq!(at("sqrt(x)>1 and false"), Value::Bool(false));
    assert_eq!(at("sqrt(x)>1 or false"), Value::Undefined);
    assert_eq!(at("{1/0>1 or x<0:1,2}"), Value::Number(1.0));
    assert_eq!(at("if(sqrt(x)>1,1,2)"), Value::Number(2.0));
    match evaluate("[1,1.1...2]", &Context::default()).unwrap() {
        Value::List(v) => assert_eq!(v.last(), Some(&Value::Number(2.0))),
        v => panic!("{v:?}"),
    }
    let degrees = Context {
        complex_mode: true,
        angle_mode: AngleMode::Degrees,
        ..Context::default()
    };
    match evaluate("asin(2)", &degrees).unwrap() {
        Value::Complex(re, im) => {
            assert!((re - 90.0).abs() < 1e-9 && (im - 1.3169578969248166f64.to_degrees()).abs() < 1e-9)
        }
        v => panic!("{v:?}"),
    }
    match evaluate("acos(2)", &degrees).unwrap() {
        Value::Complex(re, im) => assert!(re == 0.0 && (im + 75.45).abs() < 0.01, "{re} {im}"),
        v => panic!("{v:?}"),
    }
    match evaluate("acosh(0.5)", &degrees).unwrap() {
        Value::Complex(re, _) => assert_eq!(re, 0.0),
        v => panic!("{v:?}"),
    }
}

fn value_at(source: &str, context: &Context) -> Value {
    compile(source).unwrap().evaluate(context).unwrap()
}

#[test]
fn derivatives_of_abs_apply_the_chain_rule_once() {
    let mut at = Context::default();
    at.variables.insert("x".into(), Value::Number(1.0));
    assert_eq!(value_at("derivative(abs(2x),x)", &at), Value::Number(2.0));
    assert_eq!(value_at("derivative(abs(x^2-4),x)", &at), Value::Number(-2.0));
}

#[test]
fn derivatives_see_the_variable_inside_a_function_body() {
    let mut context = Context::default();
    context.variables.insert("x".into(), Value::Number(3.0));
    for (name, parameter, body) in [("f", "t", "t*x"), ("g", "s", "f(s)+x^2")] {
        context.functions.insert(
            name.into(),
            FunctionDef {
                parameters: vec![parameter.into()],
                body: body.into(),
            },
        );
    }
    assert_eq!(value_at("derivative(f(2),x)", &context), Value::Number(2.0));
    assert_eq!(value_at("derivative(f(x),x)", &context), Value::Number(6.0));
    assert_eq!(value_at("derivative(g(2),x)", &context), Value::Number(8.0));
}
