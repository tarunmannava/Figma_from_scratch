import { CanvasBridge } from "../bridge/engine";
import {
  loadShellState,
  loadWorkspaceSnapshot,
  saveShellState,
  saveWorkspaceSnapshot,
} from "../bridge/persist";
import type { Camera, NodeId, ProjectSummary, SaveStatus, VisibleNode } from "../bridge/protocol";
import { CollabSyncClient } from "../bridge/sync";
import { renderScene, type CollaboratorCursor } from "../renderer/canvas2d";

export interface WorkbenchDom {
  canvas: HTMLCanvasElement;
  statusEl: HTMLElement;
  saveStatusEl: HTMLElement;
  zoomEl: HTMLElement;
  layersEl: HTMLElement;
  inspectorEl: HTMLElement;
  projectSelectEl?: HTMLSelectElement;
  newProjectButton?: HTMLButtonElement;
  saveButton: HTMLButtonElement;
  rectButton: HTMLButtonElement;
  ellipseButton: HTMLButtonElement;
  undoButton: HTMLButtonElement;
  redoButton: HTMLButtonElement;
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
  let sync: CollabSyncClient | null =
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
  const lookup = (id: string): HTMLElement | null =>
    typeof document.getElementById === "function" ? document.getElementById(id) : null;
  const hubEl = lookup("projects-hub");
  const editorEl = lookup("editor-workbench");
  const projectsListEl = lookup("projects-list");
  const projectTabsEl = lookup("project-tabs");
  const hubCreateButton = lookup("btn-hub-create");
  const hubOpenButton = lookup("btn-open-project");
  const backHubButton = lookup("btn-back-hub");
  const frameButton = lookup("btn-frame");
  const editorNewProjectButton = lookup("btn-new-project");
  const collabUrlInput = lookup("collab-server-url");
  const collabTokenInput = lookup("collab-token");
  const collabConnectButton = lookup("btn-collab-connect");
  const collabStatusEl = lookup("collab-status");
  const remoteCursorReadout = lookup("remote-cursors");
  const insertButton = lookup("btn-insert");
  const insertMenu = lookup("insert-menu");
  const collabButton = lookup("btn-collab");
  const collabMenu = lookup("collab-menu");
  const hasHub = hubEl instanceof HTMLElement && editorEl instanceof HTMLElement;
  let view: "hub" | "editor" = hasHub ? "hub" : "editor";
  let openTabs: string[] = [bridge.snapshot().activeProject.id];
  let persistEnabled = !hasHub;
  const queryView = params.get("view")?.trim() ?? "";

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

    const remoteCursors: CollaboratorCursor[] = sync
      ? sync.getRemotePresence(pid).map((cursor) => ({
          client_id: cursor.client_id,
          user_id: cursor.user_id,
          x: cursor.x,
          y: cursor.y,
          selected_id: cursor.selected_id,
        }))
      : [];
    renderScene(ctx, rect.width, rect.height, camera, snap.nodes, selectedId, remoteCursors);
    if (remoteCursorReadout instanceof HTMLElement) {
      if (remoteCursors.length === 0) {
        remoteCursorReadout.hidden = true;
        remoteCursorReadout.textContent = "";
      } else {
        remoteCursorReadout.hidden = false;
        remoteCursorReadout.textContent = remoteCursors.map((cursor) => cursor.user_id).join(", ");
      }
    }
    if (collabStatusEl instanceof HTMLElement) {
      collabStatusEl.textContent = sync ? sync.getConnectionState(pid) : "offline";
    }
    if (dom.projectSelectEl) {
      renderProjectSelector(dom.projectSelectEl, snap.projects, pid);
    }
    renderSaveBadge(dom.saveStatusEl, snap.activeProject.save_status);
    dom.zoomEl.textContent = `${Math.round(camera.zoom * 100)}%`;
    dom.statusEl.textContent = `nodes: ${snap.nodes.length} | hash: ${snap.stateHash}`;

