// Layout da conversa (ADR 0066): o que o usuário move ou esconde muda no chat e na tarefa, na hora, e a peça de um
// plugin entra nos mesmos lugares.
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type PluginInfo, type Task } from "@/api";
import { runAction } from "@/lib/actions";
import { CHAT_PRESETS, DEFAULT_CHAT_LAYOUT } from "@/lib/chat-layout";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

const toasts = vi.hoisted(() => vi.fn());
vi.mock("@ui-sdk/react/toast", async (original) => ({ ...await original<object>(), toast: Object.assign(toasts, { success: vi.fn(), error: vi.fn() }) }));

const ts = "2026-12-20T00:00:00Z";
const task: Task = { ...taskDefaults,
  id: "11111111-2222-3333-4444-555555555555", agent: "claude_code", prompt: "liste os arquivos", cwd: "/dev/app", role: null,
  model: null, autonomy: "full", status: "completed", created_at: ts, started_at: ts, finished_at: ts, exit_code: 0,
  session_id: "s1", cost_usd: 0.5, summary: "feito", retry_of: null, turns: 1,
};
const plugin = (slot?: "above") => ({
  id: "todo", status: "enabled", actions: [{ id: "chat", label: "Pendências", location: "chat", ...(slot && { slot }) }],
}) as unknown as PluginInfo;

const saved = () => JSON.parse(localStorage.getItem("av.settings")!).chatLayout;
const settings = (patch: object) => localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false, ...patch }));

function setup(current: Task = task, plugins: PluginInfo[] = []) {
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "tasks").mockResolvedValue([current]);
  vi.spyOn(api, "dashboardTasks").mockResolvedValue([]);
  vi.spyOn(api, "task").mockResolvedValue(current);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "workspaces").mockResolvedValue([]);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "terminals").mockResolvedValue([]);
  vi.spyOn(api, "usage").mockResolvedValue([]);
  vi.spyOn(api, "bots").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "plugins").mockResolvedValue(plugins);
}

beforeEach(() => {
  localStorage.clear();
  settings({});
  vi.restoreAllMocks();
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    send() {}
    close() {}
  });
});
afterEach(() => {
  cleanup();
  localStorage.clear();
  vi.unstubAllGlobals();
});

async function open(path: string) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [path] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  await screen.findByRole("textbox", { name: "Continuar a conversa" });
}
const taskPath = `/tasks/${task.id}`;
const chatPath = `/chat/${task.id}`;
const box = () => screen.getByRole("textbox", { name: "Continuar a conversa" });
const form = () => box().closest("form")!;
const customize = async () => {
  act(() => void runAction("view.customizeChat"));
  return within(await screen.findByRole("dialog", { name: "Personalizar conversa" }));
};

test("esconder uma peça no editor vale na hora, fica gravado, e restaurar traz de volta", async () => {
  setup();
  await open(taskPath);
  expect(screen.getByRole("button", { name: "Arquivos" })).toBeTruthy();
  const editor = await customize();
  fireEvent.click(editor.getByRole("button", { name: "Mostrar Arquivos (tarefa)" }));
  await waitFor(() => expect(screen.queryByRole("button", { name: "Arquivos", hidden: true })).toBeNull());
  expect(saved().hidden).toEqual(["files"]);
  fireEvent.click(editor.getByRole("button", { name: "Restaurar padrão" }));
  await waitFor(() => expect(screen.getByRole("button", { name: "Arquivos", hidden: true })).toBeTruthy());
  expect(saved()).toEqual(DEFAULT_CHAT_LAYOUT);
});

