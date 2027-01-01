import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, renderHook } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { api } from "@/api";
import { useDeleteBot } from "./bots";
import { keys } from "./cache";
import { useDeletePreset } from "./presets";

test("apagar um bot ou um preset relê os agendamentos que o daemon mudou junto", async () => {
  vi.spyOn(api, "deleteBot").mockResolvedValue(undefined as never);
  vi.spyOn(api, "deletePreset").mockResolvedValue(undefined as never);
  for (const useDelete of [useDeleteBot, useDeletePreset]) {
    const qc = new QueryClient();
    qc.setQueryData(keys.schedules, []);
    const { result } = renderHook(() => useDelete(), {
      wrapper: ({ children }) => <QueryClientProvider client={qc}>{children}</QueryClientProvider>,
    });
    await act(() => result.current.mutateAsync("x"));
    expect(qc.getQueryState(keys.schedules)?.isInvalidated).toBe(true);
  }
});
