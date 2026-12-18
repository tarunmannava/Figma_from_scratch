import assert from "node:assert/strict";
import { createHash, randomBytes } from "node:crypto";
import { readFileSync, rmSync, writeFileSync } from "node:fs";
import http from "node:http";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import * as esbuild from "esbuild";
import { CanvasEngine, initSync } from "../../pkg/canvas_wasm.js";

const WS_GUID = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
const MAX_WS_FRAME_BYTES = 64 * 1024;
const PROJECT_ID_RE = /^[A-Za-z0-9_-]{1,64}$/;

const here = dirname(fileURLToPath(import.meta.url));
const wasmBytes = readFileSync(resolve(here, "../../pkg/canvas_wasm_bg.wasm"));
initSync({ module: wasmBytes });

function encodeWsFrame(opcode, payloadBuf, masked) {
  const len = payloadBuf.length;
  const headerBytes = [0x80 | opcode];
  if (len < 126) {
    headerBytes.push((masked ? 0x80 : 0x00) | len);
  } else if (len <= 0xffff) {
    headerBytes.push((masked ? 0x80 : 0x00) | 126, (len >> 8) & 0xff, len & 0xff);
  } else {
    throw new Error("Frame exceeds 64 KiB test limit");
  }
  const header = Buffer.from(headerBytes);
  if (!masked) {
    return Buffer.concat([header, payloadBuf]);
  }
  const maskKey = randomBytes(4);
  const maskedPayload = Buffer.allocUnsafe(len);
  for (let i = 0; i < len; i++) {
    maskedPayload[i] = payloadBuf[i] ^ maskKey[i % 4];
  }
  return Buffer.concat([header, maskKey, maskedPayload]);
}

function attachWsFrameDecoder(socket, onText, onClose) {
  let buf = Buffer.alloc(0);
  socket.on("data", (chunk) => {
    buf = Buffer.concat([buf, chunk]);
    while (buf.length >= 2) {
      const b0 = buf[0];
      const b1 = buf[1];
      const opcode = b0 & 0x0f;
      const isMasked = (b1 & 0x80) !== 0;
      let len = b1 & 0x7f;
      let offset = 2;

      if (len === 126) {
        if (buf.length < 4) return;
        len = buf.readUInt16BE(2);
        offset = 4;
      } else if (len === 127) {
        if (buf.length < 10) return;
        len = Number(buf.readBigUInt64BE(2));
        offset = 10;
      }

      const maskOffset = isMasked ? 4 : 0;
      const total = offset + maskOffset + len;
      if (buf.length < total) return;

      const payload = Buffer.allocUnsafe(len);
      if (isMasked) {
        const mask = buf.subarray(offset, offset + 4);
        const raw = buf.subarray(offset + 4, total);
        for (let i = 0; i < len; i++) {
          payload[i] = raw[i] ^ mask[i % 4];
        }
      } else {
        buf.copy(payload, 0, offset, total);
      }

      buf = buf.subarray(total);

      if (opcode === 0x8) {
        onClose();
        return;
      }
      if (opcode === 0x9) {
        socket.write(encodeWsFrame(0x0a, payload, false));
        continue;
      }
      if (opcode === 0x1) {
        onText(payload.toString("utf8"));
      }
    }
  });
}

