import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { toast } from "@ui-sdk/react/toast";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { MachineCatalog, RemoteTask } from "@/api";
import { Notifications } from "@/components/Notifications";
import { remoteKeys } from "@/lib/daemon/cache";
import { upsertRemote } from "@/lib/daemon/remote";
import { queuedThere } from "@/lib/remote-tasks";
import { remoteSpec, type RemoteFields } from "@/lib/remote-delegate";
import { createAppRouter } from "@/router";
import { FakeSocket, MACHINE, PROJECT, REMOTE, Refusal, copy, fakeDaemon, machine, overview, remoteTask, said } from "@/test/remote";

const catalog = (patch: Partial<MachineCatalog["catalog"]> = {}, online = true): MachineCatalog => ({
  machine_id: MACHINE, online, fetched_at: "2026-12-30T10:00:00Z",
  catalog: {
    projects: [{ id: PROJECT, name: "site", git: false, permissions: [], full: false }, { id: "p-livre", name: "livre", git: true, permissions: [], full: true }],
    agents: [{ kind: "codex", label: "Codex", models: [{ id: "gpt-x", label: "GPT X", efforts: ["high"] }], accounts: [{ id: "work", label: "Trabalho" }] }],
    presets: [], ...patch,
  },
});

beforeEach(() => localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false, textAnimation: "off", autonomy: "full", notifyChannel: "app" })));
afterEach(() => {
  toast.dismiss();
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function open(path = "/") {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [path] }));
  return { router, client, ...render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>) };
}
const conversation = `/machines/${MACHINE}/tasks/${REMOTE}`;
const send = (kind: string, data?: unknown) => act(async () => FakeSocket.send(kind, data));

async function newTask() {
  const trigger = await screen.findByRole("button", { name: "Novo trabalho" });
  await waitFor(() => expect(trigger).toHaveProperty("disabled", false));
  fireEvent.click(trigger);
  fireEvent.click(await screen.findByRole("menuitem", { name: "Delegar tarefa" }));
  return within(await screen.findByRole("dialog", { name: "Delegar tarefa" }));
}
const pick = async (dialog: ReturnType<typeof within>, field: string, option: RegExp | string) => {
  fireEvent.click(dialog.getByRole("combobox", { name: field }));
  fireEvent.click(await screen.findByRole("option", { name: option }));
};
const local = [{ id: "p1", name: "app", path: "/projetos/app", created_at: "2026-11-24T00:00:00Z" }];

test("sem nenhuma máquina, nada novo aparece em Nova tarefa nem na lateral", async () => {
  fakeDaemon({ "GET /machines": overview({ machines: [] }), "GET /projects": local });
  open();
  const dialog = await newTask();
  expect(dialog.getByRole("combobox", { name: "Projeto" })).toBeTruthy();
  expect(dialog.queryByRole("combobox", { name: "Máquina" })).toBeNull();
  expect(screen.queryByRole("region", { name: /Tarefas de/ })).toBeNull();
});

test("Nova tarefa em outra máquina: o catálogo dela, leitura fixa com motivo e sem o que não vale lá", async () => {
  const daemon = fakeDaemon({
    "GET /projects": local, [`GET /machines/${MACHINE}/catalog`]: catalog(), "POST /remote-tasks": () => remoteTask({ delivery: "sent", task: undefined }),
  });
  const { router } = open();
  const dialog = await newTask();
  await pick(dialog, "Máquina", /servidor/);
  // Com mais de um projeto, nenhum é escolhido por conta própria.
  fireEvent.input(await dialog.findByRole("textbox", { name: "Instruções" }), { target: { value: "corrija o login" } });
  expect(await dialog.findByText("Escolha um dos projetos que servidor libera.")).toBeTruthy();
  expect(dialog.getByRole("button", { name: "Delegar" })).toHaveProperty("disabled", true);
  await pick(dialog, "Projeto", "site");
  expect(await dialog.findByText(/só aceita tarefas de leitura/)).toBeTruthy();
  expect(dialog.getByRole("switch", { name: /worktree/i })).toHaveProperty("disabled", true);
  expect(dialog.queryByRole("button", { name: /Anexar/ })).toBeNull();
  expect(dialog.queryByText("Mais opções")).toBeNull();
  await pick(dialog, "Agent", "Codex");
  await pick(dialog, "Conta", "Trabalho");
  await pick(dialog, "Modelo", "GPT X");
  fireEvent.click(dialog.getByRole("button", { name: "Delegar" }));
  await waitFor(() => expect(router.state.location.pathname).toBe(conversation));
  const body = daemon.sent("POST", "/remote-tasks")[0]?.body;
  expect(body).toEqual({
    id: expect.stringMatching(/^[0-9a-f-]{36}$/), machine_id: MACHINE,
    spec: { project_id: PROJECT, prompt: "corrija o login", agent: "codex", account: "work", model: "gpt-x", autonomy: "read_only", isolated: false },
  });
  expect(daemon.sent("POST", "/tasks")).toEqual([]);
  expect(JSON.parse(localStorage.getItem("av.lastMachine")!)).toEqual({ machine: MACHINE, project: PROJECT });
});

test("o que saiu do catálogo não vai no pedido, e o projeto que sumiu não vira outro", () => {
  const { catalog: offer } = catalog();
  const fields: RemoteFields = { projectId: PROJECT, agent: "codex", presetId: "velho", account: "velha", model: "velho", effort: "high", autonomy: "full", isolated: true };
  expect(remoteSpec(fields, offer, "oi")).toEqual({ project_id: PROJECT, prompt: "oi", agent: "codex", autonomy: "read_only", isolated: false });
  expect(remoteSpec({ ...fields, projectId: "sumiu" }, offer, "oi")).toBeNull();
  expect(remoteSpec({ ...fields, projectId: "sumiu" }, { ...offer, projects: offer.projects.slice(0, 1) }, "oi")).toBeNull();
});

