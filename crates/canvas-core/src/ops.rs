//! Deterministic commands, replicated CRDT operations, and document state machine.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::ids::{ClientId, LamportClock, NodeId, OpId};
use crate::scene::{FractionalOrder, LayoutMode, NodeKind, NodeRecord, SceneGraph, TextAlign};

/// Errors produced when validating commands or operations.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum CoreError {
    /// Geometry contains NaN or infinite coordinates.
    #[error("non-finite floating point input")]
    NonFiniteFloat,
    /// Size dimensions must be non-negative.
    #[error("negative node dimension")]
    NegativeDimension,
    /// Reparenting target parent does not exist, is deleted, or is not a `Frame`.
    #[error("invalid parent node")]
    InvalidParent,
    /// Reparenting would introduce a self-parent or ancestor cycle.
    #[error("parent cycle detected")]
    CycleDetected,
    /// Fractional order key is empty, malformed, or out of bounds.
    #[error("invalid fractional order key")]
    InvalidOrderKey,
    /// Project identifier is empty or contains disallowed characters.
    #[error("invalid project id")]
    InvalidProjectId,
    /// Target project does not exist in the registry.
    #[error("project not found")]
    ProjectNotFound,
    /// Project already exists in the registry.
    #[error("project already exists")]
    DuplicateProject,
    /// Operation envelope targeted a different project than the receiver.
    #[error("project mismatch")]
    ProjectMismatch,
    /// Color is not a `#RRGGBB` hex value.
    #[error("invalid color")]
    InvalidColor,
    /// Text or name exceeds the allowed length or contains a NUL byte.
    #[error("invalid text")]
    InvalidText,
    /// Font size is non-finite or outside 8..=128.
    #[error("invalid font size")]
    InvalidFontSize,
    /// Padding or gap is non-finite or outside 0..=256.
    #[error("invalid layout spacing")]
    InvalidLayout,
    /// Radius, stroke width, weight, or alignment is outside the allowed range.
    #[error("invalid appearance")]
    InvalidAppearance,
}

/// Local user intent submitted by UI or tool controllers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Command {
    /// Create a new node at world coordinates.
    CreateNode {
        /// Shape kind.
        kind: NodeKind,
        /// Top-left X coordinate.
        x: f64,
        /// Top-left Y coordinate.
        y: f64,
        /// Width (must be finite and >= 0).
        width: f64,
        /// Height (must be finite and >= 0).
        height: f64,
        /// Paint order key.
        z_index: i64,
    },
    /// Move an existing node to `[x, y]`.
    MoveNode {
        /// Target node.
        id: NodeId,
        /// New top-left X coordinate.
        x: f64,
        /// New top-left Y coordinate.
        y: f64,
    },
    /// Resize an existing node to `[width, height]`.
    ResizeNode {
        /// Target node.
        id: NodeId,
        /// New width.
        width: f64,
        /// New height.
        height: f64,
    },
    /// Tombstone-delete an existing node.
    DeleteNode {
        /// Target node.
        id: NodeId,
    },
    /// Restore a previously tombstoned node.
    RestoreNode {
        /// Target node.
        id: NodeId,
    },
    /// Reparent a node into a `Frame` (or `None` for root) with deterministic fractional order.
    ReparentNode {
        /// Target node.
        id: NodeId,
        /// Destination parent frame (`None` moves node to canvas root).
        parent: Option<NodeId>,
        /// Deterministic fractional order key among siblings.
        order: FractionalOrder,
    },
    /// Replace the fill color of an existing node.
    SetFill {
        /// Target node.
        id: NodeId,
        /// Fill color as `#RRGGBB`.
        fill: String,
    },
    /// Replace the stroke color of an existing node.
    SetStroke {
        /// Target node.
        id: NodeId,
        /// Stroke color as `#RRGGBB`.
        stroke: String,
    },
    /// Replace the text content of an existing node.
    SetText {
        /// Target node.
        id: NodeId,
        /// New text content.
        text: String,
    },
    /// Replace the layer or screen name of an existing node.
    SetName {
        /// Target node.
        id: NodeId,
        /// New name.
        name: String,
    },
    /// Replace the text size of an existing node.
    SetFontSize {
        /// Target node.
        id: NodeId,
        /// Font size in world pixels.
        font_size: f64,
    },
    /// Replace frame layout mode, padding, and gap.
    SetLayout {
        /// Target frame.
        id: NodeId,
        /// Layout mode.
        mode: LayoutMode,
        /// Inner padding.
        padding: f64,
        /// Gap between stacked children.
        gap: f64,
    },
    /// Replace radius, stroke width, text weight, and alignment.
    SetChrome {
        /// Target node.
        id: NodeId,
        /// Corner radius.
        radius: f64,
        /// Stroke width.
        stroke_width: f64,
        /// Text weight.
        font_weight: u16,
        /// Text alignment.
        align: TextAlign,
    },
}

/// Deterministic operation payload replicated across replicas.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum OpPayload {
    /// Materialize a node with initial properties.
    CreateNode {
        /// Node ID minted by the origin replica.
        id: NodeId,
        /// Shape kind.
        kind: NodeKind,
        /// Initial position `[x, y]`.
        position: [f64; 2],
        /// Initial size `[width, height]`.
        size: [f64; 2],
        /// Initial paint order key.
        z_index: i64,
    },
    /// Update node position.
    MoveNode {
        /// Target node.
        id: NodeId,
        /// New position `[x, y]`.
        position: [f64; 2],
    },
    /// Update node dimensions.
    ResizeNode {
        /// Target node.
        id: NodeId,
        /// New size `[width, height]`.
        size: [f64; 2],
    },
    /// Mark node deleted at `OpId`.
    DeleteNode {
        /// Target node.
        id: NodeId,
    },
    /// Restore a previously tombstoned node at `OpId`.
    RestoreNode {
        /// Target node.
        id: NodeId,
    },
    /// Reparent a node under `parent` (`None` = root) with fractional `order`.
    ReparentNode {
        /// Target node.
        id: NodeId,
        /// Destination parent frame (`None` = root).
        parent: Option<NodeId>,
        /// Fractional order key among siblings.
        order: FractionalOrder,
    },
    /// Update fill color.
    SetFill {
        /// Target node.
        id: NodeId,
        /// Fill color as `#RRGGBB`.
        fill: String,
    },
    /// Update stroke color.
    SetStroke {
        /// Target node.
        id: NodeId,
        /// Stroke color as `#RRGGBB`.
        stroke: String,
    },
    /// Update text content.
    SetText {
        /// Target node.
        id: NodeId,
        /// New text content.
        text: String,
    },
    /// Update layer or screen name.
    SetName {
        /// Target node.
        id: NodeId,
        /// New name.
        name: String,
    },
    /// Update text size.
    SetFontSize {
        /// Target node.
        id: NodeId,
        /// Font size in world pixels.
        font_size: f64,
    },
    /// Update frame layout.
    SetLayout {
        /// Target frame.
        id: NodeId,
        /// Layout mode.
        mode: LayoutMode,
        /// Inner padding.
        padding: f64,
        /// Gap between stacked children.
        gap: f64,
    },
    /// Update radius, stroke width, weight, and alignment.
    SetChrome {
        /// Target node.
        id: NodeId,
        /// Corner radius.
        radius: f64,
        /// Stroke width.
        stroke_width: f64,
        /// Text weight.
        font_weight: u16,
        /// Text alignment.
        align: TextAlign,
    },
}

/// Signed, totally ordered replicated operation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Op {
    /// Globally unique total-order ID.
    pub id: OpId,
    /// Mutation payload.
    pub payload: OpPayload,
}

/// Logical field register on a [`NodeRecord`] tracked for conflict-safe undo/redo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
enum RegisterKind {
    Visibility,
    Position,
    Size,
    ParentOrder,
    Fill,
    Stroke,
    Text,
    Name,
    FontSize,
    Layout,
    Chrome,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum RegisterDelta {
    Visibility {
        before: bool,
        after: bool,
        last_op: OpId,
    },
    Position {
        before: [f64; 2],
        after: [f64; 2],
        last_op: OpId,
    },
    Size {
        before: [f64; 2],
        after: [f64; 2],
        last_op: OpId,
    },
    ParentOrder {
        before_parent: Option<NodeId>,
        before_order: FractionalOrder,
        after_parent: Option<NodeId>,
        after_order: FractionalOrder,
        last_op: OpId,
    },
    Fill {
        before: String,
        after: String,
        last_op: OpId,
    },
    Stroke {
        before: String,
        after: String,
        last_op: OpId,
    },
    Text {
        before: String,
        after: String,
        last_op: OpId,
    },
    Name {
        before: String,
        after: String,
        last_op: OpId,
    },
    FontSize {
        before: f64,
        after: f64,
        last_op: OpId,
    },
    Layout {
        before_mode: LayoutMode,
        before_padding: f64,
        before_gap: f64,
        after_mode: LayoutMode,
        after_padding: f64,
        after_gap: f64,
        last_op: OpId,
    },
    Chrome {
        before_radius: f64,
        before_stroke_width: f64,
        before_weight: u16,
        before_align: TextAlign,
        after_radius: f64,
        after_stroke_width: f64,
        after_weight: u16,
        after_align: TextAlign,
        last_op: OpId,
    },
}

impl RegisterDelta {
    const fn kind(&self) -> RegisterKind {
        match self {
            Self::Visibility { .. } => RegisterKind::Visibility,
            Self::Position { .. } => RegisterKind::Position,
            Self::Size { .. } => RegisterKind::Size,
            Self::ParentOrder { .. } => RegisterKind::ParentOrder,
            Self::Fill { .. } => RegisterKind::Fill,
            Self::Stroke { .. } => RegisterKind::Stroke,
            Self::Text { .. } => RegisterKind::Text,
            Self::Name { .. } => RegisterKind::Name,
            Self::FontSize { .. } => RegisterKind::FontSize,
            Self::Layout { .. } => RegisterKind::Layout,
            Self::Chrome { .. } => RegisterKind::Chrome,
        }
    }

