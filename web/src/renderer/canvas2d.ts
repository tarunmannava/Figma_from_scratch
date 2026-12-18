import type { Camera, NodeId, VisibleNode } from "../bridge/protocol";

export interface CollaboratorCursor {
  client_id: number;
  user_id: string;
  x: number;
  y: number;
  selected_id: NodeId | null;
}

const CURSOR_PALETTE = [
  "#f97316",
  "#ec4899",
  "#8b5cf6",
  "#06b6d4",
  "#eab308",
  "#22c55e",
] as const;

export function renderScene(
  ctx: CanvasRenderingContext2D,
  width: number,
  height: number,
  camera: Camera,
  nodes: readonly VisibleNode[],
  selectedId: NodeId | null,
  remoteCursors: readonly CollaboratorCursor[] = [],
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

    ctx.fillStyle =
      node.kind === "Ellipse" ? "#3b82f6" : node.kind === "Frame" ? "rgba(16, 185, 129, 0.12)" : "#10b981";
    ctx.strokeStyle = isSelected ? "#f3f4f6" : node.kind === "Frame" ? "#6b7280" : "#2c2c34";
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

  drawRemotePresence(ctx, camera, nodes, remoteCursors);

  ctx.restore();
}

function cursorColor(clientId: number): string {
  const idx = Math.abs(Math.trunc(clientId)) % CURSOR_PALETTE.length;
  return CURSOR_PALETTE[idx] ?? "#f97316";
}

function drawRemotePresence(
  ctx: CanvasRenderingContext2D,
  camera: Camera,
  nodes: readonly VisibleNode[],
  remoteCursors: readonly CollaboratorCursor[],
): void {
  if (remoteCursors.length === 0) {
    return;
  }
  const invZoom = 1 / Math.max(0.02, camera.zoom);

  for (const cursor of remoteCursors) {
    const color = cursorColor(cursor.client_id);

    if (cursor.selected_id !== null) {
      const target = nodes.find(
        (n) =>
          n.id.client === cursor.selected_id?.client &&
          n.id.seq === cursor.selected_id?.seq,
      );
      if (target) {
        const pad = 4 * invZoom;
        ctx.save();
        ctx.strokeStyle = color;
        ctx.lineWidth = 1.75 * invZoom;
        ctx.setLineDash([4 * invZoom, 3 * invZoom]);
        ctx.strokeRect(
          target.bounds.x - pad,
          target.bounds.y - pad,
          target.bounds.width + pad * 2,
          target.bounds.height + pad * 2,
        );
        ctx.restore();
      }
    }

    if (!Number.isFinite(cursor.x) || !Number.isFinite(cursor.y)) {
      continue;
    }

    const tipX = cursor.x;
    const tipY = cursor.y;
    const arrowW = 12 * invZoom;
    const arrowH = 16 * invZoom;

    ctx.save();
    ctx.beginPath();
    ctx.moveTo(tipX, tipY);
    ctx.lineTo(tipX, tipY + arrowH);
    ctx.lineTo(tipX + arrowW * 0.42, tipY + arrowH * 0.72);
    ctx.lineTo(tipX + arrowW, tipY + arrowH * 0.78);
    ctx.closePath();
    ctx.fillStyle = color;
    ctx.fill();
    ctx.strokeStyle = "#ffffff";
    ctx.lineWidth = 1.25 * invZoom;
    ctx.stroke();

    const label = cursor.user_id.trim() || `User ${cursor.client_id}`;
    const fontSize = 11 * invZoom;
    ctx.font = `600 ${fontSize}px sans-serif`;
    const textWidth = ctx.measureText(label).width;
    const padX = 5 * invZoom;
    const boxH = 16 * invZoom;
    const boxX = tipX + arrowW * 0.75;
    const boxY = tipY + arrowH * 0.7;

    ctx.fillStyle = color;
    ctx.fillRect(boxX, boxY, textWidth + padX * 2, boxH);
    ctx.fillStyle = "#ffffff";
    ctx.fillText(label, boxX + padX, boxY + 12 * invZoom);
    ctx.restore();
  }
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
