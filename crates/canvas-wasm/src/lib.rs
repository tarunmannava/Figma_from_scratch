//! Thin WebAssembly bridge exposing [`canvas_core`] to the TypeScript frontend.
//!
//! Boundary rule: no business invariants, CRDT logic, or rendering state
//! should live here; delegate everything to `canvas_core`.

#![forbid(unsafe_code)]

use canvas_core::{
    Camera, ClientId, Command, ProjectEnvelope, ProjectId, ProjectSummary, SaveStatus, Vec2,
    WorkspaceStore,
};
use serde::Serialize;
use wasm_bindgen::prelude::*;

/// JS-safe project summary DTO using 16-hex `state_hash` (avoids 53-bit JS number truncation).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WasmProjectSummary {
    /// Project identifier.
    pub id: String,
    /// Human-readable title.
    pub name: String,
    /// Current persistence state.
    pub save_status: SaveStatus,
    /// 16-char lowercase hex FNV-1a state hash.
    pub state_hash: String,
    /// Visible node count.
    pub node_count: usize,
}

impl From<ProjectSummary> for WasmProjectSummary {
    fn from(s: ProjectSummary) -> Self {
        Self {
            id: s.id.as_str().to_string(),
            name: s.name,
            save_status: s.save_status,
            state_hash: format!("{:016x}", s.state_hash),
            node_count: s.node_count,
        }
    }
}

/// Browser-facing engine handle wrapping an isolated multi-project [`WorkspaceStore`].
#[wasm_bindgen]
pub struct CanvasEngine {
    workspace: WorkspaceStore,
    active_id: ProjectId,
}

impl CanvasEngine {
    fn active_entry(&self) -> Result<&canvas_core::ProjectEntry, String> {
        self.workspace
            .get(&self.active_id)
            .ok_or_else(|| "active project missing".to_string())
    }

    fn active_entry_mut(&mut self) -> Result<&mut canvas_core::ProjectEntry, String> {
        self.workspace
            .get_mut(&self.active_id)
            .ok_or_else(|| "active project missing".to_string())
    }

    /// Host-testable JSON command dispatcher against the active project.
    ///
    /// # Errors
    /// Returns a descriptive error string if JSON parsing or core validation fails.
    pub fn dispatch_command_str(&mut self, command_json: &str) -> Result<String, String> {
        let cmd: Command =
            serde_json::from_str(command_json).map_err(|e| format!("invalid command json: {e}"))?;
        let env = self
            .workspace
            .dispatch(&self.active_id, &cmd)
            .map_err(|e| format!("command rejected: {e}"))?;
        serde_json::to_string(&env.op).map_err(|e| format!("op serialization failed: {e}"))
    }

    /// Host-testable remote op application against the active project.
    ///
    /// # Errors
    /// Returns a descriptive error string if JSON parsing or core validation fails.
    pub fn apply_remote_op_str(&mut self, op_json: &str) -> Result<bool, String> {
        let op = serde_json::from_str(op_json).map_err(|e| format!("invalid op json: {e}"))?;
        let env = ProjectEnvelope {
            project_id: self.active_id.clone(),
            op,
        };
        self.workspace
            .apply_envelope(&env)
            .map_err(|e| format!("op rejected: {e}"))
    }

    /// Host-testable project-scoped envelope application (`ProjectEnvelope`).
    ///
    /// # Errors
    /// Returns an error if parsing fails or the target project does not exist.
    pub fn apply_project_envelope_str(&mut self, envelope_json: &str) -> Result<bool, String> {
        let env: ProjectEnvelope = serde_json::from_str(envelope_json)
            .map_err(|e| format!("invalid envelope json: {e}"))?;
        self.workspace
            .apply_envelope(&env)
            .map_err(|e| format!("envelope rejected: {e}"))
    }

    /// Host-testable visible nodes snapshot serializer for the active project.
    ///
    /// # Errors
    /// Returns a descriptive error string if serialization fails.
    pub fn visible_nodes_str(&self) -> Result<String, String> {
        let entry = self.active_entry()?;
        let nodes = entry.doc.scene.visible_nodes();
        serde_json::to_string(&nodes).map_err(|e| format!("snapshot serialization failed: {e}"))
    }

