import { afterEach, beforeEach, expect, test, vi } from "vitest";
import i18n from "@/lib/i18n";
import { fireEvent, render, renderHook, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { api, type PluginInfo } from "@/api";
import NativeBrowser, { visiblePlace, WebBrowser } from "@/components/NativeBrowser";
import { type NativeTab, useNativeBrowserLink } from "@/lib/native-browser";
import { registerActiveCompose } from "@/lib/mcp-apps";
import view from "../../crates/official-plugins/browser/view.html?raw";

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

/** O plugin do modo web: `state` responde cada `app_state`, e os gestos respondem `{ ok: true }` com o que o teste acrescentar. */
function webPlugin(state: (since: number, at: number) => Record<string, unknown> | Error, gesture: Record<string, unknown> = {}) {
  const calls: [string, Record<string, unknown>][] = [];
  vi.spyOn(api, "mcpAppCall").mockImplementation(async (_kind, _id, tool, args = {}) => {
    calls.push([tool, args]);
    if (tool !== "app_state") return { content: [], structuredContent: { ok: true, ...gesture } };
    await new Promise((done) => setTimeout(done, 5));
    const next = state(Number(args.since), calls.filter(([name]) => name === "app_state").length);
    if (next instanceof Error) throw next;
    return { content: [], structuredContent: { running: true, tabs: [tab("a", { active: true })], active_tab: "a", ...next } };
  });
  return { calls, sinces: () => calls.filter(([name]) => name === "app_state").map(([, args]) => args.since), of: (tool: string) => calls.filter(([name]) => name === tool).map(([, args]) => args) };
}
const frame = (seq: number) => ({ seq, frame_jpeg: "Q" + seq, width: 300, height: 200 });

test("no modo web, a resposta sem novidade não traz de volta o número de antes", async () => {
  const plugin = webPlugin((since, at) => at === 1 ? frame(500) : { seq: since || 500, unchanged: true });
  render(<WebBrowser pluginId="browser" />);
  await waitFor(() => expect(plugin.sinces()).toContain(500));
  fireEvent.click(screen.getByRole("button", { name: "Nova aba" }));
  await waitFor(() => expect(plugin.sinces().at(-1)).toBe(0));
  const seen = plugin.sinces().length;
  await waitFor(() => expect(plugin.sinces().length).toBeGreaterThan(seen + 3));
  expect(plugin.sinces().at(-1)).toBe(0);
});

test("no modo web, o erro do laço some quando o plugin volta a responder", async () => {
  const plugin = webPlugin((_, at) => at === 1 ? new Error("daemon reiniciando") : frame(at));
  render(<WebBrowser pluginId="browser" />);
  expect((await screen.findByRole("alert")).textContent).toContain("daemon reiniciando");
  await waitFor(() => expect(plugin.sinces().length).toBeGreaterThan(1), { timeout: 3000 });
  await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
});

test("no modo web, o painel recolhido não encolhe a página", async () => {
  vi.mocked(Element.prototype.getBoundingClientRect).mockReturnValue(new DOMRect(0, 0, 0, 0));
  const plugin = webPlugin(frame);
  const hidden = render(<WebBrowser pluginId="browser" />);
  await new Promise((done) => setTimeout(done, 250));
  expect(plugin.of("app_resize")).toEqual([]);
  hidden.unmount();
  vi.mocked(Element.prototype.getBoundingClientRect).mockReturnValue(new DOMRect(0, 0, 700, 400));
  render(<WebBrowser pluginId="browser" />);
  await waitFor(() => expect(plugin.of("app_resize").at(-1)).toEqual({ width: 700, height: 400 }));
});

test("no modo web, a roda rola só a página, e o clique mostra a confirmação que foi cancelada", async () => {
  const plugin = webPlugin((since) => frame(since + 1), { dismissed_dialog: "Apagar tudo?" });
  render(<WebBrowser pluginId="browser" />);
  const image = await screen.findByRole("img");
  // `false`: alguém chamou `preventDefault`, e ele valeu.
  expect(fireEvent.wheel(image, { clientX: 60, clientY: 70, deltaY: 120 })).toBe(false);
  await waitFor(() => expect(plugin.of("app_wheel")).toEqual([{ x: 50, y: 50, delta_x: 0, delta_y: 120 }]));
  fireEvent.click(image, { clientX: 60, clientY: 70 });
  expect(await screen.findByText(/Apagar tudo\?/)).toBeTruthy();
});

test("o painel do plugin lê a imagem do conteúdo estruturado e não encolhe a página escondida", async () => {
  vi.mocked(Element.prototype.getBoundingClientRect).mockReturnValue(new DOMRect(0, 0, 0, 0));
  const calls: string[] = [];
  let polls = 0;
  // Fora do iframe, a janela é a própria mãe: o teste responde no lugar do host.
  vi.spyOn(window, "postMessage").mockImplementation(((message: { id?: number; method: string; params: { name?: string } }) => {
    if (!message.id) return;
    const tool = message.params.name ?? "";
    calls.push(tool);
    // Depois do primeiro quadro o laço fica esperando, e para com o teste.
    if (tool === "app_state" && ++polls > 1) return;
    const result = message.method === "ui/initialize" ? { hostContext: { displayMode: "panel" } }
      : { content: [], structuredContent: { running: true, tabs: [], active_tab: "a", url: "https://a.com/", title: "A", ...frame(1) } };
    queueMicrotask(() => window.dispatchEvent(new MessageEvent("message", { source: window, data: { jsonrpc: "2.0", id: message.id, result } })));
  }) as typeof window.postMessage);
  const page = new DOMParser().parseFromString(view, "text/html");
  const code = page.querySelector("script")!.textContent!;
  const box = document.createElement("div");
  box.append(...page.body.children);
  document.body.append(box);
  new Function(code)();
  await waitFor(() => expect(box.querySelector("img")!.src).toBe("data:image/jpeg;base64,Q1"));
  await new Promise((done) => setTimeout(done, 200));
  expect(calls).not.toContain("app_resize");
  box.remove();
});
