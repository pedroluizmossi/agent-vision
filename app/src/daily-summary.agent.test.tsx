import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Task } from "@/api";
import { DailySummaryDialog } from "@/components/DailySummaryDialog";
import * as summaries from "@/lib/daily-summary";
import { createAppRouter } from "@/router";
import { taskDefaults, taskCountsDefaults } from "@/test/fixtures";

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("períodos do resumo usam o dia local", () => {
  const now = new Date(2026, 10, 24, 15, 0);
  expect(summaries.periodRange("yesterday", now).map((d) => d.getDate())).toEqual([23, 24]);
  expect(summaries.periodRange("week", now)[0].getDate()).toBe(18);
});

test("o resumo de ontem não leva a tarefa criada à meia-noite de hoje", () => {
  const now = new Date(2026, 10, 24, 15, 0);
  const t = ((key: string) => key) as never;
  const task = (id: string, at: Date): Task => ({
    ...taskDefaults, id, agent: "codex", prompt: id, cwd: "/p", role: null, model: null, autonomy: "full", status: "completed",
    created_at: at.toISOString(), started_at: null, finished_at: null, exit_code: 0, session_id: null, cost_usd: null,
    summary: null, retry_of: null, turns: 1,
  });
  const tasks = [task("meia-noite", new Date(2026, 10, 24, 0, 0)), task("ontem", new Date(2026, 10, 23, 23, 59))];
  const yesterday = summaries.dailySummary(tasks, [], "yesterday", now, t);
  expect(yesterday).toContain("ontem");
  expect(yesterday).not.toContain("meia-noite");
  expect(summaries.dailySummary(tasks, [], "today", now, t)).toContain("meia-noite");
});

test("dois projetos com o mesmo nome não se misturam, e o resultado cortado leva reticências", () => {
  const now = new Date(2026, 10, 24, 15, 0);
  const t = ((key: string) => key) as never;
  const project = (id: string, path: string) => ({ id, name: "app", path, created_at: "2026-11-24T00:00:00Z" });
  const task = (id: string, cwd: string, summary: string) => ({ ...taskDefaults, id, prompt: id, cwd, status: "completed", summary, created_at: now.toISOString() }) as Task;
  const text = summaries.dailySummary([task("um", "/a/app", "x".repeat(200)), task("dois", "/b/app", "curto")], [project("a", "/a/app"), project("b", "/b/app")], "today", now, t);
  expect(text).toContain("### app (/a/app)\n\n- [x] um");
  expect(text).toContain("### app (/b/app)\n\n- [x] dois");
  expect(text).toContain(`${"x".repeat(159)}…`);
  expect(text).toMatch(/: curto$/);
});

test("as notas de versão usam a hora do merge, e sem ela o fim da tarefa", () => {
  const now = new Date(2027, 0, 20, 15, 0);
  const t = ((key: string) => key) as never;
  const task = (id: string, finished: Date, merged?: Date) => ({
    ...taskDefaults, id, prompt: id, cwd: "/p", status: "completed", created_at: finished.toISOString(), finished_at: finished.toISOString(),
    worktree: { repo: "/p", name: "x", path: "/w", dir: "/w", branch: "av/x", base: "a", commit: "abcdef0123", state: "merged", merged_at: merged?.toISOString() },
  }) as Task;
  const tasks = [
    task("esperou-revisao", new Date(2027, 0, 10), new Date(2027, 0, 20, 9, 0)),
    task("sem-hora-do-merge", new Date(2027, 0, 19, 12, 0)),
  ];
  const notes = (period: summaries.SummaryPeriod) => summaries.releaseNotes(tasks, [], period, now, t);
  expect(notes("today")).toContain("esperou-revisao");
  expect(notes("today")).not.toContain("sem-hora-do-merge");
  expect(notes("yesterday")).not.toContain("esperou-revisao");
  expect(notes("yesterday")).toContain("sem-hora-do-merge");
  expect(notes("week")).toContain("esperou-revisao");
});

