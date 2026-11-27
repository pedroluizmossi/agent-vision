import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type IntegrationInfo, type Task, type WorkItem } from "@/api";
import { createAppRouter } from "@/router";
import { integrationInfoDefaults, taskDefaults, workItemDefaults } from "@/test/fixtures";

const project = { id: "p1", name: "loja", path: "/projetos/loja", created_at: "2026-11-24T00:00:00Z" };
const board: IntegrationInfo = {
  ...integrationInfoDefaults,
  provider: "azure_devops",
  label: "acme/Loja/Time",
  url: "https://dev.azure.com/acme/Loja/_boards",
  binary: "az",
  available: true,
};
const item = (id: string, title: string, column: string): WorkItem => ({
  ...workItemDefaults,
  provider: "azure_devops",
  id,
  title,
  kind: "User Story",
  state: "Active",
  column,
  url: `https://dev.azure.com/acme/Loja/_workitems/edit/${id}`,
  labels: [],
  assignees: ["Ana"],
  updated_at: null,
});
const now = new Date().toISOString();
const running: Task = {
  ...taskDefaults,
  id: "11111111-2222-3333-4444-555555555555",
  agent: "codex",
  prompt: "Checkout em duas etapas",
  role: "implementador",
  cwd: project.path,
  autonomy: "edit",
  status: "running",
  created_at: now,
  started_at: now,
  source: { provider: "azure_devops", id: "345", title: "Checkout em duas etapas", url: "u" },
} as Task;

beforeEach(() => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  localStorage.setItem("av.board", JSON.stringify({ items: true }));
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  vi.spyOn(api, "tasks").mockImplementation(async (_limit, _before, filter = {}) =>
    filter.source || filter.status === "running" ? [running] : [],
  );
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 1, completed: 0, failed: 0, cancelled: 0, review: 0 });
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "recentEvents").mockResolvedValue([]);
  vi.spyOn(api, "projectIntegrations").mockResolvedValue([board]);
  vi.spyOn(api, "workItems").mockResolvedValue([
    item("345", "Checkout em duas etapas", "Doing"),
    item("346", "Cupom de desconto", "New"),
  ]);
});

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function renderApp() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={client}>
      <RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: ["/board/p1"] }))} />
    </QueryClientProvider>,
  );
}

const overlay = () => document.querySelector("[data-link-overlay]");

test("o board do Azure fica ao lado do quadro e liga o item à tarefa rodando", async () => {
  renderApp();
  const items = within(await screen.findByRole("region", { name: "Board do Azure DevOps" }));
  const columns = await items.findAllByRole("region");
  expect(columns.map((c) => c.getAttribute("aria-label"))).toEqual(["New", "Doing"]);
  const card = within(columns[1]!).getByText("Checkout em duas etapas").closest("[data-work-item]")!;
  expect(card.getAttribute("data-work-item")).toBe("azure_devops:345");
  expect(await within(columns[1]!).findByRole("img", { name: "1 tarefa, a última: Rodando" })).toBeTruthy();

  await waitFor(() => expect(overlay()?.querySelector('[data-link="azure_devops:345"]')).toBeTruthy());
  const link = overlay()!.querySelector('[data-link="azure_devops:345"]')!;
  expect(link.getAttribute("data-task")).toBe(running.id);
  expect(link.querySelector("path")!.classList.contains("link-flow")).toBe(true);
});

test("as linhas podem ser desligadas e o board fecha pelo botão ou pelo cabeçalho do quadro", async () => {
  renderApp();
  const items = within(await screen.findByRole("region", { name: "Board do Azure DevOps" }));
  await waitFor(() => expect(overlay()).toBeTruthy());

  fireEvent.click(items.getByRole("combobox", { name: "Linhas até as tarefas" }));
  fireEvent.click(await screen.findByRole("option", { name: "Sem linhas" }));
  await waitFor(() => expect(overlay()).toBeNull());
  expect(JSON.parse(localStorage.getItem("av.board")!)).toMatchObject({ items: true, links: "none" });

  fireEvent.click(items.getByRole("button", { name: "Fechar o board de work items" }));
  await waitFor(() => expect(screen.queryByRole("region", { name: "Board do Azure DevOps" })).toBeNull());
  const toggle = screen.getByRole("button", { name: "Board de work items", pressed: false });
  fireEvent.click(toggle);
  expect(await screen.findByRole("region", { name: "Board do Azure DevOps" })).toBeTruthy();
});

test("clicar no cartão do board abre o item na janela Work items", async () => {
  vi.spyOn(api, "workItem").mockResolvedValue({ ...item("346", "Cupom de desconto", "New"), body: "Desconto por cupom." });
  renderApp();
  const items = within(await screen.findByRole("region", { name: "Board do Azure DevOps" }));
  fireEvent.click(await items.findByRole("button", { name: /^User Story 346\s*Cupom de desconto/ }));
  const window = within(await screen.findByRole("region", { name: "Work items" }));
  expect(await window.findByRole("article", { name: "User Story 346 Cupom de desconto" })).toBeTruthy();
  expect(window.getByText("Desconto por cupom.")).toBeTruthy();
});

test("o board do Azure vai para baixo das tarefas e expande para a área inteira", async () => {
  renderApp();
  const items = within(await screen.findByRole("region", { name: "Board do Azure DevOps" }));
  const order = () =>
    [...document.body.querySelectorAll("[data-board-column], [data-work-item]")].map((el) =>
      el.hasAttribute("data-work-item") ? "item" : "tarefa",
    );
  await waitFor(() => expect(order()[0]).toBe("item"));

  fireEvent.click(items.getByRole("button", { name: "Mover para baixo das tarefas" }));
  await waitFor(() => expect(order()[0]).toBe("tarefa"));
  expect(order()).toContain("item");
  expect(JSON.parse(localStorage.getItem("av.board")!)).toMatchObject({ itemsLayout: "below" });
  expect(screen.getByRole("button", { name: "Mover para o lado das tarefas" })).toBeTruthy();

  fireEvent.click(screen.getByRole("button", { name: "Expandir o board de work items", pressed: false }));
  await waitFor(() => expect(document.querySelector("[data-board-column]")).toBeNull());
  expect(screen.getByRole("region", { name: "Board do Azure DevOps" })).toBeTruthy();
  expect(overlay()).toBeNull();

  fireEvent.click(screen.getByRole("button", { name: "Expandir o board de work items", pressed: true }));
  await waitFor(() => expect(document.querySelector("[data-board-column]")).toBeTruthy());
  await waitFor(() => expect(overlay()?.querySelector('[data-link="azure_devops:345"]')).toBeTruthy());
});
