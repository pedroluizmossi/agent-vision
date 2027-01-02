import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import i18n from "@/lib/i18n";
import { api, type BenchmarkSnapshot, type Provider } from "@/api";
import official from "@/bindings/providers.json";
import { finishedJob } from "@/test/fixtures";
import { ModelFields } from "@/components/ModelFields";
import { BenchmarksPanel } from "@/components/settings/BenchmarksPanel";
import { UsageHistoryActions } from "@/components/UsageHistoryActions";
import { UsageTable } from "@/components/UsageTable";
import { UserSettingsContext } from "@/lib/settings-context";
import { DEFAULT_SETTINGS, type UserSettings } from "@/lib/user-settings";

function renderWithProviders(ui: React.ReactNode, overrides: Partial<UserSettings> = {}) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const settings: UserSettings = { ...DEFAULT_SETTINGS, ...overrides };
  return render(
    <QueryClientProvider client={client}>
      <UserSettingsContext.Provider value={settings}>{ui}</UserSettingsContext.Provider>
    </QueryClientProvider>,
  );
}

const CACHED_SNAPSHOT: BenchmarkSnapshot = {
  provider: "artificial-analysis",
  sources: ["artificial-analysis"],
  takes_key: true,
  key_configured: true,
  ttl_hours: 24,
  stale: false,
  cache: {
    fetched_at: "2026-11-29T18:00:00Z",
    provider: "artificial-analysis",
    config: "",
    models: [
      {
        slug: "claude-opus-5-5",
        name: "Claude Opus 5.5",
        creator: "Anthropic",
        release_date: "2026-08-18",
        intelligence_index: 61,
        engineering_index: 58.2,
        index_cost_usd: 3000,
        index_cost_per_task_usd: 1.25,
        finance_index: 47.5,
        tokens_per_second: 92,
        ttft_seconds: 1.1,
        ttfa_seconds: 27.2,
        price: { input: 4, output: 20, cached: 0.4, cache_write: null },
      },
      {
        slug: "claude-sonnet-5-5",
        name: "Claude Sonnet 5.5",
        creator: "Anthropic",
        intelligence_index: 59.5,
        index_cost_usd: 900,
      },
    ],
    truncated: false,
  },
};

const ARTIFICIAL_ANALYSIS: Provider = {
  ...(official as Provider[])[0]!,
  id: "artificial-analysis",
  plugin: "artificial-analysis",
  label: "Artificial Analysis",
  capabilities: ["models"],
  enabled: true,
  models: { site: "https://artificialanalysis.ai", keys: "https://artificialanalysis.ai/data-api" },
};

beforeEach(async () => {
  await i18n.changeLanguage("pt-BR");
  vi.spyOn(api, "providers").mockResolvedValue([...(official as Provider[]), ARTIFICIAL_ANALYSIS]);
  vi.spyOn(api, "plugins").mockResolvedValue([]);
});

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
});

test("o painel do Artificial Analysis salva a chave, atualiza o cache e mostra atribuição", async () => {
  let state: BenchmarkSnapshot = {
    provider: "artificial-analysis",
    sources: ["artificial-analysis"],
    takes_key: true,
    key_configured: false,
    ttl_hours: 24,
    stale: false,
    cache: null,
  };
  vi.spyOn(api, "benchmarks").mockImplementation(async () => state);
  const saveKey = vi.spyOn(api, "saveBenchmarkKey").mockImplementation(async () => {
    state = { ...state, key_configured: true };
    return { key_configured: true };
  });
  const refresh = vi.spyOn(api, "refreshBenchmarks").mockImplementation(async () => {
    state = CACHED_SNAPSHOT;
    return finishedJob("benchmarks.refresh", { models: CACHED_SNAPSHOT.cache?.models.length ?? 0 });
  });

  renderWithProviders(<BenchmarksPanel />);

  expect(await screen.findByText(/Nenhum benchmark em cache ainda/)).toBeTruthy();
  const refreshBtn = screen.getByRole("button", { name: "Atualizar benchmarks" }) as HTMLButtonElement;
  expect(refreshBtn.disabled).toBe(true);

  fireEvent.change(screen.getByPlaceholderText("Cole a sua chave"), { target: { value: "aa_teste_123" } });
  fireEvent.click(screen.getByRole("button", { name: "Salvar chave" }));

  await waitFor(() => expect(saveKey).toHaveBeenCalledWith("aa_teste_123"));
  await waitFor(() => expect((screen.getByRole("button", { name: "Atualizar benchmarks" }) as HTMLButtonElement).disabled).toBe(false));

  fireEvent.click(screen.getByRole("button", { name: "Atualizar benchmarks" }));
  await waitFor(() => expect(refresh).toHaveBeenCalledTimes(1));
  expect(await screen.findByText(/2 modelos em cache/)).toBeTruthy();
  // Índices no formato do idioma, com o custo de rodar o índice.
  expect(screen.getByText("61,0")).toBeTruthy();
  expect(screen.getByText("58,2")).toBeTruthy();
  expect(screen.getByText(/3\.000,00/)).toBeTruthy();
  // Custo por tarefa, tempo até o primeiro token e índices por área.
  expect(screen.getByText(/1,25/)).toBeTruthy();
  expect(screen.getByText("1,1 s")).toBeTruthy();
  expect(screen.getAllByText("Finanças 47,5").length).toBeGreaterThan(0);
  expect(screen.getByRole("button", { name: "Artificial Analysis" })).toBeTruthy();
});

