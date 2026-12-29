import { afterEach, beforeEach, expect, test, vi } from "vitest";
import i18n from "@/lib/i18n";
import { fireEvent, render, renderHook, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { api, type PluginInfo } from "@/api";
import NativeBrowser, { visiblePlace } from "@/components/NativeBrowser";
import { type NativeTab, useNativeBrowserLink } from "@/lib/native-browser";
import { registerActiveCompose } from "@/lib/mcp-apps";

const tab = (id: string, more: Partial<NativeTab> = {}): NativeTab => ({ id, title: id, url: `https://${id}.com/`, active: false, loading: false, ...more });
let tabs: NativeTab[] = [];
const invoke = vi.fn(async (command: string) => command === "browser_tabs" ? tabs : command === "browser_endpoint" ? "http://127.0.0.1:1/segredo" : null);
const sent = (command: string) => invoke.mock.calls.filter(([name]) => name === command).map((call) => (call as unknown[])[1]);

let front: Element | null = null;
beforeEach(async () => {
  await i18n.changeLanguage("pt-BR");
  tabs = [tab("a", { active: true }), tab("b")];
  front = null;
  invoke.mockClear();
  Object.assign(window, { __TAURI__: { core: { invoke } } });
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockReturnValue(new DOMRect(10, 20, 300, 200));
  // O jsdom não desenha: na frente está o que o teste disser, ou o espaço da página.
  document.elementFromPoint = () => front ?? document.querySelector("section > div:last-child");
});
afterEach(() => {
  delete (window as { __TAURI__?: unknown }).__TAURI__;
  vi.restoreAllMocks();
});

const show = () => render(<QueryClientProvider client={new QueryClient()}><NativeBrowser /></QueryClientProvider>);

test("a página fica no espaço reservado, sai quando um menu passa na frente e volta depois", async () => {
  const view = show();
  await waitFor(() => expect(sent("browser_place").at(-1)).toEqual({ place: { x: 10, y: 20, width: 300, height: 200 } }));
  front = document.body;
  await waitFor(() => expect(sent("browser_place").at(-1)).toEqual({ place: null }));
  front = null;
  await waitFor(() => expect(sent("browser_place").at(-1)).toMatchObject({ place: { x: 10 } }));
  view.unmount();
  expect(sent("browser_place").at(-1)).toEqual({ place: null });
});

test("em dois painéis a página fica no último, e volta ao primeiro quando ele fecha", async () => {
  show();
  await screen.findByRole("button", { name: "a" });
  const second = show();
  expect(await screen.findByText("O navegador está aberto em outro painel.")).toBeTruthy();
  second.unmount();
  await waitFor(() => expect(screen.queryByText("O navegador está aberto em outro painel.")).toBeNull());
  await waitFor(() => expect(sent("browser_place").at(-1)).toMatchObject({ place: { x: 10 } }));
});

test("a barra troca, fecha e navega, e cita a página na conversa", async () => {
  const insert = vi.fn();
  const stop = registerActiveCompose({ insert });
  show();
  fireEvent.click(await screen.findByRole("button", { name: "b" }));
  fireEvent.click(screen.getByRole("button", { name: "Fechar b" }));
  fireEvent.click(screen.getByRole("button", { name: "Voltar" }));
  const address = screen.getByLabelText("Endereço");
  expect(address).toHaveProperty("value", "https://a.com/");
  fireEvent.change(address, { target: { value: "localhost:3000" } });
  fireEvent.submit(address);
  expect(sent("browser_select")).toEqual([{ id: "b" }]);
  expect(sent("browser_close")).toEqual([{ id: "b" }]);
  expect(sent("browser_go")).toEqual([{ url: null, action: "back" }, { url: "localhost:3000", action: null }]);
  fireEvent.click(screen.getByRole("button", { name: "Citar esta página na conversa" }));
  expect(insert).toHaveBeenCalledWith(expect.stringContaining("https://a.com/"));
  stop();
});

test("sem área ou coberto, não há lugar", () => {
  const box = document.createElement("div");
  document.body.append(box);
  front = box;
  expect(visiblePlace(box)).toEqual({ x: 10, y: 20, width: 300, height: 200 });
  front = document.body;
  expect(visiblePlace(box)).toBeNull();
  vi.mocked(Element.prototype.getBoundingClientRect).mockReturnValue(new DOMRect(0, 0, 0, 0));
  front = box;
  expect(visiblePlace(box)).toBeNull();
  box.remove();
});

test("o plugin recebe o controle das abas, e deixa de ter quando a preferência desliga", async () => {
  const call = vi.spyOn(api, "mcpAppCall").mockResolvedValue({});
  const action = { id: "panel", label: "Navegador", location: "screen" as const, native_browser: true };
  const plugin = (more: Partial<PluginInfo>) => ({ id: "browser", status: "enabled", embedded: true, actions: [action], ...more }) as PluginInfo;
  const hook = renderHook(({ plugins, wanted }) => useNativeBrowserLink(plugins, wanted, true), {
    // Um plugin de fora não recebe, mesmo dizendo que tem a tela.
    initialProps: { plugins: [plugin({ id: "fora", embedded: false })], wanted: true },
  });
  expect(call).not.toHaveBeenCalled();
  hook.rerender({ plugins: [plugin({})], wanted: true });
  await waitFor(() => expect(call).toHaveBeenCalledWith("plugin", "browser", "app_attach", { endpoint: "http://127.0.0.1:1/segredo" }));
  hook.rerender({ plugins: [plugin({})], wanted: false });
  await waitFor(() => expect(call).toHaveBeenLastCalledWith("plugin", "browser", "app_attach", { endpoint: "" }));
});
