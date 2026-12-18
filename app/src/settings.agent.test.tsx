import { visibleControl } from "@/test/visible-controls";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { toast } from "@ui-sdk/react/toast";
import { afterEach, expect, test, vi } from "vitest";
import { ApiError, api } from "@/api";
import * as glassWallpaper from "@/lib/glass-wallpaper";
import { loadUserSettings } from "@/lib/user-settings";
import { createAppRouter } from "@/router";
import { systemInfoDefaults, taskCountsDefaults } from "@/test/fixtures";

const agent = createAgent();
const narrationDefaults = {
  base_url: "http://127.0.0.1:8090/v1", model: "spark-x2.6-4b", temperature: 0.1,
  max_tokens: 380, timeout_secs: 15, prompt: "Narre as novidades.", context_minutes: 10, context_tokens: 16000,
};

function renderApp() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory());
  return render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
}

function setupDaemon() {
  vi.spyOn(api, "liveNarrationSettings").mockResolvedValue({ settings: narrationDefaults, defaults: narrationDefaults });
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([
    { id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" },
  ]);
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
    { kind: "codex", label: "Codex", binary: "codex", path: "/bin/codex", available: true },
    { kind: "omp", label: "Oh My Pi", binary: "omp", path: "/bin/omp", available: true },
  ]);
  vi.spyOn(api, "blockedModels").mockResolvedValue({ models: {} });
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

test("a configuração do narrador permite testar um rascunho, salvar e carregar os padrões", async () => {
  setupDaemon();
  const preview = vi.spyOn(api, "testLiveNarrationSettings").mockResolvedValue({ text: "Fala de teste.", elapsed_ms: 840 });
  const save = vi.spyOn(api, "saveLiveNarrationSettings").mockImplementation(async (settings) => ({ settings, defaults: narrationDefaults }));
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  renderApp();

  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  fireEvent.click(await screen.findByRole("tab", { name: "Monitoramento" }));
  const prompt = await screen.findByRole("textbox", { name: "Prompt da narração" }) as HTMLTextAreaElement;
  const temperature = screen.getByRole("spinbutton", { name: "Temperatura" });
  expect(prompt.value).toBe(narrationDefaults.prompt);
  fireEvent.change(prompt, { target: { value: "Dê prioridade a bloqueios." } });
  fireEvent.change(temperature, { target: { value: "0.25" } });
  fireEvent.click(screen.getByRole("button", { name: "Testar narração" }));
  expect(await screen.findByText("Fala de teste.")).toBeTruthy();
  const next = { ...narrationDefaults, prompt: "Dê prioridade a bloqueios.", temperature: 0.25, credential: null };
  expect(preview).toHaveBeenCalledWith(next, "pt-BR");
  expect(save).not.toHaveBeenCalled();

  // Esforço do narrador: Padrão não manda o campo; escolhido, vai em reasoning_effort.
  const narratorPanel = within(screen.getByRole("heading", { name: "Modelo e prompt da narração" }).closest("section")!);
  fireEvent.click(narratorPanel.getByRole("combobox", { name: "Esforço" }));
  fireEvent.click(await screen.findByRole("option", { name: "low" }));
  fireEvent.click(screen.getByRole("button", { name: "Salvar configuração da narração" }));
  expect(await screen.findByText("Configuração da narração salva.")).toBeTruthy();
  expect(save).toHaveBeenCalledWith({ ...next, effort: "low" });
  fireEvent.click(screen.getByRole("button", { name: "Carregar padrões" }));
  expect(prompt.value).toBe(narrationDefaults.prompt);
  expect(save).toHaveBeenCalledTimes(1);
});

test("o narrador usa o OpenCode Go com a chave colada na tela, lista os modelos e volta ao llama-swap local", async () => {
  setupDaemon();
  const save = vi.spyOn(api, "saveLiveNarrationSettings").mockImplementation(async (settings) => ({ settings, defaults: narrationDefaults, key: { host: "opencode.ai" } }));
  const saveKey = vi.spyOn(api, "saveLiveNarrationKey").mockResolvedValue({ host: "opencode.ai" });
  const list = vi.spyOn(api, "liveNarrationModels").mockResolvedValue({ models: [
    { id: "beam-free", name: "Beam Free", structured_output: true },
    { id: "glm-5.3-flash", name: "GLM-5.3-Flash", structured_output: true },
  ] });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  renderApp();

  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  fireEvent.click(await screen.findByRole("tab", { name: "Monitoramento" }));
  const address = await screen.findByRole("textbox", { name: "Endereço da API" }) as HTMLInputElement;
  const model = screen.getByRole("textbox", { name: "ID do modelo" }) as HTMLInputElement;
  const provider = () => screen.getByRole("combobox", { name: "Provedor" });
  expect(provider().textContent).toContain("Local (llama-swap)");
  fireEvent.click(provider());
  fireEvent.click(await screen.findByRole("option", { name: "OpenCode Go (Beam Free)" }));
  expect(address.value).toBe("https://opencode.ai/inference/go/openai/v1");
  expect(model.value).toBe("beam-free");
  expect(screen.getByText(/Nenhuma chave salva/)).toBeTruthy();
  expect((screen.getByRole("button", { name: "Salvar configuração da narração" }) as HTMLButtonElement).disabled).toBe(true);

  fireEvent.change(screen.getByLabelText("Chave"), { target: { value: "sk-segredo" } });
  fireEvent.click(screen.getByRole("button", { name: "Salvar chave" }));
  expect(await screen.findByText("Chave salva para opencode.ai.")).toBeTruthy();
  expect(saveKey).toHaveBeenCalledWith("sk-segredo", "https://opencode.ai/inference/go/openai/v1");
  expect((screen.getByLabelText("Chave") as HTMLInputElement).value).toBe("");

  fireEvent.click(screen.getByRole("button", { name: "Listar modelos" }));
  expect(await screen.findByText("2 modelos encontrados.")).toBeTruthy();
  expect(list).toHaveBeenCalledWith(expect.objectContaining({ base_url: "https://opencode.ai/inference/go/openai/v1", credential: { from: "stored" } }));
  fireEvent.click(screen.getByRole("combobox", { name: "Modelos disponíveis" }));
  fireEvent.click(await screen.findByRole("option", { name: /GLM-5\.3-Flash/ }));
  expect(model.value).toBe("glm-5.3-flash");

  fireEvent.click(screen.getByRole("button", { name: "Salvar configuração da narração" }));
  expect(await screen.findByText("Configuração da narração salva.")).toBeTruthy();
  expect(save).toHaveBeenLastCalledWith({
    ...narrationDefaults,
    base_url: "https://opencode.ai/inference/go/openai/v1",
    model: "glm-5.3-flash",
    credential: { from: "stored" },
  });
  expect(JSON.stringify(save.mock.calls)).not.toContain("sk-segredo");

  // A nova consulta ao reabrir deve devolver o valor que o daemon acabou de salvar.
  vi.mocked(api.liveNarrationSettings).mockResolvedValue(await save.mock.results.at(-1)!.value);
  fireEvent.keyDown(screen.getByRole("dialog", { name: "Configurações" }), { key: "Escape" });
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Configurações" })).toBeNull());
  fireEvent.click(screen.getByRole("button", { name: "Configurações" }));
  fireEvent.click(await screen.findByRole("tab", { name: "Monitoramento" }));
  await waitFor(() => expect(provider().textContent).toContain("OpenCode Go (Beam Free)"));
  const reopened = screen.getByRole("textbox", { name: "Endereço da API" }) as HTMLInputElement;
  fireEvent.change(reopened, { target: { value: "https://openrouter.ai/api/v1" } });
  expect(provider().textContent).toContain("Personalizado");

  fireEvent.click(provider());
  fireEvent.click(await screen.findByRole("option", { name: "Local (llama-swap)" }));
  expect(reopened.value).toBe(narrationDefaults.base_url);
  expect((screen.getByRole("textbox", { name: "ID do modelo" }) as HTMLInputElement).value).toBe(narrationDefaults.model);
  expect(provider().textContent).toContain("Local (llama-swap)");
  expect(screen.queryByLabelText("Chave")).toBeNull();
});

// Uma ação do agent por preferência, cada uma com o app inteiro na tela: um teste por grupo de abas, para
// nenhum juntar ações demais.
const option = (ref: string, label: string) => {
  const controls = agent.snapshot().filter(visibleControl);
  const control = controls.find((entry) => entry.label === ref && entry.items?.some((item) => item.label === label));
  expect(control, `${ref}: ${label}`).toBeDefined();
  return { ref: control!.ref, action: "setValue" as const, args: [label] };
};
const run = async (step: Parameters<typeof agent.act>[0]["steps"][number]) => {
  const result = await agent.act({ steps: [step] });
  expect(result.ok, result.error?.message).toBe(true);
};
const openTab = (name: string) => fireEvent.click(screen.getByRole("tab", { name }));
const check = (ref: string, checked: boolean) => run({ ref, action: "setChecked", args: [checked] });

async function openSettings() {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const app = renderApp();
  await screen.findByRole("button", { name: "Configurações" });
  await run({ ref: "Configurações", action: "press" });
  await screen.findByRole("dialog", { name: "Configurações" });
  return app;
}

const saved = () => JSON.parse(localStorage.getItem("av.settings")!);

test("preferências gerais e da lateral são editáveis pelo agent e gravadas na hora", async () => {
  await openSettings();
  await check("Contagem no título da janela", false);
  await check("Gasto de hoje no cabeçalho", false);
  await check("Mostrar custo da árvore nos cartões", false);
  await check("Contar subtarefas", true);
  await run(option("Falhas na Revisão", "Últimos 7 dias"));
  await check("Subtarefas como cartões no quadro", true);
  await check("Painel da sprint no quadro", true);
  openTab("Lateral");
  await run(option("Densidade da lateral", "Confortável"));
  await run(option("Linhas do título", "Uma linha"));
  await run(option("Datas na lateral", "Ocultas"));
  await check("Mostrar informações Git nos projetos", false);
  await check("Sempre mostrar filtros adicionais", true);
  await run(option("Atividade ao lado dos projetos", "Apenas indicador"));
  await run(option("Sessões locais na lateral", "30 dias"));
  await run(option("Detalhes nas sessões", "Só o estado"));
  await check("Sessões das tarefas do av", true);
  await check("Manter itens aceitos na barra lateral", true);
  await check("Backlog na barra lateral", false);
  expect(saved()).toMatchObject({
    titleCounts: false, showCostToday: false, boardTreeCost: false, countSubtasks: true, reviewFailures: "week", boardSubtasks: true, boardSprint: true,
    sidebarDensity: "comfortable", sidebarTitleLines: "1", sidebarDates: "hidden", sidebarGit: false, sidebarFilters: true,
    activityIndicator: "dot", sessionMaxAge: "30", sessionDetails: "state", showTaskSessions: true,
    sidebarBacklog: false, sidebarBacklogAccepted: true,
  });
});

