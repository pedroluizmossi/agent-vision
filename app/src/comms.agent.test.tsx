import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { ApiError, api, type AgentMessage, type CommsTree, type CommsView, type Project, type Task } from "@/api";
import { createAppRouter } from "@/router";
import { taskDefaults, taskCountsDefaults } from "@/test/fixtures";
import { sessionDefaults } from "@/test/fixtures";

const project: Project = { id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" };
const s = (id: string, agent: "claude_code" | "codex" | "omp" = "claude_code") => ({ kind: "session" as const, agent, id });

const message = (over: Partial<AgentMessage>): AgentMessage => ({
  id: "m",
  from: null,
  from_name: null,
  to: null,
  to_name: null,
  body: null,
  content: "text",
  status: "sent",
  confidence: "exact",
  handback: false,
  sent_at: null,
  delivered_at: null,
  read_at: null,
  ...over,
});

const sessionView: CommsView = {
  node: s("s1"),
  parents: [{
    parent: s("s0"), child: s("s1"), kind: "subagent", confidence: "exact", label: "revisar", agent_type: "general-purpose",
    prompt: "revise o login", prompt_state: "text", created_at: "2026-11-24T10:00:00Z",
  }],
  children: [
    {
      parent: s("s1"), child: s("s2"), kind: "subagent", confidence: "exact", label: "rodar testes", agent_type: "tester",
      prompt: "rode os testes", prompt_state: "text", created_at: "2026-11-24T10:01:00Z",
    },
    {
      parent: s("s1"), child: null, kind: "worker", confidence: "inferred", label: "worker codex", agent_type: null,
      prompt: null, prompt_state: "encrypted", created_at: "2026-11-24T10:02:00Z",
    },
  ],
  messages: [
    message({
      id: "m2", from: s("s2"), to: s("s1"), body: "Todos os testes passaram.", status: "read", handback: true,
      sent_at: "2026-11-24T10:05:00Z", delivered_at: "2026-11-24T10:05:00Z", read_at: "2026-11-24T10:06:00Z",
    }),
    message({
      id: "m1", from: s("s1"), to: s("s2"), body: "Comece pelos testes de login.", status: "delivered",
      sent_at: "2026-11-24T10:03:00Z", delivered_at: "2026-11-24T10:03:30Z",
    }),
    message({ id: "m3", from: s("s1"), to_name: "worker-x", content: "encrypted", status: "sent", sent_at: "2026-11-24T10:04:00Z" }),
    message({ id: "m4", from: s("s1"), to_name: "sumido", body: "alguém aí?", status: "failed", sent_at: "2026-11-24T10:07:00Z" }),
    message({
      id: "m5", from: s("s2"), to: s("s1"), body: "palpite", status: "delivered", confidence: "inferred",
      sent_at: "2026-11-24T10:08:00Z", delivered_at: "2026-11-24T10:08:00Z",
    }),
  ],
};

const sessionTree: CommsTree = {
  root: s("s0"),
  nodes: [
    { node: s("s0"), parent: null, label: null, depth: 0 },
    { node: s("s1"), parent: s("s0"), label: "revisar", depth: 1 },
    { node: s("s2"), parent: s("s1"), label: "rodar testes", depth: 2 },
  ],
  messages: sessionView.messages,
  truncated: false,
};

function setup() {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "terminals").mockResolvedValue([]);
  vi.spyOn(api, "sessions").mockResolvedValue({
    sessions: [
      { ...sessionDefaults, agent: "claude_code", id: "s0", title: "Sessão principal", cwd: "/projetos/meu app", updated_at_ms: Date.now(), archived: false },
      { ...sessionDefaults, agent: "claude_code", id: "s1", title: "Revisar o login", cwd: "/projetos/meu app", updated_at_ms: Date.now(), archived: false },
      { ...sessionDefaults, agent: "claude_code", id: "s2", title: "Rodar os testes", cwd: "/projetos/meu app", updated_at_ms: Date.now(), archived: false },
    ],
    unreadable: 0,
  });
  vi.spyOn(api, "sessionConversation").mockResolvedValue([]);
  vi.spyOn(api, "sessionStats").mockResolvedValue([]);
  vi.spyOn(api, "sessionStat").mockRejectedValue(new ApiError("não encontrada", 404));
  vi.spyOn(api, "commsPending").mockResolvedValue([]);
}

