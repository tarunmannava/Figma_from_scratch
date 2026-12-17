import { CanvasBridge } from "../bridge/engine";
import type { Camera } from "../bridge/protocol";
import { renderScene } from "../renderer/canvas2d";

export function mountCanvasApp(
  canvas: HTMLCanvasElement,
  statusEl: HTMLElement,
  rectButton: HTMLButtonElement,
  ellipseButton: HTMLButtonElement,
): void {
  const ctx = canvas.getContext("2d");
  if (!ctx) {
    throw new Error("Canvas2D context unavailable");
  }

  const bridge = new CanvasBridge(1);
  const camera: Camera = { panX: -120, panY: -120, zoom: 1 };
  let zCounter = 1;
  let isPanning = false;
  let lastX = 0;
  let lastY = 0;

  const resize = (): void => {
    const dpr = window.devicePixelRatio || 1;
    canvas.width = Math.floor(window.innerWidth * dpr);
    canvas.height = Math.floor(window.innerHeight * dpr);
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    redraw();
  };

  const redraw = (): void => {
    const snap = bridge.snapshot();
    renderScene(ctx, window.innerWidth, window.innerHeight, camera, snap.nodes);
    statusEl.textContent = `nodes: ${snap.nodes.length} | ${snap.stateHash}`;
  };

  rectButton.addEventListener("click", () => {
    bridge.dispatch({
      CreateNode: {
        kind: "Rectangle",
        x: zCounter * 28,
        y: zCounter * 24,
        width: 140,
        height: 90,
        z_index: zCounter++,
      },
    });
    redraw();
  });

  ellipseButton.addEventListener("click", () => {
    bridge.dispatch({
      CreateNode: {
        kind: "Ellipse",
        x: zCounter * 32,
        y: zCounter * 18,
        width: 110,
        height: 110,
        z_index: zCounter++,
      },
    });
    redraw();
  });

  canvas.addEventListener("pointerdown", (e) => {
    isPanning = true;
    lastX = e.clientX;
    lastY = e.clientY;
  });

  window.addEventListener("pointermove", (e) => {
    if (!isPanning) return;
    const dx = e.clientX - lastX;
    const dy = e.clientY - lastY;
    lastX = e.clientX;
    lastY = e.clientY;
    camera.panX -= dx / camera.zoom;
    camera.panY -= dy / camera.zoom;
    redraw();
  });

  window.addEventListener("pointerup", () => {
    isPanning = false;
  });

  canvas.addEventListener(
    "wheel",
    (e) => {
      e.preventDefault();
      const factor = e.deltaY < 0 ? 1.08 : 0.92;
      camera.zoom = Math.min(64, Math.max(0.02, camera.zoom * factor));
      redraw();
    },
    { passive: false },
  );

  window.addEventListener("resize", resize);
  resize();
}
