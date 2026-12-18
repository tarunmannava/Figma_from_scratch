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

function createMockSocketPair() {
  const sentFrames = [];
  const listeners = {
    open: new Set(),
    message: new Set(),
    close: new Set(),
    error: new Set(),
  };
  let readyState = 0;

  const socket = {
    get readyState() {
      return readyState;
    },
    send(data) {
      sentFrames.push(data);
    },
    close(code = 1000, reason = "closed") {
      readyState = 3;
      for (const fn of listeners.close) {
        fn({ code, reason });
      }
    },
    addEventListener(type, listener) {
      listeners[type]?.add(listener);
    },
  };

  return {
    socket,
    sentFrames,
    open() {
      readyState = 1;
      for (const fn of listeners.open) {
        fn();
      }
    },
    pushMessage(obj) {
      const data = JSON.stringify(obj);
      for (const fn of listeners.message) {
        fn({ data });
      }
    },
  };
}

function createRecordingCanvasCtx() {
  const calls = [];
  const ctx = {
    fillStyle: "",
    strokeStyle: "",
    lineWidth: 1,
    font: "",
    clearRect: (...args) => calls.push(["clearRect", ...args]),
    fillRect: (...args) => calls.push(["fillRect", ...args]),
    strokeRect: (...args) => calls.push(["strokeRect", ...args]),
    save: () => calls.push(["save"]),
    restore: () => calls.push(["restore"]),
    scale: (...args) => calls.push(["scale", ...args]),
    translate: (...args) => calls.push(["translate", ...args]),
    beginPath: () => calls.push(["beginPath"]),
    closePath: () => calls.push(["closePath"]),
    moveTo: (...args) => calls.push(["moveTo", ...args]),
    lineTo: (...args) => calls.push(["lineTo", ...args]),
    ellipse: (...args) => calls.push(["ellipse", ...args]),
    fill: () => calls.push(["fill"]),
    stroke: () => calls.push(["stroke"]),
    setLineDash: (dash) => calls.push(["setLineDash", dash]),
    rect: (...args) => calls.push(["rect", ...args]),
    clip: () => calls.push(["clip"]),
    measureText: (text) => ({ width: text.length * 7 }),
    fillText: (text, x, y) => calls.push(["fillText", text, x, y, ctx.font]),
  };
  return { ctx, calls };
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
  const syncTmp = await bundleModule("../../src/bridge/sync.ts", "presence_sync");
  const engineTmp = await bundleModule("../../src/bridge/engine.ts", "presence_engine");
  const rendererTmp = await bundleModule("../../src/renderer/canvas2d.ts", "presence_renderer");

  try {
    const [{ CollabSyncClient }, { CanvasBridge }, { renderScene }] = await Promise.all([
      import(pathToFileURL(syncTmp).href),
      import(pathToFileURL(engineTmp).href),
      import(pathToFileURL(rendererTmp).href),
    ]);

    const bridge = CanvasBridge.createWithSyncWasm(1);
    const initialHash = bridge.projectStateHash("proj-1");
    assert.equal(bridge.projectSaveStatus("proj-1"), "Saved");

    const sockets = new Map();
    const sync = new CollabSyncClient(bridge, {
      baseUrl: "http://127.0.0.1:8787",
      token: "tok-test",
      fetchFn: async () =>
        new Response(JSON.stringify({ projects: [] }), {
          status: 200,
          headers: { "Content-Type": "application/json" },
        }),
      webSocketFactory: (url) => {
        const pair = createMockSocketPair();
        sockets.set(url, pair);
        queueMicrotask(() => pair.open());
        return pair.socket;
      },
    });

    // Sending presence while disconnected returns false and never marks SaveError.
    assert.equal(sync.sendPresence("proj-1", { x: 10, y: 20 }), false);
    assert.equal(bridge.projectSaveStatus("proj-1"), "Saved");

    await sync.connectProject("proj-1");
    const wsPair = sockets.get("ws://127.0.0.1:8787/ws/v1/projects/proj-1?token=tok-test");
    assert.ok(wsPair);

    // Non-finite cursor coordinates are rejected without sending.
    assert.equal(sync.sendPresence("proj-1", { x: Number.NaN, y: 20 }), false);
    assert.equal(wsPair.sentFrames.length, 0);

    // Valid presence sends ephemeral frame and keeps SaveStatus Saved and stateHash identical.
    assert.equal(
      sync.sendPresence("proj-1", {
        x: 112.5,
        y: 64.25,
        selectedId: { client: 1, seq: 1 },
      }),
      true,
    );
    assert.equal(wsPair.sentFrames.length, 1);
    assert.deepEqual(JSON.parse(wsPair.sentFrames[0]), {
      kind: "presence",
      x: 112.5,
      y: 64.25,
      selected_id: { client: 1, seq: 1 },
    });
    assert.equal(bridge.projectSaveStatus("proj-1"), "Saved");
    assert.equal(bridge.projectStateHash("proj-1"), initialHash);

    // Incoming remote presence updates remotePresence deterministically, ignoring cross-project frames.
    wsPair.pushMessage({
      kind: "presence",
      project_id: "proj-other",
      client_id: 99,
      user_id: "intruder",
      x: 0,
      y: 0,
      selected_id: null,
    });
    assert.equal(sync.getRemotePresence("proj-1").length, 0);

    wsPair.pushMessage({
      kind: "presence",
      project_id: "proj-1",
      client_id: 30,
      user_id: "viewer",
      x: 55,
      y: 75,
      selected_id: null,
    });
    wsPair.pushMessage({
      kind: "presence",
      project_id: "proj-1",
      client_id: 20,
      user_id: "editor",
      x: 35,
      y: 45,
      selected_id: { client: 1, seq: 1 },
    });
    assert.equal(bridge.projectSaveStatus("proj-1"), "Saved");
    assert.equal(bridge.projectStateHash("proj-1"), initialHash);

    const cursors = sync.getRemotePresence("proj-1");
    assert.deepEqual(
      cursors.map((c) => c.client_id),
      [20, 30],
    );

    // Render scene with remote cursors and selection outline.
    const { ctx, calls } = createRecordingCanvasCtx();
    const nodes = [
      {
        id: { client: 1, seq: 1 },
        kind: "Rectangle",
        bounds: { x: 20, y: 30, width: 100, height: 80 },
        z_index: 1,
      },
    ];
    renderScene(
      ctx,
      800,
      600,
      { panX: 0, panY: 0, zoom: 1 },
      nodes,
      null,
      cursors,
    );
    assert.ok(calls.some((c) => c[0] === "setLineDash"));
    assert.ok(calls.some((c) => c[0] === "fillText" && c[1] === "editor"));
    assert.ok(calls.some((c) => c[0] === "fillText" && c[1] === "viewer"));

    // Document text must track camera zoom: Text nodes wrap in world units
    // and frame names use a world-unit font at every zoom (no 1/zoom
    // counter-scaling), so effective on-screen size = font * zoom.
    const zoomNodes = [
      {
        id: { client: 1, seq: 10 },
        kind: "Frame",
        name: "Screen",
        bounds: { x: 0, y: 100, width: 200, height: 100 },
        z_index: 1,
      },
      {
        id: { client: 1, seq: 11 },
        kind: "Text",
        name: "Copy",
        text: "alpha beta gamma",
        bounds: { x: 0, y: 100, width: 35, height: 60 },
        z_index: 2,
        font_size: 10,
        font_weight: 500,
        align: "Left",
      },
    ];
    for (const zoom of [2, 0.5]) {
      const zoomRender = createRecordingCanvasCtx();
      renderScene(zoomRender.ctx, 800, 600, { panX: 0, panY: 0, zoom }, zoomNodes, null, []);
      assert.ok(
        zoomRender.calls.some((c) => c[0] === "scale" && c[1] === zoom && c[2] === zoom),
      );
      const label = zoomRender.calls.find((c) => c[0] === "fillText" && c[1] === "Screen");
      assert.deepEqual(label, ["fillText", "Screen", 0, 94, "600 12px sans-serif"]);
      const lines = zoomRender.calls.filter(
        (c) => c[0] === "fillText" && ["alpha", "beta", "gamma"].includes(c[1]),
      );
      assert.deepEqual(
        lines.map((c) => [c[1], c[2], c[3], c[4]]),
        [
          ["alpha", 0, 100, "500 10px sans-serif"],
          ["beta", 0, 112, "500 10px sans-serif"],
          ["gamma", 0, 124, "500 10px sans-serif"],
        ],
      );
    }

    // presence_leave removes only the leaving client.
    wsPair.pushMessage({
      kind: "presence_leave",
      project_id: "proj-1",
      client_id: 20,
    });
    assert.deepEqual(
      sync.getRemotePresence("proj-1").map((c) => c.client_id),
      [30],
    );

    // Disconnect clears remaining ephemeral cursors without touching SaveStatus.
    sync.disconnectProject("proj-1");
    assert.equal(sync.getRemotePresence("proj-1").length, 0);
    assert.equal(bridge.projectSaveStatus("proj-1"), "Saved");

    sync.dispose();
    console.log("[PASS] Ephemeral presence sync & Canvas2D cursor rendering contract verified.");
  } finally {
    rmSync(syncTmp, { force: true });
    rmSync(engineTmp, { force: true });
    rmSync(rendererTmp, { force: true });
  }
}

await main();
