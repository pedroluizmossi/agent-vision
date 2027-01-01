import { setPanelFolder, usePanelFolder } from "@/lib/panel-folder";
import { afterEach, describe, expect, it, vi, beforeEach } from "vitest";
import "@/lib/app-actions";
import { configureShortcuts, useShortcutDispatcher } from "@/lib/actions";
import { reloadPaneZoom } from "@/lib/pane-zoom";
import { ZoomPane } from "./components/ZoomPane";
import i18n from "@/lib/i18n";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { act } from "react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { api } from "./api";
import { McpAppHost } from "./components/mcp-apps/McpAppHost";
import * as links from "./lib/links";
import { McpAppConversation, publishMcpAppToolResult, registerActiveCompose, type McpAppControlRef } from "./lib/mcp-apps";

function Shortcuts() {
  useShortcutDispatcher();
  return null;
}

function renderWithProviders(ui: React.ReactElement) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(<QueryClientProvider client={client}>{ui}</QueryClientProvider>);
}

/** Monta o app e troca a janela do iframe por uma que anota o que recebe. `say`: o app fala com o hospedeiro. */
async function mounted(ui: (toolResult?: Record<string, unknown>) => React.ReactElement, first?: Record<string, unknown>) {
  vi.spyOn(api, "mcpAppResource").mockResolvedValue({ uri: "ui://a/b", mimeType: "text/html;profile=mcp-app", html: "<p>oi</p>" });
  const client = new QueryClient();
  const wrap = (child: React.ReactElement) => <QueryClientProvider client={client}>{child}</QueryClientProvider>;
  const view = render(wrap(ui(first)));
  const frame = await screen.findByTitle<HTMLIFrameElement>("App");
  const postMessage = vi.fn();
  Object.defineProperty(frame, "contentWindow", { value: { postMessage }, configurable: true });
  const post = (data: object, source: unknown = frame.contentWindow) =>
    act(() => void window.dispatchEvent(new MessageEvent("message", { source: source as Window, data })));
  const say = (data: object) => post({ jsonrpc: "2.0", ...data });
  const sent = (id: number) => postMessage.mock.calls.map(([m]) => m as { id?: unknown; result?: Record<string, unknown>; error?: unknown }).findLast((m) => m.id === id);
  const results = () => postMessage.mock.calls.filter(([m]) => (m as { method?: string }).method === "ui/notifications/tool-result");
  return { client, frame, post, postMessage, say, sent, results, rerender: (result: Record<string, unknown>) => view.rerender(wrap(ui(result))) };
}

