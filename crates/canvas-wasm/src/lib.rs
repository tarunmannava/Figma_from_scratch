//! Thin WebAssembly bridge exposing [`canvas_core`] to the TypeScript frontend.
//!
//! Boundary rule: no business invariants, CRDT logic, or rendering state
//! should live here; delegate everything to `canvas_core`.

#![forbid(unsafe_code)]

use canvas_core::{Camera, ClientId, Command, Document, Op, Vec2};
use wasm_bindgen::prelude::*;

/// Browser-facing engine handle wrapping a deterministic [`Document`].
#[wasm_bindgen]
pub struct CanvasEngine {
    doc: Document,
}

impl CanvasEngine {
    /// Host-testable JSON command dispatcher.
    ///
    /// # Errors
    /// Returns a descriptive error string if JSON parsing or core validation fails.
    pub fn dispatch_command_str(&mut self, command_json: &str) -> Result<String, String> {
        let cmd: Command =
            serde_json::from_str(command_json).map_err(|e| format!("invalid command json: {e}"))?;
        let op = self
            .doc
            .dispatch(&cmd)
            .map_err(|e| format!("command rejected: {e}"))?;
        serde_json::to_string(&op).map_err(|e| format!("op serialization failed: {e}"))
    }

    /// Host-testable remote op application.
    ///
    /// # Errors
    /// Returns a descriptive error string if JSON parsing or core validation fails.
    pub fn apply_remote_op_str(&mut self, op_json: &str) -> Result<bool, String> {
        let op: Op = serde_json::from_str(op_json).map_err(|e| format!("invalid op json: {e}"))?;
        self.doc
            .apply_op(&op)
            .map_err(|e| format!("op rejected: {e}"))
    }

    /// Host-testable visible nodes snapshot serializer.
    ///
    /// # Errors
    /// Returns a descriptive error string if serialization fails.
    pub fn visible_nodes_str(&self) -> Result<String, String> {
        let nodes = self.doc.scene.visible_nodes();
        serde_json::to_string(&nodes).map_err(|e| format!("snapshot serialization failed: {e}"))
    }

    /// Host-testable screen-space hit-test helper.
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
        let cam = Camera { pan_x, pan_y, zoom };
        let world = cam.screen_to_world(Vec2::new(screen_x, screen_y));
        let hit = self.doc.scene.hit_test(world);
        serde_json::to_string(&hit).map_err(|e| format!("hit serialization failed: {e}"))
    }
}

#[wasm_bindgen]
impl CanvasEngine {
    /// Creates a new engine instance for `client_id`.
    #[wasm_bindgen(constructor)]
    #[must_use]
    pub fn new(client_id: u64) -> Self {
        Self {
            doc: Document::new(ClientId(client_id)),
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

    /// Applies a JSON-serialized remote [`Op`]. Returns `true` if newly applied.
    ///
    /// # Errors
    /// Returns a JS string error if parsing or validation fails.
    pub fn apply_remote_op_json(&mut self, op_json: &str) -> Result<bool, JsValue> {
        self.apply_remote_op_str(op_json)
            .map_err(|e| JsValue::from_str(&e))
    }

    /// Returns the deterministic visible nodes list as JSON.
    ///
    /// # Errors
    /// Returns a JS string error if serialization fails.
    pub fn visible_nodes_json(&self) -> Result<String, JsValue> {
        self.visible_nodes_str().map_err(|e| JsValue::from_str(&e))
    }

    /// Returns the deterministic 64-bit state hash as a hex string.
    #[wasm_bindgen]
    #[must_use]
    pub fn state_hash_hex(&self) -> String {
        format!("{:016x}", self.doc.state_hash())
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
}
