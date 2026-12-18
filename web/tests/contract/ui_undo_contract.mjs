import assert from "node:assert/strict";
import { readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import * as esbuild from "esbuild";
import { initSync } from "../../pkg/canvas_wasm.js";

const here = dirname(fileURLToPath(import.meta.url));
const wasmBytes = readFileSync(resolve(here, "../../pkg/canvas_wasm_bg.wasm"));
initSync({ module: wasmBytes });

function createMockElement(tagName) {
  const listeners = new Map();
  let ownText = "";
  const children = [];

  const el = {
    tagName,
    value: "",
    type: "",
    className: "",
    selected: false,
    disabled: false,
    width: 800,
    height: 600,
    classList: {
      add() {},
      remove() {},
    },
    get textContent() {
      const nested =
        children.length === 0 ? ownText : children.map((c) => c.textContent ?? "").join("");
      return el.value ? `${nested}${el.value}` : nested;
    },
    set textContent(val) {
      children.length = 0;
      ownText = String(val ?? "");
    },
    append(...nodes) {
      children.push(...nodes);
    },
    replaceChildren(...nodes) {
      ownText = "";
      children.length = 0;
      children.push(...nodes);
    },
    getBoundingClientRect() {
      return { left: 0, top: 0, width: 800, height: 600 };
    },
    addEventListener(type, fn) {
      let set = listeners.get(type);
      if (!set) {
        set = new Set();
        listeners.set(type, set);
      }
      set.add(fn);
    },
    dispatchEvent(event) {
      const evt = {
        preventDefault() {},
        ...event,
      };
      for (const fn of listeners.get(event.type) ?? []) {
        fn(evt);
      }
      return true;
    },
  };

  if (tagName === "canvas") {
    const noop = () => {};
    const ctx = {
      fillStyle: "",
      strokeStyle: "",
      lineWidth: 1,
      font: "",
      setTransform: noop,
      clearRect: noop,
      fillRect: noop,
      strokeRect: noop,
      save: noop,
      restore: noop,
      scale: noop,
      translate: noop,
      beginPath: noop,
      closePath: noop,
      moveTo: noop,
      lineTo: noop,
      ellipse: noop,
      fill: noop,
      stroke: noop,
      setLineDash: noop,
      measureText: (t) => ({ width: t.length * 7 }),
      fillText: noop,
    };
    el.getContext = (kind) => (kind === "2d" ? ctx : null);
  }

  return el;
}

function setupMockDomGlobals() {
  const windowListeners = new Map();
  class MockInputElement {}
  class MockTextAreaElement {}

  const mockWindow = {
    location: { search: "" },
    devicePixelRatio: 1,
    addEventListener(type, fn) {
      let set = windowListeners.get(type);
      if (!set) {
        set = new Set();
        windowListeners.set(type, set);
      }
      set.add(fn);
    },
    dispatchEvent(event) {
      const evt = {
        preventDefault() {},
        ...event,
      };
      for (const fn of windowListeners.get(event.type) ?? []) {
        fn(evt);
      }
      return true;
    },
  };

  const mockDocument = {
    createElement(tag) {
      return createMockElement(tag);
    },
    getElementById() {
      return null;
    },
  };

  globalThis.window = mockWindow;
  globalThis.document = mockDocument;
  globalThis.HTMLElement = class HTMLElement {};
  globalThis.HTMLButtonElement = class HTMLButtonElement {};
  globalThis.HTMLSelectElement = class HTMLSelectElement {};
  globalThis.HTMLInputElement = MockInputElement;
  globalThis.HTMLTextAreaElement = MockTextAreaElement;

  return { mockWindow };
}

async function bundleModule(entryRelPath, tag) {
  const wasmHref = pathToFileURL(resolve(here, "../../pkg/canvas_wasm.js")).href;
  const bundle = await esbuild.build({
    entryPoints: [resolve(here, entryRelPath)],
    bundle: true,
    write: false,
    format: "esm",
    platform: "browser",
    plugins: [
      {
        name: "external-wasm-pkg",
        setup(build) {
          build.onResolve({ filter: /canvas_wasm\.js$/ }, () => ({
            path: wasmHref,
            external: true,
          }));
        },
      },
    ],
  });
  const tmpFile = join(tmpdir(), `${tag}_${process.pid}.mjs`);
  writeFileSync(tmpFile, bundle.outputFiles[0].text, "utf8");
  return tmpFile;
}

async function main() {
  const { mockWindow } = setupMockDomGlobals();
  const appTmp = await bundleModule("../../src/ui/app.ts", "ui_undo_app");
  const engineTmp = await bundleModule("../../src/bridge/engine.ts", "ui_undo_engine");

  try {
    const [{ mountCanvasApp }, { CanvasBridge }] = await Promise.all([
      import(pathToFileURL(appTmp).href),
      import(pathToFileURL(engineTmp).href),
    ]);

    const bridge = CanvasBridge.createWithSyncWasm(1);
    const dom = {
      canvas: createMockElement("canvas"),
      statusEl: createMockElement("div"),
      saveStatusEl: createMockElement("div"),
      zoomEl: createMockElement("span"),
      layersEl: createMockElement("ul"),
      inspectorEl: createMockElement("div"),
      projectSelectEl: createMockElement("select"),
      newProjectButton: createMockElement("button"),
      saveButton: createMockElement("button"),
      rectButton: createMockElement("button"),
      ellipseButton: createMockElement("button"),
      undoButton: createMockElement("button"),
      redoButton: createMockElement("button"),
    };

    mountCanvasApp(bridge, dom);

    // 1. Create a rectangle via UI button (x=28, y=24, w=140, h=90).
    dom.rectButton.dispatchEvent({ type: "click" });
    assert.deepEqual(bridge.snapshot().nodes[0].bounds, {
      x: 28,
      y: 24,
      width: 140,
      height: 90,
    });
    assert.equal(bridge.undoDepth(), 1);
    assert.ok(dom.inspectorEl.textContent.includes("X28Y24W140H90"));

    // 2. Multi-pointermove drag must group into ONE undoable gesture.
    dom.canvas.dispatchEvent({ type: "pointerdown", clientX: 140, clientY: 140 });
    mockWindow.dispatchEvent({ type: "pointermove", clientX: 160, clientY: 155 });
    mockWindow.dispatchEvent({ type: "pointermove", clientX: 185, clientY: 170 });
    mockWindow.dispatchEvent({ type: "pointermove", clientX: 210, clientY: 195 });
    mockWindow.dispatchEvent({ type: "pointerup", clientX: 210, clientY: 195 });

    assert.deepEqual(bridge.snapshot().nodes[0].bounds, {
      x: 98,
      y: 79,
      width: 140,
      height: 90,
    });
    assert.equal(bridge.undoDepth(), 2);
    assert.ok(dom.inspectorEl.textContent.includes("X98Y79W140H90"));

    // Visible Undo button reverts the same grouped drag as Cmd+Z.
    assert.equal(dom.undoButton.disabled, false);
    dom.undoButton.dispatchEvent({ type: "click" });
    assert.deepEqual(bridge.snapshot().nodes[0].bounds, {
      x: 28,
      y: 24,
      width: 140,
      height: 90,
    });
    assert.equal(dom.redoButton.disabled, false);
    dom.redoButton.dispatchEvent({ type: "click" });
    assert.deepEqual(bridge.snapshot().nodes[0].bounds, {
      x: 98,
      y: 79,
      width: 140,
      height: 90,
    });

    // Single Cmd+Z reverts entire multi-pointermove drag back to (28, 24).
    mockWindow.dispatchEvent({
      type: "keydown",
      key: "z",
      metaKey: true,
      ctrlKey: false,
      shiftKey: false,
      altKey: false,
    });
    assert.deepEqual(bridge.snapshot().nodes[0].bounds, {
      x: 28,
      y: 24,
      width: 140,
      height: 90,
    });
    assert.equal(bridge.undoDepth(), 1);
    assert.ok(dom.inspectorEl.textContent.includes("X28Y24W140H90"));

    // Cmd+Shift+Z redoes back to (98, 79).
    mockWindow.dispatchEvent({
      type: "keydown",
      key: "z",
      metaKey: true,
      ctrlKey: false,
      shiftKey: true,
      altKey: false,
    });
    assert.deepEqual(bridge.snapshot().nodes[0].bounds, {
      x: 98,
      y: 79,
      width: 140,
      height: 90,
    });

    // Single Ctrl+Z also reverts entire drag back to (28, 24).
    mockWindow.dispatchEvent({
      type: "keydown",
      key: "z",
      metaKey: false,
      ctrlKey: true,
      shiftKey: false,
      altKey: false,
    });
    assert.deepEqual(bridge.snapshot().nodes[0].bounds, {
      x: 28,
      y: 24,
      width: 140,
      height: 90,
    });

    // Ctrl+Y redoes back to (98, 79).
    mockWindow.dispatchEvent({
      type: "keydown",
      key: "y",
      metaKey: false,
      ctrlKey: true,
      shiftKey: false,
      altKey: false,
    });
    assert.deepEqual(bridge.snapshot().nodes[0].bounds, {
      x: 98,
      y: 79,
      width: 140,
      height: 90,
    });

    // 3. Interleaved pointerdown without pointerup/pointercancel must NOT leak tx_depth.
    dom.canvas.dispatchEvent({ type: "pointerdown", clientX: 200, clientY: 180 });
    mockWindow.dispatchEvent({ type: "pointermove", clientX: 220, clientY: 200 });
    assert.deepEqual(bridge.snapshot().nodes[0].bounds, {
      x: 118,
      y: 99,
      width: 140,
      height: 90,
    });
    // Second pointerdown arrives before any pointerup/pointercancel:
    dom.canvas.dispatchEvent({ type: "pointerdown", clientX: 220, clientY: 200 });
    mockWindow.dispatchEvent({ type: "pointermove", clientX: 235, clientY: 225 });
    mockWindow.dispatchEvent({ type: "pointerup", clientX: 235, clientY: 225 });

    assert.deepEqual(bridge.snapshot().nodes[0].bounds, {
      x: 133,
      y: 124,
      width: 140,
      height: 90,
    });

    // One Cmd+Z reverts only the second drag (back to 118, 99).
    mockWindow.dispatchEvent({
      type: "keydown",
      key: "z",
      metaKey: true,
      ctrlKey: false,
      shiftKey: false,
      altKey: false,
    });
    assert.deepEqual(bridge.snapshot().nodes[0].bounds, {
      x: 118,
      y: 99,
      width: 140,
      height: 90,
    });

    // Next Cmd+Z reverts the first interrupted drag (back to 98, 79).
    mockWindow.dispatchEvent({
      type: "keydown",
      key: "z",
      metaKey: true,
      ctrlKey: false,
      shiftKey: false,
      altKey: false,
    });
    assert.deepEqual(bridge.snapshot().nodes[0].bounds, {
      x: 98,
      y: 79,
      width: 140,
      height: 90,
    });

    console.log("[PASS] mountCanvasApp multi-pointermove undo/redo & tx_depth guard verified.");
  } finally {
    rmSync(appTmp, { force: true });
    rmSync(engineTmp, { force: true });
  }
}

await main();
