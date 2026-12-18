import type { EngineSnapshot } from "./engine";
import { CanvasBridge } from "./engine";
import type {
  ApiErrorBody,
  CreateSnapshotResponse,
  NodeId,
  Op,
  ProjectDetailResponse,
  ProjectEnvelope,
  ProjectListResponse,
  ProjectSummary,
  SyncConnectionState,
  SyncSessionConfig,
  WsAckResponse,
  WsErrorResponse,
} from "./protocol";

const MAX_WS_FRAME_BYTES = 64 * 1024;
const WS_READY_OPEN = 1;
const PROJECT_ID_RE = /^[A-Za-z0-9_-]{1,64}$/;

export interface SyncSocket {
  readonly readyState: number;
  send(data: string): void;
  close(code?: number, reason?: string): void;
  addEventListener(type: "open", listener: () => void): void;
  addEventListener(type: "message", listener: (event: { data: unknown }) => void): void;
  addEventListener(
    type: "close",
    listener: (event: { code: number; reason: string }) => void,
  ): void;
  addEventListener(type: "error", listener: () => void): void;
}

export type WebSocketFactory = (url: string, token: string) => SyncSocket;
export type FetchLike = (input: string, init?: RequestInit) => Promise<Response>;
export type SyncUpdateListener = (projectId: string) => void;

export interface CollabSyncOptions extends SyncSessionConfig {
  fetchFn?: FetchLike;
  webSocketFactory?: WebSocketFactory;
}

export interface CollaboratorPresence {
  project_id: string;
  client_id: number;
  user_id: string;
  x: number;
  y: number;
  selected_id: NodeId | null;
}

export interface CursorUpdateInput {
  x: number;
  y: number;
  selectedId?: NodeId | null;
}

export interface WsPresenceMessage extends CollaboratorPresence {
  kind: "presence";
}

interface SessionIdentityResponse {
  user_id?: unknown;
  client_id?: unknown;
}

/** Project detail extended with the persisted op log for catch-up (T018). */
interface ProjectDetailWithOps extends ProjectDetailResponse {
  ops?: Op[];
  head_seq?: number;
  /** Latest snapshot (with `at_seq`/`state_hash` anchors) for T027. */
  snapshot?: { at_seq?: number; state_hash?: string } & Record<string, unknown>;
}

export interface WsPresenceLeaveMessage {
  kind: "presence_leave";
  project_id: string;
  client_id: number;
}

interface PendingOpEntry {
  key: string;
  opJson: string;
}

interface ProjectSyncState {
  connectionState: SyncConnectionState;
  socket: SyncSocket | null;
  queuedOps: PendingOpEntry[];
  inFlightOps: PendingOpEntry[];
  remotePresence: Map<number, CollaboratorPresence>;
  lastError: string | null;
  connectPromise: Promise<void> | null;
}

/**
 * Authenticated REST + WebSocket synchronization client connecting `CanvasBridge`
 * to `collab-server` while preserving per-project isolation and server-backed `SaveStatus`.
 */
export class CollabSyncClient {
  private readonly bridge: CanvasBridge;
  private readonly baseUrl: string;
  private readonly token: string;
  private readonly fetchFn: FetchLike;
  private readonly webSocketFactory: WebSocketFactory;
  private readonly projects = new Map<string, ProjectSyncState>();
  private readonly listeners = new Set<SyncUpdateListener>();
  private readonly encoder = new TextEncoder();
  private sessionClientId: number | null = null;
  private sessionAttempt: Promise<void> | null = null;

  public constructor(bridge: CanvasBridge, options: CollabSyncOptions) {
    if (options.token.trim().length === 0) {
      throw new Error("Session token cannot be empty");
    }
    this.bridge = bridge;
    this.baseUrl = normalizeBaseUrl(options.baseUrl);
    this.token = options.token.trim();
    this.fetchFn = options.fetchFn ?? ((input, init) => globalThis.fetch(input, init));
    this.webSocketFactory =
      options.webSocketFactory ?? ((url) => new WebSocket(url));

    this.bridge.attachSyncHooks({
      onLocalOp: (projectId, opJson) => {
        this.handleLocalOp(projectId, opJson);
      },
      onSaveRequested: (projectId) => {
        void this.saveProject(projectId);
      },
    });
  }

