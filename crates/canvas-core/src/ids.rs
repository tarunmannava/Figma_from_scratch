//! Deterministic identity and logical clock types.

use serde::{Deserialize, Serialize};

/// Unique identifier for a participating client or server replica.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ClientId(pub u64);

/// Logical Lamport timestamp for causal ordering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct LamportClock(pub u64);

impl LamportClock {
    /// Advances the local clock on a new local operation.
    #[must_use]
    pub const fn tick(self) -> Self {
        Self(self.0.saturating_add(1))
    }

    /// Merges a remote clock with the local clock (`max(local, remote) + 1`).
    #[must_use]
    pub fn witness(self, remote: Self) -> Self {
        Self(self.0.max(remote.0).saturating_add(1))
    }
}

/// Globally unique, totally ordered operation identifier `(clock, client_id)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct OpId {
    /// Logical timestamp when the operation was minted.
    pub clock: LamportClock,
    /// Replica that minted the operation (tie-breaker).
    pub client: ClientId,
}

/// Globally unique, deterministic scene node identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct NodeId {
    /// Replica that created the node.
    pub client: ClientId,
    /// Per-replica monotonic sequence number.
    pub seq: u64,
}