test("preferências das tarefas são editáveis pelo agent e gravadas na hora", async () => {
  await openSettings();
  openTab("Planejamento");
  await run(option("Item planejado na tela da tarefa", "Feature › tarefa"));
  await run(option("Comentar no item ao encerrar", "Nunca"));
  await check("Nome da tarefa pelo item vinculado", false);
  await check("Feature nos cartões", false);
  await check("Itens planejados na paleta", false);
  await check("Gasto por item planejado", false);
  openTab("Autonomia e permissões");
  await run(option("Tempo máximo padrão", "2 h"));
  openTab("Monitoramento");
  await run(option("Avisar de tarefa parada", "30 min"));
  await run(option("Janela de sessão ativa no Ao vivo", "15 min"));
  await run(option("Narrador Spark", "Texto e voz"));
  await run(option("Intervalo de atualização", "5 s"));
  await run(option("Avisar dos limites do plano", "90%"));
  expect(saved()).toMatchObject({
    commentOnClose: "never", taskItemTitle: false,
    workTrail: "parent", workOnCards: false, workInPalette: false, workInUsage: false,
    taskTimeout: "120", stallMinutes: "30", liveSessionMinutes: "15", limitWarnPercent: "90",
    liveNarrationMode: "voice", liveNarrationInterval: "5",
  });
});

test("preferências da tela da tarefa, de integrações e de atalhos são editáveis pelo agent e gravadas na hora", async () => {
  await openSettings();
  openTab("Editor");
  await run(option("Painel de arquivos ao abrir uma tarefa", "Fechado"));
  await run(option("Editor e conversa", "Empilhados"));
  openTab("Delegação");
  await check("Avisar de pedido repetido no Delegar", false);
  await check("Avisar no Delegar quando as tarefas param com o app", false);
  openTab("Comunicação");
  await run(option("Mensagens pendentes entre agents", "30 dias"));
  await check("Mostrar mensagens inferidas", false);
  openTab("Benchmarks");
  await check("Mostrar benchmarks de modelos nos seletores e em Uso", false);
  openTab("GitHub e Azure DevOps");
  await check("Encurtar os títulos dos work items", false);
  await run({ ref: "Tags que indicam bloqueio", action: "setValue", args: ["parado"] });
  openTab("Atalhos");
  await check("Atalhos de teclado", false);
  expect(saved()).toMatchObject({
    openFiles: false, editorSplit: "vertical", warnDuplicatePrompt: false, embeddedDaemonHint: false,
    commsPendingDays: "30", commsShowInferred: false, showModelBenchmarks: false, keyboardShortcuts: false,
    workItemShortTitles: false, workItemBlockedTags: "parado",
  });
});

test("a aparência vale na hora e, com os padrões de delegação, após reabrir o app", async () => {
  const app = await openSettings();
  openTab("Aparência");
  for (const [ref, label] of [
    ["Modo", "Escuro"],
    ["Tema", "Alto contraste"],
    ["Cor de destaque", "Verde"],
    ["Tamanho da fonte", "Grande"],
    ["Densidade", "Compacta"],
    ["Arredondamento", "Médio"],
    ["Reduzir animações", "Sempre"],
  ]) await run(option(ref!, label!));
  openTab("Tipografia");
  const size = screen.getByRole("spinbutton", { name: "Tamanho da letra no código e no terminal" });
  fireEvent.change(size, { target: { value: "15" } });
  fireEvent.blur(size);
  openTab("Agents e modelos");
  await run(option("Agent padrão", "Oh My Pi"));
  openTab("Autonomia e permissões");
  await run(option("Autonomia padrão", "Somente leitura"));
  const appearance = {
    "data-av-theme": "dark",
    "data-av-preset": "contrast",
    "data-av-accent": "green",
    "data-av-font-size": "lg",
    "data-av-density": "compact",
    "data-av-radius": "md",
    "data-av-code-size": "15",
    "data-av-motion": "always",
  };
  const rootAttributes = () =>
    Object.fromEntries(Object.keys(appearance).map((name) => [name, document.documentElement.getAttribute(name)]));
  expect(rootAttributes()).toEqual(appearance);
  app.unmount();

  renderApp();
  const delegate = await screen.findByRole("button", { name: "Novo trabalho" });
  await waitFor(() => expect(delegate).toHaveProperty("disabled", false));
  expect(rootAttributes()).toEqual(appearance);
  fireEvent.click(delegate);
  fireEvent.click(await screen.findByRole("menuitem", { name: "Delegar tarefa" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Delegar tarefa" }));
  fireEvent.click(dialog.getByRole("button", { name: "Opções" }));
  expect((await dialog.findByRole("radio", { name: /Oh My Pi/ })).getAttribute("aria-checked")).toBe("true");
  expect(dialog.getByRole("radio", { name: "Somente leitura" }).getAttribute("aria-checked")).toBe("true");
  expect(dialog.getByText("/projetos/meu app", { selector: "[data-slot=field-description]" })).toBeTruthy();
});

test("preferências inválidas de repositórios voltam ao padrão", () => {
  expect(loadUserSettings()).toMatchObject({ repoStatusRefreshMinutes: 5 });
  localStorage.setItem("av.settings", JSON.stringify({ repoStatusRefreshMinutes: -1 }));
  expect(loadUserSettings()).toMatchObject({ repoStatusRefreshMinutes: 5 });
});

test("a aba Integrações grava na hora o intervalo de repositórios", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.spyOn(api, "integrationSettings").mockResolvedValue({
    settings: {
      github: { enabled: true, assigned_to_me: true },
      azure_devops: { enabled: false, organization: "", project: "", team: "", backlog: "all", assigned_to_me: false, current_sprint: false },
    },
    clis: [],
  });
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Configurações" }));
  fireEvent.click(dialog.getByRole("tab", { name: "GitHub e Azure DevOps" }));
  for (const step of [
    { ref: "Intervalo de atualização do GitHub", action: "setValue", args: ["15 min"] },
  ] satisfies Parameters<typeof agent.act>[0]["steps"]) {
    {
      const result = await agent.act({ steps: [step] });
      expect(result.ok, result.error?.message).toBe(true);
    }
  }
  expect(loadUserSettings()).toMatchObject({ repoStatusRefreshMinutes: 15 });
});

test("autonomia total como padrão mostra o aviso e restaurar volta só a linha ou a seção", async () => {
  setupDaemon();
  localStorage.setItem("av.agent", '"codex"');
  localStorage.setItem("av.cwd", '"/projeto"');
  localStorage.setItem("av.autonomy", '"full"');
  localStorage.setItem("av.settings", JSON.stringify({ agent: "codex", autonomy: "read_only", taskTimeout: "60", titleCounts: false }));
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Settings" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Settings" }));
  expect(dialog.getByRole("tab", { name: "General" }).getAttribute("aria-selected")).toBe("true");
  fireEvent.click(dialog.getByRole("tab", { name: "Agents and models" }));
  expect(dialog.getByRole("radio", { name: "Codex" }).getAttribute("aria-checked")).toBe("true");
  openTab("Autonomy and permissions");
  // A chave antiga (`av.autonomy`) não vale com as preferências salvas; Total é escolha com aviso.
  expect(dialog.getByRole("radio", { name: "Read only" }).getAttribute("aria-checked")).toBe("true");
  expect(dialog.queryByText("No sandbox or approvals. Use with caution.")).toBeNull();
  fireEvent.click(dialog.getByRole("radio", { name: "Full" }));
  expect(await dialog.findByText("No sandbox or approvals. Use with caution.")).toBeTruthy();
  expect(loadUserSettings().autonomy).toBe("full");
  expect(dialog.queryByRole("textbox", { name: "Default directory" })).toBeNull();
  openTab("Agents and models");
  // Só a linha alterada mostra o restaurar.
  expect(dialog.queryByRole("button", { name: "Restore default: Warn about repeated requests in Delegate" })).toBeNull();
  fireEvent.click(dialog.getByRole("button", { name: "Restore default: Default agent" }));
  expect(dialog.getByRole("radio", { name: "Claude Code" }).getAttribute("aria-checked")).toBe("true");
  expect(loadUserSettings()).toMatchObject({ agent: "claude_code", autonomy: "full", taskTimeout: "60" });
  openTab("Autonomy and permissions");
  // A seção volta inteira, e as outras seções ficam como estavam.
  fireEvent.click(dialog.getByRole("button", { name: "Restore section defaults" }));
  expect(dialog.getByRole("radio", { name: "Can edit" }).getAttribute("aria-checked")).toBe("true");
  expect(loadUserSettings()).toMatchObject({ autonomy: "edit", taskTimeout: "0", titleCounts: false });
  expect((dialog.getByRole("button", { name: "Restore section defaults" }) as HTMLButtonElement).disabled).toBe(true);
});

