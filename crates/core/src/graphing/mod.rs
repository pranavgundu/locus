//! Graph classification, sampling strategies, and output geometry.

mod curves;
mod geometry;
mod implicit;
mod limits;
mod meshes;
mod parametric;
mod restrictions;
mod sampling;
mod shader;
mod source;
mod surfaces;
mod syntax;
#[cfg(test)]
mod tests;
mod types;
mod validation;
mod colors;

use curves::{
    accumulation_graph_spec, adaptive_function_points, RefineScratch, flush_segment, function_domain_edge,
    function_evaluation_limit, push_curve_point, recover_function_interval, sample_x_values,
};
use geometry::{
    ColorField, HEIGHT_FIELD_GRID, SPACE_FIELD_GRID, clipped_line, convert_plot_geometry, eval_color,
    field_arrows_3d, field_arrows_in_space, gradient_arrows_3d,
};
use implicit::{boolean_contours, contour, polar_contour, stitch};
pub(crate) use limits::MAX_BROADCAST_CURVES;
use limits::{
    MAX_CONTOUR_CELLS, MAX_CONTOUR_PHASE, MAX_EXPRESSIONS,
    MAX_POINTS_PER_ROW, MAX_SAMPLES, MAX_TOTAL_EVALUATIONS, MAX_TOTAL_POINTS,
};
use meshes::clipped_inequality_mesh;
use parametric::{
    angle_from_cartesian, parameter_may_enter, parameter_programs, polar_point, polar_programs,
    sample_parameter_curve_bounded, valid_interval,
};
pub(crate) use restrictions::{
    RestrictedExpression, compile_restricted, eval_function_point, eval_restricted, restricted_value,
};
use restrictions::{
    eval_boolean_restricted, eval_function_point_with, restricted_value_with, eval_compiled, split_condition_or, split_restrictions,
};
pub use sampling::{sample_graphs, sample_graphs_with_context, sample_source};
#[allow(unused_imports)]
use shader::{expression_shader_for, inequality_shader_for, polar_shader_for, region_shader_for};
pub use source::classify_source;
use source::generalized_points;
use surfaces::{clip_to_region, height_surface, implicit_surface, sphere_mesh};
pub(crate) use syntax::before_bindings;
pub(crate) use syntax::{is_relation, replace_identifier};
pub(crate) use syntax::literal_list_items;
pub(crate) use syntax::source_has_identifier as source_mentions;
use syntax::{
    detect_parameter, find_comparison, has_top_level_logic, reduce_polar_period,
    region_boundary_constraints, source_has_identifier, split_call_arguments,
    split_point_pair, split_point_triple, top_level_comparisons, wrapped_call,
};
pub use types::{
    BoundaryStyle, ConnectedPath, ConnectedPath3d, CpuImplicitIds, FillBoundary, GraphExpression, GraphKind, GraphOutput,
    ImplicitShader, InequalityRelation, LineStyle, PeriodicLines, PlotBar, PlotBoxGeometry,
    PlotGeometry, PlotStackGeometry, Point, SamplingOptions, SamplingQuality, SamplingScale,
    StyledContour, SurfaceTriangle3d, VertexColors, Viewport,
};
use types::{empty_output, merge_output};
use validation::{checked_options, validate_graph_symbols};
pub use colors::{apply_color_field, expand_definitions};
pub(crate) use colors::expand_definitions_except;
