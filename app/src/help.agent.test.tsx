import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { toast } from "@ui-sdk/react/toast";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type AgentInfo, type Preset, type Problem, type Task } from "@/api";
import { notifyTaskFinished } from "@/lib/notify";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

const project = { id: "p1", name: "pedidos", path: "/projetos/pedidos", created_at: "2026-11-24T00:00:00Z" };
const claude: AgentInfo = { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true };
const preset = { id: "preset-assistente", name: "Assistente", agent: "claude_code", model: null, autonomy: "full" } as unknown as Preset;
const chat = { ...taskDefaults, id: "chat-1", agent: "claude_code", prompt: "oi", cwd: "/dados/assistant", status: "completed", chat: true,
  meta: { "assistant.role": "conversation", "assistant.level": "ask" } } as unknown as Task;
const report = (...problems: Partial<Problem>[]) =>
  ({ problems: problems.map((p) => ({ id: p.kind, severity: "warning", text: "", remedies: [], ...p }) as Problem), checked_at: "2026-12-31T00:00:00Z" });

beforeEach(() => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "agents").mockResolvedValue([claude]);
  vi.spyOn(api, "agentVersion").mockResolvedValue({ version: "2.1.0" });
  vi.spyOn(api, "models").mockResolvedValue([]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "projectCommits").mockResolvedValue(null);
  vi.spyOn(api, "projectCode").mockResolvedValue({ status: "disabled" });
  vi.spyOn(api, "usage").mockResolvedValue([]);
  vi.spyOn(api, "sessions").mockResolvedValue({ sessions: [], unreadable: 0 });
  vi.spyOn(api, "repoStatus").mockResolvedValue([]);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "task").mockResolvedValue(chat);
  vi.spyOn(api, "plugins").mockResolvedValue([]);
  vi.spyOn(api, "system").mockResolvedValue({ version: "0.42.0" } as never);
  vi.spyOn(api, "health").mockResolvedValue({ ok: true, version: "0.42.0", uptime_secs: 60, db_bytes: 1, subscribers: 1, bus_lagged: 0, unknown_lines: 0, tasks: { running: 0, queued: 0, processes: 0 } } as never);
  vi.spyOn(api, "problems").mockResolvedValue(report());
  vi.spyOn(api, "assistant").mockResolvedValue({ level: "full", actions_per_hour: 30 });
  vi.spyOn(api, "assistantActions").mockResolvedValue([]);
  vi.spyOn(api, "openAssistant").mockResolvedValue({ preset, cwd: "/dados/assistant", settings: { level: "full", actions_per_hour: 30 } });
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
});

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function renderAt(path: string) {
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [path] }));
  render(<QueryClientProvider client={queryClient}><RouterProvider router={router} /></QueryClientProvider>);
}

async function openPanel() {
  fireEvent.click(await screen.findByRole("button", { name: "Perguntar ao assistente" }));
  const region = await screen.findByRole("region", { name: "Assistente" });
  return { region, panel: within(region) };
}

test("a pergunta abre a conversa do assistente, que pede o clique, e leva a tela", async () => {
  const submit = vi.spyOn(api, "submit").mockResolvedValue(chat);
  renderAt("/projects/p1");
  await screen.findByRole("heading", { name: "pedidos", level: 1 });
  const { panel } = await openPanel();
  fireEvent.input(panel.getByRole("textbox", { name: "Pergunta" }), { target: { value: "o que falta aqui?" } });
  fireEvent.click(panel.getByRole("button", { name: "Perguntar" }));
  await waitFor(() => expect(submit).toHaveBeenCalledWith(expect.objectContaining({
    agent: "claude_code", preset_id: "preset-assistente", chat: true, cwd: "/dados/assistant", autonomy: "read_only",
    prompt: "o que falta aqui?", parts: [{ type: "screen", kind: "project", label: "pedidos", target: "p1", line: "[Tela atual: projeto “pedidos”, id p1]" }],
    meta: { "assistant.role": "conversation", "assistant.level": "ask" },
  })));
  // A conversa aberta fica guardada e o painel mostra o chat.
  await waitFor(() => expect(JSON.parse(localStorage.getItem("av.help.chat") ?? "null")).toBe("chat-1"));
  expect(await panel.findByRole("button", { name: "Nova conversa" })).toBeTruthy();
});

test("com a conversa à vista no painel, o fim do turno não vira aviso", async () => {
  localStorage.setItem("av.help.chat", JSON.stringify(chat.id));
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false, notifyChannel: "app" }));
  vi.spyOn(document, "hasFocus").mockReturnValue(true);
  const notice = vi.spyOn(toast, "success");
  renderAt("/");
  const { panel } = await openPanel();
  await panel.findByRole("button", { name: "Nova conversa" });
  notifyTaskFinished(new QueryClient(), chat);
  expect(notice).not.toHaveBeenCalled();
  fireEvent.click(panel.getByRole("button", { name: "Fechar o assistente" }));
  await waitFor(() => expect(screen.queryByRole("region", { name: "Assistente" })).toBeNull());
  notifyTaskFinished(new QueryClient(), chat);
  expect(notice).toHaveBeenCalledTimes(1);
});

