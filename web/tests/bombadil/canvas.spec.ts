import { always, eventually } from "@antithesishq/bombadil";
import { extract, registerCustomAction, weighted } from "@antithesishq/bombadil/browser";
import { defaultActions } from "@antithesishq/bombadil/browser/defaults";

export * from "@antithesishq/bombadil/browser/defaults";

const EMPTY_DOC_HASH = "a8c7f832281a39c5";

function checkedAction(
  name: string,
  handler: (document: Document, window: Window) => Promise<void>,
) {
  return registerCustomAction(name, async (document, window) => {
    try {
      await handler(document, window);
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      console.error(`[bombadil:${name}] ${message}`);
      throw err;
    }
  });
}

const cycleProject = checkedAction("cycleProject", async (document) => {
  const tabs = [...document.querySelectorAll("#project-tabs .project-tab")];
  if (tabs.length <= 1) {
    return;
  }
  const activeIdx = tabs.findIndex((tab) => tab.classList.contains("is-active"));
  const next = tabs[(activeIdx + 1) % tabs.length];
  if (next instanceof HTMLElement) {
    next.click();
  }
});

const navigateHubEditor = checkedAction("navigateHubEditor", async (document) => {
  const hub = document.getElementById("projects-hub");
  const editor = document.getElementById("editor-workbench");
  const openBtn = document.getElementById("btn-open-project");
  const backBtn = document.getElementById("btn-back-hub");
  if (!(hub instanceof HTMLElement) || !(editor instanceof HTMLElement)) {
    return;
  }
  if (!hub.hidden && openBtn instanceof HTMLElement) {
    openBtn.click();
    return;
  }
  if (!editor.hidden && backBtn instanceof HTMLElement) {
    backBtn.click();
  }
});

const dragOnCanvas = checkedAction("dragOnCanvas", async (document, window) => {
  const canvas = document.getElementById("viewport");
  if (!canvas) return;
  const rect = canvas.getBoundingClientRect();
  const startX = rect.left + 130;
  const startY = rect.top + 130;
  canvas.dispatchEvent(
    new PointerEvent("pointerdown", {
      bubbles: true,
      clientX: startX,
      clientY: startY,
    }),
  );
  window.dispatchEvent(
    new PointerEvent("pointermove", {
      bubbles: true,
      clientX: startX + 35,
      clientY: startY + 25,
    }),
  );
  window.dispatchEvent(
    new PointerEvent("pointerup", {
      bubbles: true,
      clientX: startX + 35,
      clientY: startY + 25,
    }),
  );
});

const hoverOnCanvas = checkedAction("hoverOnCanvas", async (document, window) => {
  const canvas = document.getElementById("viewport");
  if (!canvas) return;
  const rect = canvas.getBoundingClientRect();
  window.dispatchEvent(
    new PointerEvent("pointermove", {
      bubbles: true,
      clientX: rect.left + 80,
      clientY: rect.top + 95,
    }),
  );
});

const INSERT_TOOL_IDS = ["btn-rect", "btn-ellipse", "btn-text", "btn-frame"] as const;
const COLLAB_FIELD_IDS = [
  "collab-server-url",
  "collab-token",
  "btn-collab-connect",
  "collab-status",
] as const;

const openInsertMenu = (document: Document): void => {
  const insertBtn = document.getElementById("btn-insert");
  const insertMenu = document.getElementById("insert-menu");
  if (insertBtn instanceof HTMLElement && insertMenu instanceof HTMLElement && insertMenu.hidden) {
    insertBtn.click();
  }
};

const openCollabMenu = (document: Document): void => {
  const collabBtn = document.getElementById("btn-collab");
  const collabMenu = document.getElementById("collab-menu");
  if (collabBtn instanceof HTMLElement && collabMenu instanceof HTMLElement && collabMenu.hidden) {
    collabBtn.click();
  }
};

