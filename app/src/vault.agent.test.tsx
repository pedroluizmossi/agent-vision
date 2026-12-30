import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, expect, test, vi } from "vitest";
import { api, type CliLinks, type VaultEntry, type VaultOverview } from "@/api";
import { createAppRouter } from "@/router";
import { taskCountsDefaults } from "@/test/fixtures";

const agent = createAgent();
const now = "2026-12-14T10:00:00Z";
const SECRET = "segredo-que-nao-volta-123";

function renderApp() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory())} /></QueryClientProvider>);
}

function setupDaemon() {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
  ]);
  vi.spyOn(api, "resourceUsage").mockResolvedValue({ daemon: { rss_bytes: null, cpu_percent: null }, services: {}, sampled_at: "" });
  vi.spyOn(api, "connectionUsage").mockResolvedValue({ days: 7, usage: [], running: [] });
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

async function openSection(name: string) {
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const dialog = await screen.findByRole("dialog", { name: "Configurações" });
  const parent = name === "Cofre" ? "Segurança" : "Extensões";
  fireEvent.click(within(dialog).getByRole("tab", { name: parent }));
  fireEvent.click(within(dialog).getByRole("tab", { name }));
  return dialog;
}

const jira: VaultEntry = {
  name: "jira",
  created_at: null,
  defined: false,
  used_by: [{ kind: "connection", name: "jira" }],
};
const dify: VaultEntry = { name: "loja/dify/api_key", created_at: now, defined: true, used_by: [] };
const overview = (secrets: VaultEntry[], keyring = true): VaultOverview => ({
  keyring,
  secrets,
  missing: secrets.filter((s) => !s.defined && s.used_by.length > 0).map((s) => s.name),
});

test("cofre: mostra os usos em plugins e serviços", async () => {
  setupDaemon();
  const gh: VaultEntry = {
    name: "plataforma/gh/token",
    created_at: now,
    defined: true,
    used_by: [{ kind: "plugin", name: "plataforma" }, { kind: "service", name: "plataforma/gh" }],
  };
  vi.spyOn(api, "vault").mockResolvedValue(overview([gh]));
  const dialog = await openSection("Cofre");
  const item = await within(dialog).findByRole("listitem", { name: "plataforma/gh/token" });
  expect(within(item).getByText(/Usado por: plugin plataforma, serviço plataforma\/gh/)).toBeTruthy();
});