test("desligada, a tela não vai na mensagem, e a escolha fica guardada", async () => {
  const submit = vi.spyOn(api, "submit").mockResolvedValue(chat);
  renderAt("/schedules");
  const { panel } = await openPanel();
  const seeing = await panel.findByRole("button", { name: /Vendo:.*Agenda/ });
  expect(seeing.getAttribute("aria-pressed")).toBe("true");
  fireEvent.click(seeing);
  fireEvent.click(panel.getByRole("button", { name: "O que está rodando e o que espera por mim?" }));
  await waitFor(() => expect(submit).toHaveBeenCalledWith(expect.objectContaining({ prompt: "O que está rodando e o que espera por mim?" })));
  expect(submit.mock.calls[0]![0]).not.toHaveProperty("parts");
  expect(localStorage.getItem("av.help.screen")).toBe("false");
});

test("sem nenhuma CLI, o painel ainda mostra o que está errado e não deixa perguntar", async () => {
  vi.spyOn(api, "agents").mockResolvedValue([{ ...claude, path: null, available: false }]);
  vi.spyOn(api, "problems").mockResolvedValue(report({ kind: "no_cli", severity: "error" }));
  renderAt("/");
  const { panel } = await openPanel();
  const health = within(await panel.findByRole("region", { name: "O que pede atenção" }));
  expect(health.getByRole("button", { name: "Ver onde resolver" })).toBeTruthy();
  expect(health.queryByRole("button", { name: "Perguntar ao assistente" })).toBeNull();
  expect(panel.getByText(/Nenhuma CLI de agent está disponível, então/)).toBeTruthy();
  fireEvent.input(panel.getByRole("textbox", { name: "Pergunta" }), { target: { value: "oi" } });
  expect(panel.getByRole("button", { name: "Perguntar" }).hasAttribute("disabled")).toBe(true);
});

test("com tudo certo, o painel diz isso", async () => {
  // Uma tarefa que falhou não é um problema do agent-vision: ela tem o lugar dela.
  const problems = vi.spyOn(api, "problems").mockResolvedValue(report({ kind: "task_failed", task: "t", title: "Loja", agent: "codex", cause: null, interrupted: false }));
  renderAt("/");
  expect(await (await openPanel()).panel.findByText("Tudo funcionando")).toBeTruthy();
  expect(problems).toHaveBeenCalledWith(true);
});

test("sem conseguir conferir, o painel não diz que está tudo certo", async () => {
  vi.spyOn(api, "problems").mockRejectedValue(new Error("fora"));
  renderAt("/");
  const { panel } = await openPanel();
  expect(await panel.findByText("Não deu para conferir o agent-vision")).toBeTruthy();
  expect(panel.queryByText("Tudo funcionando")).toBeNull();
});

test("a CLI sem login se resolve num terminal aberto dali", async () => {
  vi.spyOn(api, "problems").mockResolvedValue(report({ kind: "cli_login", agent: "codex", name: "Codex", remedies: [{ action: "login", command: "codex login" }] }));
  const run = vi.spyOn(api, "runInTerminal").mockRejectedValue(new Error("sem terminal no teste"));
  renderAt("/");
  const { panel } = await openPanel();
  const health = within(await panel.findByRole("region", { name: "O que pede atenção" }));
  expect(health.getByText("Codex está sem login")).toBeTruthy();
  fireEvent.click(health.getByRole("button", { name: "Fazer login" }));
  // Sem conversa: a saída do login não vai a agent nenhum.
  await waitFor(() => expect(run).toHaveBeenCalledWith(expect.objectContaining({ cwd: "/projetos/pedidos", command: "codex login" })));
  expect(run.mock.calls[0]![0]).not.toHaveProperty("report");
});

test("um aviso da saúde vira pergunta pronta", async () => {
  const submit = vi.spyOn(api, "submit").mockResolvedValue(chat);
  vi.spyOn(api, "problems").mockResolvedValue(report({ kind: "editor_missing", command: "code" }));
  renderAt("/");
  const { panel } = await openPanel();
  const health = within(await panel.findByRole("region", { name: "O que pede atenção" }));
  fireEvent.click(health.getByRole("button", { name: "Perguntar ao assistente" }));
  await waitFor(() => expect(submit.mock.calls[0]![0].prompt).toMatch(/^Apareceu este aviso: “.+”\. O que quer dizer e como resolvo\?/));
});

test("o link da resposta leva à tela, e o endereço desconhecido é só texto", async () => {
  localStorage.setItem("av.help.chat", JSON.stringify("chat-1"));
  vi.spyOn(api, "events").mockResolvedValue([
    { type: "message", text: "Veja [Abrir Agendamentos](av:open/schedules) e [isto](av:apagar/tudo).", at: "2026-12-31T00:00:00Z" } as never,
  ]);
  renderAt("/");
  const { panel } = await openPanel();
  const link = await panel.findByRole("button", { name: "Abrir Agendamentos" });
  expect(panel.queryByRole("button", { name: "isto" })).toBeNull();
  fireEvent.click(link);
  await waitFor(() => expect(panel.getByRole("button", { name: /Vendo:.*Agenda/ })).toBeTruthy());
});

