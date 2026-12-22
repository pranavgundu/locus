//! Desktop host: runs engine requests on native threads with cancellation and
//! keeps the most recently prepared scene so camera moves only resample it.

mod close;
mod save;

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use locus_core::api::{self, Request};
use locus_core::scene::{self, PreparedScene, RowCache};

/// Cancellations that arrive before their request are remembered up to this many.
const EARLY_CANCELLATION_LIMIT: usize = 128;

#[derive(Default)]
struct Requests {
    running: HashMap<String, Arc<AtomicBool>>,
    early_cancellations: VecDeque<String>,
}

impl Requests {
    fn start(&mut self, id: &str) -> Arc<AtomicBool> {
        let cancelled = self
            .early_cancellations
            .iter()
            .position(|pending| pending == id);
        if let Some(index) = cancelled {
            self.early_cancellations.remove(index);
        }
        let token = Arc::new(AtomicBool::new(cancelled.is_some()));
        self.running.insert(id.to_owned(), token.clone());
        token
    }

    fn cancel(&mut self, id: String) {
        if let Some(token) = self.running.get(&id) {
            token.store(true, Ordering::Relaxed);
        } else if !self.early_cancellations.contains(&id) {
            // Tauri can schedule the cancel handler before the matching engine
            // handler. Keep a bounded record of these out-of-order messages.
            self.early_cancellations.push_back(id);
            if self.early_cancellations.len() > EARLY_CANCELLATION_LIMIT {
                self.early_cancellations.pop_front();
            }
        }
    }
}

/// The last prepared scene, keyed by its serialized document.
type SceneCache = Arc<Mutex<Option<(String, Arc<PreparedScene>)>>>;

#[derive(Default)]
struct EngineState {
    // Immutable prepared scenes may be sampled by multiple CPU tasks. Hold the
    // lock only for cache lookup/replacement, never for preparation or sampling.
    scene: SceneCache,
    /// Sampled rows of earlier scenes: a scene whose plan changed in a few rows
    /// samples only those (see `scene::sample_cached_with_cancel`).
    rows: Arc<Mutex<RowCache>>,
    requests: Mutex<Requests>,
}

fn lock_error(error: impl std::fmt::Display) -> String {
    error.to_string()
}

#[tauri::command]
fn cancel_engine(request_id: String, state: tauri::State<'_, EngineState>) -> Result<(), String> {
    state
        .requests
        .lock()
        .map_err(lock_error)?
        .cancel(request_id);
    Ok(())
}

#[tauri::command]
async fn engine(
    request: String,
    request_id: Option<String>,
    state: tauri::State<'_, EngineState>,
) -> Result<tauri::ipc::Response, String> {
    api::check_request_size(&request)?;
    let cache = state.scene.clone();
    let rows = state.rows.clone();
    let token = match &request_id {
        Some(id) => Some(state.requests.lock().map_err(lock_error)?.start(id)),
        None => None,
    };
    let result = tauri::async_runtime::spawn_blocking(move || {
        let check = || match &token {
            Some(token) if token.load(Ordering::Relaxed) => Err("Calculation cancelled".to_owned()),
            _ => Ok(()),
        };
        check()?;
        let request = api::parse_request(&request)?;
        // Short requests get their own small pool so they never queue behind a long scene.
        if is_heavy(&request) {
            api::on_engine_stack(|| run(request, &cache, &rows, &check))
        } else {
            api::on_interactive_stack(|| run(request, &cache, &rows, &check))
        }
    })
    .await;
    if let Some(id) = request_id {
        state
            .requests
            .lock()
            .map_err(lock_error)?
            .running
            .remove(&id);
    }
    // Every response is one binary frame (see `api::packed`): the JSON text, and for scenes the geometry runs
    // as raw number buffers instead of JSON text.
    result
        .map_err(|error| format!("Backend task failed: {error}"))?
        .map(tauri::ipc::Response::new)
}

/// Whether a request can run for long: scenes and graphs, but also whole-document evaluation,
/// root/extremum/intersection search, numerical integration, ODEs.
fn is_heavy(request: &Request) -> bool {
    !matches!(
        request,
        Request::CompileShader { .. }
            | Request::Analyze { .. }
            | Request::DependencyPlan { .. }
            | Request::WirtingerDerivative { .. }
            | Request::Evaluate { .. }
            | Request::GraphSource { .. }
            | Request::StateRandomize { .. }
            | Request::Derivative { .. }
            | Request::Differentiate { .. }
            | Request::Summarize { .. }
            | Request::Histogram { .. }
            | Request::BoxPlot { .. }
            | Request::Covariance { .. }
            | Request::Correlation { .. }
            | Request::Distribution { .. }
            | Request::RegressionSource { .. }
            | Request::Matrix { .. }
            | Request::TablePairs { .. }
            | Request::TableSort { .. }
            | Request::Actions { .. }
            | Request::StateActionSource { .. }
            | Request::DynamicSlider { .. }
            | Request::StateValidate { .. }
            | Request::StateTick { .. }
            | Request::StateActions { .. }
            | Request::Polygon { .. }
            | Request::PolygonTransform { .. }
            | Request::Label { .. }
            | Request::PointLabels { .. }
            | Request::Statistics { .. }
            | Request::TableImport { .. }
            | Request::TableZoomFit { .. }
            | Request::Generalize { .. }
            | Request::TableMove { .. }
            | Request::LatexSource { .. }
            | Request::ActionSource { .. }
            | Request::Ticker { .. }
            | Request::Drag { .. }
            | Request::Tone { .. }
            | Request::Color { .. }
            | Request::ColorHsv { .. }
    )
}

