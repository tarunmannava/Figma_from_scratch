import { CanvasBridge } from "../../src/bridge/engine";
import type { SaveStatus } from "../../src/bridge/protocol";
import { CollabSyncClient, type WebSocketFactory } from "../../src/bridge/sync";

export interface ServerControlState {
  forceDropWs?: boolean;
  mismatchedAckHash?: string | null;
  failHttpSave?: boolean;
}

export interface SyncScenarioContext {
  baseUrl: string;
  tokenAlice: string;
  tokenBob: string;
  tokenViewer: string;
  webSocketFactory: WebSocketFactory;
  setServerControl: (ctrl: ServerControlState) => void;
  dropActiveSockets: (projectId: string) => void;
  assertEqual: <T>(actual: T, expected: T, msg?: string) => void;
  assertNotEqual: <T>(actual: T, expected: T, msg?: string) => void;
  assertTrue: (cond: boolean, msg?: string) => void;
  assertRejects: (fn: () => Promise<unknown>, msg?: string) => Promise<void>;
}

function waitForCondition(
  syncClients: CollabSyncClient[],
  predicate: () => boolean,
  description: string,
): Promise<void> {
  if (predicate()) {
    return Promise.resolve();
  }
  return new Promise<void>((resolve, reject) => {
    const unsubs: Array<() => void> = [];
    const cleanup = (): void => {
      for (const unsub of unsubs) {
        unsub();
      }
    };
    const check = (): void => {
      try {
        if (predicate()) {
          cleanup();
          resolve();
        }
      } catch (err) {
        cleanup();
        reject(err instanceof Error ? err : new Error(description));
      }
    };
    for (const client of syncClients) {
      unsubs.push(client.onUpdate(check));
    }
    check();
  });
}