    renderLayers(dom.layersEl, snap.nodes, selectedId, (nodeId) => {
      selectedIds.set(pid, nodeId);
      redraw();
    });
    renderInspector(dom.inspectorEl, snap.nodes, selectedId);
    renderHubAndTabs(snap.projects, pid);
    dom.undoButton.disabled = bridge.undoDepth() === 0;
    dom.redoButton.disabled = bridge.redoDepth() === 0;
    persistSoon();
  };

  const applyUndo = (): void => {
    finishDrag();
    bridge.undo();
    redraw();
  };

  const applyRedo = (): void => {
    finishDrag();
    bridge.redo();
    redraw();
  };

  const persistSoon = (): void => {
    if (!hasHub || !persistEnabled) {
      return;
    }
    void saveWorkspaceSnapshot(bridge.exportWorkspaceJson()).catch(() => undefined);
    void saveShellState({
      view,
      openTabs,
      activeId: bridge.snapshot().activeProject.id,
    }).catch(() => undefined);
  };

  const applyView = (): void => {
    if (!(hubEl instanceof HTMLElement) || !(editorEl instanceof HTMLElement)) {
      return;
    }
    const showHub = view === "hub";
    hubEl.hidden = !showHub;
    editorEl.hidden = showHub;
    if (!showHub) {
      resize();
    }
  };

  const openProject = (projectId: string): void => {
    bridge.selectProject(projectId);
    openTabs = [projectId];
    view = "editor";
    applyView();
    redraw();
    if (sync) {
      const name =
        bridge.snapshot().projects.find((project) => project.id === projectId)?.name ?? projectId;
      void sync.loadProject(projectId).catch(() => {
        void sync?.createProject(projectId, name).catch(() => {
          bridge.markSaveError(projectId);
          redraw();
        });
      });
    }
  };

  const showHub = (): void => {
    view = "hub";
    applyView();
    redraw();
  };

  function renderHubAndTabs(projects: readonly ProjectSummary[], activeId: string): void {
    if (projectsListEl instanceof HTMLElement) {
      projectsListEl.replaceChildren();
      for (const proj of projects) {
        const card = document.createElement("article");
        card.className = "project-card";
        card.dataset.projectId = proj.id;

        const title = document.createElement("div");
        title.className = "project-card-title";
        title.textContent = proj.name;

        const meta = document.createElement("div");
        meta.className = "project-card-meta";
        const badge = document.createElement("span");
        renderSaveBadge(badge, proj.save_status);
        const count = document.createElement("span");
        count.className = "mono-pill";
        count.textContent = `${proj.node_count} nodes`;
        meta.append(badge, count);

        const actions = document.createElement("div");
        actions.className = "project-card-actions";
        const openBtn = document.createElement("button");
        openBtn.type = "button";
        openBtn.className = "tool-btn btn-open-project";
        openBtn.textContent = "Open";
        openBtn.addEventListener("click", () => openProject(proj.id));
        const deleteBtn = document.createElement("button");
        deleteBtn.type = "button";
        deleteBtn.className = "tool-btn btn-delete-project";
        deleteBtn.textContent = "Delete";
        deleteBtn.addEventListener("click", () => {
          bridge.deleteProject(proj.id);
          openTabs = openTabs.filter((id) => id !== proj.id);
          if (openTabs.length === 0) {
            openTabs = [bridge.snapshot().activeProject.id];
          }
          redraw();
        });
        actions.append(openBtn, deleteBtn);
        card.append(title, meta, actions);
        projectsListEl.append(card);
      }
    }

    if (projectTabsEl instanceof HTMLElement) {
      projectTabsEl.replaceChildren();
      const proj = projects.find((p) => p.id === activeId);
      if (proj) {
        const label = document.createElement("span");
        label.className = "project-tab is-active";
        label.dataset.projectId = proj.id;
        const dirtyMarker = proj.save_status === "Saved" ? "" : " *";
        label.textContent = `${proj.name}${dirtyMarker}`;
        projectTabsEl.append(label);
      }
    }
  }

  if (dom.projectSelectEl) {
    dom.projectSelectEl.addEventListener("change", () => {
      const selectedId = dom.projectSelectEl?.value ?? "";
      if (selectedId) {
        bridge.selectProject(selectedId);
        redraw();
        if (sync) {
          const name =
            bridge.snapshot().projects.find((project) => project.id === selectedId)?.name ??
            selectedId;
          void sync.loadProject(selectedId).catch(() => {
            void sync?.createProject(selectedId, name).catch(() => {
              bridge.markSaveError(selectedId);
              redraw();
            });
          });
        }
      }
    });
  }

  const closeMenus = (): void => {
    if (insertMenu instanceof HTMLElement) {
      insertMenu.hidden = true;
    }
    if (collabMenu instanceof HTMLElement) {
      collabMenu.hidden = true;
    }
    if (insertButton instanceof HTMLButtonElement) {
      insertButton.setAttribute("aria-expanded", "false");
    }
    if (collabButton instanceof HTMLButtonElement) {
      collabButton.setAttribute("aria-expanded", "false");
    }
  };

  const bindMenu = (trigger: HTMLElement | null, panel: HTMLElement | null): void => {
    if (!(trigger instanceof HTMLButtonElement) || !(panel instanceof HTMLElement)) {
      return;
    }
    trigger.addEventListener("click", (event) => {
      event.stopPropagation();
      const willOpen = panel.hidden;
      closeMenus();
      panel.hidden = !willOpen;
      trigger.setAttribute("aria-expanded", willOpen ? "true" : "false");
    });
    panel.addEventListener("click", (event) => {
      event.stopPropagation();
    });
  };

  bindMenu(insertButton, insertMenu);
  bindMenu(collabButton, collabMenu);
  if (typeof document.addEventListener === "function") {
    document.addEventListener("click", () => {
      closeMenus();
    });
  }

  const createAndOpenProject = (): void => {
    const num = nextProjectNum++;
    const id = `proj-${num}`;
    const name = `Project ${num}`;
    bridge.createProject(id, name);
    selectedIds.set(id, null);
    openProject(id);
    if (sync) {
      void sync.createProject(id, name).catch(() => {
        bridge.markSaveError(id);
        redraw();
      });
    }
  };

  if (dom.newProjectButton) {
    dom.newProjectButton.addEventListener("click", () => {
      createAndOpenProject();
    });
  }
  if (editorNewProjectButton instanceof HTMLButtonElement && editorNewProjectButton !== dom.newProjectButton) {
    editorNewProjectButton.addEventListener("click", () => {
      createAndOpenProject();
    });
  }

  dom.saveButton.addEventListener("click", () => {
    bridge.saveActiveProject();
    redraw();
  });

  const attachSync = (client: CollabSyncClient, preferredProjectId?: string): void => {
    client.onUpdate(() => redraw());
    void client.bootstrap(preferredProjectId).catch(() => {
      if (collabStatusEl instanceof HTMLElement) {
        collabStatusEl.textContent = "error";
      }
      redraw();
    });
  };

  if (sync) {
    attachSync(sync, queryProject);
  }

  if (collabConnectButton instanceof HTMLButtonElement) {
    collabConnectButton.addEventListener("click", () => {
      const url =
        collabUrlInput instanceof HTMLInputElement ? collabUrlInput.value.trim() : "";
      const token =
        collabTokenInput instanceof HTMLInputElement ? collabTokenInput.value.trim() : "";
      if (url.length === 0 || token.length === 0) {
        if (collabStatusEl instanceof HTMLElement) {
          collabStatusEl.textContent = "need url+token";
        }
        return;
      }
      try {
        const parsed = new URL(url);
        if (parsed.protocol !== "http:" && parsed.protocol !== "https:") {
          throw new Error("bad protocol");
        }
      } catch {
        if (collabStatusEl instanceof HTMLElement) {
          collabStatusEl.textContent = "need url+token";
        }
        return;
      }
      try {
        sync?.dispose();
        sync = new CollabSyncClient(bridge, { baseUrl: url, token });
        attachSync(sync, bridge.snapshot().activeProject.id);
        redraw();
      } catch {
        if (collabStatusEl instanceof HTMLElement) {
          collabStatusEl.textContent = "error";
        }
      }
    });
  }

  dom.rectButton.addEventListener("click", () => {
    closeMenus();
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
    closeMenus();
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

  if (frameButton instanceof HTMLButtonElement) {
    frameButton.addEventListener("click", () => {
      closeMenus();
      const snapBefore = bridge.snapshot();
      const pid = snapBefore.activeProject.id;
      const selectedId = selectedIds.get(pid) ?? null;
      const selectedNode = selectedId
        ? snapBefore.nodes.find(
            (n) => n.id.client === selectedId.client && n.id.seq === selectedId.seq,
          )
        : undefined;
      const z = nextZ(pid);
      bridge.beginTransaction();
      const { snapshot } = bridge.dispatch({
        CreateNode: {
          kind: "Frame",
          x: z * 20,
          y: z * 16,
          width: 220,
          height: 160,
          z_index: z,
        },
      });
      const frame = [...snapshot.nodes].reverse().find((n) => n.kind === "Frame");
      if (frame && selectedNode && (selectedNode.id.client !== frame.id.client || selectedNode.id.seq !== frame.id.seq)) {
        const order = typeof selectedNode.order === "string" && selectedNode.order.length > 0 ? selectedNode.order : "V";
        bridge.dispatch({
          ReparentNode: {
            id: selectedNode.id,
            parent: frame.id,
            order,
          },
        });
      }
      bridge.commitTransaction();
      selectedIds.set(pid, frame ? frame.id : null);
      redraw();
    });
  }

  const finishDrag = (): void => {
    if (drag.mode === "moving" || drag.mode === "resizing") {
      bridge.commitTransaction();
    }
    drag = { mode: "idle" };
  };

  dom.undoButton.addEventListener("click", () => {
    applyUndo();
  });
  dom.redoButton.addEventListener("click", () => {
    applyRedo();
  });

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

  dom.canvas.addEventListener("pointermove", (e) => {
    if (!sync) {
      return;
    }
    const rect = dom.canvas.getBoundingClientRect();
    const pid = bridge.snapshot().activeProject.id;
    const camera = getCamera(pid);
    const world = bridge.screenToWorld(camera, e.clientX - rect.left, e.clientY - rect.top);
    sync.sendPresence(pid, {
      x: world.x,
      y: world.y,
      selectedId: selectedIds.get(pid) ?? null,
    });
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
      if (e.shiftKey) {
        applyRedo();
      } else {
        applyUndo();
      }
    } else if (key === "y" && e.ctrlKey && !e.metaKey) {
      e.preventDefault();
      applyRedo();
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

  if (hubCreateButton instanceof HTMLButtonElement) {
    hubCreateButton.addEventListener("click", () => {
      const num = nextProjectNum++;
      const id = `proj-${num}`;
      const name = `Project ${num}`;
      const snap = bridge.createProject(id, name);
      selectedIds.set(snap.activeProject.id, null);
      if (!openTabs.includes(snap.activeProject.id)) {
        openTabs = [...openTabs, snap.activeProject.id];
      }
      redraw();
      if (sync) {
        void sync.createProject(id, name).catch(() => {
          bridge.markSaveError(id);
          redraw();
        });
      }
    });
  }

  if (hubOpenButton instanceof HTMLButtonElement) {
    hubOpenButton.addEventListener("click", () => {
      const active = bridge.snapshot().activeProject.id;
      openProject(openTabs[0] ?? active);
    });
  }

  if (backHubButton instanceof HTMLButtonElement) {
    backHubButton.addEventListener("click", () => {
      showHub();
    });
  }

  window.addEventListener("resize", resize);
  applyView();
  resize();

  if (hasHub) {
    void (async () => {
      try {
        const snapshotJson = await loadWorkspaceSnapshot();
        if (snapshotJson) {
          bridge.restoreWorkspaceJson(snapshotJson);
        }
        const shell = await loadShellState();
        const restoredIds = bridge.snapshot().projects.map((p) => p.id);
        for (const id of restoredIds) {
          const match = /^proj-(\d+)$/.exec(id);
          if (match?.[1]) {
            nextProjectNum = Math.max(nextProjectNum, Number.parseInt(match[1], 10) + 1);
          }
        }
        if (shell) {
          openTabs = shell.openTabs.filter((id) =>
            bridge.snapshot().projects.some((p) => p.id === id),
          );
          if (openTabs.length === 0) {
            openTabs = [bridge.snapshot().activeProject.id];
          }
          if (shell.activeId) {
            bridge.selectProject(shell.activeId);
          }
          view = queryView === "editor" ? "editor" : shell.view;
        } else if (queryView === "editor") {
          view = "editor";
        }
        persistEnabled = true;
        applyView();
        redraw();
      } catch {
        persistEnabled = true;
        applyView();
        redraw();
      }
    })();
  }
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

function nodeKey(id: NodeId): string {
  return `${id.client}:${id.seq}`;
}

function layerDepth(node: VisibleNode, byId: Map<string, VisibleNode>): number {
  let depth = 0;
  let parent = node.parent;
  const seen = new Set<string>();
  while (parent) {
    const key = nodeKey(parent);
    if (seen.has(key)) {
      break;
    }
    seen.add(key);
    const parentNode = byId.get(key);
    if (!parentNode) {
      break;
    }
    depth += 1;
    parent = parentNode.parent;
  }
  return depth;
}

function layerLabel(node: VisibleNode, nodes: readonly VisibleNode[]): string {
  const sameKind = nodes.filter((other) => other.kind === node.kind).length;
  if (sameKind <= 1) {
    return node.kind;
  }
  return `${node.kind} ${node.id.seq}`;
}

function renderLayers(
  listEl: HTMLElement,
  nodes: readonly VisibleNode[],
  selectedId: NodeId | null,
  onSelect: (id: NodeId) => void,
): void {
  listEl.replaceChildren();
  const byId = new Map<string, VisibleNode>();
  for (const node of nodes) {
    byId.set(nodeKey(node.id), node);
  }
  for (const node of nodes) {
    const li = document.createElement("li");
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "layer-item";
    const depth = layerDepth(node, byId);
    if (btn.dataset) {
      btn.dataset.depth = String(depth);
    }
    if (btn.style) {
      btn.style.paddingLeft = `${8 + depth * 12}px`;
    }
    const isSelected =
      selectedId !== null &&
      selectedId.client === node.id.client &&
      selectedId.seq === node.id.seq;
    if (isSelected) {
      btn.classList.add("is-selected");
    }

    const mark = document.createElement("span");
    mark.className = `layer-mark layer-mark-${node.kind}`;
    if (typeof mark.setAttribute === "function") {
      mark.setAttribute("aria-hidden", "true");
    }
    const nameSpan = document.createElement("span");
    nameSpan.className = "layer-name";
    nameSpan.textContent = layerLabel(node, nodes);

    btn.append(mark, nameSpan);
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
