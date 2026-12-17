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
        let cmd: Command = serde_json::from_str(command_json)
            .map_err(|e| JsValue::from_str(&format!("invalid command json: {e}")))?;
        let op = self
            .doc
            .dispatch(&cmd)
            .map_err(|e| JsValue::from_str(&format!("command rejected: {e}")))?;
        serde_json::to_string(&op)
            .map_err(|e| JsValue::from_str(&format!("op serialization failed: {e}")))
    }

    /// Applies a JSON-serialized remote [`Op`]. Returns `true` if newly applied.
    ///
    /// # Errors
    /// Returns a JS string error if parsing or validation fails.
    pub fn apply_remote_op_json(&mut self, op_json: &str) -> Result<bool, JsValue> {
        let op: Op = serde_json::from_str(op_json)
            .map_err(|e| JsValue::from_str(&format!("invalid op json: {e}")))?;
        self.doc
            .apply_op(&op)
            .map_err(|e| JsValue::from_str(&format!("op rejected: {e}")))
    }

    /// Returns the deterministic visible nodes list as JSON.
    ///
    /// # Errors
    /// Returns a JS string error if serialization fails.
    pub fn visible_nodes_json(&self) -> Result<String, JsValue> {
        let nodes = self.doc.scene.visible_nodes();
        serde_json::to_string(&nodes)
            .map_err(|e| JsValue::from_str(&format!("snapshot serialization failed: {e}")))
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
        let cam = Camera { pan_x, pan_y, zoom };
        let world = cam.screen_to_world(Vec2::new(screen_x, screen_y));
        let hit = self.doc.scene.hit_test(world);
        serde_json::to_string(&hit)
            .map_err(|e| JsValue::from_str(&format!("hit serialization failed: {e}")))
    }
}