export async function runSyncScenarios(ctx: SyncScenarioContext): Promise<void> {
  const {
    baseUrl,
    tokenAlice,
    tokenBob,
    tokenViewer,
    webSocketFactory,
    setServerControl,
    dropActiveSockets,
    assertEqual,
    assertNotEqual,
    assertTrue,
    assertRejects,
  } = ctx;

  // 1. Unauthenticated token is rejected on /api/v1/projects
  const bridgeUnauth = CanvasBridge.createWithSyncWasm(999);
  const syncUnauth = new CollabSyncClient(bridgeUnauth, {
    baseUrl,
    token: "invalid-token",
    webSocketFactory,
  });
  await assertRejects(() => syncUnauth.listProjects(), "invalid token must fail /api/v1/projects");
  syncUnauth.dispose();

  // 2. Alice creates proj-a and proj-b, populates proj-b, and keeps it isolated
  const bridgeAlice = CanvasBridge.createWithSyncWasm(10);
  const syncAlice = new CollabSyncClient(bridgeAlice, {
    baseUrl,
    token: tokenAlice,
    webSocketFactory,
  });

  const projA = await syncAlice.createProject("proj-a", "Alpha");
  assertEqual(projA.id, "proj-a");
  assertEqual(bridgeAlice.projectSaveStatus("proj-a"), "Saved");

  const projB = await syncAlice.createProject("proj-b", "Beta");
  assertEqual(projB.id, "proj-b");

  bridgeAlice.dispatch({
    CreateNode: {
      kind: "Ellipse",
      x: 200,
      y: 220,
      width: 90,
      height: 90,
      z_index: 1,
    },
  });
  assertEqual(bridgeAlice.projectSaveStatus("proj-b"), "Saving");
  await waitForCondition(
    [syncAlice],
    () => bridgeAlice.projectSaveStatus("proj-b") === "Saved",
    "proj-b saved ack",
  );
  const projBHashBaseline = bridgeAlice.projectStateHash("proj-b");
  assertTrue(projBHashBaseline !== null && projBHashBaseline.length === 16);

  // 3. Bob (Editor on proj-a only) cannot access proj-b over REST or WS
  const bridgeBob = CanvasBridge.createWithSyncWasm(20);
  const syncBob = new CollabSyncClient(bridgeBob, {
    baseUrl,
    token: tokenBob,
    webSocketFactory,
  });
  const bobProjects = await syncBob.listProjects();
  assertEqual(
    bobProjects.map((p) => p.id),
    ["proj-a"],
    "Bob should only list authorized projects",
  );
  await assertRejects(
    () => syncBob.loadProject("proj-b"),
    "Bob must be forbidden from loading proj-b",
  );
  await assertRejects(
    () => syncBob.connectProject("proj-b"),
    "Bob must be forbidden from connecting WS on proj-b",
  );

  // 4. Bob loads proj-a and both clients converge via /ws/v1/projects/proj-a
  await syncBob.loadProject("proj-a");
  bridgeAlice.selectProject("proj-a");

  bridgeAlice.dispatch({
    CreateNode: {
      kind: "Rectangle",
      x: 20,
      y: 30,
      width: 120,
      height: 80,
      z_index: 1,
    },
  });
  assertEqual(bridgeAlice.projectSaveStatus("proj-a"), "Saving");

  await waitForCondition(
    [syncAlice, syncBob],
    () =>
      bridgeAlice.projectSaveStatus("proj-a") === "Saved" &&
      bridgeBob.projectStateHash("proj-a") === bridgeAlice.projectStateHash("proj-a"),
    "Alice and Bob converge after Alice CreateNode",
  );
  assertEqual(bridgeBob.projectSaveStatus("proj-a"), "Saved");
  assertEqual(bridgeBob.snapshot().nodes.length, 1);

  // Bob moves the node created by Alice; Alice converges to Bob's state hash
  bridgeBob.dispatch({
    MoveNode: {
      id: { client: 10, seq: 1 },
      x: 150,
      y: 175,
    },
  });
  assertEqual(bridgeBob.projectSaveStatus("proj-a"), "Saving");

  await waitForCondition(
    [syncAlice, syncBob],
    () =>
      bridgeBob.projectSaveStatus("proj-a") === "Saved" &&
      bridgeAlice.projectStateHash("proj-a") === bridgeBob.projectStateHash("proj-a"),
    "Alice and Bob converge after Bob MoveNode",
  );
  assertEqual(bridgeAlice.snapshot().nodes[0]?.bounds.x, 150);
  assertEqual(bridgeAlice.snapshot().nodes[0]?.bounds.y, 175);
  assertEqual(
    bridgeAlice.projectStateHash("proj-b"),
    projBHashBaseline,
    "proj-b must remain isolated during proj-a edits",
  );

  // 5. Mismatched ack_hash must NOT transition Saving -> Saved
  setServerControl({ mismatchedAckHash: "deadbeefcafebabe" });
  bridgeAlice.dispatch({
    CreateNode: {
      kind: "Ellipse",
      x: 10,
      y: 10,
      width: 40,
      height: 40,
      z_index: 2,
    },
  });
  assertEqual(bridgeAlice.projectSaveStatus("proj-a"), "Saving");
  await waitForCondition(
    [syncAlice],
    () => bridgeAlice.projectSaveStatus("proj-a") !== "Saving",
    "Mismatched ack leaves Saving without becoming Saved",
  );
  const statusAfterMismatch: SaveStatus | null = bridgeAlice.projectSaveStatus("proj-a");
  assertNotEqual(statusAfterMismatch, "Saved", "Mismatched ack_hash must never mark Saved");

  // Clear mismatch and persist via REST snapshot -> Saved
  setServerControl({ mismatchedAckHash: null });
  await waitForCondition(
    [syncBob],
    () => bridgeBob.projectStateHash("proj-a") === bridgeAlice.projectStateHash("proj-a"),
    "Bob catches up on second node",
  );
  const savedSnap = await syncAlice.saveProject("proj-a", "v1");
  assertEqual(savedSnap.activeProject.save_status, "Saved");

  // 6. Disconnect -> SaveError fallback and reconnect recovery
  setServerControl({ forceDropWs: true });
  dropActiveSockets("proj-a");
  await waitForCondition(
    [syncAlice],
    () => syncAlice.getConnectionState("proj-a") === "disconnected",
    "Alice WS disconnected",
  );
  bridgeAlice.dispatch({
    MoveNode: {
      id: { client: 10, seq: 1 },
      x: 240,
      y: 260,
    },
  });
  assertEqual(
    bridgeAlice.projectSaveStatus("proj-a"),
    "SaveError",
    "Local op while disconnected falls back to SaveError",
  );

  // Re-enable server, reconnect Bob to receive broadcasts, and recover Alice via saveProject()
  setServerControl({ forceDropWs: false });
  await syncBob.connectProject("proj-a");
  await syncAlice.saveProject("proj-a", "v2");
  await waitForCondition(
    [syncAlice, syncBob],
    () =>
      bridgeAlice.projectSaveStatus("proj-a") === "Saved" &&
      bridgeBob.projectStateHash("proj-a") === bridgeAlice.projectStateHash("proj-a"),
    "Reconnect flushes queued ops and converges",
  );

  // 7. Adversarial: Viewer cannot mutate & spoofed ClientId is rejected
  const hashBeforeAdversarial = bridgeAlice.projectStateHash("proj-a");
  const bridgeViewer = CanvasBridge.createWithSyncWasm(30);
  const syncViewer = new CollabSyncClient(bridgeViewer, {
    baseUrl,
    token: tokenViewer,
    webSocketFactory,
  });
  await syncViewer.loadProject("proj-a");
  bridgeViewer.dispatch({
    CreateNode: {
      kind: "Rectangle",
      x: 0,
      y: 0,
      width: 50,
      height: 50,
      z_index: 9,
    },
  });
  await waitForCondition(
    [syncViewer],
    () => bridgeViewer.projectSaveStatus("proj-a") === "SaveError",
    "Viewer mutation rejected with SaveError",
  );
  assertTrue(
    syncViewer.getLastError("proj-a")?.includes("viewer_read_only") ?? false,
    "Viewer error must specify viewer_read_only",
  );

  const bridgeSpoof = CanvasBridge.createWithSyncWasm(99);
  const syncSpoof = new CollabSyncClient(bridgeSpoof, {
    baseUrl,
    token: tokenBob,
    webSocketFactory,
  });
  await syncSpoof.loadProject("proj-a");
  bridgeSpoof.dispatch({
    CreateNode: {
      kind: "Rectangle",
      x: 5,
      y: 5,
      width: 30,
      height: 30,
      z_index: 10,
    },
  });
  await waitForCondition(
    [syncSpoof],
    () => bridgeSpoof.projectSaveStatus("proj-a") === "SaveError",
    "Spoofed ClientId rejected with SaveError",
  );
  assertTrue(
    syncSpoof.getLastError("proj-a")?.includes("client_id_spoofed") ?? false,
    "Spoof error must specify client_id_spoofed",
  );

  assertEqual(
    bridgeAlice.projectStateHash("proj-a"),
    hashBeforeAdversarial,
    "Adversarial viewer/spoof attempts must not mutate project hash",
  );
  assertEqual(
    bridgeAlice.projectStateHash("proj-b"),
    projBHashBaseline,
    "proj-b remains completely isolated at end of test",
  );

  syncAlice.dispose();
  syncBob.dispose();
  syncViewer.dispose();
  syncSpoof.dispose();
}
