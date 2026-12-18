//! Deterministic commands, replicated CRDT operations, and document state machine.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::ids::{ClientId, LamportClock, NodeId, OpId};
use crate::scene::{FractionalOrder, NodeKind, NodeRecord, SceneGraph};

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
    /// Reparent a node into a `Frame` (or `None` for root) with deterministic fractional order.
    ReparentNode {
        /// Target node.
        id: NodeId,
        /// Destination parent frame (`None` moves node to canvas root).
        parent: Option<NodeId>,
        /// Deterministic fractional order key among siblings.
        order: FractionalOrder,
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
    /// Reparent a node under `parent` (`None` = root) with fractional `order`.
    ReparentNode {
        /// Target node.
        id: NodeId,
        /// Destination parent frame (`None` = root).
        parent: Option<NodeId>,
        /// Fractional order key among siblings.
        order: FractionalOrder,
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
    /// Returns [`CoreError`] if coordinates are non-finite, dimensions are negative,
    /// or reparenting targets an invalid parent / introduces a cycle.
    pub fn dispatch(&mut self, command: &Command) -> Result<Op, CoreError> {
        let payload = match command {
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
                let id = NodeId {
                    client: self.client_id,
                    seq: self.next_seq,
                };
                self.next_seq = self.next_seq.saturating_add(1);
                OpPayload::CreateNode {
                    id,
                    kind: *kind,
                    position: [*x, *y],
                    size: [*width, *height],
                    z_index: *z_index,
                }
            }
            Command::MoveNode { id, x, y } => {
                validate_finite_pair([*x, *y])?;
                OpPayload::MoveNode {
                    id: *id,
                    position: [*x, *y],
                }
            }
            Command::ResizeNode { id, width, height } => {
                validate_size([*width, *height])?;
                OpPayload::ResizeNode {
                    id: *id,
                    size: [*width, *height],
                }
            }
            Command::DeleteNode { id } => OpPayload::DeleteNode { id: *id },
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
                OpPayload::ReparentNode {
                    id: *id,
                    parent: *parent,
                    order: order.clone(),
                }
            }
        };

        let op_id = self.mint_op_id();
        let op = Op { id: op_id, payload };
        self.apply_op(&op)?;
        Ok(op)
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
                record.parent.merge(op.id, None);
                record
                    .order
                    .merge(op.id, FractionalOrder::from_z_index(*z_index));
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
                record.parent.merge(op.id, *parent);
                record.order.merge(op.id, order.clone());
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
}
