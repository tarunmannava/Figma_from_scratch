/**
 * Typed protocol contracts mirroring `canvas-core`.
 * Boundary rule: pure data definitions only; no DOM, Canvas, or WebSocket imports.
 */

export type NodeKind = "Rectangle" | "Ellipse" | "Frame";

export interface NodeId {
  client: number;
  seq: number;
}

export interface Rect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface VisibleNode {
  id: NodeId;
  kind: NodeKind;
  bounds: Rect;
  z_index: number;
}

export interface Camera {
  panX: number;
  panY: number;
  zoom: number;
}

export type Command =
  | {
      CreateNode: {
        kind: NodeKind;
        x: number;
        y: number;
        width: number;
        height: number;
        z_index: number;
      };
    }
  | {
      MoveNode: {
        id: NodeId;
        x: number;
        y: number;
      };
    }
  | {
      ResizeNode: {
        id: NodeId;
        width: number;
        height: number;
      };
    }
  | {
      DeleteNode: {
        id: NodeId;
      };
    };