  public onUpdate(listener: SyncUpdateListener): () => void {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  }

  public getConnectionState(projectId: string): SyncConnectionState {
    return this.projects.get(projectId)?.connectionState ?? "disconnected";
  }

  public getLastError(projectId: string): string | null {
    return this.projects.get(projectId)?.lastError ?? null;
  }

  public getRemotePresence(projectId: string): CollaboratorPresence[] {
    const map = this.projects.get(projectId)?.remotePresence;
    if (!map || map.size === 0) {
      return [];
    }
    return [...map.values()].sort((a, b) => a.client_id - b.client_id);
  }

  public sendPresence(projectId: string, cursor: CursorUpdateInput): boolean {
    assertValidProjectId(projectId);
    if (!Number.isFinite(cursor.x) || !Number.isFinite(cursor.y)) {
      return false;
    }
    const state = this.projects.get(projectId);
    if (
      !state ||
      !state.socket ||
      state.connectionState !== "connected" ||
      state.socket.readyState !== WS_READY_OPEN
    ) {
      return false;
    }
    const payload = JSON.stringify({
      kind: "presence",
      x: cursor.x,
      y: cursor.y,
      selected_id: cursor.selectedId ?? null,
    });
    if (this.encoder.encode(payload).length > MAX_WS_FRAME_BYTES) {
      return false;
    }
    try {
      state.socket.send(payload);
      return true;
    } catch {
      return false;
    }
  }

  public clearPresence(projectId: string): void {
    const state = this.projects.get(projectId);
    if (!state) {
      return;
    }
    const hadRemote = state.remotePresence.size > 0;
    state.remotePresence.clear();
    if (
      state.socket &&
      state.connectionState === "connected" &&
      state.socket.readyState === WS_READY_OPEN
    ) {
      try {
        state.socket.send(JSON.stringify({ kind: "presence_leave" }));
      } catch {
        // Ephemeral presence leave is best-effort.
      }
    }
    if (hadRemote) {
      this.emitUpdate(projectId);
    }
  }

  public async bootstrap(preferredProjectId?: string): Promise<ProjectSummary[]> {
    const projects = await this.listProjects();
    if (preferredProjectId) {
      if (projects.some((p) => p.id === preferredProjectId)) {
        await this.loadProject(preferredProjectId);
      } else {
        const created = await this.createProject(preferredProjectId, preferredProjectId);
        return [...projects, created];
      }
      return projects;
    }

    if (projects.length > 0) {
      for (const proj of projects) {
        this.bridge.ensureProject(proj.id, proj.name);
        if (proj.state_hash === this.bridge.projectStateHash(proj.id)) {
          this.bridge.ackSaved(proj.state_hash, proj.id);
        }
      }
      const first = projects[0];
      if (first) {
        await this.loadProject(first.id);
      }
      return projects;
    }

    const initial = await this.createProject("proj-1", "Project 1");
    return [initial];
  }

  public async listProjects(): Promise<ProjectSummary[]> {
    const data = await this.requestJson<ProjectListResponse>("/api/v1/projects");
    return data.projects;
  }

