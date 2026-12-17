import initWasm, { CanvasEngine } from "../../pkg/canvas_wasm.js";
import type { Camera, Command, NodeId, VisibleNode } from "./protocol";

export interface EngineSnapshot {
  nodes: VisibleNode[];
  stateHash: string;
}

/**
 * Typed TypeScript boundary over the compiled Rust `canvas-wasm` engine.
 * All scene mutations and state hashes originate deterministically from `canvas-core`.
 */
export class CanvasBridge {
  private readonly engine: CanvasEngine;

  private constructor(engine: CanvasEngine) {
    this.engine = engine;
  }

  public static async create(clientId: number): Promise<CanvasBridge> {
    await initWasm();
    return new CanvasBridge(new CanvasEngine(BigInt(clientId)));
  }

  public dispatch(command: Command): { opJson: string; snapshot: EngineSnapshot } {
    const opJson = this.engine.dispatch_command_json(JSON.stringify(command));
    return {
      opJson,
      snapshot: this.snapshot(),
    };
  }

  public applyRemoteOpJson(opJson: string): boolean {
    return this.engine.apply_remote_op_json(opJson);
  }

  public hitTestScreen(camera: Camera, screenX: number, screenY: number): NodeId | null {
    const raw = this.engine.hit_test_screen_json(
      camera.panX,
      camera.panY,
      camera.zoom,
      screenX,
      screenY,
    );
    return JSON.parse(raw) as NodeId | null;
  }

  public snapshot(): EngineSnapshot {
    const rawNodes = this.engine.visible_nodes_json();
    return {
      nodes: JSON.parse(rawNodes) as VisibleNode[],
      stateHash: this.engine.state_hash_hex(),
    };
  }
}
