import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type ApiToken, type Connection, type LinkSummary, type PluginInfo, type Skill } from "@/api";
import { resolveTargetMenu } from "@/lib/actions";
import { createAppRouter } from "@/router";
import { taskCountsDefaults } from "@/test/fixtures";

// Os recursos das configurações e da tela de vínculos: as ações saem do catálogo pelo alvo de dado, e o botão
// e o item do menu de contexto são a mesma ação, com a mesma regra.

class FakeSocket {
  onopen: (() => void) | null = null;
  onmessage: ((m: { data: string }) => void) | null = null;
  onclose: (() => void) | null = null;
  constructor() {
    queueMicrotask(() => this.onopen?.());
  }
  close() {}
}

const now = "2026-11-28T10:00:00Z";
const docs: Connection = {
  name: "docs",
  description: "",
  transport: { kind: "http", url: "https://docs.exemplo.com/mcp" },
  everywhere: false,
  terminal: false,
  enabled: true,
  created_at: now,
  updated_at: now,
};

beforeEach(() => {
  localStorage.clear();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.restoreAllMocks();
  vi.stubGlobal("WebSocket", FakeSocket);
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "dashboardTasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "terminals").mockResolvedValue([]);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "templates").mockResolvedValue([]);
  vi.spyOn(api, "usage").mockResolvedValue([]);
  vi.spyOn(api, "connectionUsage").mockResolvedValue({ days: 7, usage: [], running: [] });
  vi.spyOn(api, "cliLinks").mockResolvedValue({ av: "/usr/local/bin/av", clis: [] });
});

afterEach(() => vi.unstubAllGlobals());

function renderApp() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory())} /></QueryClientProvider>);
}

const ids = (target: Parameters<typeof resolveTargetMenu>[0]) => resolveTargetMenu(target).map((item) => item.id);

test("vínculos, conexões, skills, plugins e tokens listam as ações pelo alvo", async () => {
  renderApp();
  await screen.findByRole("button", { name: "Configurações" });
  const summary = { link: { id: "l1", from_project: "p1", to_project: "p2" }, bots: [] } as unknown as LinkSummary;
  expect(ids({ kind: "link", summary })).toEqual(["link.edit", "link.delete"]);
  expect(resolveTargetMenu({ kind: "connection", connection: docs }).map((item) => [item.id, item.title])).toEqual([
    ["connection.toggle", "contextMenu.disable"], ["connection.edit", "connections.menu.edit"], ["connection.delete", "connections.menu.delete"],
  ]);
  expect(resolveTargetMenu({ kind: "connection", connection: { ...docs, enabled: false } })[0].title).toBe("contextMenu.enable");
  expect(ids({ kind: "skill", skill: { name: "revisar" } as Skill })).toEqual(["skill.edit", "skill.delete"]);
  const plugin = { id: "w", status: "enabled", manifest: { name: "w" } } as unknown as PluginInfo;
  expect(ids({ kind: "plugin", plugin })).toEqual(["plugins.restart", "plugins.disable"]);
  expect(resolveTargetMenu({ kind: "plugin", plugin: { ...plugin, status: "needs_approval" } }).map((item) => [item.id, item.title]))
    .toEqual([["plugins.approve", "plugins.review"], ["plugins.disable", "plugins.disable"]]);
  // Sem manifesto (inválido) não há o que ligar ou desligar.
  expect(ids({ kind: "plugin", plugin: { ...plugin, status: "invalid", manifest: null } as unknown as PluginInfo })).toEqual([]);
  const entry = { id: "w", name: "W", version: "1", description: "", runtime: "node" };
  expect(ids({ kind: "official-plugin", entry })).toEqual(["plugins.install"]);
  expect(ids({ kind: "api-token", token: { id: "t1", name: "ci" } as ApiToken })).toEqual(["apiToken.revoke"]);
});

test("ligar a conexão pelo interruptor e pelo menu é a mesma ação, desligada nos dois enquanto salva", async () => {
  vi.spyOn(api, "connections").mockResolvedValue([docs]);
  let finish!: (c: Connection) => void;
  const update = vi.spyOn(api, "updateConnection").mockImplementation(() => new Promise((resolve) => { finish = resolve; }));
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const dialog = await screen.findByRole("dialog", { name: "Configurações" });
  fireEvent.click(within(dialog).getByRole("tab", { name: "Conexões" }));
  const card = await within(dialog).findByRole("listitem", { name: "docs" });
  const toggle = within(card).getByRole("switch", { name: /docs/ });
  expect(toggle.getAttribute("data-action-id")).toBe("connection.toggle");

  fireEvent.click(toggle);
  await waitFor(() => expect(update).toHaveBeenCalledWith("docs", expect.objectContaining({ enabled: false })));
  await waitFor(() => expect(toggle.hasAttribute("disabled") || toggle.getAttribute("aria-disabled") === "true").toBe(true));

  fireEvent.contextMenu(within(card).getByText("https://docs.exemplo.com/mcp"));
  const item = await screen.findByRole("menuitem", { name: "Desativar" });
  expect(item.getAttribute("data-action-id")).toBe("connection.toggle");
  expect(item.getAttribute("aria-disabled") ?? String((item as HTMLButtonElement).disabled)).toBe("true");

  finish({ ...docs, enabled: false });
  await waitFor(() => expect(toggle.hasAttribute("disabled") || toggle.getAttribute("aria-disabled") === "true").toBe(false));
});