test("idioma segue o do sistema (inglês no jsdom), muda na hora sem fechar e persiste ao reabrir", async () => {
  setupDaemon();
  expect(loadUserSettings().language).toBe("system");
  localStorage.setItem("av.settings", JSON.stringify({ language: "en" }));
  expect(loadUserSettings().language).toBe("en");
  localStorage.setItem("av.settings", JSON.stringify({ language: "fr" }));
  expect(loadUserSettings().language).toBe("system");
  localStorage.clear();
  const app = renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Settings" }));
  await screen.findByRole("dialog", { name: "Settings" });
  const choice = agent.snapshot().find((entry) => entry.label === "Language")
    ?.items?.find((item) => item.label === "Portuguese (Brazil)");
  expect(choice).toBeDefined();
  {
    const result = await agent.act({ steps: [{ ref: "Language", action: "setValue", args: [choice!.label] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  expect(await screen.findByRole("dialog", { name: "Configurações" })).toBeTruthy();
  expect(document.documentElement.lang).toBe("pt-BR");
  expect(JSON.parse(localStorage.getItem("av.settings")!).language).toBe("pt-BR");
  // O idioma fica fora do "restaurar padrões da seção": voltaria para o inglês sem aviso.
  fireEvent.click(screen.getByRole("button", { name: "Restaurar padrões da seção" }));
  expect(loadUserSettings().language).toBe("pt-BR");
  app.unmount();
  renderApp();
  await screen.findByRole("button", { name: "Configurações" });
  expect(document.documentElement.lang).toBe("pt-BR");
});

test("a aparência vale e é gravada na hora, e continua ao fechar", async () => {
  setupDaemon();
  renderApp();
  const root = document.documentElement;
  const trigger = await screen.findByRole("button", { name: "Settings" });
  expect(root.getAttribute("data-av-preset")).toBe("graphite");
  fireEvent.click(trigger);
  const dialog = within(await screen.findByRole("dialog", { name: "Settings" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Appearance" }));
  fireEvent.click(within(dialog.getByRole("radiogroup", { name: "Theme" })).getByRole("radio", { name: "Indigo" }));
  await waitFor(() => expect(root.getAttribute("data-av-preset")).toBe("indigo"));
  // Temas para telas LCD, com os blocos destacados do fundo da página.
  fireEvent.click(within(dialog.getByRole("radiogroup", { name: "Theme" })).getByRole("radio", { name: "Slate" }));
  await waitFor(() => expect(root.getAttribute("data-av-preset")).toBe("slate"));
  fireEvent.click(within(dialog.getByRole("radiogroup", { name: "Theme" })).getByRole("radio", { name: "Sand" }));
  await waitFor(() => expect(root.getAttribute("data-av-preset")).toBe("sand"));
  fireEvent.click(within(dialog.getByRole("radiogroup", { name: "Theme" })).getByRole("radio", { name: "Dusk" }));
  await waitFor(() => expect(root.getAttribute("data-av-preset")).toBe("dusk"));
  // Temas de vidro: superfícies translúcidas sobre um papel de parede de gradientes.
  for (const [name, id] of [["Glass", "glass"], ["Liquid Glass", "glass3d"], ["Obsidian Glass", "glassobsidian"], ["Aurora Glass", "glassaurora"]]) {
    fireEvent.click(within(dialog.getByRole("radiogroup", { name: "Theme" })).getByRole("radio", { name }));
    await waitFor(() => expect(root.getAttribute("data-av-preset")).toBe(id));
  }
  // Temas criados pelos agents: Oliva (Codex), Orquídea (Oh My Pi) e Argila (Claude).
  for (const [name, id] of [["Olive", "olive"], ["Orchid", "orchid"], ["Clay", "clay"]]) {
    fireEvent.click(within(dialog.getByRole("radiogroup", { name: "Theme" })).getByRole("radio", { name }));
    await waitFor(() => expect(root.getAttribute("data-av-preset")).toBe(id));
  }
  fireEvent.click(within(dialog.getByRole("radiogroup", { name: "Theme" })).getByRole("radio", { name: "Anime" }));
  await waitFor(() => expect(root.getAttribute("data-av-preset")).toBe("anime"));
  // O destaque entra onde o usuário marca, em qualquer combinação; a forma é independente do tema.
  expect(root.getAttribute("data-av-accent-places")).toBe("");
  fireEvent.click(dialog.getByRole("checkbox", { name: "Blocks" }));
  fireEvent.click(dialog.getByRole("checkbox", { name: "Header and sidebar" }));
  await waitFor(() => expect(root.getAttribute("data-av-accent-places")).toBe("chrome blocks"));
  fireEvent.click(dialog.getByRole("checkbox", { name: "Blocks" }));
  await waitFor(() => expect(root.getAttribute("data-av-accent-places")).toBe("chrome"));
  expect(root.getAttribute("data-av-shape")).toBe("theme");
  fireEvent.click(within(dialog.getByRole("radiogroup", { name: "Shape" })).getByRole("radio", { name: "Pixel" }));
  await waitFor(() => expect(root.getAttribute("data-av-shape")).toBe("pixel"));
  expect(loadUserSettings()).toMatchObject({ preset: "anime", accentPlaces: ["chrome"], shape: "pixel" });
  fireEvent.click(dialog.getByRole("button", { name: "Close settings" }));
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Settings" })).toBeNull());
  expect(root.getAttribute("data-av-preset")).toBe("anime");
});

test("o tema Anime é selecionável pelo agent e continua no modo escuro ao reabrir", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", theme: "dark" }));
  const app = renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Configurações" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Aparência" }));

  expect(dialog.getByRole("radio", { name: "Anime" }).getAttribute("aria-checked")).toBe("false");
  {
    const result = await agent.act({ steps: [{ ref: "Tema", action: "setValue", args: ["Anime"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  expect(dialog.getByRole("radio", { name: "Anime" }).getAttribute("aria-checked")).toBe("true");
  expect(loadUserSettings()).toMatchObject({ preset: "anime", theme: "dark" });

  app.unmount();
  renderApp();
  await screen.findByRole("button", { name: "Configurações" });
  expect(document.documentElement.getAttribute("data-av-preset")).toBe("anime");
  expect(document.documentElement.getAttribute("data-av-theme")).toBe("dark");
});

test("interface, texto e código têm fontes próprias, também uma instalada no sistema pelo nome", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const app = renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Configurações" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Aparência" }));
  openTab("Tipografia");
  const root = document.documentElement;


  expect([root.getAttribute("data-av-ui-font"), root.getAttribute("data-av-text-font"), root.getAttribute("data-av-code-font")])
    .toEqual(["geist", "ui", "geist-mono"]);
  await run({ ref: "Fonte do texto", action: "setValue", args: ["Source Serif 4"] });
  await waitFor(() => expect(root.getAttribute("data-av-text-font")).toBe("source-serif"));
  await run({ ref: "Fonte do código", action: "setValue", args: ["JetBrains Mono"] });
  await waitFor(() => expect(root.getAttribute("data-av-code-font")).toBe("jetbrains-mono"));

  // Instalada: o campo do nome aparece; nome inválido avisa e não vale, o válido entra ao sair do campo.
  expect(dialog.queryByRole("textbox", { name: "Fonte instalada para Fonte da interface" })).toBeNull();
  await run({ ref: "Fonte da interface", action: "setValue", args: ["Instalada"] });
  await waitFor(() => expect(root.getAttribute("data-av-ui-font")).toBe("custom"));
  const name = dialog.getByRole("textbox", { name: "Fonte instalada para Fonte da interface" });
  fireEvent.change(name, { target: { value: 'Roboto"; color: red' } });
  expect(dialog.getByText("Use só letras, números, espaço, ponto, hífen e sublinhado.")).toBeTruthy();
  fireEvent.blur(name);
  expect(root.style.getPropertyValue("--av-installed-ui")).toBe("");
  fireEvent.change(name, { target: { value: "  Anthropic Sans " } });
  fireEvent.blur(name);
  await waitFor(() => expect(root.style.getPropertyValue("--av-installed-ui")).toBe('"Anthropic Sans"'));
  expect(loadUserSettings()).toMatchObject({ uiFont: "custom", uiFontName: "Anthropic Sans", textFont: "source-serif", codeFont: "jetbrains-mono" });

  app.unmount();
  localStorage.setItem("av.settings", JSON.stringify({ uiFont: "comic", textFont: "newsreader", codeFontName: "a{b}" }));
  expect(loadUserSettings()).toMatchObject({ uiFont: "geist", textFont: "newsreader", codeFontName: "" });
});

test("as fontes que o app traz podem ser escolhidas para títulos e números, em qualquer tema", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const app = renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Configurações" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Aparência" }));
  openTab("Tipografia");
  const root = document.documentElement;


  // Começa na fonte do tema, e a escolha vale no Grafite, que não tem fonte própria.
  expect(root.getAttribute("data-av-title-font")).toBe("theme");
  expect(root.getAttribute("data-av-figure-font")).toBe("theme");
  await run({ ref: "Fonte dos títulos", action: "setValue", args: ["Overpass"] });
  await waitFor(() => expect(root.getAttribute("data-av-title-font")).toBe("overpass"));
  await run({ ref: "Fonte dos títulos", action: "setValue", args: ["Inter"] });
  expect(loadUserSettings().titleFont).toBe("inter");
  await run({ ref: "Fonte dos títulos", action: "setValue", args: ["Overpass"] });
  await run({ ref: "Fonte dos números", action: "setValue", args: ["7 segmentos"] });
  await waitFor(() => expect(root.getAttribute("data-av-figure-font")).toBe("dseg"));
  expect(loadUserSettings()).toMatchObject({ preset: "graphite", titleFont: "overpass", figureFont: "dseg" });

  // Trocar de tema não desfaz a escolha; "Do tema" volta à fonte que o tema traz.
  openTab("Aparência");
  await run({ ref: "Tema", action: "setValue", args: ["Pixel"] });
  await waitFor(() => expect(root.getAttribute("data-av-preset")).toBe("pixel"));
  expect(root.getAttribute("data-av-title-font")).toBe("overpass");
  openTab("Tipografia");
  await run({ ref: "Fonte dos títulos", action: "setValue", args: ["Do tema"] });
  await waitFor(() => expect(root.getAttribute("data-av-title-font")).toBe("theme"));

  app.unmount();
  localStorage.setItem("av.settings", JSON.stringify({ titleFont: "gótica", figureFont: "dseg" }));
  expect(loadUserSettings()).toMatchObject({ titleFont: "theme", figureFont: "dseg" });
  localStorage.setItem("av.settings", JSON.stringify({ titleFont: "dseg" }));
  expect(loadUserSettings()).toMatchObject({ titleFont: "dseg" });
});

const systemTools = {
  integrations: [
    { provider: "github" as const, binary: "gh", requested: "gh", source: "path" as const, env_var: "AV_GH_BIN", path: "/usr/bin/gh", version: "2.63.0", account: "ana", extension: null, error: null },
    {
      provider: "azure_devops" as const, binary: "az", requested: "az", source: "path" as const, env_var: "AV_AZ_BIN", path: "/usr/bin/az", version: "2.67.0", account: null, extension: null,
      error: "Please run 'az login' to setup account.",
    },
  ],
  editor: { command: "code", path: null, requested: "code", source: "path" as const, env_var: "AV_EDITOR" },
  ai_memory: { requested: "ai-memory", source: "path" as const, env_var: "AV_AI_MEMORY_BIN", path: null },
};
const systemAgents = [
  { kind: "claude_code" as const, label: "Claude Code", binary: "claude", requested: "claude", source: "path" as const, env_var: "AV_CLAUDE_BIN", path: "/bin/claude", available: true },
  { kind: "codex" as const, label: "Codex", binary: "codex", requested: "/opt/sem-codex/codex", source: "env" as const, env_var: "AV_CODEX_BIN", path: null, available: false },
];
const systemHealth = {
  ok: true, version: "0.1.0", uptime_secs: 7200, tasks: { running: 2, queued: 1, processes: 3 },
  subscribers: 2, bus_lagged: 0, db_bytes: 3_000_000, terminals: 1, services: 2, unknown_lines: 0, spent_last_day: 0,
};

/** Abre a aba Sistema; devolve o diálogo e um leitor do valor de uma linha pelo rótulo. */
async function openSystem() {
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const dialog = await screen.findByRole("dialog", { name: "Configurações" });
  fireEvent.click(within(dialog).getByRole("tab", { name: "Sistema" }));
  const value = async (label: string) => {
    const dt = await within(dialog).findByText(label, { selector: "dt" });
    const dd = dt.nextElementSibling as HTMLElement;
    return (dd.querySelector("[data-system-value]") ?? dd).textContent?.replace(/\s/g, " ");
  };
  const group = (name: string) => within(dialog).getByRole("button", { name: new RegExp(`^${name}`) });
  return { dialog, value, group };
}

test("a aba Sistema resume o daemon, aponta os problemas e organiza os valores por assunto", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.spyOn(api, "agents").mockResolvedValue(systemAgents);
  const system = vi.spyOn(api, "system").mockResolvedValue({
    ...systemInfoDefaults,
    limits: {
      max_depth: 2, max_active: 4, max_tree_tasks: 50, max_cost: null, max_running: 3, max_daily_cost: 20, retry_delay_secs: 10,
      prune_days: 60, resume_interrupted: true, github_status_secs: 0,
      live_sessions: 0, live_idle_secs: 600, live_background_secs: 9000, permission_timeout_secs: 1800, bot_runs_per_hour: 10,
    },
    env_set: ["AV_MAX_RUNNING"],
    session_scan_secs: 60,
    session_watch_secs: 3,
    credential_ttl_secs: 0,
    stdio_idle_secs: 600,
    schedules_enabled: true,
    benchmarks: { ttl_hours: 24, tier: "free", key_configured: true, key_source: "env", cached_models: 3, fetched_at: null, stale: false },
    formats: [
      { agent: "claude_code", source: "stream", lines: 120, unknown_lines: 0, unknown_types: [], last_unknown_at: null },
      {
        agent: "omp", source: "session", lines: 4000, unknown_lines: 497,
        unknown_types: [{ name: "model_usage", count: 497 }], last_unknown_at: "2026-11-24T05:10:00Z",
      },
    ],
  });
  const health = vi.spyOn(api, "health").mockResolvedValue({ ...systemHealth, spent_last_day: 5 });
  const tools = vi.spyOn(api, "systemTools").mockResolvedValue(systemTools);
  vi.spyOn(api, "plugins").mockResolvedValue([]);
  const usage = vi.spyOn(api, "resourceUsage").mockResolvedValue({
    daemon: { rss_bytes: 130_000_000, cpu_percent: 0.4 }, services: {}, sampled_at: "2026-11-24T05:10:00Z",
  });
  const version = vi.spyOn(api, "agentVersion")
    .mockResolvedValueOnce({ version: "2.1.0 (Claude Code)" })
    .mockRejectedValue(new Error("travou"));
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const dialog = await screen.findByRole("dialog", { name: "Configurações" });
  // Só consulta o daemon quando a aba abre.
  expect(system).not.toHaveBeenCalled();
  expect(usage).not.toHaveBeenCalled();
  fireEvent.click(within(dialog).getByRole("tab", { name: "Sistema" }));
  const value = async (label: string) => {
    const dt = await within(dialog).findByText(label, { selector: "dt" });
    const dd = dt.nextElementSibling as HTMLElement;
    return (dd.querySelector("[data-system-value]") ?? dd).textContent?.replace(/\s/g, " ");
  };
  const group = (name: string) => within(dialog).getByRole("button", { name: new RegExp(`^${name}`) });

  // Resumo no topo.
  expect((await within(dialog).findAllByRole("status")).some((s) => s.textContent === "conectado")).toBe(true);
  expect(await value("Versão")).toBe("0.1.0");
  expect(await value("No ar há")).toBe("2 h");
  expect(await value("Tarefas ativas")).toBe("2 rodando, 1 na fila3 processos de CLI");
  expect(await value("Memória e CPU")).toBe("130 MB · CPU 0,4%");
  expect(within(dialog).getByText(/^Atualizado às/)).toBeTruthy();

  // "Atenção": a CLI com caminho inválido diz o caminho configurado; o grupo dela abre sozinho.
  const attention = await within(dialog).findByRole("list", { name: /^Atenção/ });
  await waitFor(() => expect(attention.textContent).toContain("Codex: AV_CODEX_BIN aponta para /opt/sem-codex/codex, que não existe"));
  expect(attention.textContent).toContain("az está sem login");
  expect(group("CLIs e ferramentas").getAttribute("aria-expanded")).toBe("true");
  const clis = within(dialog).getByRole("list", { name: "CLIs de agents" });
  expect(clis.textContent).toContain("Configurado em AV_CODEX_BIN:/opt/sem-codex/codex");
  expect(clis.textContent).toContain("/opt/sem-codex/codex não existe; corrija AV_CODEX_BIN e reinicie o daemon");
  expect(clis.textContent).toContain("Nome padrão, procurado no PATH:claude");
  expect(clis.textContent).toContain("Encontrado:/bin/claude");
  await waitFor(() => expect(clis.textContent).toContain("versão 2.1.0 (Claude Code)"));
  expect(version).toHaveBeenCalledWith("claude_code");
  fireEvent.click(within(dialog).getByRole("button", { name: "Verificar o Claude Code novamente" }));
  await waitFor(() => expect(clis.textContent).toContain("não responde a --version: travou"));
  expect(version).toHaveBeenLastCalledWith("claude_code", true);
  // Mesmo sem a CLI, dá para conferir de novo (relê a lista).
  const agents = vi.mocked(api.agents);
  const before = agents.mock.calls.length;
  fireEvent.click(within(dialog).getByRole("button", { name: "Verificar o Codex novamente" }));
  await waitFor(() => expect(agents.mock.calls.length).toBeGreaterThan(before));

  // gh, az, editor e o ai-memory opcional.
  const list = within(dialog).getByRole("list", { name: "Ferramentas das integrações" });
  const items = within(list).getAllByRole("listitem");
  expect(within(items[0]!).getByRole("img", { name: "funcionando" })).toBeTruthy();
  expect(items[0]!.textContent).toContain("logado como ana");
  expect(within(items[1]!).getByRole("img", { name: "precisa de atenção" })).toBeTruthy();
  expect(items[1]!.textContent).toContain("sem a extensão azure-devops");
  expect(within(items[2]!).getByRole("img", { name: "não instalada" })).toBeTruthy();
  expect(within(items[3]!).getByRole("img", { name: "opcional, não instalada" })).toBeTruthy();
  fireEvent.click(within(dialog).getByRole("button", { name: "Verificar de novo" }));
  await waitFor(() => expect(tools).toHaveBeenCalledTimes(2));

  // Os grupos abrem pelo teclado: o gatilho é um botão nativo no Tab (Enter e Espaço o ativam), com
  // aria-expanded e aria-controls. O jsdom não converte a tecla em clique, então a ativação vai direto.
  const orchestration = group("Orquestração, fila e custos");
  expect(orchestration.tagName).toBe("BUTTON");
  expect(orchestration.tabIndex).toBe(0);
  expect(orchestration.getAttribute("aria-expanded")).toBe("false");
  orchestration.focus();
  expect(document.activeElement).toBe(orchestration);
  fireEvent.click(orchestration);
  await waitFor(() => expect(orchestration.getAttribute("aria-expanded")).toBe("true"));
  expect(document.getElementById(orchestration.getAttribute("aria-controls")!)).toBeTruthy();
  expect(await value("Servidor MCP")).toBe("http://127.0.0.1:7317/mcp");
  expect(await value("Tarefas ao mesmo tempo por projeto (fila)")).toBe("3");
  // Cada linha diz a variável e se é o padrão.
  const running = within(dialog).getByText("Tarefas ao mesmo tempo por projeto (fila)", { selector: "dt" }).nextElementSibling!;
  expect(running.textContent).toContain("AV_MAX_RUNNING");
  expect(running.textContent).toContain("definida no ambiente");
  const depth = within(dialog).getByText("Níveis de subtarefas", { selector: "dt" }).nextElementSibling!;
  expect(depth.textContent).toContain("padrão");
  expect(within(depth as HTMLElement).getByRole("link", { name: "Ajuda: Níveis de subtarefas" })).toBeTruthy();
  // Com teto: o gasto, o que resta e o percentual da janela de 24 h.
  expect(await value("Teto de gasto diário")).toBe("US$ 5,00 de US$ 20,00 nas últimas 24 h");
  const daily = within(dialog).getByText("Teto de gasto diário", { selector: "dt" }).nextElementSibling!;
  expect(daily.textContent?.replace(/\s/g, " ")).toContain("restam US$ 15,00 · 25% usado");
  expect(await value("Espera antes de uma tentativa automática")).toBe("10 s × o número da tentativa");

  // Sessão viva desligada: os prazos dela somem; durações saem como duração.
  fireEvent.click(group("Sessões e permissões"));
  expect(await value("Sessões vivas do Claude Code")).toBe("desligada: um processo por turno");
  expect(within(dialog).queryByText("Fechar a sessão viva ociosa depois de", { selector: "dt" })).toBeNull();
  expect(await value("Negar o pedido de permissão sem resposta depois de")).toBe("30 min");
  expect(await value("Indexação das sessões locais")).toBe("a cada 1 min");
  expect(await value("Atualização ao vivo das sessões recentes")).toBe("a cada 3 s");

  // Duração zero: consultar a cada uso, não "a cada 0 s".
  fireEvent.click(group("Conexões e MCP"));
  expect(await value("Credencial de comando guardada por")).toBe("Consultar a cada uso");
  expect(await value("Conexão stdio ociosa fechada depois de")).toBe("10 min");
  fireEvent.click(group("Automações e agendamentos"));
  expect(await value("Cache do estado do GitHub")).toBe("Consultar a cada uso");
  expect(await value("Relógio dos agendamentos")).toBe("a cada 15 s");

  // Benchmarks: a origem da chave, nunca o valor.
  fireEvent.click(group("Diário, narração e benchmarks"));
  const bench = within(dialog).getByText("Benchmarks de modelos (Artificial Analysis)", { selector: "dt" }).nextElementSibling!;
  expect(bench.textContent).toContain("Chave de AV_ARTIFICIAL_ANALYSIS_API_KEY");
  expect(bench.textContent).toContain("nunca buscado");

  // Daemon e armazenamento: PID traduzido e copiar caminhos.
  fireEvent.click(group("Daemon e armazenamento"));
  expect(await value("Processo")).toBe("/usr/bin/av · PID 4242");
  const writeText = vi.fn().mockResolvedValue(undefined);
  vi.stubGlobal("navigator", { ...navigator, clipboard: { writeText } });
  fireEvent.click(within(dialog).getByRole("button", { name: "Copiar Banco de dados" }));
  await waitFor(() => expect(writeText).toHaveBeenCalledWith("/dados/agent-vision.db"));

  // Formato dos logs.
  fireEvent.click(group("Compatibilidade dos logs"));
  const formats = within(dialog).getByRole("list", { name: "Formato dos logs" });
  const rows = within(formats).getAllByRole("listitem");
  expect(rows[1]!.textContent).toContain("Sessões locais · 497 desconhecidas de 4.000 linhas");
  expect(rows[1]!.textContent).toContain("model_usage ×497");

  // O que quase não muda é lido na abertura; só a saúde fica no intervalo.
  expect(system).toHaveBeenCalledTimes(1);
  expect(health.mock.calls.length).toBeGreaterThanOrEqual(1);
});

test("a aba Sistema separa daemon fora, acesso negado e /system com erro com o /health de pé", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const system = vi.spyOn(api, "system").mockRejectedValue(new ApiError("falhou", 500, "internal"));
  vi.spyOn(api, "health").mockResolvedValue(systemHealth);
  vi.spyOn(api, "systemTools").mockResolvedValue(systemTools);
  const { dialog } = await openSystem();
  await waitFor(() => expect(within(dialog).getByText("conectado, com problemas")).toBeTruthy());
  expect(within(dialog).getByText(/O daemon respondeu com erro interno \(500\)/)).toBeTruthy();
  expect(within(dialog).queryByText("daemon indisponível")).toBeNull();

  system.mockRejectedValue(new ApiError("Token inválido", 401, "unauthorized"));
  fireEvent.click(within(dialog).getByRole("button", { name: "Verificar novamente" }));
  await waitFor(() => expect(within(dialog).getByText("acesso negado")).toBeTruthy());

  system.mockRejectedValue(new TypeError("Failed to fetch"));
  vi.mocked(api.health).mockRejectedValue(new TypeError("Failed to fetch"));
  fireEvent.click(within(dialog).getByRole("button", { name: "Verificar novamente" }));
  await waitFor(() => expect(within(dialog).getByText("daemon indisponível")).toBeTruthy());
  expect(within(dialog).getByText(/O daemon não responde neste endereço/)).toBeTruthy();
});