test("salva o layout com nome, troca pelo menu da conversa e apaga", async () => {
  setup();
  await open(taskPath);
  const settingsNow = () => JSON.parse(localStorage.getItem("av.settings")!);
  let editor = await customize();
  fireEvent.click(editor.getByRole("button", { name: "Mostrar Arquivos (tarefa)" }));
  fireEvent.input(editor.getByRole("textbox", { name: "Nome do layout" }), { target: { value: "revisão" } });
  fireEvent.click(editor.getByRole("button", { name: "Salvar layout" }));
  const chip = await editor.findByRole("button", { name: "revisão" });
  expect(chip.getAttribute("aria-pressed")).toBe("true");
  // Com o mesmo nome, o botão avisa que substitui.
  fireEvent.input(editor.getByRole("textbox", { name: "Nome do layout" }), { target: { value: "Revisão" } });
  expect(editor.getByRole("button", { name: "Substituir “revisão”" })).toBeTruthy();
  fireEvent.click(editor.getByRole("button", { name: "Padrão" }));
  await waitFor(() => expect(settingsNow().chatLayout).toEqual(DEFAULT_CHAT_LAYOUT));
  fireEvent.click(editor.getByRole("button", { name: "Concluir" }));
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Personalizar conversa" })).toBeNull());

  fireEvent.click(screen.getByRole("button", { name: "Mais" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Layout da conversa" }));
  expect((await screen.findByRole("menuitemradio", { name: "Padrão" })).getAttribute("aria-checked")).toBe("true");
  fireEvent.click(screen.getByRole("menuitemradio", { name: "revisão" }));
  await waitFor(() => expect(settingsNow().chatLayout.hidden).toEqual(["files"]));
  await waitFor(() => expect(screen.queryByRole("button", { name: "Arquivos", hidden: true })).toBeNull());

  editor = await customize();
  fireEvent.click(editor.getByRole("button", { name: "Apagar o layout “revisão”" }));
  await waitFor(() => expect(settingsNow().savedChatLayouts).toEqual([]));
  // Apagar o nome não muda a conversa.
  expect(settingsNow().chatLayout.hidden).toEqual(["files"]);
});

test("trocar um layout sem nome avisa e dá para desfazer", async () => {
  settings({ chatLayout: { slots: DEFAULT_CHAT_LAYOUT.slots, hidden: ["pin"] } });
  setup();
  await open(taskPath);
  const editor = await customize();
  fireEvent.click(editor.getByRole("button", { name: "Foco" }));
  await waitFor(() => expect(saved().hidden).toContain("cost"));
  expect(toasts).toHaveBeenCalledWith("Seu layout sem nome foi trocado", expect.anything());
  const action = toasts.mock.calls.at(-1)![1] as { action: { onAction: () => void } };
  act(() => action.action.onAction());
  await waitFor(() => expect(saved().hidden).toEqual(["pin"]));
});

test("a peça essencial não tem o botão de esconder", async () => {
  setup();
  await open(taskPath);
  const editor = await customize();
  expect(editor.queryByRole("button", { name: "Mostrar Enviar" })).toBeNull();
  expect(editor.queryByRole("button", { name: "Mostrar Avisos" })).toBeNull();
  expect(editor.getAllByRole("img", { name: "Muda de lugar, mas não se esconde" })).toHaveLength(7);
});

test("pelo teclado, a peça só para nos lugares que a aceitam", async () => {
  setup();
  await open(taskPath);
  const editor = await customize();
  const item = () => editor.getByText("Contexto usado").closest<HTMLElement>("[role=listitem]")!;
  item().focus();
  fireEvent.keyDown(item(), { key: " " });
  fireEvent.keyDown(item(), { key: "ArrowLeft" });
  fireEvent.keyDown(item(), { key: "ArrowLeft" });
  // Dali para trás só há o cabeçalho e o que fica acima do campo, que não recebem essa peça.
  fireEvent.keyDown(item(), { key: "ArrowLeft" });
  fireEvent.keyDown(item(), { key: " " });
  await waitFor(() => expect(saved().slots.tools).toContain("context"));
  expect(saved().slots.line).not.toContain("context");
});

test("o botão do cabeçalho levado para o campo funciona ali e não envia a mensagem", async () => {
  settings({ chatLayout: CHAT_PRESETS.atHand });
  setup();
  const send = vi.spyOn(api, "sendMessage").mockResolvedValue(task);
  await open(taskPath);
  fireEvent.input(box(), { target: { value: "rascunho" } });
  const files = within(form()).getByRole("button", { name: "Arquivos" });
  expect(files.getAttribute("type")).toBe("button");
  fireEvent.click(files);
  await waitFor(() => expect(files.getAttribute("aria-expanded")).toBe("true"));
  // Um formulário aberto por uma peça do campo (um diálogo, um painel) sobe até o do campo pela árvore do React.
  const inner = document.createElement("form");
  files.parentElement!.append(inner);
  fireEvent.submit(inner);
  expect(send).not.toHaveBeenCalled();
  expect((box() as HTMLTextAreaElement).value).toBe("rascunho");
  fireEvent.submit(form());
  await waitFor(() => expect(send).toHaveBeenCalled());
});

test("na tarefa encerrada, sem o campo, o que foi levado para ele volta ao cabeçalho", async () => {
  const slots = { ...DEFAULT_CHAT_LAYOUT.slots, actions: DEFAULT_CHAT_LAYOUT.slots.actions.filter((id) => id !== "close"), tools: [...DEFAULT_CHAT_LAYOUT.slots.tools, "close"] };
  settings({ chatLayout: { slots, hidden: [] } });
  setup({ ...task, closed_at: ts });
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}>
    <RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: [taskPath] }))} />
  </QueryClientProvider>);
  expect(await screen.findByRole("button", { name: /Reabrir/ })).toBeTruthy();
  expect(screen.queryByRole("textbox", { name: "Continuar a conversa" })).toBeNull();
});

test("o mesmo layout vale no chat, e o foco esconde pasta e custo", async () => {
  settings({ chatLayout: CHAT_PRESETS.focus });
  setup({ ...task, chat: true });
  await open(chatPath);
  const header = document.querySelector(".av-chat-reading header")!;
  expect(header.textContent).not.toContain("app");
  expect(within(form()).queryByText("Claude Code")).toBeNull();
  expect(within(form()).getByRole("combobox", { name: "Permissões da mensagem" })).toBeTruthy();
});

test("o plugin aparece também na tarefa, como botão, e no lugar sugerido abre ali mesmo fora do formulário", async () => {
  const panel = vi.spyOn(api, "pluginAction");
  setup(task, [plugin()]);
  panel.mockResolvedValue({ text: "Três abertas", fields: {} });
  await open(taskPath);
  expect(await screen.findByRole("button", { name: "Pendências" })).toBeTruthy();
  expect(panel).not.toHaveBeenCalled();
  cleanup();

  setup(task, [plugin("above")]);
  panel.mockResolvedValue({ text: "Três abertas", fields: {}, blocks: [
    { type: "form", id: "novo", label: "Criar", inputs: [{ id: "titulo", label: "Título", required: false }] },
  ] });
  const send = vi.spyOn(api, "sendMessage").mockResolvedValue(task);
  await open(taskPath);
  const region = await screen.findByRole("region", { name: "Pendências" });
  const field = await within(region).findByLabelText("Título");
  expect(form().contains(region)).toBe(false);
  fireEvent.input(field, { target: { value: "x" } });
  fireEvent.submit(field.closest("form")!);
  await waitFor(() => expect(panel).toHaveBeenLastCalledWith("todo", "chat", task.id, true,
    { id: "novo", values: { titulo: "x" } }, { surface: "chat", project_id: undefined }));
  expect(send).not.toHaveBeenCalled();
});
