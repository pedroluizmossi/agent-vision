import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api, type ActiveSession } from "@/api";
import { createAppRouter } from "@/router";
import { activeSessionDefaults, sessionDefaults, taskCountsDefaults } from "@/test/fixtures";

const cwd = "/projetos/meu app";
const now = Date.now();
const session = (id: string, minutesAgo: number) => ({
  ...sessionDefaults, agent: "codex" as const, id, title: `Sessão ${id}`, cwd, updated_at_ms: now - minutesAgo * 60_000, archived: false,
});
const active = (id: string, extra: Partial<ActiveSession>): ActiveSession => ({
  ...activeSessionDefaults, agent: "codex", id, cwd, title: null, last_event_at: new Date(now).toISOString(), ...extra,
});
const child = (id: string) => ({ id, title: `Ajudante ${id}`, last_event_at: new Date(now).toISOString(), model: "gpt-mini", started_at: null, recent: [{ kind: "tool" as const, text: `lendo ${id}`, at: null }] });
const rodando = active("roda", {
  phase: "running", children: [child("a"), child("b")],
  recent: [{ kind: "agent", text: "vou testar", at: null }, { kind: "tool", text: "Bash: pnpm test", at: null }],
});

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

async function open(settings: object, sessions = [session("parada", 5), session("espera", 50), session("fim", 60), session("roda", 70)], path = "/", live?: ActiveSession[]) {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([{ id: "p1", name: "meu app", path: cwd, created_at: "2026-11-24T00:00:00Z" }]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "sessions").mockResolvedValue({ sessions, unreadable: 0 });
  vi.spyOn(api, "sessionStats").mockResolvedValue(["parada", "roda"].map((id) => ({
    agent: "codex" as const, id, models: ["gpt-6"], tokens: { input: 1200, output: 300, cached: 50 }, cost_usd: null, cost_estimated: false,
    api_equivalent_usd: null, plan: null, messages: 12, tool_calls: 8, tool_errors: 2,
    first_at: "2026-11-24T10:00:00Z", last_at: "2026-11-24T10:05:00Z",
  })));
  const fetched = vi.spyOn(api, "activeSessions").mockResolvedValue(live ?? [
    rodando, active("espera", { phase: "waiting", recent: [{ kind: "agent", text: "pronto", at: null }] }), active("fim", { phase: "ended" }),
  ]);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", ...settings }));
  localStorage.setItem("av.sidebar", JSON.stringify({ open: { p1: true } }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [path] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  const list = within(await screen.findByRole("listbox", { name: "Sessões — meu app" }));
  return { list, fetched, router };
}
type List = { getAllByRole: (role: "option") => HTMLElement[] };
const cards = (list: List) => list.getAllByRole("option").filter((o) => !o.hasAttribute("data-subtasks-toggle"));
const ids = (list: List) => cards(list).map((o) => o.textContent!.match(/Sessão \w+/)![0].slice(7));

test("tudo: ordem, ação, subagents, aguardando e dica com equivalente acessível", async () => {
  const { list } = await open({});
  await waitFor(() => expect(ids(list)).toEqual(["roda", "espera", "parada", "fim"]));
  expect(list.getByRole("option", { name: "Mostrar 2 subagents" })).toBeTruthy();
  expect(await screen.findByRole("button", { name: "Sessões · 4 · 1 rodando · 1 aguardando" })).toBeTruthy();

  const [run, wait, idle, ended] = cards(list);
  await waitFor(() => expect(run!.textContent).toContain("gpt-6"));
  expect(run!.textContent).toContain("Rodando: ");
  expect(within(run!).getByText("Bash: pnpm test")).toBeTruthy();
  expect(within(run!).getByText("12 mensagens")).toBeTruthy();

  expect(wait!.textContent).toContain("Aguardando você: ");
  expect(within(wait!).getByText("aguardando você").parentElement!.querySelector("time")).toBeTruthy();
  expect(within(wait!).queryByText("pronto")).toBeNull();
  // A forma muda com o estado, não só a cor.
  expect(run!.querySelector("[data-phase] svg")).toBeNull();
  expect(wait!.querySelector("[data-phase] svg")).toBeTruthy();

  expect(idle!.querySelector("[data-phase]")).toBeNull();
  expect(ended!.querySelector("[data-phase]")).toBeNull();
  const tip = within(idle!).getByText(/2 erros de ferramenta · Tokens \(entrada \/ cache \/ saída\): 1\.200 \/ 50 \/ 300 · Duração:/);
  expect(tip.className).toContain("sr-only");
  expect(idle!.querySelector("[title*='2 erros de ferramenta']")).toBeTruthy();
  expect(within(idle!).getByText("gpt-6")).toBeTruthy();
});

test("só o estado: ordem e aguardando, sem modelo, ação nem dica", async () => {
  const { list } = await open({ sessionDetails: "state" });
  await waitFor(() => expect(ids(list)).toEqual(["roda", "espera", "parada", "fim"]));
  expect(list.getByText("aguardando você")).toBeTruthy();
  expect(list.queryByText("gpt-6")).toBeNull();
  expect(list.queryByText("Bash: pnpm test")).toBeNull();
  expect(list.queryByText(/erros de ferramenta/)).toBeNull();
});

test("compacto: como antes, sem consultar as sessões ativas", async () => {
  const { list, fetched } = await open({ sessionDetails: "compact" });
  await act(async () => {});
  expect(ids(list)).toEqual(["parada", "espera", "fim", "roda"]);
  expect(screen.getByRole("button", { name: "Sessões · 4" })).toBeTruthy();
  expect(list.queryByText("gpt-6")).toBeNull();
  expect(list.queryByText("aguardando você")).toBeNull();
  expect(fetched).not.toHaveBeenCalled();
});

test("a sessão viva além do limite da página e da idade máxima aparece no topo", async () => {
  const many = [...Array.from({ length: 14 }, (_, i) => session(`s${i}`, i + 1)), session("roda", 90 * 24 * 60)];
  const { list } = await open({ sessionMaxAge: "30" }, many);
  await waitFor(() => expect(ids(list)[0]).toBe("roda"));
  expect(cards(list)).toHaveLength(10);
  expect(screen.queryByText(/com mais de 30 dias/)).toBeNull();
});

test("todas as vivas aparecem, mesmo mais que uma página", async () => {
  const many = Array.from({ length: 14 }, (_, i) => session(`s${i}`, i + 1));
  const { list } = await open({}, many, "/", many.slice(0, 12).map((x) => active(x.id, { phase: "running" })));
  await waitFor(() => expect(list.getAllByRole("option")).toHaveLength(12));
  expect(screen.queryByRole("button", { name: "Mostrar menos" })).toBeNull();
});

test("os subagents abrem aninhados na sessão, como as subtarefas, e levam à conversa deles", async () => {
  const { list, router } = await open({});
  const toggle = await list.findByRole("option", { name: "Mostrar 2 subagents" });
  expect(list.queryByText("Ajudante a")).toBeNull();
  fireEvent.click(toggle);
  const nested = await list.findByRole("option", { name: /Ajudante a/ });
  expect(within(nested).getByText("lendo a")).toBeTruthy();
  expect(within(nested).getByText("gpt-mini")).toBeTruthy();
  expect(router.state.location.pathname).toBe("/");
  fireEvent.click(nested);
  await waitFor(() => expect(router.state.location.pathname).toBe("/sessions/codex/a"));
  fireEvent.click(list.getByRole("option", { name: "Esconder 2 subagents" }));
  await waitFor(() => expect(list.queryByText("Ajudante a")).toBeNull());
});

test("com a conversa de um subagent aberta, a sessão dele já vem expandida", async () => {
  const { list } = await open({}, undefined, "/sessions/codex/b");
  expect((await list.findByRole("option", { name: /Ajudante b/ })).getAttribute("aria-selected")).toBe("true");
});

const fundo = active("fundo", { phase: "background", background_subagents: 2, children: [child("a")] });
const tres = [session("parada", 5), session("espera", 50), session("fundo", 60), session("roda", 70)];
const vivas = [active("espera", { phase: "waiting" }), fundo, rodando];

test("em segundo plano: entre rodando e aguardando, com contagem, forma e texto próprios e os subagents", async () => {
  const { list } = await open({}, tres, "/", vivas);
  await waitFor(() => expect(ids(list)).toEqual(["roda", "fundo", "espera", "parada"]));
  expect(await screen.findByRole("button", { name: "Sessões · 4 · 1 rodando · 1 em segundo plano · 1 aguardando" })).toBeTruthy();
  const [, bg, wait] = cards(list);
  expect(within(bg!).getByText("Em segundo plano · 2")).toBeTruthy();
  expect(within(bg!).getByText(/^Em segundo plano: 2 subagents trabalhando:/).className).toContain("sr-only");
  expect(within(bg!).queryByText("aguardando você")).toBeNull();
  expect(bg!.querySelector("[data-phase=background] .lucide-hourglass")).toBeTruthy();
  expect(bg!.querySelector(".animate-pulse")).toBeNull();
  expect(wait!.querySelector("[data-phase=waiting] .lucide-hand")).toBeTruthy();
  expect(list.getByRole("option", { name: "Mostrar 1 subagent" })).toBeTruthy();
});

test("em segundo plano: só o estado mostra, compacto não", async () => {
  const state = await open({ sessionDetails: "state" }, tres, "/", vivas);
  await waitFor(() => expect(ids(state.list)).toEqual(["roda", "fundo", "espera", "parada"]));
  expect(state.list.getByText("Em segundo plano · 2")).toBeTruthy();
  expect(state.list.queryByRole("option", { name: "Mostrar 1 subagent" })).toBeNull();
});

test("em segundo plano: compacto não mostra", async () => {
  const { list } = await open({ sessionDetails: "compact" }, tres, "/", vivas);
  await act(async () => {});
  expect(list.queryByText(/Em segundo plano/)).toBeNull();
});

test("o menu copia o ID da sessão clicada sem navegar", async () => {
  const writeText = vi.fn().mockResolvedValue(undefined);
  Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
  const { list, router } = await open({});
  fireEvent.contextMenu(await list.findByText("Sessão espera"));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Copiar ID" }));
  expect(writeText).toHaveBeenCalledWith("espera");
  expect(router.state.location.pathname).toBe("/");
});

test("continuar a sessão pelo menu deixa o destino e a instrução para o usuário", async () => {
  const { list } = await open({});
  fireEvent.contextMenu(await list.findByText("Sessão espera"));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Continuar sessão" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Continuar esta sessão" }));
  expect(dialog.getByText("Chat do painel")).toBeTruthy();
  expect(dialog.getByText("Tarefa")).toBeTruthy();
});
