import { CanvasBridge } from "../bridge/engine";
import type { Camera, NodeId, ProjectSummary, SaveStatus, VisibleNode } from "../bridge/protocol";
import { CollabSyncClient } from "../bridge/sync";
import { renderScene } from "../renderer/canvas2d";

export interface WorkbenchDom {
  canvas: HTMLCanvasElement;
  statusEl: HTMLElement;
  saveStatusEl: HTMLElement;
  zoomEl: HTMLElement;
  layersEl: HTMLElement;
  inspectorEl: HTMLElement;
  projectSelectEl: HTMLSelectElement;
  newProjectButton: HTMLButtonElement;
  saveButton: HTMLButtonElement;
  rectButton: HTMLButtonElement;
  ellipseButton: HTMLButtonElement;
}

export interface MountCanvasOptions {
  sync?: CollabSyncClient;
}

export function mountCanvasApp(
  bridge: CanvasBridge,
  dom: WorkbenchDom,
  options?: MountCanvasOptions,
): void {
  const ctx = dom.canvas.getContext("2d");
  if (!ctx) {
    throw new Error("Canvas2D context unavailable");
  }

  const params = new URLSearchParams(window.location.search);
  const queryServer = params.get("server")?.trim() ?? "";
  const queryToken = params.get("token")?.trim() ?? "";
  const queryProject = params.get("project")?.trim() || undefined;
  const sync =
    options?.sync ??
    (queryServer.length > 0 && queryToken.length > 0
      ? new CollabSyncClient(bridge, { baseUrl: queryServer, token: queryToken })
      : null);

  const cameras = new Map<string, Camera>();
  const selectedIds = new Map<string, NodeId | null>();
  const zCounters = new Map<string, number>();

  type DragState =
    | { mode: "idle" }
    | { mode: "panning"; lastClientX: number; lastClientY: number }
    | {
        mode: "moving" | "resizing";
        nodeId: NodeId;
        startWorldX: number;
        startWorldY: number;
        origX: number;
        origY: number;
        origW: number;
        origH: number;
        lastX: number;
        lastY: number;
        lastW: number;
        lastH: number;
      };

  let nextProjectNum = 2;
  let drag: DragState = { mode: "idle" };

  const getCamera = (pid: string): Camera => {
    const existing = cameras.get(pid);
    if (existing) return existing;
    const initial: Camera = { panX: -80, panY: -80, zoom: 1 };
    cameras.set(pid, initial);
    return initial;
  };

  const nextZ = (pid: string): number => {
    const cur = zCounters.get(pid) ?? 1;
    zCounters.set(pid, cur + 1);
    return cur;
  };

  const resize = (): void => {
    const rect = dom.canvas.getBoundingClientRect();
    const dpr = window.devicePixelRatio || 1;
    dom.canvas.width = Math.max(1, Math.floor(rect.width * dpr));
    dom.canvas.height = Math.max(1, Math.floor(rect.height * dpr));
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    redraw();
  };

  const redraw = (): void => {
    const rect = dom.canvas.getBoundingClientRect();
    const snap = bridge.snapshot();
    const pid = snap.activeProject.id;
    const camera = getCamera(pid);
    const rawSelectedId = selectedIds.get(pid) ?? null;
    const selectedId =
      rawSelectedId &&
      snap.nodes.some(
        (n) => n.id.client === rawSelectedId.client && n.id.seq === rawSelectedId.seq,
      )
        ? rawSelectedId
        : null;
    if (rawSelectedId !== null && selectedId === null) {
      selectedIds.set(pid, null);
    }

    renderScene(ctx, rect.width, rect.height, camera, snap.nodes, selectedId);
    renderProjectSelector(dom.projectSelectEl, snap.projects, pid);
    renderSaveBadge(dom.saveStatusEl, snap.activeProject.save_status);
    dom.zoomEl.textContent = `${Math.round(camera.zoom * 100)}%`;
    dom.statusEl.textContent = `nodes: ${snap.nodes.length} | hash: ${snap.stateHash}`;

    renderLayers(dom.layersEl, snap.nodes, selectedId, (nodeId) => {
      selectedIds.set(pid, nodeId);
      redraw();
    });
    renderInspector(dom.inspectorEl, snap.nodes, selectedId);
  };

  dom.projectSelectEl.addEventListener("change", () => {
    const selectedId = dom.projectSelectEl.value;
    if (selectedId) {
      bridge.selectProject(selectedId);
      redraw();
      if (sync) {
        void sync.loadProject(selectedId).catch(() => {
          bridge.markSaveError(selectedId);
          redraw();
        });
      }
    }
  });

  dom.newProjectButton.addEventListener("click", () => {
    const num = nextProjectNum++;
    const id = `proj-${num}`;
    const name = `Project ${num}`;
    const snap = bridge.createProject(id, name);
    selectedIds.set(snap.activeProject.id, null);
    redraw();
    if (sync) {
      void sync.createProject(id, name).catch(() => {
        bridge.markSaveError(id);
        redraw();
      });
    }
  });

  dom.saveButton.addEventListener("click", () => {
    bridge.saveActiveProject();
    redraw();
  });

  if (sync) {
    sync.onUpdate(() => redraw());
    void sync.bootstrap(queryProject).catch(() => {
      bridge.markSaveError();
      redraw();
    });
  }

  dom.rectButton.addEventListener("click", () => {
    const snapBefore = bridge.snapshot();
    const pid = snapBefore.activeProject.id;
    const z = nextZ(pid);
    const { snapshot } = bridge.dispatch({
      CreateNode: {
        kind: "Rectangle",
        x: z * 28,
        y: z * 24,
        width: 140,
        height: 90,
        z_index: z,
      },
    });
    const newest = snapshot.nodes[snapshot.nodes.length - 1];
    selectedIds.set(pid, newest ? newest.id : null);
    redraw();
  });

  dom.ellipseButton.addEventListener("click", () => {
    const snapBefore = bridge.snapshot();
    const pid = snapBefore.activeProject.id;
    const z = nextZ(pid);
    const { snapshot } = bridge.dispatch({
      CreateNode: {
        kind: "Ellipse",
        x: z * 32,
        y: z * 18,
        width: 110,
        height: 110,
        z_index: z,
      },
    });
    const newest = snapshot.nodes[snapshot.nodes.length - 1];
    selectedIds.set(pid, newest ? newest.id : null);
    redraw();
  });

  const finishDrag = (): void => {
    if (drag.mode === "moving" || drag.mode === "resizing") {
      bridge.commitTransaction();
    }
    drag = { mode: "idle" };
  };

  dom.canvas.addEventListener("pointerdown", (e) => {
    finishDrag();
    const rect = dom.canvas.getBoundingClientRect();
    const sx = e.clientX - rect.left;
    const sy = e.clientY - rect.top;
    const snap = bridge.snapshot();
    const pid = snap.activeProject.id;
    const camera = getCamera(pid);
    const world = bridge.screenToWorld(camera, sx, sy);

    const curSelectedId = selectedIds.get(pid) ?? null;
    const selectedNode = curSelectedId
      ? snap.nodes.find(
          (n) => n.id.client === curSelectedId.client && n.id.seq === curSelectedId.seq,
        )
      : undefined;

    if (selectedNode) {
      const handleRadius = 8 / camera.zoom;
      const hx = selectedNode.bounds.x + selectedNode.bounds.width;
      const hy = selectedNode.bounds.y + selectedNode.bounds.height;
      if (Math.abs(world.x - hx) <= handleRadius && Math.abs(world.y - hy) <= handleRadius) {
        bridge.beginTransaction();
        drag = {
          mode: "resizing",
          nodeId: selectedNode.id,
          startWorldX: world.x,
          startWorldY: world.y,
          origX: selectedNode.bounds.x,
          origY: selectedNode.bounds.y,
          origW: selectedNode.bounds.width,
          origH: selectedNode.bounds.height,
          lastX: selectedNode.bounds.x,
          lastY: selectedNode.bounds.y,
          lastW: selectedNode.bounds.width,
          lastH: selectedNode.bounds.height,
        };
        return;
      }
    }

    const hitId = bridge.hitTestScreen(camera, sx, sy);
    const hitNode = hitId
      ? snap.nodes.find((n) => n.id.client === hitId.client && n.id.seq === hitId.seq)
      : undefined;

    if (hitNode) {
      selectedIds.set(pid, hitNode.id);
      bridge.beginTransaction();
      drag = {
        mode: "moving",
        nodeId: hitNode.id,
        startWorldX: world.x,
        startWorldY: world.y,
        origX: hitNode.bounds.x,
        origY: hitNode.bounds.y,
        origW: hitNode.bounds.width,
        origH: hitNode.bounds.height,
        lastX: hitNode.bounds.x,
        lastY: hitNode.bounds.y,
        lastW: hitNode.bounds.width,
        lastH: hitNode.bounds.height,
      };
      redraw();
      return;
    }

    selectedIds.set(pid, null);
    drag = { mode: "panning", lastClientX: e.clientX, lastClientY: e.clientY };
    redraw();
  });

  window.addEventListener("pointermove", (e) => {
    if (drag.mode === "idle") return;
    const pid = bridge.snapshot().activeProject.id;
    const camera = getCamera(pid);

    if (drag.mode === "panning") {
      const dx = e.clientX - drag.lastClientX;
      const dy = e.clientY - drag.lastClientY;
      drag.lastClientX = e.clientX;
      drag.lastClientY = e.clientY;
      camera.panX -= dx / camera.zoom;
      camera.panY -= dy / camera.zoom;
      redraw();
      return;
    }

    const rect = dom.canvas.getBoundingClientRect();
    const world = bridge.screenToWorld(camera, e.clientX - rect.left, e.clientY - rect.top);
    const dwx = world.x - drag.startWorldX;
    const dwy = world.y - drag.startWorldY;

    if (drag.mode === "moving") {
      const nextX = Math.round(drag.origX + dwx);
      const nextY = Math.round(drag.origY + dwy);
      if (nextX !== drag.lastX || nextY !== drag.lastY) {
        drag.lastX = nextX;
        drag.lastY = nextY;
        bridge.dispatch({
          MoveNode: {
            id: drag.nodeId,
            x: nextX,
            y: nextY,
          },
        });
        redraw();
      }
    } else if (drag.mode === "resizing") {
      const nextW = Math.max(8, Math.round(drag.origW + dwx));
      const nextH = Math.max(8, Math.round(drag.origH + dwy));
      if (nextW !== drag.lastW || nextH !== drag.lastH) {
        drag.lastW = nextW;
        drag.lastH = nextH;
        bridge.dispatch({
          ResizeNode: {
            id: drag.nodeId,
            width: nextW,
            height: nextH,
          },
        });
        redraw();
      }
    }
  });

  window.addEventListener("pointerup", finishDrag);
  window.addEventListener("pointercancel", finishDrag);

  window.addEventListener("keydown", (e) => {
    if (e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement) {
      return;
    }
    if (!(e.metaKey || e.ctrlKey) || e.altKey) {
      return;
    }
    const key = e.key.toLowerCase();
    if (key === "z") {
      e.preventDefault();
      finishDrag();
      if (e.shiftKey) {
        bridge.redo();
      } else {
        bridge.undo();
      }
      redraw();
    } else if (key === "y" && e.ctrlKey && !e.metaKey) {
      e.preventDefault();
      finishDrag();
      bridge.redo();
      redraw();
    }
  });

  dom.canvas.addEventListener(
    "wheel",
    (e) => {
      e.preventDefault();
      const pid = bridge.snapshot().activeProject.id;
      const camera = getCamera(pid);
      const factor = e.deltaY < 0 ? 1.08 : 0.92;
      camera.zoom = Math.min(64, Math.max(0.02, camera.zoom * factor));
      redraw();
    },
    { passive: false },
  );

  window.addEventListener("resize", resize);
  resize();
}

