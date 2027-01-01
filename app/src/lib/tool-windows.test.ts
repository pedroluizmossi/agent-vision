import { beforeEach, expect, test } from "vitest";
import { LAYOUT_KEY, defaultLayout, isVisible, readLayout, stripeAt, toolWindows, windowsAt } from "./tool-windows";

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
  expect(windowsAt(layout, "left")).toEqual(["console", "projects", "pluginsLeft"]);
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

const SCREENS = [
  { key: "explorer/files", home: "pluginsLeft" },
  { key: "browser/panel", home: "plugins" },
  { key: "excalidraw/board", home: "plugins" },
  { key: "todo/agenda", home: "plugins" },
] as const;
const ALL = ["projects", "console", "services", "workItems", "activity", "review"];
const at = (anchor: "left" | "right" | "bottom", available = ALL) => stripeAt(toolWindows.get(), anchor, available, SCREENS);

test("mover uma tela de plugin leva só ela, e a ordem entre as telas também muda", () => {
  toolWindows.move("excalidraw/board", "left", 1, at("left"));
  expect(at("left")).toEqual(["projects", "excalidraw/board", "explorer/files"]);
  expect(at("right")).toEqual(["workItems", "activity", "browser/panel", "todo/agenda", "review"]);

  toolWindows.move("todo/agenda", "right", 0, at("right").filter((id) => id !== "todo/agenda"));
  expect(at("right")).toEqual(["todo/agenda", "workItems", "activity", "browser/panel", "review"]);
  // Sem ordem (o menu), vai para o fim. O que foi gravado volta igual.
  toolWindows.move("browser/panel", "bottom");
  toolWindows.reload();
  expect(at("bottom")).toEqual(["console", "services", "browser/panel"]);
  expect(at("right")).toEqual(["todo/agenda", "workItems", "activity", "review"]);
});

test("mover não tira do lugar a janela que a faixa não mostra", () => {
  const shown = ALL.filter((id) => id !== "activity");
  toolWindows.move("browser/panel", "right", 0, ["workItems", "excalidraw/board", "todo/agenda", "review"]);
  expect(at("right", shown)).toEqual(["browser/panel", "workItems", "excalidraw/board", "todo/agenda", "review"]);
  expect(at("right")).toEqual(["browser/panel", "workItems", "activity", "excalidraw/board", "todo/agenda", "review"]);
});

test("um layout antigo, com a janela de plugins inteira em outra posição, deixa as telas onde estavam", () => {
  const old = defaultLayout();
  localStorage.setItem(LAYOUT_KEY, JSON.stringify({
    v: 1, windows: { ...old.windows, pluginsBottom: undefined, plugins: { anchor: "left", order: 20, mode: "docked" } },
    visible: { left: "plugins", right: null, bottom: null }, floating: [], maximized: "plugins", stashed: null,
  }));
  toolWindows.reload();
  expect(at("left")).toEqual(["projects", "explorer/files", "browser/panel", "excalidraw/board", "todo/agenda"]);
  expect(toolWindows.get()).toMatchObject({ visible: { left: "pluginsLeft" }, maximized: "pluginsLeft" });
  expect(readLayout(JSON.parse(JSON.stringify(toolWindows.get())))).toEqual(toolWindows.get());
});
