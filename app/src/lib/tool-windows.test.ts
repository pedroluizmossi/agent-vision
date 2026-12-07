import { beforeEach, expect, test } from "vitest";
import { LAYOUT_KEY, defaultLayout, isVisible, readLayout, toolWindows, windowsAt } from "./tool-windows";

beforeEach(() => {
  localStorage.clear();
  toolWindows.reload();
});

test("o layout salvo é conferido: lixo vira o padrão, janelas desconhecidas saem e as novas entram", () => {
  expect(readLayout("lixo")).toEqual(defaultLayout());
  const read = readLayout({
    v: 1,
    windows: { projects: { anchor: "right", order: 5, mode: "floating" }, sumiu: { anchor: "left" } },
    visible: { left: "projects", right: "projects", bottom: "sumiu" },
    floating: ["help", "help", "projects"],
    maximized: "console",
  });
  expect(read.windows.sumiu).toBeUndefined();
  // Projetos não flutua: volta a encaixar, na posição salva.
  expect(read.windows.projects).toEqual({ anchor: "right", order: 5, mode: "docked" });
  expect(read.visible).toEqual({ left: null, right: "projects", bottom: null });
  expect(read.floating).toEqual(["help"]);
  // Só ocupa a tela uma janela que está aberta.
  expect(read.maximized).toBeNull();
  expect(read.windows.console).toEqual(defaultLayout().windows.console);
});

test("na primeira vez, o painel de baixo aberto em tela cheia continua assim", () => {
  localStorage.setItem("av.layout.panel", JSON.stringify({ open: true, maximized: true, tabs: [] }));
  const layout = toolWindows.get();
  expect(layout.visible.bottom).toBe("console");
  expect(layout.maximized).toBe("console");
});

test("uma por posição, mover muda a ordem na faixa, e esconder todas restaura no segundo pedido", () => {
  toolWindows.show("console");
  toolWindows.move("console", "left", 0);
  let layout = toolWindows.get();
  expect(windowsAt(layout, "left")).toEqual(["console", "projects"]);
  // Aberta, ela continua aberta na posição nova e tira a outra da frente.
  expect(layout.visible).toEqual({ left: "console", right: null, bottom: null });

  toolWindows.show("projects");
  expect(toolWindows.get().visible.left).toBe("projects");
  toolWindows.show("help");
  toolWindows.hideAll();
  layout = toolWindows.get();
  expect(isVisible(layout, "projects") || isVisible(layout, "help")).toBe(false);
  toolWindows.hideAll();
  layout = toolWindows.get();
  expect(layout.visible.left).toBe("projects");
  expect(layout.floating).toEqual(["help"]);
  expect(JSON.parse(localStorage.getItem(LAYOUT_KEY)!).floating).toEqual(["help"]);
});

test("encaixar a ajuda a põe na posição dela; esconder desfaz a tela cheia", () => {
  toolWindows.show("help");
  toolWindows.setMode("help", "docked");
  expect(toolWindows.get()).toMatchObject({ visible: { right: "help" }, floating: [] });
  toolWindows.setMaximized("help", true);
  expect(toolWindows.get().maximized).toBe("help");
  toolWindows.hide("help");
  expect(toolWindows.get().maximized).toBeNull();
});

test("esconder todas e restaurar respeita uma janela movida no meio", () => {
  toolWindows.show("projects");
  toolWindows.hideAll();
  // Escondida, a janela muda de faixa; ao restaurar, ela não volta para a faixa antiga.
  toolWindows.move("projects", "right", 0);
  toolWindows.hideAll();
  const layout = toolWindows.get();
  expect(layout.visible.left).toBeNull();
  expect(layout.windows.projects?.anchor).toBe("right");
});
