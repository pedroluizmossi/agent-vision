import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { api, type PluginInfo } from "@/api";
import { LAYOUT_KEY, defaultLayout, toolWindows } from "@/lib/tool-windows";
import { act } from "react";
import { renderApp, resetSettingsTest, setupDaemon } from "@/test/settings-app";

afterEach(() => {
  act(() => { toolWindows.hide("plugins"); toolWindows.hide("pluginsLeft"); });
  resetSettingsTest();
});

const plugin = (id: string): PluginInfo => ({
  id, dir: `/dados/plugins/${id}`, status: "enabled", enabled: true, has_settings: false, changes: [], runtime: "not_started",
  actions: [{ id: "tela", label: `Tela ${id}`, location: "screen", window: true }],
}) as unknown as PluginInfo;

async function openWindow(toolWindowStripes: boolean, more = {}) {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", toolWindowStripes, ...more }));
  vi.spyOn(api, "plugins").mockResolvedValue([plugin("um"), plugin("dois")]);
  vi.spyOn(api, "pluginAction").mockImplementation(async (id) => ({ text: `Conteúdo ${id}`, fields: {} }));
  renderApp();
  await waitFor(() => expect(api.plugins).toHaveBeenCalled());
  act(() => toolWindows.show("plugins"));
  return (await screen.findByText("Conteúdo um")).closest<HTMLElement>("[data-tool-window]")!;
}

test("sem as barras das janelas, a troca entre plugins fica na própria janela", async () => {
  const view = within(await openWindow(false));
  expect(view.getByRole("button", { name: "Tela um" }).getAttribute("aria-pressed")).toBe("true");
  fireEvent.click(view.getByRole("button", { name: "Tela dois" }));
  expect(await view.findByText("Conteúdo dois")).toBeTruthy();
});

test("com as barras, que têm um botão por plugin, a janela não repete as abas", async () => {
  const view = within(await openWindow(true));
  expect(view.queryByRole("button", { name: "Tela dois" })).toBeNull();
});

test("uma tela com `side: left` abre na janela da esquerda, sem trocar a da direita", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", toolWindowStripes: true }));
  const left = plugin("esquerda");
  left.actions![0]!.side = "left";
  vi.spyOn(api, "plugins").mockResolvedValue([plugin("um"), left]);
  vi.spyOn(api, "pluginAction").mockImplementation(async (id) => ({ text: `Conteúdo ${id}`, fields: {} }));
  renderApp();
  await waitFor(() => expect(api.plugins).toHaveBeenCalled());
  act(() => { toolWindows.show("plugins"); toolWindows.show("pluginsLeft"); });
  const at = async (text: string) => (await screen.findByText(text)).closest<HTMLElement>("[data-tool-window]")!;
  expect((await at("Conteúdo um")).dataset.toolWindow).toBe("plugins");
  expect((await at("Conteúdo esquerda")).dataset.toolWindow).toBe("pluginsLeft");
});

const button = (name: string) => document.querySelector<HTMLElement>(`[data-stripe-key="plugins/${name}/tela"]`)!;

/** Arrasta o botão de `name` até o ponto e solta; o clique do fim do arraste vem junto, como no navegador. */
function drag(name: string, x: number, y: number) {
  const box = (left: number, top: number, right: number, bottom: number) => new DOMRect(left, top, right - left, bottom - top);
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
    if (this.classList.contains("av-workbench")) return box(0, 100, 1080, 900);
    if (this.dataset.toolWindow === "plugins") return box(500, 100, 1040, 900);
    if (this.dataset.stripe) return this.dataset.stripe === "left" ? box(0, 100, 40, 900) : box(1040, 100, 1080, 900);
    return box(0, 0, 0, 0);
  });
  const mouse = { pointerId: 1, pointerType: "mouse", button: 0 };
  const from = button(name);
  from.setPointerCapture = vi.fn();
  fireEvent.pointerDown(from, { ...mouse, clientX: 1060, clientY: 120 });
  fireEvent.pointerMove(from, { ...mouse, clientX: x, clientY: y });
  // Sem a camada, o iframe do plugin engole o ponteiro.
  expect(document.querySelector("[data-drag-shield]")).not.toBeNull();
  const joining = !!document.querySelector("[data-drop-join]");
  fireEvent.pointerUp(from, { ...mouse, clientX: x, clientY: y });
  fireEvent.click(from, { detail: 1 });
  return joining;
}
const saved = () => JSON.parse(localStorage.getItem("av.layout.pluginWindows")!);

