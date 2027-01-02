// O `@bot` da conversa (issue #57): o `@` lista os bots numa seção à parte, a mensagem que começa com a menção vira
// pedido ao bot (subtarefa da conversa) e o cartão "Pedido ao <bot>" mostra o andamento.
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { ApiError, api, type Bot, type Project, type Task, type TaskEvent } from "@/api";
import type { MessageReference } from "@/bindings/core";
import { createAppRouter } from "@/router";
import { taskDefaults, taskCountsDefaults } from "@/test/fixtures";

const base: Task = {
  ...taskDefaults,
  id: "11111111-2222-3333-4444-555555555555",
  agent: "claude_code",
  prompt: "liste os arquivos",
  cwd: "/home/dev/projeto",
  role: null,
  model: null,
  autonomy: "full",
  status: "completed",
  created_at: "2026-11-24T00:00:00Z",
  started_at: "2026-11-24T00:00:00Z",
  finished_at: "2026-11-24T00:00:05Z",
  exit_code: 0,
  session_id: "s1",
  cost_usd: 0.05,
  summary: "Há um arquivo.",
  retry_of: null,
  turns: 1,
};

const run: Task = {
  ...base,
  id: "99999999-2222-3333-4444-555555555555",
  prompt: "revise o diff",
  status: "running",
  parent_id: base.id,
  root_id: base.id,
  title: "Revisor: revise o diff",
  meta: { "bot.id": "b1", "bot.name": "Revisor", "bot.source": "manual" },
};

const project: Project = { id: "p1", name: "projeto", path: "/home/dev/projeto", created_at: "2026-11-24T00:00:00Z" };

const revisor = { id: "b1", name: "Revisor", description: "Revisa diffs.", avatar: null } as unknown as Bot;

const events: TaskEvent[] = [
  { type: "user_message", text: "liste os arquivos" },
  { type: "session_started", session_id: "s1", model: "haiku" },
  { type: "message", text: "Há um arquivo." },
  { type: "result", text: "Há um arquivo.", is_error: false, cost_usd: 0.05, duration_ms: 900 },
].map((e, i) => ({ ...e, task_id: base.id, seq: i + 1, ts: "2026-11-24T00:00:01Z" }) as TaskEvent);

const agent = createAgent({ allow: () => true });

beforeEach(() => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  localStorage.removeItem("av.workspace");
  // O rascunho do chat novo fica guardado: um teste não pode começar com o do anterior.
  localStorage.removeItem("av.chatDraft.chat");
  vi.restoreAllMocks();
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    send() {}
    close() {}
  });
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, completed: 1 });
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "events").mockResolvedValue(events);
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
  ]);
  vi.spyOn(api, "projectFileIndex").mockResolvedValue({ files: ["README.md"], truncated: false });
  vi.spyOn(api, "bots").mockResolvedValue([revisor]);
  vi.spyOn(api, "tasks").mockResolvedValue([base]);
  vi.spyOn(api, "task").mockImplementation(async (id) => {
    if (id === base.id) return base;
    throw new ApiError("tarefa não encontrada", 404);
  });
});

afterEach(() => vi.unstubAllGlobals());

function renderTask() {
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [`/tasks/${base.id}`] }));
  render(
    <QueryClientProvider client={queryClient}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
}

const field = () => screen.getByRole("textbox", { name: "Continuar a conversa" }) as HTMLTextAreaElement;