function renderAt(path: string) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [path] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  return router;
}

async function openComms(group: string) {
  const view = await screen.findByRole("radiogroup", { name: group });
  await act(async () => {
    fireEvent.click(within(view).getByRole("radio", { name: "Comunicação" }));
  });
}

beforeEach(() => {
  localStorage.clear();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  vi.restoreAllMocks();
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
});

afterEach(() => vi.unstubAllGlobals());

test("a aba Comunicação da sessão mostra o pai, os filhos, a árvore e o fio de mensagens", async () => {
  setup();
  const view = vi.spyOn(api, "sessionComms").mockResolvedValue(sessionView);
  const tree = vi.spyOn(api, "commsTree").mockResolvedValue(sessionTree);
  const router = renderAt("/sessions/claude_code/s1");
  await openComms("Visualização da sessão");

  const parents = await screen.findByRole("region", { name: "Criado por" });
  expect(within(parents).getByRole("link", { name: /Sessão principal/ })).toBeTruthy();
  expect(view).toHaveBeenCalledWith("claude_code", "s1");
  expect(tree).toHaveBeenCalledWith(s("s1", "claude_code"));
  expect(localStorage.getItem("av.sessionView")).toBe('"comms"');

  // Quem está na árvore não se repete em Criou: sobra só o filho que ela ainda não conhece.
  const children = await screen.findByRole("region", { name: /Criou/ });
  const items = within(children).getAllByRole("listitem");
  expect(items).toHaveLength(1);
  expect(items[0].textContent).toContain("Worker");
  expect(items[0].textContent).toContain("Inferida");
  expect(items[0].textContent).toContain("Filho ainda não indexado");
  expect(items[0].textContent).toContain("Conteúdo cifrado pelo Codex");

  const treeView = await screen.findByRole("tree", { name: "Filtrar mensagens por agent" });
  const nodes = within(treeView).getAllByRole("treeitem");
  expect(nodes).toHaveLength(3);
  expect(within(treeView).getByText("Sessão principal")).toBeTruthy();
  expect(within(nodes[1]).getAllByTitle("5 mensagens")).toHaveLength(1);
  expect(within(nodes[2]).getAllByTitle("3 mensagens")).toHaveLength(1);
  // Um agent do meio da árvore abre marcado: a lista mostra o que é dele.
  expect(nodes.map((n) => n.getAttribute("aria-checked"))).toEqual(["false", "true", "false"]);
  expect(within(nodes[1]).getByText("este agent")).toBeTruthy();

  const thread = screen.getByRole("region", { name: /Mensagens/ });
  const messages = within(thread).getAllByRole("listitem");
  // Em ordem de horário, não na ordem que a API mandou.
  expect(messages.map((m) => m.getAttribute("aria-label"))).toEqual(["Enviada", "Enviada", "Recebida", "Enviada", "Recebida"]);
  expect(messages[0].textContent).toContain("Comece pelos testes de login.");
  expect(within(messages[0]).getByTitle(/^Enviada em /)).toBeTruthy();
  expect(within(messages[0]).getByTitle(/^Entregue em /)).toBeTruthy();
  expect(within(messages[0]).getByTitle("Lida: ainda não")).toBeTruthy();

  expect(messages[1].textContent).toContain("Conteúdo cifrado pelo Codex");
  expect(messages[1].textContent).toContain("Não é erro");
  expect(messages[1].textContent).toContain("worker-x");

  expect(messages[2].textContent).toContain("Relatório final");
  expect(within(messages[2]).getByTitle(/^Lida em /)).toBeTruthy();
  expect(within(messages[2]).getByRole("link", { name: /Rodar os testes/ })).toBeTruthy();

  expect(within(messages[3]).getByTitle(/^Falhou em /)).toBeTruthy();
  expect(messages[4].textContent).toContain("Inferida");

  fireEvent.click(within(messages[2]).getByRole("link", { name: /Rodar os testes/ }));
  await waitFor(() => expect(router.state.location.pathname).toBe("/sessions/claude_code/s2"));
});

