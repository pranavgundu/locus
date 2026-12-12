//! JSON protocol, request dispatch, and response serialization.

mod dispatch;
pub mod packed;
mod request;
mod serialization;
mod stack;
#[cfg(test)]
mod tests;

pub use stack::{STACK_BYTES, on_engine_stack, on_interactive_stack};
pub use request::{ColorModel, DistributionFunction, MatrixAction, PolygonTransform, Request};
pub use serialization::{
    check_request_size, compile_shader_json, execute_json, execute_json_bytes, parse_request, response_json,
    serialize_response,
};
