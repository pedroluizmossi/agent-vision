import { useState } from "react";
import { useTranslation } from "react-i18next";
import { ExternalLinkIcon, RefreshCwIcon, Trash2Icon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Field, FieldDescription, FieldLabel, FieldLegend, FieldSet } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import type { BenchmarkTier, ModelBenchmark } from "@/api";
import { PanelBlock } from "@/components/settings/PanelBlock";
import {
  ARTIFICIAL_ANALYSIS_KEYS_URL,
  ARTIFICIAL_ANALYSIS_URL,
  useBenchmarkKey,
  useBenchmarks,
  useClearBenchmarkCache,
  useRefreshBenchmarks,
  useSaveBenchmarkSettings,
} from "@/lib/benchmarks";
import { cx } from "@/lib/cx";
import { count, dateTime, day, elapsed, money, perMillion, score } from "@/lib/format";
import { openExternal } from "@/lib/links";
import { defineControl } from "@/lib/control-actions";

const saveKeyAction = defineControl("benchmarksPanel.saveKey", "benchmarks.saveKey");
const deleteKeyAction = defineControl("benchmarksPanel.deleteKey", "benchmarks.deleteKey");
const getKeyAction = defineControl("benchmarksPanel.getKey", "benchmarks.getKey");
const clearCacheAction = defineControl("benchmarksPanel.clearCache", "benchmarks.clearCache");
const refreshingAction = defineControl("benchmarksPanel.refreshing", "benchmarks.refreshing");
const pricingAction = defineControl("benchmarksPanel.pricing", "contextMenu.actions");


/**
 * Benchmarks e preços de modelos vindos da API v2 do Artificial Analysis (opt-in, BYOK).
 * O daemon nunca busca em segundo plano: a atualização acontece só quando o usuário pede.
 */
