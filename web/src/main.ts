import { mountCanvasApp } from "./ui/app";

const canvas = document.getElementById("viewport");
const statusEl = document.getElementById("status");
const rectButton = document.getElementById("btn-rect");
const ellipseButton = document.getElementById("btn-ellipse");

if (
  canvas instanceof HTMLCanvasElement &&
  statusEl instanceof HTMLElement &&
  rectButton instanceof HTMLButtonElement &&
  ellipseButton instanceof HTMLButtonElement
) {
  mountCanvasApp(canvas, statusEl, rectButton, ellipseButton);
}