const undoRedoGesture = checkedAction("undoRedoGesture", async (document, window) => {
  const hub = document.getElementById("projects-hub");
  const openBtn = document.getElementById("btn-open-project");
  if (hub instanceof HTMLElement && !hub.hidden && openBtn instanceof HTMLElement) {
    openBtn.click();
  }
  const newBtn = document.getElementById("btn-new-project");
  if (newBtn instanceof HTMLElement) {
    newBtn.click();
  }
  openInsertMenu(document);
  const rectBtn = document.getElementById("btn-rect");
  const undoBtn = document.getElementById("btn-undo");
  const redoBtn = document.getElementById("btn-redo");
  const canvas = document.getElementById("viewport");
  const inspector = document.getElementById("inspector-content");
  if (!rectBtn || !undoBtn || !redoBtn || !canvas || !inspector) return;
  if (undoBtn.offsetWidth <= 0 || redoBtn.offsetWidth <= 0) {
    throw new Error("Undo/Redo toolbar buttons must be visible");
  }
  rectBtn.click();
  const beforeNode = selectedLayerKey(document);
  const beforeDrag = inspectorGeom(document);
  const [x, y, w, h] = beforeDrag.split(",").map(Number);
  if (
    !beforeNode ||
    x === undefined ||
    y === undefined ||
    w === undefined ||
    h === undefined ||
    !Number.isFinite(x) ||
    !Number.isFinite(y) ||
    !Number.isFinite(w) ||
    !Number.isFinite(h)
  ) {
    throw new Error(
      `Expected created rectangle to be selected with valid geometry, got node='${beforeNode}', geom='${beforeDrag}'`,
    );
  }
  const rect = canvas.getBoundingClientRect();
  // Fresh project starts at default camera (panX = -80, panY = -80, zoom = 1).
  const startX = rect.left + x + w / 2 + 80;
  const startY = rect.top + y + h / 2 + 80;
  canvas.dispatchEvent(
    new PointerEvent("pointerdown", {
      bubbles: true,
      button: 0,
      buttons: 1,
      clientX: startX,
      clientY: startY,
    }),
  );
  window.dispatchEvent(
    new PointerEvent("pointermove", {
      bubbles: true,
      buttons: 1,
      clientX: startX + 20,
      clientY: startY + 15,
    }),
  );
  window.dispatchEvent(
    new PointerEvent("pointermove", {
      bubbles: true,
      buttons: 1,
      clientX: startX + 45,
      clientY: startY + 30,
    }),
  );
  window.dispatchEvent(
    new PointerEvent("pointerup", {
      bubbles: true,
      button: 0,
      buttons: 0,
      clientX: startX + 45,
      clientY: startY + 30,
    }),
  );
  const afterDragNode = selectedLayerKey(document);
  const afterDrag = inspectorGeom(document);
  if (afterDragNode !== beforeNode) {
    throw new Error(
      `Expected drag to keep created rectangle selected ('${beforeNode}'), got '${afterDragNode}'`,
    );
  }
  if (afterDrag === beforeDrag) {
    throw new Error(`Expected canvas drag to move rectangle from '${beforeDrag}'`);
  }
  undoBtn.click();
  const afterUndoNode = selectedLayerKey(document);
  const afterUndo = inspectorGeom(document);
  if (afterUndoNode !== beforeNode) {
    throw new Error(
      `Expected Undo to keep dragged rectangle selected ('${beforeNode}'), got '${afterUndoNode}'`,
    );
  }
  if (afterUndo !== beforeDrag) {
    throw new Error(
      `Expected Undo button to revert drag ('${afterDrag}' -> '${beforeDrag}'), got '${afterUndo}'`,
    );
  }
  redoBtn.click();
  const afterRedoNode = selectedLayerKey(document);
  const afterRedo = inspectorGeom(document);
  if (afterRedoNode !== beforeNode) {
    throw new Error(
      `Expected Redo to keep dragged rectangle selected ('${beforeNode}'), got '${afterRedoNode}'`,
    );
  }
  if (afterRedo !== afterDrag) {
    throw new Error(
      `Expected Redo button to reapply drag ('${beforeDrag}' -> '${afterDrag}'), got '${afterRedo}'`,
    );
  }
});

const zoomControlsGesture = checkedAction("zoomControlsGesture", async (document) => {
  const hub = document.getElementById("projects-hub");
  const openBtn = document.getElementById("btn-open-project");
  if (hub instanceof HTMLElement && !hub.hidden && openBtn instanceof HTMLElement) {
    openBtn.click();
  }
  const fitBtn = document.getElementById("btn-zoom-fit");
  const resetBtn = document.getElementById("btn-zoom-100");
  const readout = document.getElementById("zoom-readout");
  if (
    !(fitBtn instanceof HTMLElement) ||
    !(resetBtn instanceof HTMLElement) ||
    !(readout instanceof HTMLElement)
  ) {
    return;
  }
  if (fitBtn.offsetWidth <= 0 || resetBtn.offsetWidth <= 0 || readout.offsetWidth <= 0) {
    throw new Error("Zoom Fit/100% controls and readout must be visible");
  }
  fitBtn.click();
  if (!/^\d+%$/.test(readout.textContent ?? "")) {
    throw new Error(`Fit must leave a valid zoom readout, got '${readout.textContent}'`);
  }
  resetBtn.click();
  if ((readout.textContent ?? "") !== "100%") {
    throw new Error(`100% control must restore the zoom readout, got '${readout.textContent}'`);
  }
});