test("o resumo pede a semana inteira, página por página, com os chats só quando a opção vale", async () => {
  const now = new Date(2026, 10, 24, 15, 0);
  const page = Array.from({ length: 1000 }, (_, i) => ({ ...taskDefaults, id: `t${i}` }) as Task);
  const list = vi.spyOn(api, "tasks").mockResolvedValueOnce(page).mockResolvedValueOnce([page[0]!]).mockResolvedValue([]);
  expect(await summaries.summaryTasks(true, now)).toHaveLength(1001);
  const since = new Date(2026, 10, 18).toISOString();
  expect(list.mock.calls).toEqual([
    [1000, undefined, { since, chat: "all", chat_kind: "panel" }],
    [1000, "t999", { since, chat: "all", chat_kind: "panel" }],
  ]);
  await summaries.summaryTasks(false, now);
  expect(list).toHaveBeenLastCalledWith(1000, undefined, { since });
});

test("resumo do dia agrupa por projeto e copia o Markdown", async () => {
  const now = new Date().toISOString();
  const base: Task = { ...taskDefaults,
    id: "aaaaaaaa-2222-3333-4444-555555555555", agent: "codex", prompt: "migrar o banco", cwd: "/projetos/meu app", role: null, model: null,
    autonomy: "full", status: "completed", created_at: now, started_at: null, finished_at: null, exit_code: 0, session_id: null,
    cost_usd: 1.5, summary: "Migração aplicada.\nDetalhes...", retry_of: null, turns: 1,
  };
  const tasks: Task[] = [
    base,
    { ...base, id: "bbbbbbbb-2222-3333-4444-555555555555", prompt: "corrigir o login", status: "failed", cost_usd: 0.5, summary: null, cwd: "/outro" },
    { ...base, id: "cccccccc-2222-3333-4444-555555555555", prompt: "subtarefa", parent_id: base.id },
    { ...base, id: "ffffffff-2222-3333-4444-555555555555", prompt: "tirar uma dúvida", chat: true, cost_usd: null, summary: null },
    { ...base, id: "dddddddd-2222-3333-4444-555555555555", prompt: "antiga", created_at: "2020-01-01T00:00:00Z" },
    {
      ...base, id: "eeeeeeee-2222-3333-4444-555555555555", prompt: "trocar o hash", finished_at: now,
      worktree: { repo: "/projetos/meu app", name: "x", path: "/w", dir: "/w", branch: "av/x", base: "a", commit: "abcdef0123", state: "merged" },
    },
  ];
  vi.spyOn(api, "tasks").mockResolvedValue(tasks);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, completed: 2, failed: 1 });
  vi.spyOn(api, "projects").mockResolvedValue([{ id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" }]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  const writeText = vi.fn().mockResolvedValue(undefined);
  Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const summary = vi.spyOn(summaries, "dailySummary");
  const notes = vi.spyOn(summaries, "releaseNotes");
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory())} /></QueryClientProvider>);

  const trigger = await screen.findByRole("button", { name: "Resumo" });
  expect(summary).not.toHaveBeenCalled();
  expect(notes).not.toHaveBeenCalled();
  fireEvent.click(trigger);
  const dialog = within(await screen.findByRole("dialog", { name: "O que os agents fizeram" }));
  const preview = dialog.getByLabelText("Prévia do resumo");
  await waitFor(() => expect(preview.textContent).toContain("### meu app"));
  const text = preview.textContent!.replace(/ /g, " ");
  expect(text).toContain("4 tarefas, 3 concluídas, 1 com falha, US$ 3,50. Inclui 1 chat.");
  expect(text).toContain("- [x] migrar o banco — Codex: Migração aplicada.");
  expect(text).toContain("### Fora de projetos\n\n- [ ] corrigir o login — Codex _(Falhou)_");
  expect(text.indexOf("### Fora de projetos")).toBeLessThan(text.indexOf("### meu app"));
  expect(text.indexOf("- [x] migrar o banco")).toBeLessThan(text.indexOf("- [x] trocar o hash"));
  expect(text).toContain("- [x] tirar uma dúvida — Codex");
  expect(text).not.toContain("subtarefa");
  expect(text).not.toContain("antiga");
  fireEvent.click(dialog.getByRole("button", { name: "Copiar Markdown" }));
  await waitFor(() => expect(writeText).toHaveBeenCalledWith(preview.textContent));
  const files: string[] = [];
  vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(function (this: HTMLAnchorElement) { files.push(this.download); });
  fireEvent.click(dialog.getByRole("button", { name: "Baixar arquivo .md" }));
  expect(files[0]).toMatch(/^agent-vision-resumo-\d{4}-\d{2}-\d{2}\.md$/);
  fireEvent.click(dialog.getByRole("radio", { name: "Notas de versão" }));
  await waitFor(() => expect(preview.textContent).toContain("## Mesclado hoje"));
  expect(preview.textContent).toContain("- trocar o hash (`abcdef0`) — Codex");
  expect(preview.textContent).not.toContain("migrar o banco");
  fireEvent.click(dialog.getByRole("radio", { name: "Ontem" }));
  await waitFor(() => expect(preview.textContent).toContain("Nenhuma tarefa foi mesclada neste período."));
  fireEvent.click(dialog.getByRole("button", { name: "Fechar" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  summary.mockClear();
  notes.mockClear();
  await act(() => client.invalidateQueries());
  expect(summary).not.toHaveBeenCalled();
  expect(notes).not.toHaveBeenCalled();
  fireEvent.click(trigger);
  const reopened = within(await screen.findByRole("dialog", { name: "O que os agents fizeram" }));
  expect(reopened.getByRole("radio", { name: "Notas de versão" }).getAttribute("aria-checked")).toBe("true");
  expect(reopened.getByRole("radio", { name: "Ontem" }).getAttribute("aria-checked")).toBe("true");
  fireEvent.click(reopened.getByRole("button", { name: "Copiar Markdown" }));
  await waitFor(() => expect(writeText).toHaveBeenLastCalledWith(reopened.getByLabelText("Prévia do resumo").textContent));
});

test("enquanto as tarefas não chegam o resumo não diz que não houve nenhuma, e depois mostra um projeto só", async () => {
  const task = (id: string, cwd: string): Task => ({ ...taskDefaults, id, agent: "codex", prompt: id, cwd, status: "completed", created_at: new Date().toISOString(), turns: 1 } as Task);
  let deliver!: (tasks: Task[]) => void;
  vi.spyOn(summaries, "summaryTasks").mockReturnValue(new Promise((resolve) => { deliver = resolve; }));
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([{ id: "p1", name: "loja", path: "/loja", created_at: "2026-11-24T00:00:00Z" }]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><DailySummaryDialog /></QueryClientProvider>);
  fireEvent.click(await screen.findByRole("button", { name: "Resumo" }));
  const dialog = within(await screen.findByRole("dialog", { name: "O que os agents fizeram" }));
  const preview = dialog.getByLabelText("Prévia do resumo");
  expect(preview.textContent).not.toContain("Nenhuma tarefa neste período.");
  expect(dialog.getByRole("button", { name: "Copiar Markdown" })).toHaveProperty("disabled", true);

  await act(async () => deliver([task("vender", "/loja/api"), task("passear", "/fora")]));
  await waitFor(() => expect(preview.textContent).toContain("passear"));
  fireEvent.click(dialog.getByRole("combobox", { name: "Projeto" }));
  fireEvent.click(await screen.findByRole("option", { name: "loja" }));
  await waitFor(() => expect(preview.textContent).not.toContain("passear"));
  expect(preview.textContent).toContain("vender");
});
