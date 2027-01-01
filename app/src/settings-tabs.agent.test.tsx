import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { toast } from "@ui-sdk/react/toast";
import { afterEach, expect, test, vi } from "vitest";
import { api } from "@/api";
import { loadUserSettings } from "@/lib/user-settings";
import { taskCountsDefaults } from "@/test/fixtures";
import { agent, openTab, renderApp, resetSettingsTest, setupDaemon } from "@/test/settings-app";

afterEach(resetSettingsTest);

test("a aba Notificações grava quais eventos avisam, onde, o som e testa o aviso com o que está na tela", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", notifications: true }));
  const success = vi.spyOn(toast, "success");
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Configurações" }));
  fireEvent.click(dialog.getByRole("tab", { name: "App" }));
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
  expect(box("Espera a sua resposta").getAttribute("aria-checked")).toBe("true");
  fireEvent.click(box("Espera a sua resposta"));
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

test("a principal que espera subtarefas conta como em execução no título e na Atividade", async () => {
  setupDaemon();
  vi.mocked(api.taskCounts).mockResolvedValue({ ...taskCountsDefaults, queued: 5, waiting: 2, blocked: 1, completed: 3, review: 1, failed: 4 });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  renderApp();
  await waitFor(() => expect(document.title).toBe("(3 ▶) agent-vision"));
  fireEvent.click(await screen.findByRole("button", { name: "Atividade: 3 itens rodando" }));
  const summary = within(await screen.findByRole("region", { name: "Atividade" }));
  expect(summary.getByTitle("2 aguardando subtarefas · 1 com entrega retida").textContent).toContain("3");
  expect(summary.getByRole("link", { name: "Concluídas 3" })).toBeTruthy();
  expect(summary.getByRole("link", { name: "Aguardando revisão 1" })).toBeTruthy();
  expect(summary.getByRole("link", { name: "Falhas 4" })).toBeTruthy();
  expect(screen.queryByRole("region", { name: "Resumo" })).toBeNull();
  expect(vi.mocked(api.taskCounts).mock.calls.every(([filter]) => filter?.roots)).toBe(true);
});

test("o terminal pode ocupar a área inteira", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Configurações" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Ferramentas" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Terminal" }));
  fireEvent.click(dialog.getByRole("switch", { name: "Terminal ocupa a área inteira" }));
  await waitFor(() => expect(loadUserSettings().terminalFullBleed).toBe(true));
});

test("o resultado dos comandos vai ao agent por padrão, e a aba Terminal o desliga", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  expect(loadUserSettings().commandResults).toBe("16000");
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Configurações" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Ferramentas" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Terminal" }));
  fireEvent.click(within(dialog.getByRole("radiogroup", { name: "Contar ao agent o resultado dos comandos" })).getByRole("radio", { name: "Não contar" }));
  await waitFor(() => expect(loadUserSettings().commandResults).toBe("off"));
  expect(loadUserSettings().commandResultsWhen).toBe("done");
  fireEvent.click(within(dialog.getByRole("radiogroup", { name: "Quando mandar o resultado" })).getByRole("radio", { name: "Com a próxima mensagem" }));
  await waitFor(() => expect(loadUserSettings().commandResultsWhen).toBe("message"));
});

test("o desenho do terminal pela GPU vem ligado e desliga na aba Terminal", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  expect(loadUserSettings().terminalGpu).toBe(true);
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Configurações" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Ferramentas" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Terminal" }));
  fireEvent.click(dialog.getByRole("switch", { name: "Desenhar o terminal pela GPU" }));
  await waitFor(() => expect(loadUserSettings().terminalGpu).toBe(false));
});

test("valor inválido para a área do terminal volta ao padrão", () => {
  localStorage.setItem("av.settings", JSON.stringify({ terminalFullBleed: "sim" }));
  expect(loadUserSettings().terminalFullBleed).toBe(false);
});