test("marcar agents na árvore filtra: um mostra as dele, dois as trocadas entre eles, nenhum mostra todas", async () => {
  setup();
  vi.spyOn(api, "sessionComms").mockResolvedValue(sessionView);
  const between = message({
    id: "entre-irmaos", from: s("s2"), to: s("s0"), body: "Terminei os testes.",
    status: "read", sent_at: "2026-11-25T03:40:00Z", delivered_at: "2026-11-25T03:40:00Z", read_at: "2026-11-25T03:40:01Z",
  });
  vi.spyOn(api, "commsTree").mockResolvedValue({ ...sessionTree, messages: [...sessionTree.messages, between] });
  const router = renderAt("/sessions/claude_code/s1");
  await openComms("Visualização da sessão");

  const treeView = await screen.findByRole("tree", { name: "Filtrar mensagens por agent" });
  const thread = screen.getByRole("region", { name: /Mensagens/ });
  expect(within(thread).queryByText("Terminei os testes.")).toBeNull();

  fireEvent.click(screen.getByRole("button", { name: "Mostrar todos" }));
  const item = within(thread).getByText("Terminei os testes.").closest("li")!;
  expect(item.getAttribute("aria-label")).toBe("Entre outros");
  expect(within(thread).getAllByRole("listitem")).toHaveLength(sessionView.messages.length + 1);

  fireEvent.click(within(treeView).getByText("Sessão principal"));
  fireEvent.click(within(treeView).getByText("Rodar os testes"));
  expect(within(thread).getAllByRole("listitem").map((m) => m.textContent)).toEqual([expect.stringContaining("Terminei os testes.")]);

  // O ícone abre a sessão, sem mexer no filtro.
  fireEvent.click(within(treeView).getByRole("link", { name: "Abrir Rodar os testes" }));
  await waitFor(() => expect(router.state.location.pathname).toBe("/sessions/claude_code/s2"));
});

test("a opção Raias mostra uma seta por mensagem, e clicar abre o texto", async () => {
  setup();
  vi.spyOn(api, "sessionComms").mockResolvedValue(sessionView);
  vi.spyOn(api, "commsTree").mockResolvedValue(sessionTree);
  renderAt("/sessions/claude_code/s1");
  await openComms("Visualização da sessão");

  const layout = await screen.findByRole("radiogroup", { name: "Como mostrar as mensagens" });
  await act(async () => {
    fireEvent.click(within(layout).getByRole("radio", { name: "Raias" }));
  });
  const diagram = screen.getByRole("group", { name: "Diagrama de sequência das mensagens" });
  expect(within(diagram).getAllByRole("listitem")).toHaveLength(sessionView.messages.length);
  const arrow = within(diagram).getByRole("button", { name: /Comece pelos testes de login/ });
  expect(arrow.getAttribute("aria-label")).toContain("Não lida");
  fireEvent.click(arrow);
  expect(arrow.getAttribute("aria-expanded")).toBe("true");
  expect(localStorage.getItem("av.commsLayout")).toBe('"lanes"');

  // O filtro da árvore vale também para as raias.
  fireEvent.click(screen.getByRole("button", { name: "Mostrar todos" }));
  const treeView = screen.getByRole("tree", { name: "Filtrar mensagens por agent" });
  fireEvent.click(within(treeView).getByText("Rodar os testes"));
  expect(within(diagram).getAllByRole("listitem").length).toBeLessThan(sessionView.messages.length);
});