test("uma resposta atrasada não leva a tarefa de volta ao passado", () => {
  const qc = new QueryClient();
  const now = remoteTask({ last_seq: 9, task: copy({ status: "completed" }) });
  qc.setQueryData(remoteKeys.tasks, [now]);
  upsertRemote(qc, remoteTask({ last_seq: 4 }), true);
  expect(qc.getQueryData(remoteKeys.tasks)).toEqual([now]);
});

test("com a máquina fora do ar dá para enviar, e repetir depois de perder a resposta usa o mesmo id", async () => {
  let lost = true;
  const daemon = fakeDaemon({
    "GET /machines": overview({ machines: [machine({ connected: false })] }), [`GET /machines/${MACHINE}/catalog`]: catalog({}, false),
    "POST /remote-tasks": () => {
      if (lost) { lost = false; throw new TypeError("Failed to fetch"); }
      return remoteTask({ delivery: "waiting", task: undefined, online: false });
    },
  });
  localStorage.setItem("av.lastMachine", JSON.stringify({ machine: MACHINE, project: "p-livre" }));
  open();
  const dialog = await newTask();
  expect(await dialog.findByText(/a tarefa espera aqui e começa quando a máquina voltar/)).toBeTruthy();
  // O projeto lembrado aceita acesso total, e a preferência do usuário vale.
  await waitFor(() => expect(dialog.getByRole("combobox", { name: "Projeto" }).textContent).toContain("livre"));
  fireEvent.input(dialog.getByRole("textbox", { name: "Instruções" }), { target: { value: "oi" } });
  fireEvent.click(dialog.getByRole("button", { name: "Enviar e esperar" }));
  await waitFor(() => expect(daemon.sent("POST", "/remote-tasks")).toHaveLength(1));
  await waitFor(() => expect(dialog.getByRole("button", { name: "Enviar e esperar" })).toHaveProperty("disabled", false));
  fireEvent.click(dialog.getByRole("button", { name: "Enviar e esperar" }));
  await waitFor(() => expect(daemon.sent("POST", "/remote-tasks")).toHaveLength(2));
  const [first, second] = daemon.sent("POST", "/remote-tasks");
  expect(second!.body).toEqual(first!.body);
  expect(first!.body).toMatchObject({ spec: { autonomy: "full" } });
});

test("a lateral e a tabela mostram as tarefas da máquina com o estado de cada uma", async () => {
  const id = (n: number) => `bbbbbbbb-0000-4000-8000-00000000000${n}`;
  const pending = (n: number, patch: Partial<RemoteTask>) => remoteTask({ id: id(n), task: undefined, ...patch });
  fakeDaemon({ "GET /remote-tasks": [
    pending(3, { delivery: "waiting" }), pending(4, { delivery: "rejected", error: "o projeto não está liberado" }), pending(5, { delivery: "unsure" }),
    remoteTask({ id: id(6), online: false, task: copy({ id: id(6) }) }),
  ] });
  open("/tasks");
  const sidebar = within(await screen.findByRole("region", { name: "Tarefas de servidor" }));
  const table = within(await screen.findByRole("table", { name: "Todas as tarefas" }));
  for (const place of [sidebar, table]) {
    expect(await place.findByText("Aguardando a máquina")).toBeTruthy();
    expect(place.getByText("Recusada")).toBeTruthy();
    expect(place.getByText("o projeto não está liberado")).toBeTruthy();
    expect(place.getByText("Não sabemos se chegou")).toBeTruthy();
    expect(place.getByText(/Sem contato desde/)).toBeTruthy();
  }
  expect(table.getAllByText("servidor · site")).toHaveLength(4);
});

test("a conversa segue ao vivo, busca só o que falta e não repete eventos nem usa as rotas locais", async () => {
  const log = [said(1, "corrija o login", "user_message"), said(2, "Lendo o código.")];
  const daemon = fakeDaemon({
    "GET /remote-tasks": () => [remoteTask({ last_seq: log.length })],
    [`GET /remote-tasks/${REMOTE}/events`]: ({ path }: { path: string }) => log.filter((e) => e.seq > Number(/after=(\d+)/.exec(path)?.[1] ?? 0)),
  });
  open(conversation);
  expect(await screen.findByText("Lendo o código.")).toBeTruthy();
  await send("remote_task_partial", { task_id: REMOTE, seq: 2, thinking: false, text: "Achei o erro" });
  expect(await screen.findByText("Achei o erro")).toBeTruthy();

  log.push(said(3, "Achei o erro no cookie."));
  await send("remote_task_events", { id: REMOTE, events: [said(3, "Achei o erro no cookie.")] });
  await send("remote_task_events", { id: REMOTE, events: [said(3, "Achei o erro no cookie.")] });
  expect(await screen.findAllByText("Achei o erro no cookie.")).toHaveLength(1);

  // Um aviso perdido: o 4 só vem pela busca a partir do 3.
  log.push(said(4, "Mudei o teste."), said(5, "Tudo passa."));
  await send("remote_task_events", { id: REMOTE, events: [said(5, "Tudo passa.")] });
  expect(await screen.findByText("Mudei o teste.")).toBeTruthy();
  expect(screen.getAllByText("Tudo passa.")).toHaveLength(1);
  expect(daemon.calls.some((call) => call.path === `/remote-tasks/${REMOTE}/events?after=3`)).toBe(true);

  // Reconectar também parte do último evento, sem reler a conversa.
  log.push(said(6, "Terminei."));
  await act(async () => FakeSocket.last.onopen?.());
  expect(await screen.findByText("Terminei.")).toBeTruthy();
  expect(daemon.calls.some((call) => call.path === `/remote-tasks/${REMOTE}/events?after=5`)).toBe(true);
  expect(daemon.calls.filter((call) => call.path === `/remote-tasks/${REMOTE}/events`)).toHaveLength(1);
  expect(daemon.calls.filter((call) => call.path.startsWith(`/tasks/${REMOTE}`))).toEqual([]);
});

