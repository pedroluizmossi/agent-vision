import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Attachment, type PluginInfo, type PluginManifest, type Task, type TaskEvent, type TerminalInfo } from "@/api";
import { panel } from "@/lib/bottom-panel";
import { keys } from "@/lib/daemon/cache";
import { setLastLocation } from "@/lib/sidebar-state";
import type { UserSettings } from "@/lib/user-settings";
import { createAppRouter } from "@/router";
import { taskDefaults, taskCountsDefaults } from "@/test/fixtures";

const agent = createAgent();

// O xterm não roda no jsdom: a tela do terminal vira um marcador com o rótulo.
vi.mock("@/components/TerminalView", () => ({
  TerminalScreen: ({ label }: { label: string }) => <div role="img" aria-label={label} />,
  TerminalPage: () => null,
}));

const project = { id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" };

const chat: Task = { ...taskDefaults,
  id: "c0ffee00-2222-3333-4444-555555555555",
  agent: "claude_code",
  prompt: "Onde fica a autenticação?",
  cwd: project.path,
  role: null,
  model: null,
  autonomy: "read_only",
  status: "completed",
  created_at: "2026-11-24T00:00:00Z",
  started_at: "2026-11-24T00:00:00Z",
  finished_at: "2026-11-24T00:00:10Z",
  exit_code: 0,
  session_id: "s1",
  cost_usd: 0.02,
  summary: "Em src/auth.",
  retry_of: null,
  turns: 1,
  chat: true,
};

afterEach(() => {
  localStorage.clear();
  panel.reload();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const routerAt = (route: string) => createAppRouter(createMemoryHistory({ initialEntries: [route] }));

function setup({ strict = false, route = "/", router = routerAt(route), settings }: {
  strict?: boolean; route?: string; router?: ReturnType<typeof routerAt>; settings?: Partial<UserSettings>;
} = {}) {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
    { kind: "codex", label: "Codex", binary: "codex", path: null, available: false },
  ]);
  vi.spyOn(api, "task").mockResolvedValue(chat);
  vi.spyOn(api, "services").mockResolvedValue([]);
  vi.spyOn(api, "events").mockResolvedValue([
    { type: "user_message", text: chat.prompt, task_id: chat.id, seq: 1, ts: chat.created_at },
    { type: "message", text: "Em src/auth.", task_id: chat.id, seq: 2, ts: chat.created_at },
  ]);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", ...settings }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={client}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
    { reactStrictMode: strict },
  );
  return client;
}

const openPanel = async () => {
  fireEvent.click(await screen.findByRole("button", { name: "Chats e terminais" }));
  return screen.findByRole("region", { name: "Painel" });
};

test("um chat solto começa com a autonomia padrão, fica fora da lateral e pode virar tarefa", async () => {
  setup();
  // A lista de Conversas do projeto vem do daemon, filtrada: relida quando o chat novo aparece.
  let created = false;
  const tasks = vi.spyOn(api, "tasks").mockImplementation(async (_limit, _before, filter) => (created && filter?.chat ? [chat] : []));
  const submit = vi.spyOn(api, "submit").mockImplementation(async () => {
    created = true;
    return chat;
  });
  const promote = vi.spyOn(api, "promoteChat").mockResolvedValue({ ...chat, chat: false });
  const region = await openPanel();
  expect(within(region).getByText(/Chats e terminais que não pertencem/)).toBeTruthy();

  fireEvent.click(within(region).getByRole("button", { name: "Novo chat" }));
  const form = await within(region).findByRole("form", { name: "Novo chat" });
  fireEvent.input(within(form).getByRole("textbox", { name: "Mensagem" }), { target: { value: chat.prompt } });
  await waitFor(() => expect(within(form).getByRole("combobox", { name: "Onde o chat roda" }).textContent).toContain("meu app"));
  fireEvent.click(within(form).getByRole("button", { name: "Enviar" }));

  await waitFor(() =>
    expect(submit).toHaveBeenCalledWith({
      agent: "claude_code",
      prompt: chat.prompt,
      cwd: project.path,
      autonomy: "full",
      chat: true,
    }),
  );
  expect(await within(region).findByRole("tab", { name: /Onde fica a autenticação\?/ })).toBeTruthy();
  expect(await within(region).findByText("Em src/auth.")).toBeTruthy();
  // Fora do painel, o chat não entra na lista de tarefas: fica em Conversas, marcado como o aberto no painel.
  const sidebar = screen.getByRole("complementary", { name: "Projetos" });
  expect(within(sidebar).queryByRole("listbox", { name: "Tarefas — meu app" })).toBeNull();
  const chats = await within(sidebar).findByRole("list", { name: "Conversas — meu app" });
  expect(within(chats).getByRole("button", { name: /^Onde fica a autenticação\?/ }).getAttribute("aria-current")).toBe("true");
  expect(tasks).toHaveBeenCalledWith(100, undefined, { chat: true, chat_kind: "panel", roots: true, project: project.id });

  fireEvent.click(within(region).getByRole("button", { name: "Virar tarefa" }));
  await waitFor(() => expect(promote).toHaveBeenCalledWith(chat.id));
  expect(await within(region).findByText("tarefa")).toBeTruthy();

  // O painel e as abas voltam depois de esconder e mostrar.
  fireEvent.click(within(region).getByRole("button", { name: "Esconder painel" }));
  await waitFor(() => expect(screen.queryByRole("region", { name: "Painel" })).toBeNull());
  const again = await openPanel();
  expect(await within(again).findByRole("tab", { name: /Onde fica a autenticação\?/ })).toBeTruthy();
});

test("as conversas do projeto aparecem na lateral e abrem na tela de chat", async () => {
  setup();
  vi.spyOn(api, "tasks").mockImplementation(async (_limit, _cursor, filter) => (filter?.chat ? [chat] : []));
  const sidebar = await screen.findByRole("complementary", { name: "Projetos" });
  const chats = await within(sidebar).findByRole("list", { name: "Conversas — meu app" });
  expect(within(sidebar).getByText("Conversas · 1")).toBeTruthy();
  fireEvent.click(within(chats).getByRole("button", { name: /^Onde fica a autenticação\?/ }));
  const screenChat = await screen.findByRole("region", { name: "Chat" });
  expect(await within(screenChat).findByText("Em src/auth.")).toBeTruthy();
  expect(within(chats).getByRole("button", { name: /^Onde fica a autenticação\?/ }).getAttribute("aria-current")).toBe("true");
});

test("Novo chat na tela principal começa no projeto em foco e segue para a conversa", async () => {
  setup({ route: `/chat?project=${project.id}` });
  const submit = vi.spyOn(api, "submit").mockResolvedValue(chat);
  const page = await screen.findByRole("region", { name: "Chat" });
  expect(within(page).getByRole("heading", { name: "Em que vamos trabalhar?" })).toBeTruthy();
  const form = within(page).getByRole("form", { name: "Novo chat" });
  await waitFor(() => expect(within(form).getByRole("combobox", { name: "Onde o chat roda" }).textContent).toContain("meu app"));
  fireEvent.input(within(form).getByRole("textbox", { name: "Mensagem" }), { target: { value: chat.prompt } });
  fireEvent.click(within(form).getByRole("button", { name: "Enviar" }));
  await waitFor(() => expect(submit).toHaveBeenCalledWith(expect.objectContaining({ cwd: project.path, chat: true })));
  expect(await screen.findByText("Em src/auth.")).toBeTruthy();
  expect(screen.queryByRole("form", { name: "Novo chat" })).toBeNull();
});

