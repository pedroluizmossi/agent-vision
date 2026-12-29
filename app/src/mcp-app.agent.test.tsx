import { describe, expect, it, vi, beforeEach } from "vitest";
import i18n from "@/lib/i18n";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { act } from "react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { api } from "./api";
import { McpAppHost } from "./components/mcp-apps/McpAppHost";
import * as links from "./lib/links";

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
  const say = (data: object) => act(() => void window.dispatchEvent(new MessageEvent("message", { source: frame.contentWindow, data: { jsonrpc: "2.0", ...data } })));
  const results = () => postMessage.mock.calls.filter(([m]) => (m as { method?: string }).method === "ui/notifications/tool-result");
  return { say, results, rerender: (result: Record<string, unknown>) => view.rerender(wrap(ui(result))) };
}

describe("McpAppHost", () => {
  beforeEach(async () => {
  await i18n.changeLanguage("pt-BR");
    vi.restoreAllMocks();
  });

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
});
