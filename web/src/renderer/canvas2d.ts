import type { Camera, VisibleNode } from "../bridge/protocol";

/**
 * Pure read-only Canvas2D renderer.
 * Boundary rule: never imports networking, WebSocket, or mutating engine modules.
 */
export function renderScene(
  ctx: CanvasRenderingContext2D,
  width: number,
  height: number,
  camera: Camera,
  nodes: readonly VisibleNode[],
): void {
  ctx.clearRect(0, 0, width, height);
  ctx.fillStyle = "#141416";
  ctx.fillRect(0, 0, width, height);

  ctx.save();
  ctx.scale(camera.zoom, camera.zoom);
  ctx.translate(-camera.panX, -camera.panY);

  drawGrid(ctx, width, height, camera);

  for (const node of nodes) {
    const { x, y, width: w, height: h } = node.bounds;
    ctx.fillStyle = node.kind === "Ellipse" ? "#3b82f6" : "#10b981";
    ctx.strokeStyle = "#e5e7eb";
    ctx.lineWidth = 1.5 / camera.zoom;

    if (node.kind === "Ellipse") {
      ctx.beginPath();
      ctx.ellipse(x + w / 2, y + h / 2, w / 2, h / 2, 0, 0, Math.PI * 2);
      ctx.fill();
      ctx.stroke();
    } else {
      ctx.fillRect(x, y, w, h);
      ctx.strokeRect(x, y, w, h);
    }
  }

  ctx.restore();
}

function drawGrid(
  ctx: CanvasRenderingContext2D,
  width: number,
  height: number,
  camera: Camera,
): void {
  const step = 64;
  const startX = Math.floor(camera.panX / step) * step;
  const endX = camera.panX + width / camera.zoom;
  const startY = Math.floor(camera.panY / step) * step;
  const endY = camera.panY + height / camera.zoom;

  ctx.strokeStyle = "#222228";
  ctx.lineWidth = 1 / camera.zoom;
  ctx.beginPath();

  for (let x = startX; x <= endX; x += step) {
    ctx.moveTo(x, startY);
    ctx.lineTo(x, endY);
  }
  for (let y = startY; y <= endY; y += step) {
    ctx.moveTo(startX, y);
    ctx.lineTo(endX, y);
  }

  ctx.stroke();
}
