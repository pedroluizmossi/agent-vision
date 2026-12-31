import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Project } from "@/api";
import { ProjectDefaultsForm } from "@/components/ProjectDefaultsForm";
import { ProjectInstructions } from "@/components/ProjectInstructions";
import i18n from "@/lib/i18n";
import { createAppRouter } from "@/router";
import { taskCountsDefaults } from "@/test/fixtures";

const agent = createAgent();

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("instruções do projeto são salvas no daemon pela visão do projeto", async () => {
  const project = { id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z", instructions: "Use pnpm." };
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "usage").mockResolvedValue([]);
  vi.spyOn(api, "sessions").mockResolvedValue({ sessions: [], unreadable: 0 });
  const update = vi.spyOn(api, "updateProject").mockImplementation(async (_id, body) => ({ ...project, ...body }));
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: ["/projects/p1"] }))} /></QueryClientProvider>);

  const field = await screen.findByRole<HTMLTextAreaElement>("textbox", { name: "Instruções do projeto" });
  expect(field.value).toBe("Use pnpm.");
  const save = screen.getByRole("button", { name: "Salvar instruções" });
  expect(save).toHaveProperty("disabled", true);
  {
    const result = await agent.act({ steps: [{ ref: "Instruções do projeto", action: "setValue", args: ["Use pnpm. Rode os testes."] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  fireEvent.click(save);
  await waitFor(() => expect(update).toHaveBeenCalledWith("p1", { instructions: "Use pnpm. Rode os testes." }));
  expect(await screen.findByText("Instruções salvas.")).toBeTruthy();
});

const project: Project = { id: "p1", name: "app", path: "/p", created_at: "2026-11-24T00:00:00Z" };
const wrap = (node: React.ReactNode, client: QueryClient) => <QueryClientProvider client={client}>{node}</QueryClientProvider>;

test("o que se digita enquanto as instruções são salvas não se perde", async () => {
  await i18n.changeLanguage("pt-BR");
  const client = new QueryClient();
  vi.spyOn(api, "updateProject").mockImplementation(async (_id, body) => ({ ...project, ...body }));
  const view = render(wrap(<ProjectInstructions project={project} />, client));
  const field = screen.getByRole<HTMLTextAreaElement>("textbox");
  fireEvent.input(field, { target: { value: "Use pnpm." } });
  fireEvent.click(screen.getByRole("button", { name: "Salvar instruções" }));
  fireEvent.input(field, { target: { value: "Use pnpm. E rode" } });
  // A lista de projetos relida traz o que foi salvo.
  view.rerender(wrap(<ProjectInstructions project={{ ...project, instructions: "Use pnpm." }} />, client));
  expect(field.value).toBe("Use pnpm. E rode");
  await waitFor(() => expect(screen.getByRole("button", { name: "Salvar instruções" })).toHaveProperty("disabled", false));
  expect(screen.queryByText("Instruções salvas.")).toBeNull();
});

test("mudar um padrão depois de salvar tira o aviso de salvo", async () => {
  await i18n.changeLanguage("pt-BR");
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "workspaces").mockResolvedValue([]);
  vi.spyOn(api, "updateProject").mockImplementation(async (_id, body) => ({ ...project, ...body }));
  const client = new QueryClient();
  const view = render(wrap(<ProjectDefaultsForm project={project} />, client));
  const choose = async (value: string) => {
    const result = await agent.act({ steps: [{ ref: "Autonomia", action: "setValue", args: [value] }] });
    expect(result.ok, result.error?.message).toBe(true);
  };
  await choose("read_only");
  fireEvent.click(screen.getByRole("button", { name: "Salvar padrões" }));
  view.rerender(wrap(<ProjectDefaultsForm project={{ ...project, defaults: { autonomy: "read_only" } }} />, client));
  const status = await screen.findByRole("status");
  await choose("full");
  await waitFor(() => expect(status.isConnected).toBe(false));
});