test("clicar no botão de outra tela troca a que estava aberta", async () => {
  const view = within(await openWindow(true));
  fireEvent.click(button("dois"));
  expect(await view.findByText("Conteúdo dois")).toBeTruthy();
  expect(view.queryByText("Conteúdo um")).toBeNull();
  expect(view.queryByRole("separator")).toBeNull();
  expect(button("um").getAttribute("aria-pressed")).toBe("false");

  // De novo no mesmo botão, fecha a janela; ela volta com a mesma tela.
  fireEvent.click(button("dois"));
  await waitFor(() => expect(screen.queryByText("Conteúdo dois")).toBeNull());
  act(() => toolWindows.show("plugins"));
  expect(await screen.findByText("Conteúdo dois")).toBeTruthy();
  expect(screen.queryByText("Conteúdo um")).toBeNull();
});

test("arrastar o botão para cima da janela aberta junta as duas, sem remontar a primeira, até uma ser fechada", async () => {
  const view = within(await openWindow(true));
  const first = view.getByText("Conteúdo um");
  // Em cima da janela, mas longe da borda da tela.
  expect(drag("dois", 560, 400)).toBe(true);
  expect(await view.findByText("Conteúdo dois")).toBeTruthy();
  expect(view.getByText("Conteúdo um")).toBe(first);
  expect(view.getByRole("separator")).toBeTruthy();
  expect(saved()).toEqual({ plugins: ["um/tela", "dois/tela"] });
  expect(document.querySelector("[data-drop-join], [data-drag-preview], [data-drag-shield]")).toBeNull();

  // Escondida e reaberta por um dos botões, a dupla volta.
  act(() => toolWindows.hide("plugins"));
  await waitFor(() => expect(screen.queryByText("Conteúdo um")).toBeNull());
  fireEvent.click(button("dois"));
  const back = within((await screen.findByText("Conteúdo dois")).closest<HTMLElement>("[data-tool-window]")!);
  expect(await back.findByText("Conteúdo um")).toBeTruthy();

  fireEvent.click(back.getByRole("button", { name: "Fechar Tela dois" }));
  await waitFor(() => expect(back.queryByText("Conteúdo dois")).toBeNull());
  expect(back.getByText("Conteúdo um")).toBeTruthy();
  fireEvent.click(button("dois"));
  expect(await back.findByText("Conteúdo dois")).toBeTruthy();
  expect(back.queryByText("Conteúdo um")).toBeNull();
});

test("soltar fora da janela não junta nada", async () => {
  const view = within(await openWindow(true));
  expect(drag("dois", 420, 400)).toBe(false);
  expect(view.getByText("Conteúdo um")).toBeTruthy();
  expect(screen.queryByText("Conteúdo dois")).toBeNull();
});

test("o botão direito junta as telas sem arrastar", async () => {
  const view = within(await openWindow(true));
  fireEvent.contextMenu(button("dois"));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Mostrar junto com a que está aberta" }));
  expect(await view.findByText("Conteúdo dois")).toBeTruthy();
  expect(view.getByText("Conteúdo um")).toBeTruthy();
});

const stripeOf = (name: string) => button(name).closest<HTMLElement>("[data-stripe-group]")!.dataset.stripeGroup;