test("na aba Conversa, as mensagens de agent teams aparecem como do agent, não do usuário", async () => {
  setup();
  vi.spyOn(api, "sessionConversation").mockResolvedValue([
    { type: "user_message", text: "Teste o agent teams.", ts: "2026-11-25T03:35:00Z" },
    { type: "tool_call", id: "t1", name: "Agent", input: { name: "delta", description: "Teammate que conta toc toc", prompt: "Conte a piada." }, ts: "2026-11-25T03:35:25Z" },
    { type: "tool_result", id: "t1", output: "teammate_spawned", is_error: false, ts: "2026-11-25T03:35:26Z" },
    { type: "tool_call", id: "t2", name: "SendMessage", input: { to: "delta", message: "Pode começar." }, ts: "2026-11-25T03:35:30Z" },
    { type: "tool_result", id: "t2", output: "{\"success\":true}", is_error: false, ts: "2026-11-25T03:35:31Z" },
    { type: "user_message", text: "Another Claude session sent a message:\n<teammate-message teammate_id=\"delta\" color=\"yellow\" summary=\"Avisa\">\nA piada terminou.\n</teammate-message>", ts: "2026-11-25T03:36:04Z" },
    { type: "user_message", text: "Another Claude session sent a message:\n<teammate-message teammate_id=\"delta\" color=\"yellow\">\n{\"type\":\"idle_notification\",\"from\":\"delta\",\"result\":\"Avisei o team-lead.\"}\n</teammate-message>", ts: "2026-11-25T03:36:07Z" },
  ] as never);
  vi.spyOn(api, "sessionComms").mockResolvedValue({
    node: s("s0"),
    parents: [],
    children: [{ parent: s("s0"), child: s("s2"), kind: "subagent", confidence: "exact", label: "Teammate que conta toc toc", agent_type: "delta", prompt: null, prompt_state: "missing", created_at: null }],
    messages: [],
  });
  vi.spyOn(api, "commsTree").mockResolvedValue(sessionTree);
  const router = renderAt("/sessions/claude_code/s0");

  const transcript = await screen.findByRole("list", { name: "Conversa com o agent" });
  await within(transcript).findByText("A piada terminou.");
  // Nada das tags nem do JSON do aviso aparece como texto do usuário.
  expect(transcript.textContent).not.toContain("teammate-message");
  expect(transcript.textContent).not.toContain("idle_notification");

  const received = within(transcript).getByLabelText("Mensagem de delta");
  expect(received.textContent).toContain("A piada terminou.");
  expect(within(transcript).getByText(/ficou ocioso/).textContent).toContain("Avisei o team-lead.");
  expect(within(transcript).getByLabelText("Mensagem para delta").textContent).toContain("Pode começar.");
  expect(transcript.textContent).toContain("Criou o teammate");

  fireEvent.click(within(received).getByRole("link", { name: "delta" }));
  await waitFor(() => expect(router.state.location.pathname).toBe("/sessions/claude_code/s2"));
});

test("na aba Conversa do Codex, criação, envio cifrado e relatório do subagente aparecem como do agent", async () => {
  setup();
  vi.spyOn(api, "sessionConversation").mockResolvedValue([
    { type: "tool_call", id: "c1", name: "spawn_agent", input: { task_name: "eco", fork_turns: "none", message: "gAAAAABrBkM-_tSmYUGM44PhxsEr8WKFmF_g" }, ts: "2026-11-24T23:09:00Z" },
    { type: "tool_result", id: "c1", output: "{\"task_name\":\"/root/eco\"}", is_error: false, ts: "2026-11-24T23:09:01Z" },
    { type: "tool_call", id: "c2", name: "send_message", input: { target: "eco", message: "gAAAAABrBkNC9q0puJV0eOtQxVNiQ5lbM_Z" }, ts: "2026-11-24T23:09:05Z" },
    { type: "tool_result", id: "c2", output: "", is_error: false, ts: "2026-11-24T23:09:06Z" },
    { type: "user_message", text: "<agent-message from=\"/root/eco\" kind=\"report\">\nPRONTO-1\n</agent-message>", ts: "2026-11-24T23:09:04Z" },
  ] as never);
  vi.spyOn(api, "sessionComms").mockResolvedValue({ node: s("s0", "codex"), parents: [], children: [], messages: [] });
  vi.spyOn(api, "commsTree").mockResolvedValue({ root: s("s0", "codex"), nodes: [], messages: [], truncated: false });
  vi.spyOn(api, "sessions").mockResolvedValue({
    sessions: [{ ...sessionDefaults, agent: "codex", id: "s0", title: "Teste multi-agent", cwd: "/projetos/meu app", updated_at_ms: Date.now(), archived: false }],
    unreadable: 0,
  });
  renderAt("/sessions/codex/s0");

  const transcript = await screen.findByRole("list", { name: "Conversa com o agent" });
  await within(transcript).findByText("PRONTO-1");
  expect(transcript.textContent).not.toContain("gAAAA");
  expect(transcript.textContent).toContain("Criou o subagente");
  const sent = within(transcript).getByLabelText("Mensagem para eco");
  expect(sent.textContent).toContain("Conteúdo cifrado pelo Codex");
  const report = within(transcript).getByLabelText("Mensagem de eco");
  expect(report.textContent).toContain("Relatório final");
});

