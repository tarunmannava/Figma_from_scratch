/**
 * Typed protocol contracts mirroring `canvas-core`.
 * Boundary rule: pure data definitions only; no DOM, Canvas, or network APIs.
 */

export type NodeKind = "Rectangle" | "Ellipse" | "Frame";

export type SaveStatus = "Saved" | "UnsavedChanges" | "Saving" | "SaveError";

export interface ProjectSummary {
  id: string;
  name: string;
  save_status: SaveStatus;
  state_hash: string;
  node_count: number;
}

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