    /// Host-testable screen-to-world coordinate projection.
    ///
    /// # Errors
    /// Returns an error if serialization fails.
    pub fn screen_to_world_str(
        &self,
        pan_x: f64,
        pan_y: f64,
        zoom: f64,
        screen_x: f64,
        screen_y: f64,
    ) -> Result<String, String> {
        let cam = Camera { pan_x, pan_y, zoom };
        let world = cam.screen_to_world(Vec2::new(screen_x, screen_y));
        serde_json::to_string(&world).map_err(|e| format!("vec2 serialization failed: {e}"))
    }

    /// Host-testable screen-space hit-test helper for the active project.
    ///
    /// # Errors
    /// Returns a descriptive error string if serialization fails.
    pub fn hit_test_screen_str(
        &self,
        pan_x: f64,
        pan_y: f64,
        zoom: f64,
        screen_x: f64,
        screen_y: f64,
    ) -> Result<String, String> {
        let entry = self.active_entry()?;
        let cam = Camera { pan_x, pan_y, zoom };
        let world = cam.screen_to_world(Vec2::new(screen_x, screen_y));
        let hit = entry.doc.scene.hit_test(world);
        serde_json::to_string(&hit).map_err(|e| format!("hit serialization failed: {e}"))
    }

    /// Host-testable project creation + activation.
    ///
    /// # Errors
    /// Returns an error if `raw_id` is invalid or duplicated.
    pub fn create_project_str(&mut self, raw_id: &str, name: &str) -> Result<String, String> {
        let summary = self
            .workspace
            .create_project(raw_id, name)
            .map_err(|e| format!("create_project rejected: {e}"))?
            .summary();
        self.active_id = summary.id.clone();
        serde_json::to_string(&WasmProjectSummary::from(summary))
            .map_err(|e| format!("summary serialization failed: {e}"))
    }

    /// Host-testable project selection.
    ///
    /// # Errors
    /// Returns an error if `raw_id` is invalid or missing.
    pub fn select_project_str(&mut self, raw_id: &str) -> Result<String, String> {
        let id = ProjectId::parse(raw_id).ok_or_else(|| "invalid project id".to_string())?;
        let summary = self
            .workspace
            .select_project(&id)
            .map_err(|e| format!("select_project rejected: {e}"))?
            .summary();
        self.active_id = id;
        serde_json::to_string(&WasmProjectSummary::from(summary))
            .map_err(|e| format!("summary serialization failed: {e}"))
    }

    /// Host-testable list of all projects and their independent saved statuses.
    ///
    /// # Errors
    /// Returns an error if serialization fails.
    pub fn list_projects_str(&self) -> Result<String, String> {
        let summaries: Vec<WasmProjectSummary> = self
            .workspace
            .summaries()
            .into_iter()
            .map(WasmProjectSummary::from)
            .collect();
        serde_json::to_string(&summaries).map_err(|e| format!("projects serialization failed: {e}"))
    }

    /// Host-testable active project summary JSON.
    ///
    /// # Errors
    /// Returns an error if the active project is missing or serialization fails.
    pub fn active_project_str(&self) -> Result<String, String> {
        let summary = self.active_entry()?.summary();
        serde_json::to_string(&WasmProjectSummary::from(summary))
            .map_err(|e| format!("summary serialization failed: {e}"))
    }

    /// Host-testable save acknowledgment using 16-hex `acked_hash_hex`.
    ///
    /// # Errors
    /// Returns an error if `acked_hash_hex` is malformed or active project is missing.
    pub fn ack_saved_str(&mut self, acked_hash_hex: &str) -> Result<String, String> {
        let hash = u64::from_str_radix(acked_hash_hex, 16)
            .map_err(|_| "invalid hex state hash".to_string())?;
        let entry = self.active_entry_mut()?;
        entry.ack_persisted(hash);
        let summary = entry.summary();
        serde_json::to_string(&WasmProjectSummary::from(summary))
            .map_err(|e| format!("summary serialization failed: {e}"))
    }