test("a aba Sistema guarda a última leitura boa e diz que está velha quando o daemon cai", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const system = vi.spyOn(api, "system").mockResolvedValue(systemInfoDefaults);
  const health = vi.spyOn(api, "health").mockResolvedValue(systemHealth);
  vi.spyOn(api, "systemTools").mockResolvedValue(systemTools);
  const { dialog, value } = await openSystem();
  expect(await value("Versão")).toBe("0.1.0");
  system.mockRejectedValue(new TypeError("Failed to fetch"));
  health.mockRejectedValue(new TypeError("Failed to fetch"));
  fireEvent.click(within(dialog).getByRole("button", { name: "Verificar novamente" }));
  await waitFor(() => expect(within(dialog).getByText("daemon indisponível")).toBeTruthy());
  expect(within(dialog).getByText(/mostrando a última leitura boa/)).toBeTruthy();
  expect(await value("Versão")).toBe("0.1.0");
});

test("a aba Sistema mostra o sandbox indisponível e o gasto que não deu para ler, com os grupos abertos", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.spyOn(api, "system").mockResolvedValue({
    ...systemInfoDefaults,
    plugin_sandbox: { available: false, kind: "missing", reason: "o bubblewrap (bwrap) não está instalado" },
    plugins_dir: "/dados/plugins",
  });
  vi.spyOn(api, "health").mockResolvedValue({ ...systemHealth, spent_last_day: null, spent_last_day_error: "no such table: journal" });
  vi.spyOn(api, "systemTools").mockResolvedValue(systemTools);
  vi.spyOn(api, "plugins").mockResolvedValue([
    { id: "a", status: "enabled", runtime: "blocked", runtime_reason: "sandbox" },
    { id: "b", status: "enabled", runtime: "running" },
  ] as never);
  const { dialog, value, group } = await openSystem();
  const attention = await within(dialog).findByRole("list", { name: /^Atenção/ });
  await waitFor(() => expect(attention.textContent).toContain("Sandbox dos plugins indisponível"));
  expect(attention.textContent).toContain("1 plugin bloqueado");
  expect(attention.textContent).toContain("Não deu para ler o gasto das últimas 24 h");
  await waitFor(() => expect(group("Plugins e sandbox").getAttribute("aria-expanded")).toBe("true"));
  expect(await value("Sandbox dos plugins (bubblewrap)")).toBe("bubblewrap não encontrado: os plugins ficam bloqueados");
  const sandbox = within(dialog).getByText("Sandbox dos plugins (bubblewrap)", { selector: "dt" }).nextElementSibling!;
  expect(sandbox.textContent).toContain("reinicie o daemon");
  expect(await value("Plugins")).toBe("ativos: 1 · bloqueados: 1 · com falha: 0 · total: 2");
  // Gasto indisponível não é zero.
  expect(group("Orquestração, fila e custos").getAttribute("aria-expanded")).toBe("true");
  expect(await value("Teto de gasto diário")).toBe("Indisponível: não deu para ler o gasto das últimas 24 h");
  // "Ver" leva à linha e a destaca.
  fireEvent.click(within(attention).getByRole("button", { name: /Ver detalhe: Sandbox dos plugins/ }));
  await waitFor(() => expect(dialog.querySelector('[data-system-field="pluginSandbox"]')?.hasAttribute("data-highlight")).toBe(true));
});

