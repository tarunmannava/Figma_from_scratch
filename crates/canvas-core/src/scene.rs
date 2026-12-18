//! Deterministic scene graph model, fractional z-order, and LWW register primitives.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::geometry::{Rect, Vec2};
use crate::ids::{NodeId, OpId};

const ORDER_ALPHABET: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
const MAX_ORDER_KEY_LEN: usize = 4096;

/// Deterministic lexicographically ordered fractional index key (`F1.1`).
///
/// Keys use ASCII base-62 digits (`0-9`, `A-Z`, `a-z`) and never end with `'0'`,
/// ensuring a strictly intermediate key can always be synthesized between any
/// two distinct keys without floating-point precision exhaustion.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct FractionalOrder(String);

impl Default for FractionalOrder {
    fn default() -> Self {
        Self::default_root()
    }
}

impl FractionalOrder {
    /// Returns the canonical midpoint fractional key (`"V"`).
    #[must_use]
    pub fn default_root() -> Self {
        Self("V".to_string())
    }

    /// Validates and constructs a [`FractionalOrder`] from a raw base-62 string.
    ///
    /// Rejects empty strings, strings exceeding the length cap, non-base-62 bytes,
    /// and strings ending with `'0'` (which would violate open-ended bisection).
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        let bytes = raw.as_bytes();
        if bytes.is_empty() || bytes.len() > MAX_ORDER_KEY_LEN {
            return None;
        }
        if bytes.last() == Some(&b'0') {
            return None;
        }
        if bytes.iter().all(|&b| digit_index(b).is_some()) {
            Some(Self(raw.to_string()))
        } else {
            None
        }
    }

    /// Maps an integer `z_index` deterministically into a monotonically ordered [`FractionalOrder`].
    #[must_use]
    pub fn from_z_index(z_index: i64) -> Self {
        let unsigned = u64::from_be_bytes(z_index.to_be_bytes());
        let flipped = unsigned ^ (1u64 << 63);
        Self(format!("{flipped:016x}V"))
    }

    /// Returns the underlying string slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Synthesizes a key strictly between `before` and `after` (`before < key < after`).
    ///
    /// Returns `None` if `before >= after` or if either key is malformed.
    #[must_use]
    pub fn between(before: Option<&Self>, after: Option<&Self>) -> Option<Self> {
        if let (Some(a), Some(b)) = (before, after) {
            if a >= b {
                return None;
            }
        }
        if before.is_none() && after.is_none() {
            return Some(Self::default_root());
        }

        let a_bytes = before.map_or(&[][..], |k| k.0.as_bytes());
        let b_bytes = after.map(|k| k.0.as_bytes());
        if let Some(a) = before {
            Self::parse(a.as_str())?;
        }
        if let Some(b) = after {
            Self::parse(b.as_str())?;
        }

        let mut out = Vec::new();
        let mut idx = 0usize;
        let mut unbounded_above = b_bytes.is_none();

        loop {
            if out.len() >= MAX_ORDER_KEY_LEN {
                return None;
            }
            let da = if idx < a_bytes.len() {
                digit_index(a_bytes[idx])?
            } else {
                0
            };
            let db = if unbounded_above {
                ORDER_ALPHABET.len()
            } else if let Some(b) = b_bytes {
                if idx < b.len() {
                    digit_index(b[idx])?
                } else {
                    return None;
                }
            } else {
                ORDER_ALPHABET.len()
            };

            if da == db {
                out.push(ORDER_ALPHABET[da]);
                idx += 1;
                continue;
            }
            if db.saturating_sub(da) > 1 {
                let mid = usize::midpoint(da, db);
                out.push(ORDER_ALPHABET[mid]);
                break;
            }
            out.push(ORDER_ALPHABET[da]);
            unbounded_above = true;
            idx += 1;
        }

        let raw = String::from_utf8(out).ok()?;
        Self::parse(&raw)
    }
}

const fn digit_index(byte: u8) -> Option<usize> {
    match byte {
        b'0'..=b'9' => Some((byte - b'0') as usize),
        b'A'..=b'Z' => Some(10 + (byte - b'A') as usize),
        b'a'..=b'z' => Some(36 + (byte - b'a') as usize),
        _ => None,
    }
}