test("o @ lista os bots e a mensagem com a menção vira pedido ao bot, não ao agent", async () => {
  vi.spyOn(api, "taskTree").mockResolvedValue([base]);
  const runBot = vi.spyOn(api, "runBot").mockResolvedValue(run);
  const sent = vi.spyOn(api, "sendMessage").mockResolvedValue(base);
  renderTask();
  await screen.findByText("Há um arquivo.", { selector: "p" });

  {
    const result = await agent.act({ steps: [{ ref: "Continuar a conversa", action: "setValue", args: ["@"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  await screen.findByRole("combobox", { name: "Buscar referências" });
  const option = await screen.findByRole("option", { name: /Revisor/ });
  // Numa seção à parte dos arquivos, antes deles (os arquivos de um projeto são centenas).
  expect(option.closest("[role=group]")?.textContent).toContain("Bots");
  const file = await screen.findByRole("option", { name: /README/ });
  expect(file.closest("[role=group]")?.textContent).toContain("Arquivos");
  expect(screen.getAllByRole("option").indexOf(option)).toBeLessThan(screen.getAllByRole("option").indexOf(file));
  fireEvent.click(option);
  await waitFor(() => expect(field().value).toBe("@Revisor "));

  const result = await agent.act({
    steps: [
      { ref: "Continuar a conversa", action: "setValue", args: ["@Revisor revise o diff"] },
      { ref: "Enviar ao agent", action: "press" },
    ],
  });
  expect(result.ok, result.error?.message).toBe(true);
  await waitFor(() => expect(runBot).toHaveBeenCalledWith("b1", { prompt: "revise o diff", source: "manual", parent_id: base.id, context: true }));
  expect(sent).not.toHaveBeenCalled();
  await waitFor(() => expect(field().value).toBe(""));
});

test("o cartão do pedido ao bot fica no histórico, no horário do pedido, com o andamento e o link da tarefa", async () => {
  // O pedido foi feito entre a pergunta (00:00:01) e uma resposta posterior do agent.
  const later: TaskEvent[] = [
    ...events,
    { type: "user_message", text: "e agora?", task_id: base.id, seq: 5, ts: "2026-11-24T00:10:00Z" },
    { type: "message", text: "Agora nada.", task_id: base.id, seq: 6, ts: "2026-11-24T00:10:01Z" },
  ] as TaskEvent[];
  vi.spyOn(api, "events").mockResolvedValue(later);
  vi.spyOn(api, "taskTree").mockResolvedValue([base, { ...run, created_at: "2026-11-24T00:05:00Z" }]);
  renderTask();
  const card = await screen.findByRole("article", { name: "Pedido ao Revisor" });
  expect(within(card).getByText(/revise o diff/)).toBeTruthy();
  expect(within(card).getByRole("link", { name: "Abrir tarefa" }).getAttribute("href")).toContain(run.id);
  const history = screen.getByRole("list", { name: "Conversa com o agent" });
  const items = within(history).getAllByRole("listitem").filter((li) => li.parentElement === history);
  const at = items.findIndex((li) => li.contains(card));
  expect(items[at - 1].textContent).toContain("Há um arquivo.");
  expect(items[at + 1].textContent).toContain("e agora?");
  // Fora do campo da conversa.
  expect(field().closest("form")?.contains(card)).toBe(false);
});

test("o × esconde o cartão do pedido ao bot, e ele continua escondido ao reabrir", async () => {
  localStorage.removeItem("av.hiddenBotRequests");
  vi.spyOn(api, "taskTree").mockResolvedValue([base, run]);
  renderTask();
  const card = await screen.findByRole("article", { name: "Pedido ao Revisor" });
  fireEvent.click(within(card).getByRole("button", { name: "Esconder este pedido" }));
  await waitFor(() => expect(screen.queryByRole("article", { name: "Pedido ao Revisor" })).toBeNull());
  expect(JSON.parse(localStorage.getItem("av.hiddenBotRequests") ?? "[]")).toEqual([run.id]);
  localStorage.removeItem("av.hiddenBotRequests");
});

test("o cartão mostra o resumo, cancela o que roda e responde ao bot na mesma execução", async () => {
  const done: Task = { ...run, id: "88888888-2222-3333-4444-555555555555", status: "completed", summary: "Achei dois problemas no diff.", session_id: "s2", created_at: "2026-11-23T00:00:00Z" };
  vi.spyOn(api, "taskTree").mockResolvedValue([base, done, run]);
  const cancel = vi.spyOn(api, "cancel").mockResolvedValue(undefined as never);
  const runBot = vi.spyOn(api, "runBot").mockResolvedValue(done);
  renderTask();
  await screen.findAllByRole("article", { name: "Pedido ao Revisor" });
  const [first, second] = screen.getAllByRole("article", { name: "Pedido ao Revisor" });
  expect(within(first).getByText("Achei dois problemas no diff.")).toBeTruthy();

  fireEvent.click(within(second).getByRole("button", { name: "Cancelar" }));
  await waitFor(() => expect(cancel).toHaveBeenCalledWith(run.id));

  fireEvent.click(within(first).getByRole("button", { name: "Responder ao bot" }));
  await waitFor(() => expect(field().value).toBe("@Revisor "));
  expect(await screen.findByText("Continua o pedido anterior ao Revisor, na mesma sessão.")).toBeTruthy();
  fireEvent.click(screen.getByRole("checkbox", { name: "Levar o contexto da conversa" }));
  const result = await agent.act({
    steps: [
      { ref: "Continuar a conversa", action: "setValue", args: ["@Revisor corrija o primeiro"] },
      { ref: "Enviar ao agent", action: "press" },
    ],
  });
  expect(result.ok, result.error?.message).toBe(true);
  await waitFor(() =>
    expect(runBot).toHaveBeenCalledWith("b1", {
      prompt: "corrija o primeiro", source: "manual", parent_id: base.id, context: false, continue_id: done.id,
    }),
  );
});

test("no chat novo, o @ lista os bots e a menção abre a conversa com o pedido ao bot como subtarefa dela", async () => {
  vi.spyOn(api, "taskTree").mockResolvedValue([base]);
  const created: Task = { ...base, chat: true };
  const submit = vi.spyOn(api, "submit").mockResolvedValue(created);
  const runBot = vi.spyOn(api, "runBot").mockResolvedValue(run);
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={queryClient}>
      <RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: [`/chat?project=${project.id}`] }))} />
    </QueryClientProvider>,
  );
  const form = await screen.findByRole("form", { name: "Novo chat" });
  const message = within(form).getByRole("textbox", { name: "Mensagem" }) as HTMLTextAreaElement;
  await waitFor(() => expect(within(form).getByRole("combobox", { name: "Onde o chat roda" }).textContent).toContain("projeto"));
  fireEvent.focus(message);
  fireEvent.input(message, { target: { value: "@" } });
  const option = await screen.findByRole("option", { name: /Revisor/ });
  expect(option.closest("[role=group]")?.textContent).toContain("Bots");
  fireEvent.click(option);
  await waitFor(() => expect(message.value).toBe("@Revisor "));

  fireEvent.input(message, { target: { value: "@Revisor revise o diff" } });
  expect(await within(form).findByText("A conversa abre com um pedido ao Revisor, não ao agent. O resultado volta para ela.")).toBeTruthy();
  fireEvent.click(within(form).getByRole("button", { name: "Enviar" }));
  // A conversa abre com o aviso ao agent, e o pedido vai ao bot como subtarefa dela, sem contexto.
  await waitFor(() => expect(submit).toHaveBeenCalledWith(expect.objectContaining({
    chat: true,
    cwd: project.path,
    prompt: expect.stringMatching(/^Pedi ao bot Revisor: revise o diff\n\n.*Não faça o pedido você mesmo/s),
  })));
  await waitFor(() => expect(runBot).toHaveBeenCalledWith("b1", {
    prompt: "revise o diff", source: "manual", parent_id: created.id, context: false, client_ref: `ask-${created.id}`,
  }));
  await waitFor(() => expect(screen.queryByRole("form", { name: "Novo chat" })).toBeNull());
});

test("no chat novo, a menção com anexo não abre a conversa", async () => {
  const submit = vi.spyOn(api, "submit").mockResolvedValue(base);
  vi.spyOn(api, "uploadPendingAttachment").mockResolvedValue({ name: "abc.png", path: "/dados/pending/abc.png", mime: "image/png" });
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={queryClient}>
      <RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: [`/chat?project=${project.id}`] }))} />
    </QueryClientProvider>,
  );
  const form = await screen.findByRole("form", { name: "Novo chat" });
  const message = within(form).getByRole("textbox", { name: "Mensagem" });
  fireEvent.focus(message);
  fireEvent.change(form.querySelector<HTMLInputElement>('input[type="file"]')!, { target: { files: [new File(["x"], "tela.png", { type: "image/png" })] } });
  expect(await within(form).findByRole("button", { name: "Tirar tela.png" })).toBeTruthy();
  fireEvent.input(message, { target: { value: "@Revisor revise o diff" } });
  await within(form).findByText(/A conversa abre com um pedido ao Revisor/);
  fireEvent.click(within(form).getByRole("button", { name: "Enviar" }));
  expect(await within(form).findByText("Anexos não vão ao bot: envie o pedido só com texto.")).toBeTruthy();
  expect(submit).not.toHaveBeenCalled();
});