test("cofre: lista sem valor, define com o nome digitado e apaga mostrando os usos", async () => {
  setupDaemon();
  const list = vi.spyOn(api, "vault").mockResolvedValue(overview([jira, dify]));
  const set = vi.spyOn(api, "setVaultSecret").mockImplementation(async (name) => ({ ...jira, name, created_at: now, defined: true }));
  const remove = vi.spyOn(api, "deleteVaultSecret").mockResolvedValue({ name: "jira", used_by: jira.used_by });
  const dialog = await openSection("Cofre");

  const missing = await within(dialog).findByRole("listitem", { name: "jira" });
  expect(within(missing).getByText("faltando")).toBeTruthy();
  expect(within(missing).getByText(/Usado por: conexão jira/)).toBeTruthy();
  const defined = within(dialog).getByRole("listitem", { name: "loja/dify/api_key" });
  expect(within(defined).getByText("definido")).toBeTruthy();
  expect(within(defined).getByText(/Ainda sem uso/)).toBeTruthy();
  // Com chaveiro, a variável que o substitui não aparece.
  expect(within(dialog).queryByText(/AV_VAULT_JIRA/)).toBeNull();

  // Definir: o nome digitado errado não deixa salvar.
  fireEvent.click(within(missing).getByRole("button", { name: "Definir o valor de jira" }));
  const form = await screen.findByRole("dialog", { name: "Valor de jira" });
  // Quem vai usar aparece antes de trocar.
  expect(within(within(form).getByRole("list", { name: "Quem vai usar:" })).getByText("conexão jira")).toBeTruthy();
  fireEvent.input(within(form).getByLabelText("Valor"), { target: { value: SECRET } });
  fireEvent.input(within(form).getByRole("textbox", { name: "Digite o nome para confirmar" }), { target: { value: "Jira" } });
  expect(within(form).getByRole("button", { name: "Salvar" })).toHaveProperty("disabled", true);
  fireEvent.input(within(form).getByRole("textbox", { name: "Digite o nome para confirmar" }), { target: { value: "jira" } });
  list.mockResolvedValue(overview([{ ...jira, created_at: now, defined: true }, dify]));
  const saved = await agent.act({ steps: [{ ref: "Salvar", action: "press" }] });
  expect(saved.ok, saved.error?.message).toBe(true);
  await waitFor(() => expect(set).toHaveBeenCalledWith("jira", SECRET, "jira"));
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Valor de jira" })).toBeNull());
  const updated = await within(dialog).findByRole("listitem", { name: "jira" });
  await within(updated).findByText("definido");
  expect(document.body.textContent).not.toContain(SECRET);

  // Apagar: a confirmação mostra quem fica sem credencial.
  fireEvent.click(within(updated).getByRole("button", { name: "Apagar jira" }));
  const confirm = await screen.findByRole("dialog", { name: "Apagar jira?" });
  expect(within(within(confirm).getByRole("list", { name: "Estes ficam sem credencial:" })).getByText("conexão jira")).toBeTruthy();
  list.mockResolvedValue(overview([jira, dify]));
  fireEvent.click(within(confirm).getByRole("button", { name: "Apagar" }));
  await waitFor(() => expect(remove).toHaveBeenCalledWith("jira"));
  await within(await within(dialog).findByRole("listitem", { name: "jira" })).findByText("faltando");
});

test("cofre: sem chaveiro não oferece alternativa automática", async () => {
  setupDaemon();
  vi.spyOn(api, "vault").mockResolvedValue(overview([jira], false));
  const dialog = await openSection("Cofre");
  expect(await within(dialog).findByText(/Chaveiro indisponível/)).toBeTruthy();
  expect(within(dialog).getByRole("button", { name: "Novo segredo" }).hasAttribute("disabled")).toBe(true);
});

test("cofre: valida nome e mostra erro de gravação", async () => {
  setupDaemon();
  vi.spyOn(api, "vault").mockResolvedValue(overview([jira]));
  const set = vi.spyOn(api, "setVaultSecret").mockRejectedValue(new Error("acesso negado"));
  const dialog = await openSection("Cofre");
  fireEvent.click(within(dialog).getByRole("button", { name: "Novo segredo" }));
  const form = await screen.findByRole("dialog", { name: "Novo segredo" });
  // Nome inválido avisa na hora.
  fireEvent.input(within(form).getByRole("textbox", { name: "Nome" }), { target: { value: "1github" } });
  expect(within(form).getByText("Nome inválido.")).toBeTruthy();
  fireEvent.input(within(form).getByRole("textbox", { name: "Nome" }), { target: { value: "github" } });
  fireEvent.input(within(form).getByLabelText("Valor"), { target: { value: SECRET } });
  fireEvent.input(within(form).getByRole("textbox", { name: "Digite o nome para confirmar" }), { target: { value: "github" } });
  fireEvent.click(within(form).getByRole("button", { name: "Salvar" }));
  await waitFor(() => expect(set).toHaveBeenCalledWith("github", SECRET, "github"));
  expect((await within(form).findByRole("alert")).textContent).toContain("acesso negado");
});

const links: CliLinks = { av: "/usr/local/bin/av", clis: [] };