const collabConnectProbe = checkedAction("collabConnectProbe", async (document, window) => {
  const hub = document.getElementById("projects-hub");
  const openBtn = document.getElementById("btn-open-project");
  if (hub instanceof HTMLElement && !hub.hidden && openBtn instanceof HTMLElement) {
    openBtn.click();
  }
  const collabBtn = document.getElementById("btn-collab");
  if (!(collabBtn instanceof HTMLElement) || collabBtn.offsetWidth <= 0) {
    throw new Error("Collab menu button must be visible");
  }
  openCollabMenu(document);
  for (const id of COLLAB_FIELD_IDS) {
    const field = document.getElementById(id);
    if (!(field instanceof HTMLElement) || field.offsetWidth <= 0) {
      throw new Error(`Collab control '${id}' must be visible`);
    }
  }
  const urlInput = document.getElementById("collab-server-url");
  const tokenInput = document.getElementById("collab-token");
  const connectBtn = document.getElementById("btn-collab-connect");
  const saveStatus = document.getElementById("save-status");
  if (
    !(urlInput instanceof HTMLInputElement) ||
    !(tokenInput instanceof HTMLInputElement) ||
    !(connectBtn instanceof HTMLElement) ||
    !(saveStatus instanceof HTMLElement)
  ) {
    throw new Error("Collab controls and SaveStatus must exist");
  }
  const before = saveStatus.textContent ?? "";
  connectBtn.click();
  const after = saveStatus.textContent ?? "";
  if (after !== before) {
    throw new Error(`Connect must not corrupt SaveStatus ('${before}' -> '${after}')`);
  }
  // Regression check (T039): clicking Connect again for the same endpoint while
  // connected or Saving must not dispose the active sync client or flip to SaveError.
  urlInput.value = "http://127.0.0.1:8787";
  tokenInput.value = "ffs-bombadil-alice";
  connectBtn.click();
  const connected = await waitUntil(
    window,
    () => (document.getElementById("collab-status")?.textContent ?? "").trim() === "connected",
  );
  if (!connected) {
    const status = document.getElementById("collab-status")?.textContent ?? "";
    throw new Error(`Expected collab-status to reach 'connected', got '${status}'`);
  }
  const saveBtn = document.getElementById("btn-save");
  if (!(saveBtn instanceof HTMLElement)) {
    throw new Error("Save button must exist for T039 reconnect regression check");
  }
  saveBtn.click();
  // Use a trailing slash to verify URL normalization matches CollabSyncClient.
  urlInput.value = "http://127.0.0.1:8787/";
  const statusBeforeReconnect = document.getElementById("save-status")?.textContent ?? "";
  connectBtn.click();
  const statusAfterReconnect = document.getElementById("save-status")?.textContent ?? "";
  if (statusAfterReconnect !== statusBeforeReconnect) {
    throw new Error(
      `Connect must not corrupt SaveStatus ('${statusBeforeReconnect}' -> '${statusAfterReconnect}')`,
    );
  }
  const collabAfterReconnect = (document.getElementById("collab-status")?.textContent ?? "").trim();
  if (collabAfterReconnect !== "connected") {
    throw new Error(
      `Redundant Connect must keep collab-status 'connected', got '${collabAfterReconnect}'`,
    );
  }
});

const waitUntil = async (window: Window, pred: () => boolean): Promise<boolean> => {
  for (let i = 0; i < 50; i += 1) {
    if (pred()) {
      return true;
    }
    await new Promise<void>((resolve) => {
      window.setTimeout(resolve, 100);
    });
  }
  return pred();
};

const reloadPersistence = checkedAction("reloadPersistence", async (document, window) => {
  const navNow = window.performance.getEntriesByType("navigation")[0] as
    | PerformanceNavigationTiming
    | undefined;
  let phase = window.localStorage.getItem("ffs-reload");
  if (phase === "done" && navNow?.type !== "reload") {
    window.localStorage.removeItem("ffs-reload");
    phase = null;
  }
  if (phase === "done") {
    return;
  }
  if (phase === "pending") {
    if (
      navNow?.type === "reload" &&
      document.querySelectorAll("#layers-list .layer-item").length > 0
    ) {
      window.localStorage.setItem("ffs-reload", "done");
    }
    return;
  }
  const restored = await waitUntil(window, () => window.localStorage.getItem("figma.workspace.v1") !== null);
  if (!restored) {
    throw new Error("Workspace snapshot must exist before reload");
  }
  const hub = document.getElementById("projects-hub");
  const openBtn = document.getElementById("btn-open-project");
  if (hub instanceof HTMLElement && !hub.hidden && openBtn instanceof HTMLElement) {
    openBtn.click();
  }
  if (document.querySelectorAll("#layers-list .layer-item").length === 0) {
    openInsertMenu(document);
    const rectBtn = document.getElementById("btn-rect");
    if (rectBtn instanceof HTMLElement) {
      rectBtn.click();
    }
  }
  const saved = await waitUntil(
    window,
    () => document.querySelectorAll("#layers-list .layer-item").length > 0,
  );
  if (!saved) {
    throw new Error("Created layer must exist before reload");
  }
  window.localStorage.setItem("ffs-reload", "pending");
  window.location.reload();
});

const showRemoteCursor = checkedAction("showRemoteCursor", async (document, window) => {
  const hub = document.getElementById("projects-hub");
  const openBtn = document.getElementById("btn-open-project");
  if (hub instanceof HTMLElement && !hub.hidden && openBtn instanceof HTMLElement) {
    openBtn.click();
  }
  openCollabMenu(document);
  const urlInput = document.getElementById("collab-server-url");
  const tokenInput = document.getElementById("collab-token");
  const connectBtn = document.getElementById("btn-collab-connect");
  if (!(urlInput instanceof HTMLInputElement) || !(tokenInput instanceof HTMLInputElement)) {
    throw new Error("Collab URL and token fields must exist");
  }
  if (!(connectBtn instanceof HTMLElement)) {
    throw new Error("Connect button must exist");
  }
  urlInput.value = "http://127.0.0.1:8787";
  tokenInput.value = "ffs-bombadil-alice";
  connectBtn.click();
  const seen = await waitUntil(window, () => {
    const readout = document.getElementById("remote-cursors");
    return (
      readout instanceof HTMLElement &&
      !readout.hidden &&
      readout.offsetWidth > 0 &&
      (readout.textContent ?? "").includes("bob")
    );
  });
  if (!seen) {
    const status = document.getElementById("collab-status")?.textContent ?? "";
    throw new Error(`Second client cursor must appear, collab status '${status}'`);
  }
});

