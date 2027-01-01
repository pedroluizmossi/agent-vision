import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api } from "@/api";
import { createAppRouter } from "@/router";
import { taskCountsDefaults } from "@/test/fixtures";

const screenState = vi.hoisted(() => ({ broken: true }));
vi.mock("@/components/SearchView", () => ({
  SearchView: ({ q }: { q: string }) => {
    if (screenState.broken) throw new Error("quebrou");
    return <p>Resultados de {q.trim()}</p>;
  },
}));

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("a tela que quebrou volta com Tentar de novo, sem recarregar o app", async () => {
  vi.spyOn(console, "error").mockImplementation(() => {});
  vi.spyOn(console, "warn").mockImplementation(() => {});
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: ["/search?q=404"] }))} /></QueryClientProvider>);
  expect((await screen.findByText("Algo deu errado.")).getAttribute("role")).toBe("alert");
  screenState.broken = false;
  fireEvent.click(screen.getByRole("button", { name: "Tentar de novo" }));
  // O número escrito à mão no endereço também é texto a buscar.
  expect(await screen.findByText("Resultados de 404")).toBeTruthy();
  await waitFor(() => expect(screen.queryByText("Algo deu errado.")).toBeNull());
});
