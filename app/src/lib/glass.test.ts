import { readFileSync } from "node:fs";
import { afterEach, beforeEach, expect, test } from "vitest";

const root = document.documentElement;
const css = document.createElement("style");
css.textContent = readFileSync("src/index.css", "utf8").replace(/^@import .*;$/gm, "");
// O jsdom não resolve as misturas de cor e o cálculo do raio do tema.
css.textContent += ":root[data-av-preset][data-av-main-surface] { --av-panel-radius: 12px; --av-edge: red; --av-frost: blue; }";
const main = document.createElement("div");
main.dataset.workbenchMain = "";

beforeEach(() => {
  document.head.append(css);
  document.body.append(main);
  root.dataset.avPreset = "glass3d";
  root.dataset.avMainSurface = "theme";
});

afterEach(() => {
  main.remove();
  main.replaceChildren();
  css.remove();
  delete root.dataset.avPreset;
  delete root.dataset.avMainSurface;
});

test.each(["glass3d", "glassaurora", "glassobsidian"])("%s aplica a moldura à área central em qualquer tela", (preset) => {
  root.dataset.avPreset = preset;
  main.append(document.createElement("section"));
  expect(getComputedStyle(main).overflow).toBe("clip");
  expect(getComputedStyle(main).borderTopWidth).toBe("1px");
  expect(getComputedStyle(main).backgroundColor).toBe("rgb(0, 0, 255)");
  expect(getComputedStyle(main).borderRadius).toBe("12px");
});

test("a conversa aberta não recebe uma segunda moldura", () => {
  main.innerHTML = '<section><div class="av-chat-layout"><div class="av-chat-reading"></div></div></section>';
  expect(getComputedStyle(main).borderTopWidth).not.toBe("1px");
  expect(getComputedStyle(main.querySelector(".av-chat-reading")!).borderRadius).toBe("12px");
});

test("a cor própria da área central mantém a moldura sem o fundo de vidro", () => {
  root.dataset.avMainSurface = "custom";
  expect(getComputedStyle(main).backgroundColor).not.toBe("rgb(0, 0, 255)");
  expect(getComputedStyle(main).borderTopWidth).toBe("1px");
});

test("o fundo do conteúdo não cobre o vidro da janela de ferramentas", () => {
  main.innerHTML = '<div data-tool-window="services"><section class="bg-bg"></section></div>';
  const content = main.querySelector("section")!;
  expect(getComputedStyle(content.parentElement!).backgroundColor).toBe("rgb(0, 0, 255)");
  expect(getComputedStyle(content).backdropFilter).toBe("none");
});
