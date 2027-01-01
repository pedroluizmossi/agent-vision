import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type Task, type TriageFacts, type TriageReason, type WorktreeFate, type WorktreeTriage } from "@/api";
import { CrowIcon } from "@/components/CrowIcon";
import { NO_MARKS, isMarked, mark, setTriageOpen } from "@/lib/worktree-triage";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

class FakeSocket {
  onopen: (() => void) | null = null;
  constructor() {
    queueMicrotask(() => this.onopen?.());
  }
  send() {}
  close() {}
}

const now = new Date().toISOString();
const make = (id: string, prompt: string): Task => ({
  ...taskDefaults, id, prompt, status: "review", agent: "codex", cwd: "/projetos/loja", created_at: now, finished_at: now, session_id: null, summary: null, cost_usd: null,
  worktree: { repo: "/projetos/loja", name: `av-${id}`, path: `/wt/av-${id}`, dir: `/wt/av-${id}`, branch: `av/${id}`, base: "abc", state: "active", commit: null },
}) as Task;
const facts: TriageFacts = {
  folder: true, branch: true, commits: 0, uncommitted: 0, files: 0, new_files: 0, removed_files: 0, additions: 0, deletions: 0,
  into: null, in_main: false, proof: null, similarity: null, ignored: [], ignored_more: 0,
};
const item = (id: string, prompt: string, fate: WorktreeFate, reason: TriageReason, extra: Partial<TriageFacts> = {}, more: Partial<WorktreeTriage> = {}): WorktreeTriage => ({
  task: make(id, prompt), fate, reason, facts: { ...facts, ...extra }, error: null, planned: false,
  preselect: fate === "unchanged" || fate === "merged" || fate === "gone", discardable: fate !== "busy" && fate !== "delivered", stamp: `s-${id}`, opinion: null, ...more,
});

let items: WorktreeTriage[];
beforeEach(() => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", notifyChannel: "app" }));
  items = [
    item("u1", "revisar o login", "unchanged", "no_changes"),
    item("m1", "corrigir o frete", "merged", "merge_changes_nothing", { commits: 2, files: 3, additions: 10, deletions: 2, into: "feat/x", in_main: true }),
    item("g1", "apagar o cache", "gone", "nothing_left", { folder: false, branch: false }),
    item("l1", "busca nova", "likely", "similar_lines", { commits: 1, files: 1, into: "main", similarity: 97 }),
    item("d1", "trocar o banco", "doubtful", "different_lines", { commits: 4, uncommitted: 1, files: 5, into: "main", similarity: 20, ignored: [".env"] }),
    item("b1", "em andamento", "busy", "in_use"),
  ];
  vi.stubGlobal("WebSocket", FakeSocket);
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "task").mockImplementation(async (id) => make(id, "laudo"));
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults });
  vi.spyOn(api, "worktreeChecks").mockResolvedValue([]);
  for (const name of ["projects", "agents", "services", "terminals", "jobs"] as const) vi.spyOn(api, name).mockResolvedValue([]);
  vi.spyOn(api, "worktreeTriage").mockImplementation(async () => ({ items, patches: "/dados/discarded" }));
});

afterEach(() => {
  setTriageOpen(false);
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

async function open() {
  const router = createAppRouter(createMemoryHistory({ initialEntries: ["/"] }));
  render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}><RouterProvider router={router} /></QueryClientProvider>);
  fireEvent.click(await screen.findByRole("button", { name: /^Revisão/ }));
  fireEvent.click(await screen.findByRole("button", { name: "Coveiro: achar as tarefas que já morreram" }));
  return within(await screen.findByRole("dialog", { name: "Coveiro" }));
}

const box = (view: ReturnType<typeof within>, name: string) => view.getByRole("checkbox", { name: `Marcar ${name}` });

test("mostra os grupos com o motivo e só marca o que é certo", async () => {
  items.push(item("u2", "conferir o ambiente", "unchanged", "no_changes", { ignored: [".env"] }, { preselect: false }));
  const view = await open();
  await view.findByRole("region", { name: /^Sem mudanças/ });
  const group = view.getByRole("checkbox", { name: /Sem mudanças/ });
  expect(group.getAttribute("aria-checked")).toBe("mixed");
  expect(view.getAllByRole("heading", { level: 3 }).map((h) => h.textContent)).toEqual([
    "Sem mudanças 2", "Já entrou 1", "Nada mais aqui para recuperar 1", "Provavelmente entrou 1", "Duvidosa 1", "Não mexer 1",
  ]);
  expect(view.getByText("Mesclar agora não mudaria nada em feat/x.")).toBeTruthy();
  expect(view.getByText("97% das linhas acrescentadas já estão em main.")).toBeTruthy();
  for (const [name, on] of [["revisar o login", "true"], ["corrigir o frete", "true"], ["apagar o cache", "true"], ["busca nova", "false"], ["trocar o banco", "false"]] as const) {
    expect(box(view, name).getAttribute("aria-checked")).toBe(on);
  }
  expect(view.queryByRole("checkbox", { name: "Marcar em andamento" })).toBeNull();
  expect(view.getByText("3 tarefas marcadas")).toBeTruthy();
  expect(view.queryByRole("button", { name: "Ver o diff de apagar o cache" })).toBeNull();
});

