import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api, type AgentInfo, type Feature, type Task, type TaskEvent } from "@/api";
import { runAction } from "@/lib/actions";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

// Os pedidos à sessão da CLI fora de um turno (ADR 0059).
const ALL: Feature[] = ["mcp_status", "side_question", "rewind_conversation", "rewind_files", "fork_conversation"];
const project = { id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" };
const chat: Task = { ...taskDefaults,
  id: "aaaaaaaa-2222-3333-4444-555555555555", agent: "claude_code", prompt: "um", cwd: "/projetos/meu app",
  role: null, model: null, autonomy: "full", status: "completed", chat: true, created_at: "2026-11-24T00:00:00Z",
  started_at: null, finished_at: null, exit_code: 0, session_id: "s1", cost_usd: null, summary: null, retry_of: null, turns: 2,
};
const at = (seq: number, kind: object) => ({ task_id: chat.id, seq, ts: `2026-11-24T00:00:0${seq}Z`, ...kind }) as TaskEvent;
const log = [
  at(1, { type: "user_message", text: "um", message_id: "m1" }), at(2, { type: "message", text: "feito um" }),
  at(3, { type: "user_message", text: "dois", message_id: "m2" }), at(4, { type: "message", text: "feito dois" }),
];

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function setup(features: Feature[] | undefined, task: Task = chat, events = log) {
  const agent: AgentInfo = { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/usr/bin/claude", available: true, features };
  vi.spyOn(api, "tasks").mockResolvedValue([task]);
  vi.spyOn(api, "task").mockResolvedValue(task);
  vi.spyOn(api, "events").mockResolvedValue(events);
  vi.spyOn(api, "taskTree").mockResolvedValue([task]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "agents").mockResolvedValue([agent]);
  vi.spyOn(api, "templates").mockResolvedValue([]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "usage").mockResolvedValue([]);
  vi.spyOn(api, "projectCommits").mockResolvedValue(null);
  vi.spyOn(api, "sessions").mockResolvedValue({ sessions: [], unreadable: 0 });
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}>
    <RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: [`/chat/${task.id}`] }))} />
  </QueryClientProvider>);
}

const BACK = "Voltar para antes desta mensagem";

test("voltar mostra os arquivos, não os desfaz sem marcar e devolve o texto ao campo", async () => {
  setup(ALL);
  vi.spyOn(api, "rewindPreview").mockResolvedValue({ text: "dois", files: ["/projetos/meu app/a.txt"], files_error: null });
  const rewind = vi.spyOn(api, "rewindTask").mockResolvedValue("dois");
  await screen.findByText("feito dois");
  // Só a segunda mensagem: a primeira abre a conversa.
  fireEvent.click(await screen.findByRole("button", { name: BACK }));
  const dialog = within(await screen.findByRole("dialog", { name: `${BACK}?` }));
  const files = await dialog.findByRole("checkbox", { name: "Desfazer também a mudança em 1 arquivo" });
  expect(files.getAttribute("aria-checked")).toBe("false");
  expect(dialog.getByText("/projetos/meu app/a.txt")).toBeTruthy();
  fireEvent.click(files);
  fireEvent.click(dialog.getByRole("button", { name: "Voltar" }));
  await waitFor(() => expect(rewind).toHaveBeenCalledWith(chat.id, 3, true));
  await waitFor(() => expect(screen.getAllByRole("textbox").some((box) => (box as HTMLTextAreaElement).value === "dois")).toBe(true));
});

test("a CLI que não desfaz arquivos diz isso, e o erro da prévia não deixa voltar", async () => {
  setup(ALL);
  const preview = vi.spyOn(api, "rewindPreview").mockResolvedValue({ text: "dois", files: null, files_error: null });
  fireEvent.click(await screen.findByRole("button", { name: BACK }));
  expect(await screen.findByText(/Os arquivos ficam como estão/)).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Cancelar" }));
  preview.mockRejectedValue(new Error("a CLI não reconhece esta mensagem"));
  fireEvent.click(await screen.findByRole("button", { name: BACK }));
  expect((await screen.findByRole("alert")).textContent).toContain("não reconhece");
  expect((screen.getByRole("button", { name: "Voltar" }) as HTMLButtonElement).disabled).toBe(true);
});

test("a conversa que voltou não mostra o que saiu e marca o ponto", async () => {
  setup(ALL, chat, [...log, at(5, { type: "rewound", to: 3, files: ["/a.txt"] })]);
  expect(await screen.findByText("Você voltou a este ponto da conversa, com 1 arquivo")).toBeTruthy();
  expect(screen.getByText("feito um")).toBeTruthy();
  expect(screen.queryByText("feito dois")).toBeNull();
});

