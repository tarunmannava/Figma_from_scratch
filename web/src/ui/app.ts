import { CanvasBridge } from "../bridge/engine";
import {
  loadShellState,
  loadWorkspaceSnapshot,
  saveShellState,
  saveWorkspaceSnapshot,
} from "../bridge/persist";
import type { Camera, Command, NodeId, ProjectSummary, SaveStatus, VisibleNode } from "../bridge/protocol";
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
  const normalizeCollabUrl = (raw: string): string => raw.trim().replace(/\/+$/, "");
  let syncUrl = normalizeCollabUrl(queryServer);
  let syncToken = queryToken;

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
        /** Descendants co-moved with a dragged frame (T029). */
        subtree?: { id: NodeId; origX: number; origY: number }[];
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
  const textButton = lookup("btn-text");
  const zoomFitButton = lookup("btn-zoom-fit");
  const zoom100Button = lookup("btn-zoom-100");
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
    const dpr = window.devicePixelRatio || 1;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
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

    renderLayers(
      dom.layersEl,
      snap.nodes,
      selectedId,
      (nodeId) => {
        selectedIds.set(pid, nodeId);
        redraw();
      },
      (childId, parentId) => {
        const child = snap.nodes.find((n) => n.id.client === childId.client && n.id.seq === childId.seq);
        const order = child && child.order.length > 0 ? child.order : "V";
        try {
          bridge.dispatch({ ReparentNode: { id: childId, parent: parentId, order } });
        } catch {
          /* rejected reparent stays unselected */
        }
        redraw();
      },
    );
    renderInspector(dom.inspectorEl, snap.nodes, selectedId, (command) => {
      try {
        bridge.dispatch(command);
        redraw();
      } catch {
        redraw();
      }
    });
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
      const normalizedUrl = normalizeCollabUrl(url);
      const activeSnap = bridge.snapshot().activeProject;
      if (sync && syncUrl === normalizedUrl && syncToken === token) {
        const connState = sync.getConnectionState(activeSnap.id);
        if (
          connState === "connected" ||
          connState === "connecting" ||
          activeSnap.save_status === "Saving"
        ) {
          return;
        }
      }
      try {
        sync?.dispose();
        sync = new CollabSyncClient(bridge, { baseUrl: normalizedUrl, token });
        syncUrl = normalizedUrl;
        syncToken = token;
        attachSync(sync, activeSnap.id);
        redraw();
      } catch {
        if (collabStatusEl instanceof HTMLElement) {
          collabStatusEl.textContent = "error";
        }
      }
    });
  }

  const insertNode = (
    kind: "Rectangle" | "Ellipse" | "Text",
    width: number,
    height: number,
    fallbackX: number,
    fallbackY: number,
  ): void => {
    closeMenus();
    const snapBefore = bridge.snapshot();
    const pid = snapBefore.activeProject.id;
    const selectedId = selectedIds.get(pid) ?? null;
    const host = hostFrame(snapBefore.nodes, selectedId);
    const z = nextZ(pid);
    const placed = host
      ? placeInside(host, snapBefore.nodes, height)
      : { x: fallbackX, y: fallbackY };
    bridge.beginTransaction();
    const { snapshot } = bridge.dispatch({
      CreateNode: {
        kind,
        x: placed.x,
        y: placed.y,
        width,
        height,
        z_index: z,
      },
    });
    const beforeKeys = new Set(snapBefore.nodes.map((n) => `${n.id.client}:${n.id.seq}`));
    const newest = snapshot.nodes.find((n) => !beforeKeys.has(`${n.id.client}:${n.id.seq}`));
    if (newest && host) {
      const order = newest.order.length > 0 ? newest.order : "V";
      try {
        bridge.dispatch({
          ReparentNode: { id: newest.id, parent: host.id, order },
        });
      } catch {
        /* keep the node on the canvas if the host is no longer a frame */
      }
      if (kind === "Text") {
        bridge.dispatch({ SetFill: { id: newest.id, fill: "#111827" } });
      }
    }
    bridge.commitTransaction();
    selectedIds.set(pid, newest ? newest.id : null);
    redraw();
  };

  dom.rectButton.addEventListener("click", () => {
    const z = (zCounters.get(bridge.snapshot().activeProject.id) ?? 1);
    insertNode("Rectangle", 140, 90, z * 28, z * 24);
  });

  dom.ellipseButton.addEventListener("click", () => {
    const z = (zCounters.get(bridge.snapshot().activeProject.id) ?? 1);
    insertNode("Ellipse", 110, 110, z * 32, z * 18);
  });

  if (textButton instanceof HTMLButtonElement) {
    textButton.addEventListener("click", () => {
      const z = (zCounters.get(bridge.snapshot().activeProject.id) ?? 1);
      insertNode("Text", 180, 36, z * 28, z * 22);
    });
  }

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
      const host = selectedNode?.kind === "Frame" ? selectedNode : hostFrame(snapBefore.nodes, selectedId);
      const z = nextZ(pid);
      const placed = host
        ? placeInside(host, snapBefore.nodes, 220)
        : { x: z * 20, y: z * 16 };
      bridge.beginTransaction();
      const { snapshot } = bridge.dispatch({
        CreateNode: {
          kind: "Frame",
          x: placed.x,
          y: placed.y,
          width: host ? 320 : 1440,
          height: host ? 220 : 900,
          z_index: z,
        },
      });
      const beforeKeys = new Set(snapBefore.nodes.map((n) => `${n.id.client}:${n.id.seq}`));
      const frame = snapshot.nodes.find(
        (n) => n.kind === "Frame" && !beforeKeys.has(`${n.id.client}:${n.id.seq}`),
      );
      if (frame && host) {
        const order = frame.order.length > 0 ? frame.order : "V";
        try {
          bridge.dispatch({ ReparentNode: { id: frame.id, parent: host.id, order } });
        } catch {
          /* nested frame stays at the root if the host rejects it */
        }
      } else if (frame && selectedNode && (selectedNode.id.client !== frame.id.client || selectedNode.id.seq !== frame.id.seq)) {
        const order = typeof selectedNode.order === "string" && selectedNode.order.length > 0 ? selectedNode.order : "V";
        try {
          bridge.dispatch({
            ReparentNode: {
              id: selectedNode.id,
              parent: frame.id,
              order,
            },
          });
        } catch {
          /* selection stays where it was if wrap fails */
        }
      }
      bridge.commitTransaction();
      selectedIds.set(pid, frame ? frame.id : null);
      redraw();
    });
  }

  const reparentDropped = (nodeId: NodeId): void => {
    const snap = bridge.snapshot();
    const node = snap.nodes.find((n) => n.id.client === nodeId.client && n.id.seq === nodeId.seq);
    if (!node) {
      return;
    }
    const cx = node.bounds.x + node.bounds.width / 2;
    const cy = node.bounds.y + node.bounds.height / 2;
    let target: VisibleNode | undefined;
    for (const candidate of snap.nodes) {
      if (candidate.kind !== "Frame") {
        continue;
      }
      if (candidate.id.client === node.id.client && candidate.id.seq === node.id.seq) {
        continue;
      }
      if (isDescendant(snap.nodes, node.id, candidate.id)) {
        continue;
      }
      const b = candidate.bounds;
      if (cx >= b.x && cy >= b.y && cx <= b.x + b.width && cy <= b.y + b.height) {
        target = candidate;
      }
    }
    const nextParent = target ? target.id : null;
    const sameParent =
      (node.parent === null && nextParent === null) ||
      (node.parent !== null &&
        nextParent !== null &&
        node.parent.client === nextParent.client &&
        node.parent.seq === nextParent.seq);
    if (sameParent) {
      return;
    }
    const order = node.order.length > 0 ? node.order : "V";
    try {
      bridge.dispatch({ ReparentNode: { id: node.id, parent: nextParent, order } });
    } catch {
      /* drop stays at the previous parent if reparent is rejected */
    }
  };

  const finishDrag = (): void => {
    if (drag.mode === "moving") {
      reparentDropped(drag.nodeId);
    }
    if (drag.mode === "moving" || drag.mode === "resizing") {
      bridge.commitTransaction();
    }
    drag = { mode: "idle" };
    dom.canvas.classList?.remove("is-panning");
  };

  const releaseCanvas = (): void => {
    if (drag.mode === "idle") {
      dom.canvas.classList?.remove("is-panning");
      return;
    }
    finishDrag();
    redraw();
  };

  const capturePointer = (e: PointerEvent): void => {
    dom.canvas.classList?.add("is-panning");
    if (typeof dom.canvas.setPointerCapture !== "function" || typeof e.pointerId !== "number") {
      return;
    }
    try {
      dom.canvas.setPointerCapture(e.pointerId);
    } catch {
      /* synthetic events have no real pointer to capture */
    }
  };

  dom.undoButton.addEventListener("click", () => {
    applyUndo();
  });
  dom.redoButton.addEventListener("click", () => {
    applyRedo();
  });

  dom.canvas.addEventListener("pointerdown", (e) => {
    const focused = document.activeElement;
    if (focused instanceof HTMLElement && focused !== dom.canvas && typeof focused.blur === "function") {
      focused.blur();
    }
    finishDrag();
    capturePointer(e);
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

    // Drag target (T029): a selected Frame wins over its own children, so a
    // frame chosen in Layers can be dragged from anywhere inside it — at
    // high zoom its interior is entirely covered by (often layout-pinned)
    // children, which otherwise steal every drag and snap back. Without a
    // hit, a frame can also be grabbed by its title strip above its top
    // edge. Children stay selectable whenever their frame is not selected.
    let dragNode = hitNode;
    if (
      selectedNode?.kind === "Frame" &&
      hitNode &&
      world.x >= selectedNode.bounds.x &&
      world.x <= selectedNode.bounds.x + selectedNode.bounds.width &&
      world.y >= selectedNode.bounds.y &&
      world.y <= selectedNode.bounds.y + selectedNode.bounds.height &&
      (sameNodeId(hitNode.id, selectedNode.id) ||
        isDescendant(snap.nodes, selectedNode.id, hitNode.id))
    ) {
      dragNode = selectedNode;
    } else if (!hitNode) {
      const titleHeight = 24 / camera.zoom;
      dragNode = [...snap.nodes]
        .reverse()
        .find(
          (n) =>
            n.kind === "Frame" &&
            world.x >= n.bounds.x &&
            world.x <= n.bounds.x + n.bounds.width &&
            world.y >= n.bounds.y - titleHeight &&
            world.y < n.bounds.y,
        );
    }

    if (dragNode) {
      selectedIds.set(pid, dragNode.id);
      bridge.beginTransaction();
      drag = {
        mode: "moving",
        nodeId: dragNode.id,
        startWorldX: world.x,
        startWorldY: world.y,
        origX: dragNode.bounds.x,
        origY: dragNode.bounds.y,
        origW: dragNode.bounds.width,
        origH: dragNode.bounds.height,
        lastX: dragNode.bounds.x,
        lastY: dragNode.bounds.y,
        lastW: dragNode.bounds.width,
        lastH: dragNode.bounds.height,
        subtree:
          dragNode.kind === "Frame" ? collectSubtreeOrigins(snap.nodes, dragNode.id) : undefined,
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
    if (typeof e.buttons === "number" && e.buttons === 0) {
      releaseCanvas();
      return;
    }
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
        // Frames carry their whole subtree with them (T029).
        for (const child of drag.subtree ?? []) {
          bridge.dispatch({
            MoveNode: {
              id: child.id,
              x: Math.round(child.origX + dwx),
              y: Math.round(child.origY + dwy),
            },
          });
        }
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
  dom.canvas.addEventListener("lostpointercapture", (e) => {
    if (typeof e.buttons === "number" && e.buttons !== 0) {
      return;
    }
    releaseCanvas();
  });
  dom.canvas.addEventListener("pointerenter", (e) => {
    if (typeof e.buttons === "number" && e.buttons === 0) {
      releaseCanvas();
    }
  });
  window.addEventListener("blur", releaseCanvas);
  if (typeof document.addEventListener === "function") {
    document.addEventListener("visibilitychange", () => {
      if (document.visibilityState === "hidden") {
        releaseCanvas();
      }
    });
  }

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

  if (zoomFitButton instanceof HTMLButtonElement) {
    zoomFitButton.addEventListener("click", () => {
      const snap = bridge.snapshot();
      const pid = snap.activeProject.id;
      const camera = getCamera(pid);
      const rect = dom.canvas.getBoundingClientRect();
      if (snap.nodes.length === 0 || rect.width <= 0 || rect.height <= 0) {
        camera.zoom = 1;
        camera.panX = -80;
        camera.panY = -80;
        redraw();
        return;
      }
      let minX = Number.POSITIVE_INFINITY;
      let minY = Number.POSITIVE_INFINITY;
      let maxX = Number.NEGATIVE_INFINITY;
      let maxY = Number.NEGATIVE_INFINITY;
      for (const node of snap.nodes) {
        minX = Math.min(minX, node.bounds.x);
        minY = Math.min(minY, node.bounds.y);
        maxX = Math.max(maxX, node.bounds.x + node.bounds.width);
        maxY = Math.max(maxY, node.bounds.y + node.bounds.height);
      }
      const boundsW = Math.max(1, maxX - minX);
      const boundsH = Math.max(1, maxY - minY);
      const margin = 40;
      const fitZoom = Math.min(
        (rect.width - margin * 2) / boundsW,
        (rect.height - margin * 2) / boundsH,
      );
      camera.zoom = Math.min(64, Math.max(0.02, fitZoom));
      camera.panX = minX - (rect.width / camera.zoom - boundsW) / 2;
      camera.panY = minY - (rect.height / camera.zoom - boundsH) / 2;
      redraw();
    });
  }

  if (zoom100Button instanceof HTMLButtonElement) {
    zoom100Button.addEventListener("click", () => {
      const pid = bridge.snapshot().activeProject.id;
      const camera = getCamera(pid);
      const rect = dom.canvas.getBoundingClientRect();
      const center = bridge.screenToWorld(camera, rect.width / 2, rect.height / 2);
      camera.zoom = 1;
      camera.panX = center.x - rect.width / 2;
      camera.panY = center.y - rect.height / 2;
      redraw();
    });
  }

  dom.canvas.addEventListener(
    "wheel",
    (e) => {
      e.preventDefault();
      const rect = dom.canvas.getBoundingClientRect();
      const sx = e.clientX - rect.left;
      const sy = e.clientY - rect.top;
      const pid = bridge.snapshot().activeProject.id;
      const camera = getCamera(pid);
      const before = bridge.screenToWorld(camera, sx, sy);
      const line = e.deltaMode === 1 ? 16 : e.deltaMode === 2 ? rect.height : 1;
      const delta = e.deltaY * line;
      const factor = Math.exp(-delta * 0.0015);
      const next = Math.min(64, Math.max(0.02, camera.zoom * factor));
      if (next === camera.zoom) {
        return;
      }
      camera.zoom = next;
      const after = bridge.screenToWorld(camera, sx, sy);
      camera.panX += before.x - after.x;
      camera.panY += before.y - after.y;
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
  if (node.name.trim().length > 0) {
    return node.name;
  }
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
  onReparent: (childId: NodeId, parentId: NodeId) => void,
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
    btn.draggable = true;
    const depth = layerDepth(node, byId);
    if (btn.dataset) {
      btn.dataset.depth = String(depth);
      btn.dataset.client = String(node.id.client);
      btn.dataset.seq = String(node.id.seq);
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
    btn.addEventListener("dragstart", (event) => {
      event.dataTransfer?.setData("text/plain", nodeKey(node.id));
    });
    if (node.kind === "Frame") {
      btn.addEventListener("dragover", (event) => {
        event.preventDefault();
      });
      btn.addEventListener("drop", (event) => {
        event.preventDefault();
        const raw = event.dataTransfer?.getData("text/plain") ?? "";
        const [clientRaw, seqRaw] = raw.split(":");
        const client = Number(clientRaw);
        const seq = Number(seqRaw);
        if (!Number.isFinite(client) || !Number.isFinite(seq)) {
          return;
        }
        if (client === node.id.client && seq === node.id.seq) {
          return;
        }
        onReparent({ client, seq }, node.id);
      });
    }
    li.append(btn);
    listEl.append(li);
  }
}

function sanitizeInspectorText(raw: string, maxLen: number): string {
  return raw.replaceAll("\0", "").slice(0, maxLen);
}

function renderInspector(
  container: HTMLElement,
  nodes: readonly VisibleNode[],
  selectedId: NodeId | null,
  onEdit: (command: Command) => void,
): void {
  const target = selectedId
    ? nodes.find((n) => n.id.client === selectedId.client && n.id.seq === selectedId.seq)
    : undefined;
  const selectedKey = target ? `${target.id.client}:${target.id.seq}` : "";
  const active = document.activeElement;
  if (
    selectedKey.length > 0 &&
    container.dataset &&
    container.dataset.node === selectedKey &&
    active instanceof HTMLElement &&
    container.contains(active)
  ) {
    return;
  }

  container.replaceChildren();
  if (container.dataset) {
    container.dataset.node = selectedKey;
  }

  if (!target) {
    const empty = document.createElement("span");
    empty.className = "muted-empty";
    empty.textContent = "Select a layer";
    container.append(empty);
    return;
  }

  const grid = document.createElement("div");
  grid.className = "inspector-grid";
  const geom: { label: string; id: string; value: number; axis: "x" | "y" | "w" | "h" }[] = [
    { label: "X", id: "inspector-x", value: Math.round(target.bounds.x), axis: "x" },
    { label: "Y", id: "inspector-y", value: Math.round(target.bounds.y), axis: "y" },
    { label: "W", id: "inspector-w", value: Math.round(target.bounds.width), axis: "w" },
    { label: "H", id: "inspector-h", value: Math.round(target.bounds.height), axis: "h" },
  ];

  for (const field of geom) {
    const cell = document.createElement("div");
    cell.className = "inspector-field";
    const l = document.createElement("span");
    l.className = "inspector-label";
    l.textContent = field.label;
    const input = document.createElement("input");
    input.id = field.id;
    input.className = "inspector-input";
    input.type = "number";
    input.value = String(field.value);
    input.addEventListener("change", () => {
      const next = Number(input.value);
      if (!Number.isFinite(next)) {
        return;
      }
      if (field.axis === "x" || field.axis === "y") {
        const x = field.axis === "x" ? next : target.bounds.x;
        const y = field.axis === "y" ? next : target.bounds.y;
        onEdit({ MoveNode: { id: target.id, x, y } });
      } else {
        const width = field.axis === "w" ? Math.max(8, next) : target.bounds.width;
        const height = field.axis === "h" ? Math.max(8, next) : target.bounds.height;
        onEdit({ ResizeNode: { id: target.id, width, height } });
      }
    });
    cell.append(l, input);
    grid.append(cell);
  }

  const kindBadge = document.createElement("div");
  kindBadge.className = "mono-pill";
  kindBadge.textContent = `${target.kind} (${target.id.client}:${target.id.seq})`;

  const nameLabel = document.createElement("span");
  nameLabel.className = "inspector-label";
  nameLabel.textContent = "Name";
  const nameInput = document.createElement("input");
  nameInput.id = "inspector-name";
  nameInput.className = "inspector-input";
  nameInput.type = "text";
  nameInput.value = target.name;
  nameInput.addEventListener("change", () => {
    onEdit({ SetName: { id: target.id, name: sanitizeInspectorText(nameInput.value, 128) } });
  });

  const fillLabel = document.createElement("span");
  fillLabel.className = "inspector-label";
  fillLabel.textContent = "Fill";
  const fillInput = document.createElement("input");
  fillInput.id = "inspector-fill";
  fillInput.className = "inspector-color";
  fillInput.type = "color";
  fillInput.value = /^#[0-9a-fA-F]{6}$/.test(target.fill) ? target.fill : "#10b981";
  fillInput.addEventListener("change", () => {
    onEdit({ SetFill: { id: target.id, fill: fillInput.value } });
  });

  const strokeLabel = document.createElement("span");
  strokeLabel.className = "inspector-label";
  strokeLabel.textContent = "Stroke";
  const strokeInput = document.createElement("input");
  strokeInput.id = "inspector-stroke";
  strokeInput.className = "inspector-color";
  strokeInput.type = "color";
  strokeInput.value = /^#[0-9a-fA-F]{6}$/.test(target.stroke) ? target.stroke : "#2c2c34";
  strokeInput.addEventListener("change", () => {
    onEdit({ SetStroke: { id: target.id, stroke: strokeInput.value } });
  });

  const radiusLabel = document.createElement("span");
  radiusLabel.className = "inspector-label";
  radiusLabel.textContent = "Radius";
  const radiusInput = document.createElement("input");
  radiusInput.id = "inspector-radius";
  radiusInput.className = "inspector-input";
  radiusInput.type = "number";
  radiusInput.value = String(Math.round(target.radius || 0));
  const strokeWidthLabel = document.createElement("span");
  strokeWidthLabel.className = "inspector-label";
  strokeWidthLabel.textContent = "Stroke width";
  const strokeWidthInput = document.createElement("input");
  strokeWidthInput.id = "inspector-stroke-width";
  strokeWidthInput.className = "inspector-input";
  strokeWidthInput.type = "number";
  strokeWidthInput.value = String(Math.round(target.stroke_width || 1));
  const weightLabel = document.createElement("span");
  weightLabel.className = "inspector-label";
  weightLabel.textContent = "Weight";
  const weightInput = document.createElement("input");
  weightInput.id = "inspector-weight";
  weightInput.className = "inspector-input";
  weightInput.type = "number";
  weightInput.value = String(target.font_weight || 500);
  const alignBtn = document.createElement("button");
  alignBtn.id = "inspector-align";
  alignBtn.className = "tool-btn";
  alignBtn.type = "button";
  alignBtn.textContent = target.align === "Center" ? "Align center" : "Align left";
  const commitChrome = (align = target.align || "Left"): void => {
    const radius = Number(radiusInput.value);
    const strokeWidth = Number(strokeWidthInput.value);
    const weight = Number(weightInput.value);
    if (!Number.isFinite(radius) || !Number.isFinite(strokeWidth) || !Number.isFinite(weight)) {
      return;
    }
    const snapped = [400, 500, 600, 700].reduce((best, next) =>
      Math.abs(next - weight) < Math.abs(best - weight) ? next : best,
    );
    onEdit({
      SetChrome: {
        id: target.id,
        radius: Math.min(200, Math.max(0, radius)),
        stroke_width: Math.min(24, Math.max(0, strokeWidth)),
        font_weight: snapped,
        align,
      },
    });
  };
  radiusInput.addEventListener("change", () => commitChrome());
  strokeWidthInput.addEventListener("change", () => commitChrome());
  weightInput.addEventListener("change", () => commitChrome());
  alignBtn.addEventListener("click", () => {
    commitChrome(target.align === "Center" ? "Left" : "Center");
  });

  container.append(
    kindBadge,
    grid,
    nameLabel,
    nameInput,
    fillLabel,
    fillInput,
    strokeLabel,
    strokeInput,
    radiusLabel,
    radiusInput,
    strokeWidthLabel,
    strokeWidthInput,
    weightLabel,
    weightInput,
    alignBtn,
  );

  if (target.kind === "Text") {
    const textLabel = document.createElement("span");
    textLabel.className = "inspector-label";
    textLabel.textContent = "Text";
    const textInput = document.createElement("input");
    textInput.id = "inspector-text";
    textInput.className = "inspector-input";
    textInput.type = "text";
    textInput.value = target.text;
    textInput.addEventListener("change", () => {
      onEdit({ SetText: { id: target.id, text: sanitizeInspectorText(textInput.value, 2048) } });
    });
    const fontLabel = document.createElement("span");
    fontLabel.className = "inspector-label";
    fontLabel.textContent = "Font size";
    const fontInput = document.createElement("input");
    fontInput.id = "inspector-font";
    fontInput.className = "inspector-input";
    fontInput.type = "number";
    fontInput.value = String(Math.round(target.font_size || 16));
    fontInput.addEventListener("change", () => {
      const next = Number(fontInput.value);
      if (!Number.isFinite(next)) {
        return;
      }
      onEdit({ SetFontSize: { id: target.id, font_size: Math.min(128, Math.max(8, next)) } });
    });
    container.append(textLabel, textInput, fontLabel, fontInput);
  }

  if (target.kind === "Frame") {
    const stackBtn = document.createElement("button");
    stackBtn.id = "inspector-stack";
    stackBtn.className = "tool-btn";
    stackBtn.type = "button";
    stackBtn.textContent = target.layout === "Stack" ? "Stack on" : "Stack";
    const rowBtn = document.createElement("button");
    rowBtn.id = "inspector-row";
    rowBtn.className = "tool-btn";
    rowBtn.type = "button";
    rowBtn.textContent = target.layout === "Row" ? "Row on" : "Row";
    const setLayout = (mode: "None" | "Stack" | "Row"): void => {
      onEdit({
        SetLayout: {
          id: target.id,
          mode,
          padding: Number.isFinite(target.padding) ? target.padding : 16,
          gap: Number.isFinite(target.gap) ? target.gap : 8,
        },
      });
    };
    stackBtn.addEventListener("click", () => {
      setLayout(target.layout === "Stack" ? "None" : "Stack");
    });
    rowBtn.addEventListener("click", () => {
      setLayout(target.layout === "Row" ? "None" : "Row");
    });
    const padLabel = document.createElement("span");
    padLabel.className = "inspector-label";
    padLabel.textContent = "Padding";
    const padInput = document.createElement("input");
    padInput.id = "inspector-padding";
    padInput.className = "inspector-input";
    padInput.type = "number";
    padInput.value = String(Math.round(Number.isFinite(target.padding) ? target.padding : 16));
    const gapLabel = document.createElement("span");
    gapLabel.className = "inspector-label";
    gapLabel.textContent = "Gap";
    const gapInput = document.createElement("input");
    gapInput.id = "inspector-gap";
    gapInput.className = "inspector-input";
    gapInput.type = "number";
    gapInput.value = String(Math.round(Number.isFinite(target.gap) ? target.gap : 8));
    const commitLayout = (): void => {
      const padding = Number(padInput.value);
      const gap = Number(gapInput.value);
      if (!Number.isFinite(padding) || !Number.isFinite(gap)) {
        return;
      }
      onEdit({
        SetLayout: {
          id: target.id,
          mode: target.layout === "None" ? "None" : target.layout,
          padding: Math.min(256, Math.max(0, padding)),
          gap: Math.min(256, Math.max(0, gap)),
        },
      });
    };
    padInput.addEventListener("change", commitLayout);
    gapInput.addEventListener("change", commitLayout);
    container.append(stackBtn, rowBtn, padLabel, padInput, gapLabel, gapInput);
  }
}

function hostFrame(nodes: readonly VisibleNode[], selectedId: NodeId | null): VisibleNode | undefined {
  if (!selectedId) {
    return undefined;
  }
  const selected = nodes.find((n) => n.id.client === selectedId.client && n.id.seq === selectedId.seq);
  if (!selected) {
    return undefined;
  }
  if (selected.kind === "Frame") {
    return selected;
  }
  if (!selected.parent) {
    return undefined;
  }
  return nodes.find(
    (n) =>
      n.kind === "Frame" &&
      n.id.client === selected.parent?.client &&
      n.id.seq === selected.parent?.seq,
  );
}

function placeInside(
  host: VisibleNode,
  nodes: readonly VisibleNode[],
  height: number,
): { x: number; y: number } {
  const children = nodes.filter(
    (n) => n.parent !== null && n.parent.client === host.id.client && n.parent.seq === host.id.seq,
  ).length;
  const pad = host.padding > 0 ? host.padding : 24;
  return {
    x: host.bounds.x + pad,
    y: host.bounds.y + pad + children * (height + 8),
  };
}

function sameNodeId(a: NodeId, b: NodeId): boolean {
  return a.client === b.client && a.seq === b.seq;
}

function collectSubtreeOrigins(
  nodes: readonly VisibleNode[],
  rootId: NodeId,
): { id: NodeId; origX: number; origY: number }[] {
  const byId = new Map<string, VisibleNode>();
  for (const n of nodes) {
    byId.set(nodeKey(n.id), n);
  }
  // Descendants under a Stack/Row ancestor already follow the dragged frame
  // through layout translation; only free-layout descendants need a stored
  // move, otherwise they would be moved twice.
  const carriedByLayout = (node: VisibleNode): boolean => {
    let current: VisibleNode | undefined = node;
    while (current && !sameNodeId(current.id, rootId)) {
      if (!current.parent) {
        return false;
      }
      const parent = byId.get(nodeKey(current.parent));
      if (parent && parent.layout !== "None") {
        return true;
      }
      current = parent;
    }
    return false;
  };
  return nodes
    .filter(
      (n) =>
        !sameNodeId(n.id, rootId) && isDescendant(nodes, rootId, n.id) && !carriedByLayout(n),
    )
    .map((n) => ({ id: n.id, origX: n.bounds.x, origY: n.bounds.y }));
}

function isDescendant(nodes: readonly VisibleNode[], ancestor: NodeId, nodeId: NodeId): boolean {
  const byId = new Map<string, VisibleNode>();
  for (const node of nodes) {
    byId.set(nodeKey(node.id), node);
  }
  let current = byId.get(nodeKey(nodeId));
  const seen = new Set<string>();
  while (current?.parent) {
    const key = nodeKey(current.parent);
    if (seen.has(key)) {
      return false;
    }
    seen.add(key);
    if (current.parent.client === ancestor.client && current.parent.seq === ancestor.seq) {
      return true;
    }
    current = byId.get(key);
  }
  return false;
}