    /// Host-testable local undo returning serialized compensating [`canvas_core::Op`]s as JSON.
    ///
    /// # Errors
    /// Returns a descriptive error string if the active project is missing or undo fails.
    pub fn undo_str(&mut self) -> Result<String, String> {
        let envelopes = self
            .workspace
            .undo(&self.active_id)
            .map_err(|e| format!("undo failed: {e}"))?;
        let ops: Vec<canvas_core::Op> = envelopes.into_iter().map(|env| env.op).collect();
        serde_json::to_string(&ops).map_err(|e| format!("undo serialization failed: {e}"))
    }

    /// Host-testable local redo returning serialized compensating [`canvas_core::Op`]s as JSON.
    ///
    /// # Errors
    /// Returns a descriptive error string if the active project is missing or redo fails.
    pub fn redo_str(&mut self) -> Result<String, String> {
        let envelopes = self
            .workspace
            .redo(&self.active_id)
            .map_err(|e| format!("redo failed: {e}"))?;
        let ops: Vec<canvas_core::Op> = envelopes.into_iter().map(|env| env.op).collect();
        serde_json::to_string(&ops).map_err(|e| format!("redo serialization failed: {e}"))
    }
}

#[wasm_bindgen]
impl CanvasEngine {
    /// Creates a new multi-project engine initialized with `proj-1` ("Project 1").
    #[wasm_bindgen(constructor)]
    #[must_use]
    pub fn new(client_id: u64) -> Self {
        let mut workspace = WorkspaceStore::new(ClientId(client_id));
        let _ = workspace.create_project("proj-1", "Project 1");
        let active_id = workspace
            .active_project_id()
            .cloned()
            .unwrap_or_else(ProjectId::default_project);
        Self {
            workspace,
            active_id,
        }
    }

    /// Dispatches a JSON-serialized [`Command`] and returns the resulting [`Op`] as JSON.
    ///
    /// # Errors
    /// Returns a JS string error if parsing or validation fails.
    pub fn dispatch_command_json(&mut self, command_json: &str) -> Result<String, JsValue> {
        self.dispatch_command_str(command_json)
            .map_err(|e| JsValue::from_str(&e))
    }

    /// Applies a JSON-serialized remote [`Op`] to the active project.
    ///
    /// # Errors
    /// Returns a JS string error if parsing or validation fails.
    pub fn apply_remote_op_json(&mut self, op_json: &str) -> Result<bool, JsValue> {
        self.apply_remote_op_str(op_json)
            .map_err(|e| JsValue::from_str(&e))
    }

    /// Applies a JSON-serialized [`ProjectEnvelope`] strictly to its `project_id`.
    ///
    /// # Errors
    /// Returns a JS string error if parsing or validation fails.
    pub fn apply_project_envelope_json(&mut self, envelope_json: &str) -> Result<bool, JsValue> {
        self.apply_project_envelope_str(envelope_json)
            .map_err(|e| JsValue::from_str(&e))
    }

    /// Returns the deterministic visible nodes list for the active project as JSON.
    ///
    /// # Errors
    /// Returns a JS string error if serialization fails.
    pub fn visible_nodes_json(&self) -> Result<String, JsValue> {
        self.visible_nodes_str().map_err(|e| JsValue::from_str(&e))
    }

    /// Returns the deterministic 64-bit state hash of the active project as a hex string.
    #[wasm_bindgen]
    #[must_use]
    pub fn state_hash_hex(&self) -> String {
        self.active_entry().map_or_else(
            |_| "0000000000000000".to_string(),
            |e| format!("{:016x}", e.doc.state_hash()),
        )
    }

    /// Converts screen coordinates to world coordinates as JSON `{ x, y }`.
    ///
    /// # Errors
    /// Returns a JS string error if serialization fails.
    pub fn screen_to_world_json(
        &self,
        pan_x: f64,
        pan_y: f64,
        zoom: f64,
        screen_x: f64,
        screen_y: f64,
    ) -> Result<String, JsValue> {
        self.screen_to_world_str(pan_x, pan_y, zoom, screen_x, screen_y)
            .map_err(|e| JsValue::from_str(&e))
    }