test("a mensagem que perdeu a resposta é repetida com o mesmo id; a recusada sai com outro", async () => {
  const answers: unknown[] = [new TypeError("rede"), new Refusal(409, "offline", "sem contato"), new Refusal(409, "machine_timeout", "não respondeu"), new Refusal(409, "denied", "não liberado"), remoteTask()];
  const daemon = fakeDaemon({
    "GET /remote-tasks": [remoteTask()], [`GET /remote-tasks/${REMOTE}/events`]: [],
    [`POST /remote-tasks/${REMOTE}/actions`]: () => { const answer = answers.shift(); if (answer instanceof TypeError) throw answer; return answer; },
  });
  open(conversation);
  const field = await screen.findByRole("textbox", { name: "Continuar a conversa" });
  for (let n = 1; n <= 5; n++) {
    if (n === 1) fireEvent.input(field, { target: { value: "rode os testes" } });
    await waitFor(() => expect(screen.getByRole("button", { name: "Enviar ao agent" })).toHaveProperty("disabled", false));
    fireEvent.click(screen.getByRole("button", { name: "Enviar ao agent" }));
    await waitFor(() => expect(daemon.sent("POST", `/remote-tasks/${REMOTE}/actions`)).toHaveLength(n));
    // A que falhou volta ao campo.
    if (n < 5) await waitFor(() => expect((field as HTMLTextAreaElement).value).toBe("rode os testes"));
  }
  const ids = daemon.sent("POST", `/remote-tasks/${REMOTE}/actions`).map((call) => (call.body as { id: string }).id);
  expect(new Set(ids.slice(0, 4)).size).toBe(1);
  expect(ids[4]).not.toBe(ids[3]);
  expect(daemon.sent("POST", `/remote-tasks/${REMOTE}/actions`)[0]!.body).toMatchObject({ action: { type: "message", text: "rode os testes" } });
});

const worktree = { repo: "/srv/site", name: "w", path: "/srv/w", dir: "/srv/w", branch: "av/w", base: "abc", state: "active" } as never;

test("fora do ar: a mensagem espera e se retira; revisar e publicar ficam desabilitados com o motivo", async () => {
  const waiting = { id: "a1", action: { type: "message" as const, text: "e os testes?" }, created_at: "2026-12-30T10:01:00Z" };
  const remote = remoteTask({ online: false, pending: [waiting], task: copy({ status: "review", worktree }) });
  const daemon = fakeDaemon({
    "GET /remote-tasks": [remote], [`GET /remote-tasks/${REMOTE}/events`]: [], [`DELETE /remote-tasks/${REMOTE}/actions/a1`]: { ...remote, pending: [] },
  });
  open(conversation);
  expect(await screen.findByText(/Sem contato com servidor/)).toBeTruthy();
  for (const name of ["Revisar mudanças", "Publicar PR"]) {
    const button = screen.getByRole("button", { name });
    expect(button).toHaveProperty("disabled", true);
    expect(button.title).toContain("sem contato");
  }
  expect(screen.getByRole("textbox", { name: "Continuar a conversa" })).toHaveProperty("disabled", false);
  const list = within(screen.getByRole("region", { name: "1 pedido à espera de servidor" }));
  expect(list.getByText("e os testes?")).toBeTruthy();
  fireEvent.click(list.getByRole("button", { name: "Retirar" }));
  await waitFor(() => expect(screen.queryByText("e os testes?")).toBeNull());
  expect(daemon.sent("DELETE", `/remote-tasks/${REMOTE}/actions/a1`)).toHaveLength(1);
});