test("a sessão filha, fora da lista, abre pelo índice do daemon", async () => {
  setup();
  const info = vi.spyOn(api, "sessionInfo").mockResolvedValue({
    agent: "codex", id: "filho", title: "eco", cwd: "/projetos/meu app", updated_at_ms: Date.now(), archived: false, task_id: null, parent: "s0",
  });
  vi.spyOn(api, "sessionConversation").mockResolvedValue([
    { type: "user_message", text: "<agent-message from=\"/root\" kind=\"message\" encrypted=\"true\">\n\n</agent-message>", ts: "2026-11-24T23:09:02Z" },
    { type: "message", text: "PRONTO-1", ts: "2026-11-24T23:09:03Z" },
  ] as never);
  vi.spyOn(api, "sessionComms").mockResolvedValue({ node: s("filho", "codex"), parents: [], children: [], messages: [] });
  vi.spyOn(api, "commsTree").mockResolvedValue({ root: s("filho", "codex"), nodes: [], messages: [], truncated: false });
  renderAt("/sessions/codex/filho");

  const transcript = await screen.findByRole("list", { name: "Conversa com o agent" });
  expect(info).toHaveBeenCalledWith("codex", "filho");
  const received = within(transcript).getByLabelText("Mensagem de root");
  expect(received.textContent).toContain("Conteúdo cifrado pelo Codex");
  expect(within(transcript).getByText("PRONTO-1")).toBeTruthy();
});

test("na aba Conversa do Oh My Pi, workers, vibe_send, IRC e relatórios aparecem como do agent", async () => {
  setup();
  vi.spyOn(api, "sessionConversation").mockResolvedValue([
    { type: "tool_call", id: "o1", name: "vibe_spawn", input: { cli: "good", name: "sdl-estrutural", prompt: "Parser SDL." }, ts: "2026-11-23T03:00:00Z" },
    { type: "tool_result", id: "o1", output: "ok", is_error: false, ts: "2026-11-23T03:00:01Z" },
    { type: "tool_call", id: "o2", name: "vibe_send", input: { session: "sdl-estrutural", message: "Faça o commit local." }, ts: "2026-11-23T03:10:00Z" },
    { type: "tool_result", id: "o2", output: "ok", is_error: false, ts: "2026-11-23T03:10:01Z" },
    { type: "tool_call", id: "o3", name: "write", input: { path: "agent://SemanticPipeline", content: "Pode fazer as duas." }, ts: "2026-11-23T03:11:00Z" },
    { type: "tool_result", id: "o3", output: "ok", is_error: false, ts: "2026-11-23T03:11:01Z" },
    { type: "user_message", text: "<agent-message from=\"SemanticPipeline\" kind=\"message\">\nPosso mexer no teste?\n</agent-message>", ts: "2026-11-23T03:12:00Z" },
    { type: "user_message", text: "<agent-message from=\"LlmQueue\" kind=\"report\">\nA fila F4 está pronta.\n</agent-message>", ts: "2026-11-23T03:13:00Z" },
  ] as never);
  vi.spyOn(api, "sessionComms").mockResolvedValue({ node: s("s0", "omp"), parents: [], children: [], messages: [] });
  vi.spyOn(api, "commsTree").mockResolvedValue({ root: s("s0", "omp"), nodes: [], messages: [], truncated: false });
  vi.spyOn(api, "sessions").mockResolvedValue({
    sessions: [{ ...sessionDefaults, agent: "omp", id: "s0", title: "Integrador", cwd: "/projetos/meu app", updated_at_ms: Date.now(), archived: false }],
    unreadable: 0,
  });
  renderAt("/sessions/omp/s0");

  const transcript = await screen.findByRole("list", { name: "Conversa com o agent" });
  await within(transcript).findByText("Posso mexer no teste?");
  expect(transcript.textContent).toContain("Abriu o worker");
  expect(within(transcript).getByLabelText("Mensagem para sdl-estrutural").textContent).toContain("Faça o commit local.");
  expect(within(transcript).getByLabelText("Mensagem para SemanticPipeline").textContent).toContain("Pode fazer as duas.");
  expect(within(transcript).getByLabelText("Mensagem de LlmQueue").textContent).toContain("Relatório final");
  expect(transcript.textContent).not.toContain("agent-message");
});