/// Last-Write-Wins register keyed by total-ordered [`OpId`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lww<T> {
    /// Timestamp of the winning write.
    pub stamp: Option<OpId>,
    /// Current register value.
    pub value: T,
}

impl<T: Default> Default for Lww<T> {
    fn default() -> Self {
        Self::new(T::default())
    }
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

/// Supported scene node kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum NodeKind {
    /// Rectangular shape.
    Rectangle,
    /// Elliptical shape.
    Ellipse,
    /// Top-level or nested frame container.
    Frame,
    /// Text run used on product screens.
    Text,
}

impl NodeKind {
    /// Default fill color for a newly created node.
    #[must_use]
    pub const fn default_fill(self) -> &'static str {
        match self {
            Self::Rectangle => "#10b981",
            Self::Ellipse => "#3b82f6",
            Self::Frame => "#ffffff",
            Self::Text => "#f3f4f6",
        }
    }

    /// Default stroke color for a newly created node.
    #[must_use]
    pub const fn default_stroke(self) -> &'static str {
        match self {
            Self::Frame => "#d1d5db",
            Self::Text => "#f3f4f6",
            Self::Rectangle | Self::Ellipse => "#2c2c34",
        }
    }

    /// Default text content for a newly created node.
    #[must_use]
    pub const fn default_text(self) -> &'static str {
        match self {
            Self::Text => "Text",
            Self::Rectangle | Self::Ellipse | Self::Frame => "",
        }
    }

    /// Default layer name for a newly created node.
    #[must_use]
    pub const fn default_name(self) -> &'static str {
        match self {
            Self::Frame => "Screen",
            Self::Text => "Text",
            Self::Rectangle => "Rectangle",
            Self::Ellipse => "Ellipse",
        }
    }

    /// Default text size in world pixels.
    #[must_use]
    pub const fn default_font_size(self) -> f64 {
        16.0
    }
}

/// Frame child arrangement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Default)]
pub enum LayoutMode {
    /// Children keep their own positions.
    #[default]
    None,
    /// Children stack vertically with padding and gap.
    Stack,
    /// Children sit in a horizontal row with padding and gap.
    Row,
}

impl LayoutMode {
    /// Stable hash byte.
    #[must_use]
    pub const fn hash_byte(self) -> u8 {
        match self {
            Self::None => 0,
            Self::Stack => 1,
            Self::Row => 2,
        }
    }
}

/// Horizontal text alignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Default)]
pub enum TextAlign {
    /// Draw from the left edge.
    #[default]
    Left,
    /// Draw from the horizontal center.
    Center,
}

impl TextAlign {
    /// Stable hash byte.
    #[must_use]
    pub const fn hash_byte(self) -> u8 {
        match self {
            Self::Left => 0,
            Self::Center => 1,
        }
    }
}

fn default_font_size() -> f64 {
    16.0
}

fn default_padding() -> f64 {
    16.0
}

fn default_gap() -> f64 {
    8.0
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
    /// Raw CRDT parent frame register (`None` = canvas root).
    #[serde(default)]
    pub parent: Lww<Option<NodeId>>,
    /// Deterministic fractional z-order among siblings.
    #[serde(default)]
    pub order: Lww<FractionalOrder>,
    /// Fill color as `#RRGGBB`.
    #[serde(default)]
    pub fill: Lww<String>,
    /// Stroke color as `#RRGGBB`.
    #[serde(default)]
    pub stroke: Lww<String>,
    /// Text content for [`NodeKind::Text`] nodes.
    #[serde(default)]
    pub text: Lww<String>,
    /// Human-readable layer or screen name.
    #[serde(default)]
    pub name: Lww<String>,
    /// Text size in world pixels.
    #[serde(default = "lww_font_size")]
    pub font_size: Lww<f64>,
    /// Frame layout mode.
    #[serde(default)]
    pub layout: Lww<LayoutMode>,
    /// Frame inner padding.
    #[serde(default = "lww_padding")]
    pub padding: Lww<f64>,
    /// Gap between stacked children.
    #[serde(default = "lww_gap")]
    pub gap: Lww<f64>,
    /// Corner radius in world pixels.
    #[serde(default)]
    pub radius: Lww<f64>,
    /// Stroke width in world pixels.
    #[serde(default = "lww_stroke_width")]
    pub stroke_width: Lww<f64>,
    /// Text weight: 400, 500, 600, or 700.
    #[serde(default = "lww_font_weight")]
    pub font_weight: Lww<u16>,
    /// Text alignment.
    #[serde(default)]
    pub align: Lww<TextAlign>,
}

