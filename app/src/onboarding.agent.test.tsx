import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api } from "@/api";
import { createAppRouter } from "@/router";

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function setup() {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 0, completed: 0, failed: 0, cancelled: 0, review: 0 });
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "sessions").mockResolvedValue({ sessions: [], unreadable: 0 });
  vi.spyOn(api, "usage").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "codex", label: "Codex", binary: "codex", path: "/bin/codex", available: true },
  ]);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory())} /></QueryClientProvider>);
}

test("o guia de primeiro uso mostra os passos e abre o cadastro de projeto", async () => {
  setup();
  const guide = within((await screen.findByRole("heading", { name: "Primeiros passos" })).closest("section")!);
  await waitFor(() => expect(guide.getByText("CLIs encontradas: Codex.")).toBeTruthy());
  fireEvent.click(guide.getByRole("button", { name: "Cadastrar a pasta" }));
  expect(await screen.findByRole("dialog", { name: /Adicionar projeto/ })).toBeTruthy();
});

test("esconder o guia vale para as próximas aberturas", async () => {
  setup();
  const guide = within((await screen.findByRole("heading", { name: "Primeiros passos" })).closest("section")!);
  fireEvent.click(guide.getByRole("button", { name: "Esconder o guia" }));
  await waitFor(() => expect(screen.queryByRole("heading", { name: "Primeiros passos" })).toBeNull());
  expect(localStorage.getItem("av.onboardingHidden")).toBe("true");
});
