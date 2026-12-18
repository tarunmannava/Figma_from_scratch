//! Property-based verification and Deterministic Simulation Testing (DST) harness.
//!
//! Verifies CRDT commutativity, idempotence, coordinate transform invariants,
//! and multi-replica convergence under seeded adversarial network delivery.

#![forbid(unsafe_code)]

use canvas_core::scene::FractionalOrder;
use canvas_core::{ClientId, Command, Document, NodeId, NodeKind, Op, OpPayload};

/// Deterministic `SplitMix64` PRNG for repeatable simulation runs.
#[derive(Debug, Clone)]
pub struct SeededRng {
    state: u64,
}

impl SeededRng {
    /// Creates a new deterministic PRNG from `seed`.
    #[must_use]
    pub const fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    /// Advances and returns the next pseudo-random `u64`.
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// Generates a bounded index in `0..upper` (returns 0 if `upper == 0`).
    pub fn next_usize(&mut self, upper: usize) -> usize {
        if upper == 0 {
            return 0;
        }
        #[allow(clippy::cast_possible_truncation)]
        let idx = (self.next_u64() as usize) % upper;
        idx
    }
}

/// Runs a deterministic multi-client simulation with out-of-order and duplicate delivery.
///
/// Returns `true` if all replicas converge to the exact same `state_hash()`.
#[must_use]
pub fn run_dst_convergence_simulation(
    seed: u64,
    client_count: usize,
    ops_per_client: usize,
) -> bool {
    if client_count == 0 {
        return true;
    }

    let mut rng = SeededRng::new(seed);
    let mut replicas: Vec<Document> = (1..=client_count)
        .map(|i| Document::new(ClientId(i as u64)))
        .collect();
    let mut network_queue: Vec<Op> = Vec::new();

    for (idx, doc) in replicas.iter_mut().enumerate() {
        for step in 0..ops_per_client {
            let x = f64::from(u32::try_from((idx * 37 + step * 13) % 500).unwrap_or(0));
            let y = f64::from(u32::try_from((idx * 19 + step * 29) % 500).unwrap_or(0));
            let z_index = i64::try_from(step).unwrap_or(i64::MAX);
            let cmd = Command::CreateNode {
                kind: if step.is_multiple_of(2) {
                    NodeKind::Rectangle
                } else {
                    NodeKind::Ellipse
                },
                x,
                y,
                width: 80.0,
                height: 60.0,
                z_index,
            };
            if let Ok(op) = doc.dispatch(&cmd) {
                network_queue.push(op.clone());
                // Inject duplicate packet deterministically.
                if rng.next_u64().is_multiple_of(3) {
                    network_queue.push(op);
                }
            }
        }
    }

    // Deliver queued operations in adversarial shuffled order per replica.
    for doc in &mut replicas {
        let mut inbox = network_queue.clone();
        while !inbox.is_empty() {
            let pick = rng.next_usize(inbox.len());
            let op = inbox.swap_remove(pick);
            if doc.apply_op(&op).is_err() {
                return false;
            }
        }
    }

    let expected_hash = replicas[0].state_hash();
    replicas.iter().all(|doc| doc.state_hash() == expected_hash)
}

fn pick_sibling_order(
    doc: &Document,
    parent: Option<NodeId>,
    rng: &mut SeededRng,
) -> FractionalOrder {
    let siblings = doc.scene.children_of(parent);
    if siblings.is_empty() {
        return FractionalOrder::default_root();
    }
    let pos = rng.next_usize(siblings.len() + 1);
    let before = pos
        .checked_sub(1)
        .and_then(|i| siblings.get(i))
        .map(|n| &n.order);
    let after = siblings.get(pos).map(|n| &n.order);
    match (before, after) {
        (Some(b), Some(a)) if b >= a => {
            FractionalOrder::between(Some(a), None).unwrap_or_else(FractionalOrder::default_root)
        }
        _ => FractionalOrder::between(before, after).unwrap_or_else(FractionalOrder::default_root),
    }
}