    fn is_noop(&self) -> bool {
        match self {
            Self::Visibility { before, after, .. } => before == after,
            Self::Position { before, after, .. } | Self::Size { before, after, .. } => {
                canonical_f64_bits(before[0]) == canonical_f64_bits(after[0])
                    && canonical_f64_bits(before[1]) == canonical_f64_bits(after[1])
            }
            Self::ParentOrder {
                before_parent,
                before_order,
                after_parent,
                after_order,
                ..
            } => before_parent == after_parent && before_order == after_order,
            Self::Fill { before, after, .. }
            | Self::Stroke { before, after, .. }
            | Self::Text { before, after, .. }
            | Self::Name { before, after, .. } => before == after,
            Self::FontSize { before, after, .. } => {
                canonical_f64_bits(*before) == canonical_f64_bits(*after)
            }
            Self::Layout {
                before_mode,
                before_padding,
                before_gap,
                after_mode,
                after_padding,
                after_gap,
                ..
            } => {
                before_mode == after_mode
                    && canonical_f64_bits(*before_padding) == canonical_f64_bits(*after_padding)
                    && canonical_f64_bits(*before_gap) == canonical_f64_bits(*after_gap)
            }
            Self::Chrome {
                before_radius,
                before_stroke_width,
                before_weight,
                before_align,
                after_radius,
                after_stroke_width,
                after_weight,
                after_align,
                ..
            } => {
                canonical_f64_bits(*before_radius) == canonical_f64_bits(*after_radius)
                    && canonical_f64_bits(*before_stroke_width)
                        == canonical_f64_bits(*after_stroke_width)
                    && before_weight == after_weight
                    && before_align == after_align
            }
        }
    }

    fn coalesce(&mut self, next: Self) {
        match (self, next) {
            (
                Self::Visibility { after, last_op, .. },
                Self::Visibility {
                    after: next_after,
                    last_op: next_op,
                    ..
                },
            ) => {
                *after = next_after;
                *last_op = next_op;
            }
            (
                Self::Position { after, last_op, .. },
                Self::Position {
                    after: next_after,
                    last_op: next_op,
                    ..
                },
            )
            | (
                Self::Size { after, last_op, .. },
                Self::Size {
                    after: next_after,
                    last_op: next_op,
                    ..
                },
            ) => {
                *after = next_after;
                *last_op = next_op;
            }
            (
                Self::ParentOrder {
                    after_parent,
                    after_order,
                    last_op,
                    ..
                },
                Self::ParentOrder {
                    after_parent: next_parent,
                    after_order: next_order,
                    last_op: next_op,
                    ..
                },
            ) => {
                *after_parent = next_parent;
                *after_order = next_order;
                *last_op = next_op;
            }
            (
                Self::Fill { after, last_op, .. },
                Self::Fill {
                    after: next_after,
                    last_op: next_op,
                    ..
                },
            )
            | (
                Self::Stroke { after, last_op, .. },
                Self::Stroke {
                    after: next_after,
                    last_op: next_op,
                    ..
                },
            )
            | (
                Self::Text { after, last_op, .. },
                Self::Text {
                    after: next_after,
                    last_op: next_op,
                    ..
                },
            )
            | (
                Self::Name { after, last_op, .. },
                Self::Name {
                    after: next_after,
                    last_op: next_op,
                    ..
                },
            ) => {
                *after = next_after;
                *last_op = next_op;
            }
            (this, next) => this.coalesce_metric(next),
        }
    }

    fn coalesce_metric(&mut self, next: Self) {
        match (self, next) {
            (
                Self::FontSize { after, last_op, .. },
                Self::FontSize {
                    after: next_after,
                    last_op: next_op,
                    ..
                },
            ) => {
                *after = next_after;
                *last_op = next_op;
            }
            (
                Self::Layout {
                    after_mode,
                    after_padding,
                    after_gap,
                    last_op,
                    ..
                },
                Self::Layout {
                    after_mode: next_mode,
                    after_padding: next_padding,
                    after_gap: next_gap,
                    last_op: next_op,
                    ..
                },
            ) => {
                *after_mode = next_mode;
                *after_padding = next_padding;
                *after_gap = next_gap;
                *last_op = next_op;
            }
            (
                Self::Chrome {
                    after_radius,
                    after_stroke_width,
                    after_weight,
                    after_align,
                    last_op,
                    ..
                },
                Self::Chrome {
                    after_radius: next_radius,
                    after_stroke_width: next_stroke,
                    after_weight: next_weight,
                    after_align: next_align,
                    last_op: next_op,
                    ..
                },
            ) => {
                *after_radius = next_radius;
                *after_stroke_width = next_stroke;
                *after_weight = next_weight;
                *after_align = next_align;
                *last_op = next_op;
            }
            _ => {}
        }
    }
}

/// Coalesced local transaction recorded for per-user undo/redo.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct UndoTransaction {
    deltas: BTreeMap<(NodeId, RegisterKind), RegisterDelta>,
}

impl UndoTransaction {
    fn record(&mut self, id: NodeId, delta: RegisterDelta) {
        let kind = delta.kind();
        match self.deltas.get_mut(&(id, kind)) {
            Some(existing) => existing.coalesce(delta),
            None => {
                self.deltas.insert((id, kind), delta);
            }
        }
    }

    fn has_effective_changes(&self) -> bool {
        self.deltas.values().any(|d| !d.is_noop())
    }
}

/// Deterministic collaborative document replica.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Document {
    /// Local replica identifier.
    pub client_id: ClientId,
    /// Local Lamport clock.
    pub clock: LamportClock,
    /// Monotonic node sequence counter for this replica.
    pub next_seq: u64,
    /// Ordered scene state.
    pub scene: SceneGraph,
    /// Seen operation IDs for idempotent deduplication.
    pub applied_ops: BTreeSet<OpId>,
    /// Per-user local undo history (oldest to newest).
    #[serde(default)]
    undo_stack: Vec<UndoTransaction>,
    /// Per-user local redo history (oldest to newest).
    #[serde(default)]
    redo_stack: Vec<UndoTransaction>,
    /// Active open transaction grouping multi-event gestures (e.g. pointer drag).
    #[serde(default)]
    active_tx: Option<UndoTransaction>,
    /// Nesting depth for `begin_transaction` / `commit_transaction`.
    #[serde(default)]
    tx_depth: usize,
    /// Latest winning remote `OpId` observed per `(NodeId, RegisterKind)` to avoid clobbering concurrent remote edits.
    #[serde(default)]
    last_remote_write: BTreeMap<(NodeId, RegisterKind), OpId>,
}

impl Document {
    /// Creates an empty document for `client_id`.
    #[must_use]
    pub fn new(client_id: ClientId) -> Self {
        Self {
            client_id,
            clock: LamportClock(0),
            next_seq: 1,
            scene: SceneGraph::default(),
            applied_ops: BTreeSet::new(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            active_tx: None,
            tx_depth: 0,
            last_remote_write: BTreeMap::new(),
        }
    }

    /// Begins or nests a local transaction so subsequent [`Document::dispatch`] calls
    /// coalesce into one undoable gesture until [`Document::commit_transaction`].
    pub fn begin_transaction(&mut self) {
        if self.tx_depth == 0 {
            self.active_tx = Some(UndoTransaction::default());
        }
        self.tx_depth = self.tx_depth.saturating_add(1);
    }

    /// Commits the current local transaction onto the undo stack if it produced net changes.
    ///
    /// Returns `true` if a non-empty transaction was committed.
    pub fn commit_transaction(&mut self) -> bool {
        if self.tx_depth == 0 {
            return false;
        }
        self.tx_depth -= 1;
        if self.tx_depth > 0 {
            return false;
        }
        let Some(tx) = self.active_tx.take() else {
            return false;
        };
        if !tx.has_effective_changes() {
            return false;
        }
        self.undo_stack.push(tx);
        self.redo_stack.clear();
        true
    }

    /// Returns `true` if there is at least one local transaction to undo.
    #[must_use]
    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
            || self
                .active_tx
                .as_ref()
                .is_some_and(UndoTransaction::has_effective_changes)
    }

    /// Returns `true` if there is at least one local transaction to redo.
    #[must_use]
    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    /// Returns the number of committed local undo transactions.
    #[must_use]
    pub fn undo_depth(&self) -> usize {
        self.undo_stack.len()
    }

    /// Returns the number of local redo transactions.
    #[must_use]
    pub fn redo_depth(&self) -> usize {
        self.redo_stack.len()
    }

    /// Undoes the latest local transaction by emitting compensating inverse [`Op`]s.
    ///
    /// Only reverts registers still owned locally (never clobbering newer concurrent
    /// remote edits or nodes created by other clients).
    ///
    /// # Errors
    /// Returns [`CoreError`] if applying a compensating operation fails.
    pub fn undo(&mut self) -> Result<Vec<Op>, CoreError> {
        if self.tx_depth > 0 {
            self.tx_depth = 1;
            self.commit_transaction();
        }
        let Some(mut tx) = self.undo_stack.pop() else {
            return Ok(Vec::new());
        };
        let emitted = self.apply_transaction_deltas(&mut tx, true)?;
        self.redo_stack.push(tx);
        Ok(emitted)
    }

    /// Redoes the most recently undone local transaction by emitting compensating [`Op`]s.
    ///
    /// Skips registers overwritten by concurrent remote edits since the undo.
    ///
    /// # Errors
    /// Returns [`CoreError`] if applying a compensating operation fails.
    pub fn redo(&mut self) -> Result<Vec<Op>, CoreError> {
        if self.tx_depth > 0 {
            self.tx_depth = 1;
            self.commit_transaction();
        }
        let Some(mut tx) = self.redo_stack.pop() else {
            return Ok(Vec::new());
        };
        let emitted = self.apply_transaction_deltas(&mut tx, false)?;
        self.undo_stack.push(tx);
        Ok(emitted)
    }

