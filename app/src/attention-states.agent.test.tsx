import { act, fireEvent, render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type Task } from "@/api";
import { createAppRouter } from "@/router";
import { taskCountsDefaults } from "@/test/fixtures";

const EMPTY = "Nada aguardando sua ação agora.";

beforeEach(() => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
});
afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

async function openInbox() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: ["/usage"] }))} /></QueryClientProvider>);
  fireEvent.click(await screen.findByRole("button", { name: "Aguardando você" }));
}

test("a caixa só diz que nada espera depois de receber as listas", async () => {
  let answer = (_: Task[]) => {};
  const slow = new Promise<Task[]>((resolve) => { answer = resolve; });
  vi.spyOn(api, "tasks").mockReturnValue(slow);
  await openInbox();
  expect(await screen.findByText("Conferindo o que espera você…")).toBeTruthy();
  expect(screen.queryByText(EMPTY)).toBeNull();
  await act(async () => answer([]));
  expect(await screen.findByText(EMPTY)).toBeTruthy();
});

test("a lista que falha aparece como falha, e não como caixa vazia", async () => {
  vi.spyOn(api, "tasks").mockImplementation(async (_limit, _before, filter) => {
    if (filter?.chat) throw new Error("fora do ar");
    return [];
  });
  await openInbox();
  expect(await screen.findByText("Não deu para conferir tudo o que pode esperar você: fora do ar")).toBeTruthy();
  expect(screen.queryByText(EMPTY)).toBeNull();
});

test("sem a lista de workflows, a caixa avisa que eles não foram conferidos", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "workflowRuns").mockRejectedValue(new Error("fora do ar"));
  await openInbox();
  expect(await screen.findByText("Não deu para conferir os workflows: fora do ar")).toBeTruthy();
});
