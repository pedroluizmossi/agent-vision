import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api } from "@/api";
import { createAppRouter } from "@/router";
import { sessionDefaults } from "@/test/fixtures";

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("a sessão local exporta a conversa em Markdown", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 0, completed: 0, failed: 0, cancelled: 0, review: 0 });
  vi.spyOn(api, "projects").mockResolvedValue([{ id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" }]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "sessions").mockResolvedValue({
    sessions: [{ ...sessionDefaults, agent: "codex", id: "s-local", title: "Ajustar o CSS", cwd: "/projetos/meu app", updated_at_ms: Date.now(), archived: false }],
    unreadable: 0,
  });
  vi.spyOn(api, "sessionConversation").mockResolvedValue([
    { type: "user_message", text: "ajuste o botão", ts: null },
    { type: "message", text: "Feito.", ts: null },
  ] as never);
  const writeText = vi.fn().mockResolvedValue(undefined);
  Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: ["/sessions/codex/s-local"] }))} /></QueryClientProvider>);
  fireEvent.click(await screen.findByRole("button", { name: "Exportar" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Copiar como Markdown" }));
  await waitFor(() => expect(writeText).toHaveBeenCalled());
  const md = writeText.mock.calls[0][0] as string;
  expect(md).toContain("# Ajustar o CSS");
  expect(md).toContain("## Você\n\najuste o botão");
  expect(md).toContain("## Codex\n\nFeito.");
});