fn deliver_shuffled_ops_acyclic(
    replicas: &mut [Document],
    network_queue: &[Op],
    rng: &mut SeededRng,
) -> bool {
    for doc in replicas {
        let mut inbox = network_queue.to_vec();
        while !inbox.is_empty() {
            let pick = rng.next_usize(inbox.len());
            let op = inbox.swap_remove(pick);
            if doc.apply_op(&op).is_err() || !doc.scene.is_acyclic() {
                return false;
            }
        }
    }
    true
}

/// Runs a seeded DST simulation of concurrent frame creation and hierarchical reparenting.
///
/// Replicas independently create frames and shapes, concurrently reparent frames into each
/// other (forming potential mutual-ancestor conflicts), and receive all operations in distinct
/// shuffled orders with duplicate delivery. Returns `true` iff every replica remains acyclic
/// after every op and all replicas converge to the identical `state_hash()` and `visible_nodes()`.
#[must_use]
pub fn run_dst_reparent_cycle_freedom_simulation(
    seed: u64,
    client_count: usize,
    rounds: usize,
) -> bool {
    if client_count == 0 {
        return true;
    }

    let mut rng = SeededRng::new(seed);
    let mut replicas: Vec<Document> = (1..=client_count)
        .map(|i| Document::new(ClientId(i as u64)))
        .collect();
    let mut network_queue: Vec<Op> = Vec::new();
    let mut frame_ids: Vec<NodeId> = Vec::new();
    let mut all_ids: Vec<NodeId> = Vec::new();

    for doc in &mut replicas {
        for step in 0..2 {
            let kind = if step == 0 {
                NodeKind::Frame
            } else {
                NodeKind::Rectangle
            };
            let cmd = Command::CreateNode {
                kind,
                x: f64::from(step * 40),
                y: f64::from(step * 30),
                width: 240.0,
                height: 180.0,
                z_index: i64::from(step),
            };
            if let Ok(op) = doc.dispatch(&cmd) {
                if let OpPayload::CreateNode { id, .. } = op.payload {
                    if kind == NodeKind::Frame {
                        frame_ids.push(id);
                    }
                    all_ids.push(id);
                }
                network_queue.push(op);
            }
        }
    }

    if rng.next_u64().is_multiple_of(2) {
        for doc in &mut replicas {
            for op in &network_queue {
                if doc.apply_op(op).is_err() || !doc.scene.is_acyclic() {
                    return false;
                }
            }
        }
    }

    for _ in 0..rounds {
        for doc in &mut replicas {
            if all_ids.is_empty() || frame_ids.is_empty() {
                continue;
            }
            let target = all_ids[rng.next_usize(all_ids.len())];
            let target_parent = if rng.next_u64().is_multiple_of(4) {
                None
            } else {
                let cand = frame_ids[rng.next_usize(frame_ids.len())];
                (cand != target).then_some(cand)
            };
            let order = pick_sibling_order(doc, target_parent, &mut rng);

            if let Ok(op) = doc.dispatch(&Command::ReparentNode {
                id: target,
                parent: target_parent,
                order,
            }) {
                if !doc.scene.is_acyclic() {
                    return false;
                }
                network_queue.push(op.clone());
                if rng.next_u64().is_multiple_of(3) {
                    network_queue.push(op);
                }
            }
        }
    }

    if !deliver_shuffled_ops_acyclic(&mut replicas, &network_queue, &mut rng) {
        return false;
    }

    let expected_hash = replicas[0].state_hash();
    let expected_visible = replicas[0].scene.visible_nodes();
    replicas.iter().all(|doc| {
        doc.scene.is_acyclic()
            && doc.state_hash() == expected_hash
            && doc.scene.visible_nodes() == expected_visible
    })
}