  public async createProject(
    id: string,
    name: string,
    connectWs = true,
  ): Promise<ProjectSummary> {
    assertValidProjectId(id);
    let summary: ProjectSummary;
    try {
      summary = await this.requestJson<ProjectSummary>("/api/v1/projects", {
        method: "POST",
        body: JSON.stringify({ id, name }),
      });
    } catch (err) {
      try {
        await this.loadProject(id, connectWs);
        const existing = await this.listProjects();
        const found = existing.find((project) => project.id === id);
        if (found) {
          return found;
        }
      } catch {
        // Fall through to the original create error.
      }
      throw err;
    }
    this.bridge.ensureProject(summary.id, summary.name);
    if (summary.state_hash === this.bridge.projectStateHash(summary.id)) {
      this.bridge.ackSaved(summary.state_hash, summary.id);
    }
    if (connectWs) {
      await this.connectProject(summary.id);
    }
    this.emitUpdate(summary.id);
    return summary;
  }

  public async loadProject(
    id: string,
    connectWs = true,
  ): Promise<ProjectDetailResponse> {
    assertValidProjectId(id);
    const detail = await this.requestJson<ProjectDetailWithOps>(
      `/api/v1/projects/${encodeURIComponent(id)}`,
    );
    this.bridge.ensureProject(detail.project.id, detail.project.name);
    this.convergeFromDetail(detail.project.id, detail);
    if (detail.project.state_hash === this.bridge.projectStateHash(detail.project.id)) {
      this.bridge.ackSaved(detail.project.state_hash, detail.project.id);
    }
    if (connectWs) {
      await this.connectProject(detail.project.id);
    }
    this.emitUpdate(detail.project.id);
    return detail;
  }

  /**
   * Applies a detail response's persisted op log idempotently. Ops the
   * client already applied are skipped by the engine, so only ops missed
   * while disconnected change local state (T018).
   */
  private applyDetailOps(projectId: string, detail: ProjectDetailWithOps): void {
    const ops = Array.isArray(detail.ops) ? detail.ops : [];
    for (const op of ops) {
      const envelope: ProjectEnvelope = { project_id: projectId, op };
      this.bridge.applyProjectEnvelopeJson(JSON.stringify(envelope));
    }
  }

  /**
   * Converges local state from a detail response: applies the op log, and
   * if that alone cannot reach the server hash (compaction pruned ops the
   * client missed, T027) installs the snapshot and re-applies the tail.
   * Snapshot install is skipped while local ops are pending, so unsent
   * local edits are never wiped.
   */
  private convergeFromDetail(projectId: string, detail: ProjectDetailWithOps): void {
    this.applyDetailOps(projectId, detail);
    if (detail.project.state_hash === this.bridge.projectStateHash(projectId)) {
      return;
    }
    const snapshot = detail.snapshot;
    if (!snapshot || typeof snapshot !== "object") {
      return;
    }
    const state = this.ensureProjectState(projectId);
    if (state.queuedOps.length > 0 || state.inFlightOps.length > 0) {
      return;
    }
    try {
      this.bridge.installSnapshotJson(JSON.stringify({ project_id: projectId, ...snapshot }));
    } catch {
      return;
    }
    this.applyDetailOps(projectId, detail);
  }

  /**
   * Best-effort reconnect catch-up: reloads the persisted op log and, when
   * the local hash then matches the server and no local edits are pending,
   * returns SaveStatus to Saved. Failures (offline / legacy servers) leave
   * the WebSocket flow untouched.
   */
  private async catchUpProject(projectId: string): Promise<void> {
    try {
      const detail = await this.requestJson<ProjectDetailWithOps>(
        `/api/v1/projects/${encodeURIComponent(projectId)}`,
      );
      if (!detail.project || detail.project.id !== projectId) {
        return;
      }
      this.bridge.ensureProject(detail.project.id, detail.project.name);
      this.convergeFromDetail(projectId, detail);
      const state = this.ensureProjectState(projectId);
      if (
        detail.project.state_hash === this.bridge.projectStateHash(projectId) &&
        state.queuedOps.length === 0 &&
        state.inFlightOps.length === 0
      ) {
        this.bridge.ackSaved(detail.project.state_hash, projectId);
      }
      this.emitUpdate(projectId);
    } catch {
      // Catch-up is best-effort; the socket flow below still connects.
    }
  }

