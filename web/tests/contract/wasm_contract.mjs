import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { CanvasEngine, initSync } from "../../pkg/canvas_wasm.js";

const here = dirname(fileURLToPath(import.meta.url));
const wasmBytes = readFileSync(resolve(here, "../../pkg/canvas_wasm_bg.wasm"));
initSync({ module: wasmBytes });

const engineA = new CanvasEngine(1n);
const engineB = new CanvasEngine(2n);

const createCmd = {
  CreateNode: {
    kind: "Rectangle",
    x: 20,
    y: 40,
    width: 120,
    height: 80,
    z_index: 1,
  },
};

const opJson = engineA.dispatch_command_json(JSON.stringify(createCmd));
assert.equal(engineB.apply_remote_op_json(opJson), true);
assert.equal(engineB.apply_remote_op_json(opJson), false);
assert.equal(engineA.state_hash_hex(), engineB.state_hash_hex());
assert.match(engineA.state_hash_hex(), /^[0-9a-f]{16}$/);

const visible = JSON.parse(engineB.visible_nodes_json());
assert.equal(visible.length, 1);
assert.equal(visible[0].kind, "Rectangle");
assert.deepEqual(visible[0].bounds, { x: 20, y: 40, width: 120, height: 80 });

const hit = JSON.parse(engineB.hit_test_screen_json(0, 0, 1, 50, 60));
assert.deepEqual(hit, { client: 1, seq: 1 });

assert.throws(() => {
  engineA.dispatch_command_json(
    JSON.stringify({
      CreateNode: {
        kind: "Ellipse",
        x: 0,
        y: 0,
        width: -10,
        height: 20,
        z_index: 2,
      },
    }),
  );
});

console.log("[PASS] WASM <-> TS protocol contract verified.");
