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

// O painel recolhível é a exceção: o ui-sdk põe `data-closed` antes de ler a altura de onde a animação parte,
// então só os atributos de entrada e saída podem zerá-la (o ui-sdk esconde o painel no fim da saída).
test("o painel recolhível some ao entrar e ao sair, e `data-closed` sozinho não zera a altura", () => {
  const element = document.createElement("div");
  element.dataset.slot = "collapsible-panel";
  element.style.setProperty("--collapsible-panel-height", "120px");
  document.body.append(element);
  const shown = () => {
    const style = getComputedStyle(element);
    return { height: style.height, opacity: style.opacity };
  };
  const hidden = { height: "0px", opacity: "0" };
  const open = { height: "120px", opacity: "1" };
  try {
    element.setAttribute("data-open", "");
    element.setAttribute("data-starting-style", "");
    expect(shown()).toEqual(hidden);
    element.removeAttribute("data-starting-style");
    expect(shown()).toEqual(open);

    element.removeAttribute("data-open");
    element.setAttribute("data-closed", "");
    expect(shown()).toEqual(open);
    element.setAttribute("data-ending-style", "");
    expect(shown()).toEqual(hidden);
  } finally {
    element.remove();
  }
});
