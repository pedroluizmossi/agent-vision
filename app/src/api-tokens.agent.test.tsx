import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { ApiError, api, type ApiToken } from "@/api";
import { createAppRouter } from "@/router";
import { taskCountsDefaults } from "@/test/fixtures";

function renderApp() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory());
  return render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
}

/** A lista do daemon (`GET /api/scopes`), com um escopo que o app ainda não traduz. */
const SCOPES = [
  { name: "tasks:read", description: "Ler tarefas" },
  { name: "tasks:write", description: "Criar tarefas" },
  { name: "events:read", description: "Seguir o feed" },
  { name: "stats:read", description: "Ler uso" },
  { name: "builds:read", description: "Ler os builds (escopo novo do daemon)" },
];

function setupDaemon() {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "scopes").mockResolvedValue(SCOPES);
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

const ci: ApiToken = {
  id: "t1",
  name: "pipeline-ci",
  scopes: ["tasks:read", "events:read"],
  created_at: "2026-11-20T10:00:00Z",
  last_used_at: "2026-11-27T15:30:00Z",
};
const painel: ApiToken = {
  id: "t2",
  name: "painel",
  scopes: ["stats:read"],
  created_at: "2026-11-25T10:00:00Z",
  last_used_at: null,
};

async function openTokens() {
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const dialog = await screen.findByRole("dialog", { name: "Configurações" });
  fireEvent.click(within(dialog).getByRole("tab", { name: "Segurança" }));
  fireEvent.click(within(dialog).getByRole("tab", { name: "Tokens da API" }));
  return dialog;
}

test("lista os tokens com escopos, criação e último uso", async () => {
  setupDaemon();
  vi.spyOn(api, "tokens").mockResolvedValue([ci, painel]);
  const dialog = await openTokens();

  const row = await within(dialog).findByRole("listitem", { name: "pipeline-ci" });
  const scopes = within(row).getByRole("list", { name: "Permissões" });
  expect(within(scopes).getAllByRole("listitem").map((li) => li.textContent)).toEqual(["tasks:read", "events:read"]);
  expect(row.textContent).toContain("Criado em");
  expect(row.textContent).toContain("último uso em");
  const unused = within(dialog).getByRole("listitem", { name: "painel" });
  expect(unused.textContent).toContain("nunca usado");
  // A diferença para o token mestre está explicada.
  expect(within(dialog).getByText(/O token mestre/)).toBeTruthy();
});

test("sem tokens mostra o estado vazio", async () => {
  setupDaemon();
  vi.spyOn(api, "tokens").mockResolvedValue([]);
  const dialog = await openTokens();
  expect(await within(dialog).findByText(/Nenhum token ainda/)).toBeTruthy();
});

test("cria um token, mostra o valor uma vez e o descarta ao fechar", async () => {
  setupDaemon();
  const list = vi.spyOn(api, "tokens").mockResolvedValue([]);
  const create = vi.spyOn(api, "createToken").mockResolvedValue({
    id: "t3",
    name: "deploy",
    scopes: ["tasks:read", "tasks:write"],
    created_at: "2026-11-28T10:00:00Z",
    token: "avt_segredo123",
  });
  const settings = await openTokens();
  await within(settings).findByText(/Nenhum token ainda/);

  fireEvent.click(within(settings).getByRole("button", { name: "Novo token" }));
  const form = within(await screen.findByRole("dialog", { name: "Novo token da API" }));
  const submit = form.getByRole("button", { name: "Criar token" }) as HTMLButtonElement;
  expect(submit.disabled).toBe(true);

  fireEvent.change(form.getByRole("textbox", { name: "Nome" }), { target: { value: "  deploy  " } });
  // A lista vem do daemon, na ordem dele: o escopo sem tradução mostra a descrição que ele mandou.
  await form.findByRole("checkbox", { name: /builds:read/ });
  expect(form.getAllByRole("checkbox").length).toBe(SCOPES.length);
  expect(form.getByText("Ler os builds (escopo novo do daemon)")).toBeTruthy();
  // Marcados fora da ordem: o corpo segue a ordem dos escopos.
  fireEvent.click(form.getByRole("checkbox", { name: /tasks:write/ }));
  fireEvent.click(form.getByRole("checkbox", { name: /tasks:read/ }));
  // O escopo que cria tarefas avisa que executa agents.
  expect(form.getByText(/Executa agents/)).toBeTruthy();
  expect(form.getByText("Criar tarefas, mandar mensagens, cancelar e reenviar")).toBeTruthy();

  list.mockResolvedValue([{ id: "t3", name: "deploy", scopes: ["tasks:read", "tasks:write"], created_at: "2026-11-28T10:00:00Z", last_used_at: null }]);
  fireEvent.click(submit);

  const shown = within(await screen.findByRole("dialog", { name: "Token deploy criado" }));
  expect(create).toHaveBeenCalledWith("deploy", ["tasks:read", "tasks:write"]);
  expect(shown.getByLabelText("Valor do token").textContent).toBe("avt_segredo123");
  expect(shown.getByRole("note").textContent).toContain("não será mostrado de novo");
  expect(screen.getAllByText("avt_segredo123")).toHaveLength(1);

  const writeText = vi.fn().mockResolvedValue(undefined);
  vi.stubGlobal("navigator", { ...navigator, clipboard: { writeText } });
  fireEvent.click(shown.getByRole("button", { name: "Copiar" }));
  await waitFor(() => expect(writeText).toHaveBeenCalledWith("avt_segredo123"));
  expect(await shown.findByRole("button", { name: "Copiado" })).toBeTruthy();

  fireEvent.click(shown.getByRole("button", { name: "Concluir" }));
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Token deploy criado" })).toBeNull());
  expect(await within(settings).findByRole("listitem", { name: "deploy" })).toBeTruthy();
  expect(screen.queryByText("avt_segredo123")).toBeNull();

  // Reabrir começa do formulário vazio, sem o valor anterior.
  fireEvent.click(within(settings).getByRole("button", { name: "Novo token" }));
  const again = within(await screen.findByRole("dialog", { name: "Novo token da API" }));
  expect((again.getByRole("textbox", { name: "Nome" }) as HTMLInputElement).value).toBe("");
  expect(screen.queryByText("avt_segredo123")).toBeNull();
});

