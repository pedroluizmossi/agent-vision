import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type PluginInfo } from "@/api";
import { renderApp, resetSettingsTest, setupDaemon } from "@/test/settings-app";

const plugin = (id: string, label: string, extra: object): PluginInfo => ({
  id, dir: "", status: "enabled", enabled: true, has_settings: false, changes: [], runtime: "not_started",
  actions: [{ id: "tela", label, location: "screen", sidebar: true, window: true, ...extra }],
}) as unknown as PluginInfo;

const mouse = { pointerId: 1, pointerType: "mouse", button: 0 };
const top = () => within(screen.getByRole("navigation", { name: "Navegação principal" }));
const side = () => within(screen.getByRole("navigation", { name: "Janelas de plugins" }));
const saved = () => JSON.parse(localStorage.getItem("av.settings")!).pluginNav;

/** Pega o elemento e leva o ponteiro até ali; o que volta solta e manda o clique que o navegador mandaria. */
function drag(element: HTMLElement, x: number, y: number) {
  element.setPointerCapture = vi.fn();
  fireEvent.pointerDown(element, { ...mouse, clientX: 100, clientY: 300 });
  fireEvent.pointerMove(element, { ...mouse, clientX: x, clientY: y });
  return () => {
    fireEvent.pointerUp(element, { ...mouse, clientX: x, clientY: y });
    return fireEvent.click(element, { detail: 1 });
  };
}

beforeEach(async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
    if (this.classList.contains("app-header")) return new DOMRect(0, 0, 1080, 50);
    if (this.classList.contains("av-workbench")) return new DOMRect(0, 50, 1080, 850);
    return new DOMRect(0, 0, 0, 0);
  });
  vi.spyOn(api, "plugins").mockResolvedValue([
    plugin("browser", "Navegador", { icon: "globe" }),
    plugin("agenda", "Escala", { navigation: true, icon: "calendar" }),
  ]);
  renderApp();
  await screen.findByRole("navigation", { name: "Janelas de plugins" });
});

afterEach(resetSettingsTest);

test("arrastar o link da lateral até o cabeçalho põe a tela no topo, e puxar de lá para fora a tira", async () => {
  // Sem escolha, vale o manifesto.
  expect(top().queryByRole("link", { name: "Navegador" })).toBeNull();
  expect(top().getByRole("link", { name: "Escala" })).toBeTruthy();

  // Fora do cabeçalho, nada muda.
  drag(side().getByRole("link", { name: "Navegador" }), 500, 400)();
  expect(top().queryByRole("link", { name: "Navegador" })).toBeNull();

  const release = drag(side().getByRole("link", { name: "Navegador" }), 500, 20);
  expect(document.querySelector("[data-drag-preview]")!.textContent).toBe("NavegadorMenu do topo");
  expect(screen.getByRole("navigation", { name: "Navegação principal" }).dataset.over).toBe("");
  // O clique que vem ao soltar não segue o link.
  expect(release()).toBe(false);
  expect(await top().findByRole("link", { name: "Navegador" })).toBeTruthy();
  expect(document.querySelector("[data-drag-preview]")).toBeNull();
  expect(saved()).toEqual({ "browser/tela": true });

  // De volta ao que o manifesto pede, não sobra escolha gravada.
  drag(top().getByRole("link", { name: "Navegador" }), 500, 400)();
  await waitFor(() => expect(top().queryByRole("link", { name: "Navegador" })).toBeNull());
  expect(saved()).toEqual({});

  // A que o manifesto põe no topo também sai, e isso fica gravado.
  drag(top().getByRole("link", { name: "Escala" }), 500, 400)();
  await waitFor(() => expect(top().queryByRole("link", { name: "Escala" })).toBeNull());
  expect(saved()).toEqual({ "agenda/tela": false });
});

test("o botão da faixa também vai para o topo, sem mudar a janela de lugar", async () => {
  const button = screen.getByRole("button", { name: "browser · Navegador" });
  const release = drag(button, 500, 20);
  expect(document.querySelector("[data-drag-preview]")!.textContent).toBe("browser · NavegadorMenu do topo");
  release();
  expect(await top().findByRole("link", { name: "Navegador" })).toBeTruthy();
  expect(localStorage.getItem("av.layout.windows")).toBeNull();
});

test("o menu do botão direito faz o mesmo que arrastar", async () => {
  fireEvent.contextMenu(side().getByRole("link", { name: "Navegador" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Mostrar no menu do topo" }));
  const link = await top().findByRole("link", { name: "Navegador", hidden: true });
  fireEvent.contextMenu(link);
  fireEvent.click(await screen.findByRole("menuitem", { name: "Tirar do menu do topo" }));
  await waitFor(() => expect(top().queryByRole("link", { name: "Navegador", hidden: true })).toBeNull());
});