function createNodeWebSocketFactory(origin) {
  return (url, token) => {
    const parsed = new URL(url);
    const key = randomBytes(16).toString("base64");
    const listeners = {
      open: new Set(),
      message: new Set(),
      close: new Set(),
      error: new Set(),
    };
    let readyState = 0;
    let rawSocket = null;
    let closedEmitted = false;

    const emitClose = (code, reason) => {
      if (closedEmitted) return;
      closedEmitted = true;
      readyState = 3;
      for (const fn of listeners.close) {
        fn({ code, reason });
      }
    };

    const req = http.request({
      host: parsed.hostname,
      port: Number(parsed.port),
      path: `${parsed.pathname}${parsed.search}`,
      method: "GET",
      headers: {
        Connection: "Upgrade",
        Upgrade: "websocket",
        "Sec-WebSocket-Version": "13",
        "Sec-WebSocket-Key": key,
        Authorization: `Bearer ${token}`,
        Origin: origin,
      },
    });

    req.on("upgrade", (_res, socket) => {
      rawSocket = socket;
      readyState = 1;
      attachWsFrameDecoder(
        socket,
        (text) => {
          for (const fn of listeners.message) {
            fn({ data: text });
          }
        },
        () => emitClose(1000, "remote close"),
      );
      socket.on("close", () => emitClose(1006, "socket closed"));
      socket.on("error", () => {
        for (const fn of listeners.error) {
          fn();
        }
      });
      for (const fn of listeners.open) {
        fn();
      }
    });

    req.on("response", (res) => {
      readyState = 3;
      for (const fn of listeners.error) {
        fn();
      }
      emitClose(1008, `HTTP ${res.statusCode ?? 403}`);
      res.resume();
    });

    req.on("error", () => {
      readyState = 3;
      for (const fn of listeners.error) {
        fn();
      }
      emitClose(1006, "request error");
    });

    req.end();

    return {
      get readyState() {
        return readyState;
      },
      send(data) {
        if (readyState !== 1 || !rawSocket) {
          throw new Error("WebSocket is not open");
        }
        rawSocket.write(encodeWsFrame(0x1, Buffer.from(data, "utf8"), true));
      },
      close(code = 1000, reason = "closed") {
        if (readyState === 3) return;
        readyState = 3;
        if (rawSocket) {
          if (!rawSocket.destroyed) {
            rawSocket.write(encodeWsFrame(0x8, Buffer.alloc(0), true));
            rawSocket.destroy();
          }
        }
        emitClose(code, reason);
      },
      addEventListener(type, listener) {
        listeners[type]?.add(listener);
      },
    };
  };
}

