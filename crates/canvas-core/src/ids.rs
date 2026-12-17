//! Deterministic identity and logical clock types.

use serde::{Deserialize, Serialize};

/// Validated, deterministic identifier for an isolated project/document.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ProjectId(String);

impl ProjectId {
    /// Validates and constructs a [`ProjectId`] (ASCII alphanumeric, `-`, `_`, `1..=64` chars).
    ///
    /// Returns `None` if empty, too long, or containing unsafe characters (such as `/` or `..`).
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        if raw.is_empty() || raw.len() > 64 {
            return None;
        }
        if raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            Some(Self(raw.to_string()))
        } else {
            None
        }
    }

    /// Returns the canonical initial project identifier (`"proj-1"`).
    #[must_use]
    pub fn default_project() -> Self {
        Self("proj-1".to_string())
    }

    /// Returns the underlying string slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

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
