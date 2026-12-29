import { describe, expect, it, vi, beforeEach } from "vitest";
import { render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { api } from "./api";
import { McpAppHost } from "./components/mcp-apps/McpAppHost";

function renderWithProviders(ui: React.ReactElement) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(<QueryClientProvider client={client}>{ui}</QueryClientProvider>);
}

describe("McpAppHost", () => {
  beforeEach(() => {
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
});
