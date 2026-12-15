//! WebAssembly bindings for `locus-core`: the JSON engine entry point, shader
//! compilation and the resident scene session used by the browser worker pool.

use std::sync::Mutex;

use wasm_bindgen::prelude::*;

use locus_core::api::packed;

/// What the last panic said. The release build aborts on a panic, which reaches JavaScript only
/// as an opaque "unreachable" trap, so the hook keeps the message for the worker to read.
static LAST_PANIC: Mutex<Option<String>> = Mutex::new(None);

#[wasm_bindgen(start)]
fn start() {
    std::panic::set_hook(Box::new(|info| {
        if let Ok(mut slot) = LAST_PANIC.lock() {
            *slot = Some(info.to_string());
        }
    }));
}

/// The message of the panic that stopped this instance, if one did. The instance cannot be used
/// afterwards; callers read this to say why before discarding it.
#[wasm_bindgen]
pub fn last_panic() -> Option<String> {
    LAST_PANIC.lock().ok().and_then(|slot| slot.clone())
}

#[wasm_bindgen]
pub fn engine(request: &str) -> Result<String, JsValue> {
    locus_core::api::execute_json(request).map_err(|error| JsValue::from_str(&error))
}

/// Compile a scalar expression for use by other WebGL applications.
/// `context_json` follows the existing expression Context schema.
#[wasm_bindgen]
pub fn compile_shader(
    source: &str,
    inputs: Vec<String>,
    context_json: &str,
) -> Result<String, JsValue> {
    locus_core::api::compile_shader_json(source, &inputs, context_json)
        .map_err(|e| JsValue::from_str(&e))
}

/// An owned document in WASM memory. Explicitly free when replacing a document.
#[wasm_bindgen]
pub struct SceneSession {
    inner: locus_core::runtime::SceneSession,
}
#[wasm_bindgen]
impl SceneSession {
    #[wasm_bindgen(constructor)]
    pub fn new(prepared_json: &str) -> Result<SceneSession, JsValue> {
        Ok(Self {
            inner: locus_core::runtime::SceneSession::from_json(prepared_json)
                .map_err(|e| JsValue::from_str(&e))?,
        })
    }
    /// Becomes the plan in `prepared_json`; returns the delta from the previous plan as
    /// JSON, or an empty string when sending the whole plan is as cheap.
    pub fn replace(&mut self, prepared_json: &str) -> Result<String, JsValue> {
        self.inner
            .replace_from_json(prepared_json)
            .map_err(|e| JsValue::from_str(&e))
    }
    /// Applies a delta computed against exactly the plan this session holds.
    pub fn apply_delta(&mut self, delta_json: &str) -> Result<(), JsValue> {
        self.inner
            .apply_delta_json(delta_json)
            .map_err(|e| JsValue::from_str(&e))
    }
    pub fn sample(
        &self,
        ids_json: &str,
        x_min: f64,
        x_max: f64,
        y_min: f64,
        y_max: f64,
        options_json: &str,
    ) -> Result<String, JsValue> {
        self.inner
            .sample_json(
                ids_json,
                locus_core::graphing::Viewport {
                    x_min,
                    x_max,
                    y_min,
                    y_max,
                },
                options_json,
            )
            .map_err(|e| JsValue::from_str(&e))
    }
}

/// A sampled scene with its geometry in flat buffers (see `packed.rs`).
/// Each part is taken once; free it when done.
#[wasm_bindgen]
pub struct PackedScene {
    inner: packed::Packed,
}
#[wasm_bindgen]
impl PackedScene {
    /// The scene without its geometry runs.
    pub fn json(&mut self) -> String {
        std::mem::take(&mut self.inner.json)
    }
    /// Per row: where each geometry run lives in the buffers.
    pub fn layout(&mut self) -> String {
        std::mem::take(&mut self.inner.layout)
    }
    pub fn take_f64(&mut self) -> Vec<f64> {
        std::mem::take(&mut self.inner.f64s)
    }
    pub fn take_f32(&mut self) -> Vec<f32> {
        std::mem::take(&mut self.inner.f32s)
    }
}

#[wasm_bindgen]
impl SceneSession {
    /// `sample`, with geometry returned as buffers instead of JSON text.
    pub fn sample_packed(
        &self,
        ids_json: &str,
        x_min: f64,
        x_max: f64,
        y_min: f64,
        y_max: f64,
        options_json: &str,
    ) -> Result<PackedScene, JsValue> {
        let error = |e: String| JsValue::from_str(&e);
        locus_core::api::check_request_size(ids_json).map_err(error)?;
        locus_core::api::check_request_size(options_json).map_err(error)?;
        let ids: Vec<String> = serde_json::from_str(ids_json)
            .map_err(|e| error(format!("Invalid row selection: {e}")))?;
        let options = if options_json.is_empty() {
            locus_core::graphing::SamplingOptions::default()
        } else {
            serde_json::from_str(options_json)
                .map_err(|e| error(format!("Invalid sampling options: {e}")))?
        };
        let viewport = locus_core::graphing::Viewport {
            x_min,
            x_max,
            y_min,
            y_max,
        };
        let scene = self.inner.sample(Some(&ids), viewport, options).map_err(error)?;
        Ok(PackedScene {
            inner: packed::pack(scene).map_err(error)?,
        })
    }
}

/// Benchmark hook: evaluate `source` (a scalar expression of `x`) over `lanes` samples
/// `blocks` times through the block interpreter and return a checksum of the results
/// (so the work cannot be elided). Errors if the expression has no fast program.
#[wasm_bindgen]
pub fn bench_block(source: &str, lanes: u32, blocks: u32) -> Result<f64, JsValue> {
    use locus_core::expression::{Context, FastProgram, compile};
    let expression = compile(source).map_err(|e| JsValue::from_str(&e))?;
    let program = FastProgram::compile(&expression, &["x"], &[], &Context::default())
        .ok_or_else(|| JsValue::from_str("expression has no fast program"))?;
    let n = lanes as usize;
    let xs: Vec<f64> = (0..n).map(|i| -4.0 + 8.0 * i as f64 / n as f64).collect();
    let mut out = vec![0.0; n];
    let mut valid = vec![false; n];
    let mut sum = 0.0;
    for _ in 0..blocks {
        program.eval_block(&[&xs], &mut out, &mut valid);
        sum += out.iter().filter(|v| !v.is_nan()).sum::<f64>();
    }
    Ok(sum)
}

/// Evaluate `source` at each `x` through the block interpreter; undefined lanes are NaN.
/// Used to compare the plain and SIMD builds bit for bit.
#[wasm_bindgen]
pub fn eval_block_bits(source: &str, xs: &[f64]) -> Result<Vec<f64>, JsValue> {
    use locus_core::expression::{Context, FastProgram, compile};
    let expression = compile(source).map_err(|e| JsValue::from_str(&e))?;
    let program = FastProgram::compile(&expression, &["x"], &[], &Context::default())
        .ok_or_else(|| JsValue::from_str("expression has no fast program"))?;
    let mut out = vec![0.0; xs.len()];
    let mut valid = vec![false; xs.len()];
    program.eval_block(&[xs], &mut out, &mut valid);
    Ok(out)
}