test("arrastar um plugin para a outra faixa move só o ícone dele", async () => {
  const view = within(await openWindow(true));
  const mouse = { pointerId: 1, pointerType: "mouse", button: 0 };
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
    if (this.classList.contains("av-workbench")) return new DOMRect(0, 100, 1080, 800);
    if (this.dataset.stripe) return new DOMRect(this.dataset.stripe === "left" ? 0 : 1040, 100, 40, 800);
    if (this.dataset.stripeGroup) return this.dataset.stripeGroup === "bottom" ? new DOMRect(0, 830, 40, 70) : new DOMRect(0, 100, 40, 40);
    return new DOMRect(0, 0, 0, 0);
  });
  const from = document.querySelector<HTMLElement>('[data-stripe-key$="dois/tela"]')!;
  from.setPointerCapture = vi.fn();
  fireEvent.pointerDown(from, { ...mouse, clientX: 1060, clientY: 120 });
  fireEvent.pointerMove(from, { ...mouse, clientX: 20, clientY: 200 });
  expect([...document.querySelectorAll<HTMLElement>("[data-dragging]")].map((b) => b.dataset.stripeButton)).toEqual(["dois/tela"]);
  fireEvent.pointerUp(from, { ...mouse, clientX: 20, clientY: 200 });
  fireEvent.click(from, { detail: 1 });

  await waitFor(() => expect(document.querySelector('[data-stripe-group=left] [data-stripe-button="dois/tela"]')).not.toBeNull());
  expect(stripeOf("um")).toBe("right");
  // A janela aberta não muda, e a tela movida só abre quando pedirem.
  expect(view.getByText("Conteúdo um")).toBeTruthy();
  expect(screen.queryByText("Conteúdo dois")).toBeNull();
  fireEvent.click(document.querySelector('[data-stripe-button="dois/tela"]')!);
  expect((await screen.findByText("Conteúdo dois")).closest<HTMLElement>("[data-tool-window]")!.dataset.toolWindow).toBe("pluginsLeft");
  expect(view.getByText("Conteúdo um")).toBeTruthy();
});

test("Mover para leva a tela aberta para baixo, ainda aberta, e a outra fica", async () => {
  await openWindow(true);
  fireEvent.contextMenu(button("um"));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Mover para" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Embaixo" }));
  await waitFor(() => expect(screen.getByText("Conteúdo um").closest<HTMLElement>("[data-tool-window]")!.dataset.toolWindow).toBe("pluginsBottom"));
  expect(stripeOf("dois")).toBe("right");
  expect(screen.queryByText("Conteúdo dois")).toBeNull();
});

/** Abre o app com o layout e as telas escolhidas que estavam gravados, com "um" e "dois" juntas na mesma janela. */
async function openSaved(layout: object, chosen: Record<string, string[]>) {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", toolWindowStripes: true }));
  localStorage.setItem(LAYOUT_KEY, JSON.stringify(layout));
  localStorage.setItem("av.layout.pluginWindows", JSON.stringify(chosen));
  toolWindows.reload();
  vi.spyOn(api, "plugins").mockResolvedValue([plugin("um"), plugin("dois")]);
  vi.spyOn(api, "pluginAction").mockImplementation(async (id) => ({ text: `Conteúdo ${id}`, fields: {} }));
  renderApp();
  expect(await screen.findByText("Conteúdo um")).toBeTruthy();
  expect(await screen.findByText("Conteúdo dois")).toBeTruthy();
}

async function closeSecond() {
  fireEvent.click(await screen.findByRole("button", { name: "Fechar Tela dois" }));
  await waitFor(() => expect(screen.queryByText("Conteúdo dois")).toBeNull());
  expect(screen.getByText("Conteúdo um")).toBeTruthy();
}

test("o × fecha uma das telas juntas que um layout antigo tinha levado para outra posição", async () => {
  const { v, windows: { pluginsBottom: _, ...windows } } = defaultLayout();
  await openSaved({
    v, windows: { ...windows, plugins: { anchor: "left", order: 20, mode: "docked" } },
    visible: { left: "plugins", right: null, bottom: null }, floating: [], maximized: null, stashed: null,
  }, { plugins: ["um/tela", "dois/tela"] });
  expect(screen.getByText("Conteúdo um").closest<HTMLElement>("[data-tool-window]")!.dataset.toolWindow).toBe("pluginsLeft");
  await closeSecond();
});

const paneZoom = (text: string) => screen.getByText(text).closest<HTMLElement>("[data-zoom-pane]")!.style.getPropertyValue("--av-pane-zoom") || "1";