fn setup_undo_redo_replicas(
    client_count: usize,
    rng: &mut SeededRng,
) -> Option<(Vec<Document>, NodeId, Vec<NodeId>)> {
    let mut replicas: Vec<Document> = (1..=client_count)
        .map(|i| Document::new(ClientId(i as u64)))
        .collect();
    let mut network_queue: Vec<Op> = Vec::new();
    let mut exclusive_ids: Vec<NodeId> = Vec::with_capacity(client_count);

    let shared_create = replicas[0]
        .dispatch(&Command::CreateNode {
            kind: NodeKind::Rectangle,
            x: 50.0,
            y: 50.0,
            width: 120.0,
            height: 90.0,
            z_index: 1,
        })
        .ok()?;
    let OpPayload::CreateNode { id: shared_id, .. } = shared_create.payload else {
        return None;
    };
    network_queue.push(shared_create);

    for (idx, doc) in replicas.iter_mut().enumerate() {
        let op = doc
            .dispatch(&Command::CreateNode {
                kind: NodeKind::Ellipse,
                x: f64::from(u32::try_from((idx + 1) * 100).unwrap_or(100)),
                y: 200.0,
                width: 80.0,
                height: 80.0,
                z_index: i64::try_from(idx + 2).unwrap_or(2),
            })
            .ok()?;
        if let OpPayload::CreateNode { id, .. } = op.payload {
            exclusive_ids.push(id);
        }
        network_queue.push(op);
    }

    if !deliver_shuffled_ops_acyclic(&mut replicas, &network_queue, rng) {
        return None;
    }
    Some((replicas, shared_id, exclusive_ids))
}

fn run_concurrent_drag_rounds(
    replicas: &mut [Document],
    shared_id: NodeId,
    exclusive_ids: &[NodeId],
    rounds: usize,
    rng: &mut SeededRng,
) -> Option<(Vec<Op>, Option<[f64; 2]>)> {
    let mut network_queue = Vec::new();
    let mut client0_prev_exclusive_pos = replicas[0]
        .scene
        .nodes
        .get(&exclusive_ids[0])
        .map(|r| r.position.value);

    for round in 0..rounds {
        for (idx, doc) in replicas.iter_mut().enumerate() {
            if idx == 0 && round + 1 == rounds {
                client0_prev_exclusive_pos = doc
                    .scene
                    .nodes
                    .get(&exclusive_ids[0])
                    .map(|r| r.position.value);
            }
            doc.begin_transaction();
            for step in 1..=3 {
                let target_x =
                    f64::from(u32::try_from((idx + 1) * 100 + round * 30 + step * 7).unwrap_or(0));
                let target_y = f64::from(u32::try_from(200 + round * 25 + step * 5).unwrap_or(0));
                if let Ok(op) = doc.dispatch(&Command::MoveNode {
                    id: exclusive_ids[idx],
                    x: target_x,
                    y: target_y,
                }) {
                    network_queue.push(op.clone());
                    if rng.next_u64().is_multiple_of(3) {
                        network_queue.push(op);
                    }
                }
            }
            if rng.next_u64().is_multiple_of(2) {
                let sx = f64::from(u32::try_from(60 + idx * 40 + round * 17).unwrap_or(60));
                let sy = f64::from(u32::try_from(60 + idx * 35 + round * 19).unwrap_or(60));
                if let Ok(op) = doc.dispatch(&Command::MoveNode {
                    id: shared_id,
                    x: sx,
                    y: sy,
                }) {
                    network_queue.push(op);
                }
            } else {
                let sw = f64::from(u32::try_from(120 + idx * 20 + round * 11).unwrap_or(120));
                let sh = f64::from(u32::try_from(90 + idx * 15 + round * 9).unwrap_or(90));
                if let Ok(op) = doc.dispatch(&Command::ResizeNode {
                    id: shared_id,
                    width: sw,
                    height: sh,
                }) {
                    network_queue.push(op);
                }
            }
            let _ = doc.commit_transaction();
        }
    }

    if !deliver_shuffled_ops_acyclic(replicas, &network_queue, rng) {
        return None;
    }
    Some((network_queue, client0_prev_exclusive_pos))
}