test("a busca da central acha as linhas do Sistema pela variável e abre o grupo certo", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.spyOn(api, "system").mockResolvedValue({ ...systemInfoDefaults, jdk_dirs: [] });
  vi.spyOn(api, "health").mockResolvedValue(systemHealth);
  vi.spyOn(api, "systemTools").mockResolvedValue(systemTools);
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const dialog = await screen.findByRole("dialog", { name: "Configurações" });
  const search = within(dialog).getByRole("searchbox", { name: "Buscar nas configurações" });
  fireEvent.change(search, { target: { value: "AV_JDK_DIRS" } });
  expect(await within(dialog).findByText("AV_JDK_DIRS", { selector: "code > mark, code" })).toBeTruthy();
  fireEvent.change(search, { target: { value: "AV_MAX_RUNNING" } });
  fireEvent.click(await within(dialog).findByRole("button", { name: "Abrir Tarefas ao mesmo tempo por projeto (fila) no Sistema" }));
  await waitFor(() => expect(within(dialog).getByRole("button", { name: /^Orquestração, fila e custos/ }).getAttribute("aria-expanded")).toBe("true"));
  await waitFor(() => expect(dialog.querySelector('[data-system-field="maxRunning"]')?.hasAttribute("data-highlight")).toBe(true));
});

test("copiar o diagnóstico leva só os campos permitidos e esconde a pasta do usuário", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.spyOn(api, "system").mockResolvedValue({ ...systemInfoDefaults, home: "/home/ana", db_path: "/home/ana/.local/share/av.db" });
  vi.spyOn(api, "health").mockResolvedValue(systemHealth);
  vi.spyOn(api, "systemTools").mockResolvedValue(systemTools);
  const writeText = vi.fn().mockResolvedValue(undefined);
  vi.stubGlobal("navigator", { ...navigator, clipboard: { writeText } });
  const { dialog } = await openSystem();
  fireEvent.click(await within(dialog).findByRole("button", { name: "Copiar diagnóstico" }));
  await waitFor(() => expect(writeText).toHaveBeenCalled());
  const report = writeText.mock.calls[0]![0] as string;
  expect(report).toContain("db_path: ~/.local/share/av.db");
  expect(report).not.toContain("/home/ana");
  expect(report).not.toContain("ana\n");
  expect(report).toContain("logged_in=true");
  fireEvent.click(within(dialog).getByRole("switch", { name: "Esconder caminhos pessoais" }));
  fireEvent.click(within(dialog).getByRole("button", { name: "Copiar diagnóstico" }));
  await waitFor(() => expect(writeText).toHaveBeenCalledTimes(2));
  expect(writeText.mock.calls[1]![0]).toContain("db_path: /home/ana/.local/share/av.db");
});

test("a aba Notificações grava quais eventos avisam, onde, o som e testa o aviso com o que está na tela", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", notifications: true }));
  const success = vi.spyOn(toast, "success");
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Configurações" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Notificações" }));

  const box = (name: string) => within(dialog.getByRole("group", { name: "Avisar quando uma tarefa" })).getByRole("checkbox", { name });
  const toggle = (name: string) => dialog.getByRole("switch", { name });
  const subtasks = "Avisar também de subtarefas delegadas por outros agents";
  const jobs = "Avisar quando um job em segundo plano terminar";
  expect(toggle(jobs).getAttribute("aria-checked")).toBe("true");
  const workItems = "Avisar quando um work item mudar";
  expect(toggle(workItems).getAttribute("aria-checked")).toBe("true");
  fireEvent.click(toggle(workItems));
  expect(box("Termina").getAttribute("aria-checked")).toBe("true");
  expect(box("É cancelada").getAttribute("aria-checked")).toBe("false");
  expect(toggle(subtasks).getAttribute("aria-checked")).toBe("false");
  fireEvent.click(box("É cancelada"));
  fireEvent.click(box("Termina"));
  expect(box("Espera você aprovar uma ferramenta").getAttribute("aria-checked")).toBe("true");
  fireEvent.click(box("Espera você aprovar uma ferramenta"));
  fireEvent.click(toggle(subtasks));
  fireEvent.click(toggle(jobs));
  fireEvent.click(toggle("Tocar um som curto"));
  fireEvent.click(within(dialog.getByRole("radiogroup", { name: "Onde avisar" })).getByRole("radio", { name: "Só no app" }));
  {
    const result = await agent.act({ steps: [{ ref: "Resumo do dia como notificação", action: "setValue", args: ["18:00"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }

  fireEvent.click(dialog.getByRole("button", { name: "Testar notificação" }));
  expect(success).toHaveBeenCalledWith("Notificação de teste", expect.anything());
  fireEvent.change(dialog.getByRole("spinbutton", { name: "Avisar quando uma tarefa passar de (US$)" }), { target: { value: "2.5" } });

  expect(JSON.parse(localStorage.getItem("av.settings")!)).toMatchObject({
    notifications: true,
    notifyCompleted: false,
    notifyFailed: true,
    notifyCancelled: true,
    notifyReview: true,
    notifyApproval: false,
    notifySubtasks: true,
    notifyJobs: false,
    notifyWorkItems: false,
    notifyChannel: "app",
    notifySound: true,
    costAlertUsd: 2.5,
    summaryTime: "18:00",
  });

  // A seção esconde os campos dependentes sem perder as escolhas.
  fireEvent.click(toggle("Avisar quando uma tarefa termina"));
  expect(dialog.queryByRole("checkbox", { name: "Termina" })).toBeNull();
  for (const name of [subtasks, jobs, workItems]) expect(dialog.queryByRole("switch", { name })).toBeNull();
  fireEvent.click(toggle("Avisar quando uma tarefa termina"));
  expect(toggle(subtasks).getAttribute("aria-checked")).toBe("true");
});

test("contagem no título da janela segue a preferência", async () => {
  setupDaemon();
  vi.mocked(api.taskCounts).mockResolvedValue({ ...taskCountsDefaults, running: 2 });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", titleCounts: false }));
  const app = renderApp();
  await screen.findByRole("button", { name: "Configurações" });
  await waitFor(() => expect(api.taskCounts).toHaveBeenCalled());
  expect(document.title).toBe("agent-vision");
  app.unmount();

  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  renderApp();
  await waitFor(() => expect(document.title).toBe("(2 ▶) agent-vision"));
});

test("a principal que espera subtarefas conta como em execução no título e no cabeçalho", async () => {
  setupDaemon();
  vi.mocked(api.taskCounts).mockResolvedValue({ ...taskCountsDefaults, queued: 5, waiting: 2, blocked: 1, completed: 3, review: 1, failed: 4 });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  renderApp();
  await waitFor(() => expect(document.title).toBe("(3 ▶) agent-vision"));
  fireEvent.click(await screen.findByRole("button", { name: /Atividade · 3 itens rodando/ }));
  const summary = within(await screen.findByRole("dialog", { name: "Atividade" }));
  expect(summary.getByTitle("2 aguardando subtarefas · 1 com entrega retida").textContent).toContain("3");
  expect(summary.getByRole("link", { name: "Concluídas 3" })).toBeTruthy();
  expect(summary.getByRole("link", { name: "Aguardando revisão 1" })).toBeTruthy();
  expect(summary.getByRole("link", { name: "Falhas 4" })).toBeTruthy();
  expect(screen.queryByRole("region", { name: "Resumo" })).toBeNull();
  expect(vi.mocked(api.taskCounts).mock.calls.every(([filter]) => filter?.roots)).toBe(true);
});

test("efeitos do terminal: liga vários, muda a ordem e o personalizado mostra o código", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Configurações" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Terminal" }));
  const effects = within(dialog.getByRole("group", { name: "Efeitos do terminal" }));
  expect(dialog.queryByRole("textbox", { name: "Código do shader (GLSL)" })).toBeNull();
  fireEvent.click(effects.getByRole("checkbox", { name: "CRT" }));
  fireEvent.click(effects.getByRole("checkbox", { name: "Brilho" }));
  // CRT foi ligado primeiro; subir o Brilho põe ele antes na cadeia.
  expect((effects.getByRole("button", { name: "Subir CRT" }) as HTMLButtonElement).disabled).toBe(true);
  fireEvent.click(effects.getByRole("button", { name: "Subir Brilho" }));
  fireEvent.click(effects.getByRole("checkbox", { name: "Personalizado" }));
  const code = await dialog.findByRole("textbox", { name: "Código do shader (GLSL)" });
  fireEvent.click(dialog.getByRole("button", { name: "Começar pelo exemplo CRT" }));
  expect((code as HTMLTextAreaElement).value).toContain("void mainImage");
  fireEvent.change(code, { target: { value: "void mainImage(out vec4 c, in vec2 f) { c = texture(iChannel0, f / iResolution.xy); }" } });
  fireEvent.click(dialog.getByRole("switch", { name: "Terminal ocupa a área inteira" }));
  await waitFor(() => expect(loadUserSettings().terminalEffects).toEqual(["glow", "crt", "custom"]));
  expect(loadUserSettings().terminalFullBleed).toBe(true);
  expect(loadUserSettings().terminalShaderCode).toContain("iChannel0");
});

