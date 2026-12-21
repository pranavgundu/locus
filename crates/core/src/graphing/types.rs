use crate::plots::PlotValue;
use crate::geometry::Vec3;
use crate::geometry::{Arc, Circle, Line, Polygon, Sphere, Triangle};
use crate::interaction::Color;
use serde::Deserialize;
use serde::Serialize;

pub(super) fn empty_output(id: &str) -> GraphOutput {
    GraphOutput {
        id: id.into(),
        quality: SamplingQuality::Complete,
        segments: vec![],
        points: vec![],
        contours: vec![],
        implicit_shader: None,
        shader_tiles: vec![],
        shader_note: None,
        periodic_lines: vec![],
        inequality_mesh: vec![],
        connected_paths: vec![],
        point_list_join: false,
        polygons: vec![],
        polygon_mesh: vec![],
        boundary_style: None,
        styled_contours: vec![],
        space_segments: vec![],
        points3d: vec![],
        connected_paths3d: vec![],
        surface_triangles: vec![],
        data_plot: None,
        field_segments: vec![],
        vertex_colors: None,
        color: None,
        items: vec![],
    }
}

/// Where one item of a list graph begins in each geometry array, so a list of
/// colors can paint the list item by item.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ItemStart {
    pub segments: usize,
    pub points: usize,
    pub connected_paths: usize,
    pub polygons: usize,
    pub polygon_mesh: usize,
    pub inequality_mesh: usize,
    pub space_segments: usize,
    pub points3d: usize,
    pub connected_paths3d: usize,
    pub surface_triangles: usize,
}

impl ItemStart {
    pub fn of(output: &GraphOutput) -> Self {
        Self {
            segments: output.segments.len(),
            points: output.points.len(),
            connected_paths: output.connected_paths.len(),
            polygons: output.polygons.len(),
            polygon_mesh: output.polygon_mesh.len(),
            inequality_mesh: output.inequality_mesh.len(),
            space_segments: output.space_segments.len(),
            points3d: output.points3d.len(),
            connected_paths3d: output.connected_paths3d.len(),
            surface_triangles: output.surface_triangles.len(),
        }
    }
}

