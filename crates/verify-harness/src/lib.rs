//! Property-based verification and Deterministic Simulation Testing (DST) harness.
//!
//! Verifies CRDT commutativity, idempotence, coordinate transform invariants,
//! and multi-replica convergence under seeded adversarial network delivery.

#![forbid(unsafe_code)]

use canvas_core::{ClientId, Command, Document, NodeKind, Op};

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

#[cfg(test)]
mod tests {
    use super::*;
    use canvas_core::{Camera, Vec2};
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
    }
}
