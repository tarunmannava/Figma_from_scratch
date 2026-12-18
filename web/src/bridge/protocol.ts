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
  parent: NodeId | null;
  order: string;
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
    }
  | {
      RestoreNode: {
        id: NodeId;
      };
    }
  | {
      ReparentNode: {
        id: NodeId;
        parent: NodeId | null;
        order: string;
      };
    };

export interface OpId {
  clock: number;
  client: number;
}

export type OpPayload =
  | {
      CreateNode: {
        id: NodeId;
        kind: NodeKind;
        position: [number, number];
        size: [number, number];
        z_index: number;
      };
    }
  | {
      MoveNode: {
        id: NodeId;
        position: [number, number];
      };
    }
  | {
      ResizeNode: {
        id: NodeId;
        size: [number, number];
      };
    }
  | {
      DeleteNode: {
        id: NodeId;
      };
    }
  | {
      RestoreNode: {
        id: NodeId;
      };
    }
  | {
      ReparentNode: {
        id: NodeId;
        parent: NodeId | null;
        order: string;
      };
    };

export interface Op {
  id: OpId;
  payload: OpPayload;
}

export interface ProjectEnvelope {
  project_id: string;
  op: Op;
}

export interface ProjectListResponse {
  projects: ProjectSummary[];
}

export interface CreateProjectRequest {
  id: string;
  name: string;
}

export interface ProjectDetailResponse {
  project: ProjectSummary;
  visible_nodes: VisibleNode[];
}

export interface CreateSnapshotRequest {
  label: string;
}

export interface CreateSnapshotResponse {
  version_id: number;
  state_hash: string;
}

export interface WsAckResponse {
  kind: "ack";
  project_id: string;
  head_seq: number;
  state_hash: string;
  ack_hash?: string;
  newly_applied: boolean;
}

export interface ApiErrorBody {
  code: string;
  message: string;
}

export interface WsErrorResponse {
  error: ApiErrorBody;
}

export type WsServerMessage = WsAckResponse | WsErrorResponse | Op;

export type SyncConnectionState = "disconnected" | "connecting" | "connected" | "error";

export interface SyncSessionConfig {
  baseUrl: string;
  token: string;
}