test("a recusa do daemon (limite de tokens) aparece no diálogo", async () => {
  setupDaemon();
  vi.spyOn(api, "tokens").mockResolvedValue([ci]);
  vi.spyOn(api, "createToken").mockRejectedValue(new ApiError("limite de 50 tokens atingido: revogue um antes de criar outro", 400, "invalid"));
  const settings = await openTokens();
  await within(settings).findByRole("listitem", { name: "pipeline-ci" });

  fireEvent.click(within(settings).getByRole("button", { name: "Novo token" }));
  const form = within(await screen.findByRole("dialog", { name: "Novo token da API" }));
  fireEvent.change(form.getByRole("textbox", { name: "Nome" }), { target: { value: "mais um" } });
  fireEvent.click(await form.findByRole("checkbox", { name: /stats:read/ }));
  fireEvent.click(form.getByRole("button", { name: "Criar token" }));
  expect((await form.findByRole("alert")).textContent).toContain("limite de 50 tokens");
  // Continua no formulário: nada de valor.
  expect(form.getByRole("button", { name: "Criar token" })).toBeTruthy();
});

test("revoga depois de confirmar e mostra o erro do daemon", async () => {
  setupDaemon();
  const list = vi.spyOn(api, "tokens").mockResolvedValue([ci, painel]);
  const revoke = vi.spyOn(api, "revokeToken").mockResolvedValue(undefined);
  const settings = await openTokens();
  const row = await within(settings).findByRole("listitem", { name: "painel" });

  // Cancelar não revoga.
  fireEvent.click(within(row).getByRole("button", { name: "Revogar painel" }));
  let confirm = await screen.findByRole("alertdialog", { name: "Revogar painel?" });
  fireEvent.click(within(confirm).getByRole("button", { name: "Cancelar" }));
  await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
  expect(revoke).not.toHaveBeenCalled();

  list.mockResolvedValue([ci]);
  fireEvent.click(within(row).getByRole("button", { name: "Revogar painel" }));
  confirm = await screen.findByRole("alertdialog", { name: "Revogar painel?" });
  fireEvent.click(within(confirm).getByRole("button", { name: "Revogar token" }));
  await waitFor(() => expect(revoke).toHaveBeenCalledWith("t2"));
  await waitFor(() => expect(within(settings).queryByRole("listitem", { name: "painel" })).toBeNull());

  revoke.mockRejectedValue(new ApiError("token não encontrado", 404, "token_not_found"));
  fireEvent.click(within(settings).getByRole("button", { name: "Revogar pipeline-ci" }));
  confirm = await screen.findByRole("alertdialog", { name: "Revogar pipeline-ci?" });
  fireEvent.click(within(confirm).getByRole("button", { name: "Revogar token" }));
  const alert = await within(settings).findByRole("alert");
  expect(alert.textContent).toContain("Não deu para revogar o token.");
  expect(alert.textContent).toContain("token não encontrado");
});

test("erro ao ler os tokens", async () => {
  setupDaemon();
  vi.spyOn(api, "tokens").mockRejectedValue(new ApiError("falhou geral", 500, "internal"));
  const settings = await openTokens();
  expect((await within(settings).findByRole("alert")).textContent).toContain("falhou geral");
});