test("só oferece o que o projeto libera", async () => {
  fakeDaemon({ "GET /remote-tasks": [remoteTask({ permissions: ["review"], task: copy({ status: "review", worktree }) })], [`GET /remote-tasks/${REMOTE}/events`]: [],
    [`GET /remote-tasks/${REMOTE}/review`]: { truncated: true, review: { files: [{ path: "a.ts", change: "modified", additions: 1, deletions: 0, binary: false, truncated: false, patch: "@@ -1 +1 @@\n+a" }], omitted: 0, additions: 1, deletions: 0, target_branch: "main" } } });
  open(conversation);
  expect(await screen.findByText(/não libera conversar neste projeto/)).toBeTruthy();
  expect(screen.getByRole("textbox", { name: "Continuar a conversa" })).toHaveProperty("disabled", true);
  expect(screen.getByRole("button", { name: "Publicar PR" })).toHaveProperty("disabled", true);
  fireEvent.click(screen.getByRole("button", { name: "Revisar mudanças" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Revisão em servidor" }));
  expect(await dialog.findByText("a.ts")).toBeTruthy();
  expect(dialog.getByText(/ficou de fora pelo tamanho/)).toBeTruthy();
  expect(dialog.getByText(/não libera mesclar nem descartar/)).toBeTruthy();
  for (const name of ["Mesclar em main", "Descartar"]) expect(dialog.getByRole("button", { name })).toHaveProperty("disabled", true);
});

test("publicar que tiraria commits de fora do PR só se repete com a confirmação", async () => {
  const remote = remoteTask({ task: copy({ status: "review", worktree }) });
  const answers = [new Refusal(409, "publish_warn", "o branch tem commits que não saíram daqui"), remote];
  const path = `/remote-tasks/${REMOTE}/actions`;
  const daemon = fakeDaemon({ "GET /remote-tasks": [remote], [`GET /remote-tasks/${REMOTE}/events`]: [], [`POST ${path}`]: () => answers.shift() });
  open(conversation);
  fireEvent.click(await screen.findByRole("button", { name: "Publicar PR" }));
  fireEvent.click(within(await screen.findByRole("dialog", { name: "Publicar PR" })).getByRole("button", { name: "Publicar PR" }));
  const confirm = within(await screen.findByRole("alertdialog", { name: "Refazer o branch do pull request?" }));
  expect(confirm.getByText("o branch tem commits que não saíram daqui")).toBeTruthy();
  expect(daemon.sent("POST", path).map((c) => c.body)).toMatchObject([{ action: { type: "publish", rebuild: false } }]);
  fireEvent.click(confirm.getByRole("button", { name: "Refazer o branch" }));
  await waitFor(() => expect(daemon.sent("POST", path)).toHaveLength(2));
  expect(daemon.sent("POST", path)[1]!.body).toMatchObject({ action: { type: "publish", rebuild: true } });
});

test("o texto grande demais volta ao campo com o erro", async () => {
  fakeDaemon({ "GET /remote-tasks": [remoteTask()], [`GET /remote-tasks/${REMOTE}/events`]: [],
    [`POST /remote-tasks/${REMOTE}/actions`]: new Refusal(400, "invalid", "a mensagem passa de 384 KiB") });
  open(conversation);
  const field = await screen.findByRole("textbox", { name: "Continuar a conversa" });
  fireEvent.input(field, { target: { value: "um texto enorme" } });
  fireEvent.click(screen.getByRole("button", { name: "Enviar ao agent" }));
  expect(await screen.findByText("a mensagem passa de 384 KiB")).toBeTruthy();
  expect((field as HTMLTextAreaElement).value).toBe("um texto enorme");
});

test("a pergunta se responde pela ação da máquina", async () => {
  const question = { number: 2, text: "Qual banco?", options: ["Postgres", "SQLite"], state: "open", created_at: "2026-12-30T10:00:00Z" } as never;
  const remote = remoteTask({ task: copy({ status: "completed", questions: [question] }) });
  const daemon = fakeDaemon({ "GET /remote-tasks": [remote], [`GET /remote-tasks/${REMOTE}/events`]: [], [`POST /remote-tasks/${REMOTE}/actions`]: remote });
  open(conversation);
  const card = within(await screen.findByRole("region", { name: /Pergunta #2/ }));
  expect(card.queryByRole("button", { name: /Ignorar/ })).toBeNull();
  fireEvent.click(card.getByRole("button", { name: /SQLite/ }));
  await waitFor(() => expect(daemon.sent("POST", `/remote-tasks/${REMOTE}/actions`)[0]?.body).toMatchObject({ action: { type: "answer", number: 2, option: "B" } }));
});

test("sem saber se chegou, as duas saídas; com a máquina removida, só leitura", async () => {
  const unsure = remoteTask({ delivery: "unsure", task: undefined });
  const daemon = fakeDaemon({ "GET /remote-tasks": () => [unsure], [`GET /remote-tasks/${REMOTE}/events`]: [], [`POST /remote-tasks/${REMOTE}/resolve`]: unsure });
  open(conversation);
  fireEvent.click(await screen.findByRole("button", { name: "Enviar de novo" }));
  await waitFor(() => expect(daemon.sent("POST", `/remote-tasks/${REMOTE}/resolve`).map((c) => c.body)).toEqual([{ resend: true }]));
  await waitFor(() => expect(screen.getByRole("button", { name: "Encerrar sem enviar" })).toHaveProperty("disabled", false));
  fireEvent.click(screen.getByRole("button", { name: "Encerrar sem enviar" }));
  await waitFor(() => expect(daemon.sent("POST", `/remote-tasks/${REMOTE}/resolve`).at(-1)?.body).toEqual({ resend: false }));

  await send("remote_task_updated", remoteTask({ detached: true, online: false }));
  expect(await screen.findByText(/foi removida daqui/)).toBeTruthy();
  expect(screen.getByRole("textbox", { name: "Continuar a conversa" })).toHaveProperty("disabled", true);
  expect(screen.queryByRole("button", { name: "Cancelar" })).toBeNull();
});

test("apagar só a cópia daqui manda force e tira a tarefa da tela", async () => {
  const daemon = fakeDaemon({ "GET /remote-tasks": [remoteTask()], [`GET /remote-tasks/${REMOTE}/events`]: [], [`DELETE /remote-tasks/${REMOTE}`]: null });
  const { router } = open(conversation);
  fireEvent.click(await screen.findByRole("button", { name: "Apagar" }));
  const dialog = within(await screen.findByRole("alertdialog"));
  fireEvent.click(dialog.getByRole("checkbox"));
  fireEvent.click(dialog.getByRole("button", { name: "Apagar" }));
  await waitFor(() => expect(router.state.location.pathname).toBe("/"));
  expect(daemon.calls.find((call) => call.method === "DELETE")?.path).toBe(`/remote-tasks/${REMOTE}?force=true`);
  expect(screen.queryByRole("region", { name: "Tarefas de servidor" })).toBeNull();
});

test("o fim avisa uma vez, com o nome da máquina, e não de novo ao reconectar, repetir ou abrir o app", async () => {
  const done = remoteTask({ last_seq: 4, task: copy({ status: "completed", finished_at: "2026-12-30T11:00:00Z", summary: "Login corrigido." }) });
  let list = [remoteTask()];
  fakeDaemon({ "GET /remote-tasks": () => list });
  const success = vi.spyOn(toast, "success");
  const info = vi.spyOn(toast, "info");
  const first = open();
  await screen.findByRole("region", { name: "Tarefas de servidor" });
  await send("remote_task_updated", done);
  expect(success).toHaveBeenCalledTimes(1);
  expect(success.mock.calls[0]![0]).toContain("servidor · site");

  list = [done];
  await act(async () => FakeSocket.last.onopen?.());
  await send("remote_task_updated", done);
  // A sincronização pode repetir um estado antigo antes do fim que já foi contado.
  await send("remote_task_updated", remoteTask());
  await send("remote_task_updated", done);
  expect(success).toHaveBeenCalledTimes(1);

  first.unmount();
  open();
  await screen.findByRole("region", { name: "Tarefas de servidor" });
  await send("remote_task_updated", done);
  expect(success).toHaveBeenCalledTimes(1);
  expect(info).not.toHaveBeenCalled();
});

test("a pergunta avisa e a preferência desligada cala o aviso", async () => {
  fakeDaemon({ "GET /remote-tasks": [remoteTask()] });
  const info = vi.spyOn(toast, "info");
  const error = vi.spyOn(toast, "error");
  open();
  await screen.findByRole("region", { name: "Tarefas de servidor" });
  const asking = remoteTask({ task: copy({ questions: [{ number: 1, text: "Sigo?", options: [], state: "open", created_at: "2026-12-30T10:00:00Z" } as never] }) });
  await send("remote_task_updated", asking);
  await send("remote_task_updated", asking);
  expect(info).toHaveBeenCalledTimes(1);
  expect(info.mock.calls[0]![1]).toMatchObject({ description: "Sigo?" });

  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", notifyFailed: false }));
  await send("remote_task_updated", remoteTask({ last_seq: 9, task: copy({ status: "failed", finished_at: "2026-12-30T11:00:00Z" }) }));
  expect(error).not.toHaveBeenCalled();
});

test("mesclar de novo depois do prazo da máquina repete o mesmo pedido, e não faz outro", async () => {
  const remote = remoteTask({ task: copy({ status: "review", worktree }) });
  const path = `/remote-tasks/${REMOTE}/actions`;
  const answers = [new Refusal(409, "machine_timeout", "servidor não respondeu a tempo"), remote];
  const daemon = fakeDaemon({ "GET /remote-tasks": [remote], [`GET /remote-tasks/${REMOTE}/events`]: [], [`POST ${path}`]: () => answers.shift(),
    [`GET /remote-tasks/${REMOTE}/review`]: { truncated: false, review: { files: [{ path: "a.ts", change: "modified", additions: 1, deletions: 0, binary: false, truncated: false, patch: "@@ -1 +1 @@\n+a" }], omitted: 0, additions: 1, deletions: 0, target_branch: "main" } } });
  open(conversation);
  fireEvent.click(await screen.findByRole("button", { name: "Revisar mudanças" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Revisão em servidor" }));
  await dialog.findByText("a.ts");
  for (const n of [1, 2]) {
    await waitFor(() => expect(dialog.getByRole("button", { name: "Mesclar em main" })).toHaveProperty("disabled", false));
    fireEvent.click(dialog.getByRole("button", { name: "Mesclar em main" }));
    fireEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Mesclar" }));
    await waitFor(() => expect(daemon.sent("POST", path)).toHaveLength(n));
    await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
  }
  const [first, second] = daemon.sent("POST", path);
  expect(first!.body).toMatchObject({ action: { type: "merge" } });
  expect(second!.body).toEqual(first!.body);
});

test("apagar com a máquina fora do ar espera por ela: a tarefa e o rascunho ficam até a confirmação", async () => {
  const offline = remoteTask({ online: false });
  let list = [offline];
  const daemon = fakeDaemon({ "GET /remote-tasks": () => list, [`GET /remote-tasks/${REMOTE}/events`]: [], [`DELETE /remote-tasks/${REMOTE}`]: () => {
    list = [{ ...offline, pending: [{ id: "d1", action: { type: "delete" }, created_at: "2026-12-30T10:01:00Z" }] }];
    return null;
  } });
  const info = vi.spyOn(toast, "info");
  const { router } = open(conversation);
  const field = await screen.findByRole("textbox", { name: "Continuar a conversa" }) as HTMLTextAreaElement;
  fireEvent.input(field, { target: { value: "um rascunho" } });
  fireEvent.click(screen.getByRole("button", { name: "Apagar" }));
  fireEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Apagar" }));
  const sidebar = within(await screen.findByRole("region", { name: "Tarefas de servidor" }));
  expect(await sidebar.findByText("Será apagada quando servidor voltar")).toBeTruthy();
  await waitFor(() => expect(info).toHaveBeenCalledWith("Será apagada quando servidor voltar"));
  expect(router.state.location.pathname).toBe(conversation);
  expect(field.value).toBe("um rascunho");
  expect(within(screen.getByRole("region", { name: "1 pedido à espera de servidor" })).getByText("Apagar a tarefa")).toBeTruthy();
  expect(daemon.calls.find((call) => call.method === "DELETE")?.path).toBe(`/remote-tasks/${REMOTE}`);

  list = [];
  await send("remote_task_deleted", REMOTE);
  await waitFor(() => expect(screen.queryByRole("region", { name: "Tarefas de servidor" })).toBeNull());
  expect(await screen.findByText("Esta tarefa não está mais aqui.")).toBeTruthy();
});

test("apagar o que não chegou à máquina tira a tarefa na hora", async () => {
  fakeDaemon({ "GET /remote-tasks": [remoteTask({ delivery: "unsure", task: undefined, online: false })], [`GET /remote-tasks/${REMOTE}/events`]: [], [`DELETE /remote-tasks/${REMOTE}`]: null });
  const { router } = open(conversation);
  fireEvent.click(await screen.findByRole("button", { name: "Apagar" }));
  const dialog = within(await screen.findByRole("alertdialog"));
  expect(dialog.queryByRole("checkbox")).toBeNull();
  fireEvent.click(dialog.getByRole("button", { name: "Apagar" }));
  await waitFor(() => expect(router.state.location.pathname).toBe("/"));
  expect(screen.queryByRole("region", { name: "Tarefas de servidor" })).toBeNull();
});

const other = (n: number, patch: Partial<RemoteTask> = {}) => {
  const id = `bbbbbbbb-0000-4000-8000-00000000001${n}`;
  return remoteTask({ id, ...patch, task: patch.task && { ...patch.task, id } });
};

test("os filtros da lateral contam as tarefas das outras máquinas, e o Início diz quantas esperam", async () => {
  fakeDaemon({ "GET /projects": local, "GET /remote-tasks": [other(1, { task: copy({ status: "failed" }) }), other(2, { task: copy({ status: "failed" }) }), other(3, { task: copy() })] });
  const { router } = open();
  const filters = within(await screen.findByRole("radiogroup", { name: "Filtrar tarefas" }));
  await waitFor(() => expect(filters.getByRole("radio", { name: "Falhas" }).textContent).toBe("Falhas2"));
  expect(filters.getByRole("radio", { name: "Todas" }).textContent).toBe("Todas3");
  expect(filters.getByRole("radio", { name: "Ativas" }).textContent).toBe("Ativas1");
  // Os números deste computador continuam só dele.
  const totals = within(await screen.findByRole("region", { name: "Agora" }));
  expect(screen.queryByText("Nada pendente")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Aguardando você" }));
  const inbox = within(await screen.findByRole("dialog", { name: "Aguardando você" }));
  expect(inbox.getByRole("link", { name: "2 tarefas em outras máquinas esperam você" })).toBeTruthy();
  expect(inbox.queryByText("Nada aguardando sua ação agora.")).toBeNull();
  fireEvent.click(totals.getByRole("link", { name: "2 tarefas em outras máquinas esperam você" }));
  await waitFor(() => expect(router.state.location).toMatchObject({ pathname: "/tasks", search: { status: "failed" } }));
  expect(within(await screen.findByRole("table", { name: "Todas as tarefas" })).getAllByText("servidor · site")).toHaveLength(2);
});

test("uma só à espera abre a conversa dela, e o que já foi pedido não espera mais ninguém", async () => {
  const unsure = other(1, { delivery: "unsure" });
  const answered = other(2, { task: copy({ status: "failed" }), pending: [{ id: "m", action: { type: "message", text: "de novo" }, created_at: "2026-12-30T10:01:00Z" }] });
  fakeDaemon({ "GET /projects": local, "GET /remote-tasks": [unsure, answered, other(3, { detached: true, online: false, task: copy({ status: "failed" }) })] });
  const { router } = open();
  fireEvent.click(await screen.findByRole("link", { name: "1 tarefa em outra máquina espera você" }));
  await waitFor(() => expect(router.state.location.pathname).toBe(`/machines/${MACHINE}/tasks/${unsure.id}`));
});

test("o aviso que junta vários fins leva às tarefas, onde as das outras máquinas aparecem", async () => {
  const running = [1, 2, 3].map((n) => other(n, { task: copy() }));
  fakeDaemon({ "GET /remote-tasks": running });
  const { router } = open();
  render(<Notifications />);
  await screen.findByRole("region", { name: "Tarefas de servidor" });
  for (const remote of running) await send("remote_task_updated", { ...remote, last_seq: 2, task: { ...remote.task!, status: "completed", finished_at: "2026-12-30T11:00:00Z" } });
  fireEvent.click(await screen.findByRole("button", { name: "Ver tarefas" }));
  await waitFor(() => expect(router.state.location.pathname).toBe("/tasks"));
});

test("enviar de novo leva à tarefa nova, e a antiga diz o que houve", async () => {
  const again = other(1, { delivery: "waiting" });
  const old = remoteTask({ delivery: "cancelled", task: undefined, error: "pedida de novo, num envio à parte" });
  let list = [remoteTask({ delivery: "unsure", task: undefined })];
  fakeDaemon({ "GET /remote-tasks": () => list, [`GET /remote-tasks/${REMOTE}/events`]: [], [`GET /remote-tasks/${again.id}/events`]: [],
    [`POST /remote-tasks/${REMOTE}/resolve`]: () => { list = [again, old]; return again; } });
  const { router } = open(conversation);
  fireEvent.click(await screen.findByRole("button", { name: "Enviar de novo" }));
  await waitFor(() => expect(router.state.location.pathname).toBe(`/machines/${MACHINE}/tasks/${again.id}`));
  await act(async () => { await router.navigate({ to: "/machines/$machineId/tasks/$remoteId", params: { machineId: MACHINE, remoteId: REMOTE } }); });
  expect(await screen.findByText("pedida de novo, num envio à parte")).toBeTruthy();
  expect(screen.getByText("Esta tarefa foi cancelada: não há conversa para continuar.")).toBeTruthy();
});

test("a recusada diz no campo por que não há conversa, e a cancelada sem motivo, que não chegou a sair", async () => {
  fakeDaemon({ "GET /remote-tasks": [remoteTask({ delivery: "rejected", task: undefined, error: "o projeto não está liberado" })], [`GET /remote-tasks/${REMOTE}/events`]: [] });
  open(conversation);
  expect(await screen.findByText("servidor recusou a tarefa: não há conversa para continuar. Ajuste o que falta lá e mande outra.")).toBeTruthy();
  await send("remote_task_updated", remoteTask({ delivery: "cancelled", task: undefined }));
  expect(await screen.findByText("Ela não chegou a sair para servidor.")).toBeTruthy();
});

const refusedMessage = { id: "r1", action: { type: "message" as const, text: "rode os testes" }, created_at: "2026-12-30T10:01:00Z", error: "a máquina foi removida deste central" };

test("com a máquina removida, a ação recusada se dispensa e não se repete, com o motivo à vista", async () => {
  const remote = remoteTask({ detached: true, online: false, permissions: [], pending: [refusedMessage] });
  const daemon = fakeDaemon({ "GET /remote-tasks": [remote], [`GET /remote-tasks/${REMOTE}/events`]: [], [`DELETE /remote-tasks/${REMOTE}/actions/r1`]: { ...remote, pending: [] } });
  open(conversation);
  const list = within(await screen.findByRole("region", { name: "1 pedido recusado" }));
  expect(list.getByRole("button", { name: "Tentar de novo" })).toHaveProperty("disabled", true);
  expect(list.getByText("A máquina foi removida: esta conversa é só para ler.")).toBeTruthy();
  fireEvent.click(list.getByRole("button", { name: "Dispensar" }));
  await waitFor(() => expect(screen.queryByText("rode os testes")).toBeNull());
  expect(daemon.sent("DELETE", `/remote-tasks/${REMOTE}/actions/r1`)).toHaveLength(1);

  await send("remote_task_updated", remoteTask({ detached: true, online: false, delivery: "unsure", task: undefined }));
  expect(await screen.findByRole("button", { name: "Enviar de novo" })).toHaveProperty("disabled", true);
  expect(screen.getByText("servidor foi removida: não há para onde enviar de novo.")).toBeTruthy();
});

test("o título separa o que espera do que foi recusado, e repetir um pedido de apagar não acusa erro", async () => {
  const waiting = { id: "a1", action: { type: "message" as const, text: "e agora?" }, created_at: "2026-12-30T10:02:00Z" };
  const remote = remoteTask({ pending: [waiting, { ...refusedMessage, action: { type: "delete" as const }, error: "a tarefa ainda está rodando" }] });
  const path = `/remote-tasks/${REMOTE}/actions`;
  // O daemon troca a recusada pela tentativa nova: a antiga já não está lá para dispensar.
  const daemon = fakeDaemon({ "GET /remote-tasks": [remote], [`GET /remote-tasks/${REMOTE}/events`]: [], [`POST ${path}`]: remote, [`DELETE ${path}/r1`]: new Refusal(404, "action_not_found", "nenhuma ação") });
  const error = vi.spyOn(toast, "error");
  open(conversation);
  const list = within(await screen.findByRole("region", { name: "1 pedido à espera de servidor · 1 pedido recusado" }));
  fireEvent.click(list.getByRole("button", { name: "Tentar de novo" }));
  await waitFor(() => expect(daemon.sent("DELETE", `${path}/r1`)).toHaveLength(1));
  await waitFor(() => expect(list.getByRole("button", { name: "Tentar de novo" })).toHaveProperty("disabled", false));
  expect(error).not.toHaveBeenCalled();
});

test("sem a permissão da worktree, apagar lá fica desabilitado com o motivo, e só a cópia daqui pode sair", async () => {
  const daemon = fakeDaemon({ "GET /remote-tasks": [remoteTask({ permissions: ["talk"], task: copy({ status: "review", worktree }) })], [`GET /remote-tasks/${REMOTE}/events`]: [], [`DELETE /remote-tasks/${REMOTE}`]: null });
  const { router } = open(conversation);
  fireEvent.click(await screen.findByRole("button", { name: "Apagar" }));
  const dialog = within(await screen.findByRole("alertdialog"));
  expect(dialog.getByText(/servidor não libera mesclar nem descartar neste projeto, e esta tarefa tem uma worktree aberta/)).toBeTruthy();
  expect(dialog.getByRole("button", { name: "Apagar" })).toHaveProperty("disabled", true);
  fireEvent.click(dialog.getByRole("checkbox"));
  await waitFor(() => expect(dialog.getByRole("button", { name: "Apagar" })).toHaveProperty("disabled", false));
  fireEvent.click(dialog.getByRole("button", { name: "Apagar" }));
  await waitFor(() => expect(router.state.location.pathname).toBe("/"));
  expect(daemon.calls.find((call) => call.method === "DELETE")?.path).toBe(`/remote-tasks/${REMOTE}?force=true`);
});

test("a recusa da máquina ao apagar aparece, e a tarefa fica", async () => {
  fakeDaemon({ "GET /remote-tasks": [remoteTask({ task: copy({ status: "review", worktree }) })], [`GET /remote-tasks/${REMOTE}/events`]: [],
    [`DELETE /remote-tasks/${REMOTE}`]: new Refusal(409, "denied", "servidor recusou: o projeto não libera descartar a worktree") });
  const error = vi.spyOn(toast, "error");
  const { router } = open(conversation);
  fireEvent.click(await screen.findByRole("button", { name: "Apagar" }));
  fireEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Apagar" }));
  await waitFor(() => expect(error).toHaveBeenCalledWith("Não deu para apagar a tarefa", { description: "servidor recusou: o projeto não libera descartar a worktree" }));
  expect(router.state.location.pathname).toBe(conversation);
  expect(screen.getByRole("region", { name: "Tarefas de servidor" })).toBeTruthy();
});

test("a mensagem aceita com o agent trabalhando fica à vista na fila da máquina, uma vez só até entrar na conversa", async () => {
  const waiting = { id: "a1", action: { type: "message" as const, text: "rode os testes" }, created_at: "2026-12-30T10:01:00Z" };
  const queued = { id: "q1", text: "rode os testes", created_at: "2026-12-30T10:01:01Z" };
  fakeDaemon({ "GET /remote-tasks": [remoteTask({ pending: [waiting] })], [`GET /remote-tasks/${REMOTE}/events`]: [said(1, "corrija o login", "user_message")] });
  open(conversation);
  expect(await screen.findByRole("region", { name: "1 pedido à espera de servidor" })).toBeTruthy();
  // A cópia pode trazer a fila antes de o pedido ser dado como entregue.
  await send("remote_task_updated", remoteTask({ last_seq: 1, pending: [waiting], task: copy({ queue: [queued] }) }));
  expect(screen.getAllByText("rode os testes")).toHaveLength(1);

  await send("remote_task_updated", remoteTask({ last_seq: 1, task: copy({ queue: [queued] }) }));
  const list = within(await screen.findByRole("region", { name: "Na fila de servidor: 1 mensagem" }));
  expect(list.getByText("rode os testes")).toBeTruthy();
  expect(list.queryByRole("button")).toBeNull();
  expect(screen.getAllByText("rode os testes")).toHaveLength(1);

  // A conversa também pode chegar antes de a fila esvaziar.
  await send("remote_task_events", { id: REMOTE, events: [{ ...said(2, "rode os testes", "user_message"), ts: "2026-12-30T10:05:00Z" }] });
  await waitFor(() => expect(screen.queryByRole("region", { name: /Na fila de/ })).toBeNull());
  expect(await screen.findAllByText("rode os testes")).toHaveLength(1);
});

test("uma mensagem igual a outra já lida continua na fila", () => {
  const item = (id: string, created_at: string) => ({ id, text: "continue", created_at });
  const remote = remoteTask({ task: copy({ queue: [item("q1", "2026-12-30T10:01:00Z"), item("q2", "2026-12-30T10:02:00Z")] }) });
  const read = (seq: number, ts: string) => ({ ...said(seq, "continue", "user_message"), ts });
  expect(queuedThere(remote, [read(1, "2026-12-30T10:00:00Z")]).map((q) => q.id)).toEqual(["q1", "q2"]);
  expect(queuedThere(remote, [read(1, "2026-12-30T10:00:00Z"), read(2, "2026-12-30T10:03:00Z")]).map((q) => q.id)).toEqual(["q2"]);
});

test("com a liberação retirada, a tarefa não finge que roda, e volta ao normal quando o projeto é liberado de novo", async () => {
  const remote = remoteTask({ last_seq: 2, task: copy({ worktree }) });
  fakeDaemon({ "GET /projects": local, "GET /remote-tasks": [{ ...remote, withheld: undefined }], [`GET /remote-tasks/${REMOTE}/events`]: [said(1, "corrija o login", "user_message"), said(2, "Lendo o código.")] });
  open(conversation);
  const filters = within(await screen.findByRole("radiogroup", { name: "Filtrar tarefas" }));
  await waitFor(() => expect(filters.getByRole("radio", { name: "Ativas" }).textContent).toBe("Ativas1"));
  expect(await screen.findByText(/^Trabalhando/)).toBeTruthy();
  const conversationArea = within(screen.getByRole("region", { name: "Conversa em servidor" }));

  // Até aqui sem o campo, como num daemon de antes dele.
  await send("remote_task_updated", { ...remote, withheld: true });
  expect(await conversationArea.findByText(/^Projeto não liberado; o que está aqui é de/)).toBeTruthy();
  expect(screen.queryByText(/^Trabalhando/)).toBeNull();
  expect(filters.getByRole("radio", { name: "Ativas" }).textContent).toBe("Ativas0");
  expect(filters.getByRole("radio", { name: "Todas" }).textContent).toBe("Todas1");
  const why = "servidor não libera mais este projeto. Libere-o lá para continuar.";
  for (const name of ["Cancelar", "Revisar mudanças", "Publicar PR"]) {
    const button = conversationArea.getByRole("button", { name });
    expect(button, name).toHaveProperty("disabled", true);
    expect(button.title, name).toBe(why);
  }
  expect(conversationArea.getByRole("textbox", { name: "Continuar a conversa" })).toHaveProperty("disabled", true);
  expect(conversationArea.getByText(why)).toBeTruthy();
  expect(conversationArea.getByRole("button", { name: "Apagar" })).toHaveProperty("disabled", false);

  await send("remote_task_updated", { ...remote, withheld: false });
  expect(await screen.findByText(/^Trabalhando/)).toBeTruthy();
  expect(filters.getByRole("radio", { name: "Ativas" }).textContent).toBe("Ativas1");
  expect(conversationArea.getByRole("button", { name: "Cancelar" })).toHaveProperty("disabled", false);
  expect(conversationArea.getByRole("textbox", { name: "Continuar a conversa" })).toHaveProperty("disabled", false);
});
