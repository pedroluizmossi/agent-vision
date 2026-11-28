import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, expect, test, vi } from "vitest";
import { ApiError, api, type PluginInfo, type PluginManifest } from "@/api";
import { createAppRouter } from "@/router";

const agent = createAgent();

function renderApp() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory());
  return render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
}

function setupDaemon() {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 0, completed: 0, failed: 0, cancelled: 0, review: 0 });
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "resourceUsage").mockResolvedValue({ daemon: { rss_bytes: null, cpu_percent: null }, services: {}, sampled_at: "" });
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
}

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const workflow: PluginManifest = {
  id: "workflow",
  name: "Gerenciador de workflow",
  version: "0.1.0",
  api: 1,
  description: "Move as tarefas pelo quadro.",
  command: ["bin/plugin", "--stdio"],
  contributes: { events: true, tools: true, settings: "settings.schema.json" },
  permissions: { network: false, scopes: ["events:read", "tasks:read", "tasks:write"], max_autonomy: "edit" },
};

const base = { dir: "/dados/plugins/workflow", has_settings: true, enabled: false, changes: [], runtime: "not_started" } satisfies Partial<PluginInfo>;

const disabled: PluginInfo = { ...base, id: "workflow", status: "disabled", manifest: workflow };
const enabled: PluginInfo = {
  ...disabled,
  status: "enabled",
  enabled: true,
  approved: { ...workflow.permissions, command: workflow.command, version: "0.1.0" },
  approved_at: "2026-11-28T10:00:00Z",
};
const invalid: PluginInfo = {
  ...base,
  id: "quebrado",
  status: "invalid",
  dir: "/dados/plugins/quebrado",
  has_settings: false,
  error: "escopo desconhecido em `permissions.scopes`: tudo:root",
};

async function openPlugins() {
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const dialog = await screen.findByRole("dialog", { name: "Configurações" });
  fireEvent.click(within(dialog).getByRole("tab", { name: "Plugins" }));
  return dialog;
}

test("lista os plugins, mostra o inválido com o erro e aprova antes de ligar", async () => {
  setupDaemon();
  const list = vi.spyOn(api, "plugins").mockResolvedValue([invalid, disabled]);
  const enable = vi.spyOn(api, "enablePlugin").mockResolvedValue(enabled);
  const dialog = await openPlugins();

  const card = await within(dialog).findByRole("listitem", { name: "Gerenciador de workflow" });
  expect(within(card).getByText("Desligado")).toBeTruthy();
  expect(within(card).getByText("Move as tarefas pelo quadro.")).toBeTruthy();
  const broken = within(dialog).getByRole("listitem", { name: "quebrado" });
  expect(within(broken).getByText("Inválido")).toBeTruthy();
  expect(within(broken).getByRole("alert").textContent).toContain("tudo:root");
  // Inválido não liga.
  expect(within(broken).queryByRole("button", { name: /Ligar/ })).toBeNull();

  list.mockResolvedValue([invalid, enabled]);
  fireEvent.click(within(card).getByRole("button", { name: /Ligar/ }));
  const approval = await screen.findByRole("dialog", { name: "Ligar Gerenciador de workflow?" });
  const view = within(approval);
  expect(view.getByText("Desligada")).toBeTruthy();
  expect(view.getByText("Criar tarefas, mandar mensagens, cancelar e reenviar")).toBeTruthy();
  expect(view.getByText("Seguir o feed de mudanças das tarefas")).toBeTruthy();
  expect(view.getByText("Este plugin pode executar código")).toBeTruthy();
  expect(view.getByRole("note").textContent).toContain("Pode editar");
  expect(view.getByText("bin/plugin --stdio")).toBeTruthy();
  expect(view.getByText("Plugins rodam em sandbox e não abrem sem ele.")).toBeTruthy();

  await act(async () => {
    const result = await agent.act({ steps: [{ ref: "Aprovar e ligar", action: "press" }] });
    expect(result.ok, result.error?.message).toBe(true);
  });
  // Manda de volta exatamente o que mostrou.
  expect(enable).toHaveBeenCalledWith("workflow", {
    network: false,
    scopes: ["events:read", "tasks:read", "tasks:write"],
    max_autonomy: "edit",
    command: ["bin/plugin", "--stdio"],
  });
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Ligar Gerenciador de workflow?" })).toBeNull());
  expect(await within(card).findByText("Ligado")).toBeTruthy();
});

