import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api, type MemorySettings, type Preference, type PreferenceSuggestion, type Preset, type RuleOwner, type Task } from "@/api";
import { Notifications } from "@/components/Notifications";
import i18n from "@/lib/i18n";
import { resolveSettingsView, searchSettings } from "@/lib/settings-registry";
import { createAppRouter } from "@/router";
import { taskDefaults } from "@/test/fixtures";
import { resetSettingsTest, setupDaemon } from "@/test/settings-app";

afterEach(resetSettingsTest);

const everywhere: RuleOwner = { kind: "everywhere" };
const project: RuleOwner = { kind: "project", id: "p1" };
const conversation: Task = { ...taskDefaults,
  id: "11111111-2222-3333-4444-555555555555", agent: "claude_code", prompt: "ajusta o rodapé", cwd: "/projetos/meu app",
  role: null, model: null, autonomy: "full", isolated: false, status: "completed", chat: true,
  created_at: "2026-12-14T00:00:00Z", started_at: "2026-12-14T00:00:00Z", finished_at: "2026-12-14T00:00:05Z",
  exit_code: 0, session_id: "s1", cost_usd: null, summary: null, retry_of: null, turns: 1,
};

const rule = (id: string, text: string, owner: RuleOwner = everywhere, extra: Partial<Preference> = {}): Preference =>
  ({ id, text, owner, source: "user", created_at: "2026-12-30T12:00:00Z", ...extra });
const suggestion = (id: string, text: string, owner: RuleOwner = everywhere, extra: Partial<PreferenceSuggestion> = {}): PreferenceSuggestion =>
  ({ id, text, owner, created_at: "2026-12-29T12:00:00Z", ...extra });

/** O daemon de mentira: guarda as regras, as sugestões e as duas chaves. */
function daemon({ rules = [], suggestions = [] }: { rules?: Preference[]; suggestions?: PreferenceSuggestion[] } = {}) {
  setupDaemon();
  let saved = rules;
  let pending = suggestions;
  let settings: MemorySettings = { start: true, suggestions: true };
  let changed = async () => {};
  vi.spyOn(api, "bots").mockResolvedValue([{ id: "b1", name: "Revisor" } as never]);
  vi.spyOn(api, "task").mockImplementation(async () => conversation);
  vi.spyOn(api, "preferences").mockImplementation(async () => saved);
  vi.spyOn(api, "ruleSuggestions").mockImplementation(async () => pending);
  vi.spyOn(api, "memorySettings").mockImplementation(async () => settings);
  return {
    add: vi.spyOn(api, "addPreference").mockImplementation(async ({ text, owner }) => {
      const made = rule(`n${saved.length}`, text.trim(), owner);
      saved = [...saved, made];
      return made;
    }),
    edit: vi.spyOn(api, "editPreference").mockImplementation(async (id, { text }) => {
      saved = saved.map((r) => (r.id === id ? { ...r, text } : r));
      return saved.find((r) => r.id === id)!;
    }),
    /** O que acontece entre o daemon apagar e a resposta chegar: o `preferences_changed` pode vir primeiro. */
    beforeRemoveReplies: (then: () => Promise<void>) => (changed = then),
    remove: vi.spyOn(api, "removePreference").mockImplementation(async (id) => {
      saved = saved.filter((r) => r.id !== id);
      await changed();
    }),
    accept: vi.spyOn(api, "acceptRule").mockImplementation(async (id) => {
      const from = pending.find((s) => s.id === id)!;
      pending = pending.filter((s) => s.id !== id);
      const made = rule(id, from.text, from.owner, { source: "agent" });
      saved = [...saved, made];
      return made;
    }),
    dismiss: vi.spyOn(api, "dismissRule").mockImplementation(async (id) => {
      pending = pending.filter((s) => s.id !== id);
    }),
    settings: vi.spyOn(api, "saveMemorySettings").mockImplementation(async (next) => (settings = next)),
  };
}

/** O app na rota dada, com as Configurações abertas na Memória. */
async function openMemory(route = "/") {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const router = createAppRouter(createMemoryHistory({ initialEntries: [route] }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  // Os avisos são montados no `main.tsx`, fora do roteador.
  render(<QueryClientProvider client={client}><RouterProvider router={router} /><Notifications /></QueryClientProvider>);
  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Configurações" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Memória" }));
  return { dialog, router, client };
}

type Dialog = Awaited<ReturnType<typeof openMemory>>["dialog"];
const owners = (dialog: Dialog) => within(dialog.getByRole("group", { name: "De quem é a memória" })).getAllByRole("button").map((b) => b.textContent);
const rows = (dialog: Dialog) => within(dialog.getByRole("list", { name: "Regras guardadas" })).getAllByRole("listitem").map((li) => li.textContent);
const choose = (dialog: Dialog, name: RegExp) => fireEvent.click(within(dialog.getByRole("group", { name: "De quem é a memória" })).getByRole("button", { name }));

