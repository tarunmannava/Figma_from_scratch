import type { Command, NodeId, VisibleNode } from "./protocol";

/**
 * Engine bridge boundary.
 * In Phase 0 this wraps an optional WASM `CanvasEngine` module (built via `make wasm`)
 * with an in-memory fallback command log until toolchains are installed.
 */
export interface EngineSnapshot {
  nodes: VisibleNode[];
  stateHash: string;
}

export class CanvasBridge {
  private readonly clientId: number;
  private nextSeq = 1;
  private localFallbackNodes: VisibleNode[] = [];

  constructor(clientId: number) {
    this.clientId = clientId;
  }

  public dispatch(command: Command): EngineSnapshot {
    if ("CreateNode" in command) {
      const { kind, x, y, width, height, z_index } = command.CreateNode;
      const id: NodeId = { client: this.clientId, seq: this.nextSeq++ };
      this.localFallbackNodes.push({
        id,
        kind,
        bounds: { x, y, width, height },
        z_index,
      });
    } else if ("MoveNode" in command) {
      const { id, x, y } = command.MoveNode;
      const target = this.localFallbackNodes.find(
        (n) => n.id.client === id.client && n.id.seq === id.seq,
      );
      if (target) {
        target.bounds.x = x;
        target.bounds.y = y;
      }
    } else if ("ResizeNode" in command) {
      const { id, width, height } = command.ResizeNode;
      const target = this.localFallbackNodes.find(
        (n) => n.id.client === id.client && n.id.seq === id.seq,
      );
      if (target) {
        target.bounds.width = Math.max(0, width);
        target.bounds.height = Math.max(0, height);
      }
    } else if ("DeleteNode" in command) {
      const { id } = command.DeleteNode;
      this.localFallbackNodes = this.localFallbackNodes.filter(
        (n) => !(n.id.client === id.client && n.id.seq === id.seq),
      );
    }

    return this.snapshot();
  }

  public snapshot(): EngineSnapshot {
    const sorted = [...this.localFallbackNodes].sort(
      (a, b) => a.z_index - b.z_index || a.id.client - b.id.client || a.id.seq - b.id.seq,
    );
    return {
      nodes: sorted,
      stateHash: `fallback-${sorted.length}`,
    };
  }
}