test("só descarta depois de confirmar, diz o que se perde e mostra cada resultado", async () => {
  const bury = vi.spyOn(api, "buryWorktrees").mockResolvedValue([
    { id: "m1", error: null, patch: "/dados/discarded/m1.patch" }, { id: "g1", error: null, patch: null }, { id: "d1", error: "a tarefa está em uso agora", patch: null },
  ]);
  const view = await open();
  fireEvent.click(await view.findByRole("checkbox", { name: "Marcar revisar o login" }));
  fireEvent.click(box(view, "trocar o banco"));
  fireEvent.click(view.getByRole("button", { name: "Descartar 3" }));
  const ask = within(await screen.findByRole("alertdialog", { name: "Descartar 3 tarefas?" }));
  expect(ask.getByText("/dados/discarded")).toBeTruthy();
  expect(ask.getByText(/1 tarefa está sem pasta e sem branch/)).toBeTruthy();
  expect(ask.getByText(/1 tarefa marcada ainda pode ter trabalho/)).toBeTruthy();
  expect(ask.getByText(".env")).toBeTruthy();
  expect(bury).not.toHaveBeenCalled();
  fireEvent.click(ask.getByRole("button", { name: "Descartar 3" }));
  await waitFor(() => expect(bury).toHaveBeenCalledWith([{ id: "m1", stamp: "s-m1" }, { id: "g1", stamp: "s-g1" }, { id: "d1", stamp: "s-d1" }]));
  const result = within(await view.findByRole("region", { name: "Resultado do descarte" }));
  expect(result.getByText("2 tarefas descartadas. 1 ficou como estava.")).toBeTruthy();
  expect(result.getByText("/dados/discarded/m1.patch")).toBeTruthy();
  expect(result.getByText("a tarefa está em uso agora")).toBeTruthy();
});

test("se a worktree saiu e a gravação falhou, mostra o erro e onde a cópia ficou", async () => {
  vi.spyOn(api, "buryWorktrees").mockResolvedValue([
    { id: "u1", error: "em uso", patch: null }, { id: "m1", error: "disco cheio", patch: "/dados/discarded/m1.patch" },
  ]);
  const view = await open();
  fireEvent.click(await view.findByRole("button", { name: "Descartar 3" }));
  fireEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Descartar 3" }));
  const result = within(await view.findByRole("region", { name: "Resultado do descarte" }));
  expect(result.getByRole("status").textContent).toContain("1 ficou como estava. 1 perdeu a worktree, mas continua na revisão; a cópia ficou.");
  expect(result.getByText("disco cheio")).toBeTruthy();
  expect(result.getByText("/dados/discarded/m1.patch")).toBeTruthy();
});

test("o laudo avisa que gasta do plano, vai só para as incertas e as desmarca", async () => {
  const asked = vi.spyOn(api, "askOpinions").mockResolvedValue([]);
  const view = await open();
  expect((await view.findByRole("button", { name: "Pedir laudo (0)" })).hasAttribute("disabled")).toBe(true);
  fireEvent.click(box(view, "busca nova"));
  fireEvent.click(view.getByRole("button", { name: "Pedir laudo (1)" }));
  const ask = within(await screen.findByRole("alertdialog", { name: "Pedir 1 laudo a um agent?" }));
  expect(ask.getByText(/gasta do seu plano/)).toBeTruthy();
  fireEvent.click(ask.getByRole("button", { name: "Pedir laudo (1)" }));
  await waitFor(() => expect(asked).toHaveBeenCalledWith(["l1"], "light"));
  await waitFor(() => expect(box(view, "busca nova").getAttribute("aria-checked")).toBe("false"));
});

test("mostra o laudo pronto sem mudar a marca", async () => {
  items = [item("d1", "trocar o banco", "doubtful", "different_lines", { files: 1, into: "main", similarity: 20 }, {
    opinion: { task_id: "x1", status: "completed", verdict: "superseded", text: "Prova: commit abc", stale: true, at: now },
  })];
  const view = await open();
  fireEvent.click(await view.findByRole("button", { name: /Laudo: superada.*mudou depois/ }));
  expect(await view.findByText("Prova: commit abc")).toBeTruthy();
  expect(box(view, "trocar o banco").getAttribute("aria-checked")).toBe("false");
});

test("diz quando não há nada e quando não deu para examinar", async () => {
  items = [];
  const view = await open();
  expect(await view.findByText("Nenhuma tarefa em revisão tem a worktree aberta.")).toBeTruthy();
  vi.mocked(api.worktreeTriage).mockRejectedValue(new Error("sem disco"));
  fireEvent.click(view.getByRole("button", { name: "Examinar de novo" }));
  expect((await view.findByRole("alert")).textContent).toContain("sem disco");
});

test("a marca do usuário só vale para o conteúdo que ele viu", () => {
  const seen = item("d1", "x", "doubtful", "different_lines");
  const marks = mark([seen], NO_MARKS, true);
  expect(isMarked(seen, marks)).toBe(true);
  expect(isMarked({ ...seen, stamp: "outro" }, marks)).toBe(false);
  const sure = item("u1", "x", "unchanged", "no_changes");
  expect(isMarked({ ...sure, stamp: "outro" }, mark([sure], NO_MARKS, false))).toBe(false);
});

test("o corvo entra onde cabe um ícone do lucide, com as cores dele", () => {
  const { container } = render(<CrowIcon className="size-4" />);
  const svg = container.querySelector("svg")!;
  expect(svg.getAttribute("aria-hidden")).toBe("true");
  expect(svg.classList.contains("size-4")).toBe(true);
  expect(svg.innerHTML).not.toContain("currentColor");
});