test("o painel não repete a conversa que já está aberta na tela", async () => {
  setup({ route: `/tasks/${chat.id}` });
  vi.spyOn(api, "taskTree").mockResolvedValue([chat]);
  await screen.findByRole("heading", { name: /Onde fica a autenticação\?/ });
  panel.openChat(chat.id);
  const region = await screen.findByRole("region", { name: "Painel" });
  expect(await within(region).findByText("Este chat já está aberto na tela.")).toBeTruthy();
  expect(within(region).queryByRole("textbox", { name: "Continuar a conversa" })).toBeNull();
});

test("a primeira mensagem do chat leva imagem e binário, e o histórico traz os pedidos dos chats recentes", async () => {
  setup();
  vi.spyOn(api, "tasks").mockImplementation(async (_limit, _before, filter) => (filter?.chat ? [{ ...chat, id: "antigo", prompt: "pedido antigo" }] : []));
  const upload = vi.spyOn(api, "uploadPendingAttachment").mockResolvedValue({ name: "abc.png", path: "/dados/pending/abc.png", mime: "image/png" });
  const submit = vi.spyOn(api, "submit").mockResolvedValue(chat);
  const region = await openPanel();
  fireEvent.click(within(region).getByRole("button", { name: "Novo chat" }));
  const form = await within(region).findByRole("form", { name: "Novo chat" });
  const field = within(form).getByRole("textbox", { name: "Mensagem" }) as HTMLTextAreaElement;
  await waitFor(() => {
    fireEvent.keyDown(field, { key: "ArrowUp" });
    expect(field.value).toBe("pedido antigo");
  });
  fireEvent.keyDown(field, { key: "ArrowDown" });

  const image = new File(["x"], "tela.png", { type: "image/png" });
  fireEvent.change(form.querySelector<HTMLInputElement>('input[type="file"]')!, { target: { files: [image] } });
  await waitFor(() => expect(upload).toHaveBeenCalledWith(image));
  expect(await within(form).findByRole("button", { name: "Tirar tela.png" })).toBeTruthy();
  upload.mockResolvedValueOnce({ name: "def.zip", path: "/dados/pending/def.zip", mime: "application/octet-stream" });
  fireEvent.change(form.querySelector<HTMLInputElement>('input[type="file"]')!, { target: { files: [new File(["PK"], "dados.zip", { type: "application/zip" })] } });
  expect(await within(form).findByRole("button", { name: "Tirar dados.zip" })).toBeTruthy();
  fireEvent.input(field, { target: { value: "o que tem na tela?" } });
  await waitFor(() => expect(within(form).getByRole("combobox", { name: "Onde o chat roda" }).textContent).toContain("meu app"));
  fireEvent.click(within(form).getByRole("button", { name: "Enviar" }));
  await waitFor(() => expect(submit).toHaveBeenCalledWith(expect.objectContaining({
    prompt: "o que tem na tela?",
    chat: true,
    attachments: ["abc.png", "def.zip"],
  })));
});

test("o chat novo mostra a autonomia da preferência e envia com ela", async () => {
  setup();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", autonomy: "full" }));
  const submit = vi.spyOn(api, "submit").mockResolvedValue(chat);
  const region = await openPanel();
  fireEvent.click(within(region).getByRole("button", { name: "Novo chat" }));
  const form = await within(region).findByRole("form", { name: "Novo chat" });
  const autonomy = await within(form).findByRole("combobox", { name: "Permissões da mensagem" });
  expect(autonomy.textContent).toContain("Total");
  expect(autonomy.title).toBe("Edita arquivos, roda comandos e usa a rede, sem perguntar.");
  fireEvent.input(within(form).getByRole("textbox", { name: "Mensagem" }), { target: { value: chat.prompt } });
  await waitFor(() => expect(within(form).getByRole("combobox", { name: "Onde o chat roda" }).textContent).toContain("meu app"));
  fireEvent.click(within(form).getByRole("button", { name: "Enviar" }));
  await waitFor(() => expect(submit).toHaveBeenCalledWith(expect.objectContaining({ autonomy: "full", chat: true })));
});

test("o menu do modelo adianta o catálogo dos outros agents e escolher um modelo troca o agent", async () => {
  setup();
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
    { kind: "codex", label: "Codex", binary: "codex", path: "/bin/codex", available: true },
    { kind: "omp", label: "Oh My Pi", binary: "omp", path: null, available: false },
  ]);
  const model = (id: string, name: string) => ({ id, name, description: null, provider: null, default: true, efforts: ["low"], default_effort: null });
  const models = vi.spyOn(api, "models").mockImplementation(async (kind) => [kind === "codex" ? model("gpt-6.2-sol", "GPT-6.2 Sol") : model("opus", "Opus 5.5")]);
  const submit = vi.spyOn(api, "submit").mockResolvedValue(chat);
  const region = await openPanel();
  fireEvent.click(within(region).getByRole("button", { name: "Novo chat" }));
  const form = await within(region).findByRole("form", { name: "Novo chat" });
  await waitFor(() => expect(within(form).getByRole("combobox", { name: "Onde o chat roda" }).textContent).toContain("meu app"));
  await waitFor(() => expect(within(form).getByRole("button", { name: /Modelo e esforço/ }).getAttribute("aria-label")).toContain("Claude Code"));
  expect(within(form).getByRole("button", { name: /Modelo e esforço/ }).querySelector("img")).toBeTruthy();
  const kinds = () => models.mock.calls.map(([kind]) => kind);
  // O do agent do chat já chega, porque diz o esforço padrão. O dos outros, só com o menu aberto.
  await waitFor(() => expect(kinds()).toEqual(["claude_code"]));

  const button = within(form).getByRole("button", { name: /Modelo e esforço/ });
  fireEvent.pointerEnter(button);
  fireEvent.click(button);
  await waitFor(() => expect(kinds()).toEqual(["claude_code", "codex"]));
  expect(screen.queryByRole("menuitem", { name: "Oh My Pi" })).toBeNull();
  fireEvent.click(await screen.findByRole("menuitem", { name: "Codex" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "GPT-6.2 Sol" }));
  expect(await within(form).findByRole("button", { name: /GPT-6\.2 Sol/ })).toBeTruthy();
  expect(within(form).getByRole("button", { name: /Modelo e esforço/ }).getAttribute("aria-label")).toContain("Codex");

  fireEvent.input(within(form).getByRole("textbox", { name: "Mensagem" }), { target: { value: "oi" } });
  fireEvent.click(within(form).getByRole("button", { name: "Enviar" }));
  await waitFor(() => expect(submit).toHaveBeenCalledWith(expect.objectContaining({ agent: "codex", model: "gpt-6.2-sol" })));
});

test("o menu mostra o carregamento da outra CLI e reúne a CLI e o modelo depois da escolha", async () => {
  setup();
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
    { kind: "codex", label: "Codex", binary: "codex", path: "/bin/codex", available: true },
  ]);
  const model = (id: string, name: string) => ({ id, name, description: null, provider: null, default: true, efforts: [], default_effort: null });
  let arrive = () => {};
  vi.spyOn(api, "models").mockImplementation((kind) => kind === "claude_code"
    ? Promise.resolve([model("opus", "Opus 5.5")])
    : new Promise((resolve) => { arrive = () => resolve([model("gpt-6.2-sol", "GPT-6.2 Sol")]); }));
  const region = await openPanel();
  fireEvent.click(within(region).getByRole("button", { name: "Novo chat" }));
  const form = await within(region).findByRole("form", { name: "Novo chat" });
  await waitFor(() => expect(within(form).getByRole("button", { name: /Modelo e esforço/ }).getAttribute("aria-label")).toContain("Claude Code"));

  fireEvent.click(within(form).getByRole("button", { name: /Modelo e esforço/ }));
  await screen.findByRole("menuitemradio", { name: "Padrão do agent (Opus 5.5)" });
  fireEvent.click(await screen.findByRole("menuitem", { name: "Codex" }));
  expect(await screen.findByRole("menuitem", { name: /Carregando/ })).toBeTruthy();
  expect(screen.queryByRole("menuitem", { name: "Padrão do agent" })).toBeNull();
  arrive();
  fireEvent.click(await screen.findByRole("menuitem", { name: "GPT-6.2 Sol" }));
  expect(await within(form).findByRole("button", { name: /Modelo e esforço.*Codex · GPT-6.2 Sol/ })).toBeTruthy();
});

