import { useState } from "react";
import { useTranslation } from "react-i18next";
import { ExternalLinkIcon, RefreshCwIcon, Trash2Icon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import type { ModelBenchmark } from "@/api";
import { BenchmarkCredit } from "@/components/BenchmarkCredit";
import { PanelBlock } from "@/components/settings/PanelBlock";
import { PluginConfigForm } from "@/components/settings/PluginConfigForm";
import { PluginHealth } from "@/components/settings/PluginHealth";
import {
  useBenchmarkCredit,
  useBenchmarkKey,
  useBenchmarks,
  useClearBenchmarkCache,
  useRefreshBenchmarks,
  useSaveBenchmarkSource,
} from "@/lib/benchmarks";
import { cx } from "@/lib/cx";
import { count, dateTime, day, elapsed, money, perMillion, score } from "@/lib/format";
import { openExternal } from "@/lib/links";
import { usePlugins } from "@/lib/plugins";
import { useProviders } from "@/lib/providers";

/**
 * Benchmarks e preços de modelos, da fonte que o plugin ligado oferece (opt-in, com a chave do usuário).
 * O daemon nunca busca em segundo plano: a atualização acontece só quando o usuário pede.
 */
export function BenchmarksPanel() {
  const { t } = useTranslation();
  const benchmarks = useBenchmarks(true);
  const saveSource = useSaveBenchmarkSource();
  const providers = useProviders().data ?? [];
  const plugins = usePlugins().data;
  const credit = useBenchmarkCredit(benchmarks.data?.cache?.provider ?? benchmarks.data?.provider);
  const keyActions = useBenchmarkKey();
  const refresh = useRefreshBenchmarks();
  const clearCache = useClearBenchmarkCache();
  const [newKey, setNewKey] = useState("");
  const [filter, setFilter] = useState("");
  const [feedback, setFeedback] = useState<{ text: string; error?: boolean } | null>(null);

  if (benchmarks.isLoadingError) {
    return <p role="alert" className="text-failed text-sm">{t("benchmarks.loadError")}</p>;
  }
  const data = benchmarks.data;
  if (!data) {
    return <p role="status" className="av-shimmer text-muted-fg text-sm">{t("benchmarks.loading")}</p>;
  }

  const source = providers.find((p) => p.id === data.provider);
  const plugin = plugins?.find((p) => p.id === source?.plugin);
  const options = data.sources.map((id) => ({ value: id, label: providers.find((p) => p.id === id)?.label ?? id }));

  const run = async (action: () => Promise<string>) => {
    setFeedback(null);
    try {
      setFeedback({ text: await action() });
    } catch (e) {
      setFeedback({ text: e instanceof Error ? e.message : t("benchmarks.actionError"), error: true });
    }
  };

  const busy = saveSource.isPending || keyActions.save.isPending || keyActions.remove.isPending
    || refresh.isPending || clearCache.isPending;

  return (
    <PanelBlock id="settings-benchmarks" title={t("benchmarks.title")} description={t("benchmarks.description")}>
      {!source && <p role="status" className="text-muted-fg text-sm">{t("benchmarks.noSource")}</p>}
      {data.sources.length > 1 && (
        <Field>
          <FieldLabel>{t("benchmarks.source")}</FieldLabel>
          <Select value={data.provider} items={options}
            onValueChange={(next) => typeof next === "string" && next !== data.provider && void run(async () => {
              await saveSource.mutateAsync(next);
              return t("benchmarks.sourceSaved");
            })}>
            <SelectTrigger className="w-full justify-between"><SelectValue /></SelectTrigger>
            <SelectContent>
              {options.map((o) => <SelectItem key={o.value} value={o.value}>{o.label}</SelectItem>)}
            </SelectContent>
          </Select>
        </Field>
      )}
      {source && plugin?.has_settings && <PluginConfigForm id={plugin.id} name={source.label} active />}

      {data.takes_key && (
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
              onClick={() => void run(async () => {
                try { await keyActions.save.mutateAsync(newKey); } finally { keyActions.save.reset(); }
                setNewKey("");
                return t("benchmarks.keySaved");
              })} disabled={!newKey.trim() || busy}
            >
              {t("benchmarks.saveKey")}
            </Button>
          </div>
          <FieldDescription>
            {data.key_configured
              ? t("benchmarks.keyStored")
              : t("benchmarks.keyMissing", { source: source?.label ?? "" })}
          </FieldDescription>
          <div className="flex flex-wrap items-center gap-2 pt-1">
            {data.key_configured && (
              <Button
                type="button"
                onClick={() => void run(async () => {
                  await keyActions.remove.mutateAsync();
                  return t("benchmarks.keyDeleted");
                })} disabled={busy}
              >
                {t("benchmarks.deleteKey")}
              </Button>
            )}
            {source?.models?.keys && (
              <Button
                type="button"
                onClick={() => void openExternal(source.models!.keys!)}
                className="inline-flex items-center gap-1.5"
              >
                <ExternalLinkIcon aria-hidden className="size-3.5" />
                {t("benchmarks.getKey")}
              </Button>
            )}
          </div>
        </Field>
      )}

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
                onClick={() => void run(async () => {
                  await clearCache.mutateAsync();
                  return t("benchmarks.cacheCleared");
                })} disabled={busy}
                className="inline-flex items-center gap-1.5"
              >
                <Trash2Icon aria-hidden className="size-3.5" />
                {t("benchmarks.clearCache")}
              </Button>
            )}
            <Button
              type="button"
              onClick={() => void run(async () => {
                const job = await refresh.mutateAsync();
                const total = (job.result as { models?: number } | undefined)?.models ?? 0;
                return t("benchmarks.refreshed", { count: total, formattedCount: count(total) });
              })} disabled={!data.key_configured || busy}
              className="bg-primary text-primary-fg border-primary inline-flex items-center gap-1.5"
            >
              <RefreshCwIcon aria-hidden className={cx("size-3.5", refresh.isPending && "animate-spin")} />
              {refresh.isPending ? t("benchmarks.refreshing") : t("benchmarks.refresh")}
            </Button>
          </div>
        </div>

        {plugin && source && <PluginHealth id={plugin.id} />}
        {data.cache?.truncated && <p role="status" className="text-failed text-xs">{t("benchmarks.truncated")}</p>}

        {feedback && (
          <p role={feedback.error ? "alert" : "status"} className={cx("text-sm", feedback.error ? "text-failed" : "text-muted-fg")}>
            {feedback.text}
          </p>
        )}

        {data.cache && data.cache.models.length > 0 && (
          <CachedModelsPreview models={data.cache.models} filter={filter} onFilterChange={setFilter} />
        )}

        {credit && <p className="text-muted-fg text-xs">
          {t("benchmarks.attributionPrefix")} <BenchmarkCredit credit={credit} />. {t("benchmarks.attributionNote")}
        </p>}
      </div>
    </PanelBlock>
  );
}

const PREVIEW_LIMIT = 20;

const DOMAINS = ["finance", "legal", "healthcare", "strategy", "economics"] as const;

/** Os índices por área que o modelo tem. */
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
