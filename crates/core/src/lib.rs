//! Locus calculation engine: parsing, evaluation, symbolic algebra, graphing,
//! statistics, regression and scene sampling. The JSON request API is in `api`.

mod action;
pub mod api;
pub mod calculus;
mod complex;
mod constructions;
mod plots;
mod dependency;
pub mod document;
#[path = "coloring.rs"]
pub mod domain_coloring;
mod drag;
pub mod expression;
mod finite;
mod generalize;
mod geometry;
pub mod graphing;
pub mod diagnostics;
pub mod inference;
pub mod integration;
mod interaction;
mod items;
mod keypoints;
mod labels;
pub mod latex;
pub mod matrix;
mod nonlinear;
pub mod ode;
mod random;
pub mod regression;
mod fitting;
pub mod runtime;
pub mod scene;
pub mod session;
mod special;
pub mod statistics;
mod distributions;
mod table;
mod tone;
mod transform;
