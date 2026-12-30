import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { api } from "@/api";
import { loadUserSettings } from "@/lib/user-settings";
import { agent, check, openSettings, openTab, option, renderApp, resetSettingsTest, run, saved, setupDaemon } from "@/test/settings-app";

afterEach(resetSettingsTest);

test("preferências gerais e da lateral são editáveis pelo agent e gravadas na hora", async () => {
  await openSettings();
  await check("Contagem no título da janela", false);
  await check("Gasto de hoje na Atividade", false);
  await check("Mostrar custo da árvore nos cartões", false);
  await check("Contar subtarefas", true);
  await check("Chats no quadro e nas contagens", false);
  await run(option("Falhas na Revisão", "Últimos 7 dias"));
  await check("Subtarefas como cartões no quadro", true);
  await check("Painel da sprint no quadro", true);
  openTab("Lateral");
  await run(option("Densidade da lateral", "Confortável"));
  await run(option("Linhas do título", "Uma linha"));
  await run(option("Datas na lateral", "Ocultas"));
  await check("Agrupar projetos por pasta", false);
  await check("Mostrar informações Git nos projetos", false);
  await check("Sempre mostrar filtros adicionais", true);
  await run(option("Atividade ao lado dos projetos", "Apenas indicador"));
  await run(option("Sessões locais na lateral", "30 dias"));
  await run(option("Detalhes nas sessões", "Só o estado"));
  await check("Sessões das tarefas do av", true);
  await check("Manter itens aceitos na barra lateral", true);
  await check("Backlog na barra lateral", false);
  expect(saved()).toMatchObject({
    titleCounts: false, showCostToday: false, boardTreeCost: false, countSubtasks: true, countChats: false, reviewFailures: "week", boardSubtasks: true, boardSprint: true,
    sidebarDensity: "comfortable", sidebarTitleLines: "1", sidebarDates: "hidden", sidebarFolders: false, sidebarGit: false, sidebarFilters: true,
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
  await run(option("Avisar de inicialização lenta", "30 s"));
  await run(option("Avisar de tarefa parada", "30 min"));
  await run(option("Janela de sessão ativa no Ao vivo", "15 min"));
  await run(option("Avisar dos limites do plano", "90%"));
  expect(saved()).toMatchObject({
    commentOnClose: "never", taskItemTitle: false,
    workTrail: "parent", workOnCards: false, workInPalette: false, workInUsage: false,
    taskTimeout: "120", startupSeconds: "30", stallMinutes: "30", liveSessionMinutes: "15", limitWarnPercent: "90",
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
  openTab("Integrações");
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
    ["Janelas", "Coladas"],
    ["Espaço entre as janelas", "12 px"],
    ["Arredondamento", "Médio"],
    ["Reduzir animações", "Sempre"],
  ]) await run(option(ref!, label!));
  openTab("Tipografia");
  const size = screen.getByRole("spinbutton", { name: "Tamanho da letra no código e no terminal" });
  fireEvent.change(size, { target: { value: "15" } });
  fireEvent.blur(size);
  openTab("CLIs");
  await run({ ref: "Definir padrão: Oh My Pi", action: "press" });
  openTab("Autonomia e permissões");
  await run(option("Autonomia padrão", "Somente leitura"));
  const appearance = {
    "data-av-theme": "dark",
    "data-av-preset": "contrast",
    "data-av-accent": "green",
    "data-av-font-size": "lg",
    "data-av-density": "compact",
    "data-av-panes": "joined",
    "data-av-pane-gap": "12",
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
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Configurações" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Integrações" }));
  for (const step of [
    { ref: "Intervalo de atualização dos repositórios", action: "setValue", args: ["15 min"] },
  ] satisfies Parameters<typeof agent.act>[0]["steps"]) {
    {
      const result = await agent.act({ steps: [step] });
      expect(result.ok, result.error?.message).toBe(true);
    }
  }
  expect(loadUserSettings()).toMatchObject({ repoStatusRefreshMinutes: 15 });
});