test("cada tela de plugin tem o próprio tamanho, e o botão volta ao normal", async () => {
  await openWindow(true);
  fireEvent.contextMenu(button("dois"));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Mostrar junto com a que está aberta" }));
  expect(await screen.findByText("Conteúdo dois")).toBeTruthy();
  const first = screen.getByText("Conteúdo um");
  fireEvent.wheel(first, { deltaY: -100, ctrlKey: true });
  fireEvent.wheel(first, { deltaY: -100, ctrlKey: true });
  fireEvent.wheel(screen.getByText("Conteúdo dois"), { deltaY: 100, ctrlKey: true });
  expect([paneZoom("Conteúdo um"), paneZoom("Conteúdo dois")]).toEqual(["1.2", "0.9"]);
  expect(screen.getByText("Conteúdo um")).toBe(first);
  fireEvent.click(screen.getByRole("button", { name: "Em 120%. Voltar ao tamanho normal" }));
  expect([paneZoom("Conteúdo um"), paneZoom("Conteúdo dois")]).toEqual(["1", "0.9"]);
  expect(screen.queryByRole("button", { name: /Em 120%/ })).toBeNull();
});

test("com uma tela só, a linha do zoom aparece só fora de 100% e o corpo não remonta", async () => {
  const view = within(await openWindow(true));
  const text = view.getByText("Conteúdo um");
  const body = text.closest<HTMLElement>("[id$='-body']")!;
  expect(body.previousElementSibling).toBeNull();
  expect(view.queryByRole("button", { name: /Voltar ao tamanho normal/ })).toBeNull();
  fireEvent.wheel(text, { deltaY: -100, ctrlKey: true });
  expect(view.getByRole("button", { name: "Em 110%. Voltar ao tamanho normal" })).toBeTruthy();
  expect(body.previousElementSibling).not.toBeNull();
  expect(paneZoom("Conteúdo um")).toBe("1.1");
  expect(view.getByText("Conteúdo um")).toBe(text);
  expect(text.closest<HTMLElement>("[id$='-body']")).toBe(body);
  fireEvent.click(view.getByRole("button", { name: "Em 110%. Voltar ao tamanho normal" }));
  expect(view.queryByRole("button", { name: /Voltar ao tamanho normal/ })).toBeNull();
  expect(body.previousElementSibling).toBeNull();
  expect(view.getByText("Conteúdo um")).toBe(text);
  expect(text.closest<HTMLElement>("[id$='-body']")).toBe(body);
});

test("o Navegador não tem área de zoom na janela nem na rota", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", toolWindowStripes: true }));
  const browser = plugin("navegador");
  browser.actions![0]!.native_browser = true;
  browser.actions![0]!.navigation = true;
  vi.spyOn(api, "plugins").mockResolvedValue([browser]);
  vi.spyOn(api, "pluginAction").mockImplementation(async (id) => ({ text: `Conteúdo ${id}`, fields: {} }));
  renderApp();
  await screen.findByRole("link", { name: /Tela navegador/ });
  act(() => toolWindows.show("plugins"));
  const inWindow = await screen.findByText("Conteúdo navegador");
  expect(inWindow.closest("[data-zoom-pane]")).toBeNull();
  fireEvent.wheel(inWindow, { deltaY: -100, ctrlKey: true });
  expect(inWindow.closest("[data-zoom-pane]")).toBeNull();
  expect(screen.queryByRole("button", { name: /Voltar ao tamanho normal/ })).toBeNull();

  act(() => toolWindows.hide("plugins"));
  await waitFor(() => expect(screen.queryByText("Conteúdo navegador")).toBeNull());
  fireEvent.click(await screen.findByRole("link", { name: /Tela navegador/ }));
  const onRoute = await screen.findByText("Conteúdo navegador");
  expect(onRoute.closest("[data-zoom-pane]")).toBeNull();
  fireEvent.wheel(onRoute, { deltaY: -100, ctrlKey: true });
  expect(onRoute.closest("[data-zoom-pane]")).toBeNull();
});

test("o × fecha uma das telas juntas embaixo depois de restaurar o layout padrão", async () => {
  const layout = defaultLayout();
  await openSaved({
    ...layout, visible: { ...layout.visible, bottom: "pluginsBottom" },
    screens: { "um/tela": { anchor: "bottom", order: 20 }, "dois/tela": { anchor: "bottom", order: 21 } },
  }, { plugins: [], pluginsBottom: ["um/tela", "dois/tela"] });
  act(() => { toolWindows.reset(); toolWindows.show("plugins"); });
  await waitFor(() => expect(screen.getByText("Conteúdo um").closest<HTMLElement>("[data-tool-window]")!.dataset.toolWindow).toBe("plugins"));
  await closeSecond();
});