fn run(
    request: Request,
    cache: &SceneCache,
    rows: &Mutex<RowCache>,
    check: &(impl Fn() -> Result<(), String> + Sync),
) -> Result<Vec<u8>, String> {
    match request {
        Request::Scene {
            document,
            viewport,
            options,
            latex,
        } => {
            if scene::requires_viewport_preparation(&document, latex) {
                let output = scene::scene_with_cancel(&document, viewport, options, latex, check)?;
                return api::packed::pack_contained(output).map(api::packed::Packed::into_frame);
            }
            let key = serde_json::to_value((&document, latex))
                .map_err(lock_error)?
                .to_string();
            // Read/cache only while locked. Preparing an expensive old document
            // must not block newer documents or sampling already prepared state.
            let hit = cache
                .lock()
                .map_err(lock_error)?
                .as_ref()
                .filter(|(previous, _)| previous == &key)
                .map(|(_, prepared)| prepared.clone());
            let prepared = match hit {
                Some(prepared) => prepared,
                None => {
                    let prepared = Arc::new(scene::prepare_reusing(&document, latex)?);
                    check()?;
                    *cache.lock().map_err(lock_error)? = Some((key, prepared.clone()));
                    prepared
                }
            };
            let output = scene::sample_cached_with_cancel(&prepared, viewport, options, check, rows)?;
            api::packed::pack_contained(output).map(api::packed::Packed::into_frame)
        }
        Request::SampleScene {
            prepared,
            ids,
            viewport,
            options,
        } => {
            let output =
                scene::sample_selected_with_cancel(&prepared, ids.as_deref(), viewport, options, check)?;
            api::packed::pack_contained(output).map(api::packed::Packed::into_frame)
        }
        request => {
            // Straight to JSON text: no intermediate `serde_json::Value` tree.
            let output = api::execute_json_bytes(request)?;
            check()?;
            Ok(api::packed::frame_json(&output))
        }
    }
}

/// Graph files the OS asked the app to open (file association, "Open with", drag onto the icon)
/// that the page has not collected yet. See `take_opened_graphs`.
#[derive(Default)]
struct OpenedGraphs(Mutex<Vec<PathBuf>>);

/// Largest graph file read; matches MAX_BYTES in src/io/files.ts.
const MAX_GRAPH_BYTES: u64 = 128 * 1024 * 1024;

/// The graph files (`.locus`, or the older `.locus.json`) among `args` (the command line on Windows and Linux, where the OS
/// starts the app with the path as an argument).
fn graph_paths(args: impl IntoIterator<Item = String>) -> Vec<PathBuf> {
    args.into_iter()
        .filter(|arg| {
            let arg = arg.to_ascii_lowercase();
            arg.ends_with(".locus") || arg.ends_with(".locus.json")
        })
        .map(PathBuf::from)
        .collect()
}

/// The text of the graph files opened from outside the app, once. The page parses them with the
/// same reader as File > Open; an unreadable or oversized file is an error string, not a panic.
#[tauri::command]
fn take_opened_graphs(state: tauri::State<'_, OpenedGraphs>) -> Vec<Result<String, String>> {
    let paths = std::mem::take(&mut *state.0.lock().unwrap_or_else(|e| e.into_inner()));
    paths.iter().map(|path| read_graph(path)).collect()
}

