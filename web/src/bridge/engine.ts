import initWasm, { CanvasEngine } from "../../pkg/canvas_wasm.js";
import type { Camera, Command, NodeId, Op, ProjectSummary, SaveStatus, VisibleNode } from "./protocol";

export interface EngineSnapshot {
  activeProject: ProjectSummary;
  projects: ProjectSummary[];
  nodes: VisibleNode[];
  stateHash: string;
}

export interface BridgeSyncHooks {
  onLocalOp(projectId: string, opJson: string, stateHash: string): void;
  onSaveRequested(projectId: string): void;
}

/**
 * Typed TypeScript boundary over the compiled Rust `canvas-wasm` engine.
 * All multi-project isolation, scene mutations, and state hashes originate from `canvas-core`.
 */
export class CanvasBridge {
  private readonly engine: CanvasEngine;
  private syncHooks: BridgeSyncHooks | null = null;

  private constructor(engine: CanvasEngine) {
    this.engine = engine;
  }

  public static async create(clientId: number): Promise<CanvasBridge> {
    await initWasm();
    return new CanvasBridge(new CanvasEngine(BigInt(clientId)));
  }

  public static createWithSyncWasm(clientId: number): CanvasBridge {
    return new CanvasBridge(new CanvasEngine(BigInt(clientId)));
  }

  public attachSyncHooks(hooks: BridgeSyncHooks | null): void {
    this.syncHooks = hooks;
  }

  /** Adopts a server-derived ClientId for all future local ops. */
  public adoptClientId(clientId: number): void {
    if (!Number.isSafeInteger(clientId) || clientId <= 0) {
      throw new Error(`Invalid client id: ${clientId}`);
    }
    this.engine.adopt_client_id(BigInt(clientId));
  }

  public getClientId(): number {
    return Number(this.engine.client_id());
  }

  public dispatch(command: Command): { opJson: string; snapshot: EngineSnapshot } {
    const opJson = this.engine.dispatch_command_json(JSON.stringify(command));
    if (this.syncHooks) {
      const active = JSON.parse(this.engine.active_project_json()) as ProjectSummary;
      this.syncHooks.onLocalOp(active.id, opJson, this.engine.state_hash_hex());
    }
    return {
      opJson,
      snapshot: this.snapshot(),
    };
  }

  public beginTransaction(): void {
    this.engine.begin_transaction();
  }

  public commitTransaction(): boolean {
    return this.engine.commit_transaction();
  }

  public undo(): { opsJson: string[]; snapshot: EngineSnapshot } {
    return this.emitHistoryOps(this.engine.undo_json());
  }

  public redo(): { opsJson: string[]; snapshot: EngineSnapshot } {
    return this.emitHistoryOps(this.engine.redo_json());
  }

  public undoDepth(): number {
    return this.engine.undo_depth();
  }

  public redoDepth(): number {
    return this.engine.redo_depth();
  }

  private emitHistoryOps(rawOpsJson: string): { opsJson: string[]; snapshot: EngineSnapshot } {
    const ops = JSON.parse(rawOpsJson) as Op[];
    const opsJson = ops.map((op) => JSON.stringify(op));
    if (this.syncHooks && opsJson.length > 0) {
      const active = JSON.parse(this.engine.active_project_json()) as ProjectSummary;
      const stateHash = this.engine.state_hash_hex();
      for (const opJson of opsJson) {
        this.syncHooks.onLocalOp(active.id, opJson, stateHash);
      }
    }
    return {
      opsJson,
      snapshot: this.snapshot(),
    };
  }

  public applyRemoteOpJson(opJson: string): boolean {
    return this.engine.apply_remote_op_json(opJson);
  }

  public applyProjectEnvelopeJson(envelopeJson: string): boolean {
    return this.engine.apply_project_envelope_json(envelopeJson);
  }

  /** Installs a server snapshot payload, returning the resulting state hash. */
  public installSnapshotJson(snapshotJson: string): string {
    return this.engine.install_snapshot_json(snapshotJson);
  }

  public createProject(id: string, name: string): EngineSnapshot {
    this.engine.create_project_json(id, name);
    return this.snapshot();
  }

  public deleteProject(id: string): EngineSnapshot {
    this.engine.delete_project_json(id);
    return this.snapshot();
  }

  public exportWorkspaceJson(): string {
    return this.engine.export_workspace_json();
  }

  public restoreWorkspaceJson(snapshotJson: string): EngineSnapshot {
    this.engine.restore_workspace_json(snapshotJson);
    return this.snapshot();
  }

  public selectProject(id: string): EngineSnapshot {
    this.engine.select_project_json(id);
    return this.snapshot();
  }

  public ensureProject(id: string, name: string): EngineSnapshot {
    const projects = JSON.parse(this.engine.list_projects_json()) as ProjectSummary[];
    if (projects.some((p) => p.id === id)) {
      return this.selectProject(id);
    }
    return this.createProject(id, name);
  }

  public markSaving(projectId?: string): EngineSnapshot {
    this.withTargetProject(projectId, () => {
      this.engine.mark_saving();
    });
    return this.snapshot();
  }

  public ackSaved(ackedHashHex: string, projectId?: string): EngineSnapshot {
    this.withTargetProject(projectId, () => {
      this.engine.ack_saved_json(ackedHashHex);
    });
    return this.snapshot();
  }

  public markSaveError(projectId?: string): EngineSnapshot {
    this.withTargetProject(projectId, () => {
      this.engine.mark_save_error();
    });
    return this.snapshot();
  }

  public projectStateHash(projectId: string): string | null {
    const projects = JSON.parse(this.engine.list_projects_json()) as ProjectSummary[];
    return projects.find((p) => p.id === projectId)?.state_hash ?? null;
  }

  public projectSaveStatus(projectId: string): SaveStatus | null {
    const projects = JSON.parse(this.engine.list_projects_json()) as ProjectSummary[];
    return projects.find((p) => p.id === projectId)?.save_status ?? null;
  }

  public saveActiveProject(): EngineSnapshot {
    if (this.syncHooks) {
      const active = JSON.parse(this.engine.active_project_json()) as ProjectSummary;
      this.engine.mark_saving();
      this.syncHooks.onSaveRequested(active.id);
      return this.snapshot();
    }
    const targetHash = this.engine.state_hash_hex();
    this.engine.mark_saving();
    this.engine.ack_saved_json(targetHash);
    return this.snapshot();
  }

  private withTargetProject(projectId: string | undefined, fn: () => void): void {
    if (!projectId) {
      fn();
      return;
    }
    const prev = JSON.parse(this.engine.active_project_json()) as ProjectSummary;
    if (prev.id === projectId) {
      fn();
      return;
    }
    this.engine.select_project_json(projectId);
    try {
      fn();
    } finally {
      this.engine.select_project_json(prev.id);
    }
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