fn lww_stroke_width() -> Lww<f64> {
    Lww::new(1.0)
}

fn lww_font_weight() -> Lww<u16> {
    Lww::new(500)
}

fn lww_font_size() -> Lww<f64> {
    Lww::new(default_font_size())
}

fn lww_padding() -> Lww<f64> {
    Lww::new(default_padding())
}

fn lww_gap() -> Lww<f64> {
    Lww::new(default_gap())
}

impl NodeRecord {
    /// Creates an empty placeholder record for out-of-order convergence.
    #[must_use]
    pub fn placeholder(id: NodeId) -> Self {
        Self {
            id,
            created_at: None,
            deleted_at: None,
            kind: Lww::new(NodeKind::Rectangle),
            position: Lww::new([0.0, 0.0]),
            size: Lww::new([100.0, 100.0]),
            z_index: Lww::new(0),
            parent: Lww::new(None),
            order: Lww::new(FractionalOrder::from_z_index(0)),
            fill: Lww::new(NodeKind::Rectangle.default_fill().to_string()),
            stroke: Lww::new(NodeKind::Rectangle.default_stroke().to_string()),
            text: Lww::new(String::new()),
            name: Lww::new(NodeKind::Rectangle.default_name().to_string()),
            font_size: Lww::new(default_font_size()),
            layout: Lww::new(LayoutMode::None),
            padding: Lww::new(default_padding()),
            gap: Lww::new(default_gap()),
            radius: Lww::new(0.0),
            stroke_width: Lww::new(1.0),
            font_weight: Lww::new(500),
            align: Lww::new(TextAlign::Left),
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
    /// Cycle-free effective parent frame (`None` = canvas root).
    pub parent: Option<NodeId>,
    /// Deterministic fractional order key among siblings.
    pub order: FractionalOrder,
    /// Fill color as `#RRGGBB`.
    #[serde(default)]
    pub fill: String,
    /// Stroke color as `#RRGGBB`.
    #[serde(default)]
    pub stroke: String,
    /// Text content for text nodes.
    #[serde(default)]
    pub text: String,
    /// Human-readable layer or screen name.
    #[serde(default)]
    pub name: String,
    /// Text size in world pixels.
    #[serde(default = "default_font_size")]
    pub font_size: f64,
    /// Frame layout mode.
    #[serde(default)]
    pub layout: LayoutMode,
    /// Frame inner padding.
    #[serde(default = "default_padding")]
    pub padding: f64,
    /// Gap between stacked children.
    #[serde(default = "default_gap")]
    pub gap: f64,
    /// Corner radius in world pixels.
    #[serde(default)]
    pub radius: f64,
    /// Stroke width in world pixels.
    #[serde(default = "default_stroke_width")]
    pub stroke_width: f64,
    /// Text weight.
    #[serde(default = "default_font_weight")]
    pub font_weight: u16,
    /// Text alignment.
    #[serde(default)]
    pub align: TextAlign,
}

fn default_stroke_width() -> f64 {
    1.0
}

fn default_font_weight() -> u16 {
    500
}

/// Ordered scene graph backed by [`BTreeMap`] for deterministic iteration.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SceneGraph {
    /// All known node records (including tombstones and out-of-order shells).
    pub nodes: BTreeMap<NodeId, NodeRecord>,
}

impl SceneGraph {
    fn raw_valid_parent(&self, id: NodeId) -> Option<NodeId> {
        let node = self.nodes.get(&id)?;
        if !node.is_visible() {
            return None;
        }
        let parent_id = node.parent.value?;
        if parent_id == id {
            return None;
        }
        let parent_rec = self.nodes.get(&parent_id)?;
        if !parent_rec.is_visible() || parent_rec.kind.value != NodeKind::Frame {
            return None;
        }
        Some(parent_id)
    }

