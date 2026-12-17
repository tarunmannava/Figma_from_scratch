import "./ui/tokens.css";
import "./ui/workbench.css";
import { CanvasBridge } from "./bridge/engine";
import { mountCanvasApp } from "./ui/app";

async function bootstrap(): Promise<void> {
  const canvas = document.getElementById("viewport");
  const statusEl = document.getElementById("status");
  const zoomEl = document.getElementById("zoom-readout");
  const layersEl = document.getElementById("layers-list");
  const inspectorEl = document.getElementById("inspector-content");
  const rectButton = document.getElementById("btn-rect");
  const ellipseButton = document.getElementById("btn-ellipse");

  if (
    !(canvas instanceof HTMLCanvasElement) ||
    !(statusEl instanceof HTMLElement) ||
    !(zoomEl instanceof HTMLElement) ||
    !(layersEl instanceof HTMLElement) ||
    !(inspectorEl instanceof HTMLElement) ||
    !(rectButton instanceof HTMLButtonElement) ||
    !(ellipseButton instanceof HTMLButtonElement)
  ) {
    return;
  }

  const bridge = await CanvasBridge.create(1);
  mountCanvasApp(bridge, {
    canvas,
    statusEl,
    zoomEl,
    layersEl,
    inspectorEl,
    rectButton,
    ellipseButton,
  });
}

void bootstrap();
