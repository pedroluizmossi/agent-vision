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
import type { AgentKind, ModelInfo } from "@/api";
import { useModels } from "@/lib/daemon";
import { modelBrand, providerBrand } from "@/lib/brands";
import { BrandDot } from "./StatusBadge";

/**
 * Modelo e esforço de um agent, com o catálogo da CLI: o Combobox guarda o id e mostra o nome
 * amigável, e os níveis de esforço seguem o modelo escolhido. `null` é o padrão da CLI.
 * Renderiza dois campos, um ao lado do outro numa grade de duas colunas.
 */
export function ModelFields({
  agent,
  enabled,
  model,
  effort,
  onModelChange,
  onEffortChange,
}: {
  agent: AgentKind;
  /** Consultar o catálogo abre a CLI; só com o formulário à vista e o agent instalado. */
  enabled: boolean;
  model: string | null;
  effort: string | null;
  onModelChange: (model: string | null) => void;
  onEffortChange: (effort: string | null) => void;
}) {
  const { t } = useTranslation();
  const models = useModels(agent, enabled);
  const defaultModel = models.data?.find((m) => m.default);
  const chosenModel = models.data?.find((m) => m.id === model);
  const modelGroups = groupByProvider(models.data ?? []);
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
                        <BrandDot brand={providerBrand(group.provider)} />
                        {group.provider}
                      </ComboboxGroupLabel>
                    )}
                    {group.models.map((m) => (
                      <ModelOption key={m.id} agent={agent} model={m} />
                    ))}
                  </ComboboxGroup>
                </Fragment>
              ))}
            </ComboboxList>
          </ComboboxContent>
        </Combobox>
        {model && (
          <p className="text-muted-fg truncate font-mono text-xs" title={chosenModel?.description ?? undefined}>
            {model}
          </p>
        )}
      </div>
      <Field>
        <FieldLabel>{t("delegate.effort")}</FieldLabel>
        <Select
          value={effort}
          onValueChange={(value) => onEffortChange(typeof value === "string" && value ? value : null)}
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

/** Uma opção de modelo: nome, id e descrição. O provedor já aparece no título do grupo. */
function ModelOption({ agent, model: m }: { agent: AgentKind; model: ModelInfo }) {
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
        <BrandDot brand={modelBrand(agent, m.id, m.provider)} />
        <span className="min-w-0 truncate font-medium">{m.name}</span>
        {m.default && <span className="text-muted-fg shrink-0 text-xs">{t("delegate.defaultBadge")}</span>}
      </span>
      {m.name !== m.id && <span className="text-muted-fg font-mono text-xs break-all">{m.id}</span>}
      {m.description && <span className="text-muted-fg text-xs">{m.description}</span>}
    </ComboboxItem>
  );
}

/** Todos os níveis de esforço do catálogo, sem repetir, na ordem em que aparecem. */
function allEfforts(models: ModelInfo[]) {
  return [...new Set(models.flatMap((m) => m.efforts))];
}

/** Agrupa por provedor, na ordem em que a CLI listou; sem provedor vira um grupo só, sem título. */
function groupByProvider(models: ModelInfo[]) {
  const groups = new Map<string | null, ModelInfo[]>();
  for (const m of models) {
    const list = groups.get(m.provider) ?? [];
    list.push(m);
    groups.set(m.provider, list);
  }
  return [...groups].map(([provider, list]) => ({ provider, models: list }));
}