export function BenchmarksPanel() {
  const { t } = useTranslation();
  const benchmarks = useBenchmarks(true);
  const saveSettings = useSaveBenchmarkSettings();
  const keyActions = useBenchmarkKey();
  const refresh = useRefreshBenchmarks();
  const clearCache = useClearBenchmarkCache();
  const [newKey, setNewKey] = useState("");
  const [filter, setFilter] = useState("");
  const [feedback, setFeedback] = useState<{ text: string; error?: boolean } | null>(null);

  if (benchmarks.isError) {
    return <p role="alert" className="text-failed text-sm">{t("benchmarks.loadError")}</p>;
  }
  const data = benchmarks.data;
  if (!data) {
    return <p role="status" className="av-shimmer text-muted-fg text-sm">{t("benchmarks.loading")}</p>;
  }

  const run = async (action: () => Promise<string>) => {
    setFeedback(null);
    try {
      setFeedback({ text: await action() });
    } catch (e) {
      setFeedback({ text: e instanceof Error ? e.message : t("benchmarks.actionError"), error: true });
    }
  };

  const busy = saveSettings.isPending || keyActions.save.isPending || keyActions.remove.isPending
    || refresh.isPending || clearCache.isPending;

  return (
    <PanelBlock id="settings-benchmarks" title={t("benchmarks.title")} description={t("benchmarks.description")}>
      <FieldSet className="flex flex-col gap-2">
        <FieldLegend>{t("benchmarks.tier")}</FieldLegend>
        <SegmentedControl
          aria-label={t("benchmarks.tier")}
          value={data.settings.tier}
          className="w-full"
          onValueChange={(next) => {
            if (next !== "free" && next !== "pro") return;
            if (next === data.settings.tier) return;
            void run(async () => {
              await saveSettings.mutateAsync({ tier: next as BenchmarkTier });
              return t("benchmarks.tierSaved");
            });
          }}
        >
          <SegmentedControlIndicator />
          <SegmentedControlItem value="free" className="flex-1">{t("benchmarks.tier.free")}</SegmentedControlItem>
          <SegmentedControlItem value="pro" className="flex-1">{t("benchmarks.tier.pro")}</SegmentedControlItem>
        </SegmentedControl>
        <FieldDescription>{t(`benchmarks.tierHint.${data.settings.tier}`)}</FieldDescription>
      </FieldSet>

      <Field>
        <FieldLabel>{t("benchmarks.apiKey")}</FieldLabel>
        <div className="flex min-w-0 gap-2">
          <Input
            type="password"
            autoComplete="off"
            spellCheck={false}
            placeholder={t("benchmarks.apiKeyPlaceholder")}
            value={newKey}
            onChange={(e) => setNewKey(e.currentTarget.value)}
            className="min-w-0 flex-1 font-mono"
          />
          <Button
            type="button"
            {...saveKeyAction.button(() => void run(async () => {
              await keyActions.save.mutateAsync(newKey);
              setNewKey("");
              return t("benchmarks.keySaved");
            }), { disabled: !newKey.trim() || busy })}
          >
            {t("benchmarks.saveKey")}
          </Button>
        </div>
        <FieldDescription>
          {data.key_source === "stored"
            ? t("benchmarks.keyStored")
            : data.key_source === "env"
              ? t("benchmarks.keyFromEnv")
              : t("benchmarks.keyMissing")}
        </FieldDescription>
        <div className="flex flex-wrap items-center gap-2 pt-1">
          {data.key_source === "stored" && (
            <Button
              type="button"
              {...deleteKeyAction.button(() => void run(async () => {
                await keyActions.remove.mutateAsync();
                return t("benchmarks.keyDeleted");
              }), { disabled: busy })}
            >
              {t("benchmarks.deleteKey")}
            </Button>
          )}
          <Button
            type="button"
            {...getKeyAction.button(() => void openExternal(ARTIFICIAL_ANALYSIS_KEYS_URL))}
            className="inline-flex items-center gap-1.5"
          >
            <ExternalLinkIcon aria-hidden className="size-3.5" />
            {t("benchmarks.getKey")}
          </Button>
        </div>
      </Field>

      <div className="border-line flex flex-col gap-2 border-t pt-3">
        <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
          <span className="text-muted-fg">
            {data.cache
              ? t("benchmarks.cacheStatus", {
                count: data.cache.models.length,
                formattedCount: count(data.cache.models.length),
                date: dateTime(data.cache.fetched_at),
              })
              : t("benchmarks.cacheEmpty")}
            {data.cache && data.stale && (
              <span className="text-failed ml-1.5 font-medium">· {t("benchmarks.cacheStale")}</span>
            )}
          </span>
          <div className="flex flex-wrap items-center gap-2">
            {data.cache && (
              <Button
                type="button"
                {...clearCacheAction.button(() => void run(async () => {
                  await clearCache.mutateAsync();
                  return t("benchmarks.cacheCleared");
                }), { disabled: busy })}
                className="inline-flex items-center gap-1.5"
              >
                <Trash2Icon aria-hidden className="size-3.5" />
                {t("benchmarks.clearCache")}
              </Button>
            )}
            <Button
              type="button"
              {...refreshingAction.button(() => void run(async () => {
                const job = await refresh.mutateAsync();
                const total = (job.result as { models?: number } | undefined)?.models ?? 0;
                return t("benchmarks.refreshed", { count: total, formattedCount: count(total) });
              }), { disabled: !data.key_configured || busy })}
              className="bg-primary text-primary-fg border-primary inline-flex items-center gap-1.5"
            >
              <RefreshCwIcon aria-hidden className={cx("size-3.5", refresh.isPending && "animate-spin")} />
              {refresh.isPending ? t("benchmarks.refreshing") : t("benchmarks.refresh")}
            </Button>
          </div>
        </div>

        {data.cache?.quota && (
          <p className="text-muted-fg text-xs">
            {t(data.cache.quota.reset_at ? "benchmarks.quotaReset" : "benchmarks.quota", {
              remaining: count(data.cache.quota.remaining),
              limit: count(data.cache.quota.limit),
              date: data.cache.quota.reset_at ? dateTime(data.cache.quota.reset_at) : "",
            })}
          </p>
        )}
        {data.cache?.truncated && <p role="status" className="text-failed text-xs">{t("benchmarks.truncated")}</p>}

        {feedback && (
          <p role={feedback.error ? "alert" : "status"} className={cx("text-sm", feedback.error ? "text-failed" : "text-muted-fg")}>
            {feedback.text}
          </p>
        )}

        {data.cache && data.cache.models.length > 0 && (
          <CachedModelsPreview models={data.cache.models} filter={filter} onFilterChange={setFilter} />
        )}

        <p className="text-muted-fg text-xs">
          {t("benchmarks.attributionPrefix")}{" "}
          <button
            type="button"
            {...pricingAction.button(() => void openExternal(ARTIFICIAL_ANALYSIS_URL))}
            className="text-fg hover:underline"
          >
            Artificial Analysis
          </button>
          . {t("benchmarks.attributionNote")}
        </p>
      </div>
    </PanelBlock>
  );
}

const PREVIEW_LIMIT = 20;

const DOMAINS = ["finance", "legal", "healthcare", "strategy", "economics"] as const;

/** Índices por área do Artificial Analysis que o modelo tem. */
function domains(m: ModelBenchmark): { key: (typeof DOMAINS)[number]; value: number }[] {
  return DOMAINS.flatMap((key) => {
    const value = m[`${key}_index`];
    return value != null ? [{ key, value }] : [];
  });
}