    /// Validates and applies a local [`Command`], emitting the replicated [`Op`].
    ///
    /// # Errors
    /// Returns [`CoreError`] if coordinates are non-finite, dimensions are negative,
    /// or reparenting targets an invalid parent / introduces a cycle.
    pub fn dispatch(&mut self, command: &Command) -> Result<Op, CoreError> {
        let payload = self.build_command_payload(command)?;
        let before = self.capture_before_state(command, &payload);
        let op_id = self.mint_op_id();
        let op = Op { id: op_id, payload };
        self.apply_op(&op)?;

        if let Some((id, delta)) = self.build_delta_after_apply(before, op_id) {
            if let Some(active) = self.active_tx.as_mut() {
                active.record(id, delta);
            } else if !delta.is_noop() {
                let mut tx = UndoTransaction::default();
                tx.record(id, delta);
                self.undo_stack.push(tx);
                self.redo_stack.clear();
            }
        }

        Ok(op)
    }

    /// Advances `next_seq` so it is strictly greater than any existing node's
    /// sequence number belonging to `self.client_id`.
    pub fn sync_next_seq(&mut self) {
        let max_existing = self
            .scene
            .nodes
            .keys()
            .filter(|id| id.client == self.client_id)
            .map(|id| id.seq)
            .max();
        if let Some(max_seq) = max_existing {
            let floor = max_seq.saturating_add(1);
            if self.next_seq < floor {
                self.next_seq = floor;
            }
        }
    }

    fn build_command_payload(&mut self, command: &Command) -> Result<OpPayload, CoreError> {
        match command {
            Command::CreateNode {
                kind,
                x,
                y,
                width,
                height,
                z_index,
            } => {
                validate_finite_pair([*x, *y])?;
                validate_size([*width, *height])?;
                self.sync_next_seq();
                let id = NodeId {
                    client: self.client_id,
                    seq: self.next_seq,
                };
                self.next_seq = self.next_seq.saturating_add(1);
                Ok(OpPayload::CreateNode {
                    id,
                    kind: *kind,
                    position: [*x, *y],
                    size: [*width, *height],
                    z_index: *z_index,
                })
            }
            Command::MoveNode { id, x, y } => {
                validate_finite_pair([*x, *y])?;
                Ok(OpPayload::MoveNode {
                    id: *id,
                    position: [*x, *y],
                })
            }
            Command::ResizeNode { id, width, height } => {
                validate_size([*width, *height])?;
                Ok(OpPayload::ResizeNode {
                    id: *id,
                    size: [*width, *height],
                })
            }
            Command::DeleteNode { id } => Ok(OpPayload::DeleteNode { id: *id }),
            Command::RestoreNode { id } => Ok(OpPayload::RestoreNode { id: *id }),
            Command::ReparentNode { id, parent, order } => {
                if FractionalOrder::parse(order.as_str()).is_none() {
                    return Err(CoreError::InvalidOrderKey);
                }
                if *parent == Some(*id) {
                    return Err(CoreError::CycleDetected);
                }
                if let Some(parent_id) = parent {
                    let Some(parent_rec) = self.scene.nodes.get(parent_id) else {
                        return Err(CoreError::InvalidParent);
                    };
                    if !parent_rec.is_visible() || parent_rec.kind.value != NodeKind::Frame {
                        return Err(CoreError::InvalidParent);
                    }
                    if self.scene.is_ancestor(*id, *parent_id) {
                        return Err(CoreError::CycleDetected);
                    }
                }
                Ok(OpPayload::ReparentNode {
                    id: *id,
                    parent: *parent,
                    order: order.clone(),
                })
            }
            Command::SetFill { .. }
            | Command::SetStroke { .. }
            | Command::SetText { .. }
            | Command::SetName { .. }
            | Command::SetFontSize { .. }
            | Command::SetLayout { .. }
            | Command::SetChrome { .. } => Self::build_style_payload(command),
        }
    }

    fn build_style_payload(command: &Command) -> Result<OpPayload, CoreError> {
        match command {
            Command::SetFill { id, fill } => {
                let fill = normalize_color(fill)?;
                Ok(OpPayload::SetFill { id: *id, fill })
            }
            Command::SetStroke { id, stroke } => {
                let stroke = normalize_color(stroke)?;
                Ok(OpPayload::SetStroke { id: *id, stroke })
            }
            Command::SetText { id, text } => {
                validate_text(text, 2048)?;
                Ok(OpPayload::SetText {
                    id: *id,
                    text: text.clone(),
                })
            }
            Command::SetName { id, name } => {
                validate_text(name, 128)?;
                Ok(OpPayload::SetName {
                    id: *id,
                    name: name.clone(),
                })
            }
            Command::SetFontSize { id, font_size } => {
                validate_font_size(*font_size)?;
                Ok(OpPayload::SetFontSize {
                    id: *id,
                    font_size: *font_size,
                })
            }
            Command::SetLayout {
                id,
                mode,
                padding,
                gap,
            } => {
                validate_spacing(*padding)?;
                validate_spacing(*gap)?;
                Ok(OpPayload::SetLayout {
                    id: *id,
                    mode: *mode,
                    padding: *padding,
                    gap: *gap,
                })
            }
            Command::SetChrome {
                id,
                radius,
                stroke_width,
                font_weight,
                align,
            } => {
                validate_chrome(*radius, *stroke_width, *font_weight)?;
                Ok(OpPayload::SetChrome {
                    id: *id,
                    radius: *radius,
                    stroke_width: *stroke_width,
                    font_weight: *font_weight,
                    align: *align,
                })
            }
            _ => Err(CoreError::InvalidText),
        }
    }

    fn capture_before_state(&self, command: &Command, payload: &OpPayload) -> BeforeDeltaState {
        match (command, payload) {
            (Command::CreateNode { .. }, OpPayload::CreateNode { id, .. }) => {
                BeforeDeltaState::Visibility {
                    id: *id,
                    before: false,
                }
            }
            (Command::DeleteNode { id } | Command::RestoreNode { id }, _) => {
                let before = self.scene.nodes.get(id).is_some_and(NodeRecord::is_visible);
                BeforeDeltaState::Visibility { id: *id, before }
            }
            (Command::MoveNode { id, x, y }, _) => BeforeDeltaState::Position {
                id: *id,
                before: self
                    .scene
                    .nodes
                    .get(id)
                    .map_or([0.0, 0.0], |r| r.position.value),
                after: [*x, *y],
            },
            (Command::ResizeNode { id, width, height }, _) => BeforeDeltaState::Size {
                id: *id,
                before: self
                    .scene
                    .nodes
                    .get(id)
                    .map_or([100.0, 100.0], |r| r.size.value),
                after: [*width, *height],
            },
            (Command::ReparentNode { id, parent, order }, _) => {
                let (before_parent, before_order) = self.scene.nodes.get(id).map_or_else(
                    || (None, FractionalOrder::from_z_index(0)),
                    |r| (r.parent.value, r.order.value.clone()),
                );
                BeforeDeltaState::ParentOrder {
                    id: *id,
                    before_parent,
                    before_order,
                    after_parent: *parent,
                    after_order: order.clone(),
                }
            }
            (
                Command::SetFill { .. }
                | Command::SetStroke { .. }
                | Command::SetText { .. }
                | Command::SetName { .. }
                | Command::SetFontSize { .. }
                | Command::SetLayout { .. }
                | Command::SetChrome { .. },
                _,
            ) => self.capture_style_before(payload),
            _ => BeforeDeltaState::None,
        }
    }

    fn capture_style_before(&self, payload: &OpPayload) -> BeforeDeltaState {
        match payload {
            OpPayload::SetFill { id, fill } => BeforeDeltaState::Fill {
                id: *id,
                before: self
                    .scene
                    .nodes
                    .get(id)
                    .map_or_else(String::new, |r| r.fill.value.clone()),
                after: fill.clone(),
            },
            OpPayload::SetStroke { id, stroke } => BeforeDeltaState::Stroke {
                id: *id,
                before: self
                    .scene
                    .nodes
                    .get(id)
                    .map_or_else(String::new, |r| r.stroke.value.clone()),
                after: stroke.clone(),
            },
            OpPayload::SetText { id, text } => BeforeDeltaState::Text {
                id: *id,
                before: self
                    .scene
                    .nodes
                    .get(id)
                    .map_or_else(String::new, |r| r.text.value.clone()),
                after: text.clone(),
            },
            OpPayload::SetName { id, name } => BeforeDeltaState::Name {
                id: *id,
                before: self
                    .scene
                    .nodes
                    .get(id)
                    .map_or_else(String::new, |r| r.name.value.clone()),
                after: name.clone(),
            },
            OpPayload::SetFontSize { id, font_size } => BeforeDeltaState::FontSize {
                id: *id,
                before: self.scene.nodes.get(id).map_or(16.0, |r| r.font_size.value),
                after: *font_size,
            },
            OpPayload::SetLayout {
                id,
                mode,
                padding,
                gap,
            } => {
                let (before_mode, before_padding, before_gap) = self
                    .scene
                    .nodes
                    .get(id)
                    .map_or((LayoutMode::None, 16.0, 8.0), |r| {
                        (r.layout.value, r.padding.value, r.gap.value)
                    });
                BeforeDeltaState::Layout {
                    id: *id,
                    before_mode,
                    before_padding,
                    before_gap,
                    after_mode: *mode,
                    after_padding: *padding,
                    after_gap: *gap,
                }
            }
            OpPayload::SetChrome {
                id,
                radius,
                stroke_width,
                font_weight,
                align,
            } => {
                let (before_radius, before_stroke_width, before_weight, before_align) = self
                    .scene
                    .nodes
                    .get(id)
                    .map_or((0.0, 1.0, 500, TextAlign::Left), |r| {
                        (
                            r.radius.value,
                            r.stroke_width.value,
                            r.font_weight.value,
                            r.align.value,
                        )
                    });
                BeforeDeltaState::Chrome {
                    id: *id,
                    before_radius,
                    before_stroke_width,
                    before_weight,
                    before_align,
                    after_radius: *radius,
                    after_stroke_width: *stroke_width,
                    after_weight: *font_weight,
                    after_align: *align,
                }
            }
            _ => BeforeDeltaState::None,
        }
    }

