import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createAgent } from "@ui-sdk/react/agent";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, ApiError, type Project, type Task, type TaskReview, type TaskWorktree } from "@/api";
import { createAppRouter } from "@/router";
import { taskDefaults, taskCountsDefaults } from "@/test/fixtures";

const worktree: TaskWorktree = {
  repo: "/home/dev/projeto",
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
  cwd: "/home/dev/projeto",
  role: "implementador",
  model: null,
  autonomy: "edit",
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

const project: Project = { id: "p1", name: "projeto", path: "/home/dev/projeto", created_at: "2026-11-24T00:00:00Z" };

const review: TaskReview = {
  files: [
    {
      path: "src/titulo.ts",
      old_path: null,
      change: "modified",
      additions: 1,
      deletions: 1,
      binary: false,
      truncated: false,
      patch: "diff --git a/src/titulo.ts b/src/titulo.ts\n--- a/src/titulo.ts\n+++ b/src/titulo.ts\n@@ -1 +1 @@\n-export const titulo = \"antigo\";\n+export const titulo = \"novo\";\n",
    },
  ],
  omitted: 0,
  additions: 1,
  deletions: 1,
  target_branch: "main",
};

const reviewer = createAgent();

let socket: FakeSocket;
class FakeSocket {
  onopen: (() => void) | null = null;
  onmessage: ((m: { data: string }) => void) | null = null;
  onclose: (() => void) | null = null;
  constructor() {
    socket = this;
    queueMicrotask(() => this.onopen?.());
  }
  close() {}
}

beforeEach(() => {
  // Os testes abrem o painel de arquivos pelo botão; o padrão (aberto) tem teste próprio.
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", delegateOptionsOpen: true, openFiles: false }));
  vi.restoreAllMocks();
  vi.stubGlobal("WebSocket", FakeSocket);
  vi.spyOn(api, "tasks").mockResolvedValue([task]);
  vi.spyOn(api, "task").mockResolvedValue(task);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, completed: 1 });
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "terminals").mockResolvedValue([]);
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

test("revisa o diff da worktree e mescla só depois de confirmar", async () => {
  vi.spyOn(api, "taskReview").mockResolvedValue(review);
  const merge = vi
    .spyOn(api, "mergeWorktree")
    .mockResolvedValue({ ...task, status: "completed", worktree: { ...worktree, state: "merged", commit: "def" } });
  renderApp();
  await screen.findByRole("heading", { name: "troque o título" });
  expect(screen.getByText("av/av-11111111")).toBeTruthy();

  fireEvent.click(screen.getByRole("button", { name: "Revisar mudanças" }));
  const dialog = await screen.findByRole("dialog", { name: "Mudanças desta tarefa" });
  const files = await within(dialog).findByRole("list", { name: "Arquivos alterados" });
  expect(within(files).getByText("src/titulo.ts")).toBeTruthy();
  expect(within(files).getByText('+export const titulo = "novo";')).toBeTruthy();
  expect(within(files).queryByText(/diff --git/)).toBeNull();

  const patch = vi.spyOn(api, "taskPatch").mockResolvedValue("diff --git a/src/titulo.ts b/src/titulo.ts\n");
  const blob = vi.fn((_: Blob) => "blob:patch");
  vi.stubGlobal("URL", Object.assign(URL, { createObjectURL: blob, revokeObjectURL: vi.fn() }));
  fireEvent.click(within(dialog).getByRole("button", { name: "Baixar .patch" }));
  await waitFor(() => expect(patch).toHaveBeenCalledWith(task.id));
  await waitFor(() => expect(blob).toHaveBeenCalled());
  expect(await blob.mock.calls[0][0].text()).toContain("diff --git a/src/titulo.ts");

  fireEvent.click(within(dialog).getByRole("button", { name: "Mesclar em main" }));
  const confirm = await screen.findByRole("alertdialog", { name: "Mesclar estas mudanças?" });
  expect(merge).not.toHaveBeenCalled();
  fireEvent.click(within(confirm).getByRole("button", { name: "Mesclar" }));
  await waitFor(() => expect(merge).toHaveBeenCalledWith(task.id));

  // Mesclada: a worktree sumiu, então não dá para continuar a conversa nem abrir o terminal.
  await screen.findByText("av/av-11111111 (mesclada)");
  expect(screen.getByRole<HTMLTextAreaElement>("textbox", { name: "Continuar a conversa" }).disabled).toBe(true);
  expect(screen.queryByRole("button", { name: "Abrir no terminal" })).toBeNull();
});