test("cada dono tem o seu botão com a contagem, e a lista é só dele", async () => {
  daemon({
    rules: [
      rule("a", "Responda em português", everywhere, { said: "responde em português" }),
      rule("b", "Rode o lint antes do commit", project, { source: "assistant", task_id: conversation.id }),
      rule("c", "Cite o arquivo e a linha", { kind: "bot", id: "b1" }, { source: "agent" }),
      rule("d", "Diga o que mudou", { kind: "assistant" }),
    ],
  });
  const { dialog } = await openMemory();
  await waitFor(() => expect(owners(dialog)).toEqual(["Em tudo1", "meu app1", "Assistente1", "Revisor1"]));
  expect(dialog.getByRole("button", { name: /^Em tudo/ }).getAttribute("aria-pressed")).toBe("true");
  expect(rows(dialog)).toEqual(["Responda em português30/12 · “responde em português”"]);
  expect(dialog.getByText("Vão em toda conversa nova.")).toBeTruthy();

  choose(dialog, /^meu app/);
  await waitFor(() => expect(rows(dialog)).toEqual(["Rode o lint antes do commit30/12 · Proposta pelo Assistente · Ver a conversa"]));
  expect(dialog.getByText("Vão em toda conversa deste projeto.")).toBeTruthy();
  choose(dialog, /^Revisor/);
  expect(rows(dialog)).toEqual(["Cite o arquivo e a linha30/12 · Sugerida por um agent"]);
  expect(dialog.getByText("Vão em toda conversa deste bot.")).toBeTruthy();
  // Procurar o que se repete é só em "Em tudo".
  expect(dialog.queryByRole("button", { name: "Procurar o que eu repito" })).toBeNull();
});

test("sem regra, o Assistente e o projeto da tela já são donos e recebem a primeira", async () => {
  const calls = daemon();
  const { dialog } = await openMemory("/projects/p1");
  // O bot sem regra não aparece.
  await waitFor(() => expect(owners(dialog)).toEqual(["Em tudo0", "meu app0", "Assistente0"]));
  choose(dialog, /^meu app/);
  expect(await dialog.findByText("Nenhuma ainda.")).toBeTruthy();

  fireEvent.click(dialog.getByRole("button", { name: "Escrever uma regra" }));
  const field = dialog.getByRole("textbox", { name: "Regra nova" });
  // O Esc fecha o campo, e não as Configurações.
  fireEvent.keyDown(field, { key: "Escape" });
  expect(dialog.queryByRole("textbox", { name: "Regra nova" })).toBeNull();
  expect(screen.getByRole("dialog", { name: "Configurações" })).toBeTruthy();

  fireEvent.click(dialog.getByRole("button", { name: "Escrever uma regra" }));
  fireEvent.change(dialog.getByRole("textbox", { name: "Regra nova" }), { target: { value: "Rode o lint antes do commit" } });
  fireEvent.click(dialog.getByRole("button", { name: "Guardar" }));
  await waitFor(() => expect(rows(dialog)).toEqual(["Rode o lint antes do commit30/12 · Escrita por você"]));
  expect(calls.add).toHaveBeenCalledWith({ text: "Rode o lint antes do commit", owner: project });
  expect(dialog.queryByRole("textbox", { name: "Regra nova" })).toBeNull();

  choose(dialog, /^Assistente/);
  fireEvent.click(dialog.getByRole("button", { name: "Escrever uma regra" }));
  fireEvent.change(dialog.getByRole("textbox", { name: "Regra nova" }), { target: { value: "Diga o que mudou" } });
  fireEvent.click(dialog.getByRole("button", { name: "Guardar" }));
  await waitFor(() => expect(owners(dialog)).toEqual(["Em tudo0", "meu app1", "Assistente1"]));
  expect(calls.add).toHaveBeenLastCalledWith({ text: "Diga o que mudou", owner: { kind: "assistant" } });
});

test("guardar e recusar uma sugestão", async () => {
  const calls = daemon({ suggestions: [suggestion("s1", "Abra o PR como rascunho", everywhere, { said: "abre como rascunho" }), suggestion("s2", "Não crie dependência nova")] });
  const { dialog } = await openMemory();
  expect(await dialog.findByRole("heading", { name: "O que você repete" })).toBeTruthy();
  expect(dialog.getByText("29/12 · “abre como rascunho”")).toBeTruthy();

  fireEvent.click(dialog.getByRole("button", { name: "Guardar: Abra o PR como rascunho" }));
  await waitFor(() => expect(rows(dialog)).toEqual(["Abra o PR como rascunho30/12 · Sugerida por um agent"]));
  expect(calls.accept).toHaveBeenCalledWith("s1", {});

  fireEvent.click(dialog.getByRole("button", { name: "Não guardar: Não crie dependência nova" }));
  await waitFor(() => expect(dialog.queryByRole("heading", { name: "O que você repete" })).toBeNull());
  expect(calls.dismiss).toHaveBeenCalledWith("s2");
});