    fn build_delta_after_apply(
        &self,
        before: BeforeDeltaState,
        op_id: OpId,
    ) -> Option<(NodeId, RegisterDelta)> {
        match before {
            BeforeDeltaState::None => None,
            BeforeDeltaState::Visibility { id, before } => {
                let after = self
                    .scene
                    .nodes
                    .get(&id)
                    .is_some_and(NodeRecord::is_visible);
                Some((
                    id,
                    RegisterDelta::Visibility {
                        before,
                        after,
                        last_op: op_id,
                    },
                ))
            }
            BeforeDeltaState::Position { id, before, after } => Some((
                id,
                RegisterDelta::Position {
                    before,
                    after,
                    last_op: op_id,
                },
            )),
            BeforeDeltaState::Size { id, before, after } => Some((
                id,
                RegisterDelta::Size {
                    before,
                    after,
                    last_op: op_id,
                },
            )),
            BeforeDeltaState::ParentOrder {
                id,
                before_parent,
                before_order,
                after_parent,
                after_order,
            } => Some((
                id,
                RegisterDelta::ParentOrder {
                    before_parent,
                    before_order,
                    after_parent,
                    after_order,
                    last_op: op_id,
                },
            )),
            BeforeDeltaState::Fill { .. }
            | BeforeDeltaState::Stroke { .. }
            | BeforeDeltaState::Text { .. }
            | BeforeDeltaState::Name { .. }
            | BeforeDeltaState::FontSize { .. }
            | BeforeDeltaState::Layout { .. }
            | BeforeDeltaState::Chrome { .. } => Self::style_register_delta(before, op_id),
        }
    }

    fn style_register_delta(
        before: BeforeDeltaState,
        op_id: OpId,
    ) -> Option<(NodeId, RegisterDelta)> {
        match before {
            BeforeDeltaState::Fill { id, before, after } => Some((
                id,
                RegisterDelta::Fill {
                    before,
                    after,
                    last_op: op_id,
                },
            )),
            BeforeDeltaState::Stroke { id, before, after } => Some((
                id,
                RegisterDelta::Stroke {
                    before,
                    after,
                    last_op: op_id,
                },
            )),
            BeforeDeltaState::Text { id, before, after } => Some((
                id,
                RegisterDelta::Text {
                    before,
                    after,
                    last_op: op_id,
                },
            )),
            BeforeDeltaState::Name { id, before, after } => Some((
                id,
                RegisterDelta::Name {
                    before,
                    after,
                    last_op: op_id,
                },
            )),
            BeforeDeltaState::FontSize { id, before, after } => Some((
                id,
                RegisterDelta::FontSize {
                    before,
                    after,
                    last_op: op_id,
                },
            )),
            BeforeDeltaState::Layout {
                id,
                before_mode,
                before_padding,
                before_gap,
                after_mode,
                after_padding,
                after_gap,
            } => Some((
                id,
                RegisterDelta::Layout {
                    before_mode,
                    before_padding,
                    before_gap,
                    after_mode,
                    after_padding,
                    after_gap,
                    last_op: op_id,
                },
            )),
            BeforeDeltaState::Chrome {
                id,
                before_radius,
                before_stroke_width,
                before_weight,
                before_align,
                after_radius,
                after_stroke_width,
                after_weight,
                after_align,
            } => Some((
                id,
                RegisterDelta::Chrome {
                    before_radius,
                    before_stroke_width,
                    before_weight,
                    before_align,
                    after_radius,
                    after_stroke_width,
                    after_weight,
                    after_align,
                    last_op: op_id,
                },
            )),
            _ => None,
        }
    }

    /// Idempotently applies a local or remote [`Op`] to the document.
    ///
    /// Returns `Ok(true)` if newly applied, or `Ok(false)` if already seen.
    ///
    /// # Errors
    /// Returns [`CoreError`] if the operation payload contains invalid floats, negative sizes,
    /// malformed fractional order keys, or self-parenting.
    pub fn apply_op(&mut self, op: &Op) -> Result<bool, CoreError> {
        if self.applied_ops.contains(&op.id) {
            return Ok(false);
        }

        self.clock = self.clock.witness(op.id.clock);
        let is_remote = op.id.client != self.client_id;

        match &op.payload {
            OpPayload::CreateNode {
                id,
                kind,
                position,
                size,
                z_index,
            } => {
                self.apply_create_node_op(
                    op.id, *id, *kind, *position, *size, *z_index, is_remote,
                )?;
            }
            OpPayload::MoveNode { id, position } => {
                validate_finite_pair(*position)?;
                let record = self
                    .scene
                    .nodes
                    .entry(*id)
                    .or_insert_with(|| NodeRecord::placeholder(*id));
                if record.position.merge(op.id, *position) && is_remote {
                    self.record_remote_write(*id, RegisterKind::Position, op.id);
                }
            }
            OpPayload::ResizeNode { id, size } => {
                validate_size(*size)?;
                let record = self
                    .scene
                    .nodes
                    .entry(*id)
                    .or_insert_with(|| NodeRecord::placeholder(*id));
                if record.size.merge(op.id, *size) && is_remote {
                    self.record_remote_write(*id, RegisterKind::Size, op.id);
                }
            }
            OpPayload::DeleteNode { id } => {
                let record = self
                    .scene
                    .nodes
                    .entry(*id)
                    .or_insert_with(|| NodeRecord::placeholder(*id));
                let prev_deleted = record.deleted_at;
                record.deleted_at = Some(match prev_deleted {
                    Some(prev) => prev.max(op.id),
                    None => op.id,
                });
                if is_remote && record.deleted_at != prev_deleted {
                    self.record_remote_write(*id, RegisterKind::Visibility, op.id);
                }
            }
            OpPayload::RestoreNode { id } => {
                let record = self
                    .scene
                    .nodes
                    .entry(*id)
                    .or_insert_with(|| NodeRecord::placeholder(*id));
                let prev_created = record.created_at;
                record.created_at = Some(match prev_created {
                    Some(prev) => prev.max(op.id),
                    None => op.id,
                });
                if is_remote && record.created_at != prev_created {
                    self.record_remote_write(*id, RegisterKind::Visibility, op.id);
                }
            }
            OpPayload::ReparentNode { id, parent, order } => {
                if FractionalOrder::parse(order.as_str()).is_none() {
                    return Err(CoreError::InvalidOrderKey);
                }
                if *parent == Some(*id) {
                    return Err(CoreError::CycleDetected);
                }
                let record = self
                    .scene
                    .nodes
                    .entry(*id)
                    .or_insert_with(|| NodeRecord::placeholder(*id));
                let parent_changed = record.parent.merge(op.id, *parent);
                let order_changed = record.order.merge(op.id, order.clone());
                if is_remote && (parent_changed || order_changed) {
                    self.record_remote_write(*id, RegisterKind::ParentOrder, op.id);
                }
            }
            OpPayload::SetFill { .. }
            | OpPayload::SetStroke { .. }
            | OpPayload::SetText { .. }
            | OpPayload::SetName { .. }
            | OpPayload::SetFontSize { .. }
            | OpPayload::SetLayout { .. }
            | OpPayload::SetChrome { .. } => {
                self.apply_style_op(op, is_remote)?;
            }
        }

        self.applied_ops.insert(op.id);
        Ok(true)
    }

    fn apply_style_op(&mut self, op: &Op, is_remote: bool) -> Result<(), CoreError> {
        match &op.payload {
            OpPayload::SetFill { id, fill } => {
                let fill = normalize_color(fill)?;
                let record = self
                    .scene
                    .nodes
                    .entry(*id)
                    .or_insert_with(|| NodeRecord::placeholder(*id));
                if record.fill.merge(op.id, fill) && is_remote {
                    self.record_remote_write(*id, RegisterKind::Fill, op.id);
                }
            }
            OpPayload::SetStroke { id, stroke } => {
                let stroke = normalize_color(stroke)?;
                let record = self
                    .scene
                    .nodes
                    .entry(*id)
                    .or_insert_with(|| NodeRecord::placeholder(*id));
                if record.stroke.merge(op.id, stroke) && is_remote {
                    self.record_remote_write(*id, RegisterKind::Stroke, op.id);
                }
            }
            OpPayload::SetText { id, text } => {
                validate_text(text, 2048)?;
                let record = self
                    .scene
                    .nodes
                    .entry(*id)
                    .or_insert_with(|| NodeRecord::placeholder(*id));
                if record.text.merge(op.id, text.clone()) && is_remote {
                    self.record_remote_write(*id, RegisterKind::Text, op.id);
                }
            }
            OpPayload::SetName { id, name } => {
                validate_text(name, 128)?;
                let record = self
                    .scene
                    .nodes
                    .entry(*id)
                    .or_insert_with(|| NodeRecord::placeholder(*id));
                if record.name.merge(op.id, name.clone()) && is_remote {
                    self.record_remote_write(*id, RegisterKind::Name, op.id);
                }
            }
            OpPayload::SetFontSize { id, font_size } => {
                validate_font_size(*font_size)?;
                let record = self
                    .scene
                    .nodes
                    .entry(*id)
                    .or_insert_with(|| NodeRecord::placeholder(*id));
                if record.font_size.merge(op.id, *font_size) && is_remote {
                    self.record_remote_write(*id, RegisterKind::FontSize, op.id);
                }
            }
            OpPayload::SetLayout {
                id,
                mode,
                padding,
                gap,
            } => {
                validate_spacing(*padding)?;
                validate_spacing(*gap)?;
                let record = self
                    .scene
                    .nodes
                    .entry(*id)
                    .or_insert_with(|| NodeRecord::placeholder(*id));
                let mode_changed = record.layout.merge(op.id, *mode);
                let padding_changed = record.padding.merge(op.id, *padding);
                let gap_changed = record.gap.merge(op.id, *gap);
                if is_remote && (mode_changed || padding_changed || gap_changed) {
                    self.record_remote_write(*id, RegisterKind::Layout, op.id);
                }
            }
            OpPayload::SetChrome { .. } => self.apply_chrome_op(op, is_remote)?,
            _ => {}
        }
        Ok(())
    }

