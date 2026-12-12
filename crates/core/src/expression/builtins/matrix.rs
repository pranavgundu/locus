use super::{Value, as_list, finite, num};

pub(super) fn call(name: &str, a: Vec<Value>) -> Result<Value, String> {
    let arity = |n: usize| {
        if a.len() == n {
            Ok(())
        } else {
            Err(format!("{name} expects {n} argument(s)"))
        }
    };
    match name {
        "matrix" => {
            arity(1)?;
            let rows = as_list(a[0].clone())?
                .into_iter()
                .map(|row| {
                    as_list(row)?
                        .into_iter()
                        .map(num)
                        .collect::<Result<Vec<_>, _>>()
                })
                .collect::<Result<Vec<_>, String>>()?;
            Ok(Value::Matrix(crate::matrix::Matrix::new(rows)?))
        }
        "det" => {
            arity(1)?;
            match &a[0] {
                Value::Matrix(m) => finite(m.determinant()?),
                _ => Err("det expects a matrix".into()),
            }
        }
        "trace" => {
            arity(1)?;
            match &a[0] {
                Value::Matrix(m) => finite(m.trace()?),
                _ => Err("trace expects a matrix".into()),
            }
        }
        "rank" => {
            arity(1)?;
            match &a[0] {
                Value::Matrix(m) => Ok(Value::Number(m.rank(1e-10)? as f64)),
                _ => Err("rank expects a matrix".into()),
            }
        }
        "rref" => {
            arity(1)?;
            match &a[0] {
                Value::Matrix(m) => Ok(Value::Matrix(m.rref(1e-10)?)),
                _ => Err("rref expects a matrix".into()),
            }
        }
        "ref" => {
            arity(1)?;
            match &a[0] {
                Value::Matrix(m) => Ok(Value::Matrix(m.ref_form(1e-10)?)),
                _ => Err("ref expects a matrix".into()),
            }
        }
        "rows" => {
            arity(1)?;
            match &a[0] {
                Value::Matrix(m) => Ok(Value::List(
                    m.data()
                        .iter()
                        .cloned()
                        .map(|row| crate::matrix::Matrix::new(vec![row]).map(Value::Matrix))
                        .collect::<Result<Vec<_>, _>>()?,
                )),
                _ => Err("rows expects a matrix".into()),
            }
        }
        "columns" => {
            arity(1)?;
            match &a[0] {
                Value::Matrix(m) => Ok(Value::List(
                    (0..m.cols())
                        .map(|column| {
                            crate::matrix::Matrix::new(
                                m.data().iter().map(|row| vec![row[column]]).collect(),
                            )
                            .map(Value::Matrix)
                        })
                        .collect::<Result<Vec<_>, _>>()?,
                )),
                _ => Err("columns expects a matrix".into()),
            }
        }
        "transpose" => {
            arity(1)?;
            match &a[0] {
                Value::Matrix(m) => Ok(Value::Matrix(m.transpose())),
                _ => Err("transpose expects a matrix".into()),
            }
        }
        "inverse" => {
            arity(1)?;
            match &a[0] {
                Value::Matrix(m) => Ok(Value::Matrix(m.inverse()?)),
                _ => Err("inverse expects a matrix".into()),
            }
        }
        "adjugate" | "adj" => {
            arity(1)?;
            match &a[0] {
                Value::Matrix(m) => Ok(Value::Matrix(m.adjugate()?)),
                _ => Err("adjugate expects a matrix".into()),
            }
        }
        "eigenvalues" | "eigenvectors" | "eigenvectors_general" => {
            arity(1)?;
            match &a[0] {
                Value::Matrix(m) => {
                    if name == "eigenvalues" {
                        Ok(Value::List(
                            m.eigenvalues_general()?
                                .into_iter()
                                .map(|(re, im)| {
                                    if im == 0.0 {
                                        Value::Number(re)
                                    } else {
                                        Value::Complex(re, im)
                                    }
                                })
                                .collect(),
                        ))
                    } else if name == "eigenvectors_general" {
                        Ok(Value::List(
                            m.eigenvectors_general()?
                                .into_iter()
                                .map(|vector| {
                                    Value::List(
                                        vector
                                            .into_iter()
                                            .map(|(re, im)| {
                                                if im == 0.0 {
                                                    Value::Number(re)
                                                } else {
                                                    Value::Complex(re, im)
                                                }
                                            })
                                            .collect(),
                                    )
                                })
                                .collect(),
                        ))
                    } else {
                        match m.real_eigenvectors() {
                            Ok(vectors) => Ok(Value::Matrix(vectors)),
                            Err(_) => Ok(Value::List(
                                m.eigenvectors_general()?
                                    .into_iter()
                                    .map(|vector| {
                                        Value::List(
                                            vector
                                                .into_iter()
                                                .map(|(re, im)| {
                                                    if im == 0.0 {
                                                        Value::Number(re)
                                                    } else {
                                                        Value::Complex(re, im)
                                                    }
                                                })
                                                .collect(),
                                        )
                                    })
                                    .collect(),
                            )),
                        }
                    }
                }
                _ => Err(format!("{name} expects a matrix")),
            }
        }
        "diag" => {
            arity(1)?;
            match &a[0] {
                Value::Matrix(m) => Ok(Value::List(
                    (0..m.rows().min(m.cols()))
                        .map(|i| Value::Number(m.data()[i][i]))
                        .collect(),
                )),
                Value::List(values) if !values.is_empty() && values.len() <= 256 => {
                    let diagonal = values
                        .iter()
                        .cloned()
                        .map(num)
                        .collect::<Result<Vec<_>, _>>()?;
                    let n = diagonal.len();
                    let mut rows = vec![vec![0.0; n]; n];
                    for (i, value) in diagonal.into_iter().enumerate() {
                        rows[i][i] = value;
                    }
                    Ok(Value::Matrix(crate::matrix::Matrix::new(rows)?))
                }
                Value::List(_) => Err("diag vector length must be between 1 and 256".into()),
                _ => Err("diag expects a matrix or list".into()),
            }
        }
        _ => Err(format!("unknown function '{name}'")),
    }
}