test("ligar com o manifesto mudado no meio do caminho mostra o erro do daemon", async () => {
  setupDaemon();
  vi.spyOn(api, "plugins").mockResolvedValue([disabled]);
  vi.spyOn(api, "enablePlugin").mockRejectedValue(
    new ApiError("O manifesto do plugin mudou com esta janela aberta. Revise as permissões de novo.", 409, "approval_mismatch"),
  );
  const dialog = await openPlugins();
  const card = await within(dialog).findByRole("listitem", { name: "Gerenciador de workflow" });
  fireEvent.click(within(card).getByRole("button", { name: /Ligar/ }));
  const approval = await screen.findByRole("dialog", { name: "Ligar Gerenciador de workflow?" });
  fireEvent.click(within(approval).getByRole("button", { name: "Aprovar e ligar" }));
  expect((await within(approval).findByRole("alert")).textContent).toContain("mudou com esta janela aberta");
});

test("desligar um plugin ligado", async () => {
  setupDaemon();
  vi.spyOn(api, "plugins").mockResolvedValue([enabled]);
  const disable = vi.spyOn(api, "disablePlugin").mockResolvedValue(disabled);
  const dialog = await openPlugins();
  const card = await within(dialog).findByRole("listitem", { name: "Gerenciador de workflow" });
  expect(within(card).getByText("Ligado")).toBeTruthy();
  expect(within(card).getByText(/Não iniciado/)).toBeTruthy();
  vi.spyOn(api, "plugins").mockResolvedValue([disabled]);
  fireEvent.click(within(card).getByRole("button", { name: /Desligar/ }));
  await waitFor(() => expect(disable).toHaveBeenCalledWith("workflow"));
  expect(await within(card).findByText("Desligado")).toBeTruthy();
});

test("manifesto que mudou pede aprovação e mostra o que mudou", async () => {
  setupDaemon();
  const changed: PluginInfo = {
    ...enabled,
    status: "needs_approval",
    changes: ["network", "scopes"],
    manifest: { ...workflow, permissions: { ...workflow.permissions, network: true } },
  };
  vi.spyOn(api, "plugins").mockResolvedValue([changed]);
  const dialog = await openPlugins();
  const card = await within(dialog).findByRole("listitem", { name: "Gerenciador de workflow" });
  expect(within(card).getByText("Precisa de aprovação")).toBeTruthy();
  expect(within(card).getByText(/mudou desde a aprovação: rede, permissões/)).toBeTruthy();
  fireEvent.click(within(card).getByRole("button", { name: /Revisar e ligar/ }));
  const approval = await screen.findByRole("dialog", { name: "Ligar Gerenciador de workflow?" });
  expect(within(approval).getByText(/mudou desde a aprovação: rede, permissões/)).toBeTruthy();
  expect(within(approval).getByText("Ligada: pode acessar a internet e os serviços locais")).toBeTruthy();
});

test("configurações geradas do esquema, logs vazios e estado vazio", async () => {
  setupDaemon();
  vi.spyOn(api, "plugins").mockResolvedValue([disabled]);
  vi.spyOn(api, "pluginConfig").mockResolvedValue({
    schema: {
      fields: [
        { key: "limit", label: "Tarefas por vez", type: "number", default: 2 },
        { key: "dry_run", label: "Só simular", type: "boolean", default: false },
      ],
    },
    values: { limit: 2, dry_run: false },
  });
  const save = vi.spyOn(api, "savePluginConfig").mockResolvedValue({
    schema: null,
    values: { limit: 2, dry_run: true },
  });
  vi.spyOn(api, "pluginLogs").mockResolvedValue([]);
  const dialog = await openPlugins();
  const card = await within(dialog).findByRole("listitem", { name: "Gerenciador de workflow" });

  fireEvent.click(within(card).getByRole("button", { name: "Configurações" }));
  const form = await within(card).findByRole("form", { name: "Configurações de Gerenciador de workflow" });
  await within(form).findByText("Tarefas por vez");
  await act(async () => {
    const result = await agent.act({ steps: [{ ref: "Só simular", action: "setChecked", args: [true] }] });
    expect(result.ok, result.error?.message).toBe(true);
  });
  fireEvent.click(within(form).getByRole("button", { name: "Salvar" }));
  await waitFor(() => expect(save).toHaveBeenCalledWith("workflow", { limit: 2, dry_run: true }));
  expect(await within(form).findByText("Configurações salvas.")).toBeTruthy();

  fireEvent.click(within(card).getByRole("button", { name: "Logs" }));
  expect(await within(card).findByText("Sem logs desde que o daemon subiu.")).toBeTruthy();
});

test("sem plugins explica onde colocar um", async () => {
  setupDaemon();
  vi.spyOn(api, "plugins").mockResolvedValue([]);
  vi.spyOn(api, "system").mockResolvedValue({
    version: "0.1.0", addr: "127.0.0.1:7317", pid: 1, executable: null, started_at: "2026-11-28T00:00:00Z",
    db_path: "/dados/agent-vision.db", worktrees: "/dados/worktrees", mcp_url: null,
    limits: { max_depth: 2, max_active: 4, max_cost: null, max_running: null },
    plugins_dir: "/dados/plugins",
  });
  const dialog = await openPlugins();
  expect(await within(dialog).findByText(/copie a pasta do plugin .* para \/dados\/plugins e recarregue/)).toBeTruthy();
});

