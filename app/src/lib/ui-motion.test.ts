import { readFileSync } from "node:fs";
import { afterAll, beforeAll, expect, test } from "vitest";

const stylesheet = document.createElement("style");

beforeAll(() => {
  // O jsdom não resolve os imports que o Vite expande na compilação.
  stylesheet.textContent = readFileSync("src/index.css", "utf8").replace(/^@import .*;$/gm, "");
  document.head.append(stylesheet);
});

afterAll(() => stylesheet.remove());

test.each([
  ["dialog-content", "scale", "0.96"],
  ["dialog-backdrop", "opacity", "0"],
  ["alert-dialog-content", "scale", "0.96"],
  ["alert-dialog-backdrop", "opacity", "0"],
  ["menu-content", "scale", "0.95"],
  ["popover-content", "scale", "0.95"],
  ["tooltip-content", "scale", "0.97"],
  ["collapsible-panel", "height", "0px"],
])("mantém %s invisível após o ui-sdk limpar o atributo de saída", (slot, property, value) => {
  const element = document.createElement("div");
  element.dataset.slot = slot;
  document.body.append(element);

  try {
    const expectInvisible = () => {
      const style = getComputedStyle(element);
      expect(style.opacity).toBe("0");
      expect(style.getPropertyValue(property)).toBe(value);
    };

    element.setAttribute("data-open", "");
    element.setAttribute("data-starting-style", "");
    expectInvisible();
    element.removeAttribute("data-starting-style");
    expect(getComputedStyle(element).opacity).not.toBe("0");

    element.removeAttribute("data-open");
    element.setAttribute("data-closed", "");
    element.setAttribute("data-ending-style", "");
    expectInvisible();
    element.removeAttribute("data-ending-style");
    expectInvisible();
  } finally {
    element.remove();
  }
});
