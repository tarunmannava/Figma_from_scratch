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

  const byId = new Map<string, VisibleNode>();
  for (const node of nodes) {
    byId.set(`${node.id.client}:${node.id.seq}`, node);
  }

  for (const node of nodes) {
    const { x, y, width: w, height: h } = node.bounds;
    const isSelected =
      selectedId !== null &&
      selectedId.client === node.id.client &&
      selectedId.seq === node.id.seq;

    const fill = node.fill || (node.kind === "Ellipse" ? "#3b82f6" : node.kind === "Frame" ? "#ffffff" : node.kind === "Text" ? "#f3f4f6" : "#10b981");
    const stroke = node.stroke || (node.kind === "Frame" ? "#d1d5db" : "#2c2c34");
    const clip = ancestorClip(node, byId);

    ctx.save();
    if (clip) {
      ctx.beginPath();
      ctx.rect(clip.x, clip.y, clip.width, clip.height);
      ctx.clip();
    }

    ctx.fillStyle = fill;
    ctx.strokeStyle = isSelected ? "#f3f4f6" : stroke;
    ctx.lineWidth = Math.max(0, node.stroke_width || 1);

    if (node.kind === "Ellipse") {
      ctx.beginPath();
      ctx.ellipse(x + w / 2, y + h / 2, w / 2, h / 2, 0, 0, Math.PI * 2);
      ctx.fill();
      ctx.stroke();
    } else if (node.kind === "Text") {
      const fontSize = node.font_size > 0 ? node.font_size : 16;
      const weight = node.font_weight || 500;
      ctx.save();
      ctx.beginPath();
      ctx.rect(x, y, w, h);
      ctx.clip();
      ctx.font = `${weight} ${fontSize}px sans-serif`;
      ctx.fillStyle = fill;
      ctx.textAlign = node.align === "Center" ? "center" : "left";
      ctx.textBaseline = "top";
      // Wrap in world units (measured under the same font the glyphs use),
      // so the laid-out text tracks its box at every camera zoom.
      const textX = node.align === "Center" ? x + w / 2 : x;
      const lineHeight = fontSize * 1.2;
      const lines = wrapText(node.text || "Text", w, fontSize, weight);
      for (const [index, line] of lines.entries()) {
        ctx.fillText(line, textX, y + index * lineHeight);
      }
      ctx.restore();
    } else if ((node.radius || 0) <= 0) {
      ctx.fillRect(x, y, w, h);
      ctx.strokeRect(x, y, w, h);
    } else {
      traceRoundRect(ctx, x, y, w, h, node.radius);
      ctx.fill();
      ctx.stroke();
    }

    if (node.kind === "Frame") {
      // Frame names are document content, not screen chrome: keep them in
      // world units so they scale with the frame under camera zoom, like
      // Text nodes. (Selection handles / remote cursors below stay
      // screen-constant on purpose — they are ephemeral UI overlay.)
      const label = node.name || "Screen";
      ctx.font = `600 12px sans-serif`;
      ctx.fillStyle = "#d1d5db";
      ctx.fillText(label, x, y - 6);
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
    ctx.restore();
  }

  drawRemotePresence(ctx, camera, nodes, remoteCursors);

  ctx.restore();
}

// Deterministic estimated glyph widths in em units. Mirrors
// `char_width_em`/`estimated_text_width` in `crates/canvas-core/src/scene.rs`
// exactly, so renderer line breaks always match the heights core layout
// reserves (canvas font metrics vary by platform).
function charWidthEm(ch: string): number {
  if (" .,:;!|'iljI".includes(ch)) {
    return 0.3;
  }
  if ("frt()[]-".includes(ch)) {
    return 0.4;
  }
  if ("mwMW%@".includes(ch)) {
    return 0.88;
  }
  if (ch >= "A" && ch <= "Z") {
    return 0.66;
  }
  if (ch >= "0" && ch <= "9") {
    return 0.56;
  }
  return 0.52;
}

function estimateTextWidth(text: string, fontSize: number, fontWeight: number): number {
  const weightFactor = fontWeight >= 700 ? 1.05 : fontWeight >= 600 ? 1.02 : 1;
  let ems = 0;
  for (const ch of text) {
    ems += charWidthEm(ch);
  }
  return ems * Math.max(1, fontSize) * weightFactor;
}

function wrapText(
  text: string,
  maxWidth: number,
  fontSize: number,
  fontWeight: number,
): string[] {
  const words = text.split(/\s+/).filter((word) => word.length > 0);
  if (words.length === 0) {
    return ["Text"];
  }
  if (!(maxWidth > 0)) {
    return [words.join(" ")];
  }
  const lines: string[] = [];
  let line = "";
  for (const word of words) {
    const candidate = line.length > 0 ? `${line} ${word}` : word;
    if (line.length === 0 || estimateTextWidth(candidate, fontSize, fontWeight) <= maxWidth) {
      line = candidate;
    } else {
      lines.push(line);
      line = word;
    }
  }
  if (line.length > 0) {
    lines.push(line);
  }
  return lines.length > 0 ? lines : ["Text"];
}

function traceRoundRect(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  radius: number,
): void {
  const r = Math.max(0, Math.min(radius, w / 2, h / 2));
  ctx.beginPath();
  ctx.moveTo(x + r, y);
  ctx.arcTo(x + w, y, x + w, y + h, r);
  ctx.arcTo(x + w, y + h, x, y + h, r);
  ctx.arcTo(x, y + h, x, y, r);
  ctx.arcTo(x, y, x + w, y, r);
  ctx.closePath();
}

function ancestorClip(
  node: VisibleNode,
  byId: Map<string, VisibleNode>,
): { x: number; y: number; width: number; height: number } | null {
  let parent = node.parent;
  let clip: { x: number; y: number; width: number; height: number } | null = null;
  const seen = new Set<string>();
  while (parent) {
    const key = `${parent.client}:${parent.seq}`;
    if (seen.has(key)) {
      break;
    }
    seen.add(key);
    const frame = byId.get(key);
    if (!frame) {
      break;
    }
    const next = {
      x: frame.bounds.x,
      y: frame.bounds.y,
      width: frame.bounds.width,
      height: frame.bounds.height,
    };
    clip = clip ? intersectRect(clip, next) : next;
    parent = frame.parent;
  }
  return clip;
}

function intersectRect(
  a: { x: number; y: number; width: number; height: number },
  b: { x: number; y: number; width: number; height: number },
): { x: number; y: number; width: number; height: number } {
  const x = Math.max(a.x, b.x);
  const y = Math.max(a.y, b.y);
  const right = Math.min(a.x + a.width, b.x + b.width);
  const bottom = Math.min(a.y + a.height, b.y + b.height);
  return { x, y, width: Math.max(0, right - x), height: Math.max(0, bottom - y) };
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