fn verify_client0_undo_isolation(
    doc: &mut Document,
    shared_id: NodeId,
    exclusive_ids: &[NodeId],
    client0_prev_exclusive_pos: Option<[f64; 2]>,
) -> Option<Vec<Op>> {
    let other_exclusive_before: Vec<_> = exclusive_ids
        .iter()
        .skip(1)
        .map(|id| doc.scene.nodes.get(id).map(canvas_core::NodeRecord::bounds))
        .collect();
    let shared_pos_owner_is_remote = doc
        .scene
        .nodes
        .get(&shared_id)
        .and_then(|r| r.position.stamp)
        .is_some_and(|s| s.client != ClientId(1));
    let shared_pos_before = doc.scene.nodes.get(&shared_id).map(|r| r.position.value);
    let shared_size_owner_is_remote = doc
        .scene
        .nodes
        .get(&shared_id)
        .and_then(|r| r.size.stamp)
        .is_some_and(|s| s.client != ClientId(1));
    let shared_size_before = doc.scene.nodes.get(&shared_id).map(|r| r.size.value);

    let undo_ops = doc.undo().ok()?;
    if doc
        .scene
        .nodes
        .get(&exclusive_ids[0])
        .map(|r| r.position.value)
        != client0_prev_exclusive_pos
    {
        return None;
    }
    for (idx, id) in exclusive_ids.iter().skip(1).enumerate() {
        if doc.scene.nodes.get(id).map(canvas_core::NodeRecord::bounds)
            != other_exclusive_before[idx]
        {
            return None;
        }
    }
    if shared_pos_owner_is_remote
        && doc.scene.nodes.get(&shared_id).map(|r| r.position.value) != shared_pos_before
    {
        return None;
    }
    if shared_size_owner_is_remote
        && doc.scene.nodes.get(&shared_id).map(|r| r.size.value) != shared_size_before
    {
        return None;
    }
    Some(undo_ops)
}