function startCollabTestServer() {
  const serverEngine = new CanvasEngine(0n);
  const headSeqs = new Map();
  const projectOps = new Map();
  const projectSnapshots = new Map();
  const rooms = new Map();
  const tokens = new Map([
    ["tok-alice", { userId: "alice", clientId: 10, roles: new Map() }],
    ["tok-bob", { userId: "bob", clientId: 20, roles: new Map([["proj-a", "Editor"]]) }],
    ["tok-viewer", { userId: "viewer", clientId: 30, roles: new Map([["proj-a", "Viewer"]]) }],
  ]);

  const control = {
    forceDropWs: false,
    mismatchedAckHash: null,
    failHttpSave: false,
  };

  const jsonResp = (res, status, body) => {
    const raw = JSON.stringify(body);
    res.writeHead(status, {
      "Content-Type": "application/json",
      "Content-Length": Buffer.byteLength(raw),
    });
    res.end(raw);
  };

  const authenticate = (req) => {
    const auth = req.headers.authorization;
    if (typeof auth !== "string" || !auth.startsWith("Bearer ")) {
      return null;
    }
    const token = auth.slice("Bearer ".length).trim();
    const session = tokens.get(token);
    return session ? { token, session } : null;
  };

  const getProjectSummary = (projectId) => {
    const list = JSON.parse(serverEngine.list_projects_json());
    return list.find((p) => p.id === projectId) ?? null;
  };

  const server = http.createServer((req, res) => {
    const auth = authenticate(req);
    if (!auth) {
      jsonResp(res, 401, { error: { code: "invalid_token", message: "unauthorized" } });
      return;
    }
    const urlPath = (req.url ?? "/").split("?")[0];
    const chunks = [];
    req.on("data", (c) => chunks.push(c));
    req.on("end", () => {
      const rawBody = Buffer.concat(chunks).toString("utf8");
      if (req.method === "GET" && urlPath === "/api/v1/session") {
        jsonResp(res, 200, {
          user_id: auth.session.userId,
          client_id: auth.session.clientId,
        });
        return;
      }
      if (req.method === "GET" && urlPath === "/api/v1/projects") {
        const all = JSON.parse(serverEngine.list_projects_json());
        const visible = all.filter((p) => auth.session.roles.has(p.id));
        jsonResp(res, 200, { projects: visible });
        return;
      }

      if (req.method === "POST" && urlPath === "/api/v1/projects") {
        const body = JSON.parse(rawBody);
        if (!PROJECT_ID_RE.test(body.id)) {
          jsonResp(res, 400, { error: { code: "invalid_project_id", message: "bad id" } });
          return;
        }
        const summary = JSON.parse(serverEngine.create_project_json(body.id, body.name));
        auth.session.roles.set(summary.id, "Owner");
        headSeqs.set(summary.id, 0);
        jsonResp(res, 201, { ...summary, save_status: "Saved" });
        return;
      }

      const snapMatch = /^\/api\/v1\/projects\/([^/]+)\/snapshots$/.exec(urlPath);
      if (req.method === "POST" && snapMatch) {
        const pid = decodeURIComponent(snapMatch[1]);
        const role = auth.session.roles.get(pid);
        if (!role) {
          jsonResp(res, 403, { error: { code: "cross_project_forbidden", message: "denied" } });
          return;
        }
        if (role === "Viewer") {
          jsonResp(res, 403, { error: { code: "viewer_read_only", message: "read only" } });
          return;
        }
        if (control.failHttpSave) {
          jsonResp(res, 500, { error: { code: "storage_error", message: "forced failure" } });
          return;
        }
        serverEngine.select_project_json(pid);
        const hash = serverEngine.state_hash_hex();
        serverEngine.ack_saved_json(hash);
        jsonResp(res, 201, { version_id: 1, state_hash: hash });
        return;
      }

      const compactMatch = /^\/api\/v1\/projects\/([^/]+)\/compact$/.exec(urlPath);
      if (req.method === "POST" && compactMatch) {
        const pid = decodeURIComponent(compactMatch[1]);
        const role = auth.session.roles.get(pid);
        if (!role) {
          jsonResp(res, 403, { error: { code: "cross_project_forbidden", message: "denied" } });
          return;
        }
        if (role === "Viewer") {
          jsonResp(res, 403, { error: { code: "viewer_read_only", message: "read only" } });
          return;
        }
        if (!getProjectSummary(pid)) {
          jsonResp(res, 404, { error: { code: "project_not_found", message: "not found" } });
          return;
        }
        serverEngine.select_project_json(pid);
        const snapshot = JSON.parse(serverEngine.export_snapshot_json());
        const pruned = (projectOps.get(pid) ?? []).length;
        projectSnapshots.set(pid, {
          ...snapshot,
          at_seq: headSeqs.get(pid) ?? 0,
          state_hash: serverEngine.state_hash_hex(),
        });
        projectOps.set(pid, []);
        jsonResp(res, 201, {
          version_id: 1,
          state_hash: serverEngine.state_hash_hex(),
          at_op_seq: headSeqs.get(pid) ?? 0,
          pruned_ops: pruned,
        });
        return;
      }

      const projMatch = /^\/api\/v1\/projects\/([^/]+)$/.exec(urlPath);
      if (req.method === "GET" && projMatch) {
        const pid = decodeURIComponent(projMatch[1]);
        if (!auth.session.roles.has(pid)) {
          jsonResp(res, 403, { error: { code: "cross_project_forbidden", message: "denied" } });
          return;
        }
        const summary = getProjectSummary(pid);
        if (!summary) {
          jsonResp(res, 404, { error: { code: "project_not_found", message: "not found" } });
          return;
        }
        serverEngine.select_project_json(pid);
        const visibleNodes = JSON.parse(serverEngine.visible_nodes_json());
        jsonResp(res, 200, {
          project: { ...summary, save_status: "Saved" },
          visible_nodes: visibleNodes,
          ops: projectOps.get(pid) ?? [],
          head_seq: headSeqs.get(pid) ?? 0,
          snapshot: projectSnapshots.get(pid) ?? null,
        });
        return;
      }

      jsonResp(res, 404, { error: { code: "not_found", message: "unknown route" } });
    });
  });

  server.on("upgrade", (req, socket) => {
    const auth = authenticate(req);
    const urlPath = (req.url ?? "/").split("?")[0];
    const wsMatch = /^\/ws\/v1\/projects\/([^/]+)$/.exec(urlPath);
    const pid = wsMatch ? decodeURIComponent(wsMatch[1]) : null;
    const role = pid && auth ? auth.session.roles.get(pid) : null;

    if (control.forceDropWs || !auth || !pid || !role || !getProjectSummary(pid)) {
      socket.write("HTTP/1.1 403 Forbidden\r\nConnection: close\r\n\r\n");
      socket.destroy();
      return;
    }

    const clientKey = req.headers["sec-websocket-key"];
    if (typeof clientKey !== "string") {
      socket.destroy();
      return;
    }
    const accept = createHash("sha1").update(`${clientKey}${WS_GUID}`).digest("base64");
    socket.write(
      [
        "HTTP/1.1 101 Switching Protocols",
        "Upgrade: websocket",
        "Connection: Upgrade",
        `Sec-WebSocket-Accept: ${accept}`,
        "\r\n",
      ].join("\r\n"),
    );

    if (!rooms.has(pid)) {
      rooms.set(pid, new Set());
    }
    const room = rooms.get(pid);
    room.add(socket);

    attachWsFrameDecoder(
      socket,
      (text) => {
        if (Buffer.byteLength(text, "utf8") > MAX_WS_FRAME_BYTES) {
          const err = JSON.stringify({
            error: { code: "frame_too_large", message: "exceeds 64 KiB" },
          });
          socket.write(encodeWsFrame(0x1, Buffer.from(err, "utf8"), false));
          socket.destroy();
          return;
        }
        if (role === "Viewer") {
          const err = JSON.stringify({
            error: { code: "viewer_read_only", message: "viewer cannot write" },
          });
          socket.write(encodeWsFrame(0x1, Buffer.from(err, "utf8"), false));
          return;
        }
        let op;
        try {
          op = JSON.parse(text);
        } catch {
          const err = JSON.stringify({
            error: { code: "invalid_op_json", message: "malformed json" },
          });
          socket.write(encodeWsFrame(0x1, Buffer.from(err, "utf8"), false));
          return;
        }
        if (op?.id?.client !== auth.session.clientId) {
          const err = JSON.stringify({
            error: { code: "client_id_spoofed", message: "op client mismatch" },
          });
          socket.write(encodeWsFrame(0x1, Buffer.from(err, "utf8"), false));
          return;
        }

        const newlyApplied = serverEngine.apply_project_envelope_json(
          JSON.stringify({ project_id: pid, op }),
        );
        if (newlyApplied) {
          const log = projectOps.get(pid) ?? [];
          log.push(op);
          projectOps.set(pid, log);
        }
        serverEngine.select_project_json(pid);
        const realHash = serverEngine.state_hash_hex();
        serverEngine.ack_saved_json(realHash);
        const nextSeq = (headSeqs.get(pid) ?? 0) + (newlyApplied ? 1 : 0);
        headSeqs.set(pid, nextSeq);

        const ackPayload = JSON.stringify({
          kind: "ack",
          project_id: pid,
          head_seq: nextSeq,
          state_hash: control.mismatchedAckHash ?? realHash,
          newly_applied: newlyApplied,
        });
        socket.write(encodeWsFrame(0x1, Buffer.from(ackPayload, "utf8"), false));

        if (newlyApplied) {
          const frame = encodeWsFrame(0x1, Buffer.from(text, "utf8"), false);
          for (const peer of room) {
            if (!peer.destroyed) {
              peer.write(frame);
            }
          }
        }
      },
      () => {
        room.delete(socket);
        socket.end();
      },
    );

    socket.on("close", () => {
      room.delete(socket);
    });
  });

  return {
    server,
    setControl: (next) => Object.assign(control, next),
    dropActiveSockets: (pid) => {
      const room = rooms.get(pid);
      if (!room) return;
      for (const sock of room) {
        sock.destroy();
      }
      room.clear();
    },
  };
}

