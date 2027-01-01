import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type Preference } from "@/api";
import { Notifications } from "@/components/Notifications";
import { AgentPreferencesPanel } from "@/components/settings/AgentPreferencesPanel";
import i18n from "@/lib/i18n";
import { searchSettings } from "@/lib/settings-registry";

const preference = (id: string, text: string, source: Preference["source"] = "user"): Preference =>
  ({ id, text, source, created_at: "2026-12-30T12:00:00Z" });

/** O daemon de mentira: guarda, muda e apaga por item. */
function daemon(list: Preference[]) {
  let saved = list;
  vi.spyOn(api, "preferences").mockImplementation(async () => saved);
  return {
    add: vi.spyOn(api, "addPreference").mockImplementation(async (text) => {
      const made = preference(`n${saved.length}`, text.trim());
      saved = [...saved, made];
      return made;
    }),
    edit: vi.spyOn(api, "editPreference").mockImplementation(async (id, text) => {
      saved = saved.map((p) => (p.id === id ? { ...p, text } : p));
      return saved.find((p) => p.id === id)!;
    }),
    remove: vi.spyOn(api, "removePreference").mockImplementation(async (id) => {
      saved = saved.filter((p) => p.id !== id);
    }),
  };
}

const show = () => render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}><AgentPreferencesPanel /><Notifications /></QueryClientProvider>);
const items = () => within(screen.getByRole("list", { name: "Preferências guardadas" })).getAllByRole("listitem").map((li) => li.textContent);

beforeEach(() => i18n.changeLanguage("pt-BR"));
afterEach(() => vi.restoreAllMocks());

test("guarda, muda e apaga, com desfazer", async () => {
  const calls = daemon([]);
  show();
  expect(await screen.findByText(/^Nenhuma ainda\./)).toBeTruthy();
  const field = screen.getByRole("textbox", { name: "Nova preferência" }) as HTMLInputElement;
  const add = screen.getByRole("button", { name: "Adicionar" });
  expect(add).toHaveProperty("disabled", true);
  fireEvent.change(field, { target: { value: "PR com imagens" } });
  fireEvent.click(add);
  await waitFor(() => expect(items()).toEqual(["PR com imagens"]));
  expect(field.value).toBe("");
  expect(screen.getByText("1 de 20")).toBeTruthy();

  fireEvent.click(screen.getByRole("button", { name: "Editar a preferência: PR com imagens" }));
  fireEvent.change(screen.getByRole("textbox", { name: "Texto da preferência" }), { target: { value: "PR sempre com imagens" } });
  fireEvent.click(screen.getByRole("button", { name: "Salvar" }));
  await waitFor(() => expect(items()).toEqual(["PR sempre com imagens"]));
  expect(calls.edit).toHaveBeenCalledWith("n0", "PR sempre com imagens");

  fireEvent.click(screen.getByRole("button", { name: "Apagar a preferência: PR sempre com imagens" }));
  await waitFor(() => expect(screen.queryByRole("list", { name: "Preferências guardadas" })).toBeNull());
  expect(calls.remove).toHaveBeenCalledWith("n0");
  expect(await screen.findByText("Preferência apagada")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Desfazer" }));
  await waitFor(() => expect(items()).toEqual(["PR sempre com imagens"]));
});

test("a recusa do daemon aparece no campo e o texto fica; o Esc só fecha a edição", async () => {
  const calls = daemon([preference("a", "Responda em português", "assistant")]);
  calls.add.mockRejectedValue(new Error("o texto parece ter uma senha ou um token"));
  const outside = vi.fn();
  document.addEventListener("keydown", outside);
  show();
  expect(await screen.findByText(/^Proposta pelo Assistente e aprovada por você em /)).toBeTruthy();
  const field = screen.getByRole("textbox", { name: "Nova preferência" }) as HTMLInputElement;
  fireEvent.change(field, { target: { value: "Use a senha 123" } });
  fireEvent.click(screen.getByRole("button", { name: "Adicionar" }));
  expect(await screen.findByText("o texto parece ter uma senha ou um token")).toBeTruthy();
  expect(field.value).toBe("Use a senha 123");

  fireEvent.click(screen.getByRole("button", { name: "Editar a preferência: Responda em português" }));
  fireEvent.keyDown(screen.getByRole("textbox", { name: "Texto da preferência" }), { key: "Escape" });
  expect(items()[0]).toContain("Responda em português");
  expect(outside).not.toHaveBeenCalled();
  expect(calls.edit).not.toHaveBeenCalled();
  document.removeEventListener("keydown", outside);
});

test("cheia, a lista não recebe outra, e a busca das configurações a acha", async () => {
  daemon(Array.from({ length: 20 }, (_, at) => preference(`p${at}`, `Regra ${at}`)));
  show();
  expect(await screen.findByText("20 de 20")).toBeTruthy();
  expect(screen.getByRole("textbox", { name: "Nova preferência" })).toHaveProperty("disabled", true);
  expect(searchSettings("preferências agents", i18n.getFixedT("pt-BR")).map((def) => def.id)).toContain("agentPreferences");
});

test("se o daemon recusa o desfazer, a tela avisa em vez de perder a preferência calada", async () => {
  const calls = daemon([preference("a", "Responda em português")]);
  calls.add.mockRejectedValue(new Error("a lista está cheia"));
  show();
  fireEvent.click(await screen.findByRole("button", { name: "Apagar a preferência: Responda em português" }));
  fireEvent.click(await screen.findByRole("button", { name: "Desfazer" }));
  expect(await screen.findByText("Não deu para recuperar a preferência")).toBeTruthy();
  expect(screen.getByText("a lista está cheia")).toBeTruthy();
});