test("a carga do catálogo sobrevive ao StrictMode e ao menu fechado no meio", async () => {
  // Fora da tela inicial: ali outros componentes observam o catálogo e escondem o cancelamento.
  await api.saveRunDefaults({ agent: "codex", models: {}, account: null });
  setup({ strict: true, route: "/live" });
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
    { kind: "codex", label: "Codex", binary: "codex", path: "/bin/codex", available: true },
  ]);
  const model = (id: string, name: string) => ({ id, name, description: null, provider: null, default: true, efforts: [], default_effort: null });
  let arrive = () => {};
  const models = vi.spyOn(api, "models").mockImplementation((kind, _account, signal) => kind === "codex"
    ? Promise.resolve([model("gpt-6.2-sol", "GPT-6.2 Sol")])
    : new Promise((resolve, reject) => {
        signal?.addEventListener("abort", () => reject(new Error("cancelada")));
        arrive = () => resolve([model("opus", "Opus 5.5")]);
      }));
  const region = await openPanel();
  fireEvent.click(within(region).getByRole("button", { name: "Novo chat" }));
  const form = await within(region).findByRole("form", { name: "Novo chat" });
  await waitFor(() => expect(within(form).getByRole("button", { name: /Modelo e esforço/ }).getAttribute("aria-label")).toContain("Codex"));
  fireEvent.click(within(form).getByRole("button", { name: /Modelo e esforço/ }));
  await screen.findByRole("menuitem", { name: "Claude Code" });
  fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" });
  await waitFor(() => expect(screen.queryByRole("menuitem", { name: "Claude Code" })).toBeNull());
  arrive();
  fireEvent.click(within(form).getByRole("button", { name: /Modelo e esforço/ }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Claude Code" }));
  expect(await screen.findByRole("menuitem", { name: "Opus 5.5" })).toBeTruthy();
  expect(models.mock.calls.filter(([kind]) => kind === "claude_code")).toHaveLength(1);
});

test("com vários providers, cada um é um submenu e o botão diz de qual é o modelo", async () => {
  setup();
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
    { kind: "omp", label: "Oh My Pi", binary: "omp", path: "/bin/omp", available: true },
  ]);
  const model = (provider: string, id: string, name: string) => ({ id: `${provider}/${id}`, name, provider, description: null, default: false, efforts: [], default_effort: null });
  vi.spyOn(api, "models").mockImplementation(async (kind) => kind !== "omp" ? [] : [
    model("anthropic", "claude-haiku-4-5", "Claude Haiku 4.5"),
    model("anthropic", "claude-haiku-4-5-20251001", "Claude Haiku 4.5"),
    model("opencode-go", "glm", "GLM"),
    model("opencode-go", "kimi-k3", "Kimi K3"),
    model("opencode-go", "iceman", "Iceman"),
  ]);
  const region = await openPanel();
  fireEvent.click(within(region).getByRole("button", { name: "Novo chat" }));
  const form = await within(region).findByRole("form", { name: "Novo chat" });
  await waitFor(() => expect(within(form).getByRole("button", { name: /Modelo e esforço/ }).getAttribute("aria-label")).toContain("Claude Code"));
  fireEvent.click(within(form).getByRole("button", { name: /Modelo e esforço/ }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Oh My Pi" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "anthropic" }));
  // Nomes repetidos no mesmo provider levam o id.
  fireEvent.click(await screen.findByRole("menuitem", { name: /Claude Haiku 4\.5.*claude-haiku-4-5-20251001/ }));
  expect(await within(form).findByRole("button", { name: "Modelo e esforço (alterados): Oh My Pi · Claude Haiku 4.5 (anthropic)" })).toBeTruthy();
  expect(within(form).getByRole("button", { name: /Modelo e esforço/ }).getAttribute("aria-label")).toContain("Oh My Pi");

  // Com o agent já escolhido, os providers vêm direto no menu, com o modelo em vigor ao lado.
  fireEvent.click(within(form).getByRole("button", { name: /Modelo e esforço/ }));
  expect(await screen.findByRole("menuitem", { name: /anthropic.*Claude Haiku 4\.5/ })).toBeTruthy();
  fireEvent.click(screen.getByRole("menuitem", { name: "opencode-go" }));
  // O provedor revende modelos de várias empresas: cada um leva o ícone da sua, e o desconhecido, a bolinha.
  const maker = (name: string) => screen.getByRole("menuitemradio", { name }).querySelector("[data-maker]")?.getAttribute("data-maker");
  await screen.findByRole("menuitemradio", { name: "GLM" });
  expect([maker("GLM"), maker("Kimi K3"), maker("Iceman")]).toEqual(["zai", "moonshot", undefined]);
  fireEvent.click(await screen.findByRole("menuitemradio", { name: "GLM" }));
  expect(await within(form).findByRole("button", { name: "Modelo e esforço (alterados): Oh My Pi · GLM (opencode-go)" })).toBeTruthy();
});

