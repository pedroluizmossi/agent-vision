import { act, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { expect, test, vi } from "vitest";
import { api, type PluginInfo, type Project, type Workspace } from "@/api";
import { PluginScreen } from "@/components/PluginScreen";
import { TaskWorkspaceProvider } from "@/lib/task-workspace";
import { screenChanged, setProjectScope } from "@/lib/workspaces";

const project = (id: string): Project => ({ id, name: id, path: `/w/${id}`, created_at: "2026-11-24T00:00:00Z" });
const space = (id: string, projects: string[]): Workspace => ({ id, name: id, projects, primary_for: [], defaults: {} }) as unknown as Workspace;
let onScreen: Project | null = null;

vi.mock("@/lib/screen-project", () => ({ useScreenProject: () => onScreen }));
vi.mock("@/components/mcp-apps/McpAppHost", () => ({
  default: ({ screenProjectId, screenWorkspace }: { screenProjectId?: string; screenWorkspace?: { id: string } }) =>
    <p role="status">{`${screenWorkspace?.id ?? "-"} ${screenProjectId ?? "-"}`}</p>,
}));

test("o espaço escolhido com uma conversa de fora dele aberta vale até a próxima tela", async () => {
  vi.spyOn(api, "projects").mockResolvedValue([project("loja"), project("site"), project("api")]);
  vi.spyOn(api, "workspaces").mockResolvedValue([space("vendas", ["loja", "site"]), space("vazio", [])]);
  vi.spyOn(api, "plugins").mockResolvedValue([{
    id: "explorer", status: "enabled", actions: [{ id: "files", label: "Explorador", location: "screen" }],
  } as unknown as PluginInfo]);
  vi.spyOn(api, "pluginAction").mockResolvedValue({ text: "", fields: {}, blocks: [{ type: "mcp_app", uri: "ui://x", full_bleed: true }] } as never);
  onScreen = project("api");
  render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
    <TaskWorkspaceProvider><PluginScreen pluginId="explorer" screenId="files" /></TaskWorkspaceProvider>
  </QueryClientProvider>);
  const context = (text: string) => waitFor(() => expect(screen.getByRole("status").textContent).toBe(text));
  await context("- api");
  act(() => setProjectScope("workspace:vendas"));
  await context("vendas -");
  // Ir a outra conversa de fora do espaço volta a mostrar o projeto dela.
  act(() => screenChanged());
  await context("vendas api");
  // Um espaço sem projetos não tem o que mostrar.
  act(() => setProjectScope("workspace:vazio"));
  await context("vazio api");
  act(() => setProjectScope("all"));
  await context("- api");
});
