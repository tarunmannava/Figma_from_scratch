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

const worldPt = JSON.parse(engineB.screen_to_world_json(10, 20, 2, 100, 120));
assert.deepEqual(worldPt, { x: 60, y: 80 });

// MoveNode & ResizeNode via WASM
const hashBeforeMove = engineA.state_hash_hex();
engineA.dispatch_command_json(
  JSON.stringify({ MoveNode: { id: { client: 1, seq: 1 }, x: 95, y: 115 } }),
);
assert.notEqual(engineA.state_hash_hex(), hashBeforeMove);

const hashBeforeResize = engineA.state_hash_hex();
engineA.dispatch_command_json(
  JSON.stringify({ ResizeNode: { id: { client: 1, seq: 1 }, width: 200, height: 150 } }),
);
assert.notEqual(engineA.state_hash_hex(), hashBeforeResize);
const movedVisible = JSON.parse(engineA.visible_nodes_json());
assert.deepEqual(movedVisible[0].bounds, { x: 95, y: 115, width: 200, height: 150 });

// Multi-project & SaveStatus contract verification
const activeP1 = JSON.parse(engineA.active_project_json());
assert.equal(activeP1.id, "proj-1");
assert.equal(activeP1.save_status, "UnsavedChanges");

const p2 = JSON.parse(engineA.create_project_json("proj-2", "Project 2"));
assert.equal(p2.id, "proj-2");
assert.equal(p2.save_status, "Saved");
assert.equal(p2.node_count, 0);
assert.deepEqual(JSON.parse(engineA.visible_nodes_json()), []);

const backP1 = JSON.parse(engineA.select_project_json("proj-1"));
assert.equal(backP1.node_count, 1);
assert.equal(backP1.save_status, "UnsavedChanges");

engineA.mark_saving();
const savedP1 = JSON.parse(engineA.ack_saved_json(engineA.state_hash_hex()));
assert.equal(savedP1.save_status, "Saved");

const list = JSON.parse(engineA.list_projects_json());
assert.equal(list.length, 2);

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

// Transaction-grouped per-user Undo/Redo contract over WASM
const engineU = new CanvasEngine(10n);
const engineV = new CanvasEngine(20n);
const uCreateOp = engineU.dispatch_command_json(JSON.stringify(createCmd));
assert.equal(engineV.apply_remote_op_json(uCreateOp), true);

engineU.begin_transaction();
for (const [x, y] of [
  [30, 50],
  [55, 75],
  [120, 140],
]) {
  const mv = engineU.dispatch_command_json(
    JSON.stringify({ MoveNode: { id: { client: 10, seq: 1 }, x, y } }),
  );
  assert.equal(engineV.apply_remote_op_json(mv), true);
}
assert.equal(engineU.commit_transaction(), true);
assert.equal(engineU.undo_depth(), 2);

const undoOps = JSON.parse(engineU.undo_json());
assert.equal(undoOps.length, 1);
assert.equal(engineV.apply_remote_op_json(JSON.stringify(undoOps[0])), true);
assert.equal(engineU.state_hash_hex(), engineV.state_hash_hex());
assert.deepEqual(JSON.parse(engineU.visible_nodes_json())[0].bounds, {
  x: 20,
  y: 40,
  width: 120,
  height: 80,
});

// Concurrent remote edit on same register must not be clobbered by Redo
const remoteMove = engineV.dispatch_command_json(
  JSON.stringify({ MoveNode: { id: { client: 10, seq: 1 }, x: 400, y: 420 } }),
);
assert.equal(engineU.apply_remote_op_json(remoteMove), true);
const redoOps = JSON.parse(engineU.redo_json());
assert.equal(redoOps.length, 0);
assert.deepEqual(JSON.parse(engineU.visible_nodes_json())[0].bounds, {
  x: 400,
  y: 420,
  width: 120,
  height: 80,
});

const exported = engineA.export_workspace_json();
const engineR = new CanvasEngine(1n);
engineR.restore_workspace_json(exported);
engineR.select_project_json("proj-1");
const restoredNodes = JSON.parse(engineR.visible_nodes_json());
assert.equal(restoredNodes.length, 1);
engineR.delete_project_json("proj-2");
const remaining = JSON.parse(engineR.list_projects_json());
assert.equal(remaining.some((p) => p.id === "proj-2"), false);

console.log("[PASS] WASM <-> TS protocol contract verified.");