const createFrameGesture = checkedAction("createFrameGesture", async (document) => {
  const hub = document.getElementById("projects-hub");
  const openBtn = document.getElementById("btn-open-project");
  if (hub instanceof HTMLElement && !hub.hidden && openBtn instanceof HTMLElement) {
    openBtn.click();
  }
  const insertBtn = document.getElementById("btn-insert");
  if (!(insertBtn instanceof HTMLElement) || insertBtn.offsetWidth <= 0) {
    throw new Error("Insert menu button must be visible");
  }
  openInsertMenu(document);
  for (const id of INSERT_TOOL_IDS) {
    const tool = document.getElementById(id);
    if (!(tool instanceof HTMLElement) || tool.offsetWidth <= 0) {
      throw new Error(`Insert tool '${id}' must be visible`);
    }
  }
  const rectBtn = document.getElementById("btn-rect");
  const frameBtn = document.getElementById("btn-frame");
  const layers = document.getElementById("layers-list");
  if (!rectBtn || !frameBtn || !layers) return;
  if (frameBtn.offsetWidth <= 0) {
    throw new Error("+ Frame toolbar button must be visible");
  }
  const newBtn = document.getElementById("btn-new-project");
  if (newBtn instanceof HTMLElement) {
    newBtn.click();
  }
  openInsertMenu(document);
  rectBtn.click();
  openInsertMenu(document);
  frameBtn.click();
  const rows = [...layers.querySelectorAll(".layer-item")];
  if (rows.length === 0) {
    throw new Error("Layers tree must render rows after creating a Frame");
  }
  const indented = rows.some((row) => {
    if (!(row instanceof HTMLElement)) return false;
    const depth = Number.parseInt(row.dataset.depth ?? "0", 10);
    return depth > 0 && row.offsetWidth > 0;
  });
  if (!indented) {
    throw new Error("Layers tree must indent child rows under the new Frame");
  }
  const widthInput = document.getElementById("inspector-w");
  const heightInput = document.getElementById("inspector-h");
  const widthValue = widthInput instanceof HTMLInputElement ? widthInput.value : "";
  const heightValue = heightInput instanceof HTMLInputElement ? heightInput.value : "";
  if (widthValue !== "1440" || heightValue !== "900") {
    throw new Error("Frame screen must show 1440 by 900 in the inspector");
  }
  if (!(widthInput instanceof HTMLElement) || widthInput.offsetWidth <= 0) {
    throw new Error("Inspector width control must be visible");
  }
  const names = rows.map((row) => row.textContent ?? "");
  if (!names.some((name) => name.includes("Screen"))) {
    throw new Error("Frame screen must appear as Screen in Layers");
  }
});

const createTextGesture = checkedAction("createTextGesture", async (document) => {
  const hub = document.getElementById("projects-hub");
  const openBtn = document.getElementById("btn-open-project");
  if (hub instanceof HTMLElement && !hub.hidden && openBtn instanceof HTMLElement) {
    openBtn.click();
  }
  openInsertMenu(document);
  const textBtn = document.getElementById("btn-text");
  if (!(textBtn instanceof HTMLElement) || textBtn.offsetWidth <= 0) {
    throw new Error("+ Text toolbar button must be visible");
  }
  textBtn.click();
  const layers = document.getElementById("layers-list");
  const layerText = layers?.textContent ?? "";
  if (!layerText.includes("Text")) {
    throw new Error("Layers must show the new Text node");
  }
});

const createAfterReloadGesture = checkedAction(
  "createAfterReloadGesture",
  async (document, window) => {
    const navNow = window.performance.getEntriesByType("navigation")[0] as
      | PerformanceNavigationTiming
      | undefined;
    let phase = window.localStorage.getItem("ffs-create-after-reload");
    if (phase === "done" && navNow?.type !== "reload") {
      window.localStorage.removeItem("ffs-create-after-reload");
      window.localStorage.removeItem("ffs-create-after-reload-project");
      phase = null;
    }
    if (phase === "done") {
      return;
    }
    if (phase === "pending") {
      if (navNow?.type !== "reload") {
        return;
      }
      const expectedPid = window.localStorage.getItem("ffs-create-after-reload-project") ?? "";
      if (expectedPid.length > 0) {
        const activeTab = document.querySelector("#project-tabs .project-tab.is-active");
        const activePid = activeTab instanceof HTMLElement ? (activeTab.dataset.projectId ?? "") : "";
        if (activePid !== expectedPid) {
          const cardOpen = document.querySelector(
            `#projects-list .project-card[data-project-id="${expectedPid}"] .btn-open-project`,
          );
          if (cardOpen instanceof HTMLElement) {
            cardOpen.click();
          } else {
            // A random Delete action removed our test project between reload and phase 2.
            window.localStorage.removeItem("ffs-create-after-reload");
            window.localStorage.removeItem("ffs-create-after-reload-project");
            return;
          }
        }
      }
      const restored = await waitUntil(
        window,
        () => document.querySelectorAll("#layers-list .layer-item").length > 0,
      );
      if (!restored) {
        throw new Error("Restored layer must exist after reload");
      }
      const hub = document.getElementById("projects-hub");
      const openBtn = document.getElementById("btn-open-project");
      if (hub instanceof HTMLElement && !hub.hidden && openBtn instanceof HTMLElement) {
        openBtn.click();
      }
      const beforeRows = [...document.querySelectorAll("#layers-list .layer-item")].map(
        (row) => row.textContent ?? "",
      );
      if (beforeRows.length === 0) {
        throw new Error("Layers must contain the persisted node after reload");
      }
      openInsertMenu(document);
      const textBtn = document.getElementById("btn-text");
      if (!(textBtn instanceof HTMLElement) || textBtn.offsetWidth <= 0) {
        throw new Error("+ Text toolbar button must be visible after reload");
      }
      textBtn.click();
      const afterRows = [...document.querySelectorAll("#layers-list .layer-item")].map(
        (row) => row.textContent ?? "",
      );
      if (afterRows.length !== beforeRows.length + 1) {
        throw new Error(
          `Layers must grow by one after reload (${beforeRows.length} -> ${afterRows.length})`,
        );
      }
      for (const original of beforeRows) {
        if (!afterRows.includes(original)) {
          throw new Error(
            `Original layer '${original}' must remain present after creating Text post-reload`,
          );
        }
      }
      if (!afterRows.some((label) => label.includes("Text"))) {
        throw new Error("Layers must show the new Text node after reload");
      }
      window.localStorage.setItem("ffs-create-after-reload", "done");
      return;
    }

    const hub = document.getElementById("projects-hub");
    const openBtn = document.getElementById("btn-open-project");
    if (hub instanceof HTMLElement && !hub.hidden && openBtn instanceof HTMLElement) {
      openBtn.click();
    }
    const newBtn = document.getElementById("btn-new-project");
    if (newBtn instanceof HTMLElement) {
      newBtn.click();
    }
    openInsertMenu(document);
    const rectBtn = document.getElementById("btn-rect");
    if (!(rectBtn instanceof HTMLElement) || rectBtn.offsetWidth <= 0) {
      throw new Error("+ Rectangle toolbar button must be visible");
    }
    rectBtn.click();
    const persisted = await waitUntil(
      window,
      () =>
        document.querySelectorAll("#layers-list .layer-item").length > 0 &&
        window.localStorage.getItem("figma.workspace.v1") !== null,
    );
    if (!persisted) {
      throw new Error("Created node must persist before reload");
    }
    const activeTab = document.querySelector("#project-tabs .project-tab.is-active");
    const activePid = activeTab instanceof HTMLElement ? (activeTab.dataset.projectId ?? "") : "";
    window.localStorage.setItem("ffs-create-after-reload-project", activePid);
    window.localStorage.setItem("ffs-create-after-reload", "pending");
    window.location.reload();
  },
);