test("o seletor de modelos mostra índices, velocidade, preço, atribuição e uma alternativa mais barata", async () => {
  vi.spyOn(api, "models").mockResolvedValue([
    { id: "opus", name: "Opus 5.5", description: "Modelo principal", provider: null, default: true, efforts: ["low", "high"], default_effort: "high" },
    { id: "sonnet", name: "Sonnet 5.5", description: null, provider: null, default: false, efforts: [], default_effort: null },
  ]);
  vi.spyOn(api, "benchmarks").mockResolvedValue(CACHED_SNAPSHOT);

  renderWithProviders(
    <ModelFields
      agent="claude_code"
      enabled
      model="opus"
      effort={null}
      onModelChange={() => {}}
      onEffortChange={() => {}}
    />,
  );

  expect(await screen.findByText(/Inteligência 61,0 · Engenharia 58,2 · 92 tok\/s · resposta em 27 s · US\$\s?4\/US\$\s?20 \/1M/)).toBeTruthy();
  expect(screen.getByText(/lançado em 18 de ago\. de 2026/)).toBeTruthy();
  expect(screen.getByText(/Artificial Analysis/)).toBeTruthy();
  expect(screen.getByText("Índice parecido e 70% mais barato de rodar: Sonnet 5.5 (59,5).")).toBeTruthy();
});

test("a tabela de uso por modelo mostra a coluna Inteligência, sugere o modelo mais barato e respeita a preferência", async () => {
  vi.spyOn(api, "benchmarks").mockResolvedValue(CACHED_SNAPSHOT);

  const tableProps = {
    groups: [{
      key: "claude-opus-5-5",
      label: "claude-opus-5-5",
      series: 0,
      color: "var(--brand-anthropic)",
      tasks: 3,
      failed: 0,
      cost: 1.5,
      estimated: 0,
      apiEquivalent: 0,
      tokensIn: 10000,
      tokensOut: 2000,
      unpricedTokens: 0,
      duration: 120,
    }, {
      key: "claude-sonnet-5-5",
      label: "claude-sonnet-5-5",
      series: 1,
      color: "var(--brand-anthropic)",
      tasks: 1,
      failed: 0,
      cost: 0.1,
      estimated: 0,
      apiEquivalent: 0,
      tokensIn: 1000,
      tokensOut: 200,
      unpricedTokens: 0,
      duration: 20,
    }],
    totals: {
      tasks: 3, failed: 0, cost: 1.5, estimated: 0, apiEquivalent: 0,
      tokensIn: 10000, tokensOut: 2000, unpricedTokens: 0, duration: 120,
    },
    group: "model" as const,
    metric: "cost" as const,
    period: 30 as const,
    countLabel: "Tarefas",
    showFailures: true,
    linkTasks: false,
    focus: null,
    onFocus: () => {},
    label: (_k: string, text: string) => text,
  };

  const first = renderWithProviders(<UsageTable {...tableProps} />);
  expect(await screen.findByRole("button", { name: "Inteligência" })).toBeTruthy();
  expect(screen.getByText("61,0")).toBeTruthy();
  expect(screen.getByText(
    "claude-sonnet-5-5 tem índice parecido com o de claude-opus-5-5 (59,5 contra 61,0) e custa 70% menos para rodar o mesmo índice.",
  )).toBeTruthy();
  expect(screen.getByRole("button", { name: "Artificial Analysis" })).toBeTruthy();
  first.unmount();

  renderWithProviders(<UsageTable {...tableProps} />, { showModelBenchmarks: false });
  expect(screen.queryByRole("button", { name: "Inteligência" })).toBeNull();
});

test("recalcular histórico pede confirmação antes de chamar o daemon e mostra o resumo", async () => {
  vi.spyOn(api, "usageHistorySummary").mockResolvedValue({
    coverage: [],
    work: [],
    deliveries: {
      completed_executions: 0, spent_usd: null, api_equivalent_usd: null,
      unpriced_observations: 0, attempts_without_usage: 0,
      failed_spent_usd: null, cancelled_spent_usd: null, retry_spent_usd: null,
      accepted_work_items: 0, accepted_spent_usd: null, accepted_api_equivalent_usd: null,
      accepted_without_usage: 0, accepted_unpriced_observations: 0,
    },
    by_origin: [],
  });
  const recalc = vi.spyOn(api, "recalculateUsageHistory").mockResolvedValue(finishedJob("usage.recalculate", {
    updated: 12,
    reclassified: 10,
    repriced: 2,
  }));

  renderWithProviders(<UsageHistoryActions source="all" days={30} />);

  fireEvent.click(await screen.findByRole("button", { name: "Recalcular histórico de uso" }));
  expect(recalc).not.toHaveBeenCalled();

  fireEvent.click(await screen.findByRole("button", { name: "Confirmar recálculo" }));
  await waitFor(() => expect(recalc).toHaveBeenCalledTimes(1));
  expect(await screen.findByText(/12 registros atualizados \(10 reclassificados como assinatura, 2 precificados\)/)).toBeTruthy();
});
