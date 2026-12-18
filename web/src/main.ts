import "./ui/tokens.css";
import "./ui/workbench.css";
import { CanvasBridge } from "./bridge/engine";
import { mountCanvasApp } from "./ui/app";

async function bootstrap(): Promise<void> {
  const canvas = document.getElementById("viewport");
  const statusEl = document.getElementById("status");
  const saveStatusEl = document.getElementById("save-status");
  const zoomEl = document.getElementById("zoom-readout");
  const layersEl = document.getElementById("layers-list");
  const inspectorEl = document.getElementById("inspector-content");
  const saveButton = document.getElementById("btn-save");
  const rectButton = document.getElementById("btn-rect");
  const ellipseButton = document.getElementById("btn-ellipse");
  const undoButton = document.getElementById("btn-undo");
  const redoButton = document.getElementById("btn-redo");

  if (
    !(canvas instanceof HTMLCanvasElement) ||
    !(statusEl instanceof HTMLElement) ||
    !(saveStatusEl instanceof HTMLElement) ||
    !(zoomEl instanceof HTMLElement) ||
    !(layersEl instanceof HTMLElement) ||
    !(inspectorEl instanceof HTMLElement) ||
    !(saveButton instanceof HTMLButtonElement) ||
    !(rectButton instanceof HTMLButtonElement) ||
    !(ellipseButton instanceof HTMLButtonElement) ||
    !(undoButton instanceof HTMLButtonElement) ||
    !(redoButton instanceof HTMLButtonElement)
  ) {
    return;
  }

  const bridge = await CanvasBridge.create(1);
  mountCanvasApp(bridge, {
    canvas,
    statusEl,
    saveStatusEl,
    zoomEl,
    layersEl,
    inspectorEl,
    saveButton,
    rectButton,
    ellipseButton,
    undoButton,
    redoButton,
  });
}

void bootstrap();