    /// Resolves the deterministic, cycle-free effective parent frame of `id`.
    ///
    /// If concurrent reparenting creates a cycle in the raw LWW parent pointers,
    /// the unique edge in the cycle with the minimum `(parent.stamp, node_id)` is
    /// broken deterministically to `None` (root). Because `Lww` registers converge
    /// independently of op arrival order, every replica resolves the exact same tree.
    #[must_use]
    pub fn effective_parent(&self, id: NodeId) -> Option<NodeId> {
        let direct_parent = self.raw_valid_parent(id)?;
        let mut visited = BTreeSet::new();
        let mut trail = Vec::new();
        let mut curr = id;

        loop {
            if !visited.insert(curr) {
                let cycle_start = trail.iter().position(|&n| n == curr)?;
                let cycle_nodes = &trail[cycle_start..];
                if cycle_nodes.contains(&id) {
                    let min_node = cycle_nodes.iter().copied().min_by_key(|nid| {
                        let stamp = self.nodes.get(nid).and_then(|r| r.parent.stamp);
                        (stamp, *nid)
                    })?;
                    if min_node == id {
                        return None;
                    }
                }
                return Some(direct_parent);
            }
            trail.push(curr);
            match self.raw_valid_parent(curr) {
                Some(next) => curr = next,
                None => return Some(direct_parent),
            }
        }
    }

    /// Returns the ordered list of ancestor frame IDs from direct parent up to root.
    #[must_use]
    pub fn ancestors(&self, id: NodeId) -> Vec<NodeId> {
        let mut out = Vec::new();
        let mut seen = BTreeSet::new();
        seen.insert(id);
        let mut curr = id;
        while let Some(parent) = self.effective_parent(curr) {
            if !seen.insert(parent) {
                break;
            }
            out.push(parent);
            curr = parent;
        }
        out
    }

    /// Returns `true` if `potential_ancestor` is an effective ancestor of `node`.
    #[must_use]
    pub fn is_ancestor(&self, potential_ancestor: NodeId, node: NodeId) -> bool {
        self.ancestors(node).contains(&potential_ancestor)
    }

    /// Returns `true` iff every visible node's effective parent chain is cycle-free.
    #[must_use]
    pub fn is_acyclic(&self) -> bool {
        for (&id, rec) in &self.nodes {
            if !rec.is_visible() {
                continue;
            }
            let mut seen = BTreeSet::new();
            let mut curr = id;
            while let Some(parent) = self.effective_parent(curr) {
                if !seen.insert(curr) {
                    return false;
                }
                if parent == id || seen.contains(&parent) {
                    return false;
                }
                curr = parent;
            }
        }
        true
    }

    /// Returns direct visible children of `parent` (`None` = root) sorted by `(order, id)`.
    #[must_use]
    pub fn children_of(&self, parent: Option<NodeId>) -> Vec<VisibleNode> {
        let mut items: Vec<VisibleNode> = self
            .nodes
            .values()
            .filter(|n| n.is_visible())
            .filter_map(|n| {
                let eff_parent = self.effective_parent(n.id);
                if eff_parent == parent {
                    Some(VisibleNode {
                        id: n.id,
                        kind: n.kind.value,
                        bounds: n.bounds(),
                        z_index: n.z_index.value,
                        parent: eff_parent,
                        order: n.order.value.clone(),
                        fill: n.fill.value.clone(),
                        stroke: n.stroke.value.clone(),
                        text: n.text.value.clone(),
                        name: n.name.value.clone(),
                        font_size: n.font_size.value,
                        layout: n.layout.value,
                        padding: n.padding.value,
                        gap: n.gap.value,
                        radius: n.radius.value,
                        stroke_width: n.stroke_width.value,
                        font_weight: n.font_weight.value,
                        align: n.align.value,
                    })
                } else {
                    None
                }
            })
            .collect();
        items.sort_by(|a, b| a.order.cmp(&b.order).then_with(|| a.id.cmp(&b.id)));
        items
    }

