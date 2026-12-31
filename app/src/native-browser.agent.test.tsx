import type { ReactNode } from "react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { toast } from "@ui-sdk/react/toast";
import i18n from "@/lib/i18n";
import { act, fireEvent, render, renderHook, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { api, type PluginInfo, type Service, type Task } from "@/api";
import NativeBrowser, { visiblePlace, WebBrowser } from "@/components/NativeBrowser";
import { RecordingBar } from "@/components/browser/RecordingBar";
import type { Recording } from "@/lib/browser-plugin";
import { type NativeTab, useNativeBrowserLink } from "@/lib/native-browser";
import { publishMcpAppToolResult, registerActiveCompose, registerComposeFiles } from "@/lib/mcp-apps";
import "@/lib/app-actions";
import { type ActionContext, useActionHandler } from "@/lib/actions";
import { UpdateUserSettingsContext, UserSettingsContext } from "@/lib/settings-context";
import { DEFAULT_SETTINGS } from "@/lib/user-settings";
import { browserTabs } from "@/lib/browser-tabs";
import { createBridge } from "@/plugin-kit/bridge";
import view from "../../crates/official-plugins/browser/view.html?raw";

const tab = (id: string, more: Partial<NativeTab> = {}): NativeTab => ({ id, title: id, url: `https://${id}.com/`, active: false, loading: false, can_back: false, can_forward: false, tasks: [], icon: null, device: null, ...more });
let tabs: NativeTab[] = [];
const invoke = vi.fn(async (command: string) => command === "browser_tabs" ? tabs : command === "browser_endpoint" ? "http://127.0.0.1:1/segredo" : null);
const sent = (command: string) => invoke.mock.calls.filter(([name]) => name === command).map((call) => (call as unknown[])[1]);

let front: Element | null = null;
/** O que o plugin responde a cada ferramenta do painel. */
let plugin: Record<string, (args: Record<string, unknown>) => Record<string, unknown>> = {};
const asked = (tool: string) => vi.mocked(api.mcpAppCall).mock.calls.filter((call) => call[2] === tool).map((call) => call[3]);
beforeEach(async () => {
  await i18n.changeLanguage("pt-BR");
  browserTabs.reset();
  tabs = [tab("a", { active: true, can_back: true }), tab("b")];
  vi.spyOn(api, "services").mockResolvedValue([]);
  vi.spyOn(api, "projects").mockResolvedValue([]);
  plugin = {};
  vi.spyOn(api, "mcpAppCall").mockImplementation(async (_kind, _id, tool, args) => ({ content: [], structuredContent: plugin[tool]?.(args) ?? {} }));
  front = null;
  invoke.mockClear();
  Object.assign(window, { __TAURI__: { core: { invoke } } });
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockReturnValue(new DOMRect(10, 20, 300, 200));
  // O jsdom não desenha: na frente está o que o teste disser, ou o espaço da página.
  document.elementFromPoint = () => front ?? document.querySelector("[data-slot=browser-page] > div:last-child");
});
afterEach(() => {
  delete (window as { __TAURI__?: unknown }).__TAURI__;
  vi.restoreAllMocks();
});

const inQuery = (node: ReactNode) => render(<QueryClientProvider client={new QueryClient()}>{node}</QueryClientProvider>);
const more = async (item: string) => {
  fireEvent.click(screen.getByRole("button", { name: "Mais opções do navegador" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: item }));
};
const show = () => inQuery(<NativeBrowser pluginId="browser" />);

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
  await screen.findByRole("tab", { name: "a" });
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
  fireEvent.click(await screen.findByRole("tab", { name: "b" }));
  fireEvent.click(screen.getByRole("button", { name: "Fechar b" }));
  fireEvent.click(screen.getByRole("button", { name: "Voltar" }));
  const address = screen.getByLabelText("Endereço");
  expect(address).toHaveProperty("value", "https://a.com/");
  fireEvent.change(address, { target: { value: "localhost:3000" } });
  fireEvent.submit(address);
  expect(sent("browser_select")).toEqual([{ id: "b" }]);
  expect(sent("browser_close")).toEqual([{ id: "b" }]);
  expect(sent("browser_go")).toEqual([{ url: null, action: "back" }, { url: "localhost:3000", action: null }]);
  await more("Citar esta página na conversa");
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
  inQuery(<WebBrowser pluginId="browser" />);
  await waitFor(() => expect(plugin.sinces()).toContain(500));
  fireEvent.click(screen.getByRole("button", { name: "Nova aba" }));
  await waitFor(() => expect(plugin.sinces().at(-1)).toBe(0));
  const seen = plugin.sinces().length;
  await waitFor(() => expect(plugin.sinces().length).toBeGreaterThan(seen + 3));
  expect(plugin.sinces().at(-1)).toBe(0);
});