  /** Server-derived ClientId adopted for this session, if the server offered one. */
  public getSessionClientId(): number | null {
    return this.sessionClientId;
  }

  /**
   * Fetches the authenticated session identity once and adopts its
   * server-derived ClientId before any op is sent. Servers without a
   * session endpoint keep the bridge's local id.
   */
  private ensureSessionIdentity(): Promise<void> {
    if (this.sessionClientId !== null) {
      return Promise.resolve();
    }
    if (this.sessionAttempt) {
      return this.sessionAttempt;
    }
    this.sessionAttempt = (async () => {
      try {
        const data = await this.requestJson<SessionIdentityResponse>("/api/v1/session");
        if (
          typeof data.client_id === "number" &&
          Number.isSafeInteger(data.client_id) &&
          data.client_id > 0
        ) {
          this.bridge.adoptClientId(data.client_id);
          this.sessionClientId = data.client_id;
        }
      } catch {
        // Legacy/mock servers without /api/v1/session keep the local id.
      }
    })();
    return this.sessionAttempt;
  }

  public connectProject(projectId: string): Promise<void> {
    assertValidProjectId(projectId);
    return this.ensureSessionIdentity()
      .then(() => this.catchUpProject(projectId))
      .then(() => this.openProjectSocket(projectId));
  }

  private openProjectSocket(projectId: string): Promise<void> {
    const state = this.ensureProjectState(projectId);
    if (
      state.socket &&
      state.connectionState === "connected" &&
      state.socket.readyState === WS_READY_OPEN
    ) {
      return Promise.resolve();
    }
    if (state.connectPromise) {
      return state.connectPromise;
    }

    state.connectionState = "connecting";
    const wsUrl = this.toWsUrl(projectId);
    const socket = this.webSocketFactory(wsUrl, this.token);
    state.socket = socket;

    const promise = new Promise<void>((resolve, reject) => {
      let settled = false;

      socket.addEventListener("open", () => {
        if (state.socket !== socket) {
          return;
        }
        state.connectionState = "connected";
        state.lastError = null;
        state.connectPromise = null;
        this.flushQueuedOps(projectId, state);
        this.emitUpdate(projectId);
        if (!settled) {
          settled = true;
          resolve();
        }
      });

      socket.addEventListener("message", (event) => {
        if (state.socket !== socket || typeof event.data !== "string") {
          return;
        }
        this.handleIncomingMessage(projectId, state, event.data);
      });

      socket.addEventListener("error", () => {
        if (state.socket !== socket) {
          return;
        }
        state.connectionState = "error";
        state.lastError = "WebSocket connection failed";
        state.connectPromise = null;
        state.remotePresence.clear();
        this.requeueInFlightOps(state);
        if (
          state.queuedOps.length > 0 ||
          this.bridge.projectSaveStatus(projectId) === "Saving"
        ) {
          this.bridge.markSaveError(projectId);
        }
        this.emitUpdate(projectId);
        if (!settled) {
          settled = true;
          reject(new Error(`WebSocket connection failed for project ${projectId}`));
        }
      });

      socket.addEventListener("close", (event) => {
        if (state.socket !== socket) {
          return;
        }
        state.connectionState = "disconnected";
        state.socket = null;
        state.connectPromise = null;
        state.remotePresence.clear();
        this.requeueInFlightOps(state);
        if (
          state.queuedOps.length > 0 ||
          this.bridge.projectSaveStatus(projectId) === "Saving"
        ) {
          this.bridge.markSaveError(projectId);
        }
        this.emitUpdate(projectId);
        if (!settled) {
          settled = true;
          reject(
            new Error(
              `WebSocket closed for project ${projectId} (${event.code}: ${event.reason})`,
            ),
          );
        }
      });
    });

    state.connectPromise = promise;
    this.emitUpdate(projectId);
    return promise;
  }