test("efeitos do terminal: o formato antigo vira lista e código grande demais volta ao padrão", () => {
  localStorage.setItem("av.settings", JSON.stringify({ terminalShader: "crt", terminalShaderCode: "x".repeat(20_001) }));
  expect(loadUserSettings().terminalEffects).toEqual(["crt"]);
  expect(loadUserSettings().terminalShaderCode).toBe("");
  localStorage.setItem("av.settings", JSON.stringify({ terminalShader: "none", terminalFullBleed: "sim" }));
  expect(loadUserSettings().terminalEffects).toEqual([]);
  expect(loadUserSettings().terminalFullBleed).toBe(false);
});

test("logs dos serviços: colorir (ligado por padrão) e compacto (desligado) na aba Serviços", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  expect(loadUserSettings()).toMatchObject({ serviceLogColors: true, serviceLogCompact: false });
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Configurações" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Serviços" }));
  fireEvent.click(dialog.getByRole("switch", { name: "Colorir os logs dos serviços" }));
  fireEvent.click(dialog.getByRole("switch", { name: "Logs dos serviços compactos" }));
  await waitFor(() => expect(loadUserSettings()).toMatchObject({ serviceLogColors: false, serviceLogCompact: true }));
});

test("consumo dos serviços: ligado por padrão, desligado na aba Serviços e validado na leitura", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  expect(loadUserSettings().serviceUsage).toBe(true);
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Configurações" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Serviços" }));
  fireEvent.click(dialog.getByRole("switch", { name: "Mostrar o consumo dos serviços" }));
  await waitFor(() => expect(loadUserSettings().serviceUsage).toBe(false));
  localStorage.setItem("av.settings", JSON.stringify({ serviceUsage: "não" }));
  expect(loadUserSettings().serviceUsage).toBe(true);
});