    fn apply_chrome_op(&mut self, op: &Op, is_remote: bool) -> Result<(), CoreError> {
        let OpPayload::SetChrome {
            id,
            radius,
            stroke_width,
            font_weight,
            align,
        } = &op.payload
        else {
            return Ok(());
        };
        validate_chrome(*radius, *stroke_width, *font_weight)?;
        let record = self
            .scene
            .nodes
            .entry(*id)
            .or_insert_with(|| NodeRecord::placeholder(*id));
        let radius_changed = record.radius.merge(op.id, *radius);
        let stroke_changed = record.stroke_width.merge(op.id, *stroke_width);
        let weight_changed = record.font_weight.merge(op.id, *font_weight);
        let align_changed = record.align.merge(op.id, *align);
        if is_remote && (radius_changed || stroke_changed || weight_changed || align_changed) {
            self.record_remote_write(*id, RegisterKind::Chrome, op.id);
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_create_node_op(
        &mut self,
        op_id: OpId,
        id: NodeId,
        kind: NodeKind,
        position: [f64; 2],
        size: [f64; 2],
        z_index: i64,
        is_remote: bool,
    ) -> Result<(), CoreError> {
        validate_finite_pair(position)?;
        validate_size(size)?;
        if id.client == self.client_id {
            let floor = id.seq.saturating_add(1);
            if self.next_seq < floor {
                self.next_seq = floor;
            }
        }
        let record = self
            .scene
            .nodes
            .entry(id)
            .or_insert_with(|| NodeRecord::placeholder(id));
        let prev_created = record.created_at;
        record.created_at = Some(match prev_created {
            Some(prev) => prev.max(op_id),
            None => op_id,
        });
        record.kind.merge(op_id, kind);
        let pos_changed = record.position.merge(op_id, position);
        let size_changed = record.size.merge(op_id, size);
        record.z_index.merge(op_id, z_index);
        let parent_changed = record.parent.merge(op_id, None);
        let order_changed = record
            .order
            .merge(op_id, FractionalOrder::from_z_index(z_index));
        if record.fill.stamp.is_none() {
            record.fill.merge(op_id, kind.default_fill().to_string());
        }
        if record.stroke.stamp.is_none() {
            record
                .stroke
                .merge(op_id, kind.default_stroke().to_string());
        }
        if record.text.stamp.is_none() {
            record.text.merge(op_id, kind.default_text().to_string());
        }
        if record.name.stamp.is_none() {
            record.name.merge(op_id, kind.default_name().to_string());
        }
        if record.font_size.stamp.is_none() {
            record.font_size.merge(op_id, kind.default_font_size());
        }
        if record.layout.stamp.is_none() {
            record.layout.merge(op_id, LayoutMode::None);
        }
        if record.padding.stamp.is_none() {
            record.padding.merge(op_id, 16.0);
        }
        if record.gap.stamp.is_none() {
            record.gap.merge(op_id, 8.0);
        }
        if record.radius.stamp.is_none() {
            record.radius.merge(op_id, 0.0);
        }
        if record.stroke_width.stamp.is_none() {
            record.stroke_width.merge(op_id, 1.0);
        }
        if record.font_weight.stamp.is_none() {
            record.font_weight.merge(op_id, 500);
        }
        if record.align.stamp.is_none() {
            record.align.merge(op_id, TextAlign::Left);
        }

        if is_remote {
            if record.created_at != prev_created {
                self.record_remote_write(id, RegisterKind::Visibility, op_id);
            }
            if pos_changed {
                self.record_remote_write(id, RegisterKind::Position, op_id);
            }
            if size_changed {
                self.record_remote_write(id, RegisterKind::Size, op_id);
            }
            if parent_changed || order_changed {
                self.record_remote_write(id, RegisterKind::ParentOrder, op_id);
            }
        }
        Ok(())
    }

    fn record_remote_write(&mut self, id: NodeId, reg: RegisterKind, op_id: OpId) {
        self.last_remote_write
            .entry((id, reg))
            .and_modify(|prev| {
                if op_id > *prev {
                    *prev = op_id;
                }
            })
            .or_insert(op_id);
    }

    fn can_compensate(&self, id: NodeId, reg: RegisterKind, last_local_op: OpId) -> bool {
        if let Some(&remote_op) = self.last_remote_write.get(&(id, reg)) {
            if remote_op > last_local_op {
                return false;
            }
        }
        let Some(rec) = self.scene.nodes.get(&id) else {
            return false;
        };
        match reg {
            RegisterKind::Visibility => true,
            RegisterKind::Position => {
                rec.is_visible()
                    && rec
                        .position
                        .stamp
                        .is_some_and(|s| s.client == self.client_id)
            }
            RegisterKind::Size => {
                rec.is_visible() && rec.size.stamp.is_some_and(|s| s.client == self.client_id)
            }
            RegisterKind::ParentOrder => {
                rec.is_visible()
                    && (rec.parent.stamp.is_some_and(|s| s.client == self.client_id)
                        || rec.order.stamp.is_some_and(|s| s.client == self.client_id))
            }
            RegisterKind::Fill => {
                rec.is_visible() && rec.fill.stamp.is_some_and(|s| s.client == self.client_id)
            }
            RegisterKind::Stroke => {
                rec.is_visible() && rec.stroke.stamp.is_some_and(|s| s.client == self.client_id)
            }
            RegisterKind::Text => {
                rec.is_visible() && rec.text.stamp.is_some_and(|s| s.client == self.client_id)
            }
            RegisterKind::Name => {
                rec.is_visible() && rec.name.stamp.is_some_and(|s| s.client == self.client_id)
            }
            RegisterKind::FontSize => {
                rec.is_visible()
                    && rec
                        .font_size
                        .stamp
                        .is_some_and(|s| s.client == self.client_id)
            }
            RegisterKind::Layout => {
                rec.is_visible()
                    && (rec.layout.stamp.is_some_and(|s| s.client == self.client_id)
                        || rec
                            .padding
                            .stamp
                            .is_some_and(|s| s.client == self.client_id)
                        || rec.gap.stamp.is_some_and(|s| s.client == self.client_id))
            }
            RegisterKind::Chrome => {
                rec.is_visible()
                    && (rec.radius.stamp.is_some_and(|s| s.client == self.client_id)
                        || rec
                            .stroke_width
                            .stamp
                            .is_some_and(|s| s.client == self.client_id)
                        || rec
                            .font_weight
                            .stamp
                            .is_some_and(|s| s.client == self.client_id)
                        || rec.align.stamp.is_some_and(|s| s.client == self.client_id))
            }
        }
    }

    fn apply_transaction_deltas(
        &mut self,
        tx: &mut UndoTransaction,
        is_undo: bool,
    ) -> Result<Vec<Op>, CoreError> {
        let mut emitted = Vec::new();
        self.apply_visibility_deltas(tx, is_undo, true, &mut emitted)?;
        self.apply_property_deltas(tx, is_undo, &mut emitted)?;
        self.apply_visibility_deltas(tx, is_undo, false, &mut emitted)?;
        Ok(emitted)
    }

    fn apply_visibility_deltas(
        &mut self,
        tx: &mut UndoTransaction,
        is_undo: bool,
        restore_pass: bool,
        emitted: &mut Vec<Op>,
    ) -> Result<(), CoreError> {
        for ((id, _), delta) in &mut tx.deltas {
            if delta.is_noop() {
                continue;
            }
            let RegisterDelta::Visibility {
                before,
                after,
                last_op,
            } = delta
            else {
                continue;
            };
            let target_visible = if is_undo { *before } else { *after };
            if target_visible != restore_pass
                || !self.can_compensate(*id, RegisterKind::Visibility, *last_op)
            {
                continue;
            }
            let payload = if restore_pass {
                if !self
                    .scene
                    .nodes
                    .get(id)
                    .is_some_and(|r| r.created_at.is_some() && !r.is_visible())
                {
                    continue;
                }
                OpPayload::RestoreNode { id: *id }
            } else {
                if !self.scene.nodes.get(id).is_some_and(NodeRecord::is_visible) {
                    continue;
                }
                OpPayload::DeleteNode { id: *id }
            };
            let op = Op {
                id: self.mint_op_id(),
                payload,
            };
            self.apply_op(&op)?;
            *last_op = op.id;
            emitted.push(op);
        }
        Ok(())
    }

    fn apply_property_deltas(
        &mut self,
        tx: &mut UndoTransaction,
        is_undo: bool,
        emitted: &mut Vec<Op>,
    ) -> Result<(), CoreError> {
        for ((id, _), delta) in &mut tx.deltas {
            if delta.is_noop() {
                continue;
            }
            match delta {
                RegisterDelta::Visibility { .. } => {}
                RegisterDelta::Position {
                    before,
                    after,
                    last_op,
                } => {
                    let target = if is_undo { *before } else { *after };
                    if self.can_compensate(*id, RegisterKind::Position, *last_op) {
                        let op = Op {
                            id: self.mint_op_id(),
                            payload: OpPayload::MoveNode {
                                id: *id,
                                position: target,
                            },
                        };
                        self.apply_op(&op)?;
                        *last_op = op.id;
                        emitted.push(op);
                    }
                }
                RegisterDelta::Size {
                    before,
                    after,
                    last_op,
                } => {
                    let target = if is_undo { *before } else { *after };
                    if self.can_compensate(*id, RegisterKind::Size, *last_op) {
                        let op = Op {
                            id: self.mint_op_id(),
                            payload: OpPayload::ResizeNode {
                                id: *id,
                                size: target,
                            },
                        };
                        self.apply_op(&op)?;
                        *last_op = op.id;
                        emitted.push(op);
                    }
                }
                RegisterDelta::ParentOrder {
                    before_parent,
                    before_order,
                    after_parent,
                    after_order,
                    last_op,
                } => {
                    let (raw_parent, target_order) = if is_undo {
                        (*before_parent, before_order.clone())
                    } else {
                        (*after_parent, after_order.clone())
                    };
                    if self.can_compensate(*id, RegisterKind::ParentOrder, *last_op) {
                        let safe_parent = raw_parent.filter(|pid| {
                            *pid != *id
                                && self.scene.nodes.get(pid).is_some_and(|r| {
                                    r.is_visible() && r.kind.value == NodeKind::Frame
                                })
                                && !self.scene.is_ancestor(*id, *pid)
                        });
                        let op = Op {
                            id: self.mint_op_id(),
                            payload: OpPayload::ReparentNode {
                                id: *id,
                                parent: safe_parent,
                                order: target_order,
                            },
                        };
                        self.apply_op(&op)?;
                        *last_op = op.id;
                        emitted.push(op);
                    }
                }
                RegisterDelta::Fill { .. }
                | RegisterDelta::Stroke { .. }
                | RegisterDelta::Text { .. }
                | RegisterDelta::Name { .. }
                | RegisterDelta::FontSize { .. }
                | RegisterDelta::Layout { .. }
                | RegisterDelta::Chrome { .. } => {
                    self.apply_style_delta(*id, delta, is_undo, emitted)?;
                }
            }
        }
        Ok(())
    }

    fn apply_style_delta(
        &mut self,
        id: NodeId,
        delta: &mut RegisterDelta,
        is_undo: bool,
        emitted: &mut Vec<Op>,
    ) -> Result<(), CoreError> {
        let (reg, target, last_op) = match delta {
            RegisterDelta::Fill {
                before,
                after,
                last_op,
            } => (
                RegisterKind::Fill,
                if is_undo {
                    before.clone()
                } else {
                    after.clone()
                },
                last_op,
            ),
            RegisterDelta::Stroke {
                before,
                after,
                last_op,
            } => (
                RegisterKind::Stroke,
                if is_undo {
                    before.clone()
                } else {
                    after.clone()
                },
                last_op,
            ),
            RegisterDelta::Text {
                before,
                after,
                last_op,
            } => (
                RegisterKind::Text,
                if is_undo {
                    before.clone()
                } else {
                    after.clone()
                },
                last_op,
            ),
            RegisterDelta::Name {
                before,
                after,
                last_op,
            } => (
                RegisterKind::Name,
                if is_undo {
                    before.clone()
                } else {
                    after.clone()
                },
                last_op,
            ),
            RegisterDelta::FontSize { .. }
            | RegisterDelta::Layout { .. }
            | RegisterDelta::Chrome { .. } => {
                return self.apply_metric_delta(id, delta, is_undo, emitted);
            }
            _ => return Ok(()),
        };
        if !self.can_compensate(id, reg, *last_op) {
            return Ok(());
        }
        let payload = match reg {
            RegisterKind::Fill => OpPayload::SetFill { id, fill: target },
            RegisterKind::Stroke => OpPayload::SetStroke { id, stroke: target },
            RegisterKind::Text => OpPayload::SetText { id, text: target },
            RegisterKind::Name => OpPayload::SetName { id, name: target },
            _ => return Ok(()),
        };
        let op = Op {
            id: self.mint_op_id(),
            payload,
        };
        self.apply_op(&op)?;
        *last_op = op.id;
        emitted.push(op);
        Ok(())
    }

    fn apply_metric_delta(
        &mut self,
        id: NodeId,
        delta: &mut RegisterDelta,
        is_undo: bool,
        emitted: &mut Vec<Op>,
    ) -> Result<(), CoreError> {
        match delta {
            RegisterDelta::FontSize {
                before,
                after,
                last_op,
            } => {
                if !self.can_compensate(id, RegisterKind::FontSize, *last_op) {
                    return Ok(());
                }
                let font_size = if is_undo { *before } else { *after };
                let op = Op {
                    id: self.mint_op_id(),
                    payload: OpPayload::SetFontSize { id, font_size },
                };
                self.apply_op(&op)?;
                *last_op = op.id;
                emitted.push(op);
            }
            RegisterDelta::Layout {
                before_mode,
                before_padding,
                before_gap,
                after_mode,
                after_padding,
                after_gap,
                last_op,
            } => {
                if !self.can_compensate(id, RegisterKind::Layout, *last_op) {
                    return Ok(());
                }
                let (mode, padding, gap) = if is_undo {
                    (*before_mode, *before_padding, *before_gap)
                } else {
                    (*after_mode, *after_padding, *after_gap)
                };
                let op = Op {
                    id: self.mint_op_id(),
                    payload: OpPayload::SetLayout {
                        id,
                        mode,
                        padding,
                        gap,
                    },
                };
                self.apply_op(&op)?;
                *last_op = op.id;
                emitted.push(op);
            }
            RegisterDelta::Chrome {
                before_radius,
                before_stroke_width,
                before_weight,
                before_align,
                after_radius,
                after_stroke_width,
                after_weight,
                after_align,
                last_op,
            } => {
                if !self.can_compensate(id, RegisterKind::Chrome, *last_op) {
                    return Ok(());
                }
                let (radius, stroke_width, font_weight, align) = if is_undo {
                    (
                        *before_radius,
                        *before_stroke_width,
                        *before_weight,
                        *before_align,
                    )
                } else {
                    (
                        *after_radius,
                        *after_stroke_width,
                        *after_weight,
                        *after_align,
                    )
                };
                let op = Op {
                    id: self.mint_op_id(),
                    payload: OpPayload::SetChrome {
                        id,
                        radius,
                        stroke_width,
                        font_weight,
                        align,
                    },
                };
                self.apply_op(&op)?;
                *last_op = op.id;
                emitted.push(op);
            }
            _ => {}
        }
        Ok(())
    }

    /// Computes a deterministic 64-bit FNV-1a hash of the canonical scene state.
    ///
    /// Hashes every node record in deterministic `BTreeMap` order directly from
    /// canonical bytes (never silently swallowing serialization failures).
    #[must_use]
    pub fn state_hash(&self) -> u64 {
        let mut h = Fnv1a64::new();
        h.write_u64(self.scene.nodes.len() as u64);
        for (id, rec) in &self.scene.nodes {
            h.write_u64(id.client.0);
            h.write_u64(id.seq);
            h.write_opt_op_id(rec.created_at);
            h.write_opt_op_id(rec.deleted_at);
            h.write_opt_op_id(rec.kind.stamp);
            h.write_u8(match rec.kind.value {
                NodeKind::Rectangle => 1,
                NodeKind::Ellipse => 2,
                NodeKind::Frame => 3,
                NodeKind::Text => 4,
            });
            h.write_opt_op_id(rec.position.stamp);
            h.write_f64(rec.position.value[0]);
            h.write_f64(rec.position.value[1]);
            h.write_opt_op_id(rec.size.stamp);
            h.write_f64(rec.size.value[0]);
            h.write_f64(rec.size.value[1]);
            h.write_opt_op_id(rec.z_index.stamp);
            h.write_bytes(&rec.z_index.value.to_le_bytes());
            h.write_opt_op_id(rec.parent.stamp);
            match rec.parent.value {
                Some(pid) => {
                    h.write_u8(1);
                    h.write_u64(pid.client.0);
                    h.write_u64(pid.seq);
                }
                None => h.write_u8(0),
            }
            h.write_opt_op_id(rec.order.stamp);
            let order_bytes = rec.order.value.as_str().as_bytes();
            h.write_u64(order_bytes.len() as u64);
            h.write_bytes(order_bytes);
            h.write_opt_op_id(rec.fill.stamp);
            write_hashed_str(&mut h, &rec.fill.value);
            h.write_opt_op_id(rec.stroke.stamp);
            write_hashed_str(&mut h, &rec.stroke.value);
            h.write_opt_op_id(rec.text.stamp);
            write_hashed_str(&mut h, &rec.text.value);
            h.write_opt_op_id(rec.name.stamp);
            write_hashed_str(&mut h, &rec.name.value);
            h.write_opt_op_id(rec.font_size.stamp);
            h.write_f64(rec.font_size.value);
            h.write_opt_op_id(rec.layout.stamp);
            h.write_u8(rec.layout.value.hash_byte());
            h.write_opt_op_id(rec.padding.stamp);
            h.write_f64(rec.padding.value);
            h.write_opt_op_id(rec.gap.stamp);
            h.write_f64(rec.gap.value);
            h.write_opt_op_id(rec.radius.stamp);
            h.write_f64(rec.radius.value);
            h.write_opt_op_id(rec.stroke_width.stamp);
            h.write_f64(rec.stroke_width.value);
            h.write_opt_op_id(rec.font_weight.stamp);
            h.write_u64(u64::from(rec.font_weight.value));
            h.write_opt_op_id(rec.align.stamp);
            h.write_u8(rec.align.value.hash_byte());
        }
        h.finish()
    }

    fn mint_op_id(&mut self) -> OpId {
        self.clock = self.clock.tick();
        OpId {
            clock: self.clock,
            client: self.client_id,
        }
    }
}

enum BeforeDeltaState {
    None,
    Visibility {
        id: NodeId,
        before: bool,
    },
    Position {
        id: NodeId,
        before: [f64; 2],
        after: [f64; 2],
    },
    Size {
        id: NodeId,
        before: [f64; 2],
        after: [f64; 2],
    },
    ParentOrder {
        id: NodeId,
        before_parent: Option<NodeId>,
        before_order: FractionalOrder,
        after_parent: Option<NodeId>,
        after_order: FractionalOrder,
    },
    Fill {
        id: NodeId,
        before: String,
        after: String,
    },
    Stroke {
        id: NodeId,
        before: String,
        after: String,
    },
    Text {
        id: NodeId,
        before: String,
        after: String,
    },
    Name {
        id: NodeId,
        before: String,
        after: String,
    },
    FontSize {
        id: NodeId,
        before: f64,
        after: f64,
    },
    Layout {
        id: NodeId,
        before_mode: LayoutMode,
        before_padding: f64,
        before_gap: f64,
        after_mode: LayoutMode,
        after_padding: f64,
        after_gap: f64,
    },
    Chrome {
        id: NodeId,
        before_radius: f64,
        before_stroke_width: f64,
        before_weight: u16,
        before_align: TextAlign,
        after_radius: f64,
        after_stroke_width: f64,
        after_weight: u16,
        after_align: TextAlign,
    },
}

fn canonical_f64_bits(v: f64) -> u64 {
    if v == 0.0 {
        0.0f64.to_bits()
    } else {
        v.to_bits()
    }
}

fn validate_finite_pair(pair: [f64; 2]) -> Result<(), CoreError> {
    if pair[0].is_finite() && pair[1].is_finite() {
        Ok(())
    } else {
        Err(CoreError::NonFiniteFloat)
    }
}

fn validate_size(size: [f64; 2]) -> Result<(), CoreError> {
    validate_finite_pair(size)?;
    if size[0] < 0.0 || size[1] < 0.0 {
        Err(CoreError::NegativeDimension)
    } else {
        Ok(())
    }
}

fn normalize_color(raw: &str) -> Result<String, CoreError> {
    let bytes = raw.as_bytes();
    if bytes.len() != 7 || bytes[0] != b'#' {
        return Err(CoreError::InvalidColor);
    }
    if !bytes[1..].iter().all(u8::is_ascii_hexdigit) {
        return Err(CoreError::InvalidColor);
    }
    Ok(raw.to_ascii_lowercase())
}

fn validate_text(raw: &str, max_len: usize) -> Result<(), CoreError> {
    if raw.len() > max_len || raw.contains('\0') {
        Err(CoreError::InvalidText)
    } else {
        Ok(())
    }
}

fn validate_font_size(font_size: f64) -> Result<(), CoreError> {
    if font_size.is_finite() && (8.0..=128.0).contains(&font_size) {
        Ok(())
    } else {
        Err(CoreError::InvalidFontSize)
    }
}

fn validate_spacing(value: f64) -> Result<(), CoreError> {
    if value.is_finite() && (0.0..=256.0).contains(&value) {
        Ok(())
    } else {
        Err(CoreError::InvalidLayout)
    }
}

fn validate_chrome(radius: f64, stroke_width: f64, font_weight: u16) -> Result<(), CoreError> {
    let weight_ok = matches!(font_weight, 400 | 500 | 600 | 700);
    if radius.is_finite()
        && (0.0..=200.0).contains(&radius)
        && stroke_width.is_finite()
        && (0.0..=24.0).contains(&stroke_width)
        && weight_ok
    {
        Ok(())
    } else {
        Err(CoreError::InvalidAppearance)
    }
}

fn write_hashed_str(h: &mut Fnv1a64, value: &str) {
    let bytes = value.as_bytes();
    h.write_u64(bytes.len() as u64);
    h.write_bytes(bytes);
}

struct Fnv1a64(u64);

impl Fnv1a64 {
    const fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }

    fn write_bytes(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 ^= u64::from(b);
            self.0 = self.0.wrapping_mul(0x0100_0000_01b3);
        }
    }