fn read_graph(path: &Path) -> Result<String, String> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let meta = std::fs::metadata(path).map_err(|e| format!("{name}: {e}"))?;
    if meta.len() > MAX_GRAPH_BYTES {
        return Err(format!("{name}: too large to be a graph"));
    }
    std::fs::read_to_string(path).map_err(|e| format!("{name}: {e}"))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run_app() {
    let builder = tauri::Builder::default()
        // Used from Rust only (`save_file`), so the page is granted none of its commands.
        .plugin(tauri_plugin_dialog::init())
        .manage(close::Closing::default())
        .on_window_event(close::on_window_event)
        .manage(EngineState::default())
        .manage(OpenedGraphs(Mutex::new(graph_paths(std::env::args().skip(1)))))
        .invoke_handler(tauri::generate_handler![
            engine,
            cancel_engine,
            take_opened_graphs,
            save::save_file,
            close::finish_close
        ]);
    // macOS quits from its menu without asking the windows, so Quit there has to be our own.
    #[cfg(target_os = "macos")]
    let builder = builder.menu(close::menu).on_menu_event(close::on_menu_event);
    let app = builder
        .build(tauri::generate_context!())
        .expect("error while building tauri application");
    app.run(|handle, event| {
        // macOS delivers opened files as an event (also while the app is already running); the
        // page is told to collect them. UNTESTED: needs a bundled macOS app with the association.
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        if let tauri::RunEvent::Opened { urls } = &event {
            use tauri::{Emitter, Manager};
            let paths: Vec<PathBuf> = urls.iter().filter_map(|u| u.to_file_path().ok()).collect();
            let paths = graph_paths(paths.iter().map(|p| p.to_string_lossy().into_owned()));
            if !paths.is_empty() {
                let state = handle.state::<OpenedGraphs>();
                state.0.lock().unwrap_or_else(|e| e.into_inner()).extend(paths);
                let _ = handle.emit("locus://opened", ());
            }
        }
        let _ = (handle, event);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_graph_files_are_taken_from_arguments() {
        let args = ["a.locus.json", "B.LOCUS.JSON", "notes.json", "--flag", "c.txt"].map(String::from);
        let paths = graph_paths(args);
        assert_eq!(paths, vec![PathBuf::from("a.locus.json"), PathBuf::from("B.LOCUS.JSON")]);
    }

    #[test]
    fn both_graph_extensions_are_opened() {
        let paths = graph_paths(["new.locus", "old.locus.json", "locus.txt"].map(String::from));
        assert_eq!(paths, vec![PathBuf::from("new.locus"), PathBuf::from("old.locus.json")]);
    }

    #[test]
    fn missing_graph_file_is_an_error_not_a_panic() {
        assert!(read_graph(Path::new("/nonexistent/none.locus.json")).is_err());
    }

    #[test]
    fn cancellation_is_observed_before_and_after_request_registration() {
        let mut requests = Requests::default();
        requests.cancel("early".into());
        let early = requests.start("early");
        assert!(early.load(Ordering::Relaxed));
        let active = requests.start("active");
        let unrelated = requests.start("unrelated");
        requests.cancel("active".into());
        assert!(active.load(Ordering::Relaxed));
        assert!(!unrelated.load(Ordering::Relaxed));
    }

    fn json_route(request: &str) -> serde_json::Value {
        serde_json::from_str(&api::execute_json(request).unwrap()).unwrap()
    }

    #[test]
    fn scene_frame_decodes_to_the_json_route() {
        let request = r#"{"operation":"scene","document":{"expressions":[
            {"id":"a","source":"z=sin(x)*cos(y)"},{"id":"b","source":"y=x^2"}]},
            "viewport":{"x_min":-3,"x_max":3,"y_min":-3,"y_max":3},"options":{}}"#;
        let check = || Ok(());
        let frame = run(
            api::parse_request(request).unwrap(),
            &SceneCache::default(),
            &Mutex::new(RowCache::default()),
            &check,
        )
        .unwrap();
        let packed = api::packed::decode_frame(&frame).unwrap();
        assert!(!packed.f32s.is_empty() || !packed.f64s.is_empty());
        let json: serde_json::Value = serde_json::from_str(&packed.json).unwrap();
        let expected = json_route(request);
        assert_eq!(json["rows"].as_array().map(Vec::len), expected["rows"].as_array().map(Vec::len));
        // The y=x^2 curve left the JSON for the f64 buffer, exactly.
        let curve = &expected["rows"][1]["graph"]["segments"][0];
        let layout: serde_json::Value = serde_json::from_str(&packed.layout).unwrap();
        let [at, len] = serde_json::from_value::<[usize; 2]>(layout[1]["segments"][0].clone()).unwrap();
        let flat: Vec<f64> = curve
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|p| [p["x"].as_f64().unwrap(), p["y"].as_f64().unwrap()])
            .collect();
        assert_eq!(&packed.f64s[at..at + len], &flat[..]);
    }

    #[test]
    fn other_requests_frame_their_json_unchanged() {
        let request = r#"{"operation":"evaluate","source":"2^3+1"}"#;
        let check = || Ok(());
        let frame = run(
            api::parse_request(request).unwrap(),
            &SceneCache::default(),
            &Mutex::new(RowCache::default()),
            &check,
        )
        .unwrap();
        let packed = api::packed::decode_frame(&frame).unwrap();
        assert!(packed.layout.is_empty() && packed.f64s.is_empty() && packed.f32s.is_empty());
        let got: serde_json::Value = serde_json::from_str(&packed.json).unwrap();
        assert_eq!(got, json_route(request));
    }
}
