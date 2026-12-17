//! Pure, deterministic infinite-canvas scene graph and CRDT core.
//!
//! Boundary rule: this crate must remain free of wall-clock time, entropy,
//! networking, filesystem I/O, and browser/WASM bindings.

#![forbid(unsafe_code)]

pub mod geometry;
pub mod ids;
pub mod ops;
pub mod scene;

pub use geometry::{Camera, Rect, Vec2};
pub use ids::{ClientId, LamportClock, NodeId, OpId};
pub use ops::{Command, CoreError, Document, Op, OpPayload};
pub use scene::{NodeKind, NodeRecord, SceneGraph, VisibleNode};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_move_and_hit_test() {
        let mut doc = Document::new(ClientId(1));
        let create = doc.dispatch(&Command::CreateNode {
            kind: NodeKind::Rectangle,
            x: 10.0,
            y: 20.0,
            width: 100.0,
            height: 50.0,
            z_index: 1,
        });
        assert!(create.is_ok());

        let node_id = NodeId {
            client: ClientId(1),
            seq: 1,
        };
        assert_eq!(doc.scene.hit_test(Vec2::new(50.0, 40.0)), Some(node_id));

        let moved = doc.dispatch(&Command::MoveNode {
            id: node_id,
            x: 200.0,
            y: 200.0,
        });
        assert!(moved.is_ok());
        assert_eq!(doc.scene.hit_test(Vec2::new(50.0, 40.0)), None);
        assert_eq!(doc.scene.hit_test(Vec2::new(220.0, 220.0)), Some(node_id));
    }

    #[test]
    fn out_of_order_ops_converge() {
        let mut a = Document::new(ClientId(1));
        let mut b = Document::new(ClientId(2));

        let op1 = a
            .dispatch(&Command::CreateNode {
                kind: NodeKind::Frame,
                x: 0.0,
                y: 0.0,
                width: 300.0,
                height: 200.0,
                z_index: 0,
            })
            .ok();
        let node_id = NodeId {
            client: ClientId(1),
            seq: 1,
        };
        let op2 = a
            .dispatch(&Command::MoveNode {
                id: node_id,
                x: 42.0,
                y: 84.0,
            })
            .ok();

        if let (Some(o1), Some(o2)) = (op1, op2) {
            assert!(b.apply_op(&o2).is_ok());
            assert!(b.apply_op(&o1).is_ok());
            assert_eq!(a.state_hash(), b.state_hash());
        }
    }
}