function CachedModelsPreview({
  models,
  filter,
  onFilterChange,
}: {
  models: readonly ModelBenchmark[];
  filter: string;
  onFilterChange: (value: string) => void;
}) {
  const { t } = useTranslation();
  const q = filter.trim().toLowerCase();
  const filtered = [...models]
    .filter((m) => !q || m.name.toLowerCase().includes(q) || m.slug.toLowerCase().includes(q) || (m.creator?.toLowerCase().includes(q) ?? false))
    .sort((a, b) => (b.intelligence_index ?? -1) - (a.intelligence_index ?? -1));
  const shown = filtered.slice(0, PREVIEW_LIMIT);

  return (
    <div className="flex flex-col gap-2 pt-1">
      <Input
        type="search"
        value={filter}
        onChange={(e) => onFilterChange(e.currentTarget.value)}
        placeholder={t("benchmarks.previewSearch")}
        aria-label={t("benchmarks.previewSearch")}
      />
      {shown.length === 0 ? (
        <p className="text-muted-fg text-xs">{t("benchmarks.previewEmpty")}</p>
      ) : (
        <div className="border-line max-h-60 overflow-auto rounded-md border">
          <table className="w-full text-xs">
            <thead className="bg-muted/60 text-muted-fg sticky top-0 text-left">
              <tr className="border-line border-b">
                <th className="px-2.5 py-1.5 font-medium">{t("benchmarks.previewModel")}</th>
                <th className="px-2 py-1.5 text-right font-medium">{t("benchmarks.previewIntel")}</th>
                <th className="px-2 py-1.5 text-right font-medium">{t("benchmarks.previewEngineering")}</th>
                <th className="px-2 py-1.5 text-right font-medium">{t("benchmarks.previewIndexCost")}</th>
                <th className="px-2 py-1.5 text-right font-medium">{t("benchmarks.previewPerTask")}</th>
                <th className="px-2 py-1.5 text-right font-medium">{t("benchmarks.previewSpeed")}</th>
                <th className="px-2 py-1.5 text-right font-medium">{t("benchmarks.previewTtft")}</th>
                <th className="px-2.5 py-1.5 text-right font-medium">{t("benchmarks.previewPrice")}</th>
              </tr>
            </thead>
            <tbody>
              {shown.map((m) => (
                <tr key={m.id ?? `${m.slug}\n${m.name}`} className="border-line border-b last:border-0">
                  <td className="max-w-56 px-2.5 py-1.5">
                    <div className="truncate font-medium">{m.name}</div>
                    <div className="text-muted-fg truncate font-mono text-[11px]">
                      {m.slug}{m.release_date ? ` · ${day(m.release_date)}` : ""}
                    </div>
                    {domains(m).length > 0 && (
                      <div className="text-muted-fg truncate text-[11px]" title={domains(m).map((d) => t(`benchmarks.domain.${d.key}`, { score: score(d.value) })).join(" · ")}>
                        {domains(m).map((d) => t(`benchmarks.domain.${d.key}`, { score: score(d.value) })).join(" · ")}
                      </div>
                    )}
                  </td>
                  <td className="px-2 py-1.5 text-right tabular-nums">{m.intelligence_index != null ? score(m.intelligence_index) : "—"}</td>
                  <td className="px-2 py-1.5 text-right tabular-nums">{m.engineering_index != null ? score(m.engineering_index) : "—"}</td>
                  <td className="px-2 py-1.5 text-right tabular-nums">{m.index_cost_usd != null ? money(m.index_cost_usd) : "—"}</td>
                  <td className="px-2 py-1.5 text-right tabular-nums">{m.index_cost_per_task_usd != null ? money(m.index_cost_per_task_usd) : "—"}</td>
                  <td className="px-2 py-1.5 text-right tabular-nums">{m.tokens_per_second != null ? count(Math.round(m.tokens_per_second)) : "—"}</td>
                  <td className="px-2 py-1.5 text-right tabular-nums">{m.ttft_seconds != null ? elapsed(m.ttft_seconds * 1000) : "—"}</td>
                  <td className="px-2.5 py-1.5 text-right tabular-nums">
                    {m.price ? `${perMillion(m.price.input)}/${perMillion(m.price.output)}` : "—"}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
      {filtered.length > PREVIEW_LIMIT && (
        <p className="text-muted-fg text-[11px]">
          {t("benchmarks.previewMore", { shown: shown.length, total: filtered.length })}
        </p>
      )}
    </div>
  );
}
