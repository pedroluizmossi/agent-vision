import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { ApiError, api, type ClaudeAccounts, type Task, type TaskEvent } from "@/api";
import { createAppRouter } from "@/router";
import { ClaudeAccountsSettings } from "@/components/ClaudeAccountsSettings";
import { applyLanguage } from "@/lib/i18n";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

const minutesAgo = (m: number) => new Date(Date.now() - m * 60_000).toISOString();

const base: Task = { ...taskDefaults,
  id: "22222222-2222-3333-4444-555555555555",
  agent: "claude_code",
  prompt: "liste os arquivos",
  cwd: "/home/dev/projeto",
  autonomy: "full",
  status: "completed",
  created_at: minutesAgo(30),
  started_at: minutesAgo(30),
  finished_at: minutesAgo(2),
  exit_code: 0,
  session_id: "s1",
  cost_usd: 0.05,
  summary: "Há um arquivo.",
  retry_of: null,
  turns: 1,
  model: "sonnet",
};

const events: TaskEvent[] = [
  { type: "user_message", text: "liste os arquivos" },
  { type: "message", text: "Há um arquivo." },
  { type: "result", text: "Há um arquivo.", is_error: false, cost_usd: 0.05, duration_ms: 900 },
].map((e, i) => ({ ...e, task_id: base.id, seq: i + 1, ts: minutesAgo(2) }) as TaskEvent);

const accounts = (ttl: "5m" | "1h", chosen?: "5m" | "1h"): ClaudeAccounts => ({
  automatic: true,
  accounts: [
    { name: "claude", path: "/home/u/.claude", login: "claude auth login", primary: true, detected: true, has_sessions: true, statusline: "none",
      cache_ttl_effective: ttl, cache_ttl_default: ttl, ...(chosen ? { cache_ttl: chosen } : {}) },
  ],
});

class FakeSocket {
  readyState = 1;
  onopen: (() => void) | null = null;
  onmessage: ((m: { data: string }) => void) | null = null;
  onclose: (() => void) | null = null;
  constructor() {
    queueMicrotask(() => this.onopen?.());
  }
  send() {}
  close() {}
}

function setup(task: Task) {
  vi.spyOn(api, "tasks").mockResolvedValue([task]);
  vi.spyOn(api, "task").mockImplementation(async (id) => {
    if (id === task.id) return task;
    throw new ApiError("tarefa não encontrada", 404);
  });
  vi.spyOn(api, "taskTree").mockResolvedValue([task]);
}

beforeEach(() => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  vi.restoreAllMocks();
  vi.stubGlobal("WebSocket", FakeSocket);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, completed: 1 });
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "events").mockResolvedValue(events);
  vi.spyOn(api, "agents").mockResolvedValue([{ kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true }]);
  vi.spyOn(api, "models").mockResolvedValue([
    { id: "sonnet", name: "Sonnet", description: null, provider: null, default: true, efforts: ["low", "high"], default_effort: "low" },
    { id: "opus", name: "Opus", description: null, provider: null, default: false, efforts: ["low", "high"], default_effort: "high" },
  ]);
  vi.spyOn(api, "claudeAccounts").mockResolvedValue(accounts("5m"));
  setup(base);
});

afterEach(() => {
  vi.unstubAllGlobals();
  localStorage.clear();
});

function renderTask(task: Task) {
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={queryClient}>
      <RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: [`/tasks/${task.id}`] }))} />
    </QueryClientProvider>,
  );
}

const pickOpus = async () => {
  await screen.findByText("Há um arquivo.", { selector: "p" });
  await waitFor(() => expect(api.claudeAccounts).toHaveBeenCalled());
  fireEvent.click(await screen.findByRole("button", { name: /^Modelo e esforço: / }));
  fireEvent.click(await screen.findByRole("menuitemradio", { name: "Opus" }));
};

test("trocar de modelo com o cache quente pergunta antes; cancelar mantém o modelo e continuar troca", async () => {
  renderTask(base);
  await pickOpus();
  const dialog = await screen.findByRole("alertdialog", { name: "Trocar de modelo no meio da conversa?" });
  expect(dialog.textContent).toContain("relê a conversa inteira sem o cache");
  fireEvent.click(within(dialog).getByRole("button", { name: "Manter o modelo" }));
  await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
  expect(screen.getByRole("button", { name: /^Modelo e esforço: Sonnet/ })).toBeTruthy();

  // O menu de modelo fica aberto atrás da pergunta (escolher um modelo não o fecha), ainda no Sonnet.
  expect(screen.getByRole("menuitemradio", { name: "Sonnet" }).getAttribute("aria-checked")).toBe("true");
  fireEvent.click(screen.getByRole("menuitemradio", { name: "Opus" }));
  fireEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Trocar de modelo" }));
  expect(await screen.findByRole("button", { name: "Modelo e esforço (alterados): Opus · Alto (padrão)" })).toBeTruthy();
});

