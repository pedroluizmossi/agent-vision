import { render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, expect, test, vi } from "vitest";
import { api } from "@/api";
import { EstimateHint } from "@/components/EstimateHint";
import i18n from "@/lib/i18n";

afterEach(() => vi.restoreAllMocks());

test("avisa quando o tempo máximo fica abaixo da duração típica", async () => {
  await i18n.changeLanguage("pt-BR");
  vi.spyOn(api, "estimate").mockResolvedValue({
    basis: "agent", samples: 18, cost_p50: 0.4, cost_p90: 1.2, duration_p50_s: 180, duration_p90_s: 1200, success_rate: 0.9,
  } as never);
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><EstimateHint enabled timeoutSecs={900} query={{ agent: "codex", model: null, preset_id: null, project: null }} /></QueryClientProvider>);
  expect(await screen.findByText(/^O tempo máximo pode cortar a tarefa: parecidas levaram até 20\s?min/)).toBeTruthy();
});