    /// Visible nodes with stored bounds, before stack layout is applied.
    #[must_use]
    pub fn stored_visible_nodes(&self) -> Vec<VisibleNode> {
        let mut buckets: BTreeMap<Option<NodeId>, Vec<VisibleNode>> = BTreeMap::new();
        let mut visible_count = 0usize;

        for n in self.nodes.values().filter(|n| n.is_visible()) {
            visible_count += 1;
            let eff_parent = self.effective_parent(n.id);
            buckets.entry(eff_parent).or_default().push(VisibleNode {
                id: n.id,
                kind: n.kind.value,
                bounds: n.bounds(),
                z_index: n.z_index.value,
                parent: eff_parent,
                order: n.order.value.clone(),
                fill: n.fill.value.clone(),
                stroke: n.stroke.value.clone(),
                text: n.text.value.clone(),
                name: n.name.value.clone(),
                font_size: n.font_size.value,
                layout: n.layout.value,
                padding: n.padding.value,
                gap: n.gap.value,
                radius: n.radius.value,
                stroke_width: n.stroke_width.value,
                font_weight: n.font_weight.value,
                align: n.align.value,
            });
        }

        for children in buckets.values_mut() {
            children.sort_by(|a, b| a.order.cmp(&b.order).then_with(|| a.id.cmp(&b.id)));
        }

        let mut out = Vec::with_capacity(visible_count);
        let mut emitted = BTreeSet::new();
        collect_subtree(None, &buckets, &mut emitted, &mut out);
        out
    }

