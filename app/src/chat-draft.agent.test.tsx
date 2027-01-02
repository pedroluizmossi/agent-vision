// O rascunho da primeira mensagem (Home e chat novo): guardado por contexto até o envio dar certo. E, com o
// Assistente escolhido, nada na tela promete chamar um bot.
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type Bot, type Preset, type Project, type Task, type Workspace } from "@/api";
import { chatDraftKey } from "@/hooks/use-chat-draft";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

const ts = "2026-12-20T00:00:00Z";
const projects: Project[] = [
  { id: "p1", name: "app", path: "/dev/app", created_at: ts },
  { id: "p2", name: "lib", path: "/dev/lib", created_at: ts },
];
const space: Workspace = {
  id: "loja", name: "Loja", projects: ["p1"], primary_for: [], revision: 1,
  instructions: "", connections: [], skills: [], shared_folders: false, paused: false, defaults: {},
};
const created: Task = { ...taskDefaults,
  id: "11111111-2222-3333-4444-555555555555", agent: "claude_code", prompt: "oi", cwd: "/dev/app", role: null, model: null,
  autonomy: "full", status: "completed", chat: true, created_at: ts, started_at: ts, finished_at: ts, exit_code: 0,
  session_id: "s1", cost_usd: null, summary: "feito", retry_of: null, turns: 1,
};
const revisor = { id: "b1", name: "Revisor", description: "Revisa diffs.", avatar: null } as unknown as Bot;
const preset = { id: "pa", name: "Assistente", agent: "claude_code", model: null, autonomy: "full" } as unknown as Preset;

beforeEach(() => {
  localStorage.clear();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  vi.restoreAllMocks();
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    send() {}
    close() {}
  });
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "dashboardTasks").mockResolvedValue([]);
  vi.spyOn(api, "task").mockResolvedValue(created);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "projects").mockResolvedValue(projects);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "projectFileIndex").mockResolvedValue({ files: ["README.md"], truncated: false });
  vi.spyOn(api, "workspaces").mockResolvedValue([space]);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "terminals").mockResolvedValue([]);
  vi.spyOn(api, "usage").mockResolvedValue([]);
  vi.spyOn(api, "bots").mockResolvedValue([revisor]);
  vi.spyOn(api, "assistant").mockResolvedValue({ level: "full", actions_per_hour: 30 });
  vi.spyOn(api, "assistantActions").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
  ]);
});

afterEach(() => {
  localStorage.clear();
  vi.unstubAllGlobals();
});

function renderAt(path: string) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [path] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  return router;
}
type Router = ReturnType<typeof renderAt>;

const go = (router: Router, path: string) => act(async () => { router.history.push(path); });
const field = async () => (await screen.findByRole("textbox", { name: "Mensagem" })) as HTMLTextAreaElement;
const write = async (value: string) => fireEvent.input(await field(), { target: { value } });
const send = async () => {
  const button = screen.getByRole("button", { name: "Enviar" });
  await waitFor(() => expect(button).toHaveProperty("disabled", false));
  fireEvent.click(button);
};
const leave = async (router: Router) => {
  await go(router, "/usage");
  await waitFor(() => expect(screen.queryByRole("textbox", { name: "Mensagem" })).toBeNull());
};

test("o rascunho volta depois de navegar e de reabrir o app, cada contexto com o seu", async () => {
  const router = renderAt("/");
  await write("da home");
  const places = ["/chat", "/chat?workspace=loja"];
  for (const place of places) {
    await leave(router);
    await go(router, place);
    // Nada do que foi escrito nos outros lugares aparece aqui.
    expect((await field()).value).toBe("");
    await write(`em ${place}`);
  }
  for (const place of places) {
    await leave(router);
    await go(router, place);
    expect((await field()).value).toBe(`em ${place}`);
  }
  // A tela de chat tem um rascunho só, qualquer que seja o projeto em foco.
  for (const place of ["/chat?project=p1", "/chat?project=p2"]) {
    await go(router, place);
    await waitFor(async () => expect((await field()).value).toBe("em /chat"));
  }

  await leave(router);
  await go(router, "/");
  expect((await field()).value).toBe("da home");
  cleanup();
  renderAt("/");
  expect((await field()).value).toBe("da home");
});

test("o envio com erro mantém o rascunho, e o envio que dá certo o apaga só daquele contexto", async () => {
  localStorage.setItem(chatDraftKey("home"), JSON.stringify("da home"));
  const submit = vi.spyOn(api, "submit").mockRejectedValueOnce(new Error("daemon ocupado")).mockResolvedValue(created);
  const router = renderAt("/chat?project=p1");
  await write("corrija o login");
  await send();
  await screen.findByText("daemon ocupado");
  expect((await field()).value).toBe("corrija o login");
  await leave(router);
  await go(router, "/chat?project=p1");
  expect((await field()).value).toBe("corrija o login");

  await send();
  await waitFor(() => expect(router.state.location.pathname).toBe(`/chat/${created.id}`));
  expect(submit).toHaveBeenCalledTimes(2);
  await leave(router);
  await go(router, "/chat?project=p1");
  expect((await field()).value).toBe("");
  await leave(router);
  await go(router, "/");
  expect((await field()).value).toBe("da home");
});