test("no modo web, o erro do laço some quando o plugin volta a responder", async () => {
  const plugin = webPlugin((_, at) => at === 1 ? new Error("daemon reiniciando") : frame(at));
  inQuery(<WebBrowser pluginId="browser" />);
  expect((await screen.findByRole("alert")).textContent).toContain("daemon reiniciando");
  await waitFor(() => expect(plugin.sinces().length).toBeGreaterThan(1), { timeout: 3000 });
  await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
});

test("no modo web, o painel recolhido não encolhe a página", async () => {
  vi.mocked(Element.prototype.getBoundingClientRect).mockReturnValue(new DOMRect(0, 0, 0, 0));
  const plugin = webPlugin(frame);
  const hidden = inQuery(<WebBrowser pluginId="browser" />);
  await new Promise((done) => setTimeout(done, 250));
  expect(plugin.of("app_resize")).toEqual([]);
  hidden.unmount();
  vi.mocked(Element.prototype.getBoundingClientRect).mockReturnValue(new DOMRect(0, 0, 700, 400));
  inQuery(<WebBrowser pluginId="browser" />);
  await waitFor(() => expect(plugin.of("app_resize").at(-1)).toEqual({ width: 700, height: 400 }));
});

test("no modo web, a roda rola só a página, e o clique mostra a confirmação que foi cancelada", async () => {
  const plugin = webPlugin((since) => frame(since + 1), { dismissed_dialog: "Apagar tudo?" });
  inQuery(<WebBrowser pluginId="browser" />);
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
  new Function("av", code)(createBridge());
  await waitFor(() => expect(box.querySelector("img")!.src).toBe("data:image/jpeg;base64,Q1"));
  await new Promise((done) => setTimeout(done, 200));
  expect(calls).not.toContain("app_resize");
  box.remove();
});

test("no painel do plugin, o erro de um gesto fica até o próximo, e o AltGr do Windows escreve", async () => {
  const keys: unknown[] = [];
  let polls = 0;
  vi.spyOn(window, "postMessage").mockImplementation(((message: { id?: number; method: string; params: { name?: string; arguments?: { key?: string } } }) => {
    if (!message.id) return;
    const tool = message.params.name ?? "";
    if (tool === "app_key") keys.push(message.params.arguments?.key);
    if (tool === "app_state" && ++polls > 60) return;
    const failed = tool === "app_navigate";
    const result = message.method === "ui/initialize" ? { hostContext: { displayMode: "panel" } }
      : failed ? { isError: true, content: [{ type: "text", text: "não há página anterior" }] }
      : { content: [], structuredContent: { running: true, tabs: [], active_tab: "a", url: "https://a.com/", title: "A", ...frame(polls) } };
    setTimeout(() => window.dispatchEvent(new MessageEvent("message", { source: window, data: { jsonrpc: "2.0", id: message.id, result } })), 5);
  }) as typeof window.postMessage);
  const page = new DOMParser().parseFromString(view, "text/html");
  const code = page.querySelector("script")!.textContent!;
  const box = document.createElement("div");
  box.append(...page.body.children);
  document.body.append(box);
  new Function("av", code)(createBridge());
  const status = () => box.querySelector("#status-text")!.textContent;
  await waitFor(() => expect(status()).toBe("Conectado"));
  box.querySelector("#back-btn")!.dispatchEvent(new CustomEvent("action"));
  await waitFor(() => expect(status()).toBe("não há página anterior"));
  const seen = polls;
  await waitFor(() => expect(polls).toBeGreaterThan(seen + 3));
  expect(status()).toBe("não há página anterior");
  const wrap = box.querySelector("#viewport-wrap")!;
  fireEvent.keyDown(wrap, { key: "@", ctrlKey: true, altKey: true, modifierAltGraph: true });
  fireEvent.keyDown(wrap, { key: "k", ctrlKey: true });
  await waitFor(() => expect(status()).toBe("Conectado"));
  expect(keys).toEqual(["@"]);
  box.remove();
});