    fn write_u8(&mut self, v: u8) {
        self.write_bytes(&[v]);
    }

    fn write_u64(&mut self, v: u64) {
        self.write_bytes(&v.to_le_bytes());
    }

    fn write_f64(&mut self, v: f64) {
        self.write_u64(canonical_f64_bits(v));
    }

    fn write_opt_op_id(&mut self, stamp: Option<OpId>) {
        match stamp {
            Some(op) => {
                self.write_u8(1);
                self.write_u64(op.clock.0);
                self.write_u64(op.client.0);
            }
            None => self.write_u8(0),
        }
    }

    const fn finish(self) -> u64 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Vec2;

    fn node_id_from_op(op: &Op) -> Option<NodeId> {
        match op.payload {
            OpPayload::CreateNode { id, .. } => Some(id),
            _ => None,
        }
    }

    #[test]
    fn reparent_node_into_frame_and_fractional_ordering() {
        let mut doc = Document::new(ClientId(1));
        let Ok(f1_op) = doc.dispatch(&Command::CreateNode {
            kind: NodeKind::Frame,
            x: 0.0,
            y: 0.0,
            width: 400.0,
            height: 400.0,
            z_index: 1,
        }) else {
            return;
        };
        let Ok(r1_op) = doc.dispatch(&Command::CreateNode {
            kind: NodeKind::Rectangle,
            x: 20.0,
            y: 20.0,
            width: 100.0,
            height: 100.0,
            z_index: 2,
        }) else {
            return;
        };
        let Ok(r2_op) = doc.dispatch(&Command::CreateNode {
            kind: NodeKind::Rectangle,
            x: 40.0,
            y: 40.0,
            width: 100.0,
            height: 100.0,
            z_index: 3,
        }) else {
            return;
        };
        let Ok(e1_op) = doc.dispatch(&Command::CreateNode {
            kind: NodeKind::Ellipse,
            x: 30.0,
            y: 30.0,
            width: 80.0,
            height: 80.0,
            z_index: 4,
        }) else {
            return;
        };

        let (Some(f1), Some(r1), Some(r2), Some(e1)) = (
            node_id_from_op(&f1_op),
            node_id_from_op(&r1_op),
            node_id_from_op(&r2_op),
            node_id_from_op(&e1_op),
        ) else {
            return;
        };

        let Some(ord_first) = FractionalOrder::between(None, None) else {
            return;
        };
        let Some(ord_last) = FractionalOrder::between(Some(&ord_first), None) else {
            return;
        };
        let Some(ord_mid) = FractionalOrder::between(Some(&ord_first), Some(&ord_last)) else {
            return;
        };

        assert!(doc
            .dispatch(&Command::ReparentNode {
                id: r1,
                parent: Some(f1),
                order: ord_first,
            })
            .is_ok());
        assert!(doc
            .dispatch(&Command::ReparentNode {
                id: r2,
                parent: Some(f1),
                order: ord_last,
            })
            .is_ok());
        assert!(doc
            .dispatch(&Command::ReparentNode {
                id: e1,
                parent: Some(f1),
                order: ord_mid,
            })
            .is_ok());

        let children = doc.scene.children_of(Some(f1));
        let child_ids: Vec<NodeId> = children.iter().map(|n| n.id).collect();
        assert_eq!(child_ids, vec![r1, e1, r2]);

        // Pre-order DFS places frame before its children, so hit_test picks topmost child `r2`.
        assert_eq!(doc.scene.hit_test(Vec2::new(60.0, 60.0)), Some(r2));

        // Local validation rejects non-Frame parent and self/ancestor cycles.
        assert_eq!(
            doc.dispatch(&Command::ReparentNode {
                id: e1,
                parent: Some(r1),
                order: FractionalOrder::default_root(),
            }),
            Err(CoreError::InvalidParent)
        );
        assert_eq!(
            doc.dispatch(&Command::ReparentNode {
                id: f1,
                parent: Some(f1),
                order: FractionalOrder::default_root(),
            }),
            Err(CoreError::CycleDetected)
        );
    }

