import initWasm, { CanvasEngine } from "../../pkg/canvas_wasm.js";
import type { Camera, Command, NodeId, ProjectSummary, VisibleNode } from "./protocol";

export interface EngineSnapshot {
  activeProject: ProjectSummary;
  projects: ProjectSummary[];
  nodes: VisibleNode[];
  stateHash: string;
}

/**
 * Typed TypeScript boundary over the compiled Rust `canvas-wasm` engine.
 * All multi-project isolation, scene mutations, and state hashes originate from `canvas-core`.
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

  public createProject(id: string, name: string): EngineSnapshot {
    this.engine.create_project_json(id, name);
    return this.snapshot();
  }

  public selectProject(id: string): EngineSnapshot {
    this.engine.select_project_json(id);
    return this.snapshot();
  }

  public saveActiveProject(): EngineSnapshot {
    const targetHash = this.engine.state_hash_hex();
    this.engine.mark_saving();
    this.engine.ack_saved_json(targetHash);
    return this.snapshot();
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

  public screenToWorld(camera: Camera, screenX: number, screenY: number): { x: number; y: number } {
    const raw = this.engine.screen_to_world_json(
      camera.panX,
      camera.panY,
      camera.zoom,
      screenX,
      screenY,
    );
    return JSON.parse(raw) as { x: number; y: number };
  }

  public snapshot(): EngineSnapshot {
    const rawNodes = this.engine.visible_nodes_json();
    const rawProjects = this.engine.list_projects_json();
    const rawActive = this.engine.active_project_json();
    return {
      activeProject: JSON.parse(rawActive) as ProjectSummary,
      projects: JSON.parse(rawProjects) as ProjectSummary[],
      nodes: JSON.parse(rawNodes) as VisibleNode[],
      stateHash: this.engine.state_hash_hex(),
    };
  }
}
