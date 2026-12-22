//! Stateful execution boundaries for hosts that repeatedly sample one document.
//! Prepared mathematical state is immutable; sampling never retains output geometry.
use crate::{
    api,
    graphing::{SamplingOptions, Viewport},
    scene::{self, PreparedScene, Scene},
};

pub struct SceneSession {
    prepared: PreparedScene,
}
impl SceneSession {
    pub fn new(prepared: PreparedScene) -> Self {
        Self { prepared }
    }
    pub fn from_json(source: &str) -> Result<Self, String> {
        api::check_request_size(source)?;
        let prepared =
            serde_json::from_str(source).map_err(|e| format!("Invalid prepared scene: {e}"))?;
        Ok(Self::new(prepared))
    }
    pub fn prepared(&self) -> &PreparedScene {
        &self.prepared
    }
    /// Becomes the plan in `source`, returning what changed from the plan held until now (a `PreparedDelta`
    /// as JSON) for hosts holding that plan.
    pub fn replace_from_json(&mut self, source: &str) -> Result<String, String> {
        api::check_request_size(source)?;
        let next: PreparedScene =
            serde_json::from_str(source).map_err(|e| format!("Invalid prepared scene: {e}"))?;
        let delta = next
            .delta_from(&self.prepared)
            .and_then(|delta| serde_json::to_string(&delta).ok())
            .filter(|delta| delta.len() < source.len() / 2)
            .unwrap_or_default();
        self.prepared = next;
        Ok(delta)
    }
    /// Applies a delta computed against exactly the plan this session holds. A
    /// failed delta leaves the plan unusable: discard the session.
    pub fn apply_delta_json(&mut self, delta: &str) -> Result<(), String> {
        api::check_request_size(delta)?;
        let delta = serde_json::from_str(delta).map_err(|e| format!("Invalid plan delta: {e}"))?;
        self.prepared.apply_delta(delta)
    }
    pub fn sample(
        &self,
        ids: Option<&[String]>,
        viewport: Viewport,
        options: SamplingOptions,
    ) -> Result<Scene, String> {
        scene::sample_selected(&self.prepared, ids, viewport, options)
    }
    /// Only selection, viewport, and options cross the host boundary on camera changes.
    pub fn sample_json(
        &self,
        ids: &str,
        viewport: Viewport,
        options: &str,
    ) -> Result<String, String> {
        api::check_request_size(ids)?;
        api::check_request_size(options)?;
        let ids: Vec<String> =
            serde_json::from_str(ids).map_err(|e| format!("Invalid row selection: {e}"))?;
        let options = if options.is_empty() {
            SamplingOptions::default()
        } else {
            serde_json::from_str(options).map_err(|e| format!("Invalid sampling options: {e}"))?
        };
        let mut scene = self.sample(Some(&ids), viewport, options)?;
        api::response_json(&scene).or_else(|error| {
            let contained = scene.rows.iter_mut().fold(false, |any, row| row.contain_non_finite() | any);
            if contained { api::response_json(&scene) } else { Err(error) }
        })
    }
}
