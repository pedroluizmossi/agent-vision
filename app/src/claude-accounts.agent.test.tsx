import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, expect, test, vi } from "vitest";
import { api, type ClaudeAccounts } from "@/api";
import { ClaudeAccountsSettings } from "@/components/ClaudeAccountsSettings";
import { applyLanguage } from "@/lib/i18n";

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
});

const detected: ClaudeAccounts = {
  automatic: true,
  accounts: [
    { name: "claude", path: "/home/u/.claude", login: "claude auth login", primary: true, detected: true, has_sessions: true, statusline: "other", cache_ttl_effective: "5m", cache_ttl_default: "5m" },
    { name: "claude-work", path: "/home/u/.claude-work", login: "claude auth login", primary: false, detected: true, has_sessions: true, statusline: "none", cache_ttl_effective: "5m", cache_ttl_default: "5m" },
  ],
};

function renderSettings() {
  applyLanguage("pt-BR");
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><ClaudeAccountsSettings /></QueryClientProvider>);
}

test("contas do claude: lista as achadas sozinhas e salva apelidos", async () => {
  vi.spyOn(api, "claudeAccounts").mockResolvedValue(detected);
  const save = vi.spyOn(api, "setClaudeAccounts").mockImplementation(async (setting) => ({
    automatic: setting.automatic,
    accounts: detected.accounts.map((a, i) => ({ ...a, label: setting.folders[i]?.label ?? undefined })),
  }));
  renderSettings();
  const list = within(await screen.findByRole("list", { name: "Contas" }));
  expect(list.getByRole("listitem", { name: "claude" }).textContent).toContain("principal (a do daemon)");
  // No modo automático não dá para tirar nem acrescentar pastas.
  expect(screen.queryByRole("button", { name: "Tirar a conta claude-work" })).toBeNull();
  expect(screen.queryByRole("button", { name: /Acrescentar/ })).toBeNull();

  fireEvent.change(screen.getByRole("textbox", { name: "Apelido de claude-work" }), { target: { value: "Trabalho" } });
  fireEvent.click(screen.getByRole("button", { name: "Salvar contas" }));
  await waitFor(() => expect(save).toHaveBeenCalled());
  expect(save.mock.calls[0][0]).toEqual({
    automatic: true,
    folders: [{ path: "/home/u/.claude", label: null }, { path: "/home/u/.claude-work", label: "Trabalho" }],
  });
  expect(await screen.findByText("Contas salvas. As conversas estão sendo lidas de novo.")).toBeTruthy();
});

test("contas do claude: sem a busca automática, escolhe as pastas e mostra o erro do daemon", async () => {
  vi.spyOn(api, "claudeAccounts").mockResolvedValue(detected);
  const save = vi.spyOn(api, "setClaudeAccounts").mockRejectedValue(new Error("a pasta não existe: /contas/claude2"));
  renderSettings();
  await screen.findByRole("list", { name: "Contas" });
  fireEvent.click(screen.getByRole("switch", { name: /Achar as pastas sozinho/ }));
  // A principal não sai; as outras saem.
  expect(screen.queryByRole("button", { name: "Tirar a conta claude" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Tirar a conta claude-work" }));
  fireEvent.change(screen.getByRole("textbox", { name: "Pasta de configuração" }), { target: { value: "/contas/claude2" } });
  fireEvent.click(screen.getByRole("button", { name: /Acrescentar/ }));
  expect(within(screen.getByRole("list", { name: "Contas" })).getByRole("listitem", { name: "claude2" })).toBeTruthy();

  fireEvent.click(screen.getByRole("button", { name: "Salvar contas" }));
  await waitFor(() => expect(save).toHaveBeenCalled());
  expect(save.mock.calls[0][0]).toEqual({
    automatic: false,
    folders: [{ path: "/home/u/.claude", label: null }, { path: "/contas/claude2", label: null }],
  });
  expect((await screen.findByRole("alert")).textContent).toBe("a pasta não existe: /contas/claude2");
});

test("contas do claude: o botão põe o repasse do uso no statusline da conta", async () => {
  vi.spyOn(api, "claudeAccounts").mockResolvedValue(detected);
  const toggle = vi.spyOn(api, "setClaudeStatusline").mockImplementation(async (account, on) => ({
    ...detected,
    accounts: detected.accounts.map((a) => (a.name === account ? { ...a, statusline: on ? "installed" : "none" } : a)),
  }));
  renderSettings();
  const work = within(await screen.findByRole("listitem", { name: "claude-work" }));
  expect(work.getByText("O uso do plano (%) desta conta não chega ao app.")).toBeTruthy();
  // A conta com outro statusline avisa que ele continua igual.
  expect(within(screen.getByRole("listitem", { name: "claude" })).getByText(/que continua igual/)).toBeTruthy();

  fireEvent.click(work.getByRole("button", { name: "Mostrar o uso de claude-work" }));
  await waitFor(() => expect(toggle).toHaveBeenCalledWith("claude-work", true));
  expect(await work.findByText(/esperando a primeira leitura/)).toBeTruthy();
  fireEvent.click(work.getByRole("button", { name: "Parar de repassar o uso de claude-work" }));
  await waitFor(() => expect(toggle).toHaveBeenCalledWith("claude-work", false));
});

test("contas do claude: a releitura atualiza o formulário que ninguém editou, sem pedir para salvar o que era antigo", async () => {
  // A tela foi aberta antes: o que está no cache ainda não tem a segunda conta.
  vi.spyOn(api, "claudeAccounts").mockResolvedValue(detected);
  applyLanguage("pt-BR");
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  client.setQueryData(["claude-accounts"], { ...detected, accounts: [detected.accounts[0]] });
  render(<QueryClientProvider client={client}><ClaudeAccountsSettings /></QueryClientProvider>);

  expect(await screen.findByRole("listitem", { name: "claude-work" })).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Salvar contas" })).toBeNull();

  // Com um apelido por salvar, uma releitura não o apaga.
  fireEvent.change(screen.getByRole("textbox", { name: "Apelido de claude" }), { target: { value: "Pessoal" } });
  client.setQueryData(["claude-accounts"], { ...detected, accounts: detected.accounts.map((a) => ({ ...a, has_sessions: false })) });
  await waitFor(() => expect(screen.getByRole<HTMLInputElement>("textbox", { name: "Apelido de claude" }).value).toBe("Pessoal"));
  expect(screen.getByRole("button", { name: "Salvar contas" })).toBeTruthy();
});