test("sem a preferência, as mensagens inferidas ficam ocultas e a aba avisa quantas", async () => {
  setup();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false, commsShowInferred: false }));
  localStorage.setItem("av.sessionView", '"comms"');
  vi.spyOn(api, "sessionComms").mockResolvedValue(sessionView);
  vi.spyOn(api, "commsTree").mockResolvedValue(sessionTree);
  renderAt("/sessions/claude_code/s1");

  const thread = await screen.findByRole("region", { name: /Mensagens/ });
  expect(within(thread).getAllByRole("listitem")).toHaveLength(4);
  expect(within(thread).queryByText("palpite")).toBeNull();
  expect(within(thread).getByText("1 mensagem inferida oculta (Configurações → Comunicação).")).toBeTruthy();
});

test("a sessão sem comunicação mostra o estado vazio", async () => {
  setup();
  localStorage.setItem("av.sessionView", '"comms"');
  vi.spyOn(api, "sessionComms").mockResolvedValue({ node: s("s1"), parents: [], children: [], messages: [] });
  vi.spyOn(api, "commsTree").mockResolvedValue({
    root: s("s1"), nodes: [{ node: s("s1"), parent: null, label: null, depth: 0 }], messages: [], truncated: false,
  });
  renderAt("/sessions/claude_code/s1");

  expect(await screen.findByText("Nenhuma comunicação com outros agents")).toBeTruthy();
  expect(screen.queryByRole("tree", { name: "Filtrar mensagens por agent" })).toBeNull();
});

const parent: Task = { ...taskDefaults,
  id: "aaaaaaaa-0000-0000-0000-000000000000",
  agent: "claude_code",
  prompt: "organize o trabalho",
  cwd: "/projetos/meu app",
  role: "líder",
  model: null,
  autonomy: "full",
  status: "completed",
  created_at: "2026-11-24T10:00:00Z",
  started_at: "2026-11-24T10:00:00Z",
  finished_at: "2026-11-24T10:10:00Z",
  exit_code: 0,
  session_id: "t0",
  cost_usd: null,
  summary: null,
  retry_of: null,
  turns: 1,
};
const child: Task = {
  ...parent,
  id: "bbbbbbbb-0000-0000-0000-000000000000",
  agent: "codex",
  prompt: "escreva os testes",
  role: "testador",
  parent_id: parent.id,
  root_id: parent.id,
};