test("muda e esquece uma regra, e o desfazer a devolve ao mesmo dono, com a origem", async () => {
  const calls = daemon({ rules: [rule("a", "Responda curto", project, { said: "responde curto", task_id: conversation.id })] });
  const { dialog, client } = await openMemory();
  // A lista se relê, e a linha sai da tela, antes de o daemon responder.
  calls.beforeRemoveReplies(async () => {
    await client.invalidateQueries({ queryKey: ["agent-preferences"] });
    await new Promise((resolve) => setTimeout(resolve, 20));
  });
  await waitFor(() => expect(owners(dialog)).toContain("meu app1"));
  choose(dialog, /^meu app/);

  fireEvent.click(dialog.getByRole("button", { name: "Editar a regra: Responda curto" }));
  fireEvent.change(dialog.getByRole("textbox", { name: "Texto da regra" }), { target: { value: "Responda em poucas linhas" } });
  fireEvent.click(dialog.getByRole("button", { name: "Guardar" }));
  await waitFor(() => expect(rows(dialog)[0]).toContain("Responda em poucas linhas"));
  expect(calls.edit).toHaveBeenCalledWith("a", { text: "Responda em poucas linhas" });

  fireEvent.click(await dialog.findByRole("button", { name: "Esquecer a regra: Responda em poucas linhas" }));
  await waitFor(() => expect(dialog.queryByRole("list", { name: "Regras guardadas" })).toBeNull());
  expect(calls.remove).toHaveBeenCalledWith("a");
  // O dono escolhido continua na tela, sem nada.
  expect(owners(dialog)).toContain("meu app0");
  expect(await screen.findByText("Esquecida. Não vai para mais nenhuma conversa.")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Desfazer" }));
  await waitFor(() => expect(rows(dialog)[0]).toContain("Responda em poucas linhas"));
  expect(calls.add).toHaveBeenCalledWith({ text: "Responda em poucas linhas", owner: project, said: "responde curto", task_id: conversation.id });
});

test("com 20 regras o dono não recebe outra", async () => {
  daemon({
    rules: Array.from({ length: 20 }, (_, at) => rule(`r${at}`, `Regra ${at}`)),
    suggestions: [suggestion("s1", "Abra o PR como rascunho"), suggestion("s2", "Rode o lint", project)],
  });
  const { dialog } = await openMemory();
  expect(await dialog.findByText("Limite de 20 regras. Esqueça uma para guardar outra.")).toBeTruthy();
  expect(dialog.queryByRole("button", { name: "Escrever uma regra" })).toBeNull();
  expect(dialog.getByRole("button", { name: "Guardar: Abra o PR como rascunho" })).toHaveProperty("disabled", true);
  // O limite é por dono.
  choose(dialog, /^meu app/);
  expect(dialog.getByRole("button", { name: "Guardar: Rode o lint" })).toHaveProperty("disabled", false);
  expect(dialog.getByRole("button", { name: "Escrever uma regra" })).toBeTruthy();
});

test("as chaves da conversa gravam no daemon", async () => {
  const calls = daemon();
  const { dialog } = await openMemory();
  const toggle = (name: string) => dialog.getByRole("switch", { name });
  await waitFor(() => expect(toggle("Começar sabendo").getAttribute("aria-checked")).toBe("true"));
  fireEvent.click(toggle("Começar sabendo"));
  await waitFor(() => expect(calls.settings).toHaveBeenCalledWith({ start: false, suggestions: true }));
  await waitFor(() => expect(toggle("Começar sabendo").getAttribute("aria-checked")).toBe("false"));
  fireEvent.click(toggle("Sugestões dos agents"));
  await waitFor(() => expect(calls.settings).toHaveBeenCalledWith({ start: false, suggestions: false }));
});

test("procurar o que se repete abre uma conversa com o Assistente e fecha as Configurações", async () => {
  daemon();
  const preset = { id: "preset-assistente", name: "Assistente", agent: "codex", model: null, autonomy: "full" } as unknown as Preset;
  const open = vi.spyOn(api, "openAssistant").mockResolvedValue({ preset, cwd: "/dados/assistant", settings: { level: "full", actions_per_hour: 30 } });
  const submit = vi.spyOn(api, "submit").mockResolvedValue({ ...conversation, meta: { "assistant.role": "conversation" } });
  const { dialog, router } = await openMemory();
  fireEvent.click(await dialog.findByRole("button", { name: "Procurar o que eu repito" }));
  await waitFor(() => expect(router.state.location.pathname).toBe(`/chat/${conversation.id}`));
  expect(open).toHaveBeenCalledWith({ agent: "claude_code" });
  expect(submit.mock.calls[0]![0]).toMatchObject({
    agent: "codex", cwd: "/dados/assistant", autonomy: "full", preset_id: "preset-assistente", chat: true, meta: { "assistant.role": "conversation" },
  });
  expect(submit.mock.calls[0]![0].prompt).toContain("ache o que eu repito");
  expect(screen.queryByRole("dialog", { name: "Configurações" })).toBeNull();
});

test("a busca e o nome antigo da aba levam à Memória", () => {
  for (const query of ["memória", "preferências agents", "começar sabendo"]) {
    expect(searchSettings(query, i18n.getFixedT("pt-BR")).map((def) => def.id), query).toContain("memory");
  }
  expect(resolveSettingsView("memory")).toBe("memory");
});
