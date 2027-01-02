import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type AgentHelpers } from "@/api";
import { SETTINGS_PANELS } from "@/components/settings/panels";
import i18n from "@/lib/i18n";
import { searchSettings } from "@/lib/settings-registry";

const defaults: AgentHelpers = { turn_notes: true, resume_on_limit: false, suggest_tasks: true, wrap_up: true, shorten_references: false, shorten_references_at: 80 };
const show = () => render(<QueryClientProvider client={new QueryClient()}>{SETTINGS_PANELS.agentHelpers!({})}</QueryClientProvider>);
const LIMIT = "Continuar quando o limite do plano renovar";
const checked = (name: string) => screen.getByRole("switch", { name }).getAttribute("aria-checked");

beforeEach(() => i18n.changeLanguage("pt-BR"));
afterEach(() => vi.restoreAllMocks());

test("cada chave salva só a opção dela, e a volta do limite nasce desligada", async () => {
  vi.spyOn(api, "agentHelpers").mockResolvedValue(defaults);
  const save = vi.spyOn(api, "saveAgentHelpers").mockImplementation(async (change) => ({ ...defaults, ...change }));
  show();
  await waitFor(() => expect(checked("Deixar o agent sugerir tarefas")).toBe("true"));
  expect(checked(LIMIT)).toBe("false");
  fireEvent.click(screen.getByRole("switch", { name: LIMIT }));
  await waitFor(() => expect(checked(LIMIT)).toBe("true"));
  expect(save).toHaveBeenCalledWith({ resume_on_limit: true });
});

test("a gravação que falhou aparece", async () => {
  vi.spyOn(api, "agentHelpers").mockResolvedValue(defaults);
  vi.spyOn(api, "saveAgentHelpers").mockRejectedValue(new Error("banco ocupado"));
  show();
  await waitFor(() => expect(checked("Deixar o agent sugerir tarefas")).toBe("true"));
  fireEvent.click(screen.getByRole("switch", { name: LIMIT }));
  expect((await screen.findByRole("alert")).textContent).toBe("banco ocupado");
});

test("a busca acha as ajudas por limite e por sugestão", () => {
  for (const word of ["limite plano", "sugestão"]) {
    expect(searchSettings(word, i18n.getFixedT("pt-BR")).map((s) => s.id)).toContain("agentHelpers");
  }
});

test("encurtar referências nasce desligado, e a porcentagem só aparece ligada e dentro dos limites", async () => {
  vi.spyOn(api, "agentHelpers").mockResolvedValue(defaults);
  let current = defaults;
  const save = vi.spyOn(api, "saveAgentHelpers").mockImplementation(async (change) => (current = { ...current, ...change }));
  show();
  const SHORTEN = "Encurtar referências com o contexto quase cheio";
  const AT = "Encurtar a partir de quantos % do contexto";
  await waitFor(() => expect(checked("Deixar o agent sugerir tarefas")).toBe("true"));
  expect(checked(SHORTEN)).toBe("false");
  expect(screen.queryByRole("spinbutton", { name: AT })).toBeNull();
  fireEvent.click(screen.getByRole("switch", { name: SHORTEN }));
  const field = await screen.findByRole<HTMLInputElement>("spinbutton", { name: AT });
  expect(field.value).toBe("80");
  fireEvent.change(field, { target: { value: "20" } });
  fireEvent.blur(field);
  expect(field.value).toBe("80");
  fireEvent.change(field, { target: { value: "70" } });
  fireEvent.blur(field);
  await waitFor(() => expect(save).toHaveBeenLastCalledWith({ shorten_references_at: 70 }));
  expect(save).toHaveBeenCalledTimes(2);
  expect(searchSettings("encurtar referências", i18n.getFixedT("pt-BR")).map((s) => s.id)).toContain("agentHelpers");
});