test("comentários por linha no diff viram uma mensagem para o agent", async () => {
  vi.spyOn(api, "taskReview").mockResolvedValue(review);
  const send = vi.spyOn(api, "sendMessage").mockResolvedValue({ ...task, status: "queued" });
  renderApp();
  await screen.findByRole("heading", { name: "troque o título" });
  fireEvent.click(screen.getByRole("button", { name: "Revisar mudanças" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Mudanças desta tarefa" }));
  // A linha 1 aparece duas vezes: removida (arquivo antigo) e adicionada (arquivo novo).
  fireEvent.click((await dialog.findAllByRole("button", { name: "Comentar a linha 1" }))[1]);
  {
    const result = await reviewer.act({ steps: [{ ref: "Comentário em src/titulo.ts:1", action: "setValue", args: ["use um título mais curto"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  fireEvent.click(dialog.getByRole("button", { name: "Adicionar comentário" }));
  expect(dialog.getByText("use um título mais curto")).toBeTruthy();
  fireEvent.click(dialog.getByRole("button", { name: "Enviar 1 comentário ao agent" }));
  await waitFor(() => expect(send).toHaveBeenCalled());
  const [id, text] = send.mock.calls[0];
  expect(id).toBe(task.id);
  expect(text).toContain("- `src/titulo.ts:1`\n  > `export const titulo = \"novo\";`\n  use um título mais curto");
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Mudanças desta tarefa" })).toBeNull());
});

test("descartar pede confirmação e não oferece merge sem arquivos alterados", async () => {
  vi.spyOn(api, "taskReview").mockResolvedValue({ ...review, files: [], additions: 0, deletions: 0 });
  const discard = vi
    .spyOn(api, "discardWorktree")
    .mockResolvedValue({ ...task, status: "completed", worktree: { ...worktree, state: "discarded" } });
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Revisar mudanças" }));
  const dialog = await screen.findByRole("dialog", { name: "Mudanças desta tarefa" });
  await within(dialog).findByText(/Arquivos alterados: 0/);
  expect(within(dialog).getByRole<HTMLButtonElement>("button", { name: "Mesclar em main" }).disabled).toBe(true);

  fireEvent.click(within(dialog).getByRole("button", { name: "Descartar" }));
  const confirm = await screen.findByRole("alertdialog", { name: "Descartar estas mudanças?" });
  fireEvent.click(within(confirm).getByRole("button", { name: "Descartar" }));
  await waitFor(() => expect(discard).toHaveBeenCalledWith(task.id));
  await waitFor(() =>
    expect(screen.getByRole<HTMLButtonElement>("button", { name: "Revisar mudanças" }).disabled).toBe(true),
  );
});

test("avisa pelo sistema quando a tarefa termina com a janela fora de foco", async () => {
  const shown: { title: string; body?: string }[] = [];
  class FakeNotification {
    static permission = "granted";
    static requestPermission = vi.fn();
    constructor(title: string, options?: { body?: string }) {
      shown.push({ title, body: options?.body });
    }
  }
  vi.stubGlobal("Notification", FakeNotification);
  vi.spyOn(document, "hasFocus").mockReturnValue(false);
  const running: Task = { ...task, status: "running", finished_at: null, worktree: null };
  vi.spyOn(api, "tasks").mockResolvedValue([running]);
  vi.spyOn(api, "task").mockResolvedValue(running);
  renderApp();
  await screen.findByRole("heading", { name: "troque o título" });
  await screen.findByText("conectado");
  const send = (data: Task) => act(() => socket.onmessage?.({ data: JSON.stringify({ kind: "task_updated", data }) }));

  send({ ...running, status: "completed" });
  expect(shown).toEqual([{ title: "Claude Code terminou a tarefa", body: "implementador" }]);

  // Uma tarefa que já estava parada não avisa de novo.
  send({ ...running, status: "completed", summary: "outra vez" });
  expect(shown).toHaveLength(1);

  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", delegateOptionsOpen: true, notifications: false }));
  send({ ...running, status: "running" });
  send({ ...running, status: "failed" });
  expect(shown).toHaveLength(1);
});

const claude = { kind: "claude_code" as const, label: "Claude Code", binary: "claude", path: "/bin/claude", available: true };

async function openDelegate() {
  vi.spyOn(api, "agents").mockResolvedValue([claude]);
  vi.spyOn(api, "models").mockResolvedValue([]);
  renderApp();
  await screen.findByText("conectado");
  fireEvent.click(screen.getByRole("button", { name: "Novo trabalho" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Delegar tarefa" }));
  return screen.findByRole("dialog", { name: "Delegar tarefa" });
}

test("delegar com isolamento envia isolated", async () => {
  vi.spyOn(api, "projectGit").mockResolvedValue({
    root: project.path, branch: "main", upstream: null, ahead: 0, behind: 0, staged: 0, unstaged: 0, untracked: 0, conflicted: 0,
    head: { id: "abc", short_id: "abc", summary: "primeiro", author: "Dev", time: "2026-11-24T00:00:00Z" },
  });
  const submit = vi.spyOn(api, "submit").mockResolvedValue({ ...task, id: "nova", status: "queued" });
  const dialog = await openDelegate();
  fireEvent.click(within(dialog).getByRole("switch", { name: "Isolar numa worktree" }));
  fireEvent.input(within(dialog).getByRole("textbox", { name: "Instruções" }), { target: { value: "troque o título" } });
  fireEvent.click(within(dialog).getByRole("button", { name: "Delegar" }));
  await waitFor(() => expect(submit).toHaveBeenCalledWith(expect.objectContaining({ isolated: true, cwd: project.path })));
});

test("isolamento fica indisponível fora de um repositório git", async () => {
  const dialog = await openDelegate();
  await within(dialog).findByText("Precisa de um repositório git com pelo menos um commit.");
  expect(within(dialog).getByRole<HTMLButtonElement>("switch", { name: "Isolar numa worktree" }).disabled).toBe(true);
});

test("abre o diff no editor ao lado da conversa, referencia linhas e resolve conflito antes de salvar", async () => {
  vi.spyOn(api, "taskReview").mockResolvedValue(review);
  const base = vi.spyOn(api, "taskFileBase").mockResolvedValue("export const titulo = \"antigo\";\n");
  const read = vi.spyOn(api, "taskFile")
    .mockResolvedValueOnce({ text: "primeira\nsegunda\n", revision: "rev1" })
    .mockResolvedValue({ text: "mudança do agent\nsegunda\n", revision: "rev2" });
  const save = vi.spyOn(api, "saveTaskFile")
    .mockRejectedValueOnce(new ApiError("mudou", 409))
    .mockResolvedValue({ text: "minha edição\nsegunda\n", revision: "rev3" });
  const agent = createAgent();
  renderApp();

  const trigger = await screen.findByRole("button", { name: "Arquivos" });
  expect(trigger.getAttribute("aria-expanded")).toBe("false");
  await act(async () => {
    await agent.act({ steps: [{ action: "press", ref: "Arquivos" }] });
  });
  const files = screen.getByRole("complementary", { name: "Arquivos" });
  fireEvent.click(await within(files).findByRole("button", { name: /src\/titulo.ts/ }));
  // O arquivo abre numa aba do editor, que divide a tela com a conversa.
  const panel = screen.getByRole("region", { name: "Arquivos abertos" });
  expect(within(panel).getByRole("tab", { name: /titulo.ts/ }).getAttribute("aria-selected")).toBe("true");
  expect(await within(panel).findByText('export const titulo = "antigo";')).toBeTruthy();
  expect(base).toHaveBeenCalledWith(task.id, "src/titulo.ts");
  expect(screen.getByRole("heading", { name: "Conversa" })).toBeTruthy();
  fireEvent.click(within(panel).getByRole("button", { name: "Editar" }));
  const editor = await within(panel).findByRole<HTMLTextAreaElement>("textbox", { name: "Editar src/titulo.ts" });
  await waitFor(() => expect(editor.value).toBe("primeira\nsegunda\n"));
  editor.setSelectionRange(9, 16);
  fireEvent.click(within(panel).getByRole("button", { name: "Referenciar no chat" }));
  expect(screen.getByRole<HTMLTextAreaElement>("textbox", { name: "Continuar a conversa" }).value).toContain("src/titulo.ts:2");

  fireEvent.input(editor, { target: { value: "minha edição\nsegunda\n" } });
  fireEvent.keyDown(editor, { key: "s", ctrlKey: true });
  expect(await within(panel).findByText("mudança do agent", { exact: false })).toBeTruthy();
  expect(read).toHaveBeenCalledTimes(2);
  expect(editor.value).toBe("minha edição\nsegunda\n");
  fireEvent.click(within(panel).getByRole("button", { name: "Manter minha edição" }));
  fireEvent.click(within(panel).getByRole("button", { name: "Salvar arquivo" }));
  await within(panel).findByText("Arquivo salvo");
  expect(save.mock.calls).toEqual([
    [task.id, "src/titulo.ts", { text: "minha edição\nsegunda\n", revision: "rev1" }],
    [task.id, "src/titulo.ts", { text: "minha edição\nsegunda\n", revision: "rev2" }],
  ]);
});

test("o painel de arquivos vem fechado, abre pelo botão e a lista ocupa o painel até escolher um arquivo", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", delegateOptionsOpen: true }));
  vi.spyOn(api, "taskReview").mockResolvedValue(review);
  renderApp();
  const trigger = await screen.findByRole("button", { name: "Arquivos" });
  // Sem a preferência gravada, o padrão é fechado: o painel só aparece quando o usuário pede.
  expect(trigger.getAttribute("aria-expanded")).toBe("false");
  expect(screen.queryByRole("complementary", { name: "Arquivos" })).toBeNull();
  fireEvent.click(trigger);
  await waitFor(() => expect(trigger.getAttribute("aria-expanded")).toBe("true"));
  const panel = screen.getByRole("complementary", { name: "Arquivos" });
  expect(screen.getByRole("separator", { name: "Redimensionar painel de arquivos" })).toBeTruthy();
  const list = within(panel).getByRole("tabpanel");
  expect(list.className).toContain("flex-1");
  expect(list.className).not.toContain("max-h");
  const file = await within(list).findByRole("button", { name: /src\/titulo.ts/ });
  expect(file.textContent).toContain("+1");
  expect(file.textContent).toContain("−1");

  fireEvent.click(trigger);
  expect(screen.queryByRole("complementary", { name: "Arquivos" })).toBeNull();
  expect(screen.queryByRole("separator", { name: "Redimensionar painel de arquivos" })).toBeNull();
});

test("carrega uma pasta da árvore ao expandir e abre o arquivo escolhido", async () => {
  vi.spyOn(api, "taskReview").mockResolvedValue(review);
  const list = vi.spyOn(api, "taskFiles").mockImplementation(async (_id, path) => ({
    entries: path ? [{ name: "titulo.ts", directory: false }] : [{ name: "src", directory: true }],
    truncated: false,
  }));
  vi.spyOn(api, "taskFile").mockResolvedValue({ text: "texto do arquivo", revision: "rev1" });
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Arquivos" }));
  const panel = screen.getByRole("complementary", { name: "Arquivos" });
  fireEvent.click(within(panel).getByRole("tab", { name: "Todos" }));
  const folder = await within(panel).findByRole("treeitem", { name: "src" });
  expect(list.mock.calls).toEqual([[task.id, ""]]);
  fireEvent.click(within(folder).getByText("src"));
  const file = await within(panel).findByRole("treeitem", { name: "titulo.ts" });
  expect(list).toHaveBeenCalledWith(task.id, "src/");
  fireEvent.click(within(file).getByText("titulo.ts"));
  const opened = screen.getByRole("region", { name: "Arquivos abertos" });
  const editor = await within(opened).findByRole<HTMLTextAreaElement>("textbox", { name: "Editar src/titulo.ts" });
  expect(editor.value).toBe("texto do arquivo");

  // Fechar a aba descarta o editor e devolve a tela toda à conversa.
  fireEvent.click(within(opened).getByRole("button", { name: "Fechar titulo.ts" }));
  expect(screen.queryByRole("region", { name: "Arquivos abertos" })).toBeNull();
});

test("mantém o painel, o arquivo em edição e a referência ao estreitar a janela", async () => {
  vi.spyOn(api, "taskReview").mockResolvedValue(review);
  vi.spyOn(api, "taskFile").mockResolvedValue({ text: "original", revision: "rev1" });
  const media = Object.assign(new EventTarget(), { matches: true });
  vi.stubGlobal("matchMedia", () => media);
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Arquivos" }));
  vi.spyOn(api, "taskFileBase").mockResolvedValue("antigo");
  const panel = screen.getByRole("complementary", { name: "Arquivos" });
  fireEvent.click(await within(panel).findByRole("button", { name: /src\/titulo.ts/ }));
  const opened = screen.getByRole("region", { name: "Arquivos abertos" });
  fireEvent.click(within(opened).getByRole("button", { name: "Editar" }));
  const editor = await within(opened).findByRole<HTMLTextAreaElement>("textbox", { name: "Editar src/titulo.ts" });
  fireEvent.input(editor, { target: { value: "edição pendente" } });
  fireEvent.click(within(opened).getByRole("button", { name: "Referenciar no chat" }));

  act(() => {
    media.matches = false;
    media.dispatchEvent(new Event("change"));
  });
  const narrowPanel = await screen.findByRole("complementary", { name: "Arquivos" });
  expect(narrowPanel).not.toBe(panel);
  expect(screen.getByRole<HTMLTextAreaElement>("textbox", { name: "Editar src/titulo.ts" }).value)
    .toBe("edição pendente");
  expect(screen.getByRole<HTMLTextAreaElement>("textbox", { name: "Continuar a conversa" }).value).toContain("src/titulo.ts");
});

test.each([
  ["vertical", "o editor fica acima da conversa", Node.DOCUMENT_POSITION_FOLLOWING],
  ["horizontal", "o editor fica à direita da conversa", Node.DOCUMENT_POSITION_PRECEDING],
  [undefined, "por padrão, lado a lado", Node.DOCUMENT_POSITION_PRECEDING],
] as const)("divisão %s: %s", async (editorSplit, _desc, conversationPosition) => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", delegateOptionsOpen: true, openFiles: true, editorSplit }));
  vi.spyOn(api, "taskReview").mockResolvedValue(review);
  vi.spyOn(api, "taskFileBase").mockResolvedValue("antigo");
  vi.spyOn(api, "taskFile").mockResolvedValue({ text: "novo", revision: "rev1" });
  renderApp();
  const files = await screen.findByRole("complementary", { name: "Arquivos" });
  fireEvent.click(await within(files).findByRole("button", { name: /src\/titulo.ts/ }));
  const editor = screen.getByRole("region", { name: "Arquivos abertos" });
  const handle = screen.getByRole("separator", { name: "Redimensionar editor" });
  expect(handle.getAttribute("aria-orientation")).toBe(editorSplit === "vertical" ? "horizontal" : "vertical");
  const conversation = screen.getByRole("heading", { name: "Conversa" });
  expect(editor.compareDocumentPosition(conversation) & conversationPosition).toBeTruthy();
});

test("abas e rascunhos voltam depois de reabrir o app, e o disco mudado aparece antes de salvar", async () => {
  vi.spyOn(api, "taskReview").mockResolvedValue(review);
  vi.spyOn(api, "taskFileBase").mockResolvedValue("export const titulo = \"antigo\";\n");
  const read = vi.spyOn(api, "taskFile").mockResolvedValue({ text: "primeira\n", revision: "rev1" });
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Arquivos" }));
  fireEvent.click(await within(screen.getByRole("complementary", { name: "Arquivos" })).findByRole("button", { name: /src\/titulo.ts/ }));
  const panel = screen.getByRole("region", { name: "Arquivos abertos" });
  fireEvent.click(within(panel).getByRole("button", { name: "Editar" }));
  const editor = await within(panel).findByRole<HTMLTextAreaElement>("textbox", { name: "Editar src/titulo.ts" });
  await waitFor(() => expect(editor.value).toBe("primeira\n"));
  fireEvent.input(editor, { target: { value: "minha edição\n" } });

  // Fechar o app grava o workspace; um agent mudou o arquivo enquanto isso.
  cleanup();
  read.mockResolvedValue({ text: "mudança do agent\n", revision: "rev2" });
  renderApp();
  const reopened = await screen.findByRole("region", { name: "Arquivos abertos" });
  const restored = await within(reopened).findByRole<HTMLTextAreaElement>("textbox", { name: "Editar src/titulo.ts" });
  expect(restored.value).toBe("minha edição\n");
  expect(await within(reopened).findByRole("region", { name: "Versão no disco" })).toBeTruthy();
  expect(within(reopened).getByRole<HTMLButtonElement>("button", { name: "Salvar arquivo" }).disabled).toBe(true);
});

test("fechar a aba com alterações por salvar pergunta antes de descartar", async () => {
  vi.spyOn(api, "taskReview").mockResolvedValue(review);
  vi.spyOn(api, "taskFileBase").mockResolvedValue("");
  vi.spyOn(api, "taskFile").mockResolvedValue({ text: "primeira\n", revision: "rev1" });
  const save = vi.spyOn(api, "saveTaskFile").mockResolvedValue({ text: "editado\n", revision: "rev2" });
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Arquivos" }));
  fireEvent.click(await within(screen.getByRole("complementary", { name: "Arquivos" })).findByRole("button", { name: /src\/titulo.ts/ }));
  const panel = screen.getByRole("region", { name: "Arquivos abertos" });
  fireEvent.click(within(panel).getByRole("button", { name: "Editar" }));
  const editor = await within(panel).findByRole<HTMLTextAreaElement>("textbox", { name: "Editar src/titulo.ts" });
  await waitFor(() => expect(editor.value).toBe("primeira\n"));
  fireEvent.input(editor, { target: { value: "editado\n" } });

  fireEvent.click(within(panel).getByRole("button", { name: "Fechar titulo.ts" }));
  const dialog = await screen.findByRole("alertdialog", { name: "Fechar com alterações por salvar?" });
  fireEvent.click(within(dialog).getByRole("button", { name: "Cancelar" }));
  await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
  expect(within(panel).getByRole("tab", { name: /titulo.ts/ })).toBeTruthy();

  fireEvent.click(within(panel).getByRole("button", { name: "Fechar titulo.ts" }));
  fireEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Salvar arquivo" }));
  await waitFor(() => expect(save).toHaveBeenCalledWith(task.id, "src/titulo.ts", { text: "editado\n", revision: "rev1" }));
  await waitFor(() => expect(screen.queryByRole("region", { name: "Arquivos abertos" })).toBeNull());
});

test("o menu da árvore copia o caminho sem abrir o arquivo", async () => {
  const writeText = vi.fn().mockResolvedValue(undefined);
  Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
  vi.spyOn(api, "taskReview").mockResolvedValue(review);
  vi.spyOn(api, "taskFiles").mockResolvedValue({ entries: [{ name: "código.ts", directory: false }], truncated: false });
  const read = vi.spyOn(api, "taskFile");
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Arquivos" }));
  const panel = within(screen.getByRole("complementary", { name: "Arquivos" }));
  fireEvent.click(panel.getByRole("tab", { name: "Todos" }));
  fireEvent.contextMenu(await panel.findByText("código.ts"));
  expect(await screen.findByRole("menuitem", { name: "Editar" })).toBeTruthy();
  expect(screen.queryByRole("menuitem", { name: "Ver diff" })).toBeNull();
  fireEvent.click(await screen.findByRole("menuitem", { name: "Copiar caminho" }));
  expect(writeText).toHaveBeenCalledWith("código.ts");
  expect(read).not.toHaveBeenCalled();
});
