import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { ApiError, api, type BusMessage } from "@/api";
import type { ConversationEvent } from "@/lib/sessions";
import { createAppRouter } from "@/router";
import { sessionDefaults } from "@/test/fixtures";

const project = { id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" };

class FakeSocket {
  static last: FakeSocket | null = null;
  onopen: (() => void) | null = null;
  onmessage: ((m: { data: string }) => void) | null = null;
  onclose: (() => void) | null = null;
  constructor() {
    FakeSocket.last = this;
    queueMicrotask(() => this.onopen?.());
  }
  close() {}
  emit(bus: BusMessage) {
    this.onmessage?.({ data: JSON.stringify(bus) });
  }
}

const said = (text: string): ConversationEvent => ({ type: "message", text, ts: null });

beforeEach(() => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.stubGlobal("WebSocket", FakeSocket);
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 0, completed: 0, failed: 0, cancelled: 0, review: 0 });
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "sessions").mockResolvedValue({
    sessions: [{ ...sessionDefaults, agent: "codex", id: "s1", title: "Corrigir o login", cwd: "/projetos/meu app", updated_at_ms: Date.now() - 60_000, archived: false }],
    unreadable: 0,
  });
  vi.spyOn(api, "sessionStat").mockRejectedValue(new ApiError("não indexada", 404));
  vi.spyOn(api, "sessionComms").mockRejectedValue(new ApiError("sem comunicação", 404));
});

afterEach(() => {
  cleanup();
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("a tela da sessão mostra a mensagem nova quando o daemon avisa que a sessão mudou", async () => {
  const conversation = vi.spyOn(api, "sessionConversation").mockResolvedValue([said("Primeira resposta.")]);
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: ["/sessions/codex/s1"] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);

  expect(await screen.findByText("Primeira resposta.")).toBeTruthy();
  await waitFor(() => expect(FakeSocket.last).not.toBeNull());
  const calls = conversation.mock.calls.length;

  // Outra sessão mudou: a conversa aberta não é relida.
  await act(async () => FakeSocket.last!.emit({ kind: "sessions_changed", data: [{ agent: "codex", id: "outra" }] }));
  expect(conversation.mock.calls.length).toBe(calls);

  conversation.mockResolvedValue([said("Primeira resposta."), said("Segunda resposta, ao vivo.")]);
  await act(async () => FakeSocket.last!.emit({ kind: "sessions_changed", data: [{ agent: "codex", id: "s1" }] }));
  // Enquanto relê, a conversa anterior continua na tela (sem voltar para "carregando").
  expect(screen.getByText("Primeira resposta.")).toBeTruthy();
  // A mensagem que chegou com a tela aberta entra animada (cada palavra num span); a que já estava, não.
  const fresh = await screen.findByText((_, el) => el?.tagName === "P" && el.textContent === "Segunda resposta, ao vivo.");
  expect(fresh.querySelector("[data-sd-animate]")).toBeTruthy();
  expect(screen.getByText("Primeira resposta.").querySelector("[data-sd-animate]")).toBeNull();
  expect(conversation).toHaveBeenLastCalledWith("codex", "s1");
});