const go = (text: string) => {
  const address = screen.getByLabelText("Endereço");
  fireEvent.change(address, { target: { value: text } });
  fireEvent.submit(address);
};

test("o que não é endereço vira busca, no buscador escolhido", async () => {
  inQuery(<UserSettingsContext.Provider value={{ ...DEFAULT_SETTINGS, browserSearch: "duckduckgo" }}><NativeBrowser pluginId="browser" /></UserSettingsContext.Provider>);
  await screen.findByRole("tab", { name: "a" });
  go("react hooks");
  expect(sent("browser_go")).toEqual([{ url: "https://duckduckgo.com/?q=react%20hooks", action: null }]);
});

test("digitar sugere os serviços no ar e as páginas visitadas, e escolher abre", async () => {
  vi.mocked(api.services).mockResolvedValue([{ id: "s", name: "Loja", port: 3000, status: "ready", project_id: "p" }] as Service[]);
  plugin.app_history = ({ query }) => ({ pages: query === "lo" ? [{ url: "https://lojas.com/", title: "Lojas" }] : [] });
  show();
  await screen.findByRole("tab", { name: "a" });
  const address = screen.getByLabelText("Endereço");
  address.focus();
  fireEvent.input(address, { target: { value: "lo" } });
  expect(await screen.findByRole("option", { name: "Loja, localhost:3000" })).toBeTruthy();
  fireEvent.click(await screen.findByRole("option", { name: "Lojas, lojas.com" }));
  await waitFor(() => expect(sent("browser_go")).toEqual([{ url: "https://lojas.com/", action: null }]));
});

test("voltar e avançar só valem quando há para onde ir, e a página que carrega pode parar", async () => {
  tabs = [tab("a", { active: true, can_back: true, loading: true })];
  show();
  const stop = await screen.findByRole("button", { name: "Parar" });
  expect(screen.getByRole("button", { name: "Voltar" })).toHaveProperty("disabled", false);
  expect(screen.getByRole("button", { name: "Avançar" })).toHaveProperty("disabled", true);
  fireEvent.click(stop);
  expect(sent("browser_go")).toEqual([{ url: null, action: "stop" }]);
});

test("a aba vazia mostra os serviços e as páginas recentes, sem a página por cima", async () => {
  tabs = [tab("a", { active: true, url: "about:blank", title: "" })];
  vi.mocked(api.services).mockResolvedValue([
    { id: "s", name: "Loja", port: 3000, status: "ready", project_id: "p" }, { id: "x", name: "Parado", port: 4000, status: "stopped", project_id: "p" },
  ] as Service[]);
  plugin.app_history = () => ({ pages: [{ url: "https://lojas.com/", title: "Lojas" }] });
  show();
  fireEvent.click(await screen.findByRole("button", { name: /Loja.*localhost:3000/ }));
  fireEvent.click(await screen.findByRole("button", { name: /Lojas/ }));
  expect(sent("browser_go").map((args) => (args as { url: string }).url)).toEqual(["http://localhost:3000", "https://lojas.com/"]);
  expect(screen.queryByText("Parado")).toBeNull();
  expect(sent("browser_place").filter((args) => (args as { place: unknown }).place)).toEqual([]);
  fireEvent.click(screen.getByRole("button", { name: "Limpar" }));
  await waitFor(() => expect(asked("app_history_clear")).toHaveLength(1));
});

test("cada página aberta entra no histórico uma vez, e a que carrega espera", async () => {
  tabs = [tab("a", { active: true }), tab("b", { loading: true })];
  show();
  await waitFor(() => expect(asked("app_visit")).toEqual([{ url: "https://a.com/", title: "a" }]));
  await new Promise((done) => setTimeout(done, 100));
  expect(asked("app_visit")).toHaveLength(1);
});

