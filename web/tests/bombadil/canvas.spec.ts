import { always, eventually } from "@antithesishq/bombadil";
import { extract } from "@antithesishq/bombadil/browser";
import { defaultActions } from "@antithesishq/bombadil/browser/defaults";

export * from "@antithesishq/bombadil/browser/defaults";
export const actions = defaultActions;

const canvasSize = extract((state) => {
  const el = state.document.getElementById("viewport");
  if (!el || el.tagName.toLowerCase() !== "canvas") {
    return { ok: false, width: 0, height: 0 };
  }
  const rect = el.getBoundingClientRect();
  return { ok: true, width: rect.width, height: rect.height };
});

const statusText = extract((state) => {
  return state.document.getElementById("status")?.textContent ?? "";
});

export const canvasMountsQuickly = eventually(
  () => canvasSize.current.ok && canvasSize.current.width > 0 && canvasSize.current.height > 0,
).within(3, "seconds");

export const canvasNeverCollapses = always(() => {
  const c = canvasSize.current;
  return !c.ok || (c.width > 0 && c.height > 0);
});

export const appBootsWithNodeCounter = eventually(() =>
  statusText.current.includes("nodes:"),
).within(3, "seconds");

export const statusNeverCorrupt = always(() => {
  const text = statusText.current;
  return !text.includes("NaN") && !text.includes("undefined");
});
