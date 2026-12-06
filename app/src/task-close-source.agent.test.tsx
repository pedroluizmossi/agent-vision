import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { ApiError, api, type PlannedWorkItem, type Task, type WorkItem } from "@/api";
import { createAppRouter } from "@/router";
import { integrationInfoDefaults, taskCountsDefaults, taskDefaults, workItemDefaults } from "@/test/fixtures";

const base = { ...taskDefaults, id: "abcdef12-2222-3333-4444-555555555555", agent: "codex", prompt: "corrigir o login",
  cwd: "/projetos/app", autonomy: "edit", status: "completed", created_at: "2026-11-24T00:00:00Z", started_at: null,
  finished_at: null, exit_code: 0, session_id: null, cost_usd: null, summary: "Feito.", retry_of: null, turns: 1 } as Task;
const item: WorkItem = { ...workItemDefaults, provider: "azure_devops", id: "345", title: "Checkout", kind: "Bug", state: "Active",
  column: "Doing", url: "https://dev.azure.com/acme/Loja/_workitems/edit/345", labels: [], assignees: [], updated_at: null };
const source = { provider: item.provider, id: item.id, title: item.title, url: item.url };
const closedAt = "2026-11-24T01:00:00Z";

function open(task: Task) {
  vi.spyOn(api, "tasks").mockResolvedValue([task]);
  vi.spyOn(api, "task").mockResolvedValue(task);
  vi.spyOn(api, "taskTree").mockResolvedValue([task]);
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: [`/tasks/${task.id}`] }))} /></QueryClientProvider>);
}