/// Runs a seeded DST simulation of transaction-grouped per-user Undo/Redo under
/// concurrent multi-client edits, shuffled delivery, and duplicate packets.
///
/// Verifies:
/// 1. Multi-step drag transactions revert in a single `undo()` and restore on `redo()`.
/// 2. `undo()` never modifies nodes owned by other clients or clobbers winning concurrent
///    remote edits on shared nodes.
/// 3. All replicas converge to the identical `state_hash()` and `visible_nodes()` after
///    out-of-order / duplicate delivery of compensating inverse ops.
#[must_use]
pub fn run_dst_undo_redo_isolation_simulation(
    seed: u64,
    client_count: usize,
    rounds: usize,
) -> bool {
    if client_count < 2 || rounds == 0 {
        return true;
    }

    let mut rng = SeededRng::new(seed);
    let Some((mut replicas, shared_id, exclusive_ids)) =
        setup_undo_redo_replicas(client_count, &mut rng)
    else {
        return false;
    };
    let Some((_, client0_prev_exclusive_pos)) =
        run_concurrent_drag_rounds(&mut replicas, shared_id, &exclusive_ids, rounds, &mut rng)
    else {
        return false;
    };

    let Some(undo_ops) = verify_client0_undo_isolation(
        &mut replicas[0],
        shared_id,
        &exclusive_ids,
        client0_prev_exclusive_pos,
    ) else {
        return false;
    };

    let mut network_queue = Vec::new();
    for op in undo_ops {
        network_queue.push(op.clone());
        network_queue.push(op);
    }
    if rng.next_u64().is_multiple_of(2) {
        let Ok(redo_ops) = replicas[0].redo() else {
            return false;
        };
        for op in redo_ops {
            network_queue.push(op);
        }
    }

    if !deliver_shuffled_ops_acyclic(&mut replicas, &network_queue, &mut rng) {
        return false;
    }

    let expected_hash = replicas[0].state_hash();
    let expected_visible = replicas[0].scene.visible_nodes();
    replicas.iter().all(|doc| {
        doc.scene.is_acyclic()
            && doc.state_hash() == expected_hash
            && doc.scene.visible_nodes() == expected_visible
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use canvas_core::{Camera, ProjectId, SaveStatus, Vec2, WorkspaceStore};
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn prop_camera_roundtrip(
            pan_x in -10_000.0f64..10_000.0f64,
            pan_y in -10_000.0f64..10_000.0f64,
            zoom in 0.05f64..32.0f64,
            sx in -4_000.0f64..4_000.0f64,
            sy in -4_000.0f64..4_000.0f64,
        ) {
            let cam = Camera { pan_x, pan_y, zoom };
            let screen = Vec2::new(sx, sy);
            let world = cam.screen_to_world(screen);
            let back = cam.world_to_screen(world);
            prop_assert!((back.x - screen.x).abs() < 1e-6);
            prop_assert!((back.y - screen.y).abs() < 1e-6);
        }

        #[test]
        fn prop_dst_always_converges(seed in any::<u64>()) {
            prop_assert!(run_dst_convergence_simulation(seed, 4, 8));
        }

        #[test]
        fn prop_concurrent_reparent_never_cycles_and_converges(
            seed in any::<u64>(),
            clients in 2usize..=5,
            rounds in 2usize..=6,
        ) {
            prop_assert!(run_dst_reparent_cycle_freedom_simulation(seed, clients, rounds));
        }

        #[test]
        fn prop_fractional_order_between_is_strict(
            ops in prop::collection::vec(0u8..3, 1..40),
        ) {
            let mut keys: Vec<FractionalOrder> = Vec::new();
            for (idx, choice) in ops.into_iter().enumerate() {
                let next = if keys.is_empty() {
                    FractionalOrder::between(None, None)
                } else {
                    let pos = match choice {
                        0 => 0,
                        1 => keys.len(),
                        _ => (idx * 7) % keys.len(),
                    };
                    let before = pos.checked_sub(1).and_then(|i| keys.get(i));
                    let after = keys.get(pos);
                    let inserted = FractionalOrder::between(before, after);
                    prop_assert!(inserted.is_some());
                    if let Some(ref k) = inserted {
                        if let Some(b) = before {
                            prop_assert!(b < k);
                        }
                        if let Some(a) = after {
                            prop_assert!(k < a);
                        }
                        prop_assert!(FractionalOrder::parse(k.as_str()).is_some());
                    }
                    keys.insert(pos, inserted.clone().unwrap_or_else(FractionalOrder::default_root));
                    continue;
                };
                prop_assert!(next.is_some());
                if let Some(k) = next {
                    prop_assert!(FractionalOrder::parse(k.as_str()).is_some());
                    keys.push(k);
                }
            }
            for win in keys.windows(2) {
                prop_assert!(win[0] < win[1]);
            }
        }

        #[test]
        fn prop_reparent_permutations_always_acyclic_and_convergent(seed in any::<u64>()) {
            let mut c1 = Document::new(ClientId(1));
            let mut c2 = Document::new(ClientId(2));
            let mut c3 = Document::new(ClientId(3));

            let Ok(f1_op) = c1.dispatch(&Command::CreateNode {
                kind: NodeKind::Frame,
                x: 0.0,
                y: 0.0,
                width: 300.0,
                height: 300.0,
                z_index: 1,
            }) else {
                return Err(TestCaseError::fail("f1 create failed"));
            };
            let Ok(f2_op) = c2.dispatch(&Command::CreateNode {
                kind: NodeKind::Frame,
                x: 20.0,
                y: 20.0,
                width: 200.0,
                height: 200.0,
                z_index: 2,
            }) else {
                return Err(TestCaseError::fail("f2 create failed"));
            };
            let Ok(f3_op) = c3.dispatch(&Command::CreateNode {
                kind: NodeKind::Frame,
                x: 40.0,
                y: 40.0,
                width: 150.0,
                height: 150.0,
                z_index: 3,
            }) else {
                return Err(TestCaseError::fail("f3 create failed"));
            };

            let (OpPayload::CreateNode { id: f1, .. }, OpPayload::CreateNode { id: f2, .. }, OpPayload::CreateNode { id: f3, .. }) =
                (&f1_op.payload, &f2_op.payload, &f3_op.payload) else {
                return Err(TestCaseError::fail("unexpected payload"));
            };
            let (f1, f2, f3) = (*f1, *f2, *f3);

            // Sync frames so all three clients attempt a concurrent 3-node cycle:
            // f1 -> f2, f2 -> f3, f3 -> f1.
            for doc in [&mut c1, &mut c2, &mut c3] {
                prop_assert!(doc.apply_op(&f1_op).is_ok());
                prop_assert!(doc.apply_op(&f2_op).is_ok());
                prop_assert!(doc.apply_op(&f3_op).is_ok());
            }

            let Ok(r1) = c1.dispatch(&Command::ReparentNode {
                id: f1,
                parent: Some(f2),
                order: FractionalOrder::from_z_index(1),
            }) else {
                return Err(TestCaseError::fail("r1 failed"));
            };
            let Ok(r2) = c2.dispatch(&Command::ReparentNode {
                id: f2,
                parent: Some(f3),
                order: FractionalOrder::from_z_index(2),
            }) else {
                return Err(TestCaseError::fail("r2 failed"));
            };
            let Ok(r3) = c3.dispatch(&Command::ReparentNode {
                id: f3,
                parent: Some(f1),
                order: FractionalOrder::from_z_index(3),
            }) else {
                return Err(TestCaseError::fail("r3 failed"));
            };

            let base_ops = vec![f1_op, f2_op, f3_op, r1, r2, r3];
            let mut rng = SeededRng::new(seed);
            let mut replica_a = Document::new(ClientId(10));
            let mut replica_b = Document::new(ClientId(11));

            let mut order_a = base_ops.clone();
            while !order_a.is_empty() {
                let idx = rng.next_usize(order_a.len());
                let op = order_a.swap_remove(idx);
                prop_assert!(replica_a.apply_op(&op).is_ok());
                prop_assert!(replica_a.scene.is_acyclic());
            }

            let mut order_b = base_ops;
            while !order_b.is_empty() {
                let idx = rng.next_usize(order_b.len());
                let op = order_b.swap_remove(idx);
                prop_assert!(replica_b.apply_op(&op).is_ok());
                prop_assert!(replica_b.scene.is_acyclic());
            }

            prop_assert_eq!(replica_a.state_hash(), replica_b.state_hash());
            prop_assert_eq!(replica_a.scene.visible_nodes(), replica_b.scene.visible_nodes());
        }

        #[test]
        fn prop_apply_is_idempotent(
            x in -5000.0f64..5000.0f64,
            y in -5000.0f64..5000.0f64,
            w in 1.0f64..1000.0f64,
            h in 1.0f64..1000.0f64,
        ) {
            let mut a = Document::new(ClientId(1));
            let mut b = Document::new(ClientId(2));
            let op = a.dispatch(&Command::CreateNode {
                kind: NodeKind::Rectangle,
                x,
                y,
                width: w,
                height: h,
                z_index: 1,
            });
            if let Ok(op) = op {
                let first = b.apply_op(&op);
                let hash_after_first = b.state_hash();
                let second = b.apply_op(&op);
                let hash_after_second = b.state_hash();
                prop_assert_eq!(first, Ok(true));
                prop_assert_eq!(second, Ok(false));
                prop_assert_eq!(hash_after_first, hash_after_second);
            }
        }

        #[test]
        fn prop_project_isolation_never_leaks(
            ops_a in 1usize..12,
            x in -2000.0f64..2000.0f64,
            y in -2000.0f64..2000.0f64,
        ) {
            let mut ws = WorkspaceStore::new(ClientId(7));
            prop_assert!(ws.create_project("proj-alpha", "Alpha").is_ok());
            prop_assert!(ws.create_project("proj-beta", "Beta").is_ok());

            let alpha = ProjectId::parse("proj-alpha");
            let beta = ProjectId::parse("proj-beta");
            if let (Some(a_id), Some(b_id)) = (alpha, beta) {
                let beta_hash_before = ws.get(&b_id).map(|p| p.doc.state_hash());

                for step in 0..ops_a {
                    let z = i64::try_from(step).unwrap_or(0);
                    let res = ws.dispatch(
                        &a_id,
                        &Command::CreateNode {
                            kind: NodeKind::Rectangle,
                            x: x + f64::from(u32::try_from(step).unwrap_or(0)),
                            y,
                            width: 64.0,
                            height: 48.0,
                            z_index: z,
                        },
                    );
                    prop_assert!(res.is_ok());
                }

                prop_assert_eq!(ws.get(&a_id).map(|p| p.save_status), Some(SaveStatus::UnsavedChanges));
                prop_assert_eq!(ws.get(&b_id).map(|p| p.save_status), Some(SaveStatus::Saved));
                prop_assert_eq!(ws.get(&b_id).map(|p| p.doc.state_hash()), beta_hash_before);
                prop_assert_eq!(ws.get(&b_id).map(|p| p.doc.scene.visible_nodes().len()), Some(0));
                prop_assert_ne!(ws.get(&a_id).map(|p| p.doc.state_hash()), beta_hash_before);
            }
        }

        #[test]
        fn prop_state_hash_changes_on_create_and_move(
            x in -1000.0f64..1000.0f64,
            y in -1000.0f64..1000.0f64,
            dx in 1.0f64..500.0f64,
        ) {
            let mut doc = Document::new(ClientId(1));
            let h0 = doc.state_hash();
            let op = doc.dispatch(&Command::CreateNode {
                kind: NodeKind::Rectangle,
                x,
                y,
                width: 40.0,
                height: 30.0,
                z_index: 1,
            });
            prop_assert!(op.is_ok());
            let h1 = doc.state_hash();
            prop_assert_ne!(h0, h1);

            let id = canvas_core::NodeId { client: ClientId(1), seq: 1 };
            let mv = doc.dispatch(&Command::MoveNode {
                id,
                x: x + dx,
                y,
            });
            prop_assert!(mv.is_ok());
            let h2 = doc.state_hash();
            prop_assert_ne!(h1, h2);
        }

        #[test]
        fn prop_dst_undo_redo_always_converges_and_isolates(
            seed in any::<u64>(),
            clients in 2usize..=4,
            rounds in 2usize..=5,
        ) {
            prop_assert!(run_dst_undo_redo_isolation_simulation(seed, clients, rounds));
        }

        #[test]
        fn prop_transaction_drag_undoes_in_one_step(
            steps in prop::collection::vec((-500.0f64..500.0f64, -500.0f64..500.0f64), 2..15),
        ) {
            let mut doc = Document::new(ClientId(1));
            let create = doc.dispatch(&Command::CreateNode {
                kind: NodeKind::Rectangle,
                x: 10.0,
                y: 20.0,
                width: 80.0,
                height: 60.0,
                z_index: 1,
            });
            prop_assert!(create.is_ok());
            let id = NodeId { client: ClientId(1), seq: 1 };

            doc.begin_transaction();
            for &(x, y) in &steps {
                let mv_res = doc.dispatch(&Command::MoveNode { id, x, y });
                prop_assert!(mv_res.is_ok());
            }
            let committed = doc.commit_transaction();
            let last_step = steps.last().copied().unwrap_or((10.0, 20.0));
            let moved_net = (last_step.0 - 10.0).abs() > f64::EPSILON
                || (last_step.1 - 20.0).abs() > f64::EPSILON;
            prop_assert_eq!(committed, moved_net);

            if committed {
                prop_assert_eq!(doc.undo_depth(), 2);
                let undo_res = doc.undo();
                prop_assert!(undo_res.is_ok());
                prop_assert_eq!(
                    doc.scene.nodes.get(&id).map(|r| r.position.value),
                    Some([10.0, 20.0])
                );

                let redo_res = doc.redo();
                prop_assert!(redo_res.is_ok());
                prop_assert_eq!(
                    doc.scene.nodes.get(&id).map(|r| r.position.value),
                    Some([last_step.0, last_step.1])
                );
            }
        }

        #[test]
        fn prop_local_create_never_reuses_existing_id(
            client_raw in 1u64..=8,
            own_count in 1usize..=6,
            other_count in 0usize..=4,
            seed in any::<u64>(),
        ) {
            let client = ClientId(client_raw);
            let other = ClientId(client_raw + 10);
            let mut own_origin = Document::new(client);
            let mut other_origin = Document::new(other);
            let mut ops = Vec::with_capacity(own_count + other_count);
            for i in 0..own_count {
                let idx_f64 = f64::from(u32::try_from(i).unwrap_or(0));
                let Ok(op) = own_origin.dispatch(&Command::CreateNode {
                    kind: if i % 2 == 0 {
                        NodeKind::Rectangle
                    } else {
                        NodeKind::Frame
                    },
                    x: idx_f64 * 10.0,
                    y: idx_f64 * 15.0,
                    width: 80.0,
                    height: 60.0,
                    z_index: i64::try_from(i).unwrap_or(0) + 1,
                }) else {
                    prop_assert!(false, "own origin create failed");
                    return Ok(());
                };
                ops.push(op);
            }
            for i in 0..other_count {
                let idx_f64 = f64::from(u32::try_from(i).unwrap_or(0));
                let Ok(op) = other_origin.dispatch(&Command::CreateNode {
                    kind: NodeKind::Ellipse,
                    x: idx_f64 * 20.0,
                    y: idx_f64 * 25.0,
                    width: 50.0,
                    height: 50.0,
                    z_index: i64::try_from(i).unwrap_or(0) + 100,
                }) else {
                    prop_assert!(false, "other origin create failed");
                    return Ok(());
                };
                ops.push(op);
            }

            // Deterministic Fisher-Yates shuffle driven by `seed`.
            let mut rng = seed ^ 0x9e37_79b9_7f4a_7c15;
            for i in (1..ops.len()).rev() {
                rng ^= rng << 13;
                rng ^= rng >> 7;
                rng ^= rng << 17;
                let j = usize::try_from(rng % ((i as u64) + 1)).unwrap_or(0);
                ops.swap(i, j);
            }

            let mut restored = Document::new(client);
            for op in &ops {
                prop_assert!(restored.apply_op(op).is_ok());
            }

            let existing_ids: std::collections::BTreeSet<NodeId> =
                restored.scene.nodes.keys().copied().collect();
            let count_before = restored.scene.visible_nodes().len();

            let Ok(new_op) = restored.dispatch(&Command::CreateNode {
                kind: NodeKind::Text,
                x: 42.0,
                y: 84.0,
                width: 180.0,
                height: 36.0,
                z_index: 999,
            }) else {
                prop_assert!(false, "local create after replay failed");
                return Ok(());
            };
            let canvas_core::OpPayload::CreateNode { id: new_id, .. } = new_op.payload else {
                prop_assert!(false, "expected CreateNode payload");
                return Ok(());
            };

            prop_assert!(!existing_ids.contains(&new_id));
            prop_assert_eq!(restored.scene.visible_nodes().len(), count_before + 1);
        }
    }
}
