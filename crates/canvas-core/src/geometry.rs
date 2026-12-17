//! Deterministic 2D geometry, bounding boxes, and infinite-canvas camera math.

use serde::{Deserialize, Serialize};

/// A 2D vector or point in world or screen space.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Vec2 {
    /// Horizontal coordinate.
    pub x: f64,
    /// Vertical coordinate.
    pub y: f64,
}

impl Vec2 {
    /// Creates a new 2D vector.
    #[must_use]
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

/// Axis-aligned rectangle in world coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    /// Top-left X coordinate.
    pub x: f64,
    /// Top-left Y coordinate.
    pub y: f64,
    /// Width (non-negative).
    pub width: f64,
    /// Height (non-negative).
    pub height: f64,
}

impl Rect {
    /// Returns `true` if `point` lies inside or on the boundary of this rectangle.
    #[must_use]
    pub fn contains(&self, point: Vec2) -> bool {
        point.x >= self.x
            && point.x <= self.x + self.width
            && point.y >= self.y
            && point.y <= self.y + self.height
    }
}

/// Infinite-canvas viewport camera (`pan` in world units, `zoom > 0`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Camera {
    /// World X coordinate at screen origin `(0, 0)`.
    pub pan_x: f64,
    /// World Y coordinate at screen origin `(0, 0)`.
    pub pan_y: f64,
    /// Zoom scale factor (clamped to `[0.02, 64.0]`).
    pub zoom: f64,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            pan_x: 0.0,
            pan_y: 0.0,
            zoom: 1.0,
        }
    }
}

impl Camera {
    /// Minimum allowed zoom factor.
    pub const MIN_ZOOM: f64 = 0.02;
    /// Maximum allowed zoom factor.
    pub const MAX_ZOOM: f64 = 64.0;

    /// Converts screen coordinates to world coordinates.
    #[must_use]
    pub fn screen_to_world(&self, screen: Vec2) -> Vec2 {
        let safe_zoom = self.zoom.clamp(Self::MIN_ZOOM, Self::MAX_ZOOM);
        Vec2::new(
            self.pan_x + screen.x / safe_zoom,
            self.pan_y + screen.y / safe_zoom,
        )
    }

    /// Converts world coordinates to screen coordinates.
    #[must_use]
    pub fn world_to_screen(&self, world: Vec2) -> Vec2 {
        let safe_zoom = self.zoom.clamp(Self::MIN_ZOOM, Self::MAX_ZOOM);
        Vec2::new(
            (world.x - self.pan_x) * safe_zoom,
            (world.y - self.pan_y) * safe_zoom,
        )
    }
}