test("logs dos serviços: colorir (ligado por padrão) e compacto (desligado) na aba Serviços", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  expect(loadUserSettings()).toMatchObject({ serviceLogColors: true, serviceLogCompact: false });
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Configurações" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Ferramentas" }));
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
  fireEvent.click(dialog.getByRole("tab", { name: "Ferramentas" }));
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
  openTab("Sistema");
  openTab("Custo e manutenção");
  {
    const result = await agent.act({ steps: [{ ref: "Custo mostrado", action: "setValue", args: ["Só o gasto real"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  await waitFor(() => expect(loadUserSettings().costDisplay).toBe("spent"));
  localStorage.setItem("av.settings", JSON.stringify({ costDisplay: "tudo" }));
  expect(loadUserSettings().costDisplay).toBe("equivalent");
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
  openTab("Resultado das ferramentas");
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
  openTab("Resultado das ferramentas");
  {
    const result = await agent.act({ steps: [{ ref: "Imagens das ferramentas", action: "setValue", args: ["Dentro da ferramenta"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  await waitFor(() => expect(loadUserSettings().toolImages).toBe("inside"));
  localStorage.setItem("av.settings", JSON.stringify({ toolImages: "sim" }));
  expect(loadUserSettings().toolImages).toBe("inline");
});

test("edições do agent: no bloco por padrão, dentro da ferramenta pela aba Conversa e validadas na leitura", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  expect(loadUserSettings().toolDiffs).toBe("block");
  // O padrão antigo ficou gravado em quem nunca escolheu: passa para o novo.
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", toolDiffs: "inline" }));
  expect(loadUserSettings().toolDiffs).toBe("block");
  renderApp();
  await screen.findByRole("button", { name: "Configurações" });
  {
    const result = await agent.act({ steps: [{ ref: "Configurações", action: "press" }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  await screen.findByRole("dialog", { name: "Configurações" });
  openTab("Conversa");
  openTab("Resultado das ferramentas");
  {
    const result = await agent.act({ steps: [{ ref: "Edições do agent", action: "setValue", args: ["Dentro da ferramenta"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  await waitFor(() => expect(loadUserSettings().toolDiffs).toBe("inside"));
  localStorage.setItem("av.settings", JSON.stringify({ toolDiffs: "sim" }));
  expect(loadUserSettings().toolDiffs).toBe("block");
});

test("mensagem com o agent trabalhando: entra no turno por padrão, espera na fila pela aba Conversa e validada na leitura", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  expect(loadUserSettings().messageDuringTurn).toBe("enter");
  renderApp();
  await screen.findByRole("button", { name: "Configurações" });
  await agent.act({ steps: [{ ref: "Configurações", action: "press" }] });
  await screen.findByRole("dialog", { name: "Configurações" });
  openTab("Conversa");
  const result = await agent.act({ steps: [{ ref: "Mensagem com o agent trabalhando", action: "setValue", args: ["Espera na fila"] }] });
  expect(result.ok, result.error?.message).toBe(true);
  await waitFor(() => expect(loadUserSettings().messageDuringTurn).toBe("queue"));
  localStorage.setItem("av.settings", JSON.stringify({ messageDuringTurn: "sim" }));
  expect(loadUserSettings().messageDuringTurn).toBe("enter");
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
    id, name, description: "", agent: "claude_code" as const, model: null, effort: null, autonomy: "full" as const,
    isolated: false, instructions: "", delegates_to: [],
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
  openTab("Trabalho");
  openTab("Planejamento e quadro");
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

test("isolar em worktree é preferência do Delegar, e valor inválido volta ao padrão", async () => {
  setupDaemon();
  expect(loadUserSettings().delegateIsolated).toBe(false);
  localStorage.setItem("av.settings", JSON.stringify({ delegateIsolated: "sim" }));
  expect(loadUserSettings().delegateIsolated).toBe(false);
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Configurações" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Trabalho" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Delegação" }));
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
  fireEvent.click(dialog.getByRole("tab", { name: "Trabalho" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Delegação" }));
  const result = await agent.act({ steps: [
    { ref: "Modo padrão do Delegar", action: "setValue", args: ["Com revisão"] },
    { ref: "Abrir o Delegar com as Opções expandidas", action: "setChecked", args: [true] },
  ] });
  expect(result.ok, result.error?.message).toBe(true);
  expect(loadUserSettings()).toMatchObject({ delegateMode: "review", delegateOptionsOpen: true });
});

test("a conta padrão, na página do Claude Code, é gravada no daemon, para valer em todo envio", async () => {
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
  fireEvent.click(dialog.getByRole("tab", { name: "CLIs" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Claude Code" }));
  await dialog.findByText("Conta das tarefas novas");
  {
    const result = await agent.act({ steps: [{ ref: "Conta das tarefas novas", action: "setValue", args: ["Trabalho"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  await waitFor(async () => expect((await api.runDefaults()).defaults).toMatchObject({ account: "claude-work" }));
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
  fireEvent.click(dialog.getByRole("tab", { name: "App" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Notificações" }));
  expect(await dialog.findByText("Ainda não pedida")).toBeTruthy();
  expect(request).not.toHaveBeenCalled();
  fireEvent.click(dialog.getByRole("button", { name: "Pedir permissão" }));
  expect(await dialog.findByText("Negada")).toBeTruthy();
  expect(dialog.getByText(/A permissão foi negada/)).toBeTruthy();
});
