import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { api } from "@/api";
import { runAction } from "@/lib/actions";
import { systemInfoDefaults } from "@/test/fixtures";
import { openSettings, openTab, resetSettingsTest } from "@/test/settings-app";

afterEach(resetSettingsTest);

async function open() {
  vi.spyOn(api, "system").mockResolvedValue({
    ...systemInfoDefaults, claude_thinking_summary: true, claude_plan_tools: true, codex_reasoning_summary: false,
  });
  vi.spyOn(api, "agentVersion").mockImplementation(async (kind) => {
    if (kind === "omp") throw new Error("travou");
    return { version: "2.1.0" };
  });
  vi.spyOn(api, "compaction").mockResolvedValue((["claude_code", "codex"] as const).map((agent) => (
    { agent, tokens: null, inherited: [], min: 100_000, max: 10_000_000 })));
  vi.spyOn(api, "codeMode").mockResolvedValue({ enabled: false, blocked_by: [] });
  vi.spyOn(api, "claudeAccounts").mockResolvedValue({ automatic: true, accounts: [] });
  await openSettings();
  const dialog = await screen.findByRole("dialog", { name: "Configurações" });
  return { dialog, view: within(dialog) };
}

const installation = (dialog: HTMLElement) =>
  within(within(dialog).getByRole("region", { name: "Instalação" })).getAllByRole("button")[0]!;

test("a seção CLIs lista todas, e a página de cada uma só tem o que é dela", async () => {
  const { dialog, view } = await open();
  openTab("CLIs");
  // O clique sai da lista: sem isso, a janela estreita ficaria presa nela.
  expect(view.getByRole("button", { name: "Voltar" })).toBeTruthy();
  const clis = within(view.getByRole("list", { name: "Suas CLIs" }));
  const claude = clis.getByRole("button", { name: /^Claude Code/ });
  await waitFor(() => expect(claude.textContent).toContain("versão 2.1.0"));
  expect(claude.closest("li")!.textContent).toContain("CLI padrão");
  fireEvent.click(claude);

  expect(view.getByRole("heading", { name: "Claude Code", level: 2 })).toBeTruthy();
  expect(await view.findByRole("switch", { name: "Abrir conversas novas em Code Mode" })).toBeTruthy();
  expect(view.getByText("Conta das tarefas novas")).toBeTruthy();
  expect(await view.findByRole("combobox", { name: "Limite de compactação do Claude Code" })).toBeTruthy();
  expect(view.queryByRole("combobox", { name: "Limite de compactação do Codex" })).toBeNull();

  openTab("Codex");
  expect(await view.findByRole("combobox", { name: "Limite de compactação do Codex" })).toBeTruthy();
  expect(view.queryByRole("switch", { name: "Abrir conversas novas em Code Mode" })).toBeNull();
  expect(view.queryByText("Conta das tarefas novas")).toBeNull();
  // Sem problema, a instalação fica numa linha; aberta, traz o que o ambiente define para o Codex.
  expect(installation(dialog).getAttribute("aria-expanded")).toBe("false");
  fireEvent.click(installation(dialog));
  expect(await view.findByText("Resumo do raciocínio do Codex")).toBeTruthy();
  expect(view.queryByText("Resumo do raciocínio do Claude Code")).toBeNull();

  fireEvent.click(view.getByRole("button", { name: "Voltar" }));
  expect(view.getByRole("list", { name: "Suas CLIs" })).toBeTruthy();
});

test("a instalação abre sozinha quando a CLI não responde, e verificar de novo relê a versão", async () => {
  const { dialog, view } = await open();
  openTab("CLIs");
  openTab("Oh My Pi");
  await waitFor(() => expect(installation(dialog).getAttribute("aria-expanded")).toBe("true"));
  expect(view.getByText("não responde a --version: travou")).toBeTruthy();
  vi.mocked(api.agentVersion).mockResolvedValue({ version: "19.8.15" });
  fireEvent.click(view.getByRole("button", { name: "Verificar o Oh My Pi novamente" }));
  await waitFor(() => expect(installation(dialog).textContent).toContain("versão 19.8.15"));
  expect(api.agentVersion).toHaveBeenLastCalledWith("omp", true);
});