test("o terminal solto abre um shell na pasta do projeto e fechar a aba encerra o processo", async () => {
  const client = setup();
  const shell: TerminalInfo = { id: "t1", agent: null, cwd: project.path, session_id: null, exit_code: null, task_id: null };
  let open: TerminalInfo[] = [];
  vi.spyOn(api, "terminals").mockImplementation(async () => open);
  const openTerminal = vi.spyOn(api, "openTerminal").mockImplementation(async () => {
    open = [shell];
    return shell;
  });
  const close = vi.spyOn(api, "closeTerminal").mockResolvedValue(undefined);
  const region = await openPanel();

  fireEvent.click(within(region).getByRole("button", { name: "Novo terminal ou chat" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Terminal" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "meu app" }));

  await waitFor(() =>
    expect(openTerminal).toHaveBeenCalledWith({ agent: null, cwd: project.path, session_id: null, cols: 120, rows: 24 }),
  );
  expect(await within(region).findByRole("tab", { name: "Terminal · meu app" })).toBeTruthy();
  fireEvent.contextMenu(await within(region).findByRole("img", { name: "Terminal" }));
  const selection = await screen.findByRole("menuitem", { name: "Copiar seleção" });
  expect(screen.queryByRole("menuitem", { name: "Reabrir terminal" })).toBeNull();
  fireEvent.keyDown(selection, { key: "Escape" });
  await waitFor(() => expect(screen.queryByRole("menuitem", { name: "Copiar seleção" })).toBeNull());

  // O shell acabou: a aba diz, sem precisar abri-la.
  open = [{ ...shell, exit_code: 0 }];
  await act(() => client.invalidateQueries({ queryKey: ["terminals"] }));
  expect(await within(region).findByRole("tab", { name: /meu app.*encerrado/ })).toBeTruthy();

  fireEvent.click(within(region).getByRole("button", { name: "Fechar aba" }));
  await waitFor(() => expect(close).toHaveBeenCalledWith("t1"));
  // Sem abas, o painel se esconde.
  await waitFor(() => expect(screen.queryByRole("region", { name: "Painel" })).toBeNull());
});

test("Ctrl+J abre e fecha o painel", async () => {
  setup();
  await screen.findByRole("button", { name: "Chats e terminais" });
  fireEvent.keyDown(window, { key: "j", ctrlKey: true });
  expect(await screen.findByRole("region", { name: "Painel" })).toBeTruthy();
  fireEvent.keyDown(window, { key: "j", ctrlKey: true });
  await waitFor(() => expect(screen.queryByRole("region", { name: "Painel" })).toBeNull());
});

test("o botão do cabeçalho abre o painel na janela toda e fecha no segundo clique", async () => {
  setup({ settings: { toolWindowStripes: false } });
  const fullscreen = await screen.findByRole("button", { name: "Chats e terminais em tela cheia" });
  fireEvent.click(fullscreen);
  const region = await screen.findByRole("region", { name: "Painel" });
  expect(fullscreen.getAttribute("aria-pressed")).toBe("true");
  // A lateral de projetos continua; o painel toma o lugar da tela atual, que fica escondida.
  expect(screen.getByRole("complementary", { name: "Projetos" }).closest("[inert]")).toBeNull();
  expect(screen.queryByRole("region", { name: "Agora" })).toBeNull();
  expect(screen.getByRole("region", { name: "Agora", hidden: true }).closest("[hidden]")).not.toBeNull();

  // Volta para a barra embaixo e de novo para a janela toda.
  fireEvent.click(within(region).getByRole("button", { name: "Voltar para o painel embaixo" }));
  const docked = await screen.findByRole("region", { name: "Painel" });
  expect(within(docked).getByRole("button", { name: "Ocupar a janela" })).toBeTruthy();
  expect(screen.getByRole("region", { name: "Agora" })).toBeTruthy();
  expect(fullscreen.getAttribute("aria-pressed")).toBe("false");
  fireEvent.click(within(docked).getByRole("button", { name: "Ocupar a janela" }));
  expect(await screen.findByRole("button", { name: "Voltar para o painel embaixo" })).toBeTruthy();

  fireEvent.click(fullscreen);
  await waitFor(() => expect(screen.queryByRole("region", { name: "Painel" })).toBeNull());
  // Fechar pela tela cheia não deixa o Ctrl+J abrir de novo nela.
  fireEvent.keyDown(window, { key: "j", ctrlKey: true });
  const again = await screen.findByRole("region", { name: "Painel" });
  expect(within(again).getByRole("button", { name: "Ocupar a janela" })).toBeTruthy();
});

test("a tela de chat mostra os detalhes da conversa ao lado e o botão os esconde", async () => {
  setup({ route: `/chat/${chat.id}` });
  const writeText = vi.fn().mockResolvedValue(undefined);
  vi.stubGlobal("navigator", { ...navigator, clipboard: { writeText } });
  vi.spyOn(api, "task").mockResolvedValue({ ...chat, context: { used: 50_000, window: 200_000 }, worktree: null });
  vi.spyOn(api, "projectGit").mockResolvedValue({
    root: project.path, branch: "main", head: null, upstream: "origin/main", ahead: 2, behind: 0, staged: 1, unstaged: 2, untracked: 0, conflicted: 0,
  });
  const projectChanges = vi.spyOn(api, "projectChanges").mockResolvedValue({
    files: [{ path: "src/config.ts", change: "added", old_path: null, additions: 1, deletions: 0, binary: false, truncated: false, patch: "" }],
    omitted: 0, additions: 1, deletions: 0, target_branch: "main",
  });
  vi.spyOn(api, "events").mockResolvedValue([
    { type: "user_message", text: chat.prompt, task_id: chat.id, seq: 1, ts: chat.created_at },
    { type: "tool_call", id: "e1", name: "Edit", input: { file_path: `${project.path}/src/auth.ts`, old_string: "a", new_string: "b\nc" }, task_id: chat.id, seq: 2, ts: chat.created_at },
    { type: "tool_result", id: "e1", output: "ok", is_error: false, task_id: chat.id, seq: 3, ts: chat.created_at },
    { type: "message", text: "Em src/auth.", task_id: chat.id, seq: 4, ts: chat.created_at },
  ]);
  const details = await screen.findByRole("complementary", { name: "Detalhes da conversa" });
  expect(await within(details).findByTitle(project.path)).toBeTruthy();
  expect(await within(details).findByText("main")).toBeTruthy();
  const environment = within(details).getByRole("region", { name: "Ambiente" });
  expect(within(environment).getByText("Autonomia", { selector: "dt" })).toBeTruthy();
  expect(within(environment).getByText("Duração do turno", { selector: "dt" })).toBeTruthy();
  expect(within(details).getByText("50 mil de 200 mil tokens")).toBeTruthy();
  expect(within(details).getByTitle("50.000 de 200.000 tokens")).toBeTruthy();
  const edits = within(details).getByRole("button", { name: /^Alterações.*Mudou 1 arquivo/ });
  expect(edits.getAttribute("aria-expanded")).toBe("false");
  expect(within(details).queryByRole("list", { name: "Arquivos que a conversa mudou" })).toBeNull();
  fireEvent.click(edits);
  // Relativo à pasta da conversa.
  expect(within(within(details).getByRole("list", { name: "Arquivos que a conversa mudou" })).getByText("src/auth.ts")).toBeTruthy();
  expect(within(details).getByText(/2 commits para enviar/)).toBeTruthy();

  const pending = within(details).getByRole("button", { name: "3 mudanças fora de commit na pasta" });
  expect(pending.getAttribute("aria-expanded")).toBe("false");
  expect(projectChanges).not.toHaveBeenCalled();
  const copied = await agent.act({ steps: [
    { ref: "Copiar diretório", action: "press" },
    { ref: "Copiar branch", action: "press" },
  ] });
  expect(copied.ok, copied.error?.message).toBe(true);
  expect(writeText.mock.calls).toEqual([[project.path], ["main"]]);

  fireEvent.click(pending);
  const changed = await within(details).findByRole("list", { name: "Arquivos com mudanças fora de commit" });
  expect(projectChanges).toHaveBeenCalledWith(project.id);
  expect(within(changed).getByRole("button", { name: "Ver diferenças de src/config.ts" })).toBeTruthy();
  expect(within(changed).getByRole("button", { name: "Abrir src/config.ts no editor" })).toBeTruthy();
  expect(within(changed).getByText("src/config.ts").closest("li")?.textContent).toContain("+1 −0");
  expect(pending.getAttribute("aria-expanded")).toBe("true");
  fireEvent.click(pending);
  expect(pending.getAttribute("aria-expanded")).toBe("false");
  fireEvent.click(edits);
  expect(within(details).queryByRole("list", { name: "Arquivos que a conversa mudou" })).toBeNull();

  fireEvent.click(screen.getByRole("button", { name: "Ocultar detalhes" }));
  await waitFor(() => expect(screen.queryByRole("complementary", { name: "Detalhes da conversa" })).toBeNull());
  fireEvent.click(screen.getByRole("button", { name: "Mostrar detalhes" }));
  expect(await screen.findByRole("complementary", { name: "Detalhes da conversa" })).toBeTruthy();
});

test("os detalhes da tarefa têm as seções do chat: branch, contexto, alterações e servidores", async () => {
  setup({ route: `/tasks/${chat.id}` });
  vi.spyOn(api, "taskTree").mockResolvedValue([chat]);
  const tokens = { input: 5_669_853, output: 18_927, cached: 5_554_176, cache_write: 1250 };
  vi.spyOn(api, "task").mockResolvedValue({
    ...chat, chat: false, context: { used: 50_000, window: 200_000 }, worktree: null,
    tokens, usage_by_model: [{ model: "modelo-a", tokens, turns: 8 }],
  });
  vi.spyOn(api, "projectGit").mockResolvedValue({
    root: project.path, branch: "main", head: null, upstream: null, ahead: 0, behind: 0, staged: 0, unstaged: 0, untracked: 0, conflicted: 0,
  });
  vi.spyOn(api, "services").mockResolvedValue([{
    id: "s1", project_id: project.id, name: "API", command: "pnpm dev", cwd: "", env: {}, created_at: "", updated_at: "",
    status: "ready", exit_code: null, pid: 10, port: 5173, started_at: chat.created_at, started_by: chat.id,
  }]);
  vi.spyOn(api, "events").mockResolvedValue([
    { type: "user_message", text: chat.prompt, task_id: chat.id, seq: 1, ts: chat.created_at },
    { type: "tool_call", id: "e1", name: "Edit", input: { file_path: `${project.path}/src/auth.ts`, old_string: "a", new_string: "b" }, task_id: chat.id, seq: 2, ts: chat.created_at },
    { type: "tool_result", id: "e1", output: "ok", is_error: false, task_id: chat.id, seq: 3, ts: chat.created_at },
  ]);
  const details = await screen.findByRole("complementary", { name: "Detalhes da conversa" });
  expect(await within(details).findByText("main")).toBeTruthy();
  const environment = within(details).getByRole("region", { name: "Ambiente" });
  expect(within(environment).getByRole("button", { name: "Copiar diretório" })).toBeTruthy();
  expect(within(environment).getByRole("button", { name: "Copiar branch" })).toBeTruthy();
  expect(within(details).getByRole("region", { name: "Contexto e custo" })).toBeTruthy();
  expect(within(details).getByText("50 mil de 200 mil tokens")).toBeTruthy();
  expect(within(details).getByText("5.669.853")).toBeTruthy();
  expect(within(details).getByTitle("18.927 de saída")).toBeTruthy();
  expect(within(details).getByText("5.554.176")).toBeTruthy();
  expect(within(details).getByTitle("1.250 para o cache")).toBeTruthy();
  expect(within(details).getByText("8 turnos")).toBeTruthy();
  const edits = await within(details).findByRole("button", { name: /^Alterações.*Mudou 1 arquivo/ });
  expect(edits.getAttribute("aria-expanded")).toBe("false");
  fireEvent.click(edits);
  expect(within(details).getByText(/A pasta não tem mudanças fora de commit/)).toBeTruthy();
  fireEvent.click(await within(details).findByRole("button", { name: /^Servidores(?! MCP)/ }));
  const servers = await within(details).findByRole("list", { name: "Serviços do projeto" });
  expect(within(servers).getByText(/iniciado por esta conversa/)).toBeTruthy();
});

test("as edições do Codex mostram o total e as linhas por arquivo na conversa e nos detalhes", async () => {
  setup({ route: `/chat/${chat.id}` });
  vi.spyOn(api, "task").mockResolvedValue({ ...chat, agent: "codex", worktree: null });
  const event = { task_id: chat.id, ts: chat.created_at };
  vi.spyOn(api, "events").mockResolvedValue([
    { ...event, seq: 1, type: "user_message", text: chat.prompt },
    { ...event, seq: 2, type: "tool_call", id: null, name: "file_change", input: [
      { path: "src/a.ts", kind: "update", added: 7, removed: 2 },
      { path: "src/b.ts", kind: "add", added: 4, removed: 0 },
    ] },
    { ...event, seq: 3, type: "result", text: null, is_error: false, cost_usd: null, duration_ms: 7000 },
  ]);
  const details = await screen.findByRole("complementary", { name: "Detalhes da conversa" });
  const edits = await within(details).findByRole("button", { name: /^Alterações.*Mudou 2 arquivos/ });
  expect(edits.textContent).toContain("+11 −2");
  fireEvent.click(edits);
  const files = within(details).getByRole("list", { name: "Arquivos que a conversa mudou" });
  expect(within(files).getByText("src/a.ts").closest("li")?.textContent).toContain("+7 −2");
  expect(within(files).getByText("src/b.ts").closest("li")?.textContent).toContain("+4 −0");

  // Na conversa, um resumo só por turno, recolhido; a lista da edição fica dentro da chamada.
  const transcript = screen.getByRole("list", { name: "Conversa com o agent" });
  expect(within(transcript).queryByRole("region", { name: "Arquivos que a ferramenta mudou" })).toBeNull();
  expect(within(transcript).getByTitle(/Duração informada pela CLI/).textContent).toBe("7 s");
  const summary = within(transcript).getByRole("button", { name: /Mudou 2 arquivos/ });
  expect(summary.textContent).toContain("+11 −2");
  fireEvent.click(summary);
  const turnFiles = await within(transcript).findByRole("list", { name: "Arquivos mudados" });
  expect(within(turnFiles).getByText("src/b.ts").closest("li")?.textContent).toContain("+4 −0");
  fireEvent.click(within(transcript).getByRole("button", { name: /file_change/ }));
  const preview = await within(transcript).findByRole("region", { name: "Arquivos que a ferramenta mudou" });
  expect(within(preview).getByText("src/a.ts").closest("li")?.textContent).toContain("+7 −2");
});

test("os detalhes do chat mostram os servidores do projeto e o que roda em segundo plano, com os controles", async () => {
  const client = setup({ route: `/chat/${chat.id}` });
  const agents = await api.agents();
  vi.spyOn(api, "agents").mockResolvedValue(agents.map((agent) => ({ ...agent, features: ["background_output", "stop_background"] })));
  vi.spyOn(api, "task").mockResolvedValue({ ...chat, status: "running", worktree: null });
  const api_ = {
    id: "s1", project_id: project.id, name: "API", command: "pnpm dev", cwd: "", env: {}, created_at: "", updated_at: "",
    status: "ready" as const, exit_code: null, pid: 10, port: 5173, started_at: chat.created_at, started_by: chat.id,
  };
  vi.spyOn(api, "services").mockResolvedValue([
    { ...api_, id: "s3", status: "stopped", name: "Banco", started_by: null, pid: null, port: null },
    api_,
    { ...api_, id: "s2", project_id: "outro", name: "De outro projeto", started_by: null },
  ]);
  const stopService = vi.spyOn(api, "stopService").mockResolvedValue({ ...api_, status: "stopped", pid: null, port: null });
  const stopBackground = vi.spyOn(api, "stopBackground").mockResolvedValue();
  vi.spyOn(api, "events").mockResolvedValue([
    { type: "user_message", text: chat.prompt, task_id: chat.id, seq: 1, ts: chat.created_at },
    { type: "background_tasks", tasks: [{ task_id: "b1", kind: "local_bash", description: "npm run build -- --watch" }], task_id: chat.id, seq: 2, ts: chat.created_at },
  ]);
  const details = await screen.findByRole("complementary", { name: "Detalhes da conversa" });

  fireEvent.click(await within(details).findByRole("button", { name: /^Servidores(?! MCP)/ }));
  const servers = await within(details).findByRole("list", { name: "Serviços do projeto" });
  expect(within(servers).getByText("API")).toBeTruthy();
  expect(within(servers).getAllByRole("listitem")[0]?.textContent).toContain("API");
  expect(within(details).getByText("1 de 2 ativos")).toBeTruthy();
  // Sem escolha gravada, o que roda em outro projeto fica num grupo à parte (ADR 0082).
  expect(within(servers).queryByText("De outro projeto")).toBeNull();
  expect(within(within(details).getByRole("list", { name: "Outros projetos" })).getByText("De outro projeto")).toBeTruthy();
  expect(within(servers).getByText(/iniciado por esta conversa/)).toBeTruthy();
  fireEvent.click(within(servers).getByRole("button", { name: "Parar API" }));
  await waitFor(() => expect(stopService).toHaveBeenCalledWith("s1"));

  const background = await within(details).findByRole("list", { name: "Comandos em segundo plano" });
  expect(within(background).getByText(/Comando · há/)).toBeTruthy();
  fireEvent.click(within(background).getByRole("button", { name: "Parar npm run build -- --watch" }));
  await waitFor(() => expect(stopBackground).toHaveBeenCalledWith(chat.id, "b1"));

  const read = vi.spyOn(api, "backgroundCommand").mockResolvedValue({ command: "npm run build -- --watch --mode dev", output: "pronto em 2 s", cut: true });
  fireEvent.click(within(background).getByRole("button", { name: "Ver npm run build -- --watch" }));
  const dialog = await screen.findByRole("dialog", { name: "npm run build -- --watch" });
  expect(await within(dialog).findByText("npm run build -- --watch --mode dev")).toBeTruthy();
  expect(within(dialog).getByText("pronto em 2 s")).toBeTruthy();
  expect(within(dialog).getByText("Só o fim da saída aparece aqui.")).toBeTruthy();
  const writeText = vi.fn().mockResolvedValue(undefined);
  Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText } });
  fireEvent.click(within(dialog).getByRole("button", { name: "Copiar saída" }));
  expect(writeText).toHaveBeenCalledWith("pronto em 2 s");
  expect(read).toHaveBeenCalledWith(chat.id, "b1");

  // O comando acabou: a lista esvazia, e o que já tinha chegado fica na tela.
  read.mockResolvedValue({ command: null, output: null, cut: false });
  act(() => {
    client.setQueryData<TaskEvent[]>(keys.events(chat.id), (old) => [
      ...(old ?? []), { type: "background_tasks", tasks: [], task_id: chat.id, seq: 3, ts: chat.created_at },
    ]);
  });
  expect(await within(dialog).findByText("Terminou")).toBeTruthy();
  expect(within(dialog).getByText("pronto em 2 s")).toBeTruthy();
});