test("o rascunho some também quando a tela é trocada antes de o envio terminar", async () => {
  let finish = (_task: Task) => {};
  vi.spyOn(api, "submit").mockImplementation(() => new Promise((resolve) => { finish = resolve; }));
  const router = renderAt("/chat");
  await write("corrija o login");
  await send();
  await waitFor(() => expect(api.submit).toHaveBeenCalled());
  await leave(router);
  expect(localStorage.getItem(chatDraftKey("chat"))).toContain("corrija o login");
  await act(async () => finish(created));
  await waitFor(() => expect(localStorage.getItem(chatDraftKey("chat"))).toBeNull());
});

test("delegar pela Home apaga o rascunho no sucesso e o mantém no erro", async () => {
  vi.spyOn(api, "submit").mockRejectedValueOnce(new Error("daemon ocupado")).mockResolvedValue({ ...created, chat: false });
  const router = renderAt("/");
  await write("corrija o teste");
  fireEvent.click(screen.getByRole("radio", { name: "Delegar" }));
  const quick = within(screen.getByRole("textbox", { name: "Pedido rápido" }).closest("form")!);
  fireEvent.click(quick.getByRole("button", { name: "Enviar" }));
  await quick.findByText("daemon ocupado");
  expect(localStorage.getItem(chatDraftKey("home"))).toContain("corrija o teste");
  fireEvent.click(quick.getByRole("button", { name: "Enviar" }));
  await waitFor(() => expect(router.state.location.pathname).toBe(`/tasks/${created.id}`));
  expect(localStorage.getItem(chatDraftKey("home")) ?? '""').toBe('""');
});

test("com o Assistente escolhido, nem a dica nem o seletor falam em bot, e o envio vai a ele", async () => {
  const runBot = vi.spyOn(api, "runBot");
  vi.spyOn(api, "openAssistant").mockResolvedValue({ preset, cwd: "/dados/assistant", settings: { level: "full", actions_per_hour: 30 } });
  const submit = vi.spyOn(api, "submit").mockResolvedValue(created);
  const router = renderAt("/chat?project=p1");
  fireEvent.focus(await field());
  await write("@Revisor revise o diff");
  // Numa pasta de projeto, a promessa vale: a dica aparece.
  await screen.findByText(/A conversa abre com um pedido ao Revisor/);

  // Sem texto, o rascunho solta a pasta em que começou.
  await write("");
  await leave(router);
  localStorage.setItem("av.chatFolder", JSON.stringify("@assistant"));
  await go(router, "/chat");
  const input = await field();
  await waitFor(() => expect(screen.getByRole("combobox", { name: "Onde o chat roda" }).textContent).toContain("Assistente"));
  fireEvent.focus(input);
  await write("@");
  expect(screen.queryByRole("option", { name: /Revisor/ })).toBeNull();
  expect(screen.getByRole("button", { name: "Inserir referência" })).toHaveProperty("disabled", true);
  await write("@Revisor revise o diff");
  expect(screen.queryByText(/pedido ao Revisor/)).toBeNull();
  await send();
  await waitFor(() => expect(submit).toHaveBeenCalled());
  expect(submit.mock.calls[0][0]).toMatchObject({ prompt: "@Revisor revise o diff", meta: { "assistant.role": "conversation" } });
  expect(runBot).not.toHaveBeenCalled();
});

test("uma sugestão não apaga o que já estava escrito, e outra sugestão ocupa o lugar da anterior", async () => {
  renderAt("/chat?project=p1");
  const chip = (name: string) => fireEvent.click(screen.getByRole("button", { name }));
  await field();
  // Antes de os projetos chegarem, as sugestões são as do assistente.
  await screen.findByRole("button", { name: "Explique a arquitetura" });
  chip("Explique a arquitetura");
  chip("Revise mudanças locais");
  await waitFor(async () => expect((await field()).value).toBe("Revise as alterações locais no repositório e aponte riscos ou melhorias."));

  await write("o login falha no Firefox");
  chip("Explique a arquitetura");
  await waitFor(async () => expect((await field()).value)
    .toBe("o login falha no Firefox\n\nExplique a arquitetura deste projeto e os principais pontos de entrada."));
});

test("o chat novo abre o menu com os comandos que a CLI disse no projeto, sem o que pede uma conversa", async () => {
  const known = vi.spyOn(api, "projectCommands").mockResolvedValue([
    { name: "compact", skill: false }, { name: "revisar", skill: false, description: "Revisa o que mudou" }, { name: "pdf", skill: true },
  ]);
  vi.spyOn(HTMLElement.prototype, "scrollIntoView").mockImplementation(() => {});
  renderAt("/chat?project=p1");
  fireEvent.focus(await field());
  await screen.findByRole("button", { name: "Comandos de barra" });
  expect(known).toHaveBeenCalledWith("p1", "claude_code");
  await write("/");
  expect(await screen.findByText("/revisar")).toBeTruthy();
  expect(screen.getByText("/pdf")).toBeTruthy();
  expect(screen.queryByText("/compact")).toBeNull();
  fireEvent.click(screen.getByText("/revisar"));
  await waitFor(async () => expect((await field()).value).toBe("/revisar "));
});