const system = {
  version: "0.1.0", addr: "127.0.0.1:7317", pid: 1, executable: null, started_at: "2026-11-28T00:00:00Z",
  db_path: "/dados/agent-vision.db", worktrees: "/dados/worktrees", mcp_url: null,
  limits: { max_depth: 2, max_active: 4, max_cost: null, max_running: null },
  plugins_dir: "/dados/plugins",
};

test("mostra o estado de execução, o motivo de bloqueado ou caiu, o sandbox e os logs com nível", async () => {
  setupDaemon();
  vi.spyOn(api, "system").mockResolvedValue({
    ...system,
    plugin_sandbox: { available: true, tool: "/usr/bin/bwrap", version: "bubblewrap 0.11.0" },
  });
  const crashed: PluginInfo = {
    ...enabled,
    id: "caido",
    manifest: { ...workflow, id: "caido", name: "Caído" },
    runtime: "crashed",
    runtime_reason: "o processo saiu com o código 3 (3 quedas em 60 s; desligue e ligue o plugin para tentar de novo)",
  };
  const blocked: PluginInfo = {
    ...enabled,
    id: "travado",
    manifest: { ...workflow, id: "travado", name: "Travado" },
    runtime: "blocked",
    runtime_reason: "o interpretador /home/u/.nvm/node fica fora do sandbox",
  };
  vi.spyOn(api, "plugins").mockResolvedValue([{ ...enabled, runtime: "running" }, crashed, blocked]);
  const logs = vi.spyOn(api, "pluginLogs").mockResolvedValue([
    { at: "2026-11-28T10:00:00Z", stream: "host", line: "estado: rodando" },
    { at: "2026-11-28T10:00:01Z", stream: "plugin", level: "warn", line: "fila cheia" },
  ]);
  const dialog = await openPlugins();

  expect(await within(dialog).findByText("Os plugins rodam num sandbox: /usr/bin/bwrap (bubblewrap 0.11.0).")).toBeTruthy();
  const card = await within(dialog).findByRole("listitem", { name: "Gerenciador de workflow" });
  expect(within(card).getByText("Rodando")).toBeTruthy();
  expect(within(card).queryByRole("alert")).toBeNull();
  const caido = within(dialog).getByRole("listitem", { name: "Caído" });
  expect(within(caido).getByText("Caiu")).toBeTruthy();
  expect(within(caido).getByRole("alert").textContent).toContain("código 3");
  const travado = within(dialog).getByRole("listitem", { name: "Travado" });
  expect(within(travado).getByText("Bloqueado")).toBeTruthy();
  expect(within(travado).getByRole("alert").textContent).toContain("Bloqueado, nada foi executado: o interpretador");

  fireEvent.click(within(card).getByRole("button", { name: "Logs" }));
  const section = await within(card).findByRole("region", { name: "Logs de Gerenciador de workflow" });
  await waitFor(() => expect(section.textContent).toContain("[plugin] warn fila cheia"));
  expect(section.textContent).toContain("[host] estado: rodando");
  // Abertos, os logs são relidos.
  const before = logs.mock.calls.length;
  await waitFor(() => expect(logs.mock.calls.length).toBeGreaterThan(before), { timeout: 4000 });
});

test("sem sandbox avisa que os plugins ficam bloqueados", async () => {
  setupDaemon();
  vi.spyOn(api, "system").mockResolvedValue({
    ...system,
    plugin_sandbox: { available: false, reason: "bwrap não está instalado" },
  });
  vi.spyOn(api, "plugins").mockResolvedValue([disabled]);
  const dialog = await openPlugins();
  const alert = await within(dialog).findByText(/Sandbox indisponível, então os plugins ficam bloqueados: bwrap não está instalado/);
  expect(alert.closest("[role=alert]")).toBeTruthy();
});

test("o aviso plugins_changed do WebSocket relê a lista", async () => {
  setupDaemon();
  const sockets: { onmessage?: (msg: { data: string }) => void }[] = [];
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    onmessage?: (msg: { data: string }) => void;
    constructor() {
      sockets.push(this);
      queueMicrotask(() => this.onopen?.());
    }
    close() {}
    send() {}
  });
  const list = vi.spyOn(api, "plugins").mockResolvedValue([{ ...enabled, runtime: "starting" }]);
  const dialog = await openPlugins();
  const card = await within(dialog).findByRole("listitem", { name: "Gerenciador de workflow" });
  expect(within(card).getByText("Iniciando")).toBeTruthy();
  list.mockResolvedValue([{ ...enabled, runtime: "running" }]);
  act(() => sockets.at(-1)?.onmessage?.({ data: JSON.stringify({ kind: "plugins_changed" }) }));
  expect(await within(card).findByText("Rodando")).toBeTruthy();
});
