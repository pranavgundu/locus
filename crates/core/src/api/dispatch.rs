use super::{ColorModel, DistributionFunction, MatrixAction, PolygonTransform, Request};
use crate::calculus;
use crate::expression;
use crate::graphing;
use crate::interaction;
use crate::regression;
use crate::statistics;
use serde::Serialize;
use std::collections::HashMap;

impl Request {
    pub fn execute(self) -> Result<serde_json::Value, String> {
        self.execute_to(serde_json::value::Serializer)
    }

    /// Serialize the concrete operation result directly into the requested format.
    /// Both entry points retain finite-number validation and identical math paths.
    pub(super) fn execute_to<S: serde::Serializer>(self, serializer: S) -> Result<S::Ok, String> {
        macro_rules! emit {
            ($value:expr $(,)?) => {{
                let value = $value;
                crate::finite::validate(&value)?;
                value.serialize(serializer).map_err(|e| e.to_string())
            }};
        }
        // A scene keeps a non-finite result to the row that produced it.
        macro_rules! emit_scene {
            ($scene:expr $(,)?) => {{
                let mut scene = $scene;
                if crate::finite::validate(&scene).is_err() {
                    for row in &mut scene.rows {
                        row.contain_non_finite();
                    }
                }
                scene.serialize(serializer).map_err(|e| e.to_string())
            }};
        }
        match self {
            Self::Catalog => emit!(expression::function_catalog()),
            Self::CompileShader {
                source,
                inputs,
                context,
            } => {
                let compiled = expression::compile(&source)?;
                let normalized = inputs
                    .iter()
                    .map(|name| expression::input_identifier(name))
                    .collect::<Result<Vec<_>, _>>()?;
                let names = normalized.iter().map(String::as_str).collect::<Vec<_>>();
                if names.iter().collect::<std::collections::HashSet<_>>().len() != names.len() {
                    return Err("shader inputs must be unique".into());
                }
                let fast = expression::FastProgram::compile(&compiled, &names, &[], &context)
                    .ok_or("expression cannot be lowered to a real scalar shader")?;
                emit!(fast.to_shader(512)?)
            }
            Self::Analyze { source, context } => {
                let ast = expression::compile(&source)?;
                let mut dependencies: Vec<_> =
                    crate::document::transitive_dependencies(&ast, &context)
                        .into_iter()
                        .collect();
                dependencies.sort();
                let mut functions: Vec<_> = ast.function_calls().into_iter().collect();
                functions.sort();
                let undefined: Vec<_> = dependencies
                    .iter()
                    .filter(|d| {
                        !context.variables.contains_key(d)
                            && !(context.complex_mode && d.as_str() == "i")
                    })
                    .cloned()
                    .collect();
                let sliders: Vec<_> = undefined
                    .iter()
                    .filter(|d| {
                        !matches!(d.as_str(), "x" | "y" | "theta" | "r" | "e")
                            && !(context.complex_mode && d.as_str() == "i")
                    })
                    .cloned()
                    .collect();
                #[derive(Serialize)]
                struct Analysis {
                    dependencies: Vec<String>,
                    functions: Vec<String>,
                    undefined_variables: Vec<String>,
                    suggested_sliders: Vec<String>,
                }
                emit!(Analysis {
                    dependencies,
                    functions,
                    undefined_variables: undefined,
                    suggested_sliders: sliders,
                })
            }
            Self::DependencyPlan {
                expressions,
                changed,
                context,
            } => {
                let plan = crate::dependency::DependencyPlan::build(&expressions, &context)?;
                #[derive(Serialize)]
                struct Plan {
                    affected: Vec<String>,
                    plan: crate::dependency::DependencyPlan,
                }
                emit!(Plan {
                    affected: plan.affected(&changed),
                    plan,
                })
            }
            Self::WirtingerDerivative {
                expression,
                variable,
                z: [re, im],
                context,
            } => emit!(calculus::wirtinger_derivative(
                &expression,
                &variable,
                (re, im),
                &context,
            )?),
            Self::Evaluate { source, context } => emit!(expression::evaluate(&source, &context)?),
            Self::Document { document } => emit!(document.evaluate()?),
            Self::Symbolic {
                action,
                source,
                variable,
                context,
                latex,
                interval,
            } => {
                let source = if latex {
                    crate::latex::to_source(&source)?
                } else {
                    source
                };
                if !(interval.0.is_finite() && interval.1.is_finite() && interval.0 < interval.1) {
                    return Err("solve interval must be finite and increasing".into());
                }
                emit!(expression::symbolic::run(
                    &action, &source, &variable, &context, interval
                )?)
            }
            Self::Scene {
                document,
                viewport,
                options,
                latex,
            } => emit_scene!(crate::scene::scene(&document, viewport, options, latex)?),
            Self::PrepareScene { document, latex } => {
                if crate::scene::requires_viewport_preparation(&document, latex) {
                    emit!(serde_json::json!({"fallback": true}))
                } else {
                    emit!(crate::scene::prepare_reusing(&document, latex)?)
                }
            }
            Self::SampleScene {
                prepared,
                ids,
                viewport,
                options,
            } => emit_scene!(crate::scene::sample_selected(
                &prepared,
                ids.as_deref(),
                viewport,
                options
            )?),
            Self::RefineKeyPoints { prepared, points } => {
                emit!(crate::keypoints::refine_key_points(&prepared, &points)?)
            }
            Self::Ode { request } => emit!(crate::ode::solve(&request)?),
            Self::Field { request } => emit!(crate::ode::field(&request)?),
            Self::DomainColoring { request } => emit!(crate::domain_coloring::render(&request)?),
            Self::StateRandomize { mut state, seed } => {
                state.validate()?;
                state.randomize(seed);
                emit!(state)
            }
            Self::TablePlot {
                id,
                table,
                options,
                context,
            } => emit!(table.plot(&id, &options, &context)?),
            Self::StateGraph { state, options } => {
                state.validate()?;
                emit!(state.sample(options)?)
            }
            Self::GraphSource {
                id,
                source,
                viewport,
                options,
                context,
            } => {
                emit!(graphing::sample_source(
                    &id, &source, viewport, options, &context
                )?)
            }
            Self::Graph {
                expressions,
                viewport,
                options,
                context,
            } => emit!(graphing::sample_graphs_with_context(
                &expressions,
                viewport,
                options,
                &context,
            )?),
            Self::Derivative { expression, x } => emit!(calculus::derivative(&expression, x)?),
            Self::Accumulate {
                expression,
                variable,
                start,
                points,
                context,
                options,
            } => emit!(crate::integration::accumulate(
                &expression,
                &variable,
                start,
                &points,
                &context,
                options,
            )?),
            Self::Integrate {
                expression,
                interval,
                tolerance,
            } => emit!(calculus::integrate(&expression, interval, tolerance)?),
            Self::IntegrateAdvanced {
                expression,
                variable,
                bounds: [lower, upper],
                context,
                options,
                breakpoints,
            } => emit!(crate::integration::integrate_with_breakpoints(
                &expression,
                &variable,
                (lower, upper),
                &breakpoints,
                &context,
                options,
            )?),
            Self::Roots {
                expression,
                interval,
                options,
            } => emit!(calculus::roots(&expression, interval, options)?),
            Self::Intersections {
                left,
                right,
                interval,
                options,
            } => emit!(calculus::intersections(&left, &right, interval, options)?),
            Self::Extrema {
                expression,
                interval,
                options,
            } => emit!(calculus::extrema(&expression, interval, options)?),
            Self::Summarize { values } => {
                emit!(statistics::summarize(&values).map_err(|e| e.to_string())?)
            }
            Self::Histogram { values, bins } => {
                emit!(statistics::histogram(&values, bins).map_err(|e| e.to_string())?)
            }
            Self::BoxPlot { values } => {
                emit!(statistics::box_plot(&values).map_err(|e| e.to_string())?)
            }
            Self::Covariance { x, y, sample } => {
                emit!(statistics::covariance(&x, &y, sample).map_err(|e| e.to_string())?)
            }
            Self::Correlation { x, y } => {
                emit!(statistics::correlation(&x, &y).map_err(|e| e.to_string())?)
            }
            Self::Distribution {
                distribution,
                function,
                value,
            } => emit!(
                match function {
                    DistributionFunction::Pdf => statistics::pdf(distribution, value),
                    DistributionFunction::Cdf => statistics::cdf(distribution, value),
                    DistributionFunction::InverseCdf => {
                        statistics::inverse_cdf(distribution, value)
                    }
                }
                .map_err(|e| e.to_string())?,
            ),
            Self::RegressionSource { request } => emit!(crate::fitting::fit(&request)?),
            Self::Regression {
                model,
                x,
                y,
                log_mode,
            } => emit!(
                regression::fit_with_log_mode(model, &x, &y, log_mode).map_err(|e| e.to_string())?,
            ),
            Self::Matrix { matrix, action } => match action {
                MatrixAction::Transpose => emit!(matrix.transpose()),
                MatrixAction::Trace => emit!(matrix.trace()?),
                MatrixAction::Rref { tolerance } => emit!(matrix.rref(tolerance)?),
                MatrixAction::Rank { tolerance } => emit!(matrix.rank(tolerance)?),
                MatrixAction::Select { rows, columns } => {
                    emit!(matrix.select(rows.as_deref(), columns.as_deref())?)
                }
                MatrixAction::Transform { point } => emit!(matrix.transform_point(&point)?),
                MatrixAction::Subtract { other } => emit!(matrix.subtract(&other)?),
                MatrixAction::Determinant => emit!(matrix.determinant()?),
                MatrixAction::Inverse => emit!(matrix.inverse()?),
                MatrixAction::Add { other } => emit!(matrix.add(&other)?),
                MatrixAction::Multiply { other } => emit!(matrix.multiply(&other)?),
                MatrixAction::Scale { factor } => emit!(matrix.scale(factor)?),
                MatrixAction::Power { exponent } => emit!(matrix.power(exponent)?),
                MatrixAction::Solve { rhs } => emit!(matrix.solve(&rhs)?),
            },
            Self::TablePairs { table, x, y } => emit!(table.paired(&x, &y)?),
            Self::TableSort {
                mut table,
                column,
                descending,
            } => {
                table.sort_by(&column, descending)?;
                emit!(table)
            }
            Self::Animate {
                mut slider,
                seconds,
            } => {
                slider.advance(seconds)?;
                emit!(slider)
            }
            Self::Actions { mut state, actions } => {
                interaction::apply_actions(&mut state, &actions)?;
                emit!(state)
            }
            Self::StateActionSource {
                mut state,
                source,
                definitions,
                index,
                dt_ms,
            } => {
                state.validate()?;
                let mut all_definitions = state.action_definitions.clone();
                all_definitions.extend(definitions);
                let environment = crate::action::ActionEnvironment {
                    definitions: all_definitions,
                    context: state.action_context()?,
                };
                let updates = crate::action::run(&source, &environment, index, dt_ms)?;
                state.apply_updates(updates)?;
                emit!(state)
            }
            Self::DynamicSlider {
                slider,
                bounds,
                context,
            } => emit!(bounds.resolve(&slider, &context)?),
            Self::StateValidate { state } => {
                state.validate()?;
                emit!(state)
            }
            Self::StateTick { mut state, seconds } => {
                state.validate()?;
                state.tick(seconds)?;
                emit!(state)
            }
            Self::StateActions { mut state, actions } => {
                state.validate()?;
                state.actions(&actions)?;
                emit!(state)
            }
            Self::Label { label, context } => {
                emit!(crate::labels::resolve_label(&label, &context)?)
            }
            Self::PointLabels {
                label,
                value,
                context,
            } => emit!(crate::labels::resolve_labels_for_value(
                &label, &value, &context,
            )?),
            Self::PolygonTransform { polygon, transform } => emit!(match transform {
                PolygonTransform::Translate { offset } => polygon.translate(offset),
                PolygonTransform::Scale { origin, factor } => polygon.scale(origin, factor),
                PolygonTransform::Rotate { origin, angle } => polygon.rotate(origin, angle),
                PolygonTransform::Reflect { start, end } => polygon.reflect(start, end),
            }?),
            Self::Polygon {
                polygon,
                point,
                triangulate,
            } => {
                polygon.validate()?;
                #[derive(Serialize)]
                struct PolygonResult {
                    area: f64,
                    signed_area: f64,
                    perimeter: f64,
                    centroid: Option<crate::geometry::Vec2>,
                    triangles: Option<Vec<[crate::geometry::Vec2; 3]>>,
                    contains: Option<bool>,
                }
                emit!(PolygonResult {
                    area: polygon.area(),
                    signed_area: polygon.signed_area(),
                    perimeter: polygon.perimeter(),
                    centroid: polygon.centroid(),
                    triangles: if triangulate {
                        Some(polygon.triangulate()?)
                    } else {
                        None
                    },
                    contains: point.map(|p| polygon.contains(p)),
                })
            }
            Self::Statistics { request } => request.execute_to(serializer),
            Self::TableImport {
                source,
                options,
                context,
            } => emit!(crate::table::import_delimited(&source, &options, &context)?),
            Self::TableRecompute { mut table, context } => {
                table.recompute(&context)?;
                emit!(table)
            }
            Self::TableZoomFit {
                table,
                x,
                y,
                padding,
            } => emit!(table.zoom_fit(&x, &y, padding)?),
            Self::Generalize {
                source,
                viewport,
                context,
            } => emit!(crate::generalize::evaluate(&source, &context, viewport)?),
            Self::Differentiate {
                source,
                variable,
                order,
                context,
            } => emit!(expression::differentiate(
                &source, &variable, order, &context,
            )?),
            Self::TableCompute {
                mut table,
                name,
                expression,
                context,
            } => {
                table.compute_column(&name, &expression, &context)?;
                emit!(table)
            }
            Self::TableMove {
                mut table,
                row,
                x,
                y,
                point,
            } => {
                table.move_point(row, &x, &y, point)?;
                emit!(table)
            }
            Self::LatexSource { latex } => emit!(crate::latex::to_source(&latex)?),
            Self::ActionSource {
                source,
                mut environment,
                notebook,
                index,
                dt_ms,
            } => {
                if let Some(mut notebook) = notebook {
                    for row in &mut notebook.expressions {
                        match crate::latex::to_source(&row.source) {
                            Ok(source) => row.source = source,
                            Err(_) => row.disabled = true,
                        }
                    }
                    environment.context = notebook.resolved_context()?;
                }
                emit!(crate::action::run(&source, &environment, index, dt_ms)?)
            }
            Self::Ticker {
                mut ticker,
                elapsed_ms,
                environment,
            } => {
                let updates = ticker.tick(elapsed_ms, &environment)?;
                #[derive(Serialize)]
                struct Result {
                    ticker: crate::action::Ticker,
                    updates: Option<HashMap<String, expression::Value>>,
                }
                emit!(Result { ticker, updates })
            }
            Self::Drag { request } => emit!(crate::drag::solve_drag(&request)?),
            Self::ImageTransform { transform, context } => emit!(transform.evaluate(&context)?),
            Self::Tone { frequency, gain } => emit!(crate::tone::Tone::new(frequency, gain)?),
            Self::Color {
                model,
                channels: [a, b, c],
                opacity,
            } => emit!(match model {
                ColorModel::Rgb => interaction::Color::rgb255(a, b, c, opacity),
                ColorModel::Hsv => interaction::Color::hsv(a, b, c, opacity),
                ColorModel::Okhsv => interaction::Color::okhsv(a, b, c, opacity),
                ColorModel::Oklab => interaction::Color::oklab(a, b, c, opacity),
                ColorModel::Oklch => interaction::Color::oklch(a, b, c, opacity),
            }?),
            Self::ColorHsv { h, s, v, a } => emit!(interaction::Color::hsv(h, s, v, a)?),
        }
    }
}
