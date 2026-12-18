//! Thin WebAssembly bridge exposing [`canvas_core`] to the TypeScript frontend.
//!
//! Boundary rule: no business invariants, CRDT logic, or rendering state
//! should live here; delegate everything to `canvas_core`.

#![forbid(unsafe_code)]

use canvas_core::scene::FractionalOrder;
use canvas_core::{
    Camera, ClientId, Command, LamportClock, NodeRecord, Op, OpId, OpPayload, ProjectEnvelope,
    ProjectId, ProjectSummary, SaveStatus, Vec2, VisibleNode, WorkspaceStore,
};
use serde::{Deserialize, Serialize};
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

/// Snapshot payload for catch-up after compaction (`T027`): full node
/// records with LWW stamps, so installing it reproduces the server hash.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct SnapshotInstallDto {
    project_id: String,
    clock: LamportClock,
    next_seq: u64,
    nodes: Vec<NodeRecord>,
    applied_ops: Vec<OpId>,
}

fn default_next_seq() -> u64 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ProjectSnapshotDto {
    id: String,
    name: String,
    save_status: SaveStatus,
    nodes: Vec<VisibleNode>,
    #[serde(default = "default_next_seq")]
    next_seq: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct WorkspaceSnapshotDto {
    active_id: String,
    projects: Vec<ProjectSnapshotDto>,
}

/// Browser-facing engine handle wrapping an isolated multi-project [`WorkspaceStore`].
#[wasm_bindgen]
pub struct CanvasEngine {
    workspace: WorkspaceStore,
    active_id: ProjectId,
    client_id: u64,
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

    fn sync_active_id(&mut self) {
        self.active_id = self
            .workspace
            .active_project_id()
            .cloned()
            .unwrap_or_else(ProjectId::default_project);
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

    /// Host-testable adoption of a server-derived client id for future local ops.
    ///
    /// Mutates each project's `Document::client_id` in place, so existing
    /// nodes, undo history, and `state_hash` are preserved.
    ///
    /// # Errors
    /// Returns an error if `client_id` is zero.
    pub fn adopt_client_id_str(&mut self, client_id: u64) -> Result<String, String> {
        if client_id == 0 {
            return Err("client id cannot be zero".to_string());
        }
        self.client_id = client_id;
        for summary in self.workspace.summaries() {
            if let Some(entry) = self.workspace.get_mut(&summary.id) {
                entry.doc.client_id = ClientId(client_id);
                entry.doc.sync_next_seq();
            }
        }
        self.active_project_str()
    }

    /// Current local client id used for new ops.
    #[must_use]
    pub fn client_id_value(&self) -> u64 {
        self.client_id
    }

    /// Host-testable export of the active project's snapshot payload
    /// (`clock`, `next_seq`, node records, applied ops) for catch-up.
    ///
    /// # Errors
    /// Returns an error if the active project is missing or serialization fails.
    pub fn export_snapshot_str(&self) -> Result<String, String> {
        let entry = self.active_entry()?;
        let payload = SnapshotInstallDto {
            project_id: self.active_id.as_str().to_string(),
            clock: entry.doc.clock,
            next_seq: entry.doc.next_seq,
            nodes: entry.doc.scene.nodes.values().cloned().collect(),
            applied_ops: entry.doc.applied_ops.iter().copied().collect(),
        };
        serde_json::to_string(&payload).map_err(|e| format!("snapshot serialization failed: {e}"))
    }

    /// Host-testable install of a snapshot payload into its project,
    /// replacing scene/clock/sequence state. Returns the resulting
    /// `state_hash` hex, which matches the server's snapshot hash.
    ///
    /// # Errors
    /// Returns an error if JSON is malformed or the project does not exist.
    pub fn install_snapshot_str(&mut self, snapshot_json: &str) -> Result<String, String> {
        let payload: SnapshotInstallDto = serde_json::from_str(snapshot_json)
            .map_err(|e| format!("invalid snapshot json: {e}"))?;
        let project_id = ProjectId::parse(&payload.project_id)
            .ok_or_else(|| "invalid snapshot project id".to_string())?;
        let entry = self
            .workspace
            .get_mut(&project_id)
            .ok_or_else(|| "snapshot project missing".to_string())?;
        entry.doc.clock = payload.clock;
        entry.doc.next_seq = entry.doc.next_seq.max(payload.next_seq);
        entry.doc.scene.nodes = payload.nodes.into_iter().map(|rec| (rec.id, rec)).collect();
        entry.doc.applied_ops = payload.applied_ops.into_iter().collect();
        entry.doc.sync_next_seq();
        Ok(format!("{:016x}", entry.doc.state_hash()))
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
        if let Some(entry) = self.workspace.get_mut(&summary.id) {
            entry.doc.client_id = ClientId(self.client_id);
        }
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

    /// Host-testable project deletion that keeps the workspace non-empty.
    ///
    /// # Errors
    /// Returns an error if `raw_id` is invalid or missing.
    pub fn delete_project_str(&mut self, raw_id: &str) -> Result<String, String> {
        let id = ProjectId::parse(raw_id).ok_or_else(|| "invalid project id".to_string())?;
        self.workspace
            .delete_project(&id)
            .map_err(|e| format!("delete_project rejected: {e}"))?;
        self.sync_active_id();
        self.list_projects_str()
    }

    /// Host-testable JSON snapshot of every project and its visible nodes.
    ///
    /// # Errors
    /// Returns an error if serialization fails.
    pub fn export_workspace_str(&self) -> Result<String, String> {
        let mut projects = Vec::new();
        for summary in self.workspace.summaries() {
            let entry = self
                .workspace
                .get(&summary.id)
                .ok_or_else(|| "project missing during export".to_string())?;
            projects.push(ProjectSnapshotDto {
                id: summary.id.as_str().to_string(),
                name: summary.name,
                save_status: summary.save_status,
                nodes: entry.doc.scene.stored_visible_nodes(),
                next_seq: entry.doc.next_seq,
            });
        }
        let snapshot = WorkspaceSnapshotDto {
            active_id: self.active_id.as_str().to_string(),
            projects,
        };
        serde_json::to_string(&snapshot).map_err(|e| format!("workspace export failed: {e}"))
    }

    /// Host-testable restore of a previously exported workspace snapshot.
    ///
    /// # Errors
    /// Returns an error if JSON is malformed or restore ops are rejected.
    pub fn restore_workspace_str(&mut self, snapshot_json: &str) -> Result<String, String> {
        let snapshot: WorkspaceSnapshotDto = serde_json::from_str(snapshot_json)
            .map_err(|e| format!("invalid workspace snapshot: {e}"))?;
        let mut workspace = WorkspaceStore::new(ClientId(self.client_id));
        if snapshot.projects.is_empty() {
            workspace
                .create_project("proj-1", "Project 1")
                .map_err(|e| format!("default project restore failed: {e}"))?;
        }
        for project in &snapshot.projects {
            workspace
                .create_project(&project.id, &project.name)
                .map_err(|e| format!("restore create_project failed: {e}"))?;
            let project_id = ProjectId::parse(&project.id)
                .ok_or_else(|| "invalid restored project id".to_string())?;
            let mut clock = 1u64;
            for node in &project.nodes {
                let op = Op {
                    id: OpId {
                        clock: LamportClock(clock),
                        client: node.id.client,
                    },
                    payload: OpPayload::CreateNode {
                        id: node.id,
                        kind: node.kind,
                        position: [node.bounds.x, node.bounds.y],
                        size: [node.bounds.width, node.bounds.height],
                        z_index: node.z_index,
                    },
                };
                clock = clock.saturating_add(1);
                workspace
                    .apply_envelope(&ProjectEnvelope {
                        project_id: project_id.clone(),
                        op,
                    })
                    .map_err(|e| format!("restore create node failed: {e}"))?;
            }
            restore_node_styles(&mut workspace, &project_id, &project.nodes, &mut clock)?;
            for node in &project.nodes {
                let order = FractionalOrder::parse(node.order.as_str())
                    .unwrap_or_else(FractionalOrder::default_root);
                let op = Op {
                    id: OpId {
                        clock: LamportClock(clock),
                        client: node.id.client,
                    },
                    payload: OpPayload::ReparentNode {
                        id: node.id,
                        parent: node.parent,
                        order,
                    },
                };
                clock = clock.saturating_add(1);
                workspace
                    .apply_envelope(&ProjectEnvelope {
                        project_id: project_id.clone(),
                        op,
                    })
                    .map_err(|e| format!("restore reparent failed: {e}"))?;
            }
            if let Some(entry) = workspace.get_mut(&project_id) {
                entry.doc.sync_next_seq();
                if entry.doc.next_seq < project.next_seq {
                    entry.doc.next_seq = project.next_seq;
                }
                if project.save_status == SaveStatus::Saved {
                    let hash = entry.doc.state_hash();
                    entry.ack_persisted(hash);
                }
            }
        }
        if let Some(active) = ProjectId::parse(&snapshot.active_id) {
            let _ = workspace.select_project(&active);
        }
        self.workspace = workspace;
        self.sync_active_id();
        self.export_workspace_str()
    }
}

fn restore_node_styles(
    workspace: &mut WorkspaceStore,
    project_id: &ProjectId,
    nodes: &[VisibleNode],
    clock: &mut u64,
) -> Result<(), String> {
    for node in nodes {
        let fill = if node.fill.is_empty() {
            node.kind.default_fill().to_string()
        } else {
            node.fill.clone()
        };
        let stroke = if node.stroke.is_empty() {
            node.kind.default_stroke().to_string()
        } else {
            node.stroke.clone()
        };
        let text = if node.text.is_empty() {
            node.kind.default_text().to_string()
        } else {
            node.text.clone()
        };
        let name = if node.name.is_empty() {
            node.kind.default_name().to_string()
        } else {
            node.name.clone()
        };
        for payload in [
            OpPayload::SetFill { id: node.id, fill },
            OpPayload::SetStroke {
                id: node.id,
                stroke,
            },
            OpPayload::SetText { id: node.id, text },
            OpPayload::SetName { id: node.id, name },
            OpPayload::SetFontSize {
                id: node.id,
                font_size: if node.font_size.is_finite() && node.font_size > 0.0 {
                    node.font_size
                } else {
                    16.0
                },
            },
            OpPayload::SetLayout {
                id: node.id,
                mode: node.layout,
                padding: if node.padding.is_finite() {
                    node.padding
                } else {
                    16.0
                },
                gap: if node.gap.is_finite() { node.gap } else { 8.0 },
            },
            OpPayload::SetChrome {
                id: node.id,
                radius: if node.radius.is_finite() {
                    node.radius
                } else {
                    0.0
                },
                stroke_width: if node.stroke_width.is_finite() {
                    node.stroke_width
                } else {
                    1.0
                },
                font_weight: if matches!(node.font_weight, 400 | 500 | 600 | 700) {
                    node.font_weight
                } else {
                    500
                },
                align: node.align,
            },
        ] {
            let op = Op {
                id: OpId {
                    clock: LamportClock(*clock),
                    client: node.id.client,
                },
                payload,
            };
            *clock = clock.saturating_add(1);
            workspace
                .apply_envelope(&ProjectEnvelope {
                    project_id: project_id.clone(),
                    op,
                })
                .map_err(|e| format!("restore style failed: {e}"))?;
        }
    }
    Ok(())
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
            client_id,
        }
    }

    /// Adopts a server-derived client id for future local ops (see
    /// [`CanvasEngine::adopt_client_id_str`]).
    ///
    /// # Errors
    /// Returns a JS string error if `client_id` is zero.
    pub fn adopt_client_id(&mut self, client_id: u64) -> Result<String, JsValue> {
        self.adopt_client_id_str(client_id)
            .map_err(|e| JsValue::from_str(&e))
    }

    /// Returns the current local client id used for new ops.
    #[wasm_bindgen]
    #[must_use]
    pub fn client_id(&self) -> u64 {
        self.client_id_value()
    }

    /// Exports the active project's snapshot payload JSON (see
    /// [`CanvasEngine::export_snapshot_str`]).
    ///
    /// # Errors
    /// Returns a JS string error if serialization fails.
    pub fn export_snapshot_json(&self) -> Result<String, JsValue> {
        self.export_snapshot_str()
            .map_err(|e| JsValue::from_str(&e))
    }

    /// Installs a snapshot payload JSON into its project (see
    /// [`CanvasEngine::install_snapshot_str`]).
    ///
    /// # Errors
    /// Returns a JS string error if the payload or project is invalid.
    pub fn install_snapshot_json(&mut self, snapshot_json: &str) -> Result<String, JsValue> {
        self.install_snapshot_str(snapshot_json)
            .map_err(|e| JsValue::from_str(&e))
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

    /// Deletes a project and returns the remaining project list JSON.
    ///
    /// # Errors
    /// Returns a JS string error if the project id is invalid or missing.
    pub fn delete_project_json(&mut self, raw_id: &str) -> Result<String, JsValue> {
        self.delete_project_str(raw_id)
            .map_err(|e| JsValue::from_str(&e))
    }

    /// Exports all projects and visible nodes as JSON for local persistence.
    ///
    /// # Errors
    /// Returns a JS string error if serialization fails.
    pub fn export_workspace_json(&self) -> Result<String, JsValue> {
        self.export_workspace_str()
            .map_err(|e| JsValue::from_str(&e))
    }

    /// Restores a workspace snapshot previously produced by [`Self::export_workspace_json`].
    ///
    /// # Errors
    /// Returns a JS string error if restore fails.
    pub fn restore_workspace_json(&mut self, snapshot_json: &str) -> Result<String, JsValue> {
        self.restore_workspace_str(snapshot_json)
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
    fn adopt_client_id_changes_future_ops_without_changing_hash() {
        let mut engine = CanvasEngine::new(1);
        let create_cmd = r#"{"CreateNode":{"kind":"Rectangle","x":10.0,"y":20.0,"width":100.0,"height":50.0,"z_index":1}}"#;
        assert!(engine.dispatch_command_str(create_cmd).is_ok());
        let hash_before = engine.state_hash_hex();
        let nodes_before = engine.visible_nodes_str();

        assert!(engine.adopt_client_id_str(0).is_err());
        assert_eq!(engine.client_id_value(), 1);
        assert!(engine.adopt_client_id_str(20).is_ok());
        assert_eq!(engine.client_id_value(), 20);
        assert_eq!(engine.state_hash_hex(), hash_before);
        assert_eq!(engine.visible_nodes_str(), nodes_before);

        let op = engine.dispatch_command_str(create_cmd);
        assert!(matches!(op, Ok(ref s) if s.contains("\"client\":20")));

        // Projects created after adoption also use the adopted id.
        assert!(engine.create_project_str("proj-2", "Project 2").is_ok());
        let op2 = engine.dispatch_command_str(create_cmd);
        assert!(matches!(op2, Ok(ref s) if s.contains("\"client\":20")));
    }

    #[test]
    fn snapshot_export_install_roundtrips_state_hash() {
        let mut source = CanvasEngine::new(7);
        let create_cmd = r#"{"CreateNode":{"kind":"Rectangle","x":10.0,"y":20.0,"width":100.0,"height":50.0,"z_index":1}}"#;
        assert!(source.dispatch_command_str(create_cmd).is_ok());
        let snapshot = source.export_snapshot_str();
        assert!(snapshot.is_ok());
        let Ok(snapshot_json) = snapshot else {
            return;
        };

        let mut target = CanvasEngine::new(9);
        assert_ne!(target.state_hash_hex(), source.state_hash_hex());
        let installed = target.install_snapshot_str(&snapshot_json);
        assert_eq!(installed, Ok(source.state_hash_hex()));
        assert_eq!(target.visible_nodes_str(), source.visible_nodes_str());

        // Unknown projects and malformed payloads are rejected, not panics.
        assert!(target.install_snapshot_str("{bad").is_err());
        let missing = snapshot_json.replace("proj-1", "proj-9");
        assert!(target.install_snapshot_str(&missing).is_err());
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

    #[test]
    fn workspace_export_restore_and_delete_roundtrip() {
        let mut engine = CanvasEngine::new(1);
        let create_cmd = r#"{"CreateNode":{"kind":"Rectangle","x":12.0,"y":18.0,"width":70.0,"height":40.0,"z_index":1}}"#;
        assert!(engine.dispatch_command_str(create_cmd).is_ok());
        assert!(engine.create_project_str("proj-2", "Project 2").is_ok());
        let exported = engine.export_workspace_str();
        assert!(exported.is_ok());
        let mut restored = CanvasEngine::new(1);
        if let Ok(json) = exported {
            assert!(restored.restore_workspace_str(&json).is_ok());
        }
        assert!(restored.select_project_str("proj-1").is_ok());
        let nodes = restored.visible_nodes_str();
        assert!(matches!(nodes, Ok(ref s) if s.contains("\"x\":12.0") && s.contains("\"y\":18.0")));
        assert!(restored.delete_project_str("proj-2").is_ok());
        let list = restored.list_projects_str();
        assert!(matches!(list, Ok(ref s) if s.contains("proj-1") && !s.contains("proj-2")));
    }

    #[test]
    fn create_after_restore_snapshot_or_adopt_keeps_existing_nodes() {
        let rect_cmd = r#"{"CreateNode":{"kind":"Rectangle","x":12.0,"y":18.0,"width":70.0,"height":40.0,"z_index":1}}"#;
        let frame_cmd = r#"{"CreateNode":{"kind":"Frame","x":0.0,"y":0.0,"width":1440.0,"height":900.0,"z_index":2}}"#;
        let text_cmd = r#"{"CreateNode":{"kind":"Text","x":30.0,"y":40.0,"width":180.0,"height":36.0,"z_index":3}}"#;

        // 1. restore_workspace_str
        let mut src = CanvasEngine::new(1);
        assert!(src.dispatch_command_str(rect_cmd).is_ok());
        assert!(src.dispatch_command_str(frame_cmd).is_ok());
        let Ok(workspace_json) = src.export_workspace_str() else {
            return;
        };
        let mut restored = CanvasEngine::new(1);
        assert!(restored.restore_workspace_str(&workspace_json).is_ok());
        assert!(restored.dispatch_command_str(text_cmd).is_ok());
        let Ok(nodes_json) = restored.visible_nodes_str() else {
            return;
        };
        let Ok(nodes) = serde_json::from_str::<Vec<VisibleNode>>(&nodes_json) else {
            return;
        };
        assert_eq!(nodes.len(), 3);
        assert!(nodes.iter().any(|n| n.id.client.0 == 1
            && n.id.seq == 1
            && n.kind == canvas_core::NodeKind::Rectangle
            && (n.bounds.x - 12.0).abs() < f64::EPSILON));
        assert!(nodes.iter().any(|n| n.id.client.0 == 1
            && n.id.seq == 2
            && n.kind == canvas_core::NodeKind::Frame
            && n.name == "Screen"));
        assert!(nodes
            .iter()
            .any(|n| n.id.client.0 == 1 && n.id.seq > 2 && n.kind == canvas_core::NodeKind::Text));

        // 2. install_snapshot_str (server snapshot has next_seq == 1)
        let mut alice = CanvasEngine::new(1);
        let Ok(op1) = alice.dispatch_command_str(rect_cmd) else {
            return;
        };
        let mut server_like = CanvasEngine::new(99);
        assert_eq!(server_like.apply_remote_op_str(&op1), Ok(true));
        let Ok(snap_json) = server_like.export_snapshot_str() else {
            return;
        };
        let mut rejoined = CanvasEngine::new(1);
        assert!(rejoined.install_snapshot_str(&snap_json).is_ok());
        assert!(rejoined.dispatch_command_str(text_cmd).is_ok());
        let Ok(snap_nodes_json) = rejoined.visible_nodes_str() else {
            return;
        };
        let Ok(snap_nodes) = serde_json::from_str::<Vec<VisibleNode>>(&snap_nodes_json) else {
            return;
        };
        assert_eq!(snap_nodes.len(), 2);
        assert!(snap_nodes.iter().any(|n| n.id.client.0 == 1
            && n.id.seq == 1
            && n.kind == canvas_core::NodeKind::Rectangle
            && (n.bounds.x - 12.0).abs() < f64::EPSILON));
        assert!(snap_nodes
            .iter()
            .any(|n| n.id.client.0 == 1 && n.id.seq > 1 && n.kind == canvas_core::NodeKind::Text));

        // 3. adopt_client_id_str (adopting a client id that already has nodes in the doc)
        let mut prev_session = CanvasEngine::new(5);
        let Ok(p_op1) = prev_session.dispatch_command_str(rect_cmd) else {
            return;
        };
        let Ok(p_op2) = prev_session.dispatch_command_str(frame_cmd) else {
            return;
        };
        let mut adopter = CanvasEngine::new(2);
        assert_eq!(adopter.apply_remote_op_str(&p_op1), Ok(true));
        assert_eq!(adopter.apply_remote_op_str(&p_op2), Ok(true));
        assert!(adopter.adopt_client_id_str(5).is_ok());
        assert!(adopter.dispatch_command_str(text_cmd).is_ok());
        let Ok(adopt_nodes_json) = adopter.visible_nodes_str() else {
            return;
        };
        let Ok(adopt_nodes) = serde_json::from_str::<Vec<VisibleNode>>(&adopt_nodes_json) else {
            return;
        };
        assert_eq!(adopt_nodes.len(), 3);
        assert!(adopt_nodes.iter().any(|n| n.id.client.0 == 5
            && n.id.seq == 1
            && n.kind == canvas_core::NodeKind::Rectangle
            && (n.bounds.x - 12.0).abs() < f64::EPSILON));
        assert!(adopt_nodes.iter().any(|n| n.id.client.0 == 5
            && n.id.seq == 2
            && n.kind == canvas_core::NodeKind::Frame));
        assert!(adopt_nodes
            .iter()
            .any(|n| n.id.client.0 == 5 && n.id.seq > 2 && n.kind == canvas_core::NodeKind::Text));
    }

    #[test]
    fn deleted_id_not_reused_after_reload() {
        let rect_cmd = r#"{"CreateNode":{"kind":"Rectangle","x":10.0,"y":20.0,"width":80.0,"height":50.0,"z_index":1}}"#;
        let rect_cmd_2 = r#"{"CreateNode":{"kind":"Rectangle","x":100.0,"y":20.0,"width":80.0,"height":50.0,"z_index":2}}"#;
        let rect_cmd_3 = r#"{"CreateNode":{"kind":"Rectangle","x":200.0,"y":20.0,"width":80.0,"height":50.0,"z_index":3}}"#;

        let mut engine = CanvasEngine::new(1);
        assert!(engine.dispatch_command_str(rect_cmd).is_ok());
        assert!(engine.dispatch_command_str(rect_cmd_2).is_ok());
        assert!(engine
            .dispatch_command_str(r#"{"DeleteNode":{"id":{"client":1,"seq":2}}}"#)
            .is_ok());

        let Ok(ws) = engine.export_workspace_str() else {
            return;
        };

        let mut restored = CanvasEngine::new(1);
        assert!(restored.restore_workspace_str(&ws).is_ok());
        let Ok(created_op_json) = restored.dispatch_command_str(rect_cmd_3) else {
            return;
        };
        let Ok(created_op) = serde_json::from_str::<Op>(&created_op_json) else {
            return;
        };
        let OpPayload::CreateNode { id: new_id, .. } = created_op.payload else {
            assert_eq!("CreateNode", "unexpected payload");
            return;
        };
        assert_eq!(new_id.client.0, 1);
        assert_eq!(new_id.seq, 3);

        let Ok(nodes_json) = restored.visible_nodes_str() else {
            return;
        };
        let Ok(nodes) = serde_json::from_str::<Vec<VisibleNode>>(&nodes_json) else {
            return;
        };
        assert_eq!(nodes.len(), 2);
        assert!(nodes.iter().any(|n| n.id.client.0 == 1 && n.id.seq == 1));
        assert!(nodes.iter().any(|n| n.id.client.0 == 1 && n.id.seq == 3));

        // Backward compatibility: older workspace saves without `next_seq` still restore cleanly.
        let legacy_json = ws.replace(",\"next_seq\":3", "");
        assert!(!legacy_json.contains("\"next_seq\""));
        let mut legacy = CanvasEngine::new(1);
        assert!(legacy.restore_workspace_str(&legacy_json).is_ok());
        let Ok(legacy_op_json) = legacy.dispatch_command_str(rect_cmd_3) else {
            return;
        };
        let Ok(legacy_op) = serde_json::from_str::<Op>(&legacy_op_json) else {
            return;
        };
        let OpPayload::CreateNode { id: legacy_id, .. } = legacy_op.payload else {
            assert_eq!("CreateNode", "unexpected payload");
            return;
        };
        assert_eq!(legacy_id.client.0, 1);
        assert_eq!(legacy_id.seq, 2);
    }
}