  public disconnectProject(projectId: string): void {
    const state = this.projects.get(projectId);
    if (!state) {
      return;
    }
    const socket = state.socket;
    state.connectionState = "disconnected";
    state.socket = null;
    state.connectPromise = null;
    state.remotePresence.clear();
    this.requeueInFlightOps(state);
    if (
      state.queuedOps.length > 0 ||
      this.bridge.projectSaveStatus(projectId) === "Saving"
    ) {
      this.bridge.markSaveError(projectId);
    }
    if (socket) {
      socket.close(1000, "client disconnect");
    }
    this.emitUpdate(projectId);
  }

  public disconnectAll(): void {
    for (const projectId of this.projects.keys()) {
      this.disconnectProject(projectId);
    }
  }

  public dispose(): void {
    this.disconnectAll();
    this.bridge.attachSyncHooks(null);
    this.listeners.clear();
  }

  public async saveProject(
    projectId: string,
    label = "checkpoint",
  ): Promise<EngineSnapshot> {
    assertValidProjectId(projectId);
    const state = this.ensureProjectState(projectId);
    this.bridge.markSaving(projectId);
    this.emitUpdate(projectId);

    if (state.queuedOps.length > 0) {
      if (
        state.connectionState === "connected" &&
        state.socket?.readyState === WS_READY_OPEN
      ) {
        this.flushQueuedOps(projectId, state);
      } else {
        try {
          await this.connectProject(projectId);
        } catch (err) {
          state.lastError = err instanceof Error ? err.message : "Reconnect failed";
          this.bridge.markSaveError(projectId);
          this.emitUpdate(projectId);
          return this.bridge.snapshot();
        }
      }
    }

    if (state.queuedOps.length > 0) {
      this.bridge.markSaveError(projectId);
      this.emitUpdate(projectId);
      return this.bridge.snapshot();
    }

    try {
      const resp = await this.requestJson<CreateSnapshotResponse>(
        `/api/v1/projects/${encodeURIComponent(projectId)}/snapshots`,
        {
          method: "POST",
          body: JSON.stringify({ label }),
        },
      );
      if (state.queuedOps.length === 0 && state.inFlightOps.length === 0) {
        this.bridge.ackSaved(resp.state_hash, projectId);
      }
      state.lastError = null;
      this.emitUpdate(projectId);
      return this.bridge.snapshot();
    } catch (err) {
      state.lastError = err instanceof Error ? err.message : "Snapshot save failed";
      this.bridge.markSaveError(projectId);
      this.emitUpdate(projectId);
      return this.bridge.snapshot();
    }
  }

  private handleLocalOp(projectId: string, opJson: string): void {
    const state = this.ensureProjectState(projectId);
    const byteLength = this.encoder.encode(opJson).length;
    if (byteLength > MAX_WS_FRAME_BYTES) {
      state.lastError = "Operation exceeds 64 KiB frame limit";
      this.bridge.markSaveError(projectId);
      this.emitUpdate(projectId);
      return;
    }

    const op = JSON.parse(opJson) as Op;
    const entry: PendingOpEntry = {
      key: `${op.id.clock}:${op.id.client}`,
      opJson,
    };

    this.bridge.markSaving(projectId);

    if (
      state.socket &&
      state.connectionState === "connected" &&
      state.socket.readyState === WS_READY_OPEN
    ) {
      state.inFlightOps.push(entry);
      try {
        state.socket.send(opJson);
      } catch (err) {
        state.inFlightOps.pop();
        state.queuedOps.push(entry);
        state.connectionState = "error";
        state.lastError = err instanceof Error ? err.message : "WebSocket send failed";
        this.bridge.markSaveError(projectId);
      }
      this.emitUpdate(projectId);
      return;
    }

    state.queuedOps.push(entry);
    if (state.connectionState !== "connecting") {
      state.lastError = "WebSocket disconnected";
      this.bridge.markSaveError(projectId);
    }
    this.emitUpdate(projectId);
  }