    /// Performs a world-space hit test at `(screen_x, screen_y)` using camera parameters.
    ///
    /// # Errors
    /// Returns a JS string error if serialization fails.
    pub fn hit_test_screen_json(
        &self,
        pan_x: f64,
        pan_y: f64,
        zoom: f64,
        screen_x: f64,
        screen_y: f64,
    ) -> Result<String, JsValue> {
        self.hit_test_screen_str(pan_x, pan_y, zoom, screen_x, screen_y)
            .map_err(|e| JsValue::from_str(&e))
    }

    /// Creates and activates a new isolated project.
    ///
    /// # Errors
    /// Returns a JS string error if `raw_id` is invalid or already exists.
    pub fn create_project_json(&mut self, raw_id: &str, name: &str) -> Result<String, JsValue> {
        self.create_project_str(raw_id, name)
            .map_err(|e| JsValue::from_str(&e))
    }

    /// Switches the active project.
    ///
    /// # Errors
    /// Returns a JS string error if the project does not exist.
    pub fn select_project_json(&mut self, raw_id: &str) -> Result<String, JsValue> {
        self.select_project_str(raw_id)
            .map_err(|e| JsValue::from_str(&e))
    }

    /// Lists all projects and their independent saved statuses as JSON.
    ///
    /// # Errors
    /// Returns a JS string error if serialization fails.
    pub fn list_projects_json(&self) -> Result<String, JsValue> {
        self.list_projects_str().map_err(|e| JsValue::from_str(&e))
    }

    /// Returns the active project summary as JSON.
    ///
    /// # Errors
    /// Returns a JS string error if serialization fails.
    pub fn active_project_json(&self) -> Result<String, JsValue> {
        self.active_project_str().map_err(|e| JsValue::from_str(&e))
    }

    /// Marks the active project as `Saving`.
    pub fn mark_saving(&mut self) {
        if let Ok(entry) = self.active_entry_mut() {
            entry.mark_saving();
        }
    }

    /// Acknowledges persistence for `acked_hash_hex` and returns the updated summary JSON.
    ///
    /// # Errors
    /// Returns a JS string error if `acked_hash_hex` is invalid.
    pub fn ack_saved_json(&mut self, acked_hash_hex: &str) -> Result<String, JsValue> {
        self.ack_saved_str(acked_hash_hex)
            .map_err(|e| JsValue::from_str(&e))
    }

    /// Marks the active project as `SaveError`.
    pub fn mark_save_error(&mut self) {
        if let Ok(entry) = self.active_entry_mut() {
            entry.mark_save_error();
        }
    }

    /// Begins a local undo transaction on the active project.
    pub fn begin_transaction(&mut self) {
        let _ = self.workspace.begin_transaction(&self.active_id);
    }

    /// Commits the current local undo transaction on the active project.
    pub fn commit_transaction(&mut self) -> bool {
        self.workspace
            .commit_transaction(&self.active_id)
            .unwrap_or(false)
    }

    /// Undoes the latest local transaction on the active project, returning compensating [`canvas_core::Op`]s JSON.
    ///
    /// # Errors
    /// Returns a JS string error if undo fails.
    pub fn undo_json(&mut self) -> Result<String, JsValue> {
        self.undo_str().map_err(|e| JsValue::from_str(&e))
    }

    /// Redoes the latest undone local transaction on the active project, returning compensating [`canvas_core::Op`]s JSON.
    ///
    /// # Errors
    /// Returns a JS string error if redo fails.
    pub fn redo_json(&mut self) -> Result<String, JsValue> {
        self.redo_str().map_err(|e| JsValue::from_str(&e))
    }

    /// Returns the number of committed local undo steps in the active project.
    #[must_use]
    pub fn undo_depth(&self) -> usize {
        self.active_entry()
            .map_or(0, |entry| entry.doc.undo_depth())
    }