/** O que o daemon devolve de uma referência. */
const read = (text: string): MessageReference => ({ kind: "other", label: "", text });

async function pickReference(name: string) {
  fireEvent.click(screen.getByRole("button", { name: "Adicionar à mensagem" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Inserir referência" }));
  fireEvent.click(await screen.findByRole("option", { name }));
  await waitFor(() => expect(screen.queryByRole("combobox", { name: "Buscar referências" })).toBeNull());
  // O campo recebe o foco ao fechar o menu e de novo no quadro seguinte, com o cursor no lugar. Sem esperar o segundo, ele
  // chega depois do próximo clique e fecha o que esse clique abriu.
  await new Promise((resolve) => requestAnimationFrame(resolve));
  await waitFor(() => expect(document.activeElement).toBe(field()));
}

test("o contexto do Git tem prévia, pode ser removido e é atualizado ao enviar", async () => {
  vi.spyOn(api, "taskTree").mockResolvedValue([base]);
  const resolve = vi.spyOn(api, "resolveContext")
    .mockResolvedValueOnce({ items: [read("estado anterior")] })
    .mockResolvedValue({ items: [read("estado atual")] });
  const sent = vi.spyOn(api, "sendMessage").mockResolvedValue(base);
  renderTask();
  await screen.findByText("Há um arquivo.", { selector: "p" });
  await pickReference("Alterações do Git");
  expect(resolve).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Remover Alterações do Git" }));
  expect(screen.queryByRole("button", { name: "Ver prévia de Alterações do Git" })).toBeNull();
  await pickReference("Alterações do Git");
  const preview = screen.getByRole("button", { name: "Ver prévia de Alterações do Git" });
  fireEvent.click(preview);
  await screen.findByText("estado anterior");
  fireEvent.click(preview);
  const result = await agent.act({ steps: [
    { ref: "Continuar a conversa", action: "setValue", args: ["analise"] },
    { ref: "Enviar ao agent", action: "press" },
  ] });
  expect(result.ok, result.error?.message).toBe(true);
  await waitFor(() => expect(sent).toHaveBeenCalled());
  expect(resolve).toHaveBeenCalledTimes(2);
  expect(resolve).toHaveBeenLastCalledWith("p1", [{ kind: "git" }], { taskId: base.id, lang: undefined });
  expect(sent.mock.calls[0][1]).toBe("analise");
  expect(sent.mock.calls[0][2]).toMatchObject({ parts: [{ type: "reference", ...read("estado atual") }] });
  await waitFor(() => expect(screen.queryByRole("button", { name: "Remover Alterações do Git" })).toBeNull());
});

test("falha ao buscar o contexto de uma conversa preserva mensagem e referência", async () => {
  const chat = { ...base, id: "outra", chat: true, title: "Conversa sobre revisão" };
  vi.mocked(api.tasks).mockImplementation(async (_, __, filter) => filter?.chat === "all" && filter.project === project.id ? [base, chat] : [base]);
  vi.spyOn(api, "taskTree").mockResolvedValue([base]);
  const resolve = vi.spyOn(api, "resolveContext").mockRejectedValue(new Error("indisponível"));
  const sent = vi.spyOn(api, "sendMessage").mockResolvedValue(base);
  renderTask();
  await screen.findByText("Há um arquivo.", { selector: "p" });
  await pickReference("Conversa sobre revisão");
  const result = await agent.act({ steps: [
    { ref: "Continuar a conversa", action: "setValue", args: ["continue"] },
    { ref: "Enviar ao agent", action: "press" },
  ] });
  expect(result.ok, result.error?.message).toBe(true);
  await screen.findByText(/Não foi possível carregar o contexto/);
  expect(resolve).toHaveBeenCalledWith("p1", [{ kind: "task", id: chat.id }], { taskId: base.id, lang: undefined });
  expect(sent).not.toHaveBeenCalled();
  expect(field().value).toBe("continue");
  expect(screen.getByRole("button", { name: "Remover Conversa sobre revisão" })).toBeTruthy();
});

test.each([false, true])("no chat novo, @ no cursor adiciona a tarefa, que vai à parte do texto (ao bot: %s)", async (bot) => {
  const submit = vi.spyOn(api, "submit").mockResolvedValue({ ...base, chat: true });
  const resolve = vi.spyOn(api, "resolveContext").mockResolvedValue({ items: [read("pedido anterior")] });
  const runBot = vi.spyOn(api, "runBot").mockResolvedValue(run);
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={queryClient}>
      <RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: [`/chat?project=${project.id}`] }))} />
    </QueryClientProvider>,
  );
  const form = await screen.findByRole("form", { name: "Novo chat" });
  const message = within(form).getByRole("textbox", { name: "Mensagem" }) as HTMLTextAreaElement;
  await waitFor(() => expect(within(form).getByRole("combobox", { name: "Onde o chat roda" }).textContent).toContain("projeto"));
  fireEvent.focus(message);
  fireEvent.input(message, { target: { value: "@" } });
  fireEvent.click(await screen.findByRole("option", { name: base.prompt }));
  await waitFor(() => expect(message.value).toBe(""));
  const parts = [{ type: "reference", ...read("pedido anterior") }];
  fireEvent.input(message, { target: { value: bot ? "@Revisor confira" : "continue" } });
  if (bot) await within(form).findByText(/A conversa abre com um pedido ao Revisor/);
  fireEvent.click(within(form).getByRole("button", { name: "Enviar" }));
  await waitFor(() => expect(submit).toHaveBeenCalledOnce());
  expect(resolve).toHaveBeenCalledWith(project.id, [{ kind: "task", id: base.id }], { taskId: undefined, lang: undefined });
  if (bot) {
    await waitFor(() => expect(runBot).toHaveBeenCalledWith("b1", expect.objectContaining({ prompt: "confira", parts })));
  } else {
    expect(submit).toHaveBeenCalledWith(expect.objectContaining({ prompt: "continue", parts }));
    expect(runBot).not.toHaveBeenCalled();
  }
});