function selectedLayerKey(document: Document): string {
  const selected = document.querySelector("#layers-list .layer-item.is-selected");
  if (!(selected instanceof HTMLElement)) {
    return "";
  }
  const client = selected.dataset.client ?? "";
  const seq = selected.dataset.seq ?? "";
  return client && seq ? `${client}:${seq}` : "";
}

function inspectorGeom(document: Document): string {
  const ids = ["inspector-x", "inspector-y", "inspector-w", "inspector-h"];
  return ids
    .map((id) => {
      const el = document.getElementById(id);
      return el instanceof HTMLInputElement ? el.value : "";
    })
    .join(",");
}

const composeScreenGesture = checkedAction("composeScreenGesture", async (document) => {
  const hub = document.getElementById("projects-hub");
  const openBtn = document.getElementById("btn-open-project");
  if (hub instanceof HTMLElement && !hub.hidden && openBtn instanceof HTMLElement) {
    openBtn.click();
  }
  openInsertMenu(document);
  const frameBtn = document.getElementById("btn-frame");
  const rectBtn = document.getElementById("btn-rect");
  const textBtn = document.getElementById("btn-text");
  if (!(frameBtn instanceof HTMLElement) || frameBtn.offsetWidth <= 0) {
    throw new Error("+ Frame toolbar button must be visible");
  }
  if (!(rectBtn instanceof HTMLElement) || !(textBtn instanceof HTMLElement)) {
    throw new Error("Insert tools must exist");
  }
  const newBtn = document.getElementById("btn-new-project");
  if (newBtn instanceof HTMLElement) {
    newBtn.click();
  }
  openInsertMenu(document);
  frameBtn.click();
  const selectScreen = (): void => {
    const layersList = document.getElementById("layers-list");
    const screenRow = [...(layersList?.querySelectorAll(".layer-item") ?? [])].find((row) =>
      (row.textContent ?? "").includes("Screen"),
    );
    if (!(screenRow instanceof HTMLElement) || screenRow.offsetWidth <= 0) {
      throw new Error("Screen layer row must be visible");
    }
    screenRow.click();
  };
  selectScreen();
  openInsertMenu(document);
  rectBtn.click();
  selectScreen();
  openInsertMenu(document);
  textBtn.click();
  const font = document.getElementById("inspector-font");
  if (!(font instanceof HTMLInputElement) || font.offsetWidth <= 0) {
    throw new Error("Font size control must be visible");
  }
  font.value = "28";
  font.dispatchEvent(new Event("change", { bubbles: true }));
  selectScreen();
  openInsertMenu(document);
  textBtn.click();
  const fontAgain = document.getElementById("inspector-font");
  if (!(fontAgain instanceof HTMLInputElement) || fontAgain.offsetWidth <= 0) {
    throw new Error("Font size control must be visible");
  }
  fontAgain.value = "14";
  fontAgain.dispatchEvent(new Event("change", { bubbles: true }));
  selectScreen();
  const stackBeforeRow = document.getElementById("inspector-stack");
  const posX = document.getElementById("inspector-x");
  if (!(posX instanceof HTMLElement) || posX.offsetWidth <= 0) {
    throw new Error("X control must be visible");
  }
  if (!(stackBeforeRow instanceof HTMLElement) || stackBeforeRow.offsetWidth <= 0) {
    throw new Error("Stack control must be visible");
  }
  const row = document.getElementById("inspector-row");
  const radius = document.getElementById("inspector-radius");
  const align = document.getElementById("inspector-align");
  const weight = document.getElementById("inspector-weight");
  if (!(row instanceof HTMLElement) || row.offsetWidth <= 0) {
    throw new Error("Row control must be visible");
  }
  if (!(radius instanceof HTMLElement) || radius.offsetWidth <= 0) {
    throw new Error("Radius control must be visible");
  }
  if (!(align instanceof HTMLElement) || align.offsetWidth <= 0) {
    throw new Error("Align control must be visible");
  }
  if (!(weight instanceof HTMLElement) || weight.offsetWidth <= 0) {
    throw new Error("Weight control must be visible");
  }
  row.click();
  const rowAfter = document.getElementById("inspector-row");
  if (!(rowAfter instanceof HTMLElement) || rowAfter.textContent !== "Row on") {
    throw new Error(`Row layout must activate, got '${rowAfter?.textContent ?? ""}'`);
  }
  const padding = document.getElementById("inspector-padding");
  const gap = document.getElementById("inspector-gap");
  const width = document.getElementById("inspector-w");
  if (!(padding instanceof HTMLElement) || padding.offsetWidth <= 0) {
    throw new Error("Padding control must be visible");
  }
  if (!(gap instanceof HTMLElement) || gap.offsetWidth <= 0) {
    throw new Error("Gap control must be visible");
  }
  if (!(width instanceof HTMLInputElement) || width.offsetWidth <= 0) {
    throw new Error("Width control must be visible");
  }
  width.value = "1440";
  width.dispatchEvent(new Event("change", { bubbles: true }));
  const stack = document.getElementById("inspector-stack");
  if (!(stack instanceof HTMLElement) || stack.offsetWidth <= 0) {
    throw new Error("Stack control must be visible");
  }
  stack.click();
  const stackAfter = document.getElementById("inspector-stack");
  if (!(stackAfter instanceof HTMLElement) || stackAfter.textContent !== "Stack on") {
    throw new Error(`Stack layout must activate, got '${stackAfter?.textContent ?? ""}'`);
  }
  const layers = document.getElementById("layers-list");
  const rows = [...(layers?.querySelectorAll(".layer-item") ?? [])];
  const indented = rows.some((layerRow) => {
    if (!(layerRow instanceof HTMLElement)) return false;
    return Number.parseInt(layerRow.dataset.depth ?? "0", 10) > 0 && layerRow.offsetWidth > 0;
  });
  if (!indented) {
    throw new Error("Composed screen must list children indented under the frame");
  }
});