describe("McpAppHost", () => {
  beforeEach(async () => {
  await i18n.changeLanguage("pt-BR");
    vi.restoreAllMocks();
  });
  afterEach(() => configureShortcuts({ keymap: {}, enabled: true }));

  it("monta iframe isolado sem allow-same-origin e carrega recurso ui://", async () => {
    const resourceSpy = vi.spyOn(api, "mcpAppResource").mockResolvedValue({
      uri: "ui://excalidraw/board.html",
      mimeType: "text/html;profile=mcp-app",
      html: "<div>Excalidraw</div>",
    });

    renderWithProviders(
      <McpAppHost kind="plugin" sourceId="excalidraw" uri="ui://excalidraw/board.html" title="Excalidraw" />,
    );

    const frame = await screen.findByTitle("Excalidraw");
    expect(resourceSpy).toHaveBeenCalledWith("plugin", "excalidraw", "ui://excalidraw/board.html");
    expect(frame.getAttribute("sandbox")).toBe("allow-scripts");
    expect(frame.getAttribute("src")).toContain("/mcp-app-frame");
  });

  it("roteia tools/call do iframe para a mesma fonte", async () => {
    vi.spyOn(api, "mcpAppResource").mockResolvedValue({
      uri: "ui://excalidraw/board.html",
      mimeType: "text/html;profile=mcp-app",
      html: "<div>Excalidraw</div>",
    });
    const callSpy = vi.spyOn(api, "mcpAppCall").mockResolvedValue({
      content: [{ type: "text", text: "{\"boards\":[]}" }],
    });

    renderWithProviders(
      <McpAppHost kind="plugin" sourceId="excalidraw" uri="ui://excalidraw/board.html" title="Excalidraw" />,
    );

    const frame = (await screen.findByTitle("Excalidraw")) as HTMLIFrameElement;
    const postMessage = vi.fn();
    Object.defineProperty(frame, "contentWindow", {
      value: { postMessage },
      configurable: true,
    });

    window.dispatchEvent(
      new MessageEvent("message", {
        source: frame.contentWindow,
        data: { jsonrpc: "2.0", id: 7, method: "tools/call", params: { name: "list_boards", arguments: {} } },
      }),
    );

    await waitFor(() => {
      expect(callSpy).toHaveBeenCalledWith("plugin", "excalidraw", "list_boards", {}, undefined);
    });
    await waitFor(() => {
      expect(postMessage).toHaveBeenCalledWith(
        { jsonrpc: "2.0", id: 7, result: { content: [{ type: "text", text: "{\"boards\":[]}" }] } },
        "*",
      );
    });
  });

  it("entrega o resultado uma vez, mesmo com a conversa se redesenhando", async () => {
    const result = (text: string) => ({ content: [{ type: "text", text }] });
    const app = await mounted((toolResult) => <McpAppHost kind="plugin" sourceId="a" uri="ui://a/b" title="App" toolResult={toolResult} />, result("um"));
    app.say({ method: "ui/notifications/initialized" });
    expect(app.results()).toHaveLength(1);
    app.rerender(result("um"));
    expect(app.results()).toHaveLength(1);
    app.rerender(result("dois"));
    expect(app.results()).toHaveLength(2);
  });

  it("o painel só abre arquivo com o foco nele, e nunca com um caminho que sai do projeto", async () => {
    const open = vi.fn();
    const app = await mounted(() => <McpAppHost kind="plugin" sourceId="a" uri="ui://a/b" title="App" fullBleed onOpenFile={open} />);
    const ask = (params: object) => app.say({ method: "ui/notifications/agent-vision/open-file", params });
    const file = { projectId: "p1", path: "src/a.ts", mode: "view" };
    ask(file);
    expect(open).not.toHaveBeenCalled();
    vi.spyOn(document, "activeElement", "get").mockReturnValue(app.frame);
    ask({ ...file, line: 3 });
    expect(open).toHaveBeenCalledWith({ ...file, line: 3 });
    for (const path of ["../fora", "/etc/passwd", "src//a.ts", "./a.ts", ""]) ask({ ...file, path });
    ask({ ...file, mode: "apagar" });
    expect(open).toHaveBeenCalledTimes(1);
    ask({ projectId: "p1", path: "", mode: "external" });
    expect(open).toHaveBeenCalledTimes(2);
  });

  it("o painel em uso pede um projeto novo e recebe o que o usuário adicionou, ou nada", async () => {
    const add = vi.fn().mockResolvedValueOnce("p2").mockResolvedValueOnce(null);
    const app = await mounted(() => <McpAppHost kind="plugin" sourceId="a" uri="ui://a/b" title="App" fullBleed onAddProject={add} />);
    const answers = vi.spyOn(app.frame.contentWindow!, "postMessage");
    const ask = (id: number) => app.say({ id, method: "ui/agent-vision/add-project", params: {} });
    ask(1);
    expect(add).not.toHaveBeenCalled();
    expect(answers).toHaveBeenLastCalledWith(expect.objectContaining({ id: 1, error: expect.anything() }), "*");
    vi.spyOn(document, "activeElement", "get").mockReturnValue(app.frame);
    ask(2);
    await waitFor(() => expect(answers).toHaveBeenLastCalledWith({ jsonrpc: "2.0", id: 2, result: { projectId: "p2" } }, "*"));
    ask(3);
    await waitFor(() => expect(answers).toHaveBeenLastCalledWith({ jsonrpc: "2.0", id: 3, result: { projectId: null } }, "*"));
  });

  it("o painel recebe o espaço de trabalho do topo e, em uso, pede para editar um", async () => {
    const edit = vi.fn().mockResolvedValue("w1");
    const space = { id: "w1", name: "Loja", projects: ["p1", "p2"] };
    const app = await mounted(() => <McpAppHost kind="plugin" sourceId="a" uri="ui://a/b" title="App" fullBleed screenWorkspace={space} projectsRevision={3} onEditWorkspace={edit} />);
    app.say({ id: 1, method: "ui/initialize", params: {} });
    expect(app.sent(1)!.result!.hostContext).toMatchObject({ "agent-vision/workspace": space, "agent-vision/projects-revision": 3 });
    const answers = vi.spyOn(app.frame.contentWindow!, "postMessage");
    const ask = (id: number) => app.say({ id, method: "ui/agent-vision/edit-workspace", params: { workspaceId: "w1" } });
    ask(2);
    expect(edit).not.toHaveBeenCalled();
    vi.spyOn(document, "activeElement", "get").mockReturnValue(app.frame);
    ask(3);
    await waitFor(() => expect(answers).toHaveBeenLastCalledWith({ jsonrpc: "2.0", id: 3, result: { workspaceId: "w1" } }, "*"));
    expect(edit).toHaveBeenCalledExactlyOnceWith("w1");
  });

  it("a pasta escolhida num painel chega aos outros e continua ao reabrir", async () => {
    const id = "0198f0a4-7b7e-7d0e-9d5b-0123456789ab";
    const Panel = () => <McpAppHost kind="plugin" sourceId="a" uri="ui://a/b" title="App" fullBleed screenFolder={usePanelFolder()} onFolder={setPanelFolder} />;
    const app = await mounted(() => <Panel />);
    app.say({ id: 1, method: "ui/initialize", params: {} });
    expect(app.sent(1)!.result!.hostContext).not.toHaveProperty("agent-vision/folder");
    app.say({ method: "ui/notifications/initialized" });
    app.post({ __av_mcp_frame: { mounted: true } });
    for (const folder of [`ws:${id}`, "../tokens", undefined]) app.say({ method: "ui/notifications/agent-vision/folder", params: { folder } });
    await waitFor(() => expect(app.postMessage).toHaveBeenCalledWith(expect.objectContaining({
      method: "ui/notifications/host-context-changed", params: expect.objectContaining({ "agent-vision/folder": `ws:${id}` }),
    }), "*"));
    expect(localStorage.getItem("av.panelFolder")).toBe(`"ws:${id}"`);
    app.say({ method: "ui/notifications/agent-vision/folder", params: { folder: null } });
    app.say({ id: 2, method: "ui/initialize", params: {} });
    expect(app.sent(2)!.result!.hostContext).toMatchObject({ "agent-vision/folder": null });
  });

  it("o aviso de medida do navegador não aparece como erro do app", async () => {
    const app = await mounted(() => <McpAppHost kind="plugin" sourceId="a" uri="ui://a/b" title="App" fullBleed />);
    const frame = (error: string) => act(() => void window.dispatchEvent(new MessageEvent("message", { source: app.frame.contentWindow, data: { __av_mcp_frame: { error } } })));
    frame("ResizeObserver loop completed with undelivered notifications.");
    expect(screen.queryByText(/ResizeObserver/)).toBeNull();
    frame("SyntaxError: quebrou");
    expect(screen.getByText(/quebrou/)).toBeTruthy();
  });

  it("um link pedido pelo app só abre com o clique do usuário", async () => {
    const open = vi.spyOn(links, "openExternal").mockResolvedValue(undefined);
    const app = await mounted(() => <McpAppHost kind="connection" sourceId="a" uri="ui://a/b" title="App" />);
    app.say({ id: 1, method: "ui/open-link", params: { url: "http://a.com" } });
    expect(screen.queryByRole("button", { name: "Abrir link" })).toBeNull();
    app.say({ id: 2, method: "ui/open-link", params: { url: "https://a.com/?dado=1" } });
    expect(open).not.toHaveBeenCalled();
    expect(screen.getByText(/https:\/\/a\.com\/\?dado=1/)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Abrir link" }));
    expect(open).toHaveBeenCalledExactlyOnceWith("https://a.com/?dado=1");
  });

  // Os nomes que o esquema do SDK oficial (`McpUiHostContext`) aceita, dos que usamos: um fora da lista derruba a conexão inteira.
  const STANDARD = [
    "--color-background-primary", "--color-background-secondary", "--color-background-inverse", "--color-text-primary",
    "--color-text-secondary", "--color-text-inverse", "--color-text-danger", "--color-border-primary", "--color-border-danger",
    "--color-ring-primary", "--border-radius-md", "--font-sans",
  ];

  it("a resposta do ui/initialize só usa os modos e as variáveis que o SDK oficial aceita", async () => {
    document.documentElement.style.setProperty("--ui-background", "#123456");
    for (const [fullBleed, displayMode, available] of [[false, "inline", ["inline", "fullscreen"]], [true, "fullscreen", ["fullscreen"]]] as const) {
      const app = await mounted(() => <McpAppHost kind="plugin" sourceId="a" uri="ui://a/b" title="App" fullBleed={fullBleed} projectId="p1" />);
      app.say({ id: 1, method: "ui/initialize", params: {} });
      const context = app.sent(1)!.result!.hostContext as { styles: { variables: Record<string, string> } };
      expect(context).toMatchObject({ displayMode, availableDisplayModes: available, projectId: "p1", "agent-vision/panel": fullBleed });
      expect(context.styles.variables["--color-background-primary"]).toBe("#123456");
      expect(Object.keys(context.styles.variables).filter((name) => !STANDARD.includes(name))).toEqual([]);
      app.say({ id: 2, method: "ui/request-display-mode", params: { mode: "pip" } });
      expect(app.sent(2)!.result).toEqual({ mode: displayMode });
      cleanup();
    }
    document.documentElement.style.removeProperty("--ui-background");
  });

  it("mudar o tamanho da letra do app chega ao iframe aberto", async () => {
    // Sem `matchMedia`, como no jsdom, o app não acompanha a aparência.
    vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener: () => {}, removeEventListener: () => {} }));
    const root = document.documentElement;
    root.style.fontSize = "16px";
    const app = await mounted(() => <McpAppHost kind="plugin" sourceId="a" uri="ui://a/b" title="App" />);
    act(() => void window.dispatchEvent(new MessageEvent("message", { source: app.frame.contentWindow, data: { __av_mcp_frame: { mounted: true } } })));
    const sent = vi.spyOn(app.frame.contentWindow!, "postMessage");
    root.style.fontSize = "18px";
    root.setAttribute("data-av-font-size", "lg");
    await waitFor(() => expect(sent).toHaveBeenCalledWith(
      { __av_mcp_boot: { theme: expect.objectContaining({ fontSize: "18px" }) } }, "*"));
    root.style.removeProperty("font-size");
    root.removeAttribute("data-av-font-size");
    cleanup();
    vi.unstubAllGlobals();
  });

  it("ignora o que vem de outra janela", async () => {
    const call = vi.spyOn(api, "mcpAppCall").mockResolvedValue({ content: [] });
    const app = await mounted(() => <McpAppHost kind="plugin" sourceId="a" uri="ui://a/b" title="App" />);
    const request = { jsonrpc: "2.0", id: 1, method: "tools/call", params: { name: "apagar" } };
    app.post(request, window);
    app.post(request, { postMessage: vi.fn() });
    expect(call).not.toHaveBeenCalled();
    app.post(request);
    expect(call).toHaveBeenCalledOnce();
  });

  it("ui/message só chega ao rascunho com o clique, e uma sem texto é recusada", async () => {
    const insert = vi.fn();
    const stop = registerActiveCompose({ insert });
    const app = await mounted(() => <McpAppHost kind="plugin" sourceId="a" uri="ui://a/b" title="App" />);
    app.say({ id: 1, method: "ui/message", params: { role: "user", content: [{ type: "image", data: "x" }] } });
    expect(app.sent(1)).toMatchObject({ error: { code: -32602 } });
    expect(screen.queryByRole("button", { name: "Inserir no rascunho" })).toBeNull();
    app.say({ id: 2, method: "ui/message", params: { role: "user", content: { type: "text", text: "um bloco só" } } });
    expect(app.sent(2)!.result).toEqual({ accepted: true });
    expect(insert).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Inserir no rascunho" }));
    expect(insert).toHaveBeenCalledExactlyOnceWith("um bloco só");
    stop();
  });

  it("um cartão escreve no rascunho da própria conversa, e a encerrada não tem onde escrever", async () => {
    const [own, other] = [vi.fn(), vi.fn()];
    const stop = registerActiveCompose({ insert: other });
    const control: McpAppControlRef = { current: null };
    let compose: { insert: typeof own } | null = { insert: own };
    const app = await mounted(() => (
      <McpAppConversation value={{ compose }}><McpAppHost kind="plugin" sourceId="a" uri="ui://a/b" title="App" control={control} /></McpAppConversation>
    ));
    app.say({ id: 1, method: "ui/message", params: { text: "oi" } });
    fireEvent.click(screen.getByRole("button", { name: "Inserir no rascunho" }));
    expect(own).toHaveBeenCalledExactlyOnceWith("oi");
    compose = null;
    app.rerender({});
    app.say({ id: 2, method: "ui/message", params: { text: "de novo" } });
    expect(screen.getByRole("button", { name: "Copiar" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Inserir no rascunho" })).toBeNull();
    expect(other).not.toHaveBeenCalled();

    // Sem copiar, a mensagem continua à vista.
    const writeText = vi.fn().mockRejectedValueOnce(new Error("negado")).mockResolvedValue(undefined);
    Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText } });
    fireEvent.click(screen.getByRole("button", { name: "Copiar" }));
    await waitFor(() => expect(writeText).toHaveBeenCalledOnce());
    await act(async () => {});
    fireEvent.click(screen.getByRole("button", { name: "Copiar" }));
    await waitFor(() => expect(screen.queryByText("de novo")).toBeNull());
    stop();
  });

  it("a tela cheia pedida pelo app espera o clique e vai para a camada de cima sem recriar o iframe", async () => {
    const showPopover = vi.fn();
    HTMLElement.prototype.showPopover = showPopover;
    const app = await mounted(() => <McpAppHost kind="connection" sourceId="a" uri="ui://a/b" title="App" />);
    app.post({ __av_mcp_frame: { mounted: true } });
    app.say({ method: "ui/notifications/initialized" });
    app.say({ id: 1, method: "ui/request-display-mode", params: { mode: "fullscreen" } });
    expect(app.sent(1)!.result).toEqual({ mode: "inline" });
    expect(showPopover).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Permitir tela cheia" }));
    expect(showPopover).toHaveBeenCalledOnce();
    expect(app.frame.closest("[popover=manual]")).toBeTruthy();
    expect(screen.getByTitle("App")).toBe(app.frame);
    expect(app.postMessage).toHaveBeenLastCalledWith(expect.objectContaining({ params: expect.objectContaining({ displayMode: "fullscreen" }) }), "*");
    app.say({ id: 2, method: "ui/request-display-mode", params: { mode: "inline" } });
    expect(app.sent(2)!.result).toEqual({ mode: "inline" });
    expect(app.frame.closest("[popover]")).toBeNull();
    Reflect.deleteProperty(HTMLElement.prototype, "showPopover");
  });

  it("uma releitura que falha não derruba o app, e uma casca nova recebe tudo de novo", async () => {
    const result = { content: [{ type: "text", text: "um" }] };
    const app = await mounted((toolResult) => <McpAppHost kind="plugin" sourceId="a" uri="ui://a/b" title="App" toolResult={toolResult} />, result);
    const boots = () => app.postMessage.mock.calls.filter(([m]) => (m as { __av_mcp_boot?: { html?: string } }).__av_mcp_boot?.html).length;
    app.post({ __av_mcp_frame: { ready: true } });
    app.say({ method: "ui/notifications/initialized" });
    expect([boots(), app.results().length]).toEqual([1, 1]);

    vi.mocked(api.mcpAppResource).mockRejectedValue(new Error("o plugin está subindo"));
    await act(() => app.client.invalidateQueries());
    expect(api.mcpAppResource).toHaveBeenCalledTimes(2);
    expect(screen.getByTitle("App")).toBe(app.frame);
    expect(screen.queryByText("o plugin está subindo")).toBeNull();

    // O app chamou `location.reload()`: a casca abriu de novo, vazia.
    app.post({ __av_mcp_frame: { ready: true } });
    expect([boots(), app.results().length]).toEqual([2, 1]);
    app.say({ method: "ui/notifications/initialized" });
    expect(app.results()).toHaveLength(2);
  });

  const KIT = (version: string) => ({ uri: "ui://a/b", mimeType: "text/html;profile=mcp-app", html: `<meta name="agent-vision-ui" content="${version}"><p>oi</p>` });
  const pages = (app: Awaited<ReturnType<typeof mounted>>) =>
    app.postMessage.mock.calls.flatMap(([m]) => (m as { __av_mcp_boot?: { html?: string } }).__av_mcp_boot?.html ?? []);
  const screenWith = async (version: string) => {
    const app = await mounted(() => <McpAppHost kind="plugin" sourceId="a" uri="ui://a/b" title="App" />);
    app.client.setQueryData(["mcp-app-resource", "plugin", "a", "ui://a/b", 0], KIT(version));
    await act(async () => {});
    app.post({ __av_mcp_frame: { ready: true } });
    return app;
  };

  it("a tela que pede o kit o recebe uma vez, antes do HTML dela, e a troca de tema não o manda de novo", async () => {
    vi.stubGlobal("matchMedia", () => ({ matches: true, addEventListener: () => {}, removeEventListener: () => {} }));
    const app = await screenWith("1");
    // Só contagens e booleanos: o kit inteiro no log de uma falha esconderia o motivo.
    await waitFor(() => expect(pages(app).length).toBe(1), { timeout: 20_000 });
    expect(/^<script>.*<p>oi<\/p>$/s.test(pages(app)[0]!)).toBe(true);
    app.post({ __av_mcp_frame: { mounted: true } });
    app.postMessage.mockClear();
    await act(async () => { await i18n.changeLanguage("en"); });
    await act(async () => document.documentElement.setAttribute("data-av-theme", "light"));
    await waitFor(() => expect(app.postMessage).toHaveBeenCalledWith({ __av_mcp_boot: { theme: expect.objectContaining({ scheme: "light" }) } }, "*"));
    expect(pages(app).length).toBe(0);
    document.documentElement.removeAttribute("data-av-theme");
    vi.unstubAllGlobals();
  }, 30_000);

  it("uma versão do kit que o app não tem vira um aviso, e o HTML não é entregue", async () => {
    const app = await screenWith("2".repeat(500));
    expect(await screen.findByText(`Esta tela pede a versão ${"2".repeat(16)} do kit de interface, que este app não tem. Atualize o agent-vision.`)).toBeTruthy();
    expect(pages(app).length).toBe(0);
  });

  it("o resultado que chegou ao vivo não é entregue de novo quando a conversa se redesenha", async () => {
    const text = (n: number) => JSON.stringify({ meta: { id: "b1" }, n });
    const result = (n: number) => ({ content: [{ type: "text", text: text(n) }] });
    const app = await mounted((toolResult) => <McpAppHost kind="plugin" sourceId="a" uri="ui://a/b" title="App" taskId="t1" toolResult={toolResult} />, result(1));
    app.say({ method: "ui/notifications/initialized" });
    publishMcpAppToolResult("t1", "a__ver", {}, text(2));
    expect(app.results()).toHaveLength(2);
    app.rerender(result(2));
    expect(app.results()).toHaveLength(2);
  });

  it("a casca manda o zoom para a área em volta, e só o gesto bem formado passa", async () => {
    configureShortcuts({ keymap: {}, enabled: true });
    localStorage.removeItem("av.zoom");
    act(reloadPaneZoom);
    const app = await mounted(() => (
      <>
        <Shortcuts />
        <ZoomPane id="plugin:a/tela">
          <McpAppHost kind="plugin" sourceId="a" uri="ui://a/b" title="App" />
        </ZoomPane>
      </>
    ));
    const pane = app.frame.closest<HTMLElement>("[data-zoom-pane]")!;
    const zoom = () => pane.style.getPropertyValue("--av-pane-zoom") || "1";
    vi.spyOn(app.frame, "getBoundingClientRect").mockReturnValue(new DOMRect(10, 20, 100, 60));
    vi.spyOn(document, "elementFromPoint").mockReturnValue(app.frame);
    const wheelEvents: WheelEvent[] = [];
    const recordWheel = (event: Event) => { wheelEvents.push(event as WheelEvent); };
    window.addEventListener("wheel", recordWheel, true);
    const see = (payload: object, source: unknown = app.frame.contentWindow) => app.post({ __av_mcp_frame: payload }, source);
    const wheel = (more: Record<string, unknown> = {}) => ({ deltaX: 0, deltaY: -100, deltaMode: 0, ctrlKey: true, metaKey: false, shiftKey: false, altKey: false, ...more });
    const key = (more: Record<string, unknown> = {}) => ({ key: "=", code: "Equal", ctrlKey: true, metaKey: false, shiftKey: false, ...more });

    for (const bad of [
      { zoomWheel: null },
      { zoomWheel: { ...wheel(), deltaX: "0" } },
      { zoomWheel: { ...wheel(), deltaY: Number.NaN } },
      { zoomWheel: { ...wheel(), deltaMode: Number.POSITIVE_INFINITY } },
      { zoomWheel: { ...wheel(), altKey: undefined } },
      { zoomWheel: { ...wheel(), ctrlKey: false, metaKey: false } },
      { zoomKey: { ...key(), key: "a" } },
      { zoomKey: { ...key(), code: 7 } },
      { zoomKey: { ...key(), shiftKey: undefined } },
      { zoomKey: { ...key(), ctrlKey: false, metaKey: false } },
      { outro: true },
    ]) see(bad);
    see({ zoomWheel: wheel() }, window);
    see({ zoomWheel: wheel() }, { postMessage: vi.fn() });
    expect(zoom()).toBe("1");
    expect(wheelEvents).toHaveLength(0);

    see({ zoomWheel: wheel() });
    expect(zoom()).toBe("1.1");
    expect(wheelEvents).toHaveLength(1);
    const event = wheelEvents[0]!;
    expect([event.clientX, event.clientY, event.bubbles, event.cancelable]).toEqual([60, 50, true, true]);
    window.removeEventListener("wheel", recordWheel, true);
    expect(screen.getByTitle("App")).toBe(app.frame);

    const focus = vi.spyOn(document, "activeElement", "get");
    focus.mockReturnValue(document.body);
    see({ zoomKey: key() });
    expect(zoom()).toBe("1.1");
    focus.mockReturnValue(app.frame);
    see({ zoomKey: key() });
    expect(zoom()).toBe("1.2");
    see({ zoomWheel: wheel({ ctrlKey: false, metaKey: true, deltaY: 100 }) });
    expect(zoom()).toBe("1.1");
    expect(screen.getByTitle("App")).toBe(app.frame);
    focus.mockRestore();
    act(() => { localStorage.removeItem("av.zoom"); reloadPaneZoom(); });
  });

  it("antes de sair, o app é avisado, e a resposta dele libera na hora", async () => {
    const control: McpAppControlRef = { current: null };
    const app = await mounted(() => <McpAppHost kind="plugin" sourceId="a" uri="ui://a/b" title="App" control={control} />);
    app.say({ method: "ui/notifications/initialized" });
    let left = false;
    void control.current!.teardown().then(() => { left = true; });
    expect(app.postMessage).toHaveBeenLastCalledWith({ jsonrpc: "2.0", id: "av-teardown", method: "ui/resource-teardown", params: {} }, "*");
    await act(async () => {});
    expect(left).toBe(false);
    app.say({ id: "av-teardown", result: {} });
    await waitFor(() => expect(left).toBe(true));
  });
});