pub(super) fn merge_output(into: &mut GraphOutput, from: GraphOutput) {
    if from.quality == SamplingQuality::Partial {
        into.quality = SamplingQuality::Partial;
    }
    into.segments.extend(from.segments);
    into.points.extend(from.points);
    into.contours.extend(from.contours);
    into.implicit_shader = into.implicit_shader.take().or(from.implicit_shader);
    into.shader_tiles.extend(from.shader_tiles);
    into.shader_note = into.shader_note.take().or(from.shader_note);
    into.periodic_lines.extend(from.periodic_lines);
    into.inequality_mesh.extend(from.inequality_mesh);
    into.connected_paths.extend(from.connected_paths);
    into.polygons.extend(from.polygons);
    into.polygon_mesh.extend(from.polygon_mesh);
    into.styled_contours.extend(from.styled_contours);
    into.space_segments.extend(from.space_segments);
    into.points3d.extend(from.points3d);
    into.connected_paths3d.extend(from.connected_paths3d);
    into.surface_triangles.extend(from.surface_triangles);
    into.boundary_style = into.boundary_style.or(from.boundary_style);
    into.data_plot = into.data_plot.take().or(from.data_plot);
    into.field_segments.extend(from.field_segments);
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Viewport {
    pub x_min: f64,
    pub x_max: f64,
    pub y_min: f64,
    pub y_max: f64,
}

impl Viewport {
    pub fn validate(&self) -> Result<(), String> {
        if ![self.x_min, self.x_max, self.y_min, self.y_max]
            .iter()
            .all(|v| v.is_finite())
        {
            return Err("viewport bounds must be finite".into());
        }
        if self.x_min >= self.x_max || self.y_min >= self.y_max {
            return Err("viewport bounds must have positive width and height".into());
        }
        if !(self.x_max - self.x_min).is_finite() || !(self.y_max - self.y_min).is_finite() {
            return Err("viewport width and height must be finite".into());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum GraphKind {
    Distribution {
        expression: String,
    },
    Function {
        expression: String,
    },
    SlopeField {
        expression: String,
    },
    Gradient {
        expression: String,
    },
    VectorField {
        dx_expression: String,
        dy_expression: String,
    },
    /// `<f(x,y,z), g(x,y,z), h(x,y,z)>`: a field sampled on a grid filling the 3D cube.
    VectorField3d {
        dx_expression: String,
        dy_expression: String,
        dz_expression: String,
    },
    IntegralFamily {
        expression: String,
        variable: String,
    },
    Parametric {
        x_expression: String,
        y_expression: String,
        parameter: String,
        start: f64,
        end: f64,
    },
    ParametricDynamic {
        x_expression: String,
        y_expression: String,
        parameter: String,
        start_expression: String,
        end_expression: String,
    },
    Polar {
        expression: String,
        parameter: String,
        start: f64,
        end: f64,
    },
    PolarDynamic {
        expression: String,
        parameter: String,
        start_expression: String,
        end_expression: String,
    },
    Implicit {
        expression: String,
    },
    Inequality {
        expression: String,
        relation: InequalityRelation,
    },

    PolarInequality {
        expression: String,
        parameter: String,
        relation: InequalityRelation,
    },
    PolarImplicit {
        expression: String,
        parameter: String,
    },
    Region {
        predicate: String,
        boundary_style: BoundaryStyle,
    },
    Points {
        points: Vec<Point>,
    },
    ConnectedPoints {
        points: Vec<Point>,
        style: LineStyle,
        show_points: bool,
        closed: bool,
    },

    ConnectedPointList {
        points: Vec<Option<Point>>,
        style: LineStyle,
        show_points: bool,
        closed: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        join_on_request: bool,
    },
    Polygon {
        vertices: Vec<Point>,
    },
    DataPlot {
        plot: PlotValue,
    },
    Circle {
        circle: Circle,
    },
    Line2d {
        line: Line,
    },
    Line3d {
        line: Line,
    },
    Arc {
        arc: Arc,
    },
    Points3d {
        points: Vec<Vec3>,
    },
    ConnectedPoints3d {
        points: Vec<Option<Vec3>>,
        style: LineStyle,
        show_points: bool,
        closed: bool,
    },
    Segment3d {
        start: Vec3,
        end: Vec3,
    },
    Sphere3d {
        sphere: Sphere,
        color_expression: Option<String>,
    },
    Triangle3d {
        triangle: Triangle,
        color_expression: Option<String>,
    },
    ParametricCurve3d {
        x_expression: String,
        y_expression: String,
        z_expression: String,
        parameter: String,
        start: f64,
        end: f64,
    },
    ParametricSurface3d {
        x_expression: String,
        y_expression: String,
        z_expression: String,
        u_parameter: String,
        v_parameter: String,
        u_start: f64,
        u_end: f64,
        v_start: f64,
        v_end: f64,
        color_expression: Option<String>,
    },
    /// An explicit surface z = f(x, y), meshed as a height field.
    HeightSurface3d {
        expression: String,
    },
    /// `lhs - rhs = 0` in x, y and z, meshed across the whole view cube.
    ImplicitSurface3d {
        expression: String,
        color_expression: Option<String>,
    },
    /// `lhs - rhs` compared with zero in x, y and z: the solid region inside the view cube,
    /// drawn as its boundary surface plus the parts of the cube's faces inside it.
    Inequality3d {
        expression: String,
        relation: InequalityRelation,
    },
    Group {
        items: Vec<GraphKind>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InequalityRelation {
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineStyle {
    Solid,
    Dashed,
    Dotted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BoundaryStyle {
    Solid,
    Dashed,
    Mixed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphExpression {
    pub id: String,
    pub kind: GraphKind,
    #[serde(default = "default_visible")]
    pub visible: bool,
}

fn default_visible() -> bool {
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[derive(Default)]
pub enum SamplingScale {
    #[default]
    Linear,
    Log,
    Symlog,
    Power,
}

/// A set of graph ids.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CpuImplicitIds(Option<&'static [String]>);

impl CpuImplicitIds {
    pub fn contains(&self, id: &str) -> bool {
        self.0.is_some_and(|ids| ids.iter().any(|i| i == id))
    }
    pub fn new(mut ids: Vec<String>) -> Self {
        ids.sort();
        ids.dedup();
        if ids.is_empty() {
            return Self(None);
        }
        static INTERNED: std::sync::Mutex<Vec<&'static [String]>> = std::sync::Mutex::new(Vec::new());
        let mut interned = INTERNED.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(&found) = interned.iter().find(|s| s.iter().eq(ids.iter())) {
            return Self(Some(found));
        }
        let leaked: &'static [String] = Box::leak(ids.into_boxed_slice());
        interned.push(leaked);
        Self(Some(leaked))
    }
}

impl Serialize for CpuImplicitIds {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.unwrap_or(&[]).serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for CpuImplicitIds {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::new(Vec::<String>::deserialize(deserializer)?))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SamplingOptions {
    pub samples: usize,
    pub discontinuity_threshold: f64,
    pub contour_resolution: usize,
    /// Opt in to raster GPU rendering; default preserves contour geometry.
    #[serde(default)]
    pub prefer_implicit_shader: bool,
    /// Graph ids that stay on CPU geometry even when `prefer_implicit_shader` is set.
    #[serde(default)]
    pub cpu_implicit_ids: CpuImplicitIds,
    /// Graph ids whose boundary lines the frontend does not draw (`hideLines`). A fill of such a
    /// graph needs no boundary stroke, so a field with jumps or a strict relation can take the GPU.
    #[serde(default)]
    pub hidden_line_ids: CpuImplicitIds,
    #[serde(default = "default_implicit_surface_resolution")]
    pub implicit_surface_resolution: usize,
    #[serde(default)]
    pub x_scale: SamplingScale,
    #[serde(default = "default_sampling_constant")]
    pub x_scale_constant: f64,
    #[serde(default = "default_sampling_exponent")]
    pub x_scale_exponent: f64,
    /// Logarithmic axes: the viewport and every output coordinate on such an axis are
    /// log₁₀ of the value (see `sampling/axes.rs`).
    #[serde(default)]
    pub log_x: bool,
    #[serde(default)]
    pub log_y: bool,
    /// The 3D view's z bounds. The x and y bounds travel in the viewport; with both of
    /// these absent z spans the same interval as x, as a cube centered on the origin does.
    #[serde(default)]
    pub z_min: Option<f64>,
    #[serde(default)]
    pub z_max: Option<f64>,
}
fn default_sampling_constant() -> f64 {
    1.0
}
fn default_sampling_exponent() -> f64 {
    2.0
}
fn default_implicit_surface_resolution() -> usize {
    24
}
impl Default for SamplingOptions {
    fn default() -> Self {
        Self {
            samples: 1200,
            discontinuity_threshold: 8.0,
            contour_resolution: 180,
            prefer_implicit_shader: false,
            cpu_implicit_ids: CpuImplicitIds::default(),
            hidden_line_ids: CpuImplicitIds::default(),
            implicit_surface_resolution: default_implicit_surface_resolution(),
            x_scale: SamplingScale::Linear,
            x_scale_constant: default_sampling_constant(),
            x_scale_exponent: default_sampling_exponent(),
            log_x: false,
            log_y: false,
            z_min: None,
            z_max: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphOutput {
    pub id: String,
    #[serde(default)]
    pub quality: SamplingQuality,
    pub segments: Vec<Vec<Point>>,
    pub points: Vec<Point>,
    pub contours: Vec<Vec<Point>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub implicit_shader: Option<ImplicitShader>,
    /// World rectangles `[x_min, x_max, y_min, y_max]` outside which the shader draws nothing, proven
    /// by interval arithmetic. Empty: draw the whole view.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shader_tiles: Vec<[f64; 4]>,
    /// Why a graph the GPU could have drawn was drawn on the CPU (a clause that follows
    /// "drawn on the CPU because"). Only set when a shader was asked for and declined.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shader_note: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub periodic_lines: Vec<PeriodicLines>,
    pub inequality_mesh: Vec<[Point; 3]>,
    pub connected_paths: Vec<ConnectedPath>,
    /// For an ordinary point list with holes, these paths are opt-in joins.
    /// Joining the flattened point marks would bridge the holes.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub point_list_join: bool,
    pub polygons: Vec<Polygon>,
    pub polygon_mesh: Vec<[Point; 3]>,
    pub boundary_style: Option<BoundaryStyle>,
    #[serde(default)]
    pub styled_contours: Vec<StyledContour>,
    pub space_segments: Vec<Vec<Vec3>>,
    pub points3d: Vec<Vec3>,
    pub connected_paths3d: Vec<ConnectedPath3d>,
    pub surface_triangles: Vec<SurfaceTriangle3d>,
    pub data_plot: Option<PlotGeometry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub field_segments: Vec<crate::ode::FieldSegment>,
    /// Colors from a row's color field, parallel to the geometry above.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vertex_colors: Option<VertexColors>,
    /// One color for the whole row, from a color field that does not vary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<Rgba>,
    /// Item boundaries of a list graph; engine-side only.
    #[serde(skip)]
    pub items: Vec<ItemStart>,
}

/// `[r, g, b, a]` in 0..1 for one vertex; `NO_COLOR` where the field gave none.
pub type Rgba = [f32; 4];
pub const NO_COLOR: Rgba = [-1.0; 4];

/// One color per vertex of each path (or per point), in the order of the
/// matching `GraphOutput` field. Surface triangles carry theirs in place.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct VertexColors {
    pub segments: Vec<Vec<Rgba>>,
    pub contours: Vec<Vec<Rgba>>,
    pub styled_contours: Vec<Vec<Rgba>>,
    pub connected_paths: Vec<Vec<Rgba>>,
    pub points: Vec<Rgba>,
    pub space_segments: Vec<Vec<Rgba>>,
    pub connected_paths3d: Vec<Vec<Rgba>>,
    pub points3d: Vec<Rgba>,
    /// One color per polygon outline vertex.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub polygons: Vec<Vec<Rgba>>,
    /// One color per filled triangle.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub polygon_mesh: Vec<Rgba>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inequality_mesh: Vec<Rgba>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SamplingQuality {
    #[default]
    Complete,
    Partial,
}

/// A complete family of axis-aligned lines, stored independently of the viewport.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PeriodicLines {
    pub axis: String,
    pub offset: f64,
    pub spacing: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ImplicitShader {
    /// Draw the zero set of `program` (centered evaluator, per-instance constants).
    Expression {
        program: locus_shader::Program,
        /// Restrictions as a 0/1 program (`locus_eval(vec3 p)`, not centered, no constants/phases): a
        /// fragment is kept only where the sample is valid and `v != 0`; others are discarded.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mask: Option<locus_shader::Program>,
        /// The program is a polar field evaluated on a Cartesian grid: its
        /// principal angle jumps across the negative x axis (the atan2 seam).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        polar: bool,
    },
    /// Fill the region where `predicate` holds and stroke each boundary.
    Fill {
        /// 0/1 program (`locus_eval(vec3 p)`, not centered, no constants/phases):
        /// inside iff the sample is valid and `v != 0`; an invalid sample is outside.
        predicate: locus_shader::Program,
        /// Zero-set programs (centered evaluators) stroked over the fill.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        boundaries: Vec<FillBoundary>,
    },
}

/// A boundary stroke of an `ImplicitShader::Fill`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FillBoundary {
    pub program: locus_shader::Program,
    /// Stroke style of this boundary; absent means the graph's `boundary_style`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<BoundaryStyle>,
    /// The restriction groups ({x>0}) as a mask program, like `ImplicitShader::Expression::mask`: the stroke
    /// is kept only where the sample is valid and `v != 0`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mask: Option<locus_shader::Program>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StyledContour {
    pub points: Vec<Point>,
    pub style: BoundaryStyle,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SurfaceTriangle3d {
    pub vertices: [Vec3; 3],
    pub colors: Option<[Color; 3]>,
    /// Unit surface normals at the vertices, when the surface can give them exactly
    /// (the gradient of an implicit field). Absent, the renderer averages face normals.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normals: Option<[Vec3; 3]>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConnectedPath {
    pub points: Vec<Point>,
    pub style: LineStyle,
    pub show_points: bool,
    pub closed: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConnectedPath3d {
    pub points: Vec<Vec3>,
    pub style: LineStyle,
    pub show_points: bool,
    pub closed: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "geometry", rename_all = "snake_case")]
pub enum PlotGeometry {
    Histogram {
        bars: Vec<PlotBar>,
    },
    DotPlot {
        stacks: Vec<PlotStackGeometry>,
        bin_width: f64,
    },
    BoxPlot {
        box_plot: PlotBoxGeometry,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PlotBar {
    pub lower: f64,
    pub upper: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PlotStackGeometry {
    pub x: f64,
    pub count: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlotBoxGeometry {
    pub min: f64,
    pub q1: f64,
    pub median: f64,
    pub q3: f64,
    pub max: f64,
    pub lower_fence: f64,
    pub upper_fence: f64,
    pub y: f64,
    pub box_height: f64,
    pub outliers: Vec<f64>,
}
