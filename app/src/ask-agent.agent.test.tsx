import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createAgent } from "@ui-sdk/react/agent";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type Project, type Task, type TaskReview, type TaskWorktree } from "@/api";
import { runAction } from "@/lib/actions";
import { createAppRouter } from "@/router";
import { taskDefaults, taskCountsDefaults } from "@/test/fixtures";

const project: Project = { id: "p1", name: "projeto", path: "/home/dev/projeto", created_at: "2026-11-24T00:00:00Z" };
const other: Project = { id: "p2", name: "outro", path: "/home/dev/outro", created_at: "2026-11-24T00:00:00Z" };

const worktree: TaskWorktree = {
  repo: project.path,
  name: "av-11111111",
  path: "/dados/worktrees/av-11111111",
  dir: "/dados/worktrees/av-11111111",
  branch: "av/av-11111111",
  base: "abc",
  commit: null,
  state: "active",
};

const task: Task = { ...taskDefaults,
  id: "11111111-2222-3333-4444-555555555555",
  agent: "claude_code",
  prompt: "troque o título",
  cwd: project.path,
  role: "implementador",
  model: null,
  autonomy: "full",
  isolated: true,
  status: "review",
  created_at: "2026-11-24T00:00:00Z",
  started_at: "2026-11-24T00:00:00Z",
  finished_at: "2026-11-24T00:00:05Z",
  exit_code: 0,
  session_id: "s1",
  cost_usd: null,
  summary: "Feito.",
  retry_of: null,
  turns: 1,
  worktree,
};

const review: TaskReview = {
  files: [{
    path: "src/titulo.ts",
    old_path: null,
    change: "modified",
    additions: 1,
    deletions: 1,
    binary: false,
    truncated: false,
    patch: "@@ -1 +1 @@\n-antigo\n+primeira\n",
  }],
  omitted: 0,
  additions: 1,
  deletions: 1,
  target_branch: "main",
};

const claude = { kind: "claude_code" as const, label: "Claude Code", binary: "claude", path: "/bin/claude", available: true };

class FakeSocket {
  onopen: (() => void) | null = null;
  onmessage: ((m: { data: string }) => void) | null = null;
  onclose: (() => void) | null = null;
  constructor() {
    queueMicrotask(() => this.onopen?.());
  }
  close() {}
}

beforeEach(() => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  localStorage.removeItem("av.delegateDraft");
  // O último projeto usado não decide: quem escolhe é a tarefa do arquivo.
  localStorage.setItem("av.lastProject", JSON.stringify(other.id));
  vi.restoreAllMocks();
  vi.stubGlobal("WebSocket", FakeSocket);
  vi.spyOn(api, "tasks").mockResolvedValue([task]);
  vi.spyOn(api, "task").mockResolvedValue(task);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, completed: 1 });
  vi.spyOn(api, "projects").mockResolvedValue([other, project]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([claude]);
  vi.spyOn(api, "models").mockResolvedValue([]);
  vi.spyOn(api, "terminals").mockResolvedValue([]);
  vi.spyOn(api, "taskReview").mockResolvedValue(review);
  vi.spyOn(api, "taskFileBase").mockResolvedValue("antigo\n");
  vi.spyOn(api, "taskFile").mockResolvedValue({ text: "primeira\nsegunda\nterceira\n", revision: "r1" });
});

afterEach(() => vi.unstubAllGlobals());

function renderApp() {
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [`/tasks/${task.id}`] }));
  render(
    <QueryClientProvider client={queryClient}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
}

async function openEditor() {
  renderApp();
  await screen.findByText("conectado");
  // A conversa carrega depois da casca.
  await screen.findByRole("button", { name: "Arquivos" });
  await act(async () => {
    const result = await createAgent().act({ steps: [{ action: "press", ref: "Arquivos" }] });
    expect(result.ok, result.error?.message).toBe(true);
  });
  const files = screen.getByRole("complementary", { name: "Arquivos" });
  fireEvent.click(await within(files).findByRole("button", { name: /src\/titulo.ts/ }));
  const panel = screen.getByRole("region", { name: "Arquivos abertos" });
  fireEvent.click(await within(panel).findByRole("button", { name: "Ver arquivo" }));
  const editor = await within(panel).findByRole<HTMLTextAreaElement>("textbox", { name: "Ver src/titulo.ts" });
  await waitFor(() => expect(editor.value).toBe("primeira\nsegunda\nterceira\n"));
  return { panel, editor };
}

