import { getAction, resolveAction, runAction } from "@/lib/actions";
import { PLUGINS_KEY } from "@/lib/plugins";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, expect, test, vi } from "vitest";
import { ApiError, api, type PluginInfo, type PluginManifest, type PluginPanelData, type PluginUsage } from "@/api";
import { createAppRouter } from "@/router";
import { taskCountsDefaults } from "@/test/fixtures";

const agent = createAgent();

function renderApp() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory());
  return render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
}

function setupDaemon() {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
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
  permissions: { network: false, scopes: ["events:read", "tasks:read", "tasks:write"], max_autonomy: "full" },
};

const base = { dir: "/dados/plugins/workflow", has_settings: true, enabled: false, changes: [], runtime: "not_started" } satisfies Partial<PluginInfo>;

const digest = `sha256:${"0a".repeat(32)}`;
const disabled: PluginInfo = { ...base, id: "workflow", status: "disabled", manifest: workflow, digest };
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
  fireEvent.click(within(dialog).getByRole("tab", { name: "Extensões" }));
  fireEvent.click(within(dialog).getByRole("tab", { name: "Plugins" }));
  return dialog;
}

test("Windows exige confiança explícita antes de executar a versão mostrada", async () => {
  setupDaemon();
  vi.spyOn(api, "system").mockResolvedValue({ windows_plugin_trust: true } as Awaited<ReturnType<typeof api.system>>);
  vi.spyOn(api, "plugins").mockResolvedValue([disabled]);
  const enable = vi.spyOn(api, "enablePlugin").mockResolvedValue(enabled);
  const dialog = await openPlugins();
  const card = await within(dialog).findByRole("listitem", { name: "Gerenciador de workflow" });
  fireEvent.click(within(card).getByRole("button", { name: /Ligar/ }));
  const view = within(await screen.findByRole("dialog", { name: "Ligar Gerenciador de workflow?" }));
  const checkbox = await view.findByRole("checkbox", { name: /Confio em workflow/ });
  expect(view.getByText("Sem restrição pelo AV")).toBeTruthy();
  const button = view.getByRole("button", { name: "Aprovar e ligar" });
  expect(button.hasAttribute("disabled")).toBe(true);
  expect(enable).not.toHaveBeenCalled();
  fireEvent.click(checkbox);
  fireEvent.click(button);
  await waitFor(() => expect(enable).toHaveBeenCalledWith("workflow", expect.objectContaining({ digest, windows_trusted: true })));
});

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
  expect(view.getByRole("note").textContent).toContain("Total");
  expect(view.getByText("bin/plugin --stdio")).toBeTruthy();
  expect(view.getByText("Plugins rodam em sandbox e não abrem sem ele.")).toBeTruthy();
  // A origem: o resumo do conteúdo da pasta, que vai junto com a aprovação.
  expect(view.getByText("Conteúdo (SHA-256)")).toBeTruthy();
  expect(view.getByText(digest)).toBeTruthy();

  {
    const result = await agent.act({ steps: [{ ref: "Aprovar e ligar", action: "press" }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  // Manda de volta exatamente o que mostrou.
  expect(enable).toHaveBeenCalledWith("workflow", {
    digest,
    network: false,
    scopes: ["events:read", "tasks:read", "tasks:write"],
    max_autonomy: "full",
    command: ["bin/plugin", "--stdio"],
    tools_without_preset: true,
  });
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Ligar Gerenciador de workflow?" })).toBeNull());
  expect(await within(card).findByText("Ligado")).toBeTruthy();
});

test("ligar já libera as ações de interface do manifesto que ficaram marcadas", async () => {
  setupDaemon();
  const manifest: PluginManifest = {
    ...workflow,
    contributes: {
      ...workflow.contributes,
      actions: [
        { id: "agenda", label: "Agenda", location: "screen", sidebar: true },
        { id: "rapido", label: "Criar rápido", location: "palette" },
      ],
    },
  };
  vi.spyOn(api, "plugins").mockResolvedValue([{ ...disabled, manifest }]);
  const enable = vi.spyOn(api, "enablePlugin").mockResolvedValue({ ...enabled, manifest });
  const dialog = await openPlugins();
  const card = await within(dialog).findByRole("listitem", { name: "Gerenciador de workflow" });
  fireEvent.click(within(card).getByRole("button", { name: /Ligar/ }));
  const approval = await screen.findByRole("dialog", { name: "Ligar Gerenciador de workflow?" });
  const view = within(approval);
  const group = view.getByRole("group", { name: "Onde aparece no app" });
  expect(within(group).getByText("Tela própria")).toBeTruthy();
  expect(within(group).getByText("Paleta de comandos")).toBeTruthy();
  // Todas vêm marcadas; desmarca a da paleta.
  const boxes = within(group).getAllByRole("checkbox");
  expect(boxes.map((b) => b.getAttribute("aria-checked"))).toEqual(["true", "true"]);
  fireEvent.click(boxes[1]);
  fireEvent.click(view.getByRole("button", { name: "Aprovar e ligar" }));
  await waitFor(() => expect(enable).toHaveBeenCalled());
  expect(enable.mock.calls[0][1].actions).toEqual(["agenda"]);
});

test("liga sem liberar ações de interface quando o resumo da pasta está indisponível", async () => {
  setupDaemon();
  const manifest: PluginManifest = {
    ...workflow,
    permissions: { network: false, scopes: [], max_autonomy: null },
    contributes: {
      ...workflow.contributes,
      actions: [{ id: "agenda", label: "Agenda", location: "screen" }],
    },
  };
  const plugin = { ...disabled, manifest, digest: undefined };
  vi.spyOn(api, "plugins").mockResolvedValue([plugin]);
  const enable = vi.spyOn(api, "enablePlugin").mockResolvedValue({ ...plugin, status: "enabled", enabled: true });
  const dialog = await openPlugins();
  const card = await within(dialog).findByRole("listitem", { name: "Gerenciador de workflow" });
  fireEvent.click(within(card).getByRole("button", { name: /Ligar/ }));
  const view = within(await screen.findByRole("dialog", { name: "Ligar Gerenciador de workflow?" }));
  expect(view.getByText(/O resumo da pasta está indisponível/)).toBeTruthy();
  const checkbox = view.getByRole("checkbox", { name: /Agenda/ });
  expect(checkbox.getAttribute("aria-disabled")).toBe("true");
  expect(checkbox.getAttribute("aria-checked")).toBe("false");
  fireEvent.click(view.getByRole("button", { name: "Aprovar e ligar" }));
  await waitFor(() => expect(enable).toHaveBeenCalled());
  expect(enable.mock.calls[0][1]).not.toHaveProperty("actions");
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

test("reiniciar um plugin ligado, e o erro do daemon aparece no cartão", async () => {
  setupDaemon();
  const crashed: PluginInfo = { ...enabled, runtime: "crashed", runtime_reason: "o initialize falhou" };
  vi.spyOn(api, "plugins").mockResolvedValue([crashed]);
  const restart = vi.spyOn(api, "restartPlugin").mockResolvedValue({ ...enabled, runtime: "starting" });
  const dialog = await openPlugins();
  const card = await within(dialog).findByRole("listitem", { name: "Gerenciador de workflow" });
  expect(within(card).getByText(/o initialize falhou/)).toBeTruthy();
  vi.spyOn(api, "plugins").mockResolvedValue([{ ...enabled, runtime: "starting" }]);
  {
    const result = await agent.act({ steps: [{ ref: "Reiniciar", action: "press" }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  await waitFor(() => expect(restart).toHaveBeenCalledWith("workflow"));
  expect(await within(card).findByText(/Iniciando/)).toBeTruthy();

  // O plugin foi desligado por fora: o daemon recusa e a mensagem traduzida aparece.
  restart.mockRejectedValue(
    new ApiError("Este plugin está desligado (ou precisa de nova aprovação): ligue para reiniciar.", 409, "plugin_not_enabled"),
  );
  fireEvent.click(within(card).getByRole("button", { name: /Reiniciar/ }));
  expect((await within(card).findByRole("alert")).textContent).toContain("ligue para reiniciar");
});

test("conteúdo que mudou com o mesmo manifesto só avisa no cartão", async () => {
  setupDaemon();
  vi.spyOn(api, "plugins").mockResolvedValue([{ ...enabled, content_changed: true, runtime: "running" }]);
  const dialog = await openPlugins();
  const card = await within(dialog).findByRole("listitem", { name: "Gerenciador de workflow" });
  expect(within(card).getByText("Ligado")).toBeTruthy();
  expect(within(card).getByText(/Os arquivos mudaram desde a aprovação/)).toBeTruthy();
  expect(within(card).queryByRole("button", { name: /Revisar e ligar/ })).toBeNull();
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
  {
    const result = await agent.act({ steps: [{ ref: "Só simular", action: "setChecked", args: [true] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  fireEvent.click(within(form).getByRole("button", { name: "Salvar" }));
  await waitFor(() => expect(save).toHaveBeenCalledWith("workflow", { limit: 2, dry_run: true }));
  expect(await within(form).findByText("Configurações salvas.")).toBeTruthy();

  fireEvent.click(within(card).getByRole("button", { name: "Logs" }));
  expect(await within(card).findByText("Sem logs desde que o daemon subiu.")).toBeTruthy();
});

test("o segredo que o plugin declara é preenchido no cartão, sem passar pelo Cofre", async () => {
  setupDaemon();
  const key = { name: "CHAVE", label: "Chave da API", url: "https://exemplo.com/chaves", required: true };
  const plugin: PluginInfo = { ...enabled, has_settings: false, runtime: "blocked", runtime_reason: "falta preencher",
    manifest: { ...workflow, secrets: [key], http: [{ host: "api.exemplo.com", secret: "CHAVE" }] } };
  const filled: PluginInfo = { ...plugin, filled_secrets: ["CHAVE"], runtime: "running", runtime_reason: undefined };
  const list = vi.spyOn(api, "plugins").mockResolvedValue([plugin]);
  const set = vi.spyOn(api, "setPluginSecret").mockRejectedValueOnce(new Error("chaveiro trancado")).mockResolvedValue(filled);
  const remove = vi.spyOn(api, "deletePluginSecret").mockResolvedValue(plugin);
  const dialog = await openPlugins();
  const card = await within(dialog).findByRole("listitem", { name: "Gerenciador de workflow" });

  // Já aberto onde falta, com um aviso só.
  expect(within(card).getAllByRole("alert").map((e) => e.textContent)).toEqual(["Para abrir, falta preencher: Chave da API."]);
  const form = within(card).getByRole("form", { name: "Chave da API" });
  expect(within(form).getByRole("link", { name: "Onde conseguir" }).getAttribute("href")).toBe(key.url);
  const input = within(form).getByLabelText("Chave da API");
  expect(input.getAttribute("type")).toBe("password");
  fireEvent.input(input, { target: { value: "valor-secreto" } });
  fireEvent.click(within(form).getByRole("button", { name: "Salvar" }));
  expect(await within(form).findByText("chaveiro trancado")).toBeTruthy();

  list.mockResolvedValue([filled]);
  fireEvent.click(within(form).getByRole("button", { name: "Salvar" }));
  await waitFor(() => expect(set).toHaveBeenLastCalledWith("workflow", "CHAVE", "valor-secreto"));
  await waitFor(() => expect(within(card).queryByRole("form")).toBeNull());
  expect(within(card).queryByRole("alert")).toBeNull();

  // Preenchido, a configuração mostra só que tem valor, e dá para apagar.
  fireEvent.click(within(card).getByRole("button", { name: "Configurações" }));
  expect(within(card).getByText("Preenchido")).toBeTruthy();
  expect((within(card).getByLabelText("Chave da API", { selector: "input" }) as HTMLInputElement).value).toBe("");
  list.mockResolvedValue([plugin]);
  fireEvent.click(within(card).getByRole("button", { name: "Apagar Chave da API" }));
  await waitFor(() => expect(remove).toHaveBeenCalledWith("workflow", "CHAVE"));
});

test("a aprovação mostra os segredos e os sites que o plugin pede", async () => {
  setupDaemon();
  const manifest = { ...workflow, secrets: [{ name: "CHAVE", label: "Chave da API", required: true }], http: [{ host: "api.exemplo.com", secret: "CHAVE" }] };
  vi.spyOn(api, "plugins").mockResolvedValue([{ ...disabled, manifest }]);
  const dialog = await openPlugins();
  const card = await within(dialog).findByRole("listitem", { name: "Gerenciador de workflow" });
  // Desligado, não cobra o segredo.
  expect(within(card).queryByRole("alert")).toBeNull();
  fireEvent.click(within(card).getByRole("button", { name: /Ligar/ }));
  const view = within(await screen.findByRole("dialog", { name: "Ligar Gerenciador de workflow?" }));
  expect(view.getByText("Chave da API")).toBeTruthy();
  expect(view.getByText("api.exemplo.com")).toBeTruthy();
});

test("sem plugins explica onde colocar um", async () => {
  setupDaemon();
  vi.spyOn(api, "plugins").mockResolvedValue([]);
  vi.spyOn(api, "system").mockResolvedValue({
    version: "0.1.0", addr: "127.0.0.1:7317", pid: 1, executable: null, started_at: "2026-11-28T00:00:00Z",
    db_path: "/dados/agent-vision.db", worktrees: "/dados/worktrees", mcp_url: null,
    limits: { max_depth: 2, max_active: 4, max_tree_tasks: 50, max_running: null },
    plugins_dir: "/dados/plugins",
  });
  const dialog = await openPlugins();
  expect(await within(dialog).findByText(/copie a pasta dele .* para \/dados\/plugins e recarregue/)).toBeTruthy();
});

const system = {
  version: "0.1.0", addr: "127.0.0.1:7317", pid: 1, executable: null, started_at: "2026-11-28T00:00:00Z",
  db_path: "/dados/agent-vision.db", worktrees: "/dados/worktrees", mcp_url: null,
  limits: { max_depth: 2, max_active: 4, max_tree_tasks: 50, max_running: null },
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

test("a tela do plugin renderiza texto e campos sem interpretar HTML", async () => {
  setupDaemon();
  vi.spyOn(api, "plugins").mockResolvedValue([{ ...enabled, actions: [{ id: "resumo", label: "Resumo do fluxo", location: "screen" }] }]);
  const action = vi.spyOn(api, "pluginAction").mockResolvedValue({ text: "<b>Teste</b>", fields: { Estado: "Revisado" } });
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: ["/plugins/workflow/resumo"] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  expect(await screen.findByText("<b>Teste</b>", {}, { timeout: 5000 })).toBeTruthy();
  expect(screen.getByText("Revisado")).toBeTruthy();
  expect(action).toHaveBeenCalledWith("workflow", "resumo", undefined, true);
});

test("revisa permissões antes de salvar e revoga pelo cartão do plugin", async () => {
  const http = [{ host: "api.exemplo.com", auth: { source: { from: "command", argv: ["gh", "auth", "token"] } } }];
  setupDaemon();
  vi.spyOn(api, "plugins").mockResolvedValue([enabled]);
  vi.spyOn(api, "pluginExtensions").mockResolvedValue({ interval_secs: 60, http });
  const save = vi.spyOn(api, "setPluginExtensions").mockImplementation(async (_, value) => value);
  const dialog = await openPlugins();
  const view = within(dialog);
  fireEvent.click(await view.findByRole("button", { name: "Acessos e extensões" }));
  const credentials = await view.findByLabelText("Credenciais (referências JSON)");
  fireEvent.change(credentials, { target: { value: "{" } });
  fireEvent.click(view.getByText("Revisar alterações"));
  expect(view.getByText("Confira os campos JSON e os limites numéricos.")).toBeTruthy();
  const refs = { key: { from: "env", var: "PLUGIN_TEST_KEY" } };
  fireEvent.change(credentials, { target: { value: JSON.stringify(refs) } });
  fireEvent.change(view.getByLabelText("Intervalo (s)"), { target: { value: "90" } });
  fireEvent.click(view.getByText("Revisar alterações"));
  expect(save).not.toHaveBeenCalled();
  fireEvent.click(view.getByText("Aplicar e reiniciar"));
  await waitFor(() => expect(save).toHaveBeenCalledWith("workflow", expect.objectContaining({ credentials: refs, http, interval_secs: 90 })));
  fireEvent.click(await view.findByText("Revogar extensões"));
  fireEvent.click(view.getByText("Aplicar e reiniciar"));
  await waitFor(() => expect(save).toHaveBeenLastCalledWith("workflow", {}));
});

test("a tela interativa mantém a ação original e mostra a resposta do formulário", async () => {
  setupDaemon();
  vi.spyOn(api, "plugins").mockResolvedValue([{ ...enabled, actions: [{ id: "resumo", label: "Painel", location: "screen" }] }]);
  const action = vi.spyOn(api, "pluginAction").mockImplementation(async (_plugin, _id, _task, _screen, input) => input
    ? { text: "Salvo", fields: {} }
    : { text: "Dados", fields: {}, blocks: [
      { type: "markdown", text: "**Resumo do projeto local**\n\n![rastreio](https://example.org/x) <script>ruim()</script>" },
      { type: "table", columns: ["Projeto"], rows: [["Teste"]] },
      { type: "chart", label: "Execuções", points: [{ label: "Sucesso", value: 15 }] },
      { type: "form", id: "editar", label: "Gravar", inputs: [{ id: "nome", label: "Nome", required: true }] },
      { type: "button", id: "atualizar", label: "Atualizar dados" },
    ] });
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: ["/plugins/workflow/resumo"] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  const field = await screen.findByLabelText("Nome", {}, { timeout: 5000 });
  expect(screen.getByText("Resumo do projeto local").closest("strong")).toBeTruthy();
  expect(screen.queryByAltText("rastreio")).toBeNull();
  expect(screen.getByRole("cell", { name: "Teste" })).toBeTruthy();
  expect(screen.getByText("Sucesso")).toBeTruthy();
  expect(screen.getByRole("button", { name: "Atualizar dados" })).toBeTruthy();
  fireEvent.change(field, { target: { value: "Novo" } });
  fireEvent.click(screen.getByRole("button", { name: "Gravar" }));
  expect(await screen.findByText("Salvo")).toBeTruthy();
  expect(action).toHaveBeenLastCalledWith("workflow", "resumo", undefined, true, { id: "editar", values: { nome: "Novo" } });
});

test("consulta o histórico e configura cron e acesso sem preset", async () => {
  setupDaemon();
  vi.spyOn(api, "plugins").mockResolvedValue([enabled]);
  vi.spyOn(api, "pluginExtensions").mockResolvedValue({});
  vi.spyOn(api, "pluginDiagnostics").mockResolvedValue({
    protocol: { version: "1.1", capabilities: ["schedule_ack"] },
    pending: 2, dropped: 0, next: null, usage: { cpu_ms: 9, rss_bytes: 1048576 },
    history: [{ at: "2026-12-13T09:00:00Z", finished: "2026-12-13T09:00:01Z", status: "ok", delivery_id: "teste" }],
    methods: { schedule: { count: 1, errors: 0, total_us: 2500, max_us: 2500, solo: 2, solo_us: 4000, http_calls: 5, http_us: 3000 } },
    http: { "api.exemplo.com": { count: 5, errors: 1, total_us: 3000, max_us: 900 }, "": { count: 1, errors: 1, total_us: 1, max_us: 1 } },
    versions: { "0.1.0": { count: 1, errors: 0, total_us: 1, max_us: 1 } },
    life: { start: 3, crash: 1 },
  });
  const save = vi.spyOn(api, "setPluginExtensions").mockImplementation(async (_, value) => value);
  const view = within(await openPlugins());
  fireEvent.click(await view.findByRole("button", { name: "Acessos e extensões" }));
  fireEvent.click(await view.findByText("Diagnóstico e histórico"));
  expect(await view.findByText("schedule")).toBeTruthy();
  expect(view.getByText(/Confirmada/)).toBeTruthy();
  const row = (name: string) => view.getByRole("rowheader", { name }).closest("tr")!.textContent;
  expect(row("schedule")).toMatch(/^schedule10[\d,]+[\d,]+2,575%$/);
  expect(row("não liberado")).toContain("11");
  expect(view.getByText("Subiu: 3 · Caiu: 1")).toBeTruthy();
  expect(view.queryByText("Versão")).toBeNull();
  fireEvent.change(view.getByLabelText(/Cron \(UTC/), { target: { value: "0 10 * * *" } });
  fireEvent.click(view.getByRole("switch", { name: /Oferecer ferramentas/ }));
  fireEvent.click(view.getByText("Revisar alterações"));
  fireEvent.click(view.getByText("Aplicar e reiniciar"));
  await waitFor(() => expect(save).toHaveBeenCalledWith("workflow",
    expect.objectContaining({ cron: "0 10 * * *", tools_without_preset: true, hooks: [] })));
});

test("as Configurações levam aos plugins da loja", async () => {
  setupDaemon();
  vi.spyOn(api, "plugins").mockResolvedValue([]);
  vi.spyOn(api, "packages").mockResolvedValue([]);
  const store = vi.spyOn(api, "store").mockResolvedValue({ state: "ready", packages: [], collections: [], featured: [], generated_at: null, checked_at: null, error: null });
  const view = within(await openPlugins());
  fireEvent.click(await view.findByRole("link", { name: "Plugins na loja" }));
  expect((await screen.findByRole("radio", { name: "Plugins" })).getAttribute("aria-checked")).toBe("true");
  await waitFor(() => expect(store).toHaveBeenCalled());
});

test("atalho configurado abre a tela e a lista envia mudanças e ações de contexto", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", keymap: { "plugin.workflow/painel": ["ctrl+shift+u"] } }));
  vi.spyOn(api, "plugins").mockResolvedValue([{ ...enabled, actions: [
    { id: "painel", label: "Minha visão", location: "screen", sidebar: true, window: true, badge: true },
  ] }]);
  const invoke = vi.spyOn(api, "pluginAction").mockImplementation(async (_, __, ___, ____, interaction) => ({
    text: "Situação da equipe", fields: {}, badge: 19,
    blocks: [{ type: "list", id: "linhas", items: [{ id: "a", label: "Revisão", checked: interaction?.values.checked === "true" }],
      menu: [{ id: "archive", label: "Guardar item" }] }],
  }));
  renderApp();
  const button = await screen.findByRole("button", { name: "workflow · Minha visão: 19" });
  fireEvent.keyDown(document.body, { key: "u", ctrlKey: true, shiftKey: true });
  const checkbox = await screen.findByRole("checkbox", { name: "Revisão" });
  fireEvent.click(checkbox);
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("workflow", "painel", undefined, true,
    { id: "linhas", values: { item: "a", checked: "true" } }));
  await waitFor(() => expect(checkbox.getAttribute("aria-checked")).toBe("true"));
  fireEvent.click(screen.getByRole("button", { name: "Ações de Revisão" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Guardar item" }));
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("workflow", "painel", undefined, true,
    { id: "linhas", values: { item: "a", action: "archive" } }));
  fireEvent.click(button);
  await waitFor(() => expect(screen.getAllByText("Situação da equipe")).toHaveLength(2));
});

test("os campos de data e seleção devolvem valores estáveis", async () => {
  setupDaemon();
  vi.spyOn(api, "plugins").mockResolvedValue([{ ...enabled, actions: [{ id: "f", label: "Filtro do projeto", location: "screen" }] }]);
  const invoke = vi.spyOn(api, "pluginAction").mockResolvedValue({
    text: "", fields: {}, blocks: [{ type: "form", id: "f", label: "Aplicar filtro", inputs: [
      { id: "date", label: "Prazo", kind: "date", value: "2026-12-13", required: true },
      { id: "level", label: "Nível", kind: "select", required: true, value: "high",
        options: [{ id: "high", label: "Alto" }, { id: "low", label: "Baixo" }] },
    ] }],
  });
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: ["/plugins/workflow/f"] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  fireEvent.change(await screen.findByLabelText("Prazo"), { target: { value: "2026-12-15" } });
  fireEvent.click(screen.getByRole("button", { name: "Aplicar filtro" }));
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("workflow", "f", undefined, true,
    { id: "f", values: { date: "2026-12-15", level: "high" } }));
});

test("a tela ganha navegação própria, abas, busca imediata, progresso e grupos", async () => {
  setupDaemon();
  vi.spyOn(api, "plugins").mockResolvedValue([{ ...enabled, actions: [
    { id: "f", label: "Lista pessoal", location: "screen", navigation: true, window: true, icon: "list_checks" },
  ] }]);
  const invoke = vi.spyOn(api, "pluginAction").mockResolvedValue({ text: "", fields: {}, blocks: [
    { type: "tabs", id: "views", label: "Visão", value: "all", options: [{ id: "all", label: "Tudo" }, { id: "late", label: "Atraso", count: 2, tone: "danger" }] },
    { type: "progress", label: "Feitas", value: 2, max: 5 },
    { type: "search", id: "busca", label: "Pesquisar registros", value: "" },
    { type: "list", id: "l", group: "Prioridade", tone: "danger", items: [{ id: "i", label: "Ler" }], menu: [] },
    { type: "form", id: "f", label: "Gravar", inputs: [
      { id: "body", kind: "textarea", label: "Descrição longa", required: true },
      { id: "time", kind: "time", label: "Horário local", required: true },
    ] },
  ] });
  renderApp();
  fireEvent.click(await screen.findByRole("link", { name: "Lista pessoal" }));
  expect(await screen.findByRole("progressbar", { name: "Feitas" })).toBeTruthy();
  expect(screen.getByRole("tab", { name: /Atraso/ }).classList.contains("text-failed")).toBe(true);
  fireEvent.click(screen.getByRole("tab", { name: /Atraso/ }));
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("workflow", "f", undefined, true, { id: "views", values: { value: "late" } }));
  fireEvent.change(screen.getByLabelText("Pesquisar registros"), { target: { value: "texto" } });
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("workflow", "f", undefined, true, { id: "busca", values: { query: "texto" } }));
  fireEvent.click(screen.getByRole("button", { name: "Prioridade" }));
  await waitFor(() => expect(screen.getByRole("button", { name: "Prioridade" }).getAttribute("aria-expanded")).toBe("false"));
  fireEvent.change(screen.getByLabelText("Descrição longa"), { target: { value: "a\nb" } });
  fireEvent.change(screen.getByLabelText("Horário local"), { target: { value: "13:22" } });
  fireEvent.click(screen.getByRole("button", { name: "Gravar" }));
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("workflow", "f", undefined, true, { id: "f", values: { body: "a\nb", time: "13:22" } }));
});

test("o cartão do Início atualiza o próprio conteúdo sem abrir a barra superior", async () => {
  setupDaemon();
  vi.mocked(api.projects).mockResolvedValue([{ id: "p1", name: "Projeto", path: "/dev/projeto", created_at: "2026-11-24T00:00:00Z" }]);
  vi.spyOn(api, "plugins").mockResolvedValue([{ ...enabled, actions: [
    { id: "hoje", label: "Agenda pessoal", location: "dashboard" },
    { id: "agenda", label: "Abrir agenda", location: "screen" },
  ] }]);
  const invoke = vi.spyOn(api, "pluginAction").mockImplementation(async (_, __, ___, ____, input) => ({
    fields: {}, text: input ? "Atualizado" : "Pendências", blocks: [{ type: "button", id: "done", label: "Concluir item" }],
  }));
  renderApp();
  const card = await screen.findByRole("region", { name: "Agenda pessoal" });
  fireEvent.click(await within(card).findByRole("button", { name: "Concluir item" }));
  expect(await within(card).findByText("Atualizado")).toBeTruthy();
  expect(invoke).toHaveBeenCalledWith("workflow", "hoje", undefined, true, { id: "done", values: {} }, { surface: "dashboard" });
  expect(screen.queryByRole("link", { name: "Abrir agenda" })).toBeNull();
  expect(within(card).getByRole("link").getAttribute("href")).toContain("/plugins/workflow/agenda");
});

test("a ação de mensagem só compartilha o texto revisado depois de salvar", async () => {
  setupDaemon();
  const { MessageActions, MessageButtons } = await import("./components/PluginSurfaces");
  vi.spyOn(api, "plugins").mockResolvedValue([{ ...enabled, actions: [
    { id: "guardar", label: "Guardar mensagem", location: "message" },
  ] }]);
  const invoke = vi.spyOn(api, "pluginAction").mockResolvedValue({ fields: {}, text: "Pronto" });
  render(<QueryClientProvider client={new QueryClient()}>
    <MessageActions task="t1"><MessageButtons text="Original" /></MessageActions>
  </QueryClientProvider>);
  fireEvent.click(await screen.findByRole("button", { name: "Guardar mensagem" }));
  fireEvent.change(await screen.findByLabelText("Título"), { target: { value: "Novo" } });
  fireEvent.change(screen.getByLabelText(/Trecho compartilhado/), { target: { value: "Revisado" } });
  expect(invoke).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Salvar" }));
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("workflow", "guardar", "t1", false,
    { id: "capture", values: { title: "Novo", description: "Revisado" } }, { surface: "message" }));
});

test("o plugin recebe só o trecho selecionado, pelo menu dele", async () => {
  setupDaemon();
  const { MessageActions } = await import("./components/PluginSurfaces");
  const { SelectionActions } = await import("./components/SelectionActions");
  vi.spyOn(api, "plugins").mockResolvedValue([{ ...enabled, actions: [
    { id: "guardar", label: "Guardar mensagem", location: "message" },
  ] }]);
  render(<QueryClientProvider client={new QueryClient()}>
    <MessageActions task="t1"><SelectionActions /><ol><li>antes <b>o trecho</b> depois</li></ol></MessageActions>
  </QueryClientProvider>);
  await waitFor(() => expect(api.plugins).toHaveBeenCalled());
  const part = screen.getByText("o trecho");
  window.getSelection()!.selectAllChildren(part);
  fireEvent.contextMenu(part);
  fireEvent.click(await screen.findByRole("menuitem", { name: "Guardar mensagem" }));
  expect((await screen.findByLabelText<HTMLTextAreaElement>(/Trecho compartilhado/)).value).toBe("o trecho");
});

test("no novo chat o botão do plugin reserva espaço para o nome antes de carregar o contador", async () => {
  setupDaemon();
  const { PluginChat } = await import("./components/PluginSurfaces");
  vi.spyOn(api, "plugins").mockResolvedValue([{ ...enabled, actions: [
    { id: "chat", label: "Meus TODOs", location: "chat", badge: true },
  ] }]);
  let resolveBadge!: (data: PluginPanelData) => void;
  vi.spyOn(api, "pluginAction").mockReturnValue(new Promise<PluginPanelData>((resolve) => { resolveBadge = resolve; }));
  render(<QueryClientProvider client={new QueryClient()}>
    <PluginChat insert={vi.fn()} />
  </QueryClientProvider>);
  const button = await screen.findByRole("button", { name: "Meus TODOs" });
  expect(within(button).getByText("Meus TODOs").parentElement).toBe(button);
  expect(button.querySelector("svg:only-child")).toBeNull();
  resolveBadge({ fields: {}, text: "", badge: 0 });
  expect(await within(button).findByText("0")).toBeTruthy();
});

test("o painel do chat permite inserir ou confirmar o envio para a conversa atual", async () => {
  setupDaemon();
  const { PluginChat } = await import("./components/PluginSurfaces");
  const insert = vi.fn();
  const submit = vi.fn().mockResolvedValue(undefined);
  vi.spyOn(api, "plugins").mockResolvedValue([{ ...enabled, actions: [
    { id: "chat", label: "Painel pessoal", location: "chat", badge: true },
  ] }]);
  const invoke = vi.spyOn(api, "pluginAction").mockResolvedValue({ fields: {}, text: "", badge: 2,
    blocks: [{ type: "compose", id: "sent", prompt: "Proposta", delegate: true }] });
  render(<QueryClientProvider client={new QueryClient()}>
    <PluginChat task="t1" insert={insert} submit={submit} />
  </QueryClientProvider>);
  fireEvent.click(await screen.findByRole("button", { name: "Painel pessoal" }));
  fireEvent.change(await screen.findByLabelText("Revisar texto"), { target: { value: "Texto final" } });
  expect(submit).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Enviar ao agent atual" }));
  await waitFor(() => expect(submit).toHaveBeenCalledWith("Texto final"));
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("workflow", "chat", "t1", true,
    { id: "sent", values: {} }, { surface: "chat", project_id: undefined }));
  expect(insert).not.toHaveBeenCalled();
});

test("o menu de projeto repassa o alvo aprovado também ao interagir com o painel", async () => {
  setupDaemon();
  vi.mocked(api.projects).mockResolvedValue([{ id: "p1", name: "site", path: "/site", created_at: "2026-11-24T00:00:00Z" }]);
  vi.spyOn(api, "plugins").mockResolvedValue([{ ...enabled, actions: [
    { id: "info", label: "Detalhes do projeto", location: "project" },
    { id: "file", label: "Detalhes do arquivo", location: "file" },
  ] }]);
  const invoke = vi.spyOn(api, "pluginAction").mockResolvedValue({
    text: "Dados do site", fields: {}, blocks: [{ type: "button", id: "refresh", label: "Atualizar dados" }],
  });
  renderApp();
  fireEvent.contextMenu(await screen.findByRole("button", { name: "Projeto site" }));
  const item = await screen.findByRole("menuitem", { name: "workflow · Detalhes do projeto" });
  expect(screen.queryByText(/Detalhes do arquivo/)).toBeNull();
  expect(invoke).not.toHaveBeenCalled();
  fireEvent.click(item);
  const context = { surface: "project", project_id: "p1" };
  expect(runAction("plugin.workflow/info")).toBe(false);
  expect(runAction("plugin.workflow/info", { task: "t1" })).toBe(false);
  await screen.findByText("Dados do site");
  expect(invoke).toHaveBeenCalledWith("workflow", "info", undefined, false, undefined, context);
  fireEvent.click(await screen.findByRole("button", { name: "Atualizar dados" }));
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("workflow", "info", undefined, false,
    { id: "refresh", values: {} }, context));
});

test("revogar um plugin invalida também uma ação já resolvida e remove o atalho", async () => {
  setupDaemon();
  const id = "plugin.workflow/info";
  const plugin: PluginInfo = { ...enabled, actions: [{ id: "info", label: "task.retry", location: "palette" }] };
  vi.spyOn(api, "plugins").mockResolvedValue([plugin]);
  const invoke = vi.spyOn(api, "pluginAction");
  const client = new QueryClient();
  const router = createAppRouter(createMemoryHistory());
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  await waitFor(() => expect(getAction(id)?.label).toBe("workflow · task.retry"));
  const item = resolveAction(id, undefined, "palette")!;
  expect(item.disabled).toBe(false);
  act(() => {
    client.setQueryData(PLUGINS_KEY, [disabled]);
    expect(item.run()).toBe(false);
  });
  await waitFor(() => expect(getAction(id)).toBeUndefined());
  expect(runAction(id)).toBe(false);
  expect(invoke).not.toHaveBeenCalled();
});

const memory: PluginInfo = {
  ...enabled, id: "ai-memory", embedded: true, has_settings: true,
  manifest: { ...workflow, id: "ai-memory", name: "ai-memory", provides: { provider: "ai-memory", label: "ai-memory", capabilities: ["account"] } },
};

test("o oficial testa a conexão com o que está na tela e guarda o campo de projeto para o projeto", async () => {
  setupDaemon();
  vi.spyOn(api, "plugins").mockResolvedValue([memory]);
  vi.spyOn(api, "pluginConfig").mockResolvedValue({
    schema: { fields: [{ key: "transport", label: "Conexão", type: "text" }, { key: "project", label: "Projeto no servidor", type: "text", project_only: true }] },
    values: { transport: "auto" },
  });
  const tested = vi.spyOn(api, "testProvider").mockResolvedValue({ account: null, items: null, note: "Servidor MCP em http://127.0.0.1:49374" });
  const card = within(await within(await openPlugins()).findByRole("listitem", { name: "ai-memory" }));
  fireEvent.click(card.getByRole("button", { name: "Configurações" }));
  fireEvent.click(await card.findByRole("button", { name: "Testar conexão com ai-memory" }));
  expect(await card.findByText(/Servidor MCP em http:\/\/127.0.0.1:49374/)).toBeTruthy();
  expect(tested).toHaveBeenCalledWith("ai-memory", { transport: "auto" });
  expect(card.queryByRole("textbox", { name: "Projeto no servidor" })).toBeNull();
});

test("num oficial, os acessos só tratam dos projetos e das tarefas sem preset", async () => {
  setupDaemon();
  vi.spyOn(api, "plugins").mockResolvedValue([memory]);
  vi.spyOn(api, "pluginExtensions").mockResolvedValue({});
  const save = vi.spyOn(api, "setPluginExtensions").mockImplementation(async (_, value) => value);
  const card = within(await within(await openPlugins()).findByRole("listitem", { name: "ai-memory" }));
  fireEvent.click(card.getByRole("button", { name: "Acessos e extensões" }));
  expect(await card.findAllByRole("switch")).toHaveLength(2);
  expect(card.getAllByRole("textbox")).toHaveLength(1);
  fireEvent.change(card.getByRole("textbox"), { target: { value: '{"p1":{"enabled":true,"config":{"project":"app"}}}' } });
  fireEvent.click(card.getByRole("button", { name: "Revisar alterações" }));
  fireEvent.click(await card.findByRole("button", { name: "Aplicar e reiniciar" }));
  await waitFor(() => expect(save).toHaveBeenCalledWith("ai-memory", {
    projects: { p1: { enabled: true, config: { project: "app" } } }, only_listed_projects: false, tools_without_preset: false,
  }));
});

test("o plugin só recebe o vínculo com o cofre após a revisão", async () => {
  setupDaemon();
  vi.spyOn(api, "vault").mockResolvedValue({
    secrets: [{ name: "jira", defined: true, created_at: null, used_by: [] }], keyring: true, missing: [],
  });
  vi.spyOn(api, "plugins").mockResolvedValue([enabled]);
  vi.spyOn(api, "pluginExtensions").mockResolvedValue({});
  const save = vi.spyOn(api, "setPluginExtensions").mockImplementation(async (_, value) => value);
  const view = within(await openPlugins());
  fireEvent.click(await view.findByRole("button", { name: "Acessos e extensões" }));
  fireEvent.click(await view.findByText("Adicionar credencial do cofre"));
  fireEvent.change(view.getByLabelText("Nome da credencial"), { target: { value: "api" } });
  fireEvent.click(await view.findByRole("combobox", { name: "Segredo do cofre" }));
  fireEvent.click(await screen.findByRole("option", { name: "jira" }));
  fireEvent.click(view.getByText("Adicionar credencial do cofre"));
  fireEvent.click(view.getByText("Revisar alterações"));
  expect(save).not.toHaveBeenCalled();
  fireEvent.click(view.getByText("Aplicar e reiniciar"));
  await waitFor(() => expect(save).toHaveBeenCalledWith("workflow", expect.objectContaining({
    credentials: { api: { from: "vault", name: "jira" } },
  })));
});

const usage = {
  plugin: "workflow", health: "ok", problem: null, limits: [], requests: 0, http_requests: 0, origins: [], failures: [], crashes: 0, paused_until: null,
} satisfies PluginUsage;

test("o cartão diz como o plugin está, por quê e quanto resta do limite", async () => {
  setupDaemon();
  vi.spyOn(api, "plugins").mockResolvedValue([enabled]);
  const limit = { host: "api.exemplo.com", resource: "core", limit: 5000, remaining: 340, reset_at: "2026-12-29T15:20:00Z", seen_at: "2026-12-29T15:00:00Z" };
  const at = new Date(Date.now() - 5 * 60_000).toISOString();
  vi.spyOn(api, "pluginUsage").mockResolvedValue({ keep_days: 30, plugins: [{
    ...usage, health: "attention", problem: { kind: "failing", outcome: "login", host: "api.exemplo.com", at }, limits: [limit],
    requests: 1204, origins: [{ origin: "sync", calls: 855 }, { origin: "app", calls: 349 }],
    failures: [{ outcome: "login", calls: 3 }, { outcome: "network", calls: 1 }], paused_until: "2026-12-29T15:20:00Z",
  }] });
  const view = within(await openPlugins());
  const health = within(await view.findByRole("group", { name: "Estado do plugin" }));
  expect(health.getByText("Atenção")).toBeTruthy();
  expect(health.getByText(/^O login não existe ou foi recusado\. .*\(api\.exemplo\.com, há 5 min/)).toBeTruthy();
  expect(health.getByText(/^Limite da API: restam 340 de 5\.000, renova às/)).toBeTruthy();
  expect(health.getByText("Pedidos nas últimas 24 horas: 1.204 · 71% de sincronização de itens")).toBeTruthy();
  expect(health.getByText("Falhas: login (3), rede (1)")).toBeTruthy();
  expect(health.getByText(/^Consultas automáticas em pausa até \d\d:\d\d\./)).toBeTruthy();
});

test("desligar a medição tira o estado do cartão", async () => {
  setupDaemon();
  vi.spyOn(api, "plugins").mockResolvedValue([enabled]);
  vi.spyOn(api, "pluginUsage").mockResolvedValue({ keep_days: 30, plugins: [usage] });
  const save = vi.spyOn(api, "setPluginUsageDays").mockResolvedValue({ keep_days: 0, plugins: [usage] });
  const view = within(await openPlugins());
  expect(await view.findByText("Funcionando")).toBeTruthy();
  fireEvent.click(view.getByRole("combobox", { name: "Guardar o uso dos plugins por" }));
  fireEvent.click(await screen.findByRole("option", { name: "Desligado" }));
  await waitFor(() => expect(save).toHaveBeenCalledWith(0));
  await waitFor(() => expect(view.queryByRole("group", { name: "Estado do plugin" })).toBeNull());
});

test("recarregar os plugins com o daemon fora do ar diz o motivo e mantém a lista", async () => {
  setupDaemon();
  vi.spyOn(api, "plugins").mockResolvedValue([disabled]);
  const dialog = await openPlugins();
  const list = await within(dialog).findByRole("list", { name: /plugins/i });
  vi.mocked(api.plugins).mockRejectedValue(new Error("daemon fora do ar"));
  fireEvent.click(within(dialog).getByRole("button", { name: "Recarregar plugins" }));
  expect(await within(dialog).findByText("daemon fora do ar")).toBeTruthy();
  expect(list.isConnected).toBe(true);
});