test("combina tarefa e Git na ordem de seleção sem repetir referências", async () => {
  const task = { ...base, id: "anterior", title: "Revisar logs" };
  vi.mocked(api.tasks).mockImplementation(async (_, __, filter) => filter?.chat === "all" ? [base, task] : [base]);
  vi.spyOn(api, "taskTree").mockResolvedValue([base]);
  const resolve = vi.spyOn(api, "resolveContext").mockResolvedValue({ items: [read("Resposta anterior"), read("Branch atual")] });
  const sent = vi.spyOn(api, "sendMessage").mockResolvedValue(base);
  renderTask();
  await screen.findByText("Há um arquivo.", { selector: "p" });
  await pickReference("Revisar logs");
  await pickReference("Alterações do Git");
  await pickReference("Revisar logs");
  expect(screen.getAllByRole("button", { name: "Remover Revisar logs" })).toHaveLength(1);
  const result = await agent.act({ steps: [
    { ref: "Continuar a conversa", action: "setValue", args: ["compare"] },
    { ref: "Enviar ao agent", action: "press" },
  ] });
  expect(result.ok, result.error?.message).toBe(true);
  await waitFor(() => expect(sent).toHaveBeenCalled());
  expect(resolve).toHaveBeenCalledWith(project.id, [{ kind: "task", id: task.id }, { kind: "git" }], { taskId: base.id, lang: undefined });
  expect(sent.mock.calls[0][1]).toBe("compare");
  expect(sent.mock.calls[0][2]?.parts).toEqual(["Resposta anterior", "Branch atual"].map((text) => ({ type: "reference", ...read(text) })));
});

