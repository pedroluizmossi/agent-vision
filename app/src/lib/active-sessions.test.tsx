import { act, render } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, expect, test, vi } from "vitest";
import { api } from "@/api";
import { useActiveSessions } from "@/lib/sessions";

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

function Wall() {
  useActiveSessions(5);
  return null;
}
function Sidebar() {
  useActiveSessions(5, { staleTime: 30_000 });
  return null;
}

/** Leituras em 5 minutos só com o mural, só com a lateral e com a lateral montada 10 s depois do mural. */
async function reads(wall: boolean, sidebar: boolean) {
  const fetched = vi.spyOn(api, "activeSessions").mockResolvedValue([]);
  fetched.mockClear();
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const ui = (late: boolean) => (
    <QueryClientProvider client={client}>{wall && <Wall />}{sidebar && (late || !wall) && <Sidebar />}</QueryClientProvider>
  );
  const view = render(ui(false));
  await act(() => vi.advanceTimersByTimeAsync(10_000));
  view.rerender(ui(true));
  await act(() => vi.advanceTimersByTimeAsync(290_000));
  view.unmount();
  return fetched.mock.calls.length;
}

test("lateral e mural juntos não leem as sessões ativas mais vezes que um só", async () => {
  vi.useFakeTimers();
  const wall = await reads(true, false);
  expect(wall).toBeGreaterThan(5);
  expect(await reads(false, true)).toBeLessThanOrEqual(wall);
  expect(await reads(true, true)).toBeLessThanOrEqual(wall);
});