  private flushQueuedOps(projectId: string, state: ProjectSyncState): void {
    while (
      state.queuedOps.length > 0 &&
      state.socket &&
      state.connectionState === "connected" &&
      state.socket.readyState === WS_READY_OPEN
    ) {
      const next = state.queuedOps.shift();
      if (!next) {
        break;
      }
      this.bridge.markSaving(projectId);
      state.inFlightOps.push(next);
      try {
        state.socket.send(next.opJson);
      } catch (err) {
        state.inFlightOps.pop();
        state.queuedOps.unshift(next);
        state.connectionState = "error";
        state.lastError = err instanceof Error ? err.message : "WebSocket flush failed";
        this.bridge.markSaveError(projectId);
        break;
      }
    }
  }

  private handleIncomingMessage(
    projectId: string,
    state: ProjectSyncState,
    rawText: string,
  ): void {
    let parsed: unknown;
    try {
      parsed = JSON.parse(rawText);
    } catch {
      state.lastError = "Malformed JSON frame from server";
      this.emitUpdate(projectId);
      return;
    }

    if (isWsAckResponse(parsed)) {
      if (parsed.project_id !== projectId) {
        state.lastError = `Cross-project ack mismatch: expected ${projectId}, got ${parsed.project_id}`;
        this.bridge.markSaveError(projectId);
        this.emitUpdate(projectId);
        return;
      }
      state.inFlightOps.shift();
      const ackHash = parsed.ack_hash ?? parsed.state_hash;
      if (state.queuedOps.length === 0 && state.inFlightOps.length === 0) {
        this.bridge.ackSaved(ackHash, projectId);
      } else {
        this.bridge.markSaving(projectId);
      }
      this.emitUpdate(projectId);
      return;
    }

    if (isWsErrorResponse(parsed)) {
      state.lastError = `${parsed.error.code}: ${parsed.error.message}`;
      state.inFlightOps.shift();
      this.bridge.markSaveError(projectId);
      this.emitUpdate(projectId);
      return;
    }

    if (isWsPresenceMessage(parsed)) {
      if (parsed.project_id !== projectId) {
        return;
      }
      if (!Number.isFinite(parsed.x) || !Number.isFinite(parsed.y)) {
        return;
      }
      state.remotePresence.set(parsed.client_id, {
        project_id: parsed.project_id,
        client_id: parsed.client_id,
        user_id: parsed.user_id,
        x: parsed.x,
        y: parsed.y,
        selected_id: parsed.selected_id ?? null,
      });
      this.emitUpdate(projectId);
      return;
    }

    if (isWsPresenceLeaveMessage(parsed)) {
      if (parsed.project_id !== projectId) {
        return;
      }
      if (state.remotePresence.delete(parsed.client_id)) {
        this.emitUpdate(projectId);
      }
      return;
    }

    if (isOp(parsed)) {
      const statusBefore = this.bridge.projectSaveStatus(projectId);
      const wasClean =
        statusBefore === "Saved" &&
        state.queuedOps.length === 0 &&
        state.inFlightOps.length === 0;
      const envelope: ProjectEnvelope = {
        project_id: projectId,
        op: parsed,
      };
      const applied = this.bridge.applyProjectEnvelopeJson(JSON.stringify(envelope));
      if (applied) {
        if (wasClean) {
          const newHash = this.bridge.projectStateHash(projectId);
          if (newHash !== null) {
            this.bridge.ackSaved(newHash, projectId);
          }
        } else if (state.inFlightOps.length > 0 || state.queuedOps.length > 0) {
          this.bridge.markSaving(projectId);
        }
      }
      this.emitUpdate(projectId);
    }
  }