test("a primeira pergunta leva imagem, e dois cliques abrem uma conversa só", async () => {
  vi.spyOn(api, "uploadPendingAttachment").mockResolvedValue({ name: "abc.png", path: "/dados/pending/abc.png", mime: "image/png" });
  const submit = vi.spyOn(api, "submit").mockResolvedValue(chat);
  renderAt("/");
  const { region, panel } = await openPanel();
  fireEvent.change(region.querySelector<HTMLInputElement>('input[type="file"]')!, { target: { files: [new File(["x"], "erro.png", { type: "image/png" })] } });
  expect(await panel.findByRole("button", { name: "Tirar erro.png" })).toBeTruthy();
  fireEvent.input(panel.getByRole("textbox", { name: "Pergunta" }), { target: { value: "que erro é esse?" } });
  const send = panel.getByRole<HTMLButtonElement>("button", { name: "Perguntar" });
  await waitFor(() => expect(send.disabled).toBe(false));
  fireEvent.click(send);
  fireEvent.submit(panel.getByRole("form", { name: "Nova pergunta" }));
  await panel.findByRole("button", { name: "Nova conversa" });
  expect(submit).toHaveBeenCalledTimes(1);
  expect(submit.mock.calls[0]![0].attachments).toEqual(["abc.png"]);
});

test("o painel redimensiona pela alça e guarda o tamanho; a preferência esconde o botão", async () => {
  renderAt("/");
  const { region } = await openPanel();
  const grip = within(region).getByRole("button", { name: "Redimensionar o assistente" });
  expect(region.style.width).toBe("416px");
  // Preso no canto inferior direito: seta para a esquerda alarga, para cima aumenta a altura.
  fireEvent.keyDown(grip, { key: "ArrowLeft" });
  fireEvent.keyDown(grip, { key: "ArrowUp" });
  await waitFor(() => expect(JSON.parse(localStorage.getItem("av.layout.help") ?? "null")).toEqual({ w: 448, h: 640 }));
  for (let i = 0; i < 10; i++) fireEvent.keyDown(grip, { key: "ArrowRight" });
  expect(region.style.width).toBe("320px");
  fireEvent.doubleClick(grip);
  expect(region.style.width).toBe("416px");
  cleanup();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", helpBot: false }));
  renderAt("/");
  await screen.findByRole("button", { name: "Configurações" });
  expect(screen.queryByRole("button", { name: "Perguntar ao assistente" })).toBeNull();
});

test("clicar numa sugestão não apaga a pergunta que estava sendo escrita", async () => {
  const submit = vi.spyOn(api, "submit").mockResolvedValue(chat);
  renderAt("/");
  const { panel } = await openPanel();
  fireEvent.input(panel.getByRole("textbox", { name: "Pergunta" }), { target: { value: "por que a minha tarefa parou" } });
  const list = panel.getByRole("list", { name: "Sugestões" });
  fireEvent.click(within(list).getAllByRole("button")[0]!);
  await waitFor(() => expect(submit).toHaveBeenCalled());
  fireEvent.click(await panel.findByRole("button", { name: "Nova conversa" }));
  expect((panel.getByRole("textbox", { name: "Pergunta" }) as HTMLTextAreaElement).value).toBe("por que a minha tarefa parou");
});

test("o envio que falhou leva a tela de novo na tentativa seguinte", async () => {
  localStorage.setItem("av.help.chat", JSON.stringify(chat.id));
  // Com sessão, a conversa pode ser continuada.
  vi.spyOn(api, "task").mockResolvedValue({ ...chat, session_id: "s1" });
  const send = vi.spyOn(api, "sendMessage").mockRejectedValueOnce(new Error("daemon fora do ar")).mockResolvedValue(chat);
  renderAt("/schedules");
  const { panel } = await openPanel();
  await panel.findByRole("button", { name: /Vendo:.*Agenda/ });
  const field = await panel.findByRole<HTMLTextAreaElement>("textbox", { name: "Continuar a conversa" });
  const press = async () => {
    const button = panel.getByRole("button", { name: "Enviar ao agent" });
    await waitFor(() => expect(button).toHaveProperty("disabled", false));
    fireEvent.click(button);
  };
  fireEvent.input(field, { target: { value: "e agora?" } });
  await press();
  await waitFor(() => expect(send).toHaveBeenCalledTimes(1));
  await waitFor(() => expect(field.value).toBe("e agora?"));
  await press();
  await waitFor(() => expect(send).toHaveBeenCalledTimes(2));
  for (const call of send.mock.calls) {
    expect(call[1]).toBe("e agora?");
    expect(call[2]?.parts).toMatchObject([{ type: "screen", kind: "screen", target: "/schedules" }]);
  }
});
