//! Deterministic scene graph model and LWW register primitives.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::geometry::{Rect, Vec2};
use crate::ids::{NodeId, OpId};

/// Last-Write-Wins register keyed by total-ordered [`OpId`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lww<T> {
    /// Timestamp of the winning write.
    pub stamp: Option<OpId>,
    /// Current register value.
    pub value: T,
}

impl<T> Lww<T> {
    /// Creates an uninitialized register with a default value.
    #[must_use]
    pub const fn new(value: T) -> Self {
        Self { stamp: None, value }
    }

    /// Applies a write iff `op_id` is strictly newer than the current stamp.
    pub fn merge(&mut self, op_id: OpId, next_value: T) -> bool {
        let should_replace = match self.stamp {
            Some(existing) => op_id > existing,
            None => true,
        };
        if should_replace {
            self.stamp = Some(op_id);
            self.value = next_value;
        }
        should_replace
    }
}

/// Supported Phase 0 primitive node kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum NodeKind {
    /// Rectangular shape.
    Rectangle,
    /// Elliptical shape.
    Ellipse,
    /// Top-level or nested frame container.
    Frame,
}

/// Canonical CRDT node record stored in the document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NodeRecord {
    /// Unique identifier of this node.
    pub id: NodeId,
    /// Stamp of the `CreateNode` operation, if received.
    pub created_at: Option<OpId>,
    /// Stamp of the latest `DeleteNode` tombstone, if any.
    pub deleted_at: Option<OpId>,
    /// Kind register.
    pub kind: Lww<NodeKind>,
    /// Top-left position `[x, y]` in world coordinates.
    pub position: Lww<[f64; 2]>,
    /// Size `[width, height]` in world coordinates.
    pub size: Lww<[f64; 2]>,
    /// Deterministic paint order key.
    pub z_index: Lww<i64>,
}

impl NodeRecord {
    /// Creates an empty placeholder record for out-of-order convergence.
    #[must_use]
    pub const fn placeholder(id: NodeId) -> Self {
        Self {
            id,
            created_at: None,
            deleted_at: None,
            kind: Lww::new(NodeKind::Rectangle),
            position: Lww::new([0.0, 0.0]),
            size: Lww::new([100.0, 100.0]),
            z_index: Lww::new(0),
        }
    }

    /// Returns `true` if the node has been created and is not tombstoned.
    #[must_use]
    pub fn is_visible(&self) -> bool {
        match (self.created_at, self.deleted_at) {
            (Some(c), Some(d)) => c > d,
            (Some(_), None) => true,
            (None, _) => false,
        }
    }

    /// Returns the world-space bounding rectangle.
    #[must_use]
    pub fn bounds(&self) -> Rect {
        Rect {
            x: self.position.value[0],
            y: self.position.value[1],
            width: self.size.value[0].max(0.0),
            height: self.size.value[1].max(0.0),
        }
    }
}

/// Read-only projection of a visible scene node for rendering and UI inspection.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VisibleNode {
    /// Node identifier.
    pub id: NodeId,
    /// Visual shape kind.
    pub kind: NodeKind,
    /// World-space bounding rectangle.
    pub bounds: Rect,
    /// Paint order key.
    pub z_index: i64,
}

/// Ordered scene graph backed by [`BTreeMap`] for deterministic iteration.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SceneGraph {
    /// All known node records (including tombstones and out-of-order shells).
    pub nodes: BTreeMap<NodeId, NodeRecord>,
}

impl SceneGraph {
    /// Returns visible nodes sorted deterministically by `(z_index, id)`.
    #[must_use]
    pub fn visible_nodes(&self) -> Vec<VisibleNode> {
        let mut items: Vec<VisibleNode> = self
            .nodes
            .values()
            .filter(|n| n.is_visible())
            .map(|n| VisibleNode {
                id: n.id,
                kind: n.kind.value,
                bounds: n.bounds(),
                z_index: n.z_index.value,
            })
            .collect();
        items.sort_by(|a, b| a.z_index.cmp(&b.z_index).then_with(|| a.id.cmp(&b.id)));
        items
    }

    /// Returns the topmost visible node containing `world_point`, if any.
    #[must_use]
    pub fn hit_test(&self, world_point: Vec2) -> Option<NodeId> {
        self.visible_nodes()
            .into_iter()
            .rev()
            .find(|node| node.bounds.contains(world_point))
            .map(|node| node.id)
    }
}
