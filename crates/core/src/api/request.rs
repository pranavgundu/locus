use crate::calculus;
use crate::document;
use crate::expression;
use crate::graphing;
use crate::interaction;
use crate::matrix::Matrix;
use crate::regression;
use crate::statistics;
use crate::table;
use serde::Deserialize;
use serde::Serialize;
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case")]
pub enum Request {
    /// Every callable function with its signature and a one-line description.
    Catalog,
    /// Reusable scalar GLSL compiler; no graph classification or rendering required.
    CompileShader {
        source: String,
        inputs: Vec<String>,
        #[serde(default)]
        context: expression::Context,
    },
    Analyze {
        source: String,
        #[serde(default)]
        context: expression::Context,
    },
    DependencyPlan {
        expressions: HashMap<String, String>,
        changed: Vec<String>,
        #[serde(default)]
        context: expression::Context,
    },
    WirtingerDerivative {
        expression: String,
        variable: String,
        z: [f64; 2],
        #[serde(default)]
        context: expression::Context,
    },
    Evaluate {
        source: String,
        #[serde(default)]
        context: expression::Context,
    },
    Document {
        document: document::Document,
    },
    Symbolic {
        action: expression::symbolic::Operation,
        source: String,
        #[serde(default = "default_variable")]
        variable: String,
        #[serde(default)]
        context: expression::Context,
        #[serde(default)]
        latex: bool,
        #[serde(default = "default_solve_interval")]
        interval: (f64, f64),
    },
    Ode {
        #[serde(flatten)]
        request: crate::ode::OdeRequest,
    },
    Field {
        #[serde(flatten)]
        request: crate::ode::FieldRequest,
    },
    DomainColoring {
        #[serde(flatten)]
        request: crate::domain_coloring::DomainColoringRequest,
    },
    Scene {
        document: document::Document,
        viewport: graphing::Viewport,
        #[serde(default)]
        options: graphing::SamplingOptions,
        #[serde(default)]
        latex: bool,
    },
    PrepareScene {
        document: document::Document,
        #[serde(default)]
        latex: bool,
    },
    SampleScene {
        prepared: crate::scene::PreparedScene,
        /// Rows to sample; all of them when absent. Lets hosts reuse one whole
        /// prepared document for tiles and selections instead of subset copies.
        #[serde(default)]
        ids: Option<Vec<String>>,
        viewport: graphing::Viewport,
        #[serde(default)]
        options: graphing::SamplingOptions,
    },
    /// Exact positions for key points found on sampled `y = f(x)` curves.
    RefineKeyPoints {
        prepared: crate::scene::PreparedScene,
        points: Vec<crate::keypoints::KeyPointQuery>,
    },
    GraphSource {
        id: String,
        source: String,
        viewport: graphing::Viewport,
        #[serde(default)]
        options: graphing::SamplingOptions,
        #[serde(default)]
        context: expression::Context,
    },
    Graph {
        expressions: Vec<graphing::GraphExpression>,
        viewport: graphing::Viewport,
        #[serde(default)]
        options: graphing::SamplingOptions,
        #[serde(default)]
        context: expression::Context,
    },
    StateRandomize {
        state: crate::session::CalculatorState,
        seed: Option<u64>,
    },
    TablePlot {
        id: String,
        table: table::Table,
        #[serde(default)]
        options: table::TablePlotOptions,
        #[serde(default)]
        context: expression::Context,
    },
    StateGraph {
        state: crate::session::CalculatorState,
        #[serde(default)]
        options: graphing::SamplingOptions,
    },
    Derivative {
        expression: String,
        x: f64,
    },
    Integrate {
        expression: String,
        interval: calculus::Interval,
        tolerance: f64,
    },
    IntegrateAdvanced {
        expression: String,
        variable: String,
        bounds: [crate::integration::Bound; 2],
        #[serde(default)]
        context: expression::Context,
        #[serde(default)]
        options: crate::integration::IntegrationOptions,
        #[serde(default)]
        breakpoints: Vec<f64>,
    },
    Accumulate {
        expression: String,
        variable: String,
        start: crate::integration::Bound,
        points: Vec<f64>,
        #[serde(default)]
        context: expression::Context,
        #[serde(default)]
        options: crate::integration::IntegrationOptions,
    },
    Roots {
        expression: String,
        interval: calculus::Interval,
        #[serde(default)]
        options: calculus::RootOptions,
    },
    Intersections {
        left: String,
        right: String,
        interval: calculus::Interval,
        #[serde(default)]
        options: calculus::RootOptions,
    },
    Extrema {
        expression: String,
        interval: calculus::Interval,
        #[serde(default)]
        options: calculus::RootOptions,
    },
    Summarize {
        values: Vec<f64>,
    },
    Histogram {
        values: Vec<f64>,
        bins: usize,
    },
    BoxPlot {
        values: Vec<f64>,
    },
    Covariance {
        x: Vec<f64>,
        y: Vec<f64>,
        #[serde(default)]
        sample: bool,
    },
    Correlation {
        x: Vec<f64>,
        y: Vec<f64>,
    },
    Distribution {
        distribution: statistics::Distribution,
        function: DistributionFunction,
        value: f64,
    },
    RegressionSource {
        request: crate::fitting::RegressionSourceRequest,
    },
    Regression {
        model: regression::RegressionModel,
        x: Vec<f64>,
        y: Vec<f64>,
        #[serde(default)]
        log_mode: bool,
    },
    Matrix {
        matrix: Matrix,
        action: MatrixAction,
    },
    TablePairs {
        table: table::Table,
        x: String,
        y: String,
    },
    TableSort {
        table: table::Table,
        column: String,
        #[serde(default)]
        descending: bool,
    },
    Animate {
        slider: interaction::Slider,
        seconds: f64,
    },
    Actions {
        state: HashMap<String, expression::Value>,
        actions: Vec<interaction::Assignment>,
    },
    StateActionSource {
        state: crate::session::CalculatorState,
        source: String,
        #[serde(default)]
        definitions: HashMap<String, crate::action::ActionDefinition>,
        index: Option<usize>,
        dt_ms: Option<f64>,
    },
    DynamicSlider {
        slider: interaction::Slider,
        bounds: interaction::DynamicBounds,
        #[serde(default)]
        context: expression::Context,
    },
    StateValidate {
        state: crate::session::CalculatorState,
    },
    StateTick {
        state: crate::session::CalculatorState,
        seconds: f64,
    },
    StateActions {
        state: crate::session::CalculatorState,
        actions: Vec<interaction::Assignment>,
    },
    Polygon {
        polygon: crate::geometry::Polygon,
        point: Option<crate::geometry::Vec2>,
        #[serde(default)]
        triangulate: bool,
    },
    PolygonTransform {
        polygon: crate::geometry::Polygon,
        transform: PolygonTransform,
    },
    Label {
        label: crate::labels::LabelSpec,
        #[serde(default)]
        context: expression::Context,
    },
    PointLabels {
        label: crate::labels::LabelSpec,
        value: expression::Value,
        #[serde(default)]
        context: expression::Context,
    },
    Statistics {
        request: crate::distributions::StatisticsRequest,
    },
    TableImport {
        source: String,
        #[serde(default)]
        options: crate::table::ImportOptions,
        #[serde(default)]
        context: expression::Context,
    },
    TableRecompute {
        table: crate::table::Table,
        #[serde(default)]
        context: expression::Context,
    },
    TableZoomFit {
        table: crate::table::Table,
        x: String,
        y: String,
        padding: f64,
    },
    Generalize {
        source: String,
        viewport: graphing::Viewport,
        #[serde(default)]
        context: expression::Context,
    },
    Differentiate {
        source: String,
        variable: String,
        order: usize,
        #[serde(default)]
        context: expression::Context,
    },
    TableCompute {
        table: crate::table::Table,
        name: String,
        expression: String,
        #[serde(default)]
        context: expression::Context,
    },
    TableMove {
        table: crate::table::Table,
        row: usize,
        x: String,
        y: String,
        point: [f64; 2],
    },
    /// Calculator LaTeX translated to engine source, e.g. for running an action row.
    LatexSource {
        latex: String,
    },
    ActionSource {
        source: String,
        #[serde(default)]
        environment: crate::action::ActionEnvironment,
        notebook: Option<document::Document>,
        index: Option<usize>,
        dt_ms: Option<f64>,
    },
    Ticker {
        ticker: crate::action::Ticker,
        elapsed_ms: f64,
        #[serde(default)]
        environment: crate::action::ActionEnvironment,
    },
    Drag {
        request: crate::drag::DragRequest,
    },
    ImageTransform {
        transform: crate::items::ImageTransform,
        #[serde(default)]
        context: expression::Context,
    },
    Tone {
        frequency: f64,
        gain: f64,
    },
    Color {
        model: ColorModel,
        channels: [f64; 3],
        opacity: f64,
    },
    ColorHsv {
        h: f64,
        s: f64,
        v: f64,
        a: f64,
    },
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DistributionFunction {
    Pdf,
    Cdf,
    InverseCdf,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum MatrixAction {
    Transpose,
    Trace,
    Rref {
        tolerance: f64,
    },
    Rank {
        tolerance: f64,
    },
    Select {
        rows: Option<Vec<usize>>,
        columns: Option<Vec<usize>>,
    },
    Transform {
        point: Vec<f64>,
    },
    Subtract {
        other: Matrix,
    },
    Determinant,
    Inverse,
    Add {
        other: Matrix,
    },
    Multiply {
        other: Matrix,
    },
    Scale {
        factor: f64,
    },
    Power {
        exponent: i32,
    },
    Solve {
        rhs: Matrix,
    },
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColorModel {
    Rgb,
    Hsv,
    Okhsv,
    Oklab,
    Oklch,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PolygonTransform {
    Translate {
        offset: crate::geometry::Vec2,
    },
    Scale {
        origin: crate::geometry::Vec2,
        factor: f64,
    },
    Rotate {
        origin: crate::geometry::Vec2,
        angle: f64,
    },
    Reflect {
        start: crate::geometry::Vec2,
        end: crate::geometry::Vec2,
    },
}
fn default_variable() -> String {
    "x".into()
}

fn default_solve_interval() -> (f64, f64) {
    (-100.0, 100.0)
}