test("um workflow do Claude Code em segundo plano aparece pelo nome, e não pelo tipo cru", async () => {
  setup({ route: `/chat/${chat.id}` });
  vi.spyOn(api, "task").mockResolvedValue({ ...chat, status: "running", worktree: null });
  vi.spyOn(api, "events").mockResolvedValue([
    { type: "background_tasks", tasks: [{ task_id: "w1", kind: "local_workflow", description: "revisar tudo" }], task_id: chat.id, seq: 1, ts: chat.created_at },
  ]);
  const details = await screen.findByRole("complementary", { name: "Detalhes da conversa" });
  const background = await within(details).findByRole("list", { name: "Comandos em segundo plano" });
  expect(within(background).getByText(/Workflow · há/)).toBeTruthy();
});

test("sem serviço cadastrado o painel do chat oferece abrir a janela Serviços; tarefa parada não tem segundo plano", async () => {
  setup({ route: `/chat/${chat.id}` });
  vi.spyOn(api, "events").mockResolvedValue([
    { type: "background_tasks", tasks: [{ task_id: "b1", description: "esquecido" }], task_id: chat.id, seq: 1, ts: chat.created_at },
  ]);
  const details = await screen.findByRole("complementary", { name: "Detalhes da conversa" });
  fireEvent.click(await within(details).findByRole("button", { name: /^Servidores(?! MCP)/ }));
  expect(await within(details).findByText(/Nenhum serviço à vista neste projeto/)).toBeTruthy();
  expect(within(details).getByRole("button", { name: "Abrir Serviços" })).toBeTruthy();
  expect(within(details).queryByRole("region", { name: "Em segundo plano" })).toBeNull();
  expect(within(details).queryByText("esquecido")).toBeNull();
});