function renderProjectSelector(
  selectEl: HTMLSelectElement,
  projects: readonly ProjectSummary[],
  activeId: string,
): void {
  selectEl.replaceChildren();
  for (const proj of projects) {
    const opt = document.createElement("option");
    opt.value = proj.id;
    const dirtyMarker = proj.save_status === "Saved" ? "" : " *";
    opt.textContent = `${proj.name}${dirtyMarker}`;
    opt.selected = proj.id === activeId;
    selectEl.append(opt);
  }
}

function renderSaveBadge(badgeEl: HTMLElement, status: SaveStatus): void {
  badgeEl.textContent = status;
  badgeEl.className = "status-badge";
  if (status === "Saved") {
    badgeEl.classList.add("status-saved");
  } else if (status === "UnsavedChanges") {
    badgeEl.classList.add("status-unsaved");
  } else if (status === "Saving") {
    badgeEl.classList.add("status-saving");
  } else {
    badgeEl.classList.add("status-error");
  }
}

function renderLayers(
  listEl: HTMLElement,
  nodes: readonly VisibleNode[],
  selectedId: NodeId | null,
  onSelect: (id: NodeId) => void,
): void {
  listEl.replaceChildren();
  for (let i = nodes.length - 1; i >= 0; i--) {
    const node = nodes[i];
    if (!node) continue;
    const li = document.createElement("li");
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "layer-item";
    const isSelected =
      selectedId !== null &&
      selectedId.client === node.id.client &&
      selectedId.seq === node.id.seq;
    if (isSelected) {
      btn.classList.add("is-selected");
    }

    const nameSpan = document.createElement("span");
    nameSpan.textContent = `${node.kind} #${node.id.seq}`;
    const zSpan = document.createElement("span");
    zSpan.className = "inspector-label";
    zSpan.textContent = `z${node.z_index}`;

    btn.append(nameSpan, zSpan);
    btn.addEventListener("click", () => onSelect(node.id));
    li.append(btn);
    listEl.append(li);
  }
}

