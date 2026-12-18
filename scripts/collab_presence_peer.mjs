const token = process.env.COLLAB_DEV_PEER_TOKEN ?? "ffs-bombadil-bob";
const base = "http://127.0.0.1:8787";

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

const sockets = new Map();

function connectProject(projectId) {
  if (sockets.has(projectId)) {
    return;
  }
  const socket = new WebSocket(
    `ws://127.0.0.1:8787/ws/v1/projects/${encodeURIComponent(projectId)}?token=${encodeURIComponent(token)}`,
  );
  sockets.set(projectId, socket);
  socket.addEventListener("open", () => {
    const send = () => {
      if (socket.readyState === WebSocket.OPEN) {
        socket.send(JSON.stringify({ kind: "presence", x: 160, y: 120, selected_id: null }));
      }
    };
    send();
    setInterval(send, 250);
  });
  socket.addEventListener("close", () => {
    sockets.delete(projectId);
  });
}

for (;;) {
  try {
    const response = await fetch(`${base}/api/v1/projects`, {
      headers: { Authorization: `Bearer ${token}` },
    });
    if (response.ok) {
      const body = await response.json();
      const projects = Array.isArray(body.projects) ? body.projects : [];
      for (const project of projects) {
        if (project && typeof project.id === "string") {
          connectProject(project.id);
        }
      }
    }
  } catch {
    // Server may still be starting.
  }
  await sleep(200);
}