test("conexão: a credencial vem do cofre, escolhida pelo nome", async () => {
  setupDaemon();
  vi.spyOn(api, "connections").mockResolvedValue([]);
  vi.spyOn(api, "cliLinks").mockResolvedValue(links);
  vi.spyOn(api, "vault").mockResolvedValue(overview([jira, dify]));
  const create = vi.spyOn(api, "createConnection").mockImplementation(async (input) => ({ ...input, created_at: now, updated_at: now }));
  const dialog = await openSection("Conexões");
  fireEvent.click(await within(dialog).findByRole("button", { name: "Nova conexão" }));
  const form = await screen.findByRole("dialog", { name: "Nova conexão" });

  fireEvent.input(within(form).getByRole("textbox", { name: "Nome" }), { target: { value: "jira" } });
  fireEvent.input(within(form).getByRole("textbox", { name: "URL" }), { target: { value: "https://jira.exemplo.com/mcp" } });
  fireEvent.click(within(form).getByRole("radio", { name: "Cofre" }));
  fireEvent.click(await within(form).findByRole("combobox", { name: "Segredo do cofre" }));
  fireEvent.click(await screen.findByRole("option", { name: "jira" }));
  // O escolhido ainda não tem valor: o formulário avisa, mas deixa salvar.
  expect(await within(form).findByText(/jira ainda não tem valor/)).toBeTruthy();
  const consent = within(form).getByRole("checkbox", { name: /Autorizo o uso/ });
  fireEvent.click(consent);
  fireEvent.input(within(form).getByRole("textbox", { name: "URL" }), { target: { value: "https://outra.example.com/mcp" } });
  expect(within(form).getByRole("button", { name: "Salvar" })).toHaveProperty("disabled", true);
  fireEvent.click(consent);
  fireEvent.click(within(form).getByRole("button", { name: "Salvar" }));

  await waitFor(() => expect(create).toHaveBeenCalled());
  expect(create.mock.calls[0][0].credential).toEqual({ source: { from: "vault", name: "jira" }, target: { to: "bearer" } });
});

test("cofre: resumo, alerta do que falta, usos da conexão e histórico sem valor", async () => {
  setupDaemon();
  const changed = "2026-12-14T12:00:00Z";
  const token: VaultEntry = {
    name: "dify_token",
    created_at: now,
    changed_at: changed,
    defined: true,
    used_by: [{ kind: "connection", name: "revisar" }],
  };
  vi.spyOn(api, "vault").mockResolvedValue(overview([jira, token]));
  const history = vi.spyOn(api, "vaultHistory").mockResolvedValue({
    events: [{ action: "changed", at: changed }, { action: "created", at: now }],
  });
  const dialog = await openSection("Cofre");

  expect((await within(dialog).findByTestId("vault-summary")).textContent).toBe("2 segredos · 1 faltando");
  const alert = within(dialog).getByRole("alert");
  expect(alert.textContent).toContain("Falta jira");
  expect(alert.textContent).toContain("Sem ele, conexão jira fica sem o valor.");
  const item = within(within(dialog).getByRole("listitem", { name: "dify_token" }));
  expect(item.getByText(/conexão revisar/)).toBeTruthy();
  expect(item.getByText(/trocado em/)).toBeTruthy();

  // "Definir agora" abre o diálogo do nome que falta.
  fireEvent.click(within(alert).getByRole("button", { name: "Definir jira agora" }));
  fireEvent.click(within(await screen.findByRole("dialog", { name: "Valor de jira" })).getByRole("button", { name: "Cancelar" }));
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Valor de jira" })).toBeNull());

  // O histórico traz só a ação e a hora.
  fireEvent.click(item.getByRole("button", { name: "Histórico de dify_token" }));
  const panel = within(await screen.findByRole("dialog", { name: "Histórico de dify_token" }));
  const events = within(await panel.findByRole("list", { name: "Registros" })).getAllByRole("listitem");
  expect(events.map((e) => e.textContent?.startsWith("Valor trocado") || e.textContent?.startsWith("Definido"))).toEqual([true, true]);
  expect(history).toHaveBeenCalledWith("dify_token");
});