function renderInspector(
  container: HTMLElement,
  nodes: readonly VisibleNode[],
  selectedId: NodeId | null,
): void {
  container.replaceChildren();
  const target = selectedId
    ? nodes.find((n) => n.id.client === selectedId.client && n.id.seq === selectedId.seq)
    : undefined;

  if (!target) {
    const empty = document.createElement("span");
    empty.className = "muted-empty";
    empty.textContent = "Select a layer";
    container.append(empty);
    return;
  }

  const grid = document.createElement("div");
  grid.className = "inspector-grid";
  const fields: [string, string][] = [
    ["X", `${Math.round(target.bounds.x)}`],
    ["Y", `${Math.round(target.bounds.y)}`],
    ["W", `${Math.round(target.bounds.width)}`],
    ["H", `${Math.round(target.bounds.height)}`],
  ];

  for (const [label, val] of fields) {
    const cell = document.createElement("div");
    cell.className = "inspector-field";
    const l = document.createElement("span");
    l.className = "inspector-label";
    l.textContent = label;
    const v = document.createElement("span");
    v.textContent = val;
    cell.append(l, v);
    grid.append(cell);
  }

  const kindBadge = document.createElement("div");
  kindBadge.className = "mono-pill";
  kindBadge.textContent = `${target.kind} (${target.id.client}:${target.id.seq})`;

  container.append(kindBadge, grid);
}
