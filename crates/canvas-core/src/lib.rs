//! Pure, deterministic infinite-canvas scene graph and CRDT core.
//!
//! Boundary rule: this crate must remain free of wall-clock time, entropy,
//! networking, filesystem I/O, and browser/WASM bindings.

#![forbid(unsafe_code)]

pub mod geometry;
pub mod ids;
pub mod ops;
pub mod project;
pub mod scene;

pub use geometry::{Camera, Rect, Vec2};
pub use ids::{ClientId, LamportClock, NodeId, OpId, ProjectId};
pub use ops::{Command, CoreError, Document, Op, OpPayload};
pub use project::{ProjectEntry, ProjectEnvelope, ProjectSummary, SaveStatus, WorkspaceStore};
pub use scene::{LayoutMode, NodeKind, NodeRecord, SceneGraph, TextAlign, VisibleNode};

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

        let hash_before_resize = doc.state_hash();
        let resized = doc.dispatch(&Command::ResizeNode {
            id: node_id,
            width: 160.0,
            height: 120.0,
        });
        assert!(resized.is_ok());
        assert_ne!(doc.state_hash(), hash_before_resize);
        assert_eq!(doc.scene.hit_test(Vec2::new(350.0, 310.0)), Some(node_id));
    }

    #[test]
    fn text_fill_and_screen_name_are_deterministic() {
        let mut doc = Document::new(ClientId(1));
        let Ok(created) = doc.dispatch(&Command::CreateNode {
            kind: NodeKind::Text,
            x: 8.0,
            y: 12.0,
            width: 180.0,
            height: 36.0,
            z_index: 1,
        }) else {
            return;
        };
        let node_id = NodeId {
            client: ClientId(1),
            seq: 1,
        };
        let visible = doc.scene.visible_nodes();
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].kind, NodeKind::Text);
        assert_eq!(visible[0].text, "Text");
        assert_eq!(visible[0].fill, "#f3f4f6");

        let Ok(filled) = doc.dispatch(&Command::SetFill {
            id: node_id,
            fill: "#112233".to_string(),
        }) else {
            return;
        };
        let Ok(named) = doc.dispatch(&Command::SetText {
            id: node_id,
            text: "Hello".to_string(),
        }) else {
            return;
        };
        let after = doc.scene.visible_nodes();
        assert_eq!(after[0].fill, "#112233");
        assert_eq!(after[0].text, "Hello");

        let mut replica = Document::new(ClientId(2));
        assert!(replica.apply_op(&created).is_ok());
        assert!(replica.apply_op(&filled).is_ok());
        assert!(replica.apply_op(&named).is_ok());
        assert_eq!(doc.state_hash(), replica.state_hash());
    }

    #[test]
    fn font_size_and_stack_layout_are_deterministic() {
        let mut doc = Document::new(ClientId(1));
        let Ok(frame_op) = doc.dispatch(&Command::CreateNode {
            kind: NodeKind::Frame,
            x: 0.0,
            y: 0.0,
            width: 400.0,
            height: 300.0,
            z_index: 1,
        }) else {
            return;
        };
        let frame_id = NodeId {
            client: ClientId(1),
            seq: 1,
        };
        let Ok(text_op) = doc.dispatch(&Command::CreateNode {
            kind: NodeKind::Text,
            x: 40.0,
            y: 80.0,
            width: 180.0,
            height: 36.0,
            z_index: 2,
        }) else {
            return;
        };
        let text_id = NodeId {
            client: ClientId(1),
            seq: 2,
        };
        let Ok(reparent_op) = doc.dispatch(&Command::ReparentNode {
            id: text_id,
            parent: Some(frame_id),
            order: crate::scene::FractionalOrder::from_z_index(2),
        }) else {
            return;
        };
        let Ok(font_op) = doc.dispatch(&Command::SetFontSize {
            id: text_id,
            font_size: 28.0,
        }) else {
            return;
        };
        let Ok(layout_op) = doc.dispatch(&Command::SetLayout {
            id: frame_id,
            mode: LayoutMode::Stack,
            padding: 24.0,
            gap: 12.0,
        }) else {
            return;
        };
        let visible = doc.scene.visible_nodes();
        let Some(text) = visible.iter().find(|node| node.id == text_id) else {
            return;
        };
        assert_eq!(text.font_size, 28.0);
        assert_eq!(LayoutMode::Row.hash_byte(), 2);
        assert_eq!(text.bounds.x, 24.0);
        assert_eq!(text.bounds.y, 24.0);

        let mut replica = Document::new(ClientId(2));
        for op in [&frame_op, &text_op, &reparent_op, &font_op, &layout_op] {
            assert!(replica.apply_op(op).is_ok());
        }
        assert_eq!(doc.state_hash(), replica.state_hash());
        assert_eq!(doc.scene.visible_nodes(), replica.scene.visible_nodes());
    }

    fn push_op(doc: &mut Document, ops: &mut Vec<Op>, command: &Command) -> bool {
        let Ok(op) = doc.dispatch(command) else {
            return false;
        };
        ops.push(op);
        true
    }

    fn node(seq: u64) -> NodeId {
        NodeId {
            client: ClientId(1),
            seq,
        }
    }

    #[test]
    fn row_layout_and_chrome_are_deterministic() {
        let mut doc = Document::new(ClientId(1));
        let mut ops = Vec::new();
        let created = push_op(
            &mut doc,
            &mut ops,
            &Command::CreateNode {
                kind: NodeKind::Frame,
                x: 0.0,
                y: 0.0,
                width: 400.0,
                height: 200.0,
                z_index: 1,
            },
        ) && push_op(
            &mut doc,
            &mut ops,
            &Command::CreateNode {
                kind: NodeKind::Rectangle,
                x: 10.0,
                y: 10.0,
                width: 80.0,
                height: 40.0,
                z_index: 2,
            },
        ) && push_op(
            &mut doc,
            &mut ops,
            &Command::CreateNode {
                kind: NodeKind::Rectangle,
                x: 20.0,
                y: 20.0,
                width: 60.0,
                height: 40.0,
                z_index: 3,
            },
        ) && push_op(
            &mut doc,
            &mut ops,
            &Command::ReparentNode {
                id: node(2),
                parent: Some(node(1)),
                order: crate::scene::FractionalOrder::from_z_index(2),
            },
        ) && push_op(
            &mut doc,
            &mut ops,
            &Command::ReparentNode {
                id: node(3),
                parent: Some(node(1)),
                order: crate::scene::FractionalOrder::from_z_index(3),
            },
        ) && push_op(
            &mut doc,
            &mut ops,
            &Command::SetChrome {
                id: node(2),
                radius: 12.0,
                stroke_width: 2.0,
                font_weight: 700,
                align: TextAlign::Center,
            },
        ) && push_op(
            &mut doc,
            &mut ops,
            &Command::SetLayout {
                id: node(1),
                mode: LayoutMode::Row,
                padding: 16.0,
                gap: 8.0,
            },
        );
        if !created {
            return;
        }
        let visible = doc.scene.visible_nodes();
        let Some(left) = visible.iter().find(|item| item.id == node(2)) else {
            return;
        };
        let Some(right) = visible.iter().find(|item| item.id == node(3)) else {
            return;
        };
        assert_eq!(
            (left.radius, left.stroke_width, left.font_weight),
            (12.0, 2.0, 700)
        );
        assert_eq!(left.align, TextAlign::Center);
        assert_eq!((left.bounds.x, left.bounds.y), (16.0, 16.0));
        assert_eq!(right.bounds.x, left.bounds.x + left.bounds.width + 8.0);
        assert_eq!(right.bounds.y, left.bounds.y);

        let mut replica = Document::new(ClientId(2));
        for op in &ops {
            assert!(replica.apply_op(op).is_ok());
        }
        assert_eq!(doc.state_hash(), replica.state_hash());
        assert_eq!(doc.scene.visible_nodes(), replica.scene.visible_nodes());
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

    #[test]
    fn project_id_validation_rejects_unsafe_paths() {
        assert!(ProjectId::parse("proj-alpha_1").is_some());
        assert!(ProjectId::parse("").is_none());
        assert!(ProjectId::parse("../secret").is_none());
        assert!(ProjectId::parse("a/b").is_none());
        assert!(ProjectId::parse("has space").is_none());
    }

    #[test]
    fn save_status_tracks_edits_and_inflight_races() {
        let mut ws = WorkspaceStore::new(ClientId(1));
        assert!(ws.create_project("proj-a", "Alpha").is_ok());
        assert!(ws.create_project("proj-b", "Beta").is_ok());

        let Some(proj_a) = ProjectId::parse("proj-a") else {
            return;
        };
        let Some(proj_b) = ProjectId::parse("proj-b") else {
            return;
        };

        let b_hash_before = ws.get(&proj_b).map(|p| p.doc.state_hash());
        let env_a = ws.dispatch(
            &proj_a,
            &Command::CreateNode {
                kind: NodeKind::Rectangle,
                x: 0.0,
                y: 0.0,
                width: 50.0,
                height: 50.0,
                z_index: 1,
            },
        );
        assert!(env_a.is_ok());
        assert_eq!(
            ws.get(&proj_a).map(|p| p.save_status),
            Some(SaveStatus::UnsavedChanges)
        );
        assert_eq!(
            ws.get(&proj_b).map(|p| p.save_status),
            Some(SaveStatus::Saved)
        );
        assert_eq!(ws.get(&proj_b).map(|p| p.doc.state_hash()), b_hash_before);

        // Cross-project envelope must be rejected cleanly.
        if let Ok(env) = env_a {
            if let Some(entry_b) = ws.get_mut(&proj_b) {
                assert_eq!(
                    entry_b.apply_envelope(&env),
                    Err(CoreError::ProjectMismatch)
                );
            }
        }

        // Simulate save in flight while another edit occurs before ack arrives.
        let hash_v1 = ws.get(&proj_a).map_or(0, |p| p.doc.state_hash());
        if let Some(entry_a) = ws.get_mut(&proj_a) {
            entry_a.mark_saving();
            assert_eq!(entry_a.save_status, SaveStatus::Saving);
        }
        assert!(ws
            .dispatch(
                &proj_a,
                &Command::CreateNode {
                    kind: NodeKind::Ellipse,
                    x: 10.0,
                    y: 10.0,
                    width: 40.0,
                    height: 40.0,
                    z_index: 2,
                },
            )
            .is_ok());
        if let Some(entry_a) = ws.get_mut(&proj_a) {
            entry_a.ack_persisted(hash_v1);
            assert_eq!(entry_a.save_status, SaveStatus::UnsavedChanges);
            let hash_v2 = entry_a.doc.state_hash();
            entry_a.ack_persisted(hash_v2);
            assert_eq!(entry_a.save_status, SaveStatus::Saved);
        }
    }

    #[test]
    fn delete_project_keeps_workspace_non_empty_and_isolated() {
        let mut ws = WorkspaceStore::new(ClientId(1));
        assert!(ws.create_project("proj-a", "A").is_ok());
        assert!(ws.create_project("proj-b", "B").is_ok());
        let proj_a = ProjectId::parse("proj-a");
        let proj_b = ProjectId::parse("proj-b");
        assert!(proj_a.is_some() && proj_b.is_some());
        if let (Some(a), Some(b)) = (proj_a, proj_b) {
            assert!(ws.delete_project(&a).is_ok());
            assert!(ws.get(&a).is_none());
            assert!(ws.get(&b).is_some());
            assert!(ws.delete_project(&b).is_ok());
            assert_eq!(ws.summaries().len(), 1);
            assert_eq!(
                ws.active_project_id().map(ProjectId::as_str),
                Some("proj-1")
            );
        }
    }
}