test("o rascunho de serviço do agent aparece na conversa e abre o diálogo preenchido para salvar", async () => {
  setup({ route: `/chat/${chat.id}` });
  vi.spyOn(api, "system").mockResolvedValue({ shell: "/bin/bash", shell_kind: "posix" } as Awaited<ReturnType<typeof api.system>>);
  vi.spyOn(api, "serviceSuggestions").mockResolvedValue([]);
  vi.spyOn(api, "serviceProfiles").mockResolvedValue([]);
  const service = { name: "Front", command: "pnpm dev", cwd: "web", env: { PORT: "5173" }, env_file: null, health_url: null, prepare: null };
  const create = vi.spyOn(api, "createService").mockResolvedValue({
    ...service, id: "s9", project_id: project.id, created_at: "", updated_at: "",
    status: "stopped", exit_code: null, pid: null, port: null, started_at: null, started_by: null,
  });
  vi.spyOn(api, "events").mockResolvedValue([
    { type: "user_message", text: chat.prompt, task_id: chat.id, seq: 1, ts: chat.created_at },
    { type: "tool_call", id: "p1", name: "mcp__agent_vision__service_propose", input: { name: "Front", command: "pnpm dev" }, task_id: chat.id, seq: 2, ts: chat.created_at },
    { type: "tool_result", id: "p1", is_error: false, task_id: chat.id, seq: 3, ts: chat.created_at,
      output: JSON.stringify({ message: "Rascunho mostrado", service, existing: false, notes: "o front do projeto" }) },
    { type: "message", text: "Propus o serviço.", task_id: chat.id, seq: 4, ts: chat.created_at },
  ]);
  const card = await screen.findByRole("region", { name: "Rascunho do serviço Front" });
  expect(within(card).getByText("O agent propõe o serviço Front")).toBeTruthy();
  expect(within(card).getByText("o front do projeto")).toBeTruthy();
  fireEvent.click(await within(card).findByRole("button", { name: "Revisar e salvar" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Novo serviço" }));
  expect((dialog.getByLabelText("Comando") as HTMLTextAreaElement).value).toBe("pnpm dev");
  fireEvent.click(dialog.getByRole("button", { name: "Salvar" }));
  await waitFor(() => expect(create).toHaveBeenCalled());
  expect(create.mock.calls[0]).toEqual([project.id, service]);
});

test("o plugin que o agent instalou ganha um cartão com as permissões, o código e o mesmo diálogo das Configurações", async () => {
  setup({ route: `/chat/${chat.id}` });
  const manifest = { id: "contador", name: "Contador", version: "0.1.0", description: "Conta palavras.", command: ["/usr/bin/node", "../main.ts"],
    contributes: { events: false, tools: true }, permissions: { network: true, scopes: ["tasks:read"] } } as unknown as PluginManifest;
  const plugin: PluginInfo = { id: "contador", status: "disabled", dir: "/p/contador", manifest, has_settings: false, enabled: false, changes: [], digest: "sha256:a", runtime: "not_started" };
  const list = vi.spyOn(api, "plugins").mockResolvedValue([plugin]);
  vi.spyOn(api, "scopes").mockResolvedValue([]);
  const source = vi.spyOn(api, "pluginSource").mockResolvedValue({ digest: "sha256:a", truncated: false,
    files: [{ path: "main.ts", bytes: 11, text: "const a = 1" }, { path: "bin/x", bytes: 4 }] });
  const enable = vi.spyOn(api, "enablePlugin").mockImplementation(async () => {
    const on: PluginInfo = { ...plugin, status: "enabled", enabled: true };
    list.mockResolvedValue([on]);
    return on;
  });
  const install = (id: string, seq: number) => [
    { type: "tool_call" as const, id, name: "Bash", input: { command: "av plugin install ../contador --yes" }, task_id: chat.id, seq, ts: chat.created_at },
    { type: "tool_result" as const, id, is_error: false, task_id: chat.id, seq: seq + 1, ts: chat.created_at, output: "contador 0.1.0 instalado\nagent-vision:plugin-review contador\n" },
  ];
  vi.spyOn(api, "events").mockResolvedValue([
    { type: "user_message", text: chat.prompt, task_id: chat.id, seq: 1, ts: chat.created_at },
    ...install("i1", 2), ...install("i2", 4),
    { type: "message", text: "Pronto para você ligar.", task_id: chat.id, seq: 6, ts: chat.created_at },
  ]);
  // Duas instalações do mesmo plugin na mensagem: um cartão só.
  const card = within(await screen.findByRole("region", { name: "Plugin Contador" }));
  expect(await card.findByText("Conta palavras.")).toBeTruthy();
  expect(card.getByText(/^Pede: /)).toBeTruthy();
  expect(source).not.toHaveBeenCalled();
  fireEvent.click(card.getByRole("button", { name: "Ver o código" }));
  fireEvent.click(await card.findByRole("button", { name: /main\.ts/ }));
  expect(await card.findByText("const a = 1")).toBeTruthy();
  expect(card.getByText("bin/x")).toBeTruthy();
  fireEvent.click(card.getByRole("button", { name: "Revisar e ligar" }));
  const dialog = within(await screen.findByRole("dialog", { name: /Contador/ }));
  expect(enable).not.toHaveBeenCalled();
  fireEvent.click(dialog.getByRole("button", { name: "Aprovar e ligar" }));
  await waitFor(() => expect(enable).toHaveBeenCalledWith("contador", expect.objectContaining({ digest: "sha256:a", network: true })));
  expect(await card.findByText("Ligado")).toBeTruthy();
});

test("personalização rápida oculta seções e lembra a largura e o recolhimento", async () => {
  setup({ route: `/chat/${chat.id}` });
  vi.spyOn(api, "task").mockResolvedValue({ ...chat, context: { used: 5300 } });
  const panel = within(await screen.findByRole("complementary", { name: "Detalhes da conversa" }));
  expect(await panel.findByText("Limite não informado")).toBeTruthy();
  expect(panel.queryByRole("meter")).toBeNull();
  const grip = panel.getByRole("separator", { name: "Redimensionar painel de detalhes" });
  fireEvent.keyDown(grip, { key: "End" });
  expect([grip.getAttribute("aria-valuenow"), grip.getAttribute("aria-valuemax")]).toEqual(["640", "640"]);
  fireEvent.keyDown(grip, { key: "Home" });
  expect([grip.getAttribute("aria-valuenow"), grip.getAttribute("aria-valuemin")]).toEqual(["280", "280"]);
  for (let i = 0; i < 10; i++) fireEvent.keyDown(grip, { key: "ArrowLeft" });
  fireEvent.click(panel.getByRole("button", { name: "Personalizar painel" }));
  fireEvent.click(await screen.findByRole("button", { name: "Essencial" }));
  fireEvent.keyDown(document.activeElement!, { key: "Escape" });
  expect(panel.queryByRole("region", { name: "Alterações" })).toBeNull();
  fireEvent.click(panel.getByRole("button", { name: "Ambiente" }));
  fireEvent.click(screen.getByRole("button", { name: "Ocultar detalhes" }));
  fireEvent.click(await screen.findByRole("button", { name: "Mostrar detalhes" }));
  const restored = await screen.findByRole("complementary", { name: "Detalhes da conversa" });
  expect(restored.style.width).toBe("360px");
  expect(within(restored).getByRole("button", { name: "Ambiente" }).getAttribute("aria-expanded")).toBe("false");
});

test("aplicar um layout restaura a expansão mesmo sem lembrar as seções", async () => {
  setup({ route: `/chat/${chat.id}`, settings: { detailRemember: false } });
  const details = within(await screen.findByRole("complementary", { name: "Detalhes da conversa" }));
  const ambiente = await details.findByRole("button", { name: "Ambiente" });
  fireEvent.click(ambiente);
  expect(ambiente.getAttribute("aria-expanded")).toBe("false");

  fireEvent.click(details.getByRole("button", { name: "Personalizar painel" }));
  fireEvent.click(await screen.findByRole("button", { name: "Completo" }));
  expect(ambiente.getAttribute("aria-expanded")).toBe("true");
});

test("a documentação preserva o rascunho do chat e exibe métricas no modo ao vivo", async () => {
  setup({ route: `/chat?project=${project.id}` });
  vi.spyOn(api, "health").mockResolvedValue({ ok: true, version: "0.19.0", subscribers: 7 });
  const submit = vi.spyOn(api, "submit");
  const page = await screen.findByRole("region", { name: "Chat" });
  const input = within(page).getByRole("textbox", { name: "Mensagem" });
  fireEvent.input(input, { target: { value: "rascunho" } });
  fireEvent.click(screen.getByRole("button", { name: "Documentação" }));
  const map = within(await screen.findByRole("dialog", { name: "Documentação" }));
  await map.findByRole("heading", { name: "Por dentro do Chat" });
  expect(map.getByRole("heading", { name: "Onde começa" })).toBeTruthy();
  expect(map.getByRole("heading", { name: "Contexto na mensagem" })).toBeTruthy();
  expect(map.getByRole("button", { name: "Chat" }).getAttribute("aria-current")).toBe("page");
  expect(map.queryByText("Dados reais do daemon")).toBeNull();
  expect(within(map.getByRole("article")).getByRole("button", { name: "Visão geral" })).toBeTruthy();
  const nav = within(map.getByRole("navigation", { name: "Documentação" }));
  const toc = within(map.getByRole("navigation", { name: "Nesta página" }));
  expect(toc.getByRole("button", { name: "Onde começa" }).getAttribute("aria-current")).toBe("location");
  expect(nav.queryByRole("button", { name: "Por dentro do Chat" })).toBeNull();
  const category = nav.getByRole("button", { name: "Conversas e terminais" });
  fireEvent.click(category);
  expect(category.getAttribute("aria-expanded")).toBe("false");
  expect(toc.getByRole("button", { name: "Por dentro do Chat" })).toBeTruthy();
  const maximize = await agent.act({ steps: [{ ref: "Maximizar documentação", action: "press" }] });
  expect(maximize.ok, maximize.error?.message).toBe(true);
  fireEvent.click(await map.findByRole("button", { name: "Restaurar tamanho da janela" }));
  fireEvent.click(map.getByRole("button", { name: /Próximo guia.*Assistente/ }));
  await map.findByRole("heading", { name: "Assistente", level: 1 });
  fireEvent.click(map.getByRole("button", { name: /Guia anterior.*Chat/ }));
  await map.findByRole("heading", { name: "Por dentro do Chat" });
  expect(nav.getByRole("button", { name: "Chat" }).getAttribute("aria-current")).toBe("page");
  fireEvent.click(within(map.getByRole("article")).getByRole("button", { name: "Arquitetura" }));
  const architecture = within(await map.findByRole("region", { name: "Mapa de arquitetura" }));
  expect(architecture.queryByRole("button", { name: "Simular" })).toBeNull();
  expect(architecture.queryByText("Ouvintes")).toBeNull();
  fireEvent.click(architecture.getByRole("button", { name: "Explorar por dentro · Manager" }));
  fireEvent.click(architecture.getByRole("button", { name: "Sistema" }));
  fireEvent.click(architecture.getByRole("button", { name: "Ao vivo" }));
  expect(await map.findByText("Ouvintes")).toBeTruthy();
  expect(architecture.getByText("7")).toBeTruthy();
  const store = within(map.getByRole("region", { name: "Onde fica cada atualização?" }));
  fireEvent.click(store.getByRole("button", { name: "Resposta parcial" }));
  expect(store.getByText("task_partial")).toBeTruthy();
  fireEvent.click(map.getByRole("button", { name: "Página anterior" }));
  await map.findByRole("heading", { name: "Por dentro do Chat" });
  fireEvent.click(map.getByRole("button", { name: "Fechar documentação" }));
  expect(within(page).getByDisplayValue("rascunho")).toBeTruthy();
  expect(submit).not.toHaveBeenCalled();
});

test("navegar para outra tela restaura o painel com a aba aberta", async () => {
  setup({ settings: { toolWindowStripes: false } });
  const fullscreen = await screen.findByRole("button", { name: "Chats e terminais em tela cheia" });
  fireEvent.click(fullscreen);
  const panelRegion = await screen.findByRole("region", { name: "Painel" });
  fireEvent.click(within(panelRegion).getByRole("button", { name: "Novo chat" }));
  const message = await within(panelRegion).findByRole("textbox", { name: "Mensagem" });
  fireEvent.input(message, { target: { value: "Rascunho" } });
  fireEvent.click(screen.getByRole("link", { name: "Chat" }));
  expect(await screen.findByRole("region", { name: "Chat" })).toBeTruthy();
  expect(fullscreen.getAttribute("aria-pressed")).toBe("false");
  const restored = screen.getByRole("region", { name: "Painel" });
  expect(within(restored).getByRole("tab", { selected: true })).toBeTruthy();
  expect(within(restored).getByDisplayValue("Rascunho")).toBe(message);
  expect(within(restored).getByRole("button", { name: "Ocupar a janela" })).toBeTruthy();
});

test("a tela cheia gravada continua quando a abertura reabre a última tela", async () => {
  setLastLocation("/chat");
  panel.toggleFullscreen();
  setup({ settings: { toolWindowStripes: false } });
  // A abertura troca a tela inicial pela última: isso não é uma navegação do usuário.
  await waitFor(() => expect(screen.getByRole("link", { name: "Chat" }).getAttribute("aria-current")).toBe("page"));
  const fullscreen = screen.getByRole("button", { name: "Chats e terminais em tela cheia" });
  expect(fullscreen.getAttribute("aria-pressed")).toBe("true");
  // A navegação seguinte, do usuário, restaura o painel encaixado.
  fireEvent.click(screen.getByRole("link", { name: "Quadro" }));
  await waitFor(() => expect(fullscreen.getAttribute("aria-pressed")).toBe("false"));
});

test("o chat novo mantém o texto e o print ao trocar de aba e voltar, e recomeça vazio depois do envio", async () => {
  const router = routerAt("/chat");
  setup({ router, strict: true });
  let finishUpload = (_: Attachment) => {};
  vi.spyOn(api, "uploadPendingAttachment").mockReturnValue(new Promise((resolve) => { finishUpload = resolve; }));
  const submit = vi.spyOn(api, "submit").mockResolvedValue(chat);
  const open = async () => {
    const form = await within(await screen.findByRole("region", { name: "Chat" })).findByRole("form", { name: "Novo chat" });
    return { form, field: within(form).getByRole("textbox", { name: "Mensagem" }) as HTMLTextAreaElement };
  };
  const first = await open();
  fireEvent.input(first.field, { target: { value: "o que tem no print?" } });
  fireEvent.paste(first.field, { clipboardData: { files: [new File(["x"], "tela.png", { type: "image/png" })] } });
  await within(first.form).findByRole("button", { name: "Tirar tela.png" });

  // O envio do print ao daemon termina com a tela do chat fechada.
  await act(() => router.navigate({ to: "/usage" }));
  await waitFor(() => expect(first.form.isConnected).toBe(false));
  await act(async () => finishUpload({ name: "abc.png", path: "/dados/pending/abc.png", mime: "image/png" }));

  // O Chat aberto de um projeto traz o mesmo rascunho.
  await act(() => router.navigate({ to: "/chat", search: { project: project.id } }));
  const back = await open();
  expect(back.field.value).toBe("o que tem no print? [Imagem 1] ");
  expect(within(back.form).getByRole("button", { name: "Tirar tela.png" })).toBeTruthy();
  const send = within(back.form).getByRole("button", { name: "Enviar" }) as HTMLButtonElement;
  await waitFor(() => expect(send.disabled).toBe(false));
  fireEvent.click(send);
  await waitFor(() => expect(submit).toHaveBeenCalledWith(expect.objectContaining({ prompt: "o que tem no print? [Imagem 1]", attachments: ["abc.png"] })));

  await waitFor(() => expect(router.state.location.pathname).toBe(`/chat/${chat.id}`));
  await act(() => router.navigate({ to: "/chat" }));
  const again = await open();
  expect(again.field.value).toBe("");
  expect(within(again.form).queryByRole("button", { name: "Tirar tela.png" })).toBeNull();
});

test("o painel de detalhes lista os subagentes internos da CLI com estado e salta até eles na conversa", async () => {
  setup({ route: `/chat/${chat.id}` });
  vi.spyOn(api, "task").mockResolvedValue({ ...chat, status: "running", worktree: null });
  vi.spyOn(api, "events").mockResolvedValue([
    { type: "user_message", text: chat.prompt, task_id: chat.id, seq: 1, ts: chat.created_at },
    {
      type: "tool_call",
      id: "sub-1",
      name: "Agent",
      input: { subagent_type: "web-fetch", description: "Ler specs do A2UI 1.0" },
      task_id: chat.id,
      seq: 2,
      ts: chat.created_at,
    },
    {
      type: "tool_call",
      id: "wf-1",
      name: "WebFetch",
      input: { url: "https://example.com" },
      parent: "sub-1",
      task_id: chat.id,
      seq: 3,
      ts: chat.created_at,
    },
    { type: "tool_result", id: "wf-1", output: "ok", is_error: false, parent: "sub-1", task_id: chat.id, seq: 4, ts: chat.created_at },
    { type: "tool_result", id: "sub-1", output: "pronto", is_error: false, task_id: chat.id, seq: 5, ts: chat.created_at },
    {
      type: "tool_call",
      id: "sub-2",
      name: "Agent",
      input: { subagent_type: "web-fetch", description: "Ler specs do MCP Apps" },
      task_id: chat.id,
      seq: 6,
      ts: chat.created_at,
    },
  ]);

  const details = await screen.findByRole("complementary", { name: "Detalhes da conversa" });
  const list = await within(details).findByRole("list", { name: "Subagentes abertos pela CLI" });
  expect(within(details).getByText("1 de 2 ativos")).toBeTruthy();

  const items = within(list).getAllByRole("listitem");
  expect(items).toHaveLength(2);
  expect(items[0]?.textContent).toContain("Ler specs do A2UI 1.0");
  expect(items[0]?.textContent).toContain("web-fetch · 1 ferramenta");
  expect(items[1]?.textContent).toContain("Ler specs do MCP Apps");

  const target = document.querySelector('[data-subagent="sub-1"]') as HTMLElement;
  expect(target).toBeTruthy();
  const scroll = vi.fn();
  target.scrollIntoView = scroll;
  fireEvent.click(within(list).getByRole("button", { name: "Ir até Ler specs do A2UI 1.0 na conversa" }));
  expect(scroll).toHaveBeenCalledWith({ behavior: "smooth", block: "center" });

  // O painel do chat compartilha as abas Linha do tempo e Comunicação com a tela de tarefa.
  fireEvent.click(within(details).getByRole("radio", { name: "Linha do tempo" }));
  expect(await within(details).findByRole("treegrid", { name: "Linha do tempo da tarefa" })).toBeTruthy();
  fireEvent.click(within(details).getByRole("radio", { name: "Comunicação" }));
  expect(await within(details).findByRole("heading", { name: "Comunicação" })).toBeTruthy();
  fireEvent.click(within(details).getByRole("radio", { name: "Detalhes" }));
});