const fillStrokeGesture = checkedAction("fillStrokeGesture", async (document) => {
  const hub = document.getElementById("projects-hub");
  const openBtn = document.getElementById("btn-open-project");
  if (hub instanceof HTMLElement && !hub.hidden) {
    if (!(openBtn instanceof HTMLElement) || openBtn.offsetWidth <= 0) {
      throw new Error("Hub Open button must be visible to reach the editor");
    }
    openBtn.click();
  }
  const editor = document.getElementById("editor-workbench");
  if (!(editor instanceof HTMLElement) || editor.hidden || editor.offsetWidth <= 0) {
    throw new Error("Editor workbench must be visible before setting fill/stroke");
  }
  openInsertMenu(document);
  const rectBtn = document.getElementById("btn-rect");
  if (!(rectBtn instanceof HTMLElement) || rectBtn.offsetWidth <= 0) {
    throw new Error("+ Rectangle toolbar button must be visible");
  }
  const beforeSelected = selectedLayerKey(document);
  const beforeCount = document.querySelectorAll("#layers-list .layer-item").length;
  rectBtn.click();
  const afterCount = document.querySelectorAll("#layers-list .layer-item").length;
  const targetNode = selectedLayerKey(document);
  if (afterCount !== beforeCount + 1) {
    throw new Error(
      `Expected + Rectangle to add a layer (${beforeCount} -> ${afterCount})`,
    );
  }
  if (!targetNode || targetNode === beforeSelected) {
    throw new Error(
      `Expected the new rectangle to be selected (before='${beforeSelected}', after='${targetNode}')`,
    );
  }
  const fill = document.getElementById("inspector-fill");
  const strokeBefore = document.getElementById("inspector-stroke");
  if (!(fill instanceof HTMLInputElement) || fill.offsetWidth <= 0) {
    throw new Error("Fill inspector control must be visible");
  }
  if (!(strokeBefore instanceof HTMLInputElement) || strokeBefore.offsetWidth <= 0) {
    throw new Error("Stroke inspector control must be visible");
  }
  fill.value = "#112233";
  fill.dispatchEvent(new Event("change", { bubbles: true }));
  const nodeAfterFill = selectedLayerKey(document);
  if (nodeAfterFill !== targetNode) {
    throw new Error(
      `Expected selection to stay on '${targetNode}' after Fill change, got '${nodeAfterFill}'`,
    );
  }
  const stroke = document.getElementById("inspector-stroke");
  if (!(stroke instanceof HTMLInputElement) || stroke.offsetWidth <= 0) {
    throw new Error("Stroke inspector control must remain visible after Fill change");
  }
  stroke.value = "#abcdef";
  stroke.dispatchEvent(new Event("change", { bubbles: true }));
  const nodeAfterStroke = selectedLayerKey(document);
  if (nodeAfterStroke !== targetNode) {
    throw new Error(
      `Expected selection to stay on '${targetNode}' after Stroke change, got '${nodeAfterStroke}'`,
    );
  }
  const fillAfter = document.getElementById("inspector-fill");
  const strokeAfter = document.getElementById("inspector-stroke");
  if (!(fillAfter instanceof HTMLInputElement) || fillAfter.offsetWidth <= 0) {
    throw new Error("Fill inspector control must remain visible after Stroke change");
  }
  if (!(strokeAfter instanceof HTMLInputElement) || strokeAfter.offsetWidth <= 0) {
    throw new Error("Stroke inspector control must remain visible after Stroke change");
  }
  if (fillAfter.value.toLowerCase() !== "#112233") {
    throw new Error(`Expected Fill inspector to show #112233, got '${fillAfter.value}'`);
  }
  if (strokeAfter.value.toLowerCase() !== "#abcdef") {
    throw new Error(`Expected Stroke inspector to show #abcdef, got '${strokeAfter.value}'`);
  }
});

