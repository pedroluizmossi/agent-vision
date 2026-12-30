import { cleanup, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { api, type PluginInfo } from "@/api";
import { renderApp, resetSettingsTest, setupDaemon } from "@/test/settings-app";

const plugin = (id: string, label: string, extra: object): PluginInfo => ({
  id, dir: "", status: "enabled", enabled: true, has_settings: false, changes: [], runtime: "not_started",
  actions: [{ id: "tela", label, location: "screen", sidebar: true, window: true, ...extra }],
}) as unknown as PluginInfo;

const mouse = { pointerId: 1, pointerType: "mouse", button: 0 };
const top = () => within(screen.getByRole("navigation", { name: "Navegação principal" }));
const stripe = (name: string) => screen.getByRole("button", { name });
const onTop = (name: string) => top().queryByRole("link", { name, hidden: true });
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

async function open(settings: object = {}) {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", ...settings }));
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
    if (this.classList.contains("app-header")) return new DOMRect(0, 0, 1080, 50);
    if (this.classList.contains("av-workbench")) return new DOMRect(0, 50, 1080, 850);
    return new DOMRect(0, 0, 0, 0);
  });
  vi.spyOn(api, "plugins").mockResolvedValue([
    plugin("browser", "Navegador", { icon: "globe" }),
    plugin("agenda", "Escala", { navigation: true, icon: "calendar" }),
    plugin("antigo", "Só lateral", { window: false }),
  ]);
  renderApp();
  await waitFor(() => expect(onTop("Escala")).toBeTruthy());
}

afterEach(resetSettingsTest);

test("arrastar o botão da faixa até o cabeçalho põe a tela no topo, e puxar de lá para fora a tira", async () => {
  await open();
  // Sem escolha, vale o manifesto; acima dos projetos não aparece plugin nenhum.
  expect(onTop("Navegador")).toBeNull();
  expect(within(screen.getByRole("complementary", { name: "Projetos" })).queryByText(/Navegador|Escala|Só lateral/)).toBeNull();

  const release = drag(stripe("browser · Navegador"), 500, 20);
  expect(document.querySelector("[data-drag-preview]")!.textContent).toBe("NavegadorMenu do topo");
  expect(screen.getByRole("navigation", { name: "Navegação principal" }).dataset.over).toBe("");
  release();
  await waitFor(() => expect(onTop("Navegador")).toBeTruthy());
  expect(document.querySelector("[data-drag-preview]")).toBeNull();
  expect(saved()).toEqual({ "browser/tela": true });
  // A janela continua onde estava, e o botão dela na faixa também.
  expect(localStorage.getItem("av.layout.windows")).toBeNull();
  expect(stripe("browser · Navegador")).toBeTruthy();

  // Solta ainda no cabeçalho, fica. Fora dele, sai, e o clique que vem ao soltar não segue o link.
  expect(drag(onTop("Navegador")!, 600, 20)()).toBe(false);
  expect(onTop("Navegador")).toBeTruthy();
  drag(onTop("Navegador")!, 500, 400)();
  await waitFor(() => expect(onTop("Navegador")).toBeNull());
  // De volta ao padrão, não sobra escolha gravada.
  expect(saved()).toEqual({});

  // A que o manifesto põe no topo também sai, e isso fica gravado.
  drag(onTop("Escala")!, 500, 400)();
  await waitFor(() => expect(onTop("Escala")).toBeNull());
  expect(saved()).toEqual({ "agenda/tela": false });
});

test("o menu do botão direito faz o mesmo que arrastar", async () => {
  await open();
  fireEvent.contextMenu(stripe("browser · Navegador"));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Mostrar no menu do topo" }));
  await waitFor(() => expect(onTop("Navegador")).toBeTruthy());
  fireEvent.contextMenu(onTop("Navegador")!);
  fireEvent.click(await screen.findByRole("menuitem", { name: "Tirar do menu do topo" }));
  await waitFor(() => expect(onTop("Navegador")).toBeNull());
});

test("a tela sem botão na faixa começa no topo, e com as faixas desligadas todas começam lá", async () => {
  await open();
  expect(onTop("Só lateral")).toBeTruthy();
  cleanup();
  await open({ toolWindowStripes: false });
  expect(onTop("Navegador")).toBeTruthy();
});