test("a aba Comunicação da tarefa liga pai e filhos com o agent de cada nó", async () => {
  setup();
  vi.spyOn(api, "task").mockResolvedValue(parent);
  vi.spyOn(api, "taskTree").mockResolvedValue([parent, child]);
  vi.spyOn(api, "events").mockResolvedValue([]);
  const comms = vi.spyOn(api, "taskComms").mockResolvedValue({
    node: { kind: "task", id: parent.id },
    parents: [],
    children: [{
      parent: { kind: "task", id: parent.id }, child: { kind: "task", id: child.id }, kind: "delegate", confidence: "exact",
      label: "escreva os testes", agent_type: "codex", prompt: "escreva os testes", prompt_state: "text", created_at: "2026-11-24T10:01:00Z",
    }],
    messages: [],
  });
  vi.spyOn(api, "commsTree").mockResolvedValue({
    root: { kind: "task", id: parent.id },
    nodes: [
      { node: { kind: "task", id: parent.id }, parent: null, label: "organize o trabalho", depth: 0 },
      { node: { kind: "task", id: child.id }, parent: { kind: "task", id: parent.id }, label: "escreva os testes", depth: 1 },
    ],
    messages: [],
    truncated: false,
  });
  const router = renderAt(`/tasks/${parent.id}`);
  await screen.findByRole("heading", { name: "organize o trabalho" });
  await openComms("Visualização da tarefa");

  await waitFor(() => expect(comms).toHaveBeenCalled());
  expect(screen.queryByRole("region", { name: "Criado por" })).toBeNull();
  expect(comms).toHaveBeenCalledWith(parent.id);
  const treeView = await screen.findByRole("tree", { name: "Filtrar mensagens por agent" });
  // A subtarefa está na árvore: não se repete num bloco à parte.
  expect(screen.queryByRole("region", { name: /Criou/ })).toBeNull();
  expect(within(treeView).getByText("Codex")).toBeTruthy();
  expect(within(treeView).getByText("Claude Code")).toBeTruthy();
  expect(within(treeView).getByText("este agent")).toBeTruthy();
  expect(screen.getByText("Nenhuma mensagem trocada com outros agents.")).toBeTruthy();

  // O nome é o papel, e abrir a tarefa é no ícone.
  fireEvent.click(within(treeView).getByRole("link", { name: "Abrir testador" }));
  await waitFor(() => expect(router.state.location.pathname).toBe(`/tasks/${child.id}`));
});

test("a visão geral avisa das mensagens que falharam, não chegaram ou não foram lidas", async () => {
  setup();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", commsPendingDays: "3" }));
  const pending = vi.spyOn(api, "commsPending").mockResolvedValue([
    message({ id: "p1", from: s("s1"), to_name: "sumido", body: "alguém aí?", status: "failed", sent_at: new Date().toISOString() }),
    message({ id: "p2", from: s("s2"), to_name: "worker", content: "encrypted", status: "sent", sent_at: new Date().toISOString() }),
    message({ id: "p3", from: s("s0"), to: s("s1"), body: "leia isto", status: "delivered", delivered_at: new Date().toISOString() }),
    message({ id: "p4", from: s("s0"), to: s("s1"), body: "lida", status: "read", read_at: new Date().toISOString() }),
  ]);
  const router = renderAt("/");

  fireEvent.click(await screen.findByRole("button", { name: "Mensagens pendentes entre agents" }));
  const block = await screen.findByRole("region", { name: "Mensagens pendentes entre agents" });
  await waitFor(() => expect(within(block).getAllByRole("listitem")).toHaveLength(3));
  expect(pending).toHaveBeenCalledWith(3);
  expect(within(block).getByText(/nos últimos 3 dias/)).toBeTruthy();
  const rows = within(block).getAllByRole("listitem");
  expect(rows[0].textContent).toContain("Falhou");
  expect(rows[0].textContent).toContain("Revisar o login");
  expect(rows[0].textContent).toContain("para sumido");
  expect(rows[1].textContent).toContain("Não entregue");
  expect(rows[1].textContent).toContain("Conteúdo cifrado pelo Codex");
  expect(rows[2].textContent).toContain("Não lida");
  expect(within(block).queryByText("lida")).toBeNull();

  fireEvent.click(within(rows[0]).getByRole("link", { name: /Revisar o login/ }));
  await waitFor(() => expect(router.state.location.pathname).toBe("/sessions/claude_code/s1"));
});

test("sem mensagens pendentes, o bloco da visão geral fica vazio", async () => {
  setup();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  renderAt("/");
  fireEvent.click(await screen.findByRole("button", { name: "Mensagens pendentes entre agents" }));
  const block = await screen.findByRole("region", { name: "Mensagens pendentes entre agents" });
  expect(await within(block).findByText("Nenhuma mensagem pendente entre agents.")).toBeTruthy();
});