    #[test]
    fn concurrent_and_out_of_order_reparent_converges_cycle_free() {
        let mut a = Document::new(ClientId(1));
        let mut b = Document::new(ClientId(2));

        let Ok(f1_op) = a.dispatch(&Command::CreateNode {
            kind: NodeKind::Frame,
            x: 0.0,
            y: 0.0,
            width: 200.0,
            height: 200.0,
            z_index: 1,
        }) else {
            return;
        };
        let Ok(f2_op) = b.dispatch(&Command::CreateNode {
            kind: NodeKind::Frame,
            x: 10.0,
            y: 10.0,
            width: 150.0,
            height: 150.0,
            z_index: 2,
        }) else {
            return;
        };
        let (Some(f1), Some(f2)) = (node_id_from_op(&f1_op), node_id_from_op(&f2_op)) else {
            return;
        };

        // Sync initial frames so both replicas have both frames.
        assert!(a.apply_op(&f2_op).is_ok());
        assert!(b.apply_op(&f1_op).is_ok());

        // Concurrent opposing reparents: A puts f1 inside f2, B puts f2 inside f1.
        let Ok(rep_a) = a.dispatch(&Command::ReparentNode {
            id: f1,
            parent: Some(f2),
            order: FractionalOrder::default_root(),
        }) else {
            return;
        };
        let Ok(rep_b) = b.dispatch(&Command::ReparentNode {
            id: f2,
            parent: Some(f1),
            order: FractionalOrder::default_root(),
        }) else {
            return;
        };

        assert!(a.apply_op(&rep_b).is_ok());
        assert!(b.apply_op(&rep_a).is_ok());

        assert!(a.scene.is_acyclic());
        assert!(b.scene.is_acyclic());
        assert_eq!(a.state_hash(), b.state_hash());
        assert_eq!(a.scene.visible_nodes(), b.scene.visible_nodes());

        // Third replica receives ReparentNode ops BEFORE CreateNode ops.
        let mut c = Document::new(ClientId(3));
        assert!(c.apply_op(&rep_b).is_ok());
        assert!(c.scene.is_acyclic());
        assert!(c.apply_op(&rep_a).is_ok());
        assert!(c.scene.is_acyclic());
        assert!(c.apply_op(&f2_op).is_ok());
        assert!(c.scene.is_acyclic());
        assert!(c.apply_op(&f1_op).is_ok());
        assert!(c.scene.is_acyclic());
        assert_eq!(c.state_hash(), a.state_hash());
        assert_eq!(c.scene.visible_nodes(), a.scene.visible_nodes());
    }