test("com o cache frio (passou do prazo da conta), troca sem perguntar", async () => {
  const cold = { ...base, finished_at: minutesAgo(10) };
  setup(cold);
  renderTask(cold);
  await pickOpus();
  expect(await screen.findByRole("button", { name: "Modelo e esforço (alterados): Opus · Alto (padrão)" })).toBeTruthy();
  expect(screen.queryByRole("alertdialog")).toBeNull();
});

test("com o prazo de 1 hora da conta, dez minutos ainda é cache quente", async () => {
  vi.spyOn(api, "claudeAccounts").mockResolvedValue(accounts("1h"));
  const later = { ...base, finished_at: minutesAgo(10) };
  setup(later);
  renderTask(later);
  await pickOpus();
  expect(await screen.findByRole("alertdialog", { name: "Trocar de modelo no meio da conversa?" })).toBeTruthy();
});

test("começar a digitar aquece a sessão uma vez por turno, em silêncio, mesmo com falha", async () => {
  const warm = vi.spyOn(api, "warmTask").mockRejectedValue(new Error("caiu"));
  renderTask(base);
  await screen.findByText("Há um arquivo.", { selector: "p" });
  const field = screen.getByRole("textbox", { name: "Continuar a conversa" });
  fireEvent.input(field, { target: { value: "o" } });
  fireEvent.input(field, { target: { value: "ol" } });
  fireEvent.input(field, { target: { value: "olá" } });
  await waitFor(() => expect(warm).toHaveBeenCalledTimes(1));
  expect(warm).toHaveBeenCalledWith(base.id);
  await act(async () => {});
  expect(screen.queryByRole("alert")).toBeNull();
  expect((field as HTMLTextAreaElement).value).toBe("olá");
});

test("também aquece a tarefa de outros agents com sessão viva (rodando e sem sessão ficam no teste de warmKey)", async () => {
  const warm = vi.spyOn(api, "warmTask").mockResolvedValue({ outcome: "opened" });
  const codex = { ...base, agent: "codex" as const };
  setup(codex);
  renderTask(codex);
  await screen.findByText("Há um arquivo.", { selector: "p" });
  fireEvent.input(screen.getByRole("textbox", { name: "Continuar a conversa" }), { target: { value: "oi" } });
  await waitFor(() => expect(warm).toHaveBeenCalledTimes(1));
  expect(warm).toHaveBeenCalledWith(codex.id);
});

test("contas: o prazo do cache tem o padrão do Claude Code (com o que vale), 5 minutos e 1 hora", async () => {
  applyLanguage("pt-BR");
  vi.spyOn(api, "claudeAccounts").mockResolvedValue(accounts("1h"));
  const set = vi.spyOn(api, "setClaudeCacheTtl").mockImplementation(async (_, ttl) => accounts("1h", ttl ?? undefined));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><ClaudeAccountsSettings /></QueryClientProvider>);
  const control = within(await screen.findByRole("radiogroup", { name: "Prazo do cache de prompt de claude" }));
  expect(control.getByRole("radio", { name: "Padrão do Claude Code (1 hora)" }).getAttribute("aria-checked")).toBe("true");
  expect(screen.getByText(/1 hora ajuda em esperas longas/)).toBeTruthy();

  fireEvent.click(control.getByRole("radio", { name: "5 minutos" }));
  await waitFor(() => expect(set).toHaveBeenCalledWith("claude", "5m"));
  await waitFor(() => expect(control.getByRole("radio", { name: "5 minutos" }).getAttribute("aria-checked")).toBe("true"));

  fireEvent.click(control.getByRole("radio", { name: "Padrão do Claude Code (1 hora)" }));
  await waitFor(() => expect(set).toHaveBeenCalledWith("claude", null));
});

test("contas: a recusa do daemon aparece na conta", async () => {
  applyLanguage("pt-BR");
  vi.spyOn(api, "claudeAccounts").mockResolvedValue(accounts("5m"));
  vi.spyOn(api, "setClaudeCacheTtl").mockRejectedValue(new Error("conta desconhecida"));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><ClaudeAccountsSettings /></QueryClientProvider>);
  const control = within(await screen.findByRole("radiogroup", { name: "Prazo do cache de prompt de claude" }));
  fireEvent.click(control.getByRole("radio", { name: "1 hora" }));
  expect((await screen.findByRole("alert")).textContent).toBe("conta desconhecida");
});

test("contas: o padrão mostra o prazo do Claude Code sem escolha, não o escolhido", async () => {
  applyLanguage("pt-BR");
  const [primary] = accounts("1h", "1h").accounts;
  vi.spyOn(api, "claudeAccounts").mockResolvedValue({ automatic: true, accounts: [{ ...primary!, cache_ttl_default: "5m" }] });
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><ClaudeAccountsSettings /></QueryClientProvider>);
  const control = within(await screen.findByRole("radiogroup", { name: "Prazo do cache de prompt de claude" }));
  expect(control.getByRole("radio", { name: "1 hora" }).getAttribute("aria-checked")).toBe("true");
  expect(control.getByRole("radio", { name: "Padrão do Claude Code (5 minutos)" }).getAttribute("aria-checked")).toBe("false");
});
