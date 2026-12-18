import type { Camera, NodeId, VisibleNode } from "../bridge/protocol";

export function renderScene(
  ctx: CanvasRenderingContext2D,
  width: number,
  height: number,
  camera: Camera,
  nodes: readonly VisibleNode[],
  selectedId: NodeId | null,
): void {
  ctx.clearRect(0, 0, width, height);
  ctx.fillStyle = "#111113";
  ctx.fillRect(0, 0, width, height);

  ctx.save();
  ctx.scale(camera.zoom, camera.zoom);
  ctx.translate(-camera.panX, -camera.panY);

  drawGrid(ctx, width, height, camera);

  for (const node of nodes) {
    const { x, y, width: w, height: h } = node.bounds;
    const isSelected =
      selectedId !== null &&
      selectedId.client === node.id.client &&
      selectedId.seq === node.id.seq;

    ctx.fillStyle = node.kind === "Ellipse" ? "#3b82f6" : "#10b981";
    ctx.strokeStyle = isSelected ? "#f3f4f6" : "#2c2c34";
    ctx.lineWidth = (isSelected ? 2.5 : 1.25) / camera.zoom;

    if (node.kind === "Ellipse") {
      ctx.beginPath();
      ctx.ellipse(x + w / 2, y + h / 2, w / 2, h / 2, 0, 0, Math.PI * 2);
      ctx.fill();
      ctx.stroke();
    } else {
      ctx.fillRect(x, y, w, h);
      ctx.strokeRect(x, y, w, h);
    }

    if (isSelected) {
      const pad = 2 / camera.zoom;
      ctx.strokeStyle = "#3b82f6";
      ctx.lineWidth = 1.5 / camera.zoom;
      ctx.strokeRect(x - pad, y - pad, w + pad * 2, h + pad * 2);

      const handleSize = 8 / camera.zoom;
      ctx.fillStyle = "#f3f4f6";
      ctx.fillRect(
        x + w - handleSize / 2,
        y + h - handleSize / 2,
        handleSize,
        handleSize,
      );
      ctx.strokeRect(
        x + w - handleSize / 2,
        y + h - handleSize / 2,
        handleSize,
        handleSize,
      );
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

  ctx.strokeStyle = "#1c1c21";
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
