import { always, eventually } from "@antithesishq/bombadil";
import { extract, registerCustomAction, weighted } from "@antithesishq/bombadil/browser";
import { defaultActions } from "@antithesishq/bombadil/browser/defaults";

export * from "@antithesishq/bombadil/browser/defaults";

const EMPTY_DOC_HASH = "a8c7f832281a39c5";

const cycleProject = registerCustomAction("cycleProject", async (document) => {
  const sel = document.getElementById("project-select");
  if (!(sel instanceof HTMLSelectElement) || sel.options.length <= 1) {
    return;
  }
  const nextIdx = (sel.selectedIndex + 1) % sel.options.length;
  sel.selectedIndex = nextIdx;
  sel.dispatchEvent(new Event("change", { bubbles: true }));
});

const dragOnCanvas = registerCustomAction("dragOnCanvas", async (document, window) => {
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

const hoverOnCanvas = registerCustomAction("hoverOnCanvas", async (document, window) => {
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

const undoRedoGesture = registerCustomAction("undoRedoGesture", async (document, window) => {
  const rectBtn = document.getElementById("btn-rect");
  const canvas = document.getElementById("viewport");
  const inspector = document.getElementById("inspector-content");
  if (!rectBtn || !canvas || !inspector) return;
  rectBtn.click();
  const beforeDrag = inspector.textContent ?? "";
  const rect = canvas.getBoundingClientRect();
  const startX = rect.left + 140;
  const startY = rect.top + 140;
  canvas.dispatchEvent(
    new PointerEvent("pointerdown", { bubbles: true, clientX: startX, clientY: startY }),
  );
  window.dispatchEvent(
    new PointerEvent("pointermove", { bubbles: true, clientX: startX + 20, clientY: startY + 15 }),
  );
  window.dispatchEvent(
    new PointerEvent("pointermove", { bubbles: true, clientX: startX + 45, clientY: startY + 30 }),
  );
  window.dispatchEvent(
    new PointerEvent("pointerup", { bubbles: true, clientX: startX + 45, clientY: startY + 30 }),
  );
  const afterDrag = inspector.textContent ?? "";
  window.dispatchEvent(
    new KeyboardEvent("keydown", { key: "z", metaKey: true, bubbles: true, cancelable: true }),
  );
  const afterUndo = inspector.textContent ?? "";
  if (afterDrag !== beforeDrag && afterUndo !== beforeDrag) {
    throw new Error(
      `Expected single Cmd+Z to revert drag ('${afterDrag}' -> '${beforeDrag}'), got '${afterUndo}'`,
    );
  }
  window.dispatchEvent(
    new KeyboardEvent("keydown", {
      key: "z",
      metaKey: true,
      shiftKey: true,
      bubbles: true,
      cancelable: true,
    }),
  );
});

export const actions = weighted([
  [6, defaultActions],
  [2, cycleProject()],
  [2, dragOnCanvas()],
  [2, hoverOnCanvas()],
  [2, undoRedoGesture()],
]);

const workbenchState = extract((state) => {
  const canvas = state.document.getElementById("viewport");
  const topbar = state.document.getElementById("topbar");
  const layers = state.document.getElementById("layers-panel");
  const inspector = state.document.getElementById("inspector-panel");
  if (!canvas || !topbar || !layers || !inspector) {
    return { mounted: false, width: 0, height: 0 };
  }
  const rect = canvas.getBoundingClientRect();
  return {
    mounted:
      topbar.getBoundingClientRect().height > 0 &&
      layers.getBoundingClientRect().width > 0 &&
      inspector.getBoundingClientRect().width > 0,
    width: rect.width,
    height: rect.height,
  };
});

const statusText = extract((state) => {
  return state.document.getElementById("status")?.textContent ?? "";
});

const saveStatusText = extract((state) => {
  return state.document.getElementById("save-status")?.textContent ?? "";
});

const projectView = extract((state) => {
  const sel = state.document.getElementById("project-select");
  const activeId = sel instanceof HTMLSelectElement ? sel.value : "";
  const activeLabel =
    sel instanceof HTMLSelectElement && sel.selectedIndex >= 0
      ? (sel.options[sel.selectedIndex]?.textContent ?? "")
      : "";
  const optionCount = sel instanceof HTMLSelectElement ? sel.options.length : 0;
  const layerCount = state.document.querySelectorAll("#layers-list li").length;
  const selectedCount = state.document.querySelectorAll("#layers-list .is-selected").length;
  const inspectorText = state.document.getElementById("inspector-content")?.textContent ?? "";
  return { activeId, activeLabel, optionCount, layerCount, selectedCount, inspectorText };
});

export const workbenchMountsWithWasm = eventually(() => {
  const wb = workbenchState.current;
  const st = statusText.current;
  const pv = projectView.current;
  return (
    wb.mounted &&
    wb.width > 0 &&
    wb.height > 0 &&
    pv.activeId === "proj-1" &&
    pv.optionCount >= 1 &&
    /nodes:\s*\d+\s*\|\s*hash:\s*[0-9a-f]{16}/.test(st)
  );
}).within(4, "seconds");

export const canvasNeverCollapses = always(() => {
  const wb = workbenchState.current;
  return !wb.mounted || (wb.width > 0 && wb.height > 0);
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
  const s = saveStatusText.current.trim();
  return (
    s === "Saved" ||
    s === "UnsavedChanges" ||
    s === "Saving" ||
    s === "SaveError"
  );
});

export const layerCountMatchesStatus = always(() => {
  const st = statusText.current;
  const match = /nodes:\s*(\d+)/.exec(st);
  if (!match || !match[1]) {
    return true;
  }
  const reported = Number.parseInt(match[1], 10);
  return reported === projectView.current.layerCount;
});

export const emptyProjectIsAlwaysSaved = always(() => {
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
  return st === "Saved";
});

export const activeOptionDirtyMarkerMatchesSaveStatus = always(() => {
  const pv = projectView.current;
  const st = saveStatusText.current.trim();
  if (!pv.activeId || !pv.activeLabel) {
    return true;
  }
  const hasMarker = pv.activeLabel.endsWith(" *");
  return st === "Saved" ? !hasMarker : hasMarker;
});

export const layersAndInspectorSync = always(() => {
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