    #[test]
    fn transaction_groups_multiple_moves_into_single_undo_and_redo() {
        let mut doc = Document::new(ClientId(1));
        let Ok(create_op) = doc.dispatch(&Command::CreateNode {
            kind: NodeKind::Rectangle,
            x: 10.0,
            y: 20.0,
            width: 120.0,
            height: 80.0,
            z_index: 1,
        }) else {
            return;
        };
        let Some(node_id) = node_id_from_op(&create_op) else {
            return;
        };

        doc.begin_transaction();
        for step in 1..=5 {
            assert!(doc
                .dispatch(&Command::MoveNode {
                    id: node_id,
                    x: 10.0 + f64::from(step * 15),
                    y: 20.0 + f64::from(step * 10),
                })
                .is_ok());
        }
        assert!(doc.commit_transaction());
        assert_eq!(doc.undo_depth(), 2);

        let Ok(undo_ops) = doc.undo() else {
            return;
        };
        assert_eq!(undo_ops.len(), 1);
        assert_eq!(doc.redo_depth(), 1);
        assert_eq!(
            doc.scene.nodes.get(&node_id).map(|r| r.position.value),
            Some([10.0, 20.0])
        );

        let Ok(redo_ops) = doc.redo() else {
            return;
        };
        assert_eq!(redo_ops.len(), 1);
        assert_eq!(
            doc.scene.nodes.get(&node_id).map(|r| r.position.value),
            Some([85.0, 70.0])
        );

        // Undo drag, then undo CreateNode -> node is tombstoned; Redo restores at dragged position.
        assert!(doc.undo().is_ok());
        assert!(doc.undo().is_ok());
        assert_eq!(doc.scene.visible_nodes().len(), 0);
        assert!(doc.redo().is_ok());
        assert_eq!(doc.scene.visible_nodes().len(), 1);
        assert!(doc.redo().is_ok());
        assert_eq!(
            doc.scene.nodes.get(&node_id).map(|r| r.position.value),
            Some([85.0, 70.0])
        );
    }

    #[test]
    fn undo_only_reverts_local_edits_without_clobbering_remote_edits() {
        let mut a = Document::new(ClientId(1));
        let mut b = Document::new(ClientId(2));

        let Ok(create_op) = a.dispatch(&Command::CreateNode {
            kind: NodeKind::Rectangle,
            x: 10.0,
            y: 10.0,
            width: 100.0,
            height: 80.0,
            z_index: 1,
        }) else {
            return;
        };
        let Some(n1) = node_id_from_op(&create_op) else {
            return;
        };
        assert!(b.apply_op(&create_op).is_ok());

        // Client A moves N1 inside a drag transaction.
        a.begin_transaction();
        assert!(a
            .dispatch(&Command::MoveNode {
                id: n1,
                x: 40.0,
                y: 40.0,
            })
            .is_ok());
        assert!(a
            .dispatch(&Command::MoveNode {
                id: n1,
                x: 60.0,
                y: 60.0,
            })
            .is_ok());
        assert!(a.commit_transaction());

        // Client B concurrently creates N2, resizes N1, and moves N1 with a higher OpId.
        let Ok(b_create) = b.dispatch(&Command::CreateNode {
            kind: NodeKind::Ellipse,
            x: 300.0,
            y: 300.0,
            width: 50.0,
            height: 50.0,
            z_index: 2,
        }) else {
            return;
        };
        let Some(n2) = node_id_from_op(&b_create) else {
            return;
        };
        let Ok(b_resize) = b.dispatch(&Command::ResizeNode {
            id: n1,
            width: 240.0,
            height: 160.0,
        }) else {
            return;
        };
        let Ok(b_move) = b.dispatch(&Command::MoveNode {
            id: n1,
            x: 500.0,
            y: 520.0,
        }) else {
            return;
        };

        // Sync ops between A and B.
        for op in [&b_create, &b_resize, &b_move] {
            assert!(a.apply_op(op).is_ok());
        }
        for rec_op_id in a.applied_ops.clone() {
            let _ = rec_op_id;
        }
        assert_eq!(
            a.scene.nodes.get(&n1).map(|r| r.position.value),
            Some([500.0, 520.0])
        );

        // A's undo must NOT clobber B's newer move on N1 or touch N2.
        let Ok(undo_ops) = a.undo() else {
            return;
        };
        assert_eq!(undo_ops.len(), 0);
        assert_eq!(
            a.scene
                .nodes
                .get(&n1)
                .map(|r| (r.position.value, r.size.value)),
            Some(([500.0, 520.0], [240.0, 160.0]))
        );
        assert!(a.scene.nodes.get(&n2).is_some_and(NodeRecord::is_visible));
    }

    #[test]
    fn undo_reverts_local_position_while_preserving_concurrent_remote_resize() {
        let mut a = Document::new(ClientId(1));
        let mut b = Document::new(ClientId(2));

        let Ok(create_op) = a.dispatch(&Command::CreateNode {
            kind: NodeKind::Rectangle,
            x: 15.0,
            y: 25.0,
            width: 100.0,
            height: 80.0,
            z_index: 1,
        }) else {
            return;
        };
        let Some(n1) = node_id_from_op(&create_op) else {
            return;
        };
        assert!(b.apply_op(&create_op).is_ok());

        // Client A moves N1; Client B resizes N1.
        let Ok(a_move) = a.dispatch(&Command::MoveNode {
            id: n1,
            x: 115.0,
            y: 125.0,
        }) else {
            return;
        };
        let Ok(b_resize) = b.dispatch(&Command::ResizeNode {
            id: n1,
            width: 220.0,
            height: 140.0,
        }) else {
            return;
        };

        assert!(a.apply_op(&b_resize).is_ok());
        assert!(b.apply_op(&a_move).is_ok());
        assert_eq!(a.state_hash(), b.state_hash());

        let Ok(undo_ops) = a.undo() else {
            return;
        };
        assert_eq!(undo_ops.len(), 1);
        for op in &undo_ops {
            assert!(b.apply_op(op).is_ok());
        }

        assert_eq!(a.state_hash(), b.state_hash());
        assert_eq!(
            a.scene
                .nodes
                .get(&n1)
                .map(|r| (r.position.value, r.size.value)),
            Some(([15.0, 25.0], [220.0, 140.0]))
        );
    }

    #[test]
    fn noop_transaction_does_not_push_undo_entry_and_restore_converges() {
        let mut a = Document::new(ClientId(1));
        let Ok(create_op) = a.dispatch(&Command::CreateNode {
            kind: NodeKind::Rectangle,
            x: 10.0,
            y: 20.0,
            width: 60.0,
            height: 40.0,
            z_index: 1,
        }) else {
            return;
        };
        let Some(n1) = node_id_from_op(&create_op) else {
            return;
        };
        assert_eq!(a.undo_depth(), 1);

        a.begin_transaction();
        let Ok(mv1) = a.dispatch(&Command::MoveNode {
            id: n1,
            x: 50.0,
            y: 60.0,
        }) else {
            return;
        };
        let Ok(mv2) = a.dispatch(&Command::MoveNode {
            id: n1,
            x: 10.0,
            y: 20.0,
        }) else {
            return;
        };
        assert!(!a.commit_transaction());
        assert_eq!(a.undo_depth(), 1);

        let Ok(del_ops) = a.undo() else {
            return;
        };
        let Ok(rest_ops) = a.redo() else {
            return;
        };
        let Some(del_op) = del_ops.first().cloned() else {
            return;
        };
        let Some(rest_op) = rest_ops.first().cloned() else {
            return;
        };

        let mut b = Document::new(ClientId(2));
        assert!(b.apply_op(&rest_op).is_ok());
        assert!(b.apply_op(&mv2).is_ok());
        assert!(b.apply_op(&del_op).is_ok());
        assert!(b.apply_op(&mv1).is_ok());
        assert!(b.apply_op(&create_op).is_ok());
        assert_eq!(a.state_hash(), b.state_hash());
        assert_eq!(a.scene.visible_nodes(), b.scene.visible_nodes());
    }

    #[test]
    fn create_after_replayed_own_node_mints_fresh_id() {
        let mut session_one = Document::new(ClientId(7));
        let Ok(rect_op) = session_one.dispatch(&Command::CreateNode {
            kind: NodeKind::Rectangle,
            x: 10.0,
            y: 20.0,
            width: 120.0,
            height: 80.0,
            z_index: 1,
        }) else {
            return;
        };
        let Ok(frame_op) = session_one.dispatch(&Command::CreateNode {
            kind: NodeKind::Frame,
            x: 0.0,
            y: 0.0,
            width: 1440.0,
            height: 900.0,
            z_index: 2,
        }) else {
            return;
        };
        let Some(rect_id) = node_id_from_op(&rect_op) else {
            return;
        };
        let Some(frame_id) = node_id_from_op(&frame_op) else {
            return;
        };

        // Second session / reload with the same ClientId replays its own prior ops out of order.
        let mut session_two = Document::new(ClientId(7));
        assert!(session_two.apply_op(&frame_op).is_ok());
        assert!(session_two.apply_op(&rect_op).is_ok());

        let Ok(text_op) = session_two.dispatch(&Command::CreateNode {
            kind: NodeKind::Text,
            x: 40.0,
            y: 50.0,
            width: 180.0,
            height: 36.0,
            z_index: 3,
        }) else {
            return;
        };
        let Some(text_id) = node_id_from_op(&text_op) else {
            return;
        };

        assert_eq!(text_id.client, ClientId(7));
        assert!(text_id.seq > frame_id.seq);
        assert_ne!(text_id, rect_id);
        assert_ne!(text_id, frame_id);

        let visible = session_two.scene.visible_nodes();
        assert_eq!(visible.len(), 3);
        assert!(visible
            .iter()
            .any(|n| n.id == rect_id && n.kind == NodeKind::Rectangle));
        assert!(visible
            .iter()
            .any(|n| n.id == frame_id && n.kind == NodeKind::Frame));
        assert!(visible
            .iter()
            .any(|n| n.id == text_id && n.kind == NodeKind::Text));
    }
}