beforeEach(() => {
  localStorage.clear();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "projects").mockResolvedValue([{ id: "p1", name: "app", path: "/projetos/app", created_at: base.created_at }]);
  vi.spyOn(api, "projectIntegrations").mockResolvedValue([{ ...integrationInfoDefaults, provider: "azure_devops",
    label: "acme/Loja", url: "https://dev.azure.com/acme/Loja", binary: "az", available: true }]);
  vi.spyOn(api, "workItems").mockResolvedValue([item]);
  vi.spyOn(api, "workItem").mockResolvedValue(item);
  vi.spyOn(api, "plannedWorkOverview").mockResolvedValue({ items: [], executions: [], links: [] });
});
afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("vincula um item a uma tarefa que já existe e desvincula", async () => {
  const set = vi.spyOn(api, "setTaskSource").mockResolvedValue({ ...base, source });
  const clear = vi.spyOn(api, "clearTaskSource").mockResolvedValue(base);
  open(base);
  fireEvent.click(await screen.findByRole("button", { name: "Vincular item" }));
  const details = within(document.getElementById("task-details")!);
  fireEvent.click(await details.findByRole("combobox", { name: /Work item|Azure/ }));
  fireEvent.click(await screen.findByRole("option", { name: /Checkout/ }));
  await waitFor(() => expect(set).toHaveBeenCalledWith(base.id, "azure_devops", "345"));
  expect(await details.findByRole("link", { name: /#345\s*Checkout/ })).toBeTruthy();
  fireEvent.click(details.getByRole("button", { name: "Desvincular item" }));
  await waitFor(() => expect(clear).toHaveBeenCalledWith(base.id));
  expect(await details.findByRole("button", { name: "Vincular item" })).toBeTruthy();
});

test("execução planejada mostra a origem sem deixar trocar", async () => {
  const work = { id: "w1", project_id: "p1", kind: "task", title: "Item", parent_id: null, description: "", criteria: [], dependencies: [],
    review_required: false, integration_required: false, status: "in_progress", execution_id: base.id, note: null, evidence: [],
    accepted_at: null, revision: 1 } as PlannedWorkItem;
  vi.mocked(api.plannedWorkOverview).mockResolvedValue({ items: [work], executions: [{ execution_id: base.id, item_id: "w1" }], links: [] });
  open({ ...base, source });
  await screen.findByRole("button", { name: "Encerrar" });
  const details = within(document.getElementById("task-details")!);
  expect(await details.findByRole("link", { name: /Checkout/ })).toBeTruthy();
  await waitFor(() => expect(screen.queryByRole("button", { name: "Desvincular item" })).toBeNull());
  expect(screen.queryByRole("button", { name: "Trocar item vinculado" })).toBeNull();
});

test("encerrar deixa só reabrir, e reabrir devolve as ações", async () => {
  const close = vi.spyOn(api, "closeTask").mockImplementation(async (_id, closed) => ({ ...base, ...(closed && { closed_at: closedAt }) }));
  open(base);
  fireEvent.click(await screen.findByRole("button", { name: "Encerrar" }));
  expect(await screen.findByText("Encerrada")).toBeTruthy();
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(screen.getByText("Tarefa encerrada. Reabra para continuar a conversa.")).toBeTruthy();
  for (const name of ["Reenviar como nova", "Continuar em tarefa nova", "Abrir no terminal", "Encerrar"]) {
    expect(screen.queryByRole("button", { name })).toBeNull();
  }
  expect(screen.getByRole("button", { name: "Mais" })).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Reabrir" }));
  await waitFor(() => expect(close).toHaveBeenLastCalledWith(base.id, false));
  await waitFor(() => expect(screen.queryByText("Encerrada")).toBeNull());
  // Reabrir devolve o reenviar, agora no menu "Mais".
  fireEvent.click(screen.getByRole("button", { name: "Mais" }));
  expect(await screen.findByRole("menuitem", { name: "Reenviar como nova" })).toBeTruthy();
  expect(screen.queryByText("Tarefa encerrada. Reabra para continuar a conversa.")).toBeNull();
});

test("encerrar com item vinculado oferece o comentário, sem publicar sozinho", async () => {
  const linked = { ...base, source };
  vi.spyOn(api, "closeTask").mockResolvedValue({ ...linked, closed_at: closedAt });
  const comment = vi.spyOn(api, "commentOnSource").mockRejectedValue(new ApiError("não", 500));
  open(linked);
  fireEvent.click(await screen.findByRole("button", { name: "Encerrar" }));
  expect(await screen.findByRole("dialog")).toBeTruthy();
  expect(comment).not.toHaveBeenCalled();
});

test("rodando, o pedido fica para o fim e pode ser desfeito", async () => {
  const running = { ...base, status: "running", finished_at: null } as Task;
  vi.spyOn(api, "closeTask").mockImplementation(async (_id, closed) => ({ ...running, ...(closed && { closed_at: closedAt }) }));
  open(running);
  fireEvent.click(await screen.findByRole("button", { name: "Encerrar quando terminar" }));
  expect(await screen.findByText("Será encerrada ao terminar")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Não encerrar ao terminar" }));
  expect(await screen.findByRole("button", { name: "Encerrar quando terminar" })).toBeTruthy();
});

test("com a worktree aberta, pede mesclar ou descartar antes", async () => {
  open({ ...base, status: "review" });
  const button = await screen.findByRole("button", { name: "Encerrar" }) as HTMLButtonElement;
  expect(button.disabled).toBe(true);
  expect(button.title).toBe("Mescle ou descarte a worktree antes de encerrar");
});

test("depois de comentar, ou com a opção em Nunca, encerrar não abre o comentário", async () => {
  const linked = { ...base, source, commented_at: closedAt };
  vi.spyOn(api, "closeTask").mockResolvedValue({ ...linked, closed_at: closedAt });
  open(linked);
  fireEvent.click(await screen.findByRole("button", { name: "Encerrar" }));
  expect(await screen.findByText("Encerrada")).toBeTruthy();
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("com Comentar no item ao encerrar em Nunca, encerrar só encerra", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false, commentOnClose: "never" }));
  vi.spyOn(api, "closeTask").mockResolvedValue({ ...base, source, closed_at: closedAt });
  open({ ...base, source });
  fireEvent.click(await screen.findByRole("button", { name: "Encerrar" }));
  expect(await screen.findByText("Encerrada")).toBeTruthy();
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("a prévia mostra o texto puro que o Azure DevOps recebe, e a edição se mantém", async () => {
  open({ ...base, source, summary: "**forte**" });
  fireEvent.click(await screen.findByRole("button", { name: "Encerrar" }).then(() => screen.getByRole("button", { name: "Mais" })));
  fireEvent.click(await screen.findByRole("menuitem", { name: /Comentar/ }));
  const dialog = within(await screen.findByRole("dialog"));
  fireEvent.click(dialog.getByRole("radio", { name: "Prévia" }));
  expect((await dialog.findByRole("region", { name: "Prévia" })).textContent).toContain("**forte**");
  expect(dialog.getByText(/recebe o comentário como texto puro/)).toBeTruthy();
  fireEvent.click(dialog.getByRole("radio", { name: "Editar" }));
  expect((await dialog.findByRole<HTMLTextAreaElement>("textbox")).value).toContain("**forte**");
});

test("adiciona, promove e tira um item de referência", async () => {
  const ref = { ...source, id: "999", title: "Política", url: "https://dev.azure.com/acme/Loja/_workitems/edit/999" };
  const linked = { ...base, source };
  const add = vi.spyOn(api, "addTaskRelated").mockResolvedValue({ ...linked, related: [ref] });
  const set = vi.spyOn(api, "setTaskSource").mockResolvedValue({ ...base, source: ref, related: [source] });
  const remove = vi.spyOn(api, "removeTaskRelated").mockResolvedValue({ ...base, source: ref });
  vi.mocked(api.workItem).mockResolvedValue({ ...item, ...ref });
  vi.mocked(api.workItems).mockImplementation(async (_p, _s, q) => (q === "999" ? [{ ...item, ...ref }] : []));
  open(linked);
  fireEvent.click(await screen.findByRole("button", { name: "Adicionar referência" }));
  const details = within(document.getElementById("task-details")!);
  const field = await details.findByRole("combobox", { name: /Work item|Azure/ });
  // Colar o link de board acha o item pelo número.
  fireEvent.click(field);
  fireEvent.change(field, { target: { value: "https://dev.azure.com/acme/Loja/_boards/board/t/T/Stories?workitem=999" } });
  fireEvent.click(await screen.findByRole("option", { name: /Política/ }));
  await waitFor(() => expect(add).toHaveBeenCalledWith(base.id, "azure_devops", "999"));
  fireEvent.click(await details.findByRole("button", { name: "Tornar 999 o item vinculado" }));
  await waitFor(() => expect(set).toHaveBeenCalledWith(base.id, "azure_devops", "999"));
  fireEvent.click(await details.findByRole("button", { name: "Tirar a referência 345" }));
  await waitFor(() => expect(remove).toHaveBeenCalledWith(base.id, "azure_devops", "345"));
});

test("link de outra organização não vira item do mesmo número", async () => {
  open(base);
  fireEvent.click(await screen.findByRole("button", { name: "Vincular item" }));
  const field = await within(document.getElementById("task-details")!).findByRole("combobox", { name: /Work item|Azure/ });
  fireEvent.click(field);
  fireEvent.change(field, { target: { value: "https://dev.azure.com/outra/Loja/_workitems/edit/345" } });
  expect(await screen.findByText("Este link não é de uma fonte deste projeto.")).toBeTruthy();
  expect(screen.queryByRole("option", { name: /Checkout/ })).toBeNull();
  expect(vi.mocked(api.workItems).mock.calls.every(([, , q]) => q !== "345")).toBe(true);
});
