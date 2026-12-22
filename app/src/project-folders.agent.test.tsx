import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { ApiError, api, type Project } from "@/api";
import { resetSidebarState } from "@/lib/sidebar-state";
import { createAppRouter } from "@/router";
import { taskCountsDefaults } from "@/test/fixtures";

const agent = createAgent();
const ROOT = "/home/eu/dev";
const project = (path: string): Project =>
  ({ id: path, name: path.split("/").pop()!, path: `${ROOT}/${path}`, created_at: "2026-12-16T00:00:00Z" });
const SEVERAL = [
  "trabalho/azure/pedidos/backend/api-hub", "trabalho/azure/pedidos/frontend/web", "trabalho/azure/devops/k8s/manifests", "pessoal/agent-vision",
].map(project);

beforeEach(() => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", sidebarGit: false }));
  resetSidebarState();
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
});

afterEach(() => {
  localStorage.clear();
  resetSidebarState();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function renderApp() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={client}>
      <RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: ["/"] }))} />
    </QueryClientProvider>,
  );
}

const sidebar = async () => within(await screen.findByRole("complementary", { name: "Projetos" }));
const run = async (step: Parameters<typeof agent.act>[0]["steps"][number]) => {
  const result = await agent.act({ steps: [step] });
  expect(result.ok, result.error?.message).toBe(true);
};
const press = (ref: string) => run({ ref, action: "press" });
const fill = (ref: string, value: string) => run({ ref, action: "setValue", args: [value] });

test("a lateral mostra os projetos nas pastas do disco, e recolher uma pasta vale ao reabrir", async () => {
  vi.spyOn(api, "projects").mockResolvedValue(SEVERAL);
  renderApp();
  const side = await sidebar();
  await side.findByRole("button", { name: "Pasta trabalho / azure" });
  expect(side.getByRole("button", { name: "Pasta devops / k8s" })).toBeTruthy();
  expect(side.getByRole("button", { name: "Pasta backend" })).toBeTruthy();
  expect(side.getByRole("button", { name: "Projeto api-hub" })).toBeTruthy();

  await press("Pasta trabalho / azure");
  await waitFor(() => expect(side.queryByRole("button", { name: "Projeto api-hub" })).toBeNull());
  expect(side.getByRole("button", { name: "Projeto agent-vision" })).toBeTruthy();
  expect(JSON.parse(localStorage.getItem("av.sidebar")!).open[`dir:${ROOT}/trabalho/azure`]).toBe(false);
});

test("com muitos projetos, as pastas começam recolhidas", async () => {
  vi.spyOn(api, "projects").mockResolvedValue(Array.from({ length: 14 }, (_, i) => project(`${i % 2 ? "a" : "b"}/p${i}`)));
  renderApp();
  const side = await sidebar();
  expect((await side.findByRole("button", { name: "Pasta a" })).getAttribute("aria-expanded")).toBe("false");
  expect(side.queryByRole("button", { name: "Projeto p1" })).toBeNull();
});

test("a lista simples continua disponível nas configurações", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", sidebarGit: false, sidebarFolders: false }));
  vi.spyOn(api, "projects").mockResolvedValue(SEVERAL);
  renderApp();
  const side = await sidebar();
  await side.findByRole("button", { name: "Projeto api-hub" });
  expect(side.queryByRole("button", { name: /^Pasta / })).toBeNull();
});

test("escolher uma pasta com projetos dentro mostra todos para cadastrar de uma vez", async () => {
  vi.spyOn(api, "projects").mockResolvedValue([SEVERAL[3]]);
  const discover = vi.spyOn(api, "discoverProjects").mockResolvedValue({
    path: ROOT, truncated: false, projects: SEVERAL.map(({ name, path }) => ({ name, path, git: true })),
  });
  const add = vi.spyOn(api, "addProject").mockImplementation(async (path) => {
    if (path.endsWith("/web") && add.mock.calls.length < 3) throw new ApiError("sem permissão", 400);
    return { ...SEVERAL[0], path };
  });
  vi.stubGlobal("__TAURI__", { core: { invoke: vi.fn(async () => ROOT) } });
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Adicionar projeto" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Adicionar projeto" }));
  fireEvent.click(dialog.getByRole("button", { name: /Escolher pasta/ }));
  await dialog.findByText("4 projetos encontrados");
  expect(discover).toHaveBeenCalledWith(ROOT);
  expect(add).not.toHaveBeenCalled();
  // O que já está cadastrado não se marca de novo.
  expect(dialog.getByText("já adicionado")).toBeTruthy();

  fireEvent.click(dialog.getByRole("checkbox", { name: `${ROOT}/trabalho/azure/pedidos` }));
  expect(dialog.getByRole("checkbox", { name: `${ROOT}/trabalho/azure` }).getAttribute("aria-checked")).toBe("mixed");
  await press("Adicionar 2 projetos");
  // O que falhou fica marcado, para tentar de novo.
  await dialog.findByRole("button", { name: "Adicionar 1 projeto" });
  expect(add.mock.calls.map(([path]) => path)).toEqual([SEVERAL[0].path, SEVERAL[1].path]);
  await press("Adicionar 1 projeto");
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Adicionar projeto" })).toBeNull());
});

test("o filtro reduz o que Selecionar todos marca, e uma pasta sem projetos avisa", async () => {
  vi.spyOn(api, "projects").mockResolvedValue([]);
  const discover = vi.spyOn(api, "discoverProjects").mockResolvedValue({ path: ROOT, truncated: false, projects: [] });
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Adicionar projeto" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Adicionar projeto" }));
  await fill("Diretório do projeto", "~/dev");
  fireEvent.click(dialog.getByRole("button", { name: "Procurar projetos dentro" }));
  await dialog.findByText(/Nenhum projeto dentro desta pasta/);

  discover.mockResolvedValue({ path: ROOT, truncated: true, projects: SEVERAL.map(({ name, path }) => ({ name, path, git: true })) });
  fireEvent.click(dialog.getByRole("button", { name: "Procurar projetos dentro" }));
  await dialog.findByRole("textbox", { name: "Filtrar por nome ou pasta" });
  await fill("Filtrar por nome ou pasta", "azure end");
  fireEvent.click(dialog.getByRole("checkbox", { name: "Selecionar todos" }));
  expect(dialog.getByRole("button", { name: "Adicionar 2 projetos" })).toBeTruthy();
  expect(dialog.getByText(/A busca chegou ao limite/)).toBeTruthy();
});

test("falha ao procurar projetos não cadastra a pasta inteira", async () => {
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "discoverProjects").mockRejectedValue(new ApiError("sem permissão", 403));
  const add = vi.spyOn(api, "addProject");
  vi.stubGlobal("__TAURI__", { core: { invoke: vi.fn(async () => ROOT) } });
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Adicionar projeto" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Adicionar projeto" }));
  fireEvent.click(dialog.getByRole("button", { name: /Escolher pasta/ }));
  await dialog.findByText(/Não foi possível procurar nesta pasta/);
  expect(add).not.toHaveBeenCalled();
});
