use super::Request;
use serde::Serialize;

/// Serialize a typed response with the same finite-number checks as the JSON API.
pub fn serialize_response<T: Serialize>(value: &T) -> Result<serde_json::Value, String> {
    json(value)
}

pub(super) fn json<T: Serialize>(value: T) -> Result<serde_json::Value, String> {
    crate::finite::validate(&value)?;
    serde_json::to_value(value).map_err(|e| e.to_string())
}
pub fn execute_json(request: &str) -> Result<String, String> {
    let request = parse_request(request)?;
    // Evaluation recurses as deep as `expression/limits.rs` allows for an engine
    // stack (`STACK_BYTES`), and a request's parallel work runs on rayon threads, whose
    // default stack is smaller: a recursion that never ends, like `r(n)=n r(n-1)` plotted
    // at a negative integer, reached the depth limit and overflowed such a thread.
    super::on_engine_stack(|| {
        let mut bytes = Vec::new();
        request.execute_to(&mut serde_json::Serializer::new(&mut bytes))?;
        String::from_utf8(bytes).map_err(|e| e.to_string())
    })
}
/// `execute_json` for a request already parsed, as bytes. Runs on the caller's
/// stack (hosts pick one with `on_engine_stack` / `on_interactive_stack`).
pub fn execute_json_bytes(request: Request) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    request.execute_to(&mut serde_json::Serializer::new(&mut bytes))?;
    Ok(bytes)
}
/// Convenience boundary for non-graph WASM consumers.
pub fn compile_shader_json(
    source: &str,
    inputs: &[String],
    context_json: &str,
) -> Result<String, String> {
    let context = serde_json::from_str(context_json).map_err(|e| e.to_string())?;
    Request::CompileShader {
        source: source.into(),
        inputs: inputs.to_vec(),
        context,
    }
    .execute()
    .and_then(|result| serde_json::to_string(&result).map_err(|e| e.to_string()))
}

/// Serialize a concrete result without an intermediate JSON value tree.
pub fn response_json<T: Serialize>(value: &T) -> Result<String, String> {
    crate::finite::validate(value)?;
    serde_json::to_string(value).map_err(|e| e.to_string())
}

pub fn check_request_size(source: &str) -> Result<(), String> {
    if source.len() > 4 * 1024 * 1024 {
        Err("Request exceeds 4 MiB".into())
    } else {
        Ok(())
    }
}

pub fn parse_request(source: &str) -> Result<Request, String> {
    check_request_size(source)?;
    serde_json::from_str(source).map_err(|e| format!("Invalid backend request: {e}"))
}