test("a autonomia padrão muda e restaurar volta só a linha ou a seção", async () => {
  setupDaemon();
  localStorage.setItem("av.agent", '"codex"');
  localStorage.setItem("av.cwd", '"/projeto"');
  localStorage.setItem("av.autonomy", '"full"');
  localStorage.setItem("av.settings", JSON.stringify({ agent: "codex", autonomy: "read_only", taskTimeout: "60", titleCounts: false }));
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Settings" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Settings" }));
  expect(dialog.getByRole("tab", { name: "General" }).getAttribute("aria-selected")).toBe("true");
  fireEvent.click(dialog.getByRole("tab", { name: "CLIs" }));
  // A CLI padrão não oferece o botão; as outras, sim.
  expect(dialog.queryByRole("button", { name: "Set as default: Codex" })).toBeNull();
  expect(dialog.getByRole("button", { name: "Set as default: Claude Code" })).toBeTruthy();
  openTab("Autonomy and permissions");
  // A chave antiga (`av.autonomy`) não vale com as preferências salvas.
  expect(dialog.getByRole("radio", { name: "Read-only" }).getAttribute("aria-checked")).toBe("true");
  fireEvent.click(dialog.getByRole("radio", { name: "Full" }));
  expect(loadUserSettings().autonomy).toBe("full");
  expect(dialog.queryByRole("textbox", { name: "Default directory" })).toBeNull();
  openTab("CLIs");
  // O agent padrão se escolhe na lista das CLIs, sem linha própria; quem desfaz é a seção.
  fireEvent.click(dialog.getByRole("button", { name: "Restore section defaults" }));
  await waitFor(() => expect(dialog.queryByRole("button", { name: "Set as default: Claude Code" })).toBeNull());
  await waitFor(async () => expect((await api.runDefaults()).defaults).toMatchObject({ agent: "claude_code" }));
  expect(loadUserSettings()).toMatchObject({ autonomy: "full", taskTimeout: "60" });
  openTab("Autonomy and permissions");
  // A seção volta inteira, e as outras seções ficam como estavam.
  fireEvent.click(dialog.getByRole("button", { name: "Restore section defaults" }));
  expect(dialog.getByRole("radio", { name: "Full" }).getAttribute("aria-checked")).toBe("true");
  expect(loadUserSettings()).toMatchObject({ autonomy: "full", taskTimeout: "0", titleCounts: false });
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
  fireEvent.click(dialog.getByRole("button", { name: "Abrir Integrações" }));
  await waitFor(() => expect(document.querySelector('[data-setting="integrations"][data-highlight]')).toBeTruthy());
  expect(dialog.getByRole("tab", { name: "Integrações" }).getAttribute("aria-selected")).toBe("true");
  expect((search as HTMLInputElement).value).toBe("");

  fireEvent.change(search, { target: { value: "nada disso existe" } });
  expect(dialog.getByText("Nenhuma configuração encontrada para “nada disso existe”.")).toBeTruthy();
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
  fireEvent.click(await screen.findByRole("tab", { name: "CLIs" }));
  openTab("Claude Code");
  const panel = await screen.findByRole("region", { name: "Preferências" });
  fireEvent.click(within(panel).getByRole("button", { name: "Modelos bloqueados do Claude Code: Nenhum bloqueado" }));
  fireEvent.click(await within(panel).findByRole("checkbox", { name: "Haiku 5.5" }));
  await waitFor(() => expect(save).toHaveBeenCalledWith({ models: { claude_code: ["claude-haiku-5-5"] } }));
  expect(await within(panel).findByText("1 bloqueado")).toBeTruthy();
  fireEvent.click(within(panel).getByRole("button", { name: "Desbloquear claude-haiku-5-5" }));
  await waitFor(() => expect(save).toHaveBeenLastCalledWith({ models: {} }));
  // Com um só, basta o X dele; "Desbloquear todos" vem a partir de dois.
  fireEvent.click(within(panel).getByRole("checkbox", { name: "Opus 5.5" }));
  await within(panel).findByText("1 bloqueado");
  expect(within(panel).queryByRole("button", { name: "Desbloquear todos" })).toBeNull();
  fireEvent.click(within(panel).getByRole("checkbox", { name: "Haiku 5.5" }));
  fireEvent.click(await within(panel).findByRole("button", { name: "Desbloquear todos" }));
  await waitFor(() => expect(save).toHaveBeenLastCalledWith({ models: {} }));
});

test("o campo de modelo consulta a CLI ao abrir e omite os modelos bloqueados", async () => {
  const models = vi.spyOn(api, "models").mockResolvedValue([
    { id: "alpha", name: "Modelo Alfa", description: null, provider: null, default: true, efforts: [], default_effort: null },
    { id: "beta", name: "Modelo Beta", description: null, provider: null, default: false, efforts: [], default_effort: null, blocked: true },
  ]);
  await openSettings();
  openTab("CLIs");
  openTab("Codex");
  const dialog = within(screen.getByRole("dialog", { name: "Configurações" }));
  const trigger = await dialog.findByRole("button", { name: "Buscar modelos de Codex" });
  expect(models).not.toHaveBeenCalledWith("codex");
  fireEvent.click(trigger);
  const item = await screen.findByRole("option", { name: /^Modelo Alfa/ });
  expect(screen.queryByRole("option", { name: /Modelo Beta/ })).toBeNull();
  fireEvent.click(item);
  await waitFor(async () => expect((await api.runDefaults()).defaults).toMatchObject({ models: { codex: "alpha" } }));
});
