import { always, eventually } from "@antithesishq/bombadil";
import { extract } from "@antithesishq/bombadil/browser";
import { defaultActions } from "@antithesishq/bombadil/browser/defaults";

export * from "@antithesishq/bombadil/browser/defaults";
export const actions = defaultActions;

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

const layerAndInspector = extract((state) => {
  const layerCount = state.document.querySelectorAll("#layers-list li").length;
  const inspectorText = state.document.getElementById("inspector-content")?.textContent ?? "";
  return { layerCount, inspectorText };
});

export const workbenchMountsWithWasm = eventually(() => {
  const wb = workbenchState.current;
  const st = statusText.current;
  return (
    wb.mounted &&
    wb.width > 0 &&
    wb.height > 0 &&
    /nodes:\s*\d+\s*\|\s*hash:\s*[0-9a-f]{16}/.test(st)
  );
}).within(4, "seconds");

export const canvasNeverCollapses = always(() => {
  const wb = workbenchState.current;
  return !wb.mounted || (wb.width > 0 && wb.height > 0);
});

export const statusNeverCorrupt = always(() => {
  const text = statusText.current;
  return (
    !text.includes("NaN") &&
    !text.includes("undefined") &&
    !text.includes("fallback-")
  );
});

export const layersAndInspectorSync = always(() => {
  const { layerCount, inspectorText } = layerAndInspector.current;
  if (layerCount === 0) {
    return true;
  }
  return inspectorText.includes("X") && inspectorText.includes("W");
});