test("custo mostrado: equivalente em API por padrão, só gasto pela aba Uso e custos e validado na leitura", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  expect(loadUserSettings().costDisplay).toBe("equivalent");
  renderApp();
  await screen.findByRole("button", { name: "Configurações" });
  {
    const result = await agent.act({ steps: [{ ref: "Configurações", action: "press" }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  await screen.findByRole("dialog", { name: "Configurações" });
  openTab("Uso e custos");
  {
    const result = await agent.act({ steps: [{ ref: "Custo mostrado", action: "setValue", args: ["Só o gasto real"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  await waitFor(() => expect(loadUserSettings().costDisplay).toBe("spent"));
  localStorage.setItem("av.settings", JSON.stringify({ costDisplay: "tudo" }));
  expect(loadUserSettings().costDisplay).toBe("equivalent");
});

test("projeção do uso: mês corrente e sem orçamento por padrão, mudam na aba Uso e custos e são validados na leitura", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  expect(loadUserSettings()).toMatchObject({ forecastPeriod: "month", forecastBudgetUsd: null });
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Configurações" }));
  openTab("Uso e custos");
  {
    const result = await agent.act({ steps: [{ ref: "Projeção do uso", action: "setValue", args: ["Próximos 30 dias"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  await waitFor(() => expect(loadUserSettings().forecastPeriod).toBe("next30"));
  const budget = dialog.getByRole("spinbutton", { name: "Orçamento do período (US$)" }) as HTMLInputElement;
  fireEvent.change(budget, { target: { value: "250" } });
  await waitFor(() => expect(loadUserSettings().forecastBudgetUsd).toBe(250));
  // Digitar "0.5" passa por "0", que desliga o orçamento sem apagar o que está no campo.
  fireEvent.change(budget, { target: { value: "0" } });
  await waitFor(() => expect(loadUserSettings().forecastBudgetUsd).toBeNull());
  expect(budget.value).toBe("0");
  fireEvent.change(budget, { target: { value: "0.5" } });
  await waitFor(() => expect(loadUserSettings().forecastBudgetUsd).toBe(0.5));
  localStorage.setItem("av.settings", JSON.stringify({ forecastPeriod: "ano", forecastBudgetUsd: -5 }));
  expect(loadUserSettings()).toMatchObject({ forecastPeriod: "month", forecastBudgetUsd: null });
});

test("entrada do texto: suave e com cursor por padrão, muda na aba Aparência, vai para a raiz e é validada na leitura", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  expect(loadUserSettings()).toMatchObject({ textAnimation: "fade", textCaret: true });
  renderApp();
  await screen.findByRole("button", { name: "Configurações" });
  expect(document.documentElement.getAttribute("data-av-text-motion")).toBe("fade");
  {
    const result = await agent.act({ steps: [{ ref: "Configurações", action: "press" }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  const dialog = within(await screen.findByRole("dialog", { name: "Configurações" }));
  {
    const result = await agent.act({ steps: [{ ref: "Entrada do texto", action: "setValue", args: ["Desfoque"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  fireEvent.click(dialog.getByRole("switch", { name: "Cursor ao escrever" }));
  await waitFor(() => expect(loadUserSettings()).toMatchObject({ textAnimation: "blur", textCaret: false }));
  expect(document.documentElement.getAttribute("data-av-text-motion")).toBe("blur");
  localStorage.setItem("av.settings", JSON.stringify({ textAnimation: "digitando", textCaret: "sim" }));
  expect(loadUserSettings()).toMatchObject({ textAnimation: "fade", textCaret: true });
});

test("ferramentas na conversa: blocos fechados por padrão, abertos pela aba Conversa e validados na leitura", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  expect(loadUserSettings().toolGroups).toBe("collapsed");
  renderApp();
  await screen.findByRole("button", { name: "Configurações" });
  {
    const result = await agent.act({ steps: [{ ref: "Configurações", action: "press" }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  await screen.findByRole("dialog", { name: "Configurações" });
  openTab("Conversa");
  {
    const result = await agent.act({ steps: [{ ref: "Ferramentas na conversa", action: "setValue", args: ["Abertas"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  await waitFor(() => expect(loadUserSettings().toolGroups).toBe("expanded"));
  localStorage.setItem("av.settings", JSON.stringify({ toolGroups: "sim" }));
  expect(loadUserSettings().toolGroups).toBe("collapsed");
});

test("imagens das ferramentas: na conversa por padrão, dentro da ferramenta pela aba Conversa e validadas na leitura", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  expect(loadUserSettings().toolImages).toBe("inline");
  renderApp();
  await screen.findByRole("button", { name: "Configurações" });
  {
    const result = await agent.act({ steps: [{ ref: "Configurações", action: "press" }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  await screen.findByRole("dialog", { name: "Configurações" });
  openTab("Conversa");
  {
    const result = await agent.act({ steps: [{ ref: "Imagens das ferramentas", action: "setValue", args: ["Dentro da ferramenta"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  await waitFor(() => expect(loadUserSettings().toolImages).toBe("inside"));
  localStorage.setItem("av.settings", JSON.stringify({ toolImages: "sim" }));
  expect(loadUserSettings().toolImages).toBe("inline");
});

test("edições do agent: na conversa por padrão, dentro da ferramenta pela aba Conversa e validadas na leitura", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  expect(loadUserSettings().toolDiffs).toBe("inline");
  renderApp();
  await screen.findByRole("button", { name: "Configurações" });
  {
    const result = await agent.act({ steps: [{ ref: "Configurações", action: "press" }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  await screen.findByRole("dialog", { name: "Configurações" });
  openTab("Conversa");
  {
    const result = await agent.act({ steps: [{ ref: "Edições do agent", action: "setValue", args: ["Dentro da ferramenta"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  await waitFor(() => expect(loadUserSettings().toolDiffs).toBe("inside"));
  localStorage.setItem("av.settings", JSON.stringify({ toolDiffs: "sim" }));
  expect(loadUserSettings().toolDiffs).toBe("inline");
});

test("detalhe da conversa: Pensamento por padrão, trocado na aba Conversa e validado na leitura", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  expect(loadUserSettings().transcriptLevel).toBe("thinking");
  renderApp();
  await screen.findByRole("button", { name: "Configurações" });
  {
    const result = await agent.act({ steps: [{ ref: "Configurações", action: "press" }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  await screen.findByRole("dialog", { name: "Configurações" });
  openTab("Conversa");
  {
    const result = await agent.act({ steps: [{ ref: "Detalhe da conversa", action: "setValue", args: ["Detalhado"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  await waitFor(() => expect(loadUserSettings().transcriptLevel).toBe("detailed"));
  localStorage.setItem("av.settings", JSON.stringify({ transcriptLevel: "tudo" }));
  expect(loadUserSettings().transcriptLevel).toBe("thinking");
});

test("preset que executa features: Tech lead por padrão, escolhido entre os presets na aba Planejamento e validado na leitura", async () => {
  setupDaemon();
  const preset = (id: string, name: string) => ({
    id, name, description: "", agent: "claude_code" as const, model: null, effort: null, autonomy: "edit" as const,
    isolated: false, instructions: "", delegates_to: [], max_cost_usd: null, code_index: false, ai_memory: false,
    mcp_servers: [], plugin_tools: [], connections: [], skills: [], created_at: "2026-11-24T00:00:00Z", updated_at: "2026-11-24T00:00:00Z",
  });
  vi.spyOn(api, "presets").mockResolvedValue([{ ...preset("lead", "Tech lead"), builtin: "tech_lead" }, preset("0b7e2a4c-5d1f-4c8e-9a30-6f2d8e1b7c55", "Coordenador")]);
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  expect(loadUserSettings().coordinatorPreset).toBe("builtin:tech_lead");
  renderApp();
  await screen.findByRole("button", { name: "Configurações" });
  {
    const result = await agent.act({ steps: [{ ref: "Configurações", action: "press" }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  await screen.findByRole("dialog", { name: "Configurações" });
  openTab("Planejamento");
  {
    const result = await agent.act({ steps: [{ ref: "Preset que executa features", action: "setValue", args: ["0b7e2a4c-5d1f-4c8e-9a30-6f2d8e1b7c55"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  await waitFor(() => expect(loadUserSettings().coordinatorPreset).toBe("0b7e2a4c-5d1f-4c8e-9a30-6f2d8e1b7c55"));
  localStorage.setItem("av.settings", JSON.stringify({ coordinatorPreset: "Tech lead" }));
  expect(loadUserSettings().coordinatorPreset).toBe("builtin:tech_lead");
});

test("logs dos serviços: valor inválido guardado volta ao padrão", () => {
  localStorage.setItem("av.settings", JSON.stringify({ serviceLogColors: "sim", serviceLogCompact: 1 }));
  expect(loadUserSettings()).toMatchObject({ serviceLogColors: true, serviceLogCompact: false });
});

test("a busca acha configurações de qualquer seção, sem acento, e edita ali mesmo", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Configurações" }));
  const search = dialog.getByRole("searchbox", { name: "Buscar nas configurações" });

  fireEvent.change(search, { target: { value: "notificacoes" } });
  const results = within(dialog.getByRole("region", { name: "Resultados da busca" }));
  expect(results.getByRole("heading", { name: "Notificações" })).toBeTruthy();
  fireEvent.click(results.getByRole("switch", { name: "Tocar um som curto" }));
  expect(loadUserSettings().notifySound).toBe(true);

  // Um painel do daemon aparece como atalho para a seção.
  fireEvent.change(search, { target: { value: "webhook" } });
  fireEvent.click(dialog.getByRole("button", { name: "Abrir Webhooks" }));
  await waitFor(() => expect(document.querySelector('[data-setting="webhook"][data-highlight]')).toBeTruthy());
  expect(dialog.getByRole("tab", { name: "Webhooks" }).getAttribute("aria-selected")).toBe("true");
  expect((search as HTMLInputElement).value).toBe("");

  fireEvent.change(search, { target: { value: "nada disso existe" } });
  expect(dialog.getByText("Nenhuma configuração encontrada para “nada disso existe”.")).toBeTruthy();
});

test("o modelo de resumo do diário troca da CLI para o OpenCode Go com a chave salva à parte", async () => {
  setupDaemon();
  const defaults = { provider: { kind: "cli" as const, agent: "claude_code" as const, model: null }, max_tokens: 12000, timeout_secs: 900, budget_tokens: 72000 };
  const info = { kind: "cli" as const, name: "cli:claude_code", model: null, external: false };
  let key: { host: string } | null = null;
  vi.spyOn(api, "summarySettings").mockImplementation(async () => ({ settings: defaults, defaults, key, provider: info }));
  const saveKey = vi.spyOn(api, "saveSummaryKey").mockImplementation(async () => (key = { host: "opencode.ai" }));
  const save = vi.spyOn(api, "saveSummarySettings").mockImplementation(async (settings) => ({
    settings, defaults, key: { host: "opencode.ai" }, provider: { kind: "openai", name: "opencode.ai", model: "glm-5.3", external: true },
  }));
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  renderApp();

  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  fireEvent.click(await screen.findByRole("tab", { name: "Diário e resumos" }));
  const panel = within((await screen.findByRole("heading", { name: "Modelo de resumo" })).closest("section")!);
  expect(panel.getByText(/Roda a CLI com o login que você já tem/)).toBeTruthy();
  fireEvent.click(panel.getByRole("radio", { name: "API compatível com OpenAI" }));
  fireEvent.click(panel.getByRole("button", { name: "OpenCode Go" }));
  expect((panel.getByRole("textbox", { name: "Endereço da API" }) as HTMLInputElement).value).toBe("https://opencode.ai/inference/go/openai/v1");
  fireEvent.change(panel.getByRole("textbox", { name: "Modelo" }), { target: { value: "glm-5.3" } });
  // Sem chave salva para o host, não dá para salvar.
  expect((panel.getByRole("button", { name: "Salvar modelo de resumo" }) as HTMLButtonElement).disabled).toBe(true);

  fireEvent.change(panel.getByLabelText("Cole a chave"), { target: { value: "sk-resumo" } });
  fireEvent.click(panel.getByRole("button", { name: "Salvar chave" }));
  expect((await panel.findByRole("status")).textContent).toBe("Chave salva para opencode.ai.");
  expect(saveKey).toHaveBeenCalledWith("sk-resumo", "https://opencode.ai/inference/go/openai/v1");
  const submit = panel.getByRole("button", { name: "Salvar modelo de resumo" }) as HTMLButtonElement;
  await waitFor(() => expect(submit.disabled).toBe(false));
  // Esforço da API compatível com OpenAI: vai em reasoning_effort.
  const effort = panel.getByRole("combobox", { name: "Esforço" });
  expect(effort.textContent).toContain("Padrão");
  fireEvent.click(effort);
  fireEvent.click(await screen.findByRole("option", { name: "high" }));
  fireEvent.click(submit);
  await waitFor(() => expect(save).toHaveBeenCalledWith({
    provider: { kind: "openai", base_url: "https://opencode.ai/inference/go/openai/v1", model: "glm-5.3", credential: { from: "stored" } },
    max_tokens: 12000, timeout_secs: 900, budget_tokens: 72000, effort: "high",
  }));
  expect(JSON.stringify(save.mock.calls)).not.toContain("sk-resumo");
});

test("o modelo de resumo usa a chave do OpenCode Go já salva no narrador", async () => {
  setupDaemon();
  const defaults = { provider: { kind: "cli" as const, agent: "claude_code" as const, model: null }, max_tokens: 12000, timeout_secs: 900, budget_tokens: 72000 };
  vi.spyOn(api, "summarySettings").mockResolvedValue({
    settings: defaults, defaults, key: null, narrator_key: { host: "opencode.ai" },
    provider: { kind: "cli", name: "cli:claude_code", model: null, external: false },
  });
  const saveKey = vi.spyOn(api, "saveSummaryKey");
  const save = vi.spyOn(api, "saveSummarySettings").mockImplementation(async (settings) => ({
    settings, defaults, key: null, narrator_key: { host: "opencode.ai" }, provider: { kind: "openai", name: "opencode.ai", model: "glm-5.3", external: true },
  }));
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  renderApp();

  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  fireEvent.click(await screen.findByRole("tab", { name: "Diário e resumos" }));
  const panel = within((await screen.findByRole("heading", { name: "Modelo de resumo" })).closest("section")!);
  fireEvent.click(panel.getByRole("radio", { name: "API compatível com OpenAI" }));
  fireEvent.click(panel.getByRole("button", { name: "OpenCode Go" }));
  fireEvent.change(panel.getByRole("textbox", { name: "Modelo" }), { target: { value: "glm-5.3" } });
  expect(panel.getByText("Usando a chave do narrador para opencode.ai. Salve outra aqui só para usar uma chave diferente.")).toBeTruthy();
  fireEvent.click(panel.getByRole("button", { name: "Salvar modelo de resumo" }));
  await waitFor(() => expect(save).toHaveBeenCalledWith(expect.objectContaining({
    provider: { kind: "openai", base_url: "https://opencode.ai/inference/go/openai/v1", model: "glm-5.3", credential: { from: "stored" } },
  })));
  expect(saveKey).not.toHaveBeenCalled();
});

test("isolar em worktree é preferência do Delegar, e valor inválido volta ao padrão", async () => {
  setupDaemon();
  expect(loadUserSettings().delegateIsolated).toBe(false);
  localStorage.setItem("av.settings", JSON.stringify({ delegateIsolated: "sim" }));
  expect(loadUserSettings().delegateIsolated).toBe(false);
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Configurações" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Autonomia e permissões" }));
  const result = await agent.act({ steps: [{ ref: "Isolar as tarefas numa worktree", action: "setChecked", args: [true] }] });
  expect(result.ok, result.error?.message).toBe(true);
  expect(loadUserSettings().delegateIsolated).toBe(true);
});

test("modo e Opções do Delegar são preferências, e valor inválido volta ao padrão", async () => {
  setupDaemon();
  expect(loadUserSettings()).toMatchObject({ delegateMode: "none", delegateOptionsOpen: false });
  localStorage.setItem("av.settings", JSON.stringify({ delegateMode: "outro", delegateOptionsOpen: "sim" }));
  expect(loadUserSettings()).toMatchObject({ delegateMode: "none", delegateOptionsOpen: false });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Configurações" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Delegação" }));
  const result = await agent.act({ steps: [
    { ref: "Modo padrão do Delegar", action: "setValue", args: ["Com revisão"] },
    { ref: "Abrir o Delegar com as Opções expandidas", action: "setChecked", args: [true] },
  ] });
  expect(result.ok, result.error?.message).toBe(true);
  expect(loadUserSettings()).toMatchObject({ delegateMode: "review", delegateOptionsOpen: true });
});

test("a conta com que o Delegar começa é preferência da aba Contas, e o Delegar já abre com ela", async () => {
  setupDaemon();
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true,
      accounts: [{ name: "claude" }, { name: "claude-work", label: "Trabalho" }] },
  ]);
  vi.spyOn(api, "claudeAccounts").mockResolvedValue({ automatic: true, accounts: [] });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  expect(loadUserSettings().claudeAccount).toBe("");
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Configurações" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Contas" }));
  await dialog.findByText("Conta com que o Delegar começa");
  {
    const result = await agent.act({ steps: [{ ref: "Conta com que o Delegar começa", action: "setValue", args: ["Trabalho"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  expect(loadUserSettings().claudeAccount).toBe("claude-work");
  localStorage.setItem("av.settings", JSON.stringify({ claudeAccount: 3 }));
  expect(loadUserSettings().claudeAccount).toBe("");
});

test("a aba Notificações mostra a permissão do sistema e pede só por clique", async () => {
  setupDaemon();
  const request = vi.fn(async () => "denied" as const);
  class Fake {
    static permission: NotificationPermission = "default";
    static requestPermission = request;
  }
  vi.stubGlobal("Notification", Fake);
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Configurações" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Notificações" }));
  expect(await dialog.findByText("Ainda não pedida")).toBeTruthy();
  expect(request).not.toHaveBeenCalled();
  fireEvent.click(dialog.getByRole("button", { name: "Pedir permissão" }));
  expect(await dialog.findByText("Negada")).toBeTruthy();
  expect(dialog.getByText(/A permissão foi negada/)).toBeTruthy();
});

test("rostos dos agents: ligados por padrão, o anel depende deles, o rosto de cada CLI é escolhido e validado na leitura", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  expect(loadUserSettings()).toMatchObject({ agentFaces: true, faceStatusRing: false, cliFaces: {} });
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Configurações" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Aparência" }));

  expect(await dialog.findByRole("heading", { name: "Rostos dos agents" })).toBeTruthy();
  expect(loadUserSettings().cliIdentity).toBe("beside");
  await run(option("Identificação da CLI", "Sobreposto ao avatar"));
  expect(loadUserSettings().cliIdentity).toBe("overlay");
  await run(option("Identificação da CLI", "Oculto"));
  expect(loadUserSettings().cliIdentity).toBe("hidden");
  fireEvent.click(dialog.getByRole("switch", { name: "Estado no rosto" }));
  await waitFor(() => expect(loadUserSettings().faceStatusRing).toBe(true));

  for (const logo of ["claude", "codex", "omp"]) {
    expect(dialog.getByText("Rostos das CLIs").closest("fieldset")?.querySelector(`[data-logo="logo-${logo}"]`)).toBeTruthy();
  }
  // O rosto do Codex: escolher uma arte grava só ele.
  const codex = dialog.getByText("Codex", { selector: "span" }).parentElement!;
  fireEvent.click(within(codex).getByRole("button", { name: "Trocar o avatar" }));
  fireEvent.click(await screen.findByRole("radio", { name: "Google Antigravity" }));
  await waitFor(() => expect(loadUserSettings().cliFaces).toEqual({ codex: { kind: "art", id: "logo-agy" } }));
  expect(codex.querySelector('[data-logo="logo-agy"]')).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Usar o padrão" }));
  await waitFor(() => expect(loadUserSettings().cliFaces).toEqual({}));
  expect(codex.querySelector('[data-logo="logo-codex"]')).toBeTruthy();
  fireEvent.click(await screen.findByRole("radio", { name: "Gato" }));
  await waitFor(() => expect(loadUserSettings().cliFaces).toEqual({ codex: { kind: "art", id: "cat" } }));

  fireEvent.click(dialog.getByRole("switch", { name: "Mostrar os rostos dos agents" }));
  await waitFor(() => expect(loadUserSettings().agentFaces).toBe(false));
  expect(dialog.queryByRole("switch", { name: "Estado no rosto" })).toBeNull();
  expect(dialog.queryByText("Rostos das CLIs")).toBeNull();

  localStorage.setItem("av.settings", JSON.stringify({
    agentFaces: "sim",
    cliIdentity: "invalid", cliFaces: { codex: { kind: "art", id: "cat" }, omp: { kind: "icon", icon: "bot" }, gemini: { kind: "art", id: "owl" }, claude_code: "fox" },
  }));
  expect(loadUserSettings()).toMatchObject({ agentFaces: true, cliIdentity: "beside", cliFaces: { codex: { kind: "art", id: "cat" } } });
});

test("bloquear um modelo grava no daemon e desbloquear todos limpa a CLI", async () => {
  setupDaemon();
  vi.spyOn(api, "models").mockResolvedValue([
    { id: "claude-opus-5-5", name: "Opus 5.5", description: null, provider: null, default: true, efforts: [], default_effort: null },
    { id: "claude-haiku-5-5", name: "Haiku 5.5", description: null, provider: null, default: false, efforts: [], default_effort: null },
  ]);
  const save = vi.spyOn(api, "setBlockedModels").mockImplementation(async (blocked) => blocked);
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  fireEvent.click(await screen.findByRole("tab", { name: "Agents e modelos" }));
  const panel = await screen.findByRole("region", { name: "Modelos bloqueados" });
  fireEvent.click(within(panel).getByRole("button", { name: /Claude Code/ }));
  fireEvent.click(await within(panel).findByRole("checkbox", { name: "Haiku 5.5" }));
  await waitFor(() => expect(save).toHaveBeenCalledWith({ models: { claude_code: ["claude-haiku-5-5"] } }));
  expect(await within(panel).findByText("1 bloqueado")).toBeTruthy();
  fireEvent.click(within(panel).getByRole("button", { name: "Desbloquear claude-haiku-5-5" }));
  await waitFor(() => expect(save).toHaveBeenLastCalledWith({ models: {} }));
  fireEvent.click(within(panel).getByRole("checkbox", { name: "Opus 5.5" }));
  fireEvent.click(await within(panel).findByRole("button", { name: "Desbloquear todos" }));
  await waitFor(() => expect(save).toHaveBeenLastCalledWith({ models: {} }));
});

test("o painel de detalhes guarda o layout, a ordem, a largura e as preferências de aparência", async () => {
  await openSettings();
  openTab("Painel de detalhes");
  await run({ ref: "Desenvolvimento", action: "press" });
  expect(loadUserSettings().detailLayout.hidden).toEqual(["tree", "tools"]);
  await run({ ref: "Mover Ambiente para baixo", action: "press" });
  expect(loadUserSettings().detailLayout.order[0]).toBe("usage");
  await check("Mostrar serviços parados", false);
  expect(loadUserSettings().detailStopped).toBe(false);
  const width = screen.getByRole("spinbutton", { name: "Largura do painel (px)" });
  fireEvent.change(width, { target: { value: "419" } });
  fireEvent.blur(width);
  expect(loadUserSettings().detailWidth).toBe(419);
});

test("os temas de vidro compartilham ajustes locais de fundo, transparência, desfoque, reflexos e sombras", async () => {
  await openSettings();
  openTab("Aparência");
  const dialog = within(screen.getByRole("dialog", { name: "Configurações" }));
  const themes = within(dialog.getByRole("radiogroup", { name: "Tema" }));
  fireEvent.click(themes.getByRole("radio", { name: "Vidro" }));
  await run(option("Desfoque do vidro", "Suave"));
  await run(option("Transparência do vidro", "Intenso"));
  await run(option("Reflexos do vidro", "Desligado"));
  await run(option("Sombras do vidro", "Suave"));
  const background = within(dialog.getByRole("radiogroup", { name: "Fundo do vidro" }));
  fireEvent.click(background.getByRole("radio", { name: "Sólido" }));
  fireEvent.click(themes.getByRole("radio", { name: "Aurora Glass" }));
  expect(loadUserSettings()).toMatchObject({
    preset: "glassaurora", glassBlur: "low", glassTransparency: "high", glassShine: "off", glassDepth: "low", glassBackdrop: "solid",
  });
  expect(document.documentElement.getAttribute("data-av-glass-backdrop")).toBe("solid");
});

test("a foto que termina de salvar com as configurações reabertas pode ser excluída sem reabrir a tela", async () => {
  const photo = new File(["foto"], "fundo.png", { type: "image/png" });
  let stored: Blob | undefined;
  vi.stubGlobal("indexedDB", {
    open() {
      const request = {
        onsuccess: () => {},
        result: {
          close() {},
          transaction() {
            const tx = {
              oncomplete: () => {},
              objectStore: () => ({
                get: () => ({ result: stored }),
                put: (blob: Blob) => { stored = blob; },
                delete: () => { stored = undefined; },
              }),
            };
            queueMicrotask(() => tx.oncomplete());
            return tx;
          },
        },
      };
      queueMicrotask(() => request.onsuccess());
      return request;
    },
  });
  let finish!: () => void;
  const pending = new Promise<void>(resolve => { finish = resolve; });
  vi.spyOn(glassWallpaper, "storeWallpaper").mockImplementation(async () => {
    await pending;
    await glassWallpaper.wallpaper(photo);
  });

  await openSettings();
  openTab("Aparência");
  fireEvent.click(screen.getByRole("radio", { name: "Aurora Glass" }));
  fireEvent.change(screen.getByLabelText("Escolher imagem"), { target: { files: [photo] } });
  fireEvent.keyDown(screen.getByRole("dialog", { name: "Configurações" }), { key: "Escape" });
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Configurações" })).toBeNull());
  await run({ ref: "Configurações", action: "press" });
  await screen.findByRole("dialog", { name: "Configurações" });
  openTab("Aparência");
  expect(screen.queryByRole("button", { name: "Excluir imagem" })).toBeNull();

  finish();
  await screen.findByRole("button", { name: "Excluir imagem" });
  await waitFor(() => expect(document.documentElement.style.getPropertyValue("--av-photo")).toContain("blob:"));
  expect(screen.getByRole("radio", { name: "Imagem", checked: true })).toBeTruthy();

  await run({ ref: "Excluir imagem", action: "press" });
  await waitFor(() => expect(loadUserSettings().glassBackdrop).toBe("gradient"));
  expect(screen.queryByRole("button", { name: "Excluir imagem" })).toBeNull();
  expect(document.documentElement.style.getPropertyValue("--av-photo")).toBe("");
  expect(stored).toBeUndefined();
});

test("favoritos persistem e o histórico desfaz mudanças feitas na lista de modificadas", async () => {
  await openSettings();
  const label = "Contagem no título da janela";
  await run({ ref: `Favoritar ${label}`, action: "press" });
  openTab("Favoritos");
  await check(label, false);
  expect(JSON.parse(localStorage.getItem("av.settings.favorites")!)).toEqual(["titleCounts"]);
  openTab("Modificadas");
  expect(screen.getByRole("switch", { name: label }).getAttribute("aria-checked")).toBe("false");
  await check(label, true);
  expect(screen.queryByRole("switch", { name: label })).toBeNull();
  openTab("Histórico de alterações");
  await run({ ref: "Desfazer última alteração", action: "press" });
  expect(saved().titleCounts).toBe(false);
  await run({ ref: "Desfazer última alteração", action: "press" });
  expect(saved().titleCounts).toBe(true);
});

test("um perfil local permite revisar, aplicar e desfazer preferências em conjunto", async () => {
  await openSettings();
  openTab("Perfis e transferência");
  fireEvent.change(screen.getByRole("textbox", { name: "Nome do perfil" }), { target: { value: "Trabalho" } });
  fireEvent.click(screen.getByRole("button", { name: "Salvar perfil atual" }));
  openTab("Geral");
  await check("Contagem no título da janela", false);
  await check("Gasto de hoje no cabeçalho", false);
  openTab("Perfis e transferência");
  fireEvent.click(screen.getByRole("button", { name: "Revisar alterações" }));
  expect(saved()).toMatchObject({ titleCounts: false, showCostToday: false });
  fireEvent.click(screen.getByRole("button", { name: "Aplicar alterações" }));
  expect(saved()).toMatchObject({ titleCounts: true, showCostToday: true });
  await run({ ref: "Desfazer última alteração", action: "press" });
  expect(saved()).toMatchObject({ titleCounts: false, showCostToday: false });
});

test("a busca de fontes filtra a lista e a barra de tamanho grava com o teclado", async () => {
  await openSettings();
  openTab("Aparência");
  openTab("Tipografia");
  fireEvent.click(screen.getByRole("combobox", { name: "Fonte do texto" }));
  fireEvent.change(await screen.findByLabelText("Buscar opção"), { target: { value: "litera" } });
  await waitFor(() => expect(screen.queryByRole("option", { name: "Inter" })).toBeNull());
  fireEvent.click(await screen.findByRole("option", { name: "Literata" }));
  expect(loadUserSettings().textFont).toBe("literata");
  const slider = screen.getByRole("slider", { name: /Tamanho da letra/ });
  fireEvent.keyDown(slider, { key: "ArrowRight" });
  fireEvent.keyUp(slider, { key: "ArrowRight" });
  await waitFor(() => expect(loadUserSettings().codeFontSize).toBe("14"));
});

test("a cor personalizada sincroniza HEX, canais RGB e cores recentes", async () => {
  await openSettings();
  openTab("Aparência");
  fireEvent.click(screen.getByRole("radio", { name: "Personalizada" }));
  const hex = screen.getByLabelText("Cor hex da área central");
  fireEvent.change(hex, { target: { value: "#37f10b" } });
  fireEvent.keyDown(hex, { key: "Enter" });
  await waitFor(() => expect(loadUserSettings().mainSurfaceColor).toBe("#37f10b"));
  expect(screen.getByLabelText("Vermelho")).toHaveProperty("value", "55");
  expect(within(screen.getByRole("group", { name: "Cor da área central" })).getByLabelText("Verde")).toHaveProperty("value", "241");
  expect(within(screen.getByRole("group", { name: "Cor da área central" })).getByLabelText("Azul")).toHaveProperty("value", "11");
  expect(screen.getByRole("button", { name: "#37f10b" })).toBeTruthy();
});

test("o campo de modelo consulta a CLI ao abrir e omite os modelos bloqueados", async () => {
  const models = vi.spyOn(api, "models").mockResolvedValue([
    { id: "alpha", name: "Modelo Alfa", description: null, provider: null, default: true, efforts: [], default_effort: null },
    { id: "beta", name: "Modelo Beta", description: null, provider: null, default: false, efforts: [], default_effort: null, blocked: true },
  ]);
  await openSettings();
  openTab("Agents e modelos");
  const dialog = within(screen.getByRole("dialog", { name: "Configurações" }));
  const trigger = await dialog.findByRole("button", { name: "Buscar modelos de Codex" });
  expect(models).not.toHaveBeenCalledWith("codex");
  fireEvent.click(trigger);
  const item = await screen.findByRole("option", { name: /Modelo Alfa/ });
  expect(screen.queryByRole("option", { name: /Modelo Beta/ })).toBeNull();
  fireEvent.click(item);
  await waitFor(() => expect(loadUserSettings().defaultModels.codex).toBe("alpha"));
});