    /// Returns the number of local redo steps in the active project.
    #[must_use]
    pub fn redo_depth(&self) -> usize {
        self.active_entry()
            .map_or(0, |entry| entry.doc.redo_depth())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_command_and_remote_sync_converge() {
        let mut a = CanvasEngine::new(1);
        let mut b = CanvasEngine::new(2);

        let create_cmd = r#"{"CreateNode":{"kind":"Rectangle","x":10.0,"y":20.0,"width":100.0,"height":50.0,"z_index":1}}"#;
        let op_json = a.dispatch_command_str(create_cmd);
        assert!(op_json.is_ok());

        if let Ok(op) = op_json {
            assert_eq!(b.apply_remote_op_str(&op), Ok(true));
            assert_eq!(b.apply_remote_op_str(&op), Ok(false));
            assert_eq!(a.state_hash_hex(), b.state_hash_hex());
        }

        let hit = b.hit_test_screen_str(0.0, 0.0, 1.0, 40.0, 40.0);
        assert!(matches!(hit, Ok(ref s) if s.contains("\"seq\":1")));
    }

    #[test]
    fn invalid_json_returns_err_instead_of_panicking() {
        let mut engine = CanvasEngine::new(1);
        let bad = engine.dispatch_command_str("{not-valid}");
        assert!(bad.is_err());

        let negative = engine.dispatch_command_str(
            r#"{"CreateNode":{"kind":"Ellipse","x":0.0,"y":0.0,"width":-5.0,"height":10.0,"z_index":0}}"#,
        );
        assert!(negative.is_err());
    }

    #[test]
    fn multi_project_isolation_and_save_status_roundtrip() {
        let mut engine = CanvasEngine::new(1);
        let create_cmd = r#"{"CreateNode":{"kind":"Rectangle","x":0.0,"y":0.0,"width":80.0,"height":50.0,"z_index":1}}"#;
        assert!(engine.dispatch_command_str(create_cmd).is_ok());

        let active_p1 = engine.active_project_str();
        assert!(
            matches!(active_p1, Ok(ref s) if s.contains("\"UnsavedChanges\"") && s.contains("\"node_count\":1"))
        );

        // Create and switch to proj-2: must start empty and Saved.
        let p2 = engine.create_project_str("proj-2", "Project 2");
        assert!(
            matches!(p2, Ok(ref s) if s.contains("\"Saved\"") && s.contains("\"node_count\":0"))
        );
        assert_eq!(engine.visible_nodes_str(), Ok("[]".to_string()));

        // Switch back to proj-1 and acknowledge save.
        assert!(engine.select_project_str("proj-1").is_ok());
        let hash = engine.state_hash_hex();
        let saved = engine.ack_saved_str(&hash);
        assert!(
            matches!(saved, Ok(ref s) if s.contains("\"Saved\"") && s.contains("\"node_count\":1"))
        );

        let list = engine.list_projects_str();
        assert!(matches!(list, Ok(ref s) if s.contains("proj-1") && s.contains("proj-2")));
    }

    #[test]
    fn transaction_grouped_undo_and_redo_over_wasm_str() {
        let mut engine = CanvasEngine::new(1);
        let create_cmd = r#"{"CreateNode":{"kind":"Rectangle","x":10.0,"y":20.0,"width":100.0,"height":80.0,"z_index":1}}"#;
        assert!(engine.dispatch_command_str(create_cmd).is_ok());

        engine.begin_transaction();
        assert!(engine
            .dispatch_command_str(r#"{"MoveNode":{"id":{"client":1,"seq":1},"x":35.0,"y":45.0}}"#)
            .is_ok());
        assert!(engine
            .dispatch_command_str(r#"{"MoveNode":{"id":{"client":1,"seq":1},"x":80.0,"y":95.0}}"#)
            .is_ok());
        assert!(engine.commit_transaction());
        assert_eq!(engine.undo_depth(), 2);

        let undone = engine.undo_str();
        assert!(matches!(undone, Ok(ref s) if s.contains("MoveNode")));
        assert_eq!(engine.redo_depth(), 1);
        let nodes_after_undo = engine.visible_nodes_str();
        assert!(matches!(nodes_after_undo, Ok(ref s) if s.contains("\"x\":10.0,\"y\":20.0")));

        let redone = engine.redo_str();
        assert!(matches!(redone, Ok(ref s) if s.contains("MoveNode")));
        let nodes_after_redo = engine.visible_nodes_str();
        assert!(matches!(nodes_after_redo, Ok(ref s) if s.contains("\"x\":80.0,\"y\":95.0")));
    }
}