    /// Returns visible nodes in deterministic DFS pre-order, with stack layout applied.
    #[must_use]
    pub fn visible_nodes(&self) -> Vec<VisibleNode> {
        let mut nodes = self.stored_visible_nodes();
        apply_stack_layout(&mut nodes);
        nodes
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

/// Deterministic estimated glyph width in em units for one character.
/// Mirrors `estimateTextWidth` in `web/src/renderer/canvas2d.ts` exactly, so
/// core layout and the renderer always agree on line breaks (canvas font
/// metrics vary by platform and cannot be used by the deterministic core).
fn char_width_em(ch: char) -> f64 {
    match ch {
        ' ' | '.' | ',' | ':' | ';' | '!' | '|' | '\'' | 'i' | 'l' | 'j' | 'I' => 0.30,
        'f' | 'r' | 't' | '(' | ')' | '[' | ']' | '-' => 0.40,
        'm' | 'w' | 'M' | 'W' | '%' | '@' => 0.88,
        'A'..='Z' => 0.66,
        '0'..='9' => 0.56,
        _ => 0.52,
    }
}

/// Estimated rendered width of `text` at `font_size`/`font_weight`, in world
/// units. Mirrors the TypeScript renderer implementation.
#[must_use]
pub fn estimated_text_width(text: &str, font_size: f64, font_weight: u16) -> f64 {
    let weight_factor = if font_weight >= 700 {
        1.05
    } else if font_weight >= 600 {
        1.02
    } else {
        1.0
    };
    let ems: f64 = text.chars().map(char_width_em).sum();
    ems * font_size.max(1.0) * weight_factor
}

/// Number of lines `text` wraps to inside `max_width`, using the renderer's
/// greedy word wrap with estimated widths.
#[must_use]
pub fn wrapped_text_line_count(
    text: &str,
    font_size: f64,
    font_weight: u16,
    max_width: f64,
) -> usize {
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.is_empty() || max_width <= 0.0 {
        return 1;
    }
    let mut lines = 1usize;
    let mut line = String::new();
    for word in words {
        let candidate = if line.is_empty() {
            word.to_string()
        } else {
            format!("{line} {word}")
        };
        if line.is_empty() || estimated_text_width(&candidate, font_size, font_weight) <= max_width
        {
            line = candidate;
        } else {
            lines += 1;
            line = word.to_string();
        }
    }
    lines
}

/// Height needed to render `text` wrapped at `font_size` inside `max_width`:
/// one line height (`font_size * 1.2`, matching the renderer) per line.
#[must_use]
pub fn wrapped_text_height(text: &str, font_size: f64, font_weight: u16, max_width: f64) -> f64 {
    let font = if font_size > 0.0 { font_size } else { 16.0 };
    let lines = u32::try_from(wrapped_text_line_count(text, font, font_weight, max_width))
        .unwrap_or(u32::MAX);
    f64::from(lines) * font * 1.2
}

fn apply_stack_layout(nodes: &mut [VisibleNode]) {
    let frame_ids: Vec<NodeId> = nodes
        .iter()
        .filter(|node| {
            node.kind == NodeKind::Frame
                && (node.layout == LayoutMode::Stack || node.layout == LayoutMode::Row)
        })
        .map(|node| node.id)
        .collect();
    for frame_id in frame_ids {
        let Some(frame) = nodes.iter().find(|node| node.id == frame_id).cloned() else {
            continue;
        };
        let child_ids: Vec<NodeId> = nodes
            .iter()
            .filter(|node| node.parent == Some(frame_id))
            .map(|node| node.id)
            .collect();
        let pad = frame.padding.max(0.0);
        let gap = frame.gap.max(0.0);
        // Wrapped text grows its box before siblings are placed, so the
        // rendered lines never overlap the next child (T026).
        for child_id in &child_ids {
            let Some(child) = nodes.iter_mut().find(|node| node.id == *child_id) else {
                continue;
            };
            if child.kind == NodeKind::Text {
                let needed = wrapped_text_height(
                    &child.text,
                    child.font_size,
                    child.font_weight,
                    child.bounds.width,
                );
                if needed > child.bounds.height {
                    child.bounds.height = needed;
                }
            }
        }
        let mut cursor_x = frame.bounds.x + pad;
        let mut cursor_y = frame.bounds.y + pad;
        for child_id in child_ids {
            let Some(child) = nodes.iter().find(|node| node.id == child_id) else {
                continue;
            };
            let (dx, dy) = if frame.layout == LayoutMode::Row {
                (
                    cursor_x - child.bounds.x,
                    frame.bounds.y + pad - child.bounds.y,
                )
            } else {
                (
                    frame.bounds.x + pad - child.bounds.x,
                    cursor_y - child.bounds.y,
                )
            };
            let width = child.bounds.width;
            let height = child.bounds.height;
            translate_subtree(nodes, child_id, dx, dy);
            cursor_x += width + gap;
            cursor_y += height + gap;
        }
    }
}

fn translate_subtree(nodes: &mut [VisibleNode], root: NodeId, dx: f64, dy: f64) {
    if dx == 0.0 && dy == 0.0 {
        return;
    }
    let mut moved = BTreeSet::new();
    moved.insert(root);
    let mut grew = true;
    while grew {
        grew = false;
        for node in nodes.iter() {
            if let Some(parent) = node.parent {
                if moved.contains(&parent) && moved.insert(node.id) {
                    grew = true;
                }
            }
        }
    }
    for node in nodes.iter_mut() {
        if moved.contains(&node.id) {
            node.bounds.x += dx;
            node.bounds.y += dy;
        }
    }
}

fn collect_subtree(
    parent: Option<NodeId>,
    buckets: &BTreeMap<Option<NodeId>, Vec<VisibleNode>>,
    emitted: &mut BTreeSet<NodeId>,
    out: &mut Vec<VisibleNode>,
) {
    if let Some(children) = buckets.get(&parent) {
        for child in children {
            if emitted.insert(child.id) {
                let child_id = child.id;
                out.push(child.clone());
                collect_subtree(Some(child_id), buckets, emitted, out);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::{ClientId, LamportClock};

    #[test]
    fn fractional_order_bisection_preserves_strict_order() {
        let z_neg = FractionalOrder::from_z_index(-5);
        let z_zero = FractionalOrder::from_z_index(0);
        let z_pos = FractionalOrder::from_z_index(5);
        assert!(z_neg < z_zero);
        assert!(z_zero < z_pos);

        let mid_root = FractionalOrder::between(None, None);
        assert!(mid_root.is_some());

        let Some(a) = FractionalOrder::parse("a") else {
            return;
        };
        let Some(b) = FractionalOrder::parse("a1") else {
            return;
        };
        let mid = FractionalOrder::between(Some(&a), Some(&b));
        assert!(mid.is_some());
        if let Some(m) = mid {
            assert!(a < m && m < b);
        }

        // Repeated 100x left bisection never exhausts precision or produces trailing '0'.
        let Some(mut cursor) = FractionalOrder::parse("1") else {
            return;
        };
        for _ in 0..100 {
            let left = FractionalOrder::between(None, Some(&cursor));
            assert!(left.is_some());
            if let Some(l) = left {
                assert!(l < cursor);
                assert!(FractionalOrder::parse(l.as_str()).is_some());
                cursor = l;
            }
        }

        // Invalid ranges and trailing '0' keys are rejected.
        assert!(FractionalOrder::parse("abc0").is_none());
        assert!(FractionalOrder::parse("").is_none());
        assert!(FractionalOrder::between(Some(&z_pos), Some(&z_neg)).is_none());
    }

    #[test]
    fn wrapped_text_grows_stack_height_without_overlapping_sibling() {
        let frame_id = NodeId {
            client: ClientId(1),
            seq: 1,
        };
        let text_id = NodeId {
            client: ClientId(1),
            seq: 2,
        };
        let sibling_id = NodeId {
            client: ClientId(1),
            seq: 3,
        };
        let node = |id: NodeId,
                    kind: NodeKind,
                    parent: Option<NodeId>,
                    x: f64,
                    y: f64,
                    width: f64,
                    height: f64|
         -> VisibleNode {
            VisibleNode {
                id,
                kind,
                bounds: Rect {
                    x,
                    y,
                    width,
                    height,
                },
                z_index: 1,
                parent,
                order: FractionalOrder::default_root(),
                fill: String::new(),
                stroke: String::new(),
                text: String::new(),
                name: String::new(),
                font_size: 16.0,
                layout: LayoutMode::None,
                padding: 16.0,
                gap: 8.0,
                radius: 0.0,
                stroke_width: 1.0,
                font_weight: 500,
                align: TextAlign::Left,
            }
        };

        let mut frame = node(frame_id, NodeKind::Frame, None, 0.0, 0.0, 400.0, 400.0);
        frame.layout = LayoutMode::Stack;
        let mut text = node(
            text_id,
            NodeKind::Text,
            Some(frame_id),
            16.0,
            16.0,
            100.0,
            20.0,
        );
        text.text = "alpha beta gamma delta epsilon".to_string();
        let sibling = node(
            sibling_id,
            NodeKind::Rectangle,
            Some(frame_id),
            16.0,
            44.0,
            100.0,
            30.0,
        );

        // The shared measurement model wraps this copy to exactly 3 lines.
        assert_eq!(wrapped_text_line_count(&text.text, 16.0, 500, 100.0), 3);

        let mut nodes = vec![frame, text, sibling];
        apply_stack_layout(&mut nodes);
        let text_node = nodes.iter().find(|n| n.id == text_id);
        let sibling_node = nodes.iter().find(|n| n.id == sibling_id);
        assert!(matches!(text_node, Some(n) if n.bounds.height >= 57.0));
        assert!(matches!(sibling_node, Some(n) if n.bounds.y >= 73.0));
        if let (Some(t), Some(s)) = (text_node, sibling_node) {
            assert!(s.bounds.y >= t.bounds.y + t.bounds.height);
        }
    }

    #[test]
    fn effective_parent_breaks_cycles_deterministically() {
        let id1 = NodeId {
            client: ClientId(1),
            seq: 1,
        };
        let id2 = NodeId {
            client: ClientId(1),
            seq: 2,
        };
        let id3 = NodeId {
            client: ClientId(1),
            seq: 3,
        };
        let op1 = OpId {
            clock: LamportClock(1),
            client: ClientId(1),
        };
        let op2 = OpId {
            clock: LamportClock(2),
            client: ClientId(2),
        };
        let op3 = OpId {
            clock: LamportClock(3),
            client: ClientId(3),
        };

        let mut scene = SceneGraph::default();
        for (id, parent, stamp) in [(id1, id2, op1), (id2, id3, op2), (id3, id1, op3)] {
            let mut rec = NodeRecord::placeholder(id);
            rec.created_at = Some(op1);
            rec.kind.merge(op1, NodeKind::Frame);
            rec.parent.merge(stamp, Some(parent));
            scene.nodes.insert(id, rec);
        }

        assert!(scene.is_acyclic());
        // `id1` has the oldest stamp `op1`, so its parent edge breaks to root (`None`).
        assert_eq!(scene.effective_parent(id1), None);
        assert_eq!(scene.effective_parent(id2), Some(id3));
        assert_eq!(scene.effective_parent(id3), Some(id1));
        assert_eq!(scene.visible_nodes().len(), 3);
    }
}