async function main() {
  const { server, setControl, dropActiveSockets } = startCollabTestServer();
  await new Promise((resolveListen) => server.listen(0, "127.0.0.1", resolveListen));
  const address = server.address();
  assert.ok(address && typeof address === "object");
  const baseUrl = `http://127.0.0.1:${address.port}`;

  const wasmHref = pathToFileURL(resolve(here, "../../pkg/canvas_wasm.js")).href;
  const bundle = await esbuild.build({
    entryPoints: [resolve(here, "sync_scenarios.ts")],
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

  const tmpFile = join(tmpdir(), `sync_scenarios_${process.pid}.mjs`);
  writeFileSync(tmpFile, bundle.outputFiles[0].text, "utf8");

  const timeoutHandle = setTimeout(() => {
    console.error("[FAIL] sync_contract.mjs timed out after 10s");
    process.exit(1);
  }, 10000);
  timeoutHandle.unref();

  try {
    const mod = await import(pathToFileURL(tmpFile).href);
    await mod.runSyncScenarios({
      baseUrl,
      tokenAlice: "tok-alice",
      tokenBob: "tok-bob",
      tokenViewer: "tok-viewer",
      webSocketFactory: createNodeWebSocketFactory("http://127.0.0.1:4173"),
      setServerControl: setControl,
      dropActiveSockets,
      assertEqual: (actual, expected, msg) => assert.deepEqual(actual, expected, msg),
      assertNotEqual: (actual, expected, msg) => assert.notEqual(actual, expected, msg),
      assertTrue: (cond, msg) => assert.ok(cond, msg),
      assertRejects: (fn, msg) => assert.rejects(fn, msg),
    });
    console.log("[PASS] CollabSyncClient + CanvasBridge multi-client sync & SaveStatus contract verified.");
  } finally {
    clearTimeout(timeoutHandle);
    rmSync(tmpFile, { force: true });
    server.closeAllConnections?.();
    await new Promise((resolveClose) => server.close(resolveClose));
  }
}

await main();