test.each([true, false])("workspace oferece só vizinhos diretos e revisa o trecho se mudou (mudou: %s)", async (changed) => {
  vi.spyOn(api, "taskTree").mockResolvedValue([base]);
  vi.mocked(api.projects).mockResolvedValue([project, { ...project, id: "api", name: "API Loja", path: "/api" },
    { ...project, id: "other", name: "Sem vínculo", path: "/other" }]);
  vi.spyOn(api, "workspaces").mockResolvedValue([{
    id: "loja", name: "Loja", instructions: "", defaults: {}, connections: [], skills: [], shared_folders: false, paused: false,
    projects: [project.id, "api"], primary_for: [], revision: 1,
  }]);
  const resolve = vi.spyOn(api, "resolveContext")
    .mockResolvedValueOnce({ items: [read(changed ? "versão original" : "contrato novo")] })
    .mockResolvedValue({ items: [read("contrato novo")] });
  const sent = vi.spyOn(api, "sendMessage").mockResolvedValue(base);
  renderTask();
  await screen.findByText("Há um arquivo.", { selector: "p" });
  fireEvent.click(screen.getByRole("button", { name: "Adicionar à mensagem" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Inserir referência" }));
  expect(screen.queryByRole("option", { name: /Sem vínculo/ })).toBeNull();
  fireEvent.click(await screen.findByRole("option", { name: /API Loja/ }));
  fireEvent.click(await screen.findByRole("option", { name: /API Loja · README.md/ }));
  // A seleção devolve o foco ao campo no quadro seguinte, ao fechar o seletor.
  await waitFor(() => expect(document.activeElement).toBe(field()));
  fireEvent.click(await screen.findByRole("button", { name: "Ver prévia de API Loja · README.md" }));
  await screen.findByText(changed ? "versão original" : "contrato novo");
  fireEvent.click(screen.getByRole("button", { name: "Ver prévia de API Loja · README.md" }));
  await agent.act({ steps: [
    { ref: "Continuar a conversa", action: "setValue", args: ["compare"] },
    { ref: "Enviar ao agent", action: "press" },
  ] });
  if (changed) {
    await screen.findByText("contrato novo");
    expect(sent).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Enviar ao agent" }));
  }
  expect(resolve).toHaveBeenLastCalledWith(project.id, [{ kind: "project_file", projectId: "api", path: "README.md" }], { taskId: base.id, lang: undefined });
  await waitFor(() => expect(sent).toHaveBeenCalledTimes(1));
  expect(sent.mock.calls[0][2]?.parts).toEqual([{ type: "reference", ...read("contrato novo") }]);
});

test("descartar as mudanças do bot só apaga a worktree depois da confirmação", async () => {
  const done: Task = {
    ...run, status: "review",
    worktree: { state: "active", path: "/wt/bot", dir: "/wt/bot", branch: "av/bot", base_commit: "abc", repo: "/home/dev/projeto" } as unknown as Task["worktree"],
  };
  vi.spyOn(api, "taskTree").mockResolvedValue([base, done]);
  const discard = vi.spyOn(api, "discardWorktree").mockResolvedValue(done);
  renderTask();
  const card = within(await screen.findByRole("article", { name: "Pedido ao Revisor" }));
  fireEvent.click(card.getByRole("button", { name: "Descartar as mudanças" }));
  let sure = within(await screen.findByRole("alertdialog", { name: "Descartar estas mudanças?" }));
  expect(sure.getByText(/av\/bot/)).toBeTruthy();
  fireEvent.click(sure.getByRole("button", { name: "Cancelar" }));
  await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
  expect(discard).not.toHaveBeenCalled();

  fireEvent.click(card.getByRole("button", { name: "Descartar as mudanças" }));
  sure = within(await screen.findByRole("alertdialog", { name: "Descartar estas mudanças?" }));
  fireEvent.click(sure.getByRole("button", { name: "Descartar" }));
  await waitFor(() => expect(discard).toHaveBeenCalledTimes(1));
  expect(discard.mock.calls[0][0]).toBe(done.id);
});
