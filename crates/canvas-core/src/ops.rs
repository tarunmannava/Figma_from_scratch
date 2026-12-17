//! Deterministic commands, replicated CRDT operations, and document state machine.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::ids::{ClientId, LamportClock, NodeId, OpId};
use crate::scene::{NodeKind, NodeRecord, SceneGraph};

/// Errors produced when validating commands or operations.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum CoreError {
    /// Geometry contains NaN or infinite coordinates.
    #[error("non-finite floating point input")]
    NonFiniteFloat,
    /// Size dimensions must be non-negative.
    #[error("negative node dimension")]
    NegativeDimension,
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
}

/// Signed, totally ordered replicated operation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Op {
    /// Globally unique total-order ID.
    pub id: OpId,
    /// Mutation payload.
    pub payload: OpPayload,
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
        }
    }

    /// Validates and applies a local [`Command`], emitting the replicated [`Op`].
    ///
    /// # Errors
    /// Returns [`CoreError`] if coordinates are non-finite or dimensions are negative.
    pub fn dispatch(&mut self, command: &Command) -> Result<Op, CoreError> {
        let op_id = self.mint_op_id();
        let payload = match *command {
            Command::CreateNode {
                kind,
                x,
                y,
                width,
                height,
                z_index,
            } => {
                validate_finite_pair([x, y])?;
                validate_size([width, height])?;
                let id = NodeId {
                    client: self.client_id,
                    seq: self.next_seq,
                };
                self.next_seq = self.next_seq.saturating_add(1);
                OpPayload::CreateNode {
                    id,
                    kind,
                    position: [x, y],
                    size: [width, height],
                    z_index,
                }
            }
            Command::MoveNode { id, x, y } => {
                validate_finite_pair([x, y])?;
                OpPayload::MoveNode {
                    id,
                    position: [x, y],
                }
            }
            Command::ResizeNode { id, width, height } => {
                validate_size([width, height])?;
                OpPayload::ResizeNode {
                    id,
                    size: [width, height],
                }
            }
            Command::DeleteNode { id } => OpPayload::DeleteNode { id },
        };

        let op = Op { id: op_id, payload };
        self.apply_op(&op)?;
        Ok(op)
    }

    /// Idempotently applies a local or remote [`Op`] to the document.
    ///
    /// Returns `Ok(true)` if newly applied, or `Ok(false)` if already seen.
    ///
    /// # Errors
    /// Returns [`CoreError`] if the operation payload contains invalid floats or negative sizes.
    pub fn apply_op(&mut self, op: &Op) -> Result<bool, CoreError> {
        if self.applied_ops.contains(&op.id) {
            return Ok(false);
        }

        self.clock = self.clock.witness(op.id.clock);

        match &op.payload {
            OpPayload::CreateNode {
                id,
                kind,
                position,
                size,
                z_index,
            } => {
                validate_finite_pair(*position)?;
                validate_size(*size)?;
                let record = self
                    .scene
                    .nodes
                    .entry(*id)
                    .or_insert_with(|| NodeRecord::placeholder(*id));
                record.created_at = Some(match record.created_at {
                    Some(prev) => prev.min(op.id),
                    None => op.id,
                });
                record.kind.merge(op.id, *kind);
                record.position.merge(op.id, *position);
                record.size.merge(op.id, *size);
                record.z_index.merge(op.id, *z_index);
            }
            OpPayload::MoveNode { id, position } => {
                validate_finite_pair(*position)?;
                let record = self
                    .scene
                    .nodes
                    .entry(*id)
                    .or_insert_with(|| NodeRecord::placeholder(*id));
                record.position.merge(op.id, *position);
            }
            OpPayload::ResizeNode { id, size } => {
                validate_size(*size)?;
                let record = self
                    .scene
                    .nodes
                    .entry(*id)
                    .or_insert_with(|| NodeRecord::placeholder(*id));
                record.size.merge(op.id, *size);
            }
            OpPayload::DeleteNode { id } => {
                let record = self
                    .scene
                    .nodes
                    .entry(*id)
                    .or_insert_with(|| NodeRecord::placeholder(*id));
                record.deleted_at = Some(match record.deleted_at {
                    Some(prev) => prev.max(op.id),
                    None => op.id,
                });
            }
        }

        self.applied_ops.insert(op.id);
        Ok(true)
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
            });
            h.write_opt_op_id(rec.position.stamp);
            h.write_f64(rec.position.value[0]);
            h.write_f64(rec.position.value[1]);
            h.write_opt_op_id(rec.size.stamp);
            h.write_f64(rec.size.value[0]);
            h.write_f64(rec.size.value[1]);
            h.write_opt_op_id(rec.z_index.stamp);
            h.write_bytes(&rec.z_index.value.to_le_bytes());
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
        let canonical = if v == 0.0 {
            0.0f64.to_bits()
        } else {
            v.to_bits()
        };
        self.write_u64(canonical);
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
