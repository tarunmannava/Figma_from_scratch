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
  const projectSelectEl = document.getElementById("project-select");
  const newProjectButton = document.getElementById("btn-new-project");
  const saveButton = document.getElementById("btn-save");
  const rectButton = document.getElementById("btn-rect");
  const ellipseButton = document.getElementById("btn-ellipse");

  if (
    !(canvas instanceof HTMLCanvasElement) ||
    !(statusEl instanceof HTMLElement) ||
    !(saveStatusEl instanceof HTMLElement) ||
    !(zoomEl instanceof HTMLElement) ||
    !(layersEl instanceof HTMLElement) ||
    !(inspectorEl instanceof HTMLElement) ||
    !(projectSelectEl instanceof HTMLSelectElement) ||
    !(newProjectButton instanceof HTMLButtonElement) ||
    !(saveButton instanceof HTMLButtonElement) ||
    !(rectButton instanceof HTMLButtonElement) ||
    !(ellipseButton instanceof HTMLButtonElement)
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
    projectSelectEl,
    newProjectButton,
    saveButton,
    rectButton,
    ellipseButton,
  });
}

void bootstrap();