  private requeueInFlightOps(state: ProjectSyncState): void {
    if (state.inFlightOps.length === 0) {
      return;
    }
    const existingKeys = new Set(state.queuedOps.map((item) => item.key));
    const toPrepend: PendingOpEntry[] = [];
    for (const item of state.inFlightOps) {
      if (!existingKeys.has(item.key)) {
        toPrepend.push(item);
        existingKeys.add(item.key);
      }
    }
    state.queuedOps = [...toPrepend, ...state.queuedOps];
    state.inFlightOps = [];
  }

  private ensureProjectState(projectId: string): ProjectSyncState {
    const existing = this.projects.get(projectId);
    if (existing) {
      return existing;
    }
    const created: ProjectSyncState = {
      connectionState: "disconnected",
      socket: null,
      queuedOps: [],
      inFlightOps: [],
      remotePresence: new Map(),
      lastError: null,
      connectPromise: null,
    };
    this.projects.set(projectId, created);
    return created;
  }

  private emitUpdate(projectId: string): void {
    for (const listener of this.listeners) {
      listener(projectId);
    }
  }

  private async requestJson<T>(path: string, init?: RequestInit): Promise<T> {
    const headers = new Headers(init?.headers);
    headers.set("Authorization", `Bearer ${this.token}`);
    if (init?.body !== undefined && !headers.has("Content-Type")) {
      headers.set("Content-Type", "application/json");
    }

    const response = await this.fetchFn(`${this.baseUrl}${path}`, {
      ...init,
      headers,
    });

    if (!response.ok) {
      let detail = `HTTP ${response.status}`;
      try {
        const body = (await response.json()) as { error?: ApiErrorBody };
        if (body.error?.code) {
          detail = `${body.error.code}: ${body.error.message}`;
        }
      } catch {
        // Ignore non-JSON error bodies.
      }
      throw new Error(detail);
    }

    return (await response.json()) as T;
  }

  private toWsUrl(projectId: string): string {
    const wsBase = this.baseUrl.replace(/^http:\/\//i, "ws://").replace(/^https:\/\//i, "wss://");
    return `${wsBase}/ws/v1/projects/${encodeURIComponent(projectId)}?token=${encodeURIComponent(this.token)}`;
  }
}

function normalizeBaseUrl(raw: string): string {
  return raw.trim().replace(/\/+$/, "");
}

function assertValidProjectId(id: string): void {
  if (!PROJECT_ID_RE.test(id)) {
    throw new Error(`Invalid project id: ${id}`);
  }
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null;
}

function isWsAckResponse(value: unknown): value is WsAckResponse {
  return (
    isRecord(value) &&
    value.kind === "ack" &&
    typeof value.project_id === "string" &&
    typeof value.state_hash === "string"
  );
}

function isWsErrorResponse(value: unknown): value is WsErrorResponse {
  return (
    isRecord(value) &&
    isRecord(value.error) &&
    typeof value.error.code === "string" &&
    typeof value.error.message === "string"
  );
}

function isNodeId(value: unknown): value is NodeId {
  return (
    isRecord(value) &&
    typeof value.client === "number" &&
    typeof value.seq === "number"
  );
}

function isWsPresenceMessage(value: unknown): value is WsPresenceMessage {
  return (
    isRecord(value) &&
    value.kind === "presence" &&
    typeof value.project_id === "string" &&
    typeof value.client_id === "number" &&
    typeof value.user_id === "string" &&
    typeof value.x === "number" &&
    typeof value.y === "number" &&
    (value.selected_id === null || value.selected_id === undefined || isNodeId(value.selected_id))
  );
}

function isWsPresenceLeaveMessage(value: unknown): value is WsPresenceLeaveMessage {
  return (
    isRecord(value) &&
    value.kind === "presence_leave" &&
    typeof value.project_id === "string" &&
    typeof value.client_id === "number"
  );
}

function isOp(value: unknown): value is Op {
  return (
    isRecord(value) &&
    isRecord(value.id) &&
    typeof value.id.clock === "number" &&
    typeof value.id.client === "number" &&
    isRecord(value.payload)
  );
}