export const actions = weighted([
  [6, defaultActions],
  [3, navigateHubEditor()],
  [2, cycleProject()],
  [2, dragOnCanvas()],
  [2, hoverOnCanvas()],
  [2, undoRedoGesture()],
  [2, createFrameGesture()],
  [2, createTextGesture()],
  [2, createAfterReloadGesture()],
  [2, fillStrokeGesture()],
  [2, composeScreenGesture()],
  [1, collabConnectProbe()],
  [1, zoomControlsGesture()],
  [4, reloadPersistence()],
  [4, showRemoteCursor()],
]);

const VISIBLE_CONTROL_IDS = [
  "topbar",
  "btn-insert",
  "btn-save",
  "save-status",
  "layers-panel",
  "layers-list",
  "canvas-stage",
  "viewport",
  "inspector-panel",
  "inspector-content",
  "zoom-readout",
  "btn-zoom-fit",
  "btn-zoom-100",
  "status",
  "btn-undo",
  "btn-redo",
  "project-tabs",
  "btn-new-project",
  "btn-back-hub",
  "btn-collab",
] as const;

const HUB_CONTROL_IDS = [
  "projects-hub",
  "projects-list",
  "btn-hub-create",
  "btn-open-project",
] as const;

function controlsVisible(document: Document, ids: readonly string[]): boolean {
  return ids.every((id) => {
    const el = document.getElementById(id);
    return !!el && el.offsetWidth > 0 && el.offsetHeight > 0;
  });
}

function shownMenuControls(
  document: Document,
  panelId: string,
  childIds: readonly string[],
): boolean {
  const panel = document.getElementById(panelId);
  if (!(panel instanceof HTMLElement)) {
    return false;
  }
  const wasHidden = panel.hidden;
  panel.hidden = false;
  const ok = controlsVisible(document, childIds);
  panel.hidden = wasHidden;
  return ok;
}

const workbenchState = extract((state) => {
  const hub = state.document.getElementById("projects-hub");
  const editor = state.document.getElementById("editor-workbench");
  const hubVisible = hub instanceof HTMLElement && !hub.hidden && hub.offsetWidth > 0;
  const editorVisible = !(editor instanceof HTMLElement) || !editor.hidden;
  const canvas = state.document.getElementById("viewport");
  const topbar = state.document.getElementById("topbar");
  const layers = state.document.getElementById("layers-panel");
  const inspector = state.document.getElementById("inspector-panel");
  if (!canvas || !topbar || !layers || !inspector) {
    return {
      mounted: false,
      width: 0,
      height: 0,
      controlsVisible: false,
      hubVisible,
      editorVisible,
    };
  }
  const rect = canvas.getBoundingClientRect();
  const editorShown = editor instanceof HTMLElement && !editor.hidden;
  const editorControlsVisible =
    editorShown &&
    controlsVisible(state.document, VISIBLE_CONTROL_IDS) &&
    shownMenuControls(state.document, "insert-menu", INSERT_TOOL_IDS) &&
    shownMenuControls(state.document, "collab-menu", COLLAB_FIELD_IDS);
  const hubControlsVisible = hubVisible
    ? controlsVisible(state.document, HUB_CONTROL_IDS)
    : true;
  return {
    mounted:
      editorVisible &&
      topbar.getBoundingClientRect().height > 0 &&
      layers.getBoundingClientRect().width > 0 &&
      inspector.getBoundingClientRect().width > 0 &&
      editorControlsVisible,
    width: rect.width,
    height: rect.height,
    controlsVisible: hubVisible ? hubControlsVisible : editorControlsVisible,
    hubVisible,
    editorVisible,
  };
});

const statusText = extract((state) => {
  return state.document.getElementById("status")?.textContent ?? "";
});

const saveStatusText = extract((state) => {
  return state.document.getElementById("save-status")?.textContent ?? "";
});

const collabStatusText = extract((state) => {
  return state.document.getElementById("collab-status")?.textContent ?? "";
});

const projectView = extract((state) => {
  const tabs = [...state.document.querySelectorAll("#project-tabs .project-tab")];
  const active = tabs.find((tab) => tab.classList.contains("is-active")) ?? tabs[0];
  const activeId = active instanceof HTMLElement ? (active.dataset.projectId ?? "") : "";
  const activeLabel = active?.textContent ?? "";
  const optionCount = tabs.length;
  const layerCount = state.document.querySelectorAll("#layers-list li").length;
  const selectedCount = state.document.querySelectorAll("#layers-list .is-selected").length;
  const inspectorText = state.document.getElementById("inspector-content")?.textContent ?? "";
  return { activeId, activeLabel, optionCount, layerCount, selectedCount, inspectorText };
});