test("pedir ao agent abre o Delegar com o trecho selecionado, o projeto da tarefa e o cursor no fim", async () => {
  const submit = vi.spyOn(api, "submit").mockResolvedValue({ ...task, id: "nova", status: "queued" });
  const { panel, editor } = await openEditor();
  // Da "segunda" até o meio da "terceira": vão as duas linhas inteiras.
  editor.setSelectionRange(9, 20);
  fireEvent.click(within(panel).getByRole("button", { name: "Pedir ao agent" }));

  const dialog = await screen.findByRole("dialog", { name: "Delegar tarefa" });
  const prompt = within(dialog).getByRole<HTMLTextAreaElement>("textbox", { name: "Instruções" });
  const expected = "Em `src/titulo.ts:L2-L3`:\n\n```ts\nsegunda\nterceira\n```\n\n";
  await waitFor(() => expect(prompt.value).toBe(expected));
  expect(within(dialog).getByText(project.path, { selector: "[data-slot=field-description]" })).toBeTruthy();
  await waitFor(() => {
    expect(document.activeElement).toBe(prompt);
    expect(prompt.selectionStart).toBe(expected.length);
  });

  fireEvent.input(prompt, { target: { value: `${expected}use um nome mais claro` } });
  fireEvent.click(within(dialog).getByRole("button", { name: "Delegar" }));
  await waitFor(() => expect(submit).toHaveBeenCalledWith(expect.objectContaining({
    cwd: project.path,
    prompt: `${expected}use um nome mais claro`,
    agent: "claude_code",
    preset_id: null,
  })));
});

test("sem seleção, o atalho Ctrl+Shift+A usa a linha do cursor", async () => {
  const { editor } = await openEditor();
  editor.setSelectionRange(0, 0);
  fireEvent.keyDown(editor, { key: "A", ctrlKey: true, shiftKey: true });
  const dialog = await screen.findByRole("dialog", { name: "Delegar tarefa" });
  const prompt = within(dialog).getByRole<HTMLTextAreaElement>("textbox", { name: "Instruções" });
  await waitFor(() => expect(prompt.value).toBe("Em `src/titulo.ts:L1`:\n\n```ts\nprimeira\n```\n\n"));
});

test("um pedido com texto próprio não leva o work item do rascunho; sem texto, mantém o rascunho e o vínculo", async () => {
  const source = { provider: "github", id: "12", title: "Login quebra", url: "https://github.com/dono/app/issues/12" };
  const block = "# Issue 12\ncorpo";
  const draft = () => {
    localStorage.setItem("av.delegateDraft", JSON.stringify(`${block}\n`));
    localStorage.setItem("av.delegateDraftItem", JSON.stringify({ projectId: project.id, source, block }));
  };
  const submit = vi.spyOn(api, "submit").mockResolvedValue({ ...task, id: "nova", status: "queued" });
  const delegate = async (prompt: string, expected: string) => {
    draft();
    renderApp();
    await screen.findByText("conectado");
    act(() => { runAction("tasks.delegate", { kind: "prefill", prompt, cwd: project.path }); });
    const dialog = within(await screen.findByRole("dialog", { name: "Delegar tarefa" }));
    await waitFor(() => expect(dialog.getByRole<HTMLTextAreaElement>("textbox", { name: "Instruções" }).value).toBe(expected));
    await waitFor(() => expect(dialog.getByRole("button", { name: "Delegar" })).toHaveProperty("disabled", false));
    fireEvent.click(dialog.getByRole("button", { name: "Delegar" }));
    await waitFor(() => expect(submit).toHaveBeenCalled());
    const [spec] = submit.mock.lastCall!;
    submit.mockClear();
    cleanup();
    return spec;
  };
  expect((await delegate("explique src/a.ts", "explique src/a.ts")).source ?? null).toBeNull();
  expect((await delegate("", `${block}\n`)).source).toEqual(source);
});