test("o problema de uma CLI, na aba Sistema, leva à instalação dela, com o caminho que falhou", async () => {
  const { dialog, view } = await open();
  vi.mocked(api.agents).mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", requested: "claude", source: "path", env_var: "AV_CLAUDE_BIN", path: "/bin/claude", available: true },
    { kind: "codex", label: "Codex", binary: "codex", requested: "/opt/sem-codex/codex", source: "env", env_var: "AV_CODEX_BIN", path: null, available: false },
  ]);
  vi.spyOn(api, "systemTools").mockRejectedValue(new Error("fora"));
  vi.mocked(api.problems).mockResolvedValue({ checked_at: null, problems: [{ id: "cli_configured:codex", severity: "error", text: "", remedies: [],
    kind: "cli_configured", agent: "codex", name: "Codex", env: "AV_CODEX_BIN", path: "/opt/sem-codex/codex" }] });
  openTab("Sistema");
  fireEvent.click(await view.findByRole("button", { name: "Verificar novamente" }));
  fireEvent.click(await view.findByRole("button", { name: /Codex: AV_CODEX_BIN aponta para/ }));
  expect(await view.findByRole("heading", { name: "Codex", level: 2 })).toBeTruthy();
  const row = await waitFor(() => dialog.querySelector<HTMLElement>('[data-system-field="cli.codex"]')!);
  expect(row.textContent).toContain("Configurado em AV_CODEX_BIN:/opt/sem-codex/codex");
  expect(row.textContent).toContain("/opt/sem-codex/codex não existe; corrija AV_CODEX_BIN e reinicie o daemon");

  openTab("Claude Code");
  fireEvent.click(installation(dialog));
  const claude = await waitFor(() => dialog.querySelector<HTMLElement>('[data-system-field="cli.claude_code"]')!);
  expect(claude.textContent).toContain("Nome padrão, procurado no PATH:claude");
  expect(claude.textContent).toContain("Encontrado:/bin/claude");
});

test("a busca leva à linha na página do agent, e não à aba Sistema", async () => {
  const { dialog, view } = await open();
  fireEvent.change(view.getByRole("searchbox"), { target: { value: "AV_CLAUDE_THINKING_SUMMARY" } });
  const found = view.getByRole("button", { name: /Resumo do raciocínio do Claude Code/ });
  expect(found.textContent).toBe("Abrir Claude Code");
  fireEvent.click(found);
  expect(view.getByRole("tab", { name: "Claude Code" }).getAttribute("aria-selected")).toBe("true");
  expect(installation(dialog).getAttribute("aria-expanded")).toBe("true");
  await waitFor(() => expect(dialog.querySelector('[data-system-field="claudeThinking"][data-highlight]')).toBeTruthy());
});

test("aberta de fora com solo, mostra só a página do agent, e dali se chega a todas", async () => {
  const { view } = await open();
  act(() => { runAction("app.settings", { field: "compaction", agent: "codex", solo: true }); });
  expect(await view.findByRole("heading", { name: "Codex", level: 2 })).toBeTruthy();
  expect(view.queryByRole("tab")).toBeNull();
  expect(view.queryByRole("searchbox")).toBeNull();
  fireEvent.click(view.getByRole("button", { name: "Todas as configurações" }));
  expect(view.getByRole("tab", { name: "Codex" }).getAttribute("aria-selected")).toBe("true");
  expect(view.getByRole("searchbox")).toBeTruthy();
});

test("a CLI sem ligação alerta na lista e no alto da página, com o botão que resolve; ligada, o alerta sai", async () => {
  const base = { agent: "codex" as const, available: true, linked: false, command: null, command_found: false, config: "/h/.codex/config.toml", skill: "missing" as const, skill_path: "/h/.codex/skills/agent-vision", session_hooks: false };
  const state = { av: "/usr/bin/av", clis: [base] };
  vi.spyOn(api, "cliLinks").mockResolvedValue(state);
  const link = vi.spyOn(api, "setCliLink").mockResolvedValue({ ...state, clis: [{ ...base, linked: true, command: "/usr/bin/av mcp", command_found: true, skill: "current", session_hooks: true }] });
  const { dialog, view } = await open();
  openTab("CLIs");
  const row = await within(view.getByRole("list", { name: "Suas CLIs" })).findByRole("button", { name: /^Codex.*Sem ligação/ });
  fireEvent.click(row);

  const regions = within(dialog).getAllByRole("region").map((node) => node.getAttribute("aria-labelledby")).map((id) => document.getElementById(id!)?.textContent);
  expect(regions.indexOf("Ligação com o agent-vision")).toBeLessThan(regions.indexOf("Preferências"));
  const links = within(view.getByRole("listitem", { name: "Codex" }));
  expect(links.getByText("Sem ligação com o agent-vision")).toBeTruthy();
  fireEvent.click(links.getByRole("button", { name: "Ligar Codex" }));
  await waitFor(() => expect(link).toHaveBeenCalledWith("codex", true, undefined));
  expect(await links.findByText("Ela pode usar o agent-vision no terminal.")).toBeTruthy();
  expect(links.queryByText("Sem ligação com o agent-vision")).toBeNull();
});
