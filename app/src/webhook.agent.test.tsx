import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { ApiError, api, type WebhookSettings } from "@/api";
import { WebhookSettings as WebhookPanel } from "@/components/WebhookSettings";
import i18n from "@/lib/i18n";
import { createAppRouter } from "@/router";
import { taskCountsDefaults } from "@/test/fixtures";

const initial: WebhookSettings = {
  enabled: false, url: "", format: "json", completed: true, failed: true, cancelled: false, review: true, subtasks: false,
};

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("webhook é testado com o rascunho e salvo no daemon", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([{ id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" }]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "sessions").mockResolvedValue({ sessions: [], unreadable: 0 });
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "webhook").mockResolvedValue(initial);
  const test = vi.spyOn(api, "testWebhook")
    .mockRejectedValueOnce(new ApiError("o webhook respondeu 404 Not Found", 502))
    .mockResolvedValue({ ok: true });
  const save = vi.spyOn(api, "saveWebhook").mockImplementation(async (s) => s);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory())} /></QueryClientProvider>);

  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Configurações" }));
  fireEvent.click(dialog.getByRole("tab", { name: "Webhooks" }));
  const webhook = within((await dialog.findByRole("heading", { name: "Webhook" })).closest("section")!);
  expect(webhook.getByRole("button", { name: "Salvar webhook" })).toHaveProperty("disabled", true);
  fireEvent.click(webhook.getByRole("checkbox", { name: "Enviar o webhook" }));
  fireEvent.change(webhook.getByRole("textbox", { name: "URL" }), { target: { value: "https://ntfy.sh/av" } });
  fireEvent.click(webhook.getByRole("radio", { name: "Texto simples (ntfy)" }));
  fireEvent.click(webhook.getByRole("checkbox", { name: "É cancelada" }));
  fireEvent.click(await webhook.findByRole("checkbox", { name: "meu app" }));
  fireEvent.change(webhook.getByRole("textbox", { name: "Só tarefas com estas etiquetas" }), { target: { value: "urgente, release" } });

  fireEvent.click(webhook.getByRole("button", { name: "Enviar teste" }));
  expect((await webhook.findByRole("alert")).textContent).toContain("404");
  fireEvent.click(webhook.getByRole("button", { name: "Enviar teste" }));
  expect(await webhook.findByText("Teste enviado: confira o destino.")).toBeTruthy();
  const expected = { ...initial, enabled: true, url: "https://ntfy.sh/av", format: "text", cancelled: true, projects: ["/projetos/meu app"], labels: ["urgente", "release"] };
  expect(test).toHaveBeenLastCalledWith(expected);

  fireEvent.click(webhook.getByRole("button", { name: "Salvar webhook" }));
  await waitFor(() => expect(save).toHaveBeenCalledWith(expected));
  expect(await webhook.findByText("Webhook salvo.")).toBeTruthy();
});

test("as etiquetas do webhook aceitam vírgula e espaço enquanto se digita", async () => {
  await i18n.changeLanguage("pt-BR");
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "webhook").mockResolvedValue({ ...initial, enabled: true, url: "https://ntfy.sh/av" });
  const save = vi.spyOn(api, "saveWebhook").mockImplementation(async (s) => s);
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><WebhookPanel /></QueryClientProvider>);
  const field = await screen.findByRole<HTMLInputElement>("textbox", { name: "Só tarefas com estas etiquetas" });
  for (const key of "bug, em análise,") fireEvent.change(field, { target: { value: field.value + key } });
  expect(field.value).toBe("bug, em análise,");
  fireEvent.click(screen.getByRole("button", { name: "Salvar webhook" }));
  await waitFor(() => expect(save).toHaveBeenCalledWith(expect.objectContaining({ labels: ["bug", "em análise"] })));
  // Salvo, o campo mostra o que ficou guardado.
  await waitFor(() => expect(field.value).toBe("bug, em análise"));
});
