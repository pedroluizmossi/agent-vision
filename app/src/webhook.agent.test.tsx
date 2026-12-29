import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import schema from "../../crates/official-plugins/webhook/settings.schema.json";
import { api, type PluginSettingField } from "@/api";
import { PluginConfigForm } from "@/components/settings/PluginConfigForm";
import i18n from "@/lib/i18n";

const fields = schema.fields as PluginSettingField[];
const defaults = Object.fromEntries(fields.map((field) => [field.key, field.default]));

beforeEach(async () => {
  await i18n.changeLanguage("pt-BR");
  vi.spyOn(api, "projects").mockResolvedValue([{ id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" }]);
});

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
});

function show(values: Record<string, unknown>) {
  vi.spyOn(api, "pluginConfig").mockResolvedValue({ schema: { fields }, values });
  const save = vi.spyOn(api, "savePluginConfig").mockImplementation(async (_, saved) => ({ schema: { fields }, values: saved }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><PluginConfigForm id="webhook" name="Webhook" active provider="webhook" /></QueryClientProvider>);
  return save;
}

const saveButton = () => screen.getByRole<HTMLButtonElement>("button", { name: "Salvar" });

test("o webhook é testado com o rascunho e salvo como configuração do plugin", async () => {
  const save = show(defaults);
  const tested = vi.spyOn(api, "testProvider")
    .mockRejectedValueOnce(new Error("o webhook respondeu 404"))
    .mockResolvedValue({ account: null, items: null, note: "Mandei um aviso de exemplo." });
  fireEvent.click(await screen.findByRole("switch", { name: "Mandar avisos" }));
  fireEvent.change(screen.getByRole("textbox", { name: "URL" }), { target: { value: "https://ntfy.sh/av" } });
  fireEvent.click(await screen.findByRole("checkbox", { name: "meu app" }));
  fireEvent.change(screen.getByRole("textbox", { name: "Só tarefas com estas etiquetas" }), { target: { value: "urgente, release" } });

  const test = screen.getByRole("button", { name: /Testar conexão/ });
  fireEvent.click(test);
  expect((await screen.findByRole("alert")).textContent).toContain("404");
  fireEvent.click(test);
  expect(await screen.findByText(/Mandei um aviso de exemplo/)).toBeTruthy();
  const expected = { ...defaults, enabled: true, url: "https://ntfy.sh/av", projects: ["p1"], labels: ["urgente", "release"] };
  expect(tested).toHaveBeenLastCalledWith("webhook", expected);
  fireEvent.click(saveButton());
  await waitFor(() => expect(save).toHaveBeenCalledWith("webhook", expected));
});

test("as etiquetas aceitam vírgula e espaço enquanto se digita", async () => {
  const save = show({ ...defaults, enabled: true, url: "https://ntfy.sh/av" });
  const field = await screen.findByRole<HTMLInputElement>("textbox", { name: "Só tarefas com estas etiquetas" });
  for (const key of "bug, em análise,") fireEvent.change(field, { target: { value: field.value + key } });
  expect(field.value).toBe("bug, em análise,");
  fireEvent.click(saveButton());
  await waitFor(() => expect(save).toHaveBeenCalledWith("webhook", expect.objectContaining({ labels: ["bug", "em análise"] })));
  fireEvent.blur(field);
  await waitFor(() => expect(field.value).toBe("bug, em análise"));
});

test("o projeto apagado continua marcado, para o filtro não virar todos", async () => {
  const save = show({ ...defaults, projects: ["sumiu"] });
  const gone = await screen.findByRole("checkbox", { name: "1 projeto que não existe mais" });
  expect(gone.getAttribute("aria-checked")).toBe("true");
  fireEvent.click(screen.getByRole("checkbox", { name: "meu app" }));
  fireEvent.click(saveButton());
  await waitFor(() => expect(save).toHaveBeenCalledWith("webhook", expect.objectContaining({ projects: ["sumiu", "p1"] })));
});
