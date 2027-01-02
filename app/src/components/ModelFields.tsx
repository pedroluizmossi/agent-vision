import { Fragment, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { ChevronDownIcon, XIcon } from "lucide-react";
import {
  Combobox,
  ComboboxClear,
  ComboboxContent,
  ComboboxEmpty,
  ComboboxGroup,
  ComboboxGroupLabel,
  ComboboxInput,
  ComboboxItem,
  ComboboxLabel,
  ComboboxList,
  ComboboxSeparator,
  ComboboxTrigger,
} from "@ui-sdk/react/combobox";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import type { AgentKind, ModelBenchmark, ModelInfo } from "@/api";
import { cheaperAlternative, matchModelBenchmark, useBenchmarkCredit, useBenchmarks } from "@/lib/benchmarks";
import { day, money, percent, perMillion, score } from "@/lib/format";
import { useModels } from "@/lib/daemon";
import { groupByProvider } from "@/lib/model-groups";
import { visibleModels } from "@/lib/model-visibility";
import { resolveModel } from "@/lib/model-variants";
import { modelBrand, providerBrand } from "@/lib/brands";
import { useUserSettings } from "@/lib/settings-context";
import { modelMaker, providerMaker } from "@/lib/model-makers";
import { MakerIcon } from "./MakerIcon";

/**
 * Modelo e esforço de um agent, com o catálogo da CLI: o Combobox guarda o id e mostra o nome
 * amigável, e os níveis de esforço seguem o modelo escolhido. `null` é o padrão da CLI.
 * Renderiza dois campos, um ao lado do outro numa grade de duas colunas.
 */
export function ModelFields({
  agent,
  account,
  enabled,
  model: savedModel,
  effort: savedEffort,
  onModelChange,
  onEffortChange,
}: {
  agent: AgentKind;
  /** Conta do Claude Code de quem é o catálogo; sem ela, a principal. */
  account?: string | null;
  /** Consultar o catálogo abre a CLI; só com o formulário à vista e o agent instalado. */
  enabled: boolean;
  model: string | null;
  effort: string | null;
  onModelChange: (model: string | null) => void;
  onEffortChange: (effort: string | null) => void;
}) {
  const { t } = useTranslation();
  const showBenchmarks = useUserSettings().showModelBenchmarks;
  const models = useModels(agent, enabled, account);
  const benchmarks = useBenchmarks(enabled && showBenchmarks);
  const benchmarkList = showBenchmarks ? benchmarks.data?.cache?.models : undefined;
  const credit = useBenchmarkCredit(benchmarks.data?.cache?.provider);
  const defaultModel = models.data?.find((m) => m.default);
  // Um preset antigo guarda a variante de um esforço (`gemini-4-neon-high`): aqui ela é a família com aquele esforço.
  const resolved = savedModel ? resolveModel(models.data, savedModel) : null;
  const chosenModel = resolved?.model;
  const model = chosenModel?.id ?? savedModel;
  const effort = savedEffort || (resolved?.effort ?? null);
  const chosenBenchmark = model ? matchModelBenchmark(benchmarkList, model, chosenModel?.name) : undefined;
  // A lista não mostra os bloqueados; as buscas pelo id (nome, esforços) seguem no catálogo inteiro.
  const listed = visibleModels(models.data ?? [], model);
  const modelGroups = groupByProvider(listed);
  const matched = listed.map((m) => ({ item: m, benchmark: matchModelBenchmark(benchmarkList, m.id, m.name) }));
  const anyMatched = matched.some((m) => m.benchmark);
  // Outro modelo desta CLI com índice parecido e bem mais barato de rodar.
  const alternative = cheaperAlternative(chosenBenchmark, matched.filter((m) => m.item.id !== model));
  // Sem modelo escolhido valem os níveis do padrão; um id digitado à mão aceita qualquer nível do catálogo.
  const effortModel = model ? chosenModel : defaultModel;
  const efforts = effortModel ? effortModel.efforts : model ? allEfforts(models.data ?? []) : [];
  // Um esforço guardado que o catálogo não lista (preset antigo, id à mão) continua escolhível.
  const effortOptions = effort && !efforts.includes(effort) ? [...efforts, effort] : efforts;
  const defaultEffort = effortModel?.default_effort ?? null;
  const effortLabel = (id: string) => t(`delegate.effort.${id}`, { defaultValue: id });
  // Um modelo preenchido antes de o catálogo chegar (vindo de um preset) fica com o id no campo: remonta o
  // Combobox uma vez quando o catálogo chega, para mostrar o nome. Só nesse caso e só com a lista fechada:
  // remontar sempre (ao trocar de agent, sem modelo) ou com a lista aberta a fechava no meio do uso. Aberta,
  // os itens novos entram no lugar, e a remontagem fica para quando ela fechar.
  const [open, setOpen] = useState(false);
  const [generation, setGeneration] = useState(0);
  const hadCatalog = useRef(models.data != null);
  const relabel = useRef(false);
  useEffect(() => {
    const has = models.data != null;
    if (has && !hadCatalog.current && model) relabel.current = true;
    hadCatalog.current = has;
    if (relabel.current && !open) {
      relabel.current = false;
      setGeneration((g) => g + 1);
    }
  }, [models.data, model, open]);
  // Trocar de agent remonta o Combobox fechado, sem avisar o `onOpenChange`.
  useEffect(() => setOpen(false), [agent]);

  return (
    <>
      <div className="flex min-w-0 flex-col gap-[calc(var(--ui-spacing)*1.5)]">
        <Combobox
          key={`${agent}:${generation}`}
          onOpenChange={setOpen}
          value={model}
          onValueChange={(next) => {
            const id = typeof next === "string" && next.trim() ? next.trim() : null;
            onModelChange(id);
            // Mantém o esforço só se o novo modelo também o aceitar.
            const target = id ? models.data?.find((m) => m.id === id) : defaultModel;
            if (effort && target && !target.efforts.includes(effort)) onEffortChange(null);
          }}
          itemToLabel={(id) => models.data?.find((m) => m.id === id)?.name ?? String(id)}
          allowCustomValue
          autoHighlight="selected"
        >
          <ComboboxLabel>{t("delegate.model")}</ComboboxLabel>
          <div className="flex items-center gap-1">
            <ComboboxInput
              placeholder={defaultModel ? t("delegate.defaultModelNamed", { name: defaultModel.name }) : t("delegate.defaultModel")}
              spellCheck={false}
              className="min-w-0 flex-1"
            />
            {model && (
              <ComboboxClear aria-label={t("delegate.clearModel")}>
                <XIcon aria-hidden />
              </ComboboxClear>
            )}
            <ComboboxTrigger aria-label={t("delegate.showModels")}>
              <ChevronDownIcon aria-hidden />
            </ComboboxTrigger>
          </div>
          <ComboboxContent>
            <ComboboxEmpty>
              {t(models.isFetching ? "delegate.loadingModels" : models.isError
                ? "delegate.modelCatalogError"
                : "delegate.noModels")}
            </ComboboxEmpty>
            <ComboboxList className="max-h-56 overflow-y-auto">
              {modelGroups.map((group, index) => (
                <Fragment key={group.provider ?? ""}>
                  {index > 0 && <ComboboxSeparator />}
                  <ComboboxGroup>
                    {group.provider && (
                      <ComboboxGroupLabel
                        data-brand={providerBrand(group.provider)}
                        className="text-brand flex items-center gap-1.5 text-xs font-semibold"
                      >
                        <MakerIcon maker={providerMaker(group.provider)} brand={providerBrand(group.provider)} />
                        {group.provider}
                      </ComboboxGroupLabel>
                    )}
                    {group.models.map((m) => (
                      <ModelOption
                        key={m.id}
                        agent={agent}
                        model={m}
                        benchmark={matchModelBenchmark(benchmarkList, m.id, m.name)}
                      />
                    ))}
                  </ComboboxGroup>
                </Fragment>
              ))}
              {anyMatched && (
                <div className="border-line text-muted-fg border-t px-2 py-1.5 text-[11px]">
                  {t("delegate.benchmarksAttribution", { source: credit?.label ?? "" })}
                </div>
              )}
            </ComboboxList>
          </ComboboxContent>
        </Combobox>
        {model && (
          <div className="flex flex-col gap-0.5">
            <p className="text-muted-fg truncate font-mono text-xs" title={chosenModel?.description ?? undefined}>
              {model}
            </p>
            {chosenBenchmark && <BenchmarkMeta benchmark={chosenBenchmark} detailed attribution={credit?.label} />}
            {alternative && alternative.benchmark.intelligence_index != null && (
              <p className="text-muted-fg text-[11px]">
                {t("delegate.benchmarkAlternative", {
                  name: alternative.item.name,
                  score: score(alternative.benchmark.intelligence_index),
                  percent: percent(alternative.saving * 100),
                })}
              </p>
            )}
          </div>
        )}
      </div>
      <Field>
        <FieldLabel>{t("delegate.effort")}</FieldLabel>
        <Select
          value={effort}
          onValueChange={(value) => {
            const next = typeof value === "string" && value ? value : null;
            // Sem esforço, a variante guardada continuaria valendo: volta para a família.
            if (!next && resolved?.effort) onModelChange(model);
            else onEffortChange(next);
          }}
          items={[
            { value: "", label: defaultEffort
              ? t("delegate.defaultEffortNamed", { name: effortLabel(defaultEffort) })
              : t("delegate.defaultEffort") },
            ...effortOptions.map((id) => ({ value: id, label: effortLabel(id) })),
          ]}
          placeholder={defaultEffort
            ? t("delegate.defaultEffortNamed", { name: effortLabel(defaultEffort) })
            : t("delegate.defaultEffort")}
          disabled={effortOptions.length === 0}
        >
          <SelectTrigger className="w-full justify-between">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value="">
              {defaultEffort
                ? t("delegate.defaultEffortNamed", { name: effortLabel(defaultEffort) })
                : t("delegate.defaultEffort")}
            </SelectItem>
            {effortOptions.map((id) => (
              <SelectItem key={id} value={id}>{effortLabel(id)}</SelectItem>
            ))}
          </SelectContent>
        </Select>
        <FieldDescription>
          {t(effortOptions.length === 0 ? "delegate.effortUnavailable" : "delegate.effortHint")}
        </FieldDescription>
      </Field>
    </>
  );
}

/** Uma opção de modelo: nome, id, descrição e métricas de benchmark (quando em cache). */
function ModelOption({ agent, model: m, benchmark }: { agent: AgentKind; model: ModelInfo; benchmark?: ModelBenchmark }) {
  const { t } = useTranslation();
  return (
    <ComboboxItem
      value={m.id}
      label={m.name}
      keywords={[m.id, m.provider ?? "", m.description ?? ""]}
      aria-label={m.name === m.id ? m.id : `${m.name} (${m.id})`}
      className="flex flex-col items-start gap-0.5"
    >
      <span className="flex w-full items-center gap-2">
        <MakerIcon maker={modelMaker(agent, m.id)} brand={modelBrand(agent, m.id, m.provider)} />
        <span className="min-w-0 truncate font-medium">{m.name}</span>
        {m.default && <span className="text-muted-fg shrink-0 text-xs">{t("delegate.defaultBadge")}</span>}
      </span>
      {m.name !== m.id && <span className="text-muted-fg font-mono text-xs break-all">{m.id}</span>}
      {benchmark && <BenchmarkMeta benchmark={benchmark} />}
      {m.description && <span className="text-muted-fg text-xs">{m.description}</span>}
    </ComboboxItem>
  );
}

/**
 * Linha compacta com índices, velocidade e preço em cache. `detailed` acrescenta o
 * que só cabe no modelo escolhido: tempo até a resposta, custo de rodar o índice e lançamento.
 */
function BenchmarkMeta({ benchmark: b, detailed, attribution }: { benchmark: ModelBenchmark; detailed?: boolean; attribution?: string }) {
  const { t } = useTranslation();
  const parts: string[] = [];
  if (b.intelligence_index != null) parts.push(t("delegate.benchmarkIntelligence", { score: score(b.intelligence_index) }));
  if (b.engineering_index != null) parts.push(t("delegate.benchmarkEngineering", { score: score(b.engineering_index) }));
  if (b.tokens_per_second != null) parts.push(t("delegate.benchmarkSpeed", { speed: Math.round(b.tokens_per_second) }));
  if (detailed && b.ttfa_seconds != null) parts.push(t("delegate.benchmarkAnswer", { seconds: Math.round(b.ttfa_seconds) }));
  if (b.price) {
    parts.push(t("delegate.benchmarkPrice", { input: perMillion(b.price.input), output: perMillion(b.price.output) }));
  }
  if (detailed && b.index_cost_usd != null) parts.push(t("delegate.benchmarkIndexCost", { cost: money(b.index_cost_usd) }));
  if (detailed && b.release_date) parts.push(t("delegate.benchmarkReleased", { date: day(b.release_date) }));
  if (parts.length === 0) return null;
  return (
    <span className="text-muted-fg flex flex-wrap items-center gap-x-1.5 text-[11px] tabular-nums">
      <span>{parts.join(" · ")}</span>
      {attribution && <span className="opacity-75">· {attribution}</span>}
    </span>
  );
}

/** Todos os níveis de esforço do catálogo, sem repetir, na ordem em que aparecem. */
function allEfforts(models: ModelInfo[]) {
  return [...new Set(models.flatMap((m) => m.efforts))];
}
