import assert from "node:assert/strict";
import test from "node:test";
import { keepDrawingOnResize } from "../ui-src/src/resize.ts";

test("redimensionar não chega ao editor; mudar a escala da tela, sim", () => {
  const screen = Object.assign(new EventTarget(), { devicePixelRatio: 1 });
  keepDrawingOnResize(screen as unknown as Window);
  let redrawn = 0;
  // Como o Excalidraw, que escuta depois.
  screen.addEventListener("resize", () => redrawn++);
  const resize = () => screen.dispatchEvent(new Event("resize"));

  resize();
  resize();
  assert.equal(redrawn, 0);
  screen.devicePixelRatio = 2;
  resize();
  assert.equal(redrawn, 1);
  resize();
  assert.equal(redrawn, 1);
});
