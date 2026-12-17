import { CanvasBridge } from "../bridge/engine";
import type { Camera, NodeId, ProjectSummary, SaveStatus, VisibleNode } from "../bridge/protocol";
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

export function mountCanvasApp(bridge: CanvasBridge, dom: WorkbenchDom): void {
  const ctx = dom.canvas.getContext("2d");
  if (!ctx) {
    throw new Error("Canvas2D context unavailable");
  }

  const cameras = new Map<string, Camera>();
  const selectedIds = new Map<string, NodeId | null>();
  const zCounters = new Map<string, number>();

  let nextProjectNum = 2;
  let isPanning = false;
  let didDrag = false;
  let lastX = 0;
  let lastY = 0;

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
    const selectedId = selectedIds.get(pid) ?? null;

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
    if (dom.projectSelectEl.value) {
      bridge.selectProject(dom.projectSelectEl.value);
      redraw();
    }
  });

  dom.newProjectButton.addEventListener("click", () => {
    const num = nextProjectNum++;
    const snap = bridge.createProject(`proj-${num}`, `Project ${num}`);
    selectedIds.set(snap.activeProject.id, null);
    redraw();
  });

  dom.saveButton.addEventListener("click", () => {
    bridge.saveActiveProject();
    redraw();
  });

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

  dom.canvas.addEventListener("pointerdown", (e) => {
    isPanning = true;
    didDrag = false;
    lastX = e.clientX;
    lastY = e.clientY;
  });

  window.addEventListener("pointermove", (e) => {
    if (!isPanning) return;
    const dx = e.clientX - lastX;
    const dy = e.clientY - lastY;
    if (Math.abs(dx) > 2 || Math.abs(dy) > 2) {
      didDrag = true;
    }
    lastX = e.clientX;
    lastY = e.clientY;
    const pid = bridge.snapshot().activeProject.id;
    const camera = getCamera(pid);
    camera.panX -= dx / camera.zoom;
    camera.panY -= dy / camera.zoom;
    redraw();
  });

  window.addEventListener("pointerup", (e) => {
    if (!isPanning) return;
    isPanning = false;
    if (!didDrag && e.target === dom.canvas) {
      const rect = dom.canvas.getBoundingClientRect();
      const pid = bridge.snapshot().activeProject.id;
      const camera = getCamera(pid);
      const hit = bridge.hitTestScreen(camera, e.clientX - rect.left, e.clientY - rect.top);
      selectedIds.set(pid, hit);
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