test("o elemento apontado vai para o rascunho com o comentário e a imagem, sem mandar nada", async () => {
  const [insert, attach] = [vi.fn(), vi.fn()];
  const stops = [registerActiveCompose({ insert, taskId: "t1" }), registerComposeFiles("t1", attach)];
  let polls = 0;
  const element = { selector: "#ok", name: "button#ok", text: "OK", html: "<button>```</button>", url: "https://a.com/", title: "A" };
  plugin.app_pick = ({ action }) => action === "poll" && ++polls > 1 ? { state: "done", element, image: { data: btoa("png"), mime: "image/png" } } : { state: "waiting" };
  URL.createObjectURL ??= () => "blob:x";
  URL.revokeObjectURL ??= () => {};
  show();
  await screen.findByRole("tab", { name: "a" });
  fireEvent.click(screen.getByRole("button", { name: "Apontar um elemento" }));
  const comment = await screen.findByLabelText("O que mudar aqui?");
  fireEvent.change(comment, { target: { value: "Está torto" } });
  fireEvent.submit(comment);
  expect(attach.mock.calls[0][0][0]).toMatchObject({ name: "elemento.png", type: "image/png" });
  const text = insert.mock.calls[0][0] as string;
  expect(text.startsWith("Está torto\n\n")).toBe(true);
  expect(text).toContain("aba a.");
  expect(text.match(/```/g)).toHaveLength(2);
  expect(screen.queryByLabelText("O que mudar aqui?")).toBeNull();
  stops.forEach((stop) => stop());
});

test("sem conversa que receba, citar a página e apontar um elemento avisam em vez de sumir com o pedido", async () => {
  const error = vi.spyOn(toast, "error");
  let polls = 0;
  const element = { selector: "#ok", name: "button#ok", text: "OK", html: "<button></button>", url: "https://a.com/", title: "A" };
  plugin.app_pick = ({ action }) => action === "poll" && ++polls > 1 ? { state: "done", element, image: { data: btoa("png"), mime: "image/png" } } : { state: "waiting" };
  URL.createObjectURL ??= () => "blob:x";
  URL.revokeObjectURL ??= () => {};
  show();
  await screen.findByRole("tab", { name: "a" });
  await more("Citar esta página na conversa");
  await waitFor(() => expect(error).toHaveBeenCalledWith(expect.stringContaining("Abra uma conversa para citar")));

  // Uma conversa que só recebe texto.
  const insert = vi.fn();
  const stop = registerActiveCompose({ insert });
  fireEvent.click(screen.getByRole("button", { name: "Apontar um elemento" }));
  fireEvent.submit(await screen.findByLabelText("O que mudar aqui?"));
  expect(insert).toHaveBeenCalledOnce();
  expect(error).toHaveBeenLastCalledWith(expect.stringContaining("sem a imagem"));
  stop();
});

test("desistir de apontar tira a camada da página", async () => {
  plugin.app_pick = () => ({ state: "waiting" });
  show();
  await screen.findByRole("tab", { name: "a" });
  const pick = screen.getByRole("button", { name: "Apontar um elemento" });
  fireEvent.click(pick);
  await waitFor(() => expect(asked("app_pick")).toContainEqual({ id: "a", action: "poll" }));
  fireEvent.click(pick);
  await waitFor(() => expect(asked("app_pick").at(-1)).toEqual({ id: "a", action: "cancel" }));
});

test("o painel segue a aba do agent da conversa aberta, e não a das outras", async () => {
  const stop = registerActiveCompose({ insert: vi.fn(), taskId: "t1" });
  tabs = [tab("a", { active: true }), tab("b", { tasks: ["t1"] }), tab("c", { tasks: ["t2"] })];
  vi.spyOn(api, "task").mockImplementation(async (id) => ({ id, title: "Tarefa " + id }) as Task);
  show();
  expect(await screen.findByRole("img", { name: "Em uso por: Tarefa t2" })).toBeTruthy();
  const opened = (id: string) => JSON.stringify({ meta: { id, title: id } });
  act(() => publishMcpAppToolResult("t2", "browser__navigate", {}, opened("c")));
  act(() => publishMcpAppToolResult("t1", "browser__navigate", {}, opened("b")));
  await waitFor(() => expect(sent("browser_select")).toEqual([{ id: "b" }]));
  stop();
});

test("o tamanho de tela é o da aba, e a página ocupa um lugar na mesma proporção", async () => {
  tabs = [tab("a", { active: true, device: [390, 844] })];
  show();
  fireEvent.click(await screen.findByRole("button", { name: "Tamanho de tela: 390 × 844" }));
  fireEvent.click(await screen.findByRole("menuitemradio", { name: /Tablet/ }));
  await waitFor(() => expect(asked("app_device")).toEqual([{ id: "a", width: 820, height: 1180 }]));
});

test("um clique na interface devolve a página para a frente, e com ela fora da tela não faz nada", async () => {
  show();
  await waitFor(() => expect(sent("browser_place").at(-1)).toMatchObject({ place: { x: 10 } }));
  fireEvent.pointerDown(document.body);
  await waitFor(() => expect(sent("browser_raise")).toHaveLength(2));
  front = document.body;
  await waitFor(() => expect(sent("browser_place").at(-1)).toEqual({ place: null }));
  fireEvent.pointerDown(document.body);
  await new Promise((done) => setTimeout(done, 200));
  expect(sent("browser_raise")).toHaveLength(2);
});

test("com o agent trabalhando na aba, um halo e o aviso no endereço dizem quem é; parado, o aviso continua e o halo sai", async () => {
  tabs = [tab("a", { active: true, tasks: ["t1"] })];
  const task = (status: string) => ({ id: "t1", title: "Buscas", agent: "claude_code", status }) as Task;
  const get = vi.spyOn(api, "task").mockResolvedValue(task("running"));
  const client = new QueryClient();
  // No app, quem atende é o `TaskActionHost`.
  const cancel = vi.fn<(ctx: ActionContext) => void>();
  renderHook(() => useActionHandler("task.cancel", cancel));
  const { container } = render(<QueryClientProvider client={client}><NativeBrowser pluginId="browser" /></QueryClientProvider>);
  const halo = () => container.querySelector('[data-slot="browser-halo"]');
  expect(await screen.findByText("Claude está usando esta aba · Buscas")).toBeTruthy();
  expect(halo()!.closest("[data-brand]")!.getAttribute("data-brand")).toBe("anthropic");
  fireEvent.click(screen.getByRole("button", { name: "Parar" }));
  expect(cancel).toHaveBeenCalledWith(expect.objectContaining({ surface: "button" }));
  expect(cancel.mock.calls[0][0].payload).toMatchObject({ task: { id: "t1" } });
  // O halo fica em volta: a página continua no lugar dela.
  await waitFor(() => expect(sent("browser_place").at(-1)).toMatchObject({ place: { x: 10 } }));
  get.mockResolvedValue(task("completed"));
  await act(() => client.invalidateQueries());
  expect(await screen.findByText("Aba do Claude · Buscas")).toBeTruthy();
  expect(halo()).toBeNull();
  expect(screen.queryByRole("button", { name: "Parar" })).toBeNull();
});

test("desligado nas configurações, nem halo nem aviso", async () => {
  tabs = [tab("a", { active: true, tasks: ["t1"] })];
  vi.spyOn(api, "task").mockResolvedValue({ id: "t1", title: "Buscas", agent: "codex", status: "running" } as Task);
  const { container } = inQuery(<UserSettingsContext.Provider value={{ ...DEFAULT_SETTINGS, browserPresence: false }}><NativeBrowser pluginId="browser" /></UserSettingsContext.Provider>);
  expect(await screen.findByRole("img", { name: "Em uso por: Buscas" })).toBeTruthy();
  expect(container.querySelector('[data-slot="browser-halo"]')).toBeNull();
  expect(screen.queryByText(/está usando esta aba/)).toBeNull();
});

test("a gravação chega em pedaços e vai para o rascunho da conversa", async () => {
  const attach = vi.fn();
  const stops = [registerActiveCompose({ insert: vi.fn(), taskId: "t1" }), registerComposeFiles("t1", attach)];
  plugin.app_record = ({ action }) => action === "stop" ? { name: "navegador-1.gif", seconds: 4.3, kb: 566 } : { recording: action === "status" ? null : true };
  plugin.app_recording = ({ offset }) => offset === 0 ? { data: btoa("GIF"), next: 3 } : { data: btoa("89a"), next: null };
  URL.createObjectURL ??= () => "blob:x";
  URL.revokeObjectURL ??= () => {};
  show();
  await screen.findByRole("tab", { name: "a" });
  await more("Gravar esta aba em GIF");
  fireEvent.click(await screen.findByRole("button", { name: "Parar a gravação" }));
  fireEvent.click(await screen.findByRole("button", { name: "Pôr na mensagem" }));
  const [file] = attach.mock.calls[0][0] as File[];
  expect([file.name, file.type, file.size]).toEqual(["navegador-1.gif", "image/gif", 6]);
  expect(asked("app_record").filter(({ action }) => action !== "status")).toEqual([{ id: "a", action: "start" }, { id: "a", action: "stop" }]);
  expect(screen.queryByRole("group", { name: "Gravação" })).toBeNull();
  stops.forEach((stop) => stop());
});

test("o painel que volta à tela ainda para a gravação que deixou, e termina a que passou do tempo", async () => {
  let recorded = 12;
  plugin.app_record = ({ action }) => action === "stop" ? { name: "navegador-1.gif", seconds: 12, kb: 5 } : { recording: recorded };
  plugin.app_recording = () => ({ data: btoa("GIF"), next: null });
  URL.createObjectURL ??= () => "blob:x";
  URL.revokeObjectURL ??= () => {};
  const { unmount } = show();
  expect(await screen.findByRole("button", { name: "Parar a gravação" })).toBeTruthy();
  expect(asked("app_record").some(({ action }) => action === "stop")).toBe(false);
  unmount();
  recorded = 120;
  show();
  expect(await screen.findByRole("group", { name: "Gravação" })).toBeTruthy();
});

test("um ícone que não é uma imagem não derruba o painel", async () => {
  tabs = [tab("a", { active: true, icon: "data:image/png;base64,!!!invalido!!!" })];
  show();
  expect(await screen.findByRole("tab", { name: "a" })).toBeTruthy();
});

test("as DevTools são da aba à vista, e só na janela do app", async () => {
  show();
  await screen.findByRole("tab", { name: "a" });
  await more("Abrir as DevTools");
  expect(sent("browser_devtools")).toEqual([{ id: "a" }]);
  webPlugin(frame);
  const web = inQuery(<WebBrowser pluginId="browser" />);
  await within(web.container).findByRole("img", { name: "Navegador" });
  fireEvent.click(within(web.container).getByRole("button", { name: "Mais opções do navegador" }));
  expect(await screen.findByRole("menuitem", { name: "Gravar esta aba em GIF" })).toBeTruthy();
  expect(screen.queryByRole("menuitem", { name: "Abrir as DevTools" })).toBeNull();
});

test("no modo web, o AltGr do Windows escreve e os atalhos continuam do app", async () => {
  const plugin = webPlugin(() => frame(1));
  inQuery(<WebBrowser pluginId="browser" />);
  const page = (await screen.findByRole("img", { name: "Navegador" })).parentElement!;
  fireEvent.keyDown(page, { key: "@", ctrlKey: true, altKey: true, modifierAltGraph: true });
  fireEvent.keyDown(page, { key: "AltGraph", modifierAltGraph: true });
  fireEvent.keyDown(page, { key: "k", ctrlKey: true });
  fireEvent.keyDown(page, { key: "a" });
  await waitFor(() => expect(plugin.of("app_key")).toEqual([{ key: "@" }, { key: "a" }]));
});

test("a conversa aberta que não recebe arquivos não pede para abrir uma conversa", async () => {
  URL.createObjectURL ??= () => "blob:x";
  URL.revokeObjectURL ??= () => {};
  render(<RecordingBar recording={{ name: "navegador-1.gif", seconds: 4, kb: 5 } as Recording} gif={new Blob(["GIF"])} onDone={vi.fn()} />);
  const send = screen.getByRole("button", { name: "Pôr na mensagem" });
  fireEvent.click(send);
  expect(screen.getByRole("alert").textContent).toBe("Abra uma conversa para anexar a gravação, ou salve o arquivo.");
  const stop = registerActiveCompose({ insert: vi.fn(), taskId: "t1" });
  fireEvent.click(send);
  expect(screen.getByRole("alert").textContent).toMatch(/^A conversa aberta não recebe arquivos agora/);
  stop();
});

test("limpar o histórico que falha é avisado", async () => {
  tabs = [tab("a", { active: true, url: "about:blank", title: "" })];
  plugin.app_history = () => ({ pages: [{ url: "https://lojas.com/", title: "Lojas" }] });
  vi.mocked(api.mcpAppCall).mockImplementation(async (_kind, _id, tool, args) => {
    if (tool === "app_history_clear") throw new Error("o plugin está parado");
    return { content: [], structuredContent: plugin[tool]?.(args!) ?? {} };
  });
  const error = vi.spyOn(toast, "error");
  show();
  fireEvent.click(await screen.findByRole("button", { name: "Limpar" }));
  await waitFor(() => expect(error).toHaveBeenCalledWith("Não foi possível limpar o histórico: o plugin está parado"));
});

const names = () => screen.getAllByRole("tab").map((item) => item.getAttribute("aria-label"));
const option = async (of: string, item: string) => {
  fireEvent.contextMenu(screen.getByRole("tab", { name: of }));
  fireEvent.click(await screen.findByRole("menuitem", { name: item }));
};

test("as abas dos agents ficam depois das suas, e a ordem e as fixadas são de quem usa", async () => {
  tabs = [tab("x", { tasks: ["t1"] }), tab("a", { active: true }), tab("b"), tab("c")];
  vi.spyOn(api, "task").mockImplementation(async (id) => ({ id, title: "Tarefa " + id }) as Task);
  show();
  await screen.findByRole("tab", { name: "a" });
  expect(names()).toEqual(["a", "b", "c", "x"]);
  await option("c", "Mover para a esquerda");
  expect(names()).toEqual(["a", "c", "b", "x"]);
  await option("b", "Fixar aba");
  expect(names()).toEqual(["b", "a", "c", "x"]);
  expect(screen.queryByRole("button", { name: "Fechar b" })).toBeNull();
});

test("fechar a aba à vista mostra a seguinte da tela, e a fechada reabre no endereço dela", async () => {
  tabs = [tab("a", { active: true }), tab("b"), tab("c")];
  show();
  await screen.findByRole("tab", { name: "a" });
  await option("c", "Mover para a esquerda");
  fireEvent(screen.getByRole("tab", { name: "a" }), new MouseEvent("auxclick", { bubbles: true, button: 1 }));
  await waitFor(() => expect(sent("browser_close")).toEqual([{ id: "a" }]));
  expect(sent("browser_select")).toEqual([{ id: "c" }]);
  await option("b", "Reabrir aba fechada");
  expect(sent("browser_open")).toEqual([{ url: "https://a.com/" }]);
});

test("na lateral, cada tarefa tem o seu grupo, e trocar o lugar das abas não remonta a página", async () => {
  tabs = [tab("a", { active: true }), tab("x", { tasks: ["t1"] })];
  vi.spyOn(api, "task").mockImplementation(async (id) => ({ id, title: "Tarefa " + id }) as Task);
  const update = vi.fn();
  const client = new QueryClient();
  const at = (place: "top" | "side") => (
    <QueryClientProvider client={client}><UpdateUserSettingsContext.Provider value={update}>
      <UserSettingsContext.Provider value={{ ...DEFAULT_SETTINGS, browserTabs: place }}><NativeBrowser pluginId="browser" /></UserSettingsContext.Provider>
    </UpdateUserSettingsContext.Provider></QueryClientProvider>
  );
  const { container, rerender } = render(at("top"));
  await screen.findByRole("tab", { name: "a" });
  const page = container.querySelector("[data-slot=browser-page]");
  await more("Abas na lateral");
  expect(update).toHaveBeenLastCalledWith({ browserTabs: "side" });
  rerender(at("side"));
  expect(screen.getByRole("tablist").getAttribute("aria-orientation")).toBe("vertical");
  expect(screen.getByText("Suas")).toBeTruthy();
  expect(await screen.findByText("Tarefa t1")).toBeTruthy();
  expect(container.querySelector("[data-slot=browser-page]")).toBe(page);
  fireEvent.click(screen.getByRole("button", { name: "Mostrar só os ícones" }));
  expect(update).toHaveBeenLastCalledWith({ browserTabs: "icons" });
});

test("a lista mostra todas as abas e leva à escolhida", async () => {
  show();
  fireEvent.click(await screen.findByRole("button", { name: "Todas as abas" }));
  fireEvent.click(await screen.findByRole("option", { name: "b" }));
  await waitFor(() => expect(sent("browser_select")).toEqual([{ id: "b" }]));
});

test("parado, o endereço mostra só o site e o caminho; com o foco, o endereço completo", async () => {
  tabs = [tab("a", { active: true, url: "https://a.com/entrar?x=1" })];
  const { container } = show();
  await screen.findByRole("tab", { name: "a" });
  const short = () => container.querySelector("[data-slot=browser-address]");
  expect(short()!.textContent).toBe("a.com/entrar?x=1");
  const address = screen.getByLabelText("Endereço");
  fireEvent.focus(address);
  expect(short()).toBeNull();
  expect(address).toHaveProperty("value", "https://a.com/entrar?x=1");
  expect(address.className).not.toContain("text-transparent");
  fireEvent.blur(address);
  expect(short()).not.toBeNull();
});