export const workbenchMountsWithWasm = eventually(() => {
  const wb = workbenchState.current;
  const st = statusText.current;
  const pv = projectView.current;
  if (wb.hubVisible) {
    return wb.controlsVisible;
  }
  return (
    wb.mounted &&
    wb.width > 0 &&
    wb.height > 0 &&
    pv.activeId.length > 0 &&
    pv.optionCount >= 1 &&
    /nodes:\s*\d+\s*\|\s*hash:\s*[0-9a-f]{16}/.test(st)
  );
}).within(4, "seconds");

const reloadProof = extract((state) => {
  const view = state.document.defaultView;
  if (!view) {
    return false;
  }
  const nav = view.performance.getEntriesByType("navigation")[0] as
    | PerformanceNavigationTiming
    | undefined;
  return (
    view.localStorage.getItem("ffs-reload") === "done" &&
    nav?.type === "reload" &&
    state.document.querySelectorAll("#layers-list .layer-item").length > 0
  );
});

const remoteCursorProof = extract((state) => {
  const readout = state.document.getElementById("remote-cursors");
  return (
    readout instanceof HTMLElement &&
    !readout.hidden &&
    readout.offsetWidth > 0 &&
    (readout.textContent ?? "").includes("bob")
  );
});

export const nodesSurviveReload = eventually(() => reloadProof.current).within(12, "seconds");

export const remoteCursorOverlayVisible = eventually(() => remoteCursorProof.current).within(
  12,
  "seconds",
);

export const canvasNeverCollapses = always(() => {
  const wb = workbenchState.current;
  return !wb.mounted || (wb.width > 0 && wb.height > 0);
});

export const toolbarControlsStayVisible = always(() => {
  const wb = workbenchState.current;
  if (wb.hubVisible) {
    return wb.controlsVisible;
  }
  return !wb.mounted || wb.controlsVisible;
});

export const statusNeverCorrupt = always(() => {
  const text = statusText.current;
  const validFormat =
    !text.startsWith("nodes:") ||
    /^nodes:\s*\d+\s*\|\s*hash:\s*[0-9a-f]{16}$/.test(text);
  return (
    validFormat &&
    !text.includes("NaN") &&
    !text.includes("undefined") &&
    !text.includes("fallback-")
  );
});

export const saveStatusAlwaysValid = always(() => {
  const wb = workbenchState.current;
  if (wb.hubVisible) {
    return true;
  }
  const s = saveStatusText.current.trim();
  return (
    s === "Saved" ||
    s === "UnsavedChanges" ||
    s === "Saving" ||
    s === "SaveError"
  );
});

export const collabStatusNeverCorruptsSaveStatus = always(() => {
  const wb = workbenchState.current;
  if (wb.hubVisible || !wb.mounted) {
    return true;
  }
  const s = saveStatusText.current.trim();
  return (
    s === "Saved" ||
    s === "UnsavedChanges" ||
    s === "Saving" ||
    s === "SaveError"
  );
});

export const layerCountMatchesStatus = always(() => {
  const wb = workbenchState.current;
  if (wb.hubVisible || !wb.mounted) {
    return true;
  }
  const st = statusText.current;
  const match = /nodes:\s*(\d+)/.exec(st);
  if (!match || !match[1]) {
    return true;
  }
  const reported = Number.parseInt(match[1], 10);
  return reported === projectView.current.layerCount;
});

export const emptyProjectIsAlwaysSaved = always(() => {
  const wb = workbenchState.current;
  if (wb.hubVisible || !wb.mounted) {
    return true;
  }
  const pv = projectView.current;
  const st = saveStatusText.current.trim();
  const stText = statusText.current;
  if (!pv.activeId || pv.layerCount > 0) {
    return true;
  }
  const hashMatch = /hash:\s*([0-9a-f]{16})/.exec(stText);
  if (hashMatch && hashMatch[1] && hashMatch[1] !== EMPTY_DOC_HASH) {
    return true;
  }
  const collab = collabStatusText.current.trim();
  if (collab === "connected" || collab === "connecting") {
    return st === "Saved" || st === "UnsavedChanges" || st === "Saving";
  }
  return st === "Saved";
});

export const activeOptionDirtyMarkerMatchesSaveStatus = always(() => {
  const wb = workbenchState.current;
  if (wb.hubVisible || !wb.mounted) {
    return true;
  }
  const pv = projectView.current;
  const st = saveStatusText.current.trim();
  if (!pv.activeId || !pv.activeLabel) {
    return true;
  }
  const hasMarker = pv.activeLabel.endsWith(" *");
  return st === "Saved" ? !hasMarker : hasMarker;
});

export const layersAndInspectorSync = always(() => {
  const wb = workbenchState.current;
  if (wb.hubVisible || !wb.mounted) {
    return true;
  }
  const { selectedCount, inspectorText } = projectView.current;
  if (selectedCount === 0) {
    return inspectorText.includes("Select a layer") || inspectorText === "";
  }
  return (
    selectedCount === 1 &&
    inspectorText.includes("X") &&
    inspectorText.includes("W") &&
    !inspectorText.includes("NaN") &&
    !inspectorText.includes("Infinity")
  );
});