test("a pergunta paralela responde no diálogo, sem mandar mensagem", async () => {
  setup(ALL, { ...chat, status: "running" });
  const send = vi.spyOn(api, "sendMessage");
  const ask = vi.spyOn(api, "askAside").mockResolvedValue("**ABACATE**");
  await screen.findByText("feito um");
  await waitFor(() => expect(runAction("task.aside", { kind: "task", task: chat }, "button")).not.toBe(false));
  const dialog = within(await screen.findByRole("dialog", { name: "Perguntar em paralelo" }));
  fireEvent.input(dialog.getByRole("textbox", { name: "Pergunta" }), { target: { value: "qual era a palavra?" } });
  fireEvent.click(dialog.getByRole("button", { name: "Perguntar" }));
  expect(await dialog.findByText("ABACATE")).toBeTruthy();
  expect(ask).toHaveBeenCalledWith(chat.id, "qual era a palavra?");
  expect(send).not.toHaveBeenCalled();
});

test("ramificar abre a conversa nova", async () => {
  setup(ALL);
  const fork = vi.spyOn(api, "forkTask").mockResolvedValue({ ...chat, id: "bbbbbbbb-2222-3333-4444-555555555555" });
  await screen.findByText("feito dois");
  await waitFor(() => expect(runAction("task.fork", { kind: "task", task: chat }, "button")).not.toBe(false));
  const dialog = within(await screen.findByRole("dialog", { name: "Ramificar a conversa" }));
  fireEvent.input(dialog.getByRole("textbox", { name: "Primeira mensagem do ramo" }), { target: { value: "outro caminho" } });
  fireEvent.click(dialog.getByRole("button", { name: "Ramificar" }));
  await waitFor(() => expect(fork).toHaveBeenCalledWith(chat.id, "outro caminho"));
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Ramificar a conversa" })).toBeNull());
});

test("os servidores MCP só são perguntados a pedido, com o que falhou e o motivo", async () => {
  setup(ALL);
  const ask = vi.spyOn(api, "taskMcp").mockResolvedValue([
    { name: "wiki", state: "failed", error: "connection timed out" }, { name: "docs", state: "connected", tools: 2 },
  ]);
  const section = within(await screen.findByRole("region", { name: "Servidores MCP da CLI" }));
  // Começa recolhida, e expandir ainda não pergunta: isso abriria a sessão da CLI.
  const toggle = section.getByRole("button", { name: /^Servidores MCP da CLI/ });
  expect(toggle.getAttribute("aria-expanded")).toBe("false");
  expect(section.queryByRole("button", { name: "Conferir" })).toBeNull();
  fireEvent.click(toggle);
  const check = await section.findByRole("button", { name: "Conferir" });
  expect(ask).not.toHaveBeenCalled();
  fireEvent.click(check);
  expect(await section.findByText("connection timed out")).toBeTruthy();
  expect(section.getByText("Não conectou")).toBeTruthy();
  expect(section.getByText("2 ferramentas")).toBeTruthy();
  // Recolhida de novo, o resumo continua no título.
  fireEvent.click(toggle);
  await waitFor(() => expect(section.queryByText("connection timed out")).toBeNull());
  expect(section.getByText("1 de 2 conectados")).toBeTruthy();
});

test("sem o recurso na CLI, ou num daemon antigo, nada disso aparece", async () => {
  setup(undefined);
  await screen.findByText("feito dois");
  expect(screen.queryByRole("button", { name: BACK })).toBeNull();
  expect(screen.queryByText("Servidores MCP da CLI")).toBeNull();
});

test("ramificar não se cancela com o pedido em andamento", async () => {
  setup(ALL);
  let open = () => {};
  vi.spyOn(api, "forkTask").mockImplementation(() => new Promise((resolve) => {
    open = () => resolve({ ...chat, id: "bbbbbbbb-2222-3333-4444-555555555555" });
  }));
  await screen.findByText("feito dois");
  await waitFor(() => expect(runAction("task.fork", { kind: "task", task: chat }, "button")).not.toBe(false));
  const dialog = within(await screen.findByRole("dialog", { name: "Ramificar a conversa" }));
  fireEvent.input(dialog.getByRole("textbox", { name: "Primeira mensagem do ramo" }), { target: { value: "outro caminho" } });
  fireEvent.click(dialog.getByRole("button", { name: "Ramificar" }));
  await dialog.findByRole("status");
  const cancel = dialog.getByRole<HTMLButtonElement>("button", { name: "Cancelar" });
  expect(cancel.disabled).toBe(true);
  fireEvent.keyDown(dialog.getByRole("textbox", { name: "Primeira mensagem do ramo" }), { key: "Escape" });
  expect(screen.getByRole("dialog", { name: "Ramificar a conversa" })).toBeTruthy();
  open();
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Ramificar a conversa" })).toBeNull());
});