test("uma tarefa que delegou abre no fluxo, com a revisão, os pedidos repetidos e quem espera o usuário", async () => {
  setup();
  // O React Flow só desenha com largura, que o jsdom não mede.
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue({ width: 500, height: 400, top: 0, left: 0, right: 500, bottom: 400, x: 0, y: 0, toJSON: () => ({}) });
  const waiting: Task = { ...child, status: "running", waiting: "permission", role: "testes" };
  const reviewer: Task = { ...child, id: "77777777-0000-4000-8000-000000000000", role: "revisor", status: "completed" };
  vi.spyOn(api, "task").mockResolvedValue(parent);
  vi.spyOn(api, "taskTree").mockResolvedValue([parent, waiting, reviewer]);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "recentEvents").mockResolvedValue([]);
  const ref = (id: string) => ({ kind: "task" as const, id });
  const [p, c, r] = [parent, waiting, reviewer].map((task) => ref(task.id));
  const messages = [
    message({ id: "1", from: p, to: c, body: "teste a API", status: "read", tag: "instruction", sent_at: "2026-11-24T10:01:00Z" }),
    message({ id: "2", from: p, to: c, body: "teste de novo", status: "read", tag: "instruction", sent_at: "2026-11-24T10:02:00Z" }),
  ];
  const link = (to: typeof p) => ({ parent: p, child: to, kind: "delegate" as const, confidence: "exact" as const, label: null, agent_type: null, prompt: null, prompt_state: "missing" as const, created_at: null });
  vi.spyOn(api, "taskComms").mockResolvedValue({ node: p, parents: [], children: [link(c), link(r)], messages });
  vi.spyOn(api, "commsTree").mockResolvedValue({
    root: p, messages, truncated: false, reviews: [{ reviewer: reviewer.id, task: waiting.id, approved: false, findings: 2 }],
    nodes: [{ node: p, parent: null, label: null, depth: 0 }, { node: c, parent: p, label: null, depth: 1 }, { node: r, parent: p, label: null, depth: 1 }],
  });
  renderAt(`/tasks/${parent.id}`);
  await screen.findByRole("heading", { name: "organize o trabalho" });
  await openComms("Visualização da tarefa");

  const card = await screen.findByRole("button", { name: /testes.*teste de novo.*esperando a sua resposta/, hidden: true });
  expect(card.textContent).toContain("2 achados");
  expect(card.textContent).toContain("2 pedidos");
  fireEvent.click(screen.getByRole("button", { name: "Responder", hidden: true }));
  const detail = await screen.findByRole("region", { name: "Mensagens da seleção" });
  expect(within(detail).getByText("teste a API")).toBeTruthy();
});

test("na comunicação da tarefa, instrução, pergunta e aviso vêm marcados", async () => {
  setup();
  vi.spyOn(api, "task").mockResolvedValue(parent);
  vi.spyOn(api, "taskTree").mockResolvedValue([parent, child]);
  vi.spyOn(api, "events").mockResolvedValue([]);
  const p = { kind: "task" as const, id: parent.id };
  const c = { kind: "task" as const, id: child.id };
  const messages = [
    message({ id: "invoke:1", from: p, to: c, body: "escreva os testes", status: "read", tag: "instruction", sent_at: "2026-11-24T10:01:00Z" }),
    message({ id: "note:1", from: c, to: p, body: "mudei a API", status: "read", tag: "urgent_notice", sent_at: "2026-11-24T10:02:00Z" }),
    message({ id: "delivery:1", from: c, to: p, body: "Pergunta: qual porta?", status: "read", handback: true, tag: "question", sent_at: "2026-11-24T10:03:00Z" }),
  ];
  vi.spyOn(api, "taskComms").mockResolvedValue({ node: p, parents: [], children: [], messages });
  vi.spyOn(api, "commsTree").mockResolvedValue({ root: p, nodes: [{ node: p, parent: null, label: "organize o trabalho", depth: 0 }], messages, truncated: false });
  renderAt(`/tasks/${parent.id}`);
  await screen.findByRole("heading", { name: "organize o trabalho" });
  await openComms("Visualização da tarefa");

  expect(await screen.findByText("Instrução")).toBeTruthy();
  expect(screen.getByText("Aviso urgente")).toBeTruthy();
  expect(screen.getByText("Pergunta")).toBeTruthy();
  expect(screen.getByText("Pergunta: qual porta?")).toBeTruthy();
  expect(screen.getByText("Relatório final")).toBeTruthy();
});
